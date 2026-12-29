//! Bounded off-thread worker for PNG decoding, DisplayList encoding, and
//! isolated CPU canvas rasterization ([ADR-0011]).

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use nuo_ui_view::UiCanvasOp;
use optics_app::gfx::DisplayList;

use super::canvas::{CPU_RASTER_TIME_BUDGET, CanvasPalette, encode_display_list, rasterize_cpu};
use super::image::{RasterSurface, decode_png_base64};

/// Bounded work queue capacity so bursts of tool results never accumulate unbounded memory.
pub(crate) const MAX_PENDING_JOBS: usize = 64;

pub(crate) enum StageJob {
    DecodePng {
        key: u128,
        scope: String,
        base64: String,
    },
    EncodeVectorCanvas {
        key: u128,
        scope: String,
        width: u32,
        height: u32,
        ops: Vec<UiCanvasOp>,
        palette: CanvasPalette,
        stage_w: f32,
        stage_h: f32,
    },
    RasterCanvas {
        key: u128,
        scope: String,
        width: u32,
        height: u32,
        ops: Vec<UiCanvasOp>,
        palette: CanvasPalette,
        phys_w: u32,
        phys_h: u32,
    },
}

pub(crate) enum StageCompletion {
    Image {
        key: u128,
        scope: String,
        result: Result<RasterSurface, &'static str>,
    },
    Vector {
        key: u128,
        scope: String,
        result: Result<DisplayList, &'static str>,
    },
    Raster {
        key: u128,
        scope: String,
        result: Result<RasterSurface, &'static str>,
        elapsed_ms: u64,
    },
}

pub(crate) struct StageWorker {
    tx: Option<SyncSender<StageJob>>,
    rx: Receiver<StageCompletion>,
    handle: Option<JoinHandle<()>>,
}

impl StageWorker {
    pub(crate) fn spawn(wake_window: bool) -> Option<Self> {
        let (job_tx, job_rx) = mpsc::sync_channel::<StageJob>(MAX_PENDING_JOBS);
        let (done_tx, done_rx) = mpsc::channel::<StageCompletion>();
        let handle = thread::Builder::new()
            .name("nuo-view-stage".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let completion = run_job(job);
                    if done_tx.send(completion).is_err() {
                        break;
                    }
                    if wake_window {
                        optics_app::Application::post(optics_app::Application::request_frame);
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx: Some(job_tx),
            rx: done_rx,
            handle: Some(handle),
        })
    }

    pub(crate) fn try_submit(&self, job: StageJob) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        match tx.try_send(job) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        }
    }

    pub(crate) fn drain(&self) -> Vec<StageCompletion> {
        let mut out = Vec::new();
        while let Ok(item) = self.rx.try_recv() {
            out.push(item);
        }
        out
    }

    /// Block briefly for one completion (used by deterministic headless tests).
    #[cfg(test)]
    pub(crate) fn recv_timeout(&self, timeout: std::time::Duration) -> Option<StageCompletion> {
        self.rx.recv_timeout(timeout).ok()
    }
}

impl Drop for StageWorker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run_job(job: StageJob) -> StageCompletion {
    match job {
        StageJob::DecodePng { key, scope, base64 } => StageCompletion::Image {
            key,
            scope,
            result: decode_png_base64(&base64),
        },
        StageJob::EncodeVectorCanvas {
            key,
            scope,
            width,
            height,
            ops,
            palette,
            stage_w,
            stage_h,
        } => StageCompletion::Vector {
            key,
            scope,
            result: encode_display_list(width, height, &ops, palette, stage_w, stage_h, false),
        },
        StageJob::RasterCanvas {
            key,
            scope,
            width,
            height,
            ops,
            palette,
            phys_w,
            phys_h,
        } => {
            let start = Instant::now();
            let result = rasterize_cpu(
                width,
                height,
                &ops,
                palette,
                phys_w,
                phys_h,
                CPU_RASTER_TIME_BUDGET,
            );
            let elapsed_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            StageCompletion::Raster {
                key,
                scope,
                result,
                elapsed_ms,
            }
        }
    }
}
