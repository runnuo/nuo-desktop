//! Isolated tool rendering stage over Optics ([ADR-0011]).
//!
//! Owns all untrusted visual preparation, VRAM/display-list budgets, precomputed
//! `UiView` caches, background worker scheduling, and per-scope circuit breakers
//! so heavy or hostile tool output cannot stall or corrupt Desktop.

pub(crate) mod cache;
pub(crate) mod canvas;
pub(crate) mod image;
pub(crate) mod telemetry;
mod worker;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use nuo_ui_view::{UiCanvasOp, UiView};
use optics_app::gfx::{DisplayList, Image};
use optics_app::ui::{Frame, ImageFit};
use optics_app::{Application, StartHost};

use self::cache::{DiffSpan, PreparedCache, ViewMeta, hash_canvas_ops, hash_str, hash_ui_view};
use self::canvas::{CanvasPalette, CanvasTrack, capped_raster_size, classify_canvas};
use self::image::RasterSurface;
use self::telemetry::{
    CONSECUTIVE_SLOW_FRAMES_TO_TRIP, FrameTelemetry, PER_SCOPE_ARENA_BUDGET, PER_SCOPE_BUILD_BUDGET,
};
use self::worker::{StageCompletion, StageJob, StageWorker};
use crate::state::session_view::MarkdownBlock;
use crate::ui::texture_device::TextureDevice;

/// Global GPU VRAM budget for embedded tool images and rasterized canvases (32 MiB).
pub(crate) const MAX_VRAM_BYTES: usize = 32 * 1024 * 1024;
/// Maximum simultaneously live GPU textures owned by `ViewStage`.
pub(crate) const MAX_TEXTURES: usize = 32;
/// Maximum cached immutable `DisplayList`s for fast-track vector canvases.
const MAX_DISPLAY_LISTS: usize = 32;
/// Total serialized byte budget across all cached vector `DisplayList`s (4 MiB).
const MAX_DISPLAY_LIST_BYTES: usize = 4 * 1024 * 1024;
/// Maximum GPU texture uploads performed per UI frame to avoid frame spikes.
const MAX_UPLOADS_PER_FRAME: usize = 2;

/// Outcome of querying an embedded image or rasterized canvas texture on the stage.
pub(crate) enum TextureState {
    Ready,
    Pending,
    Unsupported,
    Failed(&'static str),
}

/// Outcome of querying a `UiNode::Canvas` on the stage.
pub(crate) enum CanvasStageState {
    /// Lightweight vector canvas ready to present directly via `Frame::viewport`.
    Vector { list: DisplayList, revision: u64 },
    /// Heavy canvas rasterized off-thread and ready to paint as one `optics_ui_image`.
    RasterReady { key: u128 },
    /// Background preparation is running; display a compact loading placeholder.
    Pending,
    /// Off-thread encoding or rasterization failed or exceeded its time budget.
    Failed(&'static str),
}

struct TextureEntry {
    image: Option<Image>,
    width: u32,
    height: u32,
    bytes: usize,
    tick: u64,
}

struct DisplayListEntry {
    list: DisplayList,
    revision: u64,
    bytes: usize,
    tick: u64,
}

struct PendingUpload {
    key: u128,
    surface: RasterSurface,
}

#[derive(Default)]
struct StageInner {
    device: Option<TextureDevice>,
    wake_window: bool,
    worker: Option<StageWorker>,
    in_flight: HashSet<u128>,
    pending_uploads: VecDeque<PendingUpload>,
    textures: HashMap<u128, TextureEntry>,
    vram_bytes: usize,
    display_lists: HashMap<u128, DisplayListEntry>,
    display_list_bytes: usize,
    failed_assets: HashMap<u128, &'static str>,
    asset_generation: u64,
    next_revision: u64,
    tick: u64,
    prepared: PreparedCache,
    tripped_scopes: HashMap<String, String>,
    slow_strikes: HashMap<String, u8>,
}

impl StageInner {
    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn ensure_worker(&mut self) -> Option<&StageWorker> {
        if self.worker.is_none() {
            self.worker = StageWorker::spawn(self.wake_window);
        }
        self.worker.as_ref()
    }

    fn insert_texture(&mut self, key: u128, surface: RasterSurface) {
        let bytes = surface.byte_len();
        let width = surface.width;
        let height = surface.height;
        let image = self
            .device
            .as_ref()
            .and_then(|dev| dev.upload(width, height, &surface.pixels));
        if let Some(old) = self.textures.remove(&key) {
            self.vram_bytes = self.vram_bytes.saturating_sub(old.bytes);
        }
        while (self.textures.len() >= MAX_TEXTURES
            || self.vram_bytes.saturating_add(bytes) > MAX_VRAM_BYTES)
            && !self.textures.is_empty()
        {
            let Some(&evict) = self
                .textures
                .iter()
                .min_by_key(|(_, e)| e.tick)
                .map(|(k, _)| k)
            else {
                break;
            };
            if let Some(removed) = self.textures.remove(&evict) {
                self.vram_bytes = self.vram_bytes.saturating_sub(removed.bytes);
            }
        }
        let tick = self.next_tick();
        self.asset_generation = self.asset_generation.wrapping_add(1);
        self.vram_bytes = self.vram_bytes.saturating_add(bytes);
        self.textures.insert(
            key,
            TextureEntry {
                image,
                width,
                height,
                bytes,
                tick,
            },
        );
    }

    fn insert_display_list(&mut self, key: u128, list: DisplayList) {
        let bytes = list.size();
        if let Some(old) = self.display_lists.remove(&key) {
            self.display_list_bytes = self.display_list_bytes.saturating_sub(old.bytes);
        }
        while (self.display_lists.len() >= MAX_DISPLAY_LISTS
            || self.display_list_bytes.saturating_add(bytes) > MAX_DISPLAY_LIST_BYTES)
            && !self.display_lists.is_empty()
        {
            let Some(&evict) = self
                .display_lists
                .iter()
                .min_by_key(|(_, e)| e.tick)
                .map(|(k, _)| k)
            else {
                break;
            };
            if let Some(removed) = self.display_lists.remove(&evict) {
                self.display_list_bytes = self.display_list_bytes.saturating_sub(removed.bytes);
            }
        }
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        let revision = self.next_revision;
        let tick = self.next_tick();
        self.asset_generation = self.asset_generation.wrapping_add(1);
        self.display_list_bytes = self.display_list_bytes.saturating_add(bytes);
        self.display_lists.insert(
            key,
            DisplayListEntry {
                list,
                revision,
                bytes,
                tick,
            },
        );
    }

    fn apply_completion(&mut self, completion: StageCompletion) {
        match completion {
            StageCompletion::Image { key, scope, result } => {
                self.in_flight.remove(&key);
                match result {
                    Ok(surface) => {
                        self.failed_assets.remove(&key);
                        self.pending_uploads
                            .push_back(PendingUpload { key, surface });
                    }
                    Err(reason) => {
                        self.failed_assets.insert(key, reason);
                        self.asset_generation = self.asset_generation.wrapping_add(1);
                        let _ = scope;
                    }
                }
            }
            StageCompletion::Vector { key, scope, result } => {
                self.in_flight.remove(&key);
                match result {
                    Ok(list) => {
                        self.failed_assets.remove(&key);
                        self.insert_display_list(key, list);
                    }
                    Err(reason) => {
                        self.failed_assets.insert(key, reason);
                        self.asset_generation = self.asset_generation.wrapping_add(1);
                        self.tripped_scopes
                            .entry(scope)
                            .or_insert_with(|| format!("Vector canvas degraded: {reason}"));
                    }
                }
            }
            StageCompletion::Raster {
                key,
                scope,
                result,
                elapsed_ms,
            } => {
                self.in_flight.remove(&key);
                match result {
                    Ok(surface) => {
                        self.failed_assets.remove(&key);
                        self.pending_uploads
                            .push_back(PendingUpload { key, surface });
                    }
                    Err(reason) => {
                        self.failed_assets.insert(key, reason);
                        self.asset_generation = self.asset_generation.wrapping_add(1);
                        self.tripped_scopes.entry(scope).or_insert_with(|| {
                            format!("Heavy canvas isolated ({elapsed_ms} ms): {reason}")
                        });
                    }
                }
            }
        }
    }

    fn drain_and_upload(&mut self) -> bool {
        let completed = self
            .worker
            .as_ref()
            .map(StageWorker::drain)
            .unwrap_or_default();
        let had_completions = !completed.is_empty();
        for item in completed {
            self.apply_completion(item);
        }
        let mut uploaded = 0usize;
        while uploaded < MAX_UPLOADS_PER_FRAME
            && let Some(job) = self.pending_uploads.pop_front()
        {
            self.insert_texture(job.key, job.surface);
            uploaded += 1;
        }
        had_completions || !self.pending_uploads.is_empty()
    }
}

/// Process-scoped rendering stage owned by `AppState` and shared read-only through
/// `ViewContext` during frame building.
#[derive(Default)]
pub(crate) struct ViewStage {
    inner: RefCell<StageInner>,
}

impl std::fmt::Debug for ViewStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("ViewStage")
            .field("textures", &inner.textures.len())
            .field("vram_bytes", &inner.vram_bytes)
            .field("display_lists", &inner.display_lists.len())
            .field("tripped_scopes", &inner.tripped_scopes.len())
            .finish()
    }
}

impl ViewStage {
    /// Attach the live window's GPU device. Runs from `Application::on_start`.
    pub(crate) fn start(&self, host: &mut StartHost) {
        self.stop();
        let mut inner = self.inner.borrow_mut();
        inner.device = TextureDevice::acquire(host);
        inner.wake_window = true;
    }

    /// Release every GPU texture, drop the device, and join the background worker.
    /// Runs from `Application::on_stop` before window teardown.
    pub(crate) fn stop(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.worker = None;
        inner.in_flight.clear();
        inner.pending_uploads.clear();
        inner.textures.clear();
        inner.vram_bytes = 0;
        inner.display_lists.clear();
        inner.display_list_bytes = 0;
        inner.failed_assets.clear();
        inner.prepared.clear();
        inner.device = None;
        inner.wake_window = false;
    }

    /// Drain completed background jobs and perform a bounded batch of GPU uploads.
    /// Requests another frame if deferred uploads remain.
    pub(crate) fn poll(&self) -> bool {
        let more = self.inner.borrow_mut().drain_and_upload();
        if more && self.inner.borrow().wake_window {
            Application::request_frame();
        }
        more
    }

    /// Reset transient per-thread fault state when switching threads.
    pub(crate) fn clear_session_faults(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.tripped_scopes.clear();
        inner.slow_strikes.clear();
    }

    /// Monotonic generation bumped whenever stage assets or breaker states change.
    pub(crate) fn asset_generation(&self) -> u64 {
        self.inner.borrow().asset_generation
    }

    /// Clear a tripped circuit breaker for one scope so the user can retry rendering.
    pub(crate) fn retry_scope(&self, scope: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.tripped_scopes.remove(scope);
        inner.slow_strikes.remove(scope);
        inner.failed_assets.clear();
        inner.asset_generation = inner.asset_generation.wrapping_add(1);
    }

    /// Return the degradation reason if `scope` currently has a tripped breaker.
    pub(crate) fn tripped_reason(&self, scope: &str) -> Option<String> {
        self.inner.borrow().tripped_scopes.get(scope).cloned()
    }

    /// Explicitly trip the breaker for `scope` (used by runtime guards and tests).
    pub(crate) fn trip_scope(&self, scope: &str, reason: impl Into<String>) {
        let mut inner = self.inner.borrow_mut();
        inner
            .tripped_scopes
            .insert(scope.to_string(), reason.into());
        inner.asset_generation = inner.asset_generation.wrapping_add(1);
        if inner.wake_window {
            Application::request_frame();
        }
    }

    /// Observe pre/post Optics telemetry for one rendered scope; returns `true`
    /// if the breaker tripped on this frame.
    pub(crate) fn record_scope_metrics(
        &self,
        scope: &str,
        before: FrameTelemetry,
        after: FrameTelemetry,
        elapsed: Duration,
    ) -> bool {
        if before.introduced_overflow(after) {
            self.trip_scope(scope, format!("UI frame overflow ({:?})", after.overflow));
            return true;
        }
        let arena_delta = before.arena_delta(after);
        if arena_delta > PER_SCOPE_ARENA_BUDGET {
            self.trip_scope(
                scope,
                format!("UI arena budget exceeded ({} KiB)", arena_delta / 1024),
            );
            return true;
        }
        let mut inner = self.inner.borrow_mut();
        if elapsed > PER_SCOPE_BUILD_BUDGET {
            let strikes = inner.slow_strikes.entry(scope.to_string()).or_insert(0);
            *strikes = strikes.saturating_add(1);
            if *strikes >= CONSECUTIVE_SLOW_FRAMES_TO_TRIP {
                let reason = format!(
                    "UI render time budget exceeded ({} ms)",
                    elapsed.as_millis()
                );
                inner.tripped_scopes.insert(scope.to_string(), reason);
                if inner.wake_window {
                    Application::request_frame();
                }
                return true;
            }
        } else {
            inner.slow_strikes.remove(scope);
        }
        false
    }

    // ---- Precomputed pure-data view caches -----------------------------

    pub(crate) fn view_hash(&self, view: &UiView) -> u128 {
        hash_ui_view(view)
    }

    pub(crate) fn view_meta(&self, view_hash: u128, view: &UiView) -> ViewMeta {
        self.inner.borrow_mut().prepared.view_meta(view_hash, view)
    }

    pub(crate) fn markdown_blocks(&self, text: &str) -> Arc<Vec<MarkdownBlock>> {
        self.inner.borrow_mut().prepared.markdown_blocks(text)
    }

    pub(crate) fn diff_spans(&self, old: &str, new: &str) -> Arc<Vec<DiffSpan>> {
        self.inner.borrow_mut().prepared.diff_spans(old, new)
    }

    pub(crate) fn numbered_code(&self, content: &str, start_line: Option<usize>) -> Arc<String> {
        self.inner
            .borrow_mut()
            .prepared
            .numbered_code(content, start_line)
    }

    // ---- Embedded `UiNode::Image` stage --------------------------------

    /// Query or schedule decoding of an embedded `UiNode::Image` PNG payload,
    /// painting it into `f` when ready and GPU-backed.
    pub(crate) fn paint_embedded_image(
        &self,
        f: &mut Frame<'_>,
        scope: &str,
        mime: &str,
        base64_data: &str,
        max_width: f32,
        max_height: f32,
    ) -> TextureState {
        if !mime.eq_ignore_ascii_case("image/png") {
            return TextureState::Unsupported;
        }
        let key = hash_str(base64_data);
        let mut inner = self.inner.borrow_mut();
        if let Some(&err) = inner.failed_assets.get(&key) {
            return TextureState::Failed(err);
        }
        if let Some(entry) = inner.textures.get_mut(&key) {
            let w = entry.width;
            let h = entry.height;
            let next_tick = inner.tick.wrapping_add(1);
            inner.tick = next_tick;
            if let Some(entry) = inner.textures.get_mut(&key) {
                entry.tick = next_tick;
            }
            let Some(entry) = inner.textures.get(&key) else {
                return TextureState::Pending;
            };
            let Some(img) = &entry.image else {
                // Decoded in headless/no-GPU mode: treat as unavailable so caller
                // renders the accessible metadata pill.
                return TextureState::Unsupported;
            };
            let scale = (max_width / w.max(1) as f32)
                .min(max_height / h.max(1) as f32)
                .min(1.0);
            let draw_w = (w as f32 * scale).max(1.0);
            let draw_h = (h as f32 * scale).max(1.0);
            if inner
                .device
                .as_ref()
                .is_some_and(|dev| dev.paint_fit(f, img, draw_w, draw_h, 6.0, ImageFit::Contain))
            {
                return TextureState::Ready;
            }
            return TextureState::Unsupported;
        }
        if !inner.in_flight.contains(&key)
            && let Some(worker) = inner.ensure_worker()
            && worker.try_submit(StageJob::DecodePng {
                key,
                scope: scope.to_string(),
                base64: base64_data.to_string(),
            })
        {
            inner.in_flight.insert(key);
        }
        TextureState::Pending
    }

    // ---- Dual-track `UiNode::Canvas` stage -----------------------------

    /// Resolve or schedule a `UiNode::Canvas` on either the Fast Vector track
    /// (`Frame::viewport`) or the Isolated Off-Thread CPU Raster track (`optics_ui_image`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_canvas(
        &self,
        scope: &str,
        canvas_w: u32,
        canvas_h: u32,
        ops: &[UiCanvasOp],
        palette: CanvasPalette,
        stage_w: f32,
        stage_h: f32,
        dpi_scale: f32,
    ) -> CanvasStageState {
        let track = classify_canvas(ops);
        let (key_w, key_h) = match track {
            CanvasTrack::Vector => (
                stage_w.round().max(1.0) as u32,
                stage_h.round().max(1.0) as u32,
            ),
            CanvasTrack::CpuRaster => capped_raster_size(stage_w, stage_h, dpi_scale),
        };
        let key = hash_canvas_ops(canvas_w, canvas_h, ops, palette.fingerprint(), key_w, key_h);

        let mut inner = self.inner.borrow_mut();
        if let Some(&err) = inner.failed_assets.get(&key) {
            return CanvasStageState::Failed(err);
        }

        match track {
            CanvasTrack::Vector => {
                if inner.display_lists.contains_key(&key) {
                    let next_tick = inner.tick.wrapping_add(1);
                    inner.tick = next_tick;
                    if let Some(entry) = inner.display_lists.get_mut(&key) {
                        entry.tick = next_tick;
                        return CanvasStageState::Vector {
                            list: entry.list.clone(),
                            revision: entry.revision,
                        };
                    }
                }
                if !inner.in_flight.contains(&key)
                    && let Some(worker) = inner.ensure_worker()
                    && worker.try_submit(StageJob::EncodeVectorCanvas {
                        key,
                        scope: scope.to_string(),
                        width: canvas_w,
                        height: canvas_h,
                        ops: ops.to_vec(),
                        palette,
                        stage_w,
                        stage_h,
                    })
                {
                    inner.in_flight.insert(key);
                }
                CanvasStageState::Pending
            }
            CanvasTrack::CpuRaster => {
                if inner.textures.contains_key(&key) {
                    let next_tick = inner.tick.wrapping_add(1);
                    inner.tick = next_tick;
                    if let Some(entry) = inner.textures.get_mut(&key) {
                        entry.tick = next_tick;
                        return CanvasStageState::RasterReady { key };
                    }
                }
                if !inner.in_flight.contains(&key)
                    && let Some(worker) = inner.ensure_worker()
                    && worker.try_submit(StageJob::RasterCanvas {
                        key,
                        scope: scope.to_string(),
                        width: canvas_w,
                        height: canvas_h,
                        ops: ops.to_vec(),
                        palette,
                        phys_w: key_w,
                        phys_h: key_h,
                    })
                {
                    inner.in_flight.insert(key);
                }
                CanvasStageState::Pending
            }
        }
    }

    /// Paint a previously prepared rasterized canvas texture by its stage `key`.
    pub(crate) fn paint_raster_texture(
        &self,
        f: &mut Frame<'_>,
        key: u128,
        width: f32,
        height: f32,
        radius: f32,
    ) -> bool {
        let inner = self.inner.borrow();
        let Some(entry) = inner.textures.get(&key) else {
            return false;
        };
        let Some(img) = &entry.image else {
            return false;
        };
        inner
            .device
            .as_ref()
            .is_some_and(|dev| dev.paint_fit(f, img, width, height, radius, ImageFit::Contain))
    }

    /// Test helper: wait until all in-flight worker jobs settle and drain uploads.
    #[cfg(test)]
    pub(crate) fn flush_for_test(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = {
                let mut inner = self.inner.borrow_mut();
                inner.drain_and_upload();
                inner.in_flight.len() + inner.pending_uploads.len()
            };
            if remaining == 0 || std::time::Instant::now() >= deadline {
                break;
            }
            let item = {
                let inner = self.inner.borrow();
                inner
                    .worker
                    .as_ref()
                    .and_then(|w| w.recv_timeout(Duration::from_millis(50)))
            };
            if let Some(done) = item {
                let mut inner = self.inner.borrow_mut();
                inner.apply_completion(done);
                inner.drain_and_upload();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn cache_stats(&self) -> (u64, u64) {
        let inner = self.inner.borrow();
        (inner.prepared.hits, inner.prepared.misses)
    }

    #[cfg(test)]
    pub(crate) fn has_texture_entry(&self, key: u128) -> bool {
        self.inner.borrow().textures.contains_key(&key)
    }

    #[cfg(test)]
    pub(crate) fn vram_bytes(&self) -> usize {
        self.inner.borrow().vram_bytes
    }
}

#[cfg(test)]
mod tests;
