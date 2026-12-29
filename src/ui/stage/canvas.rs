//! Dual-track Optics translator for pure-data `UiNode::Canvas` scenes ([ADR-0011]).
//!
//! - Light canvases (`<= 128` vector ops and `<= 512` polyline points) compile to
//!   an immutable `optics_gfx::DisplayList` under tight encoder budgets and render
//!   directly inside `Frame::viewport` (HiDPI vectors, automatic clipping, localized
//!   regional damage).
//! - Heavy canvases rasterize off-thread on `optics_gfx::Canvas::new_cpu` under a
//!   strict wall-clock budget into premultiplied RGBA8 and display as a single
//!   textured `optics_ui_image` quad — keeping heavy untrusted geometry completely
//!   off Desktop's primary GPU render pass.
//! - Text labels (`UiCanvasOp::Label`) render as clipped native `optics-ui` overlays
//!   for crisp typography, full accessibility, and headless testability.

use std::time::{Duration, Instant};

use nuo_ui_view::{UiCanvasOp, UiColor, UiSurfaceRole, UiTextAlign, UiTone};
use optics_app::gfx::{
    Arena, Brush, Canvas, CanvasPassOptions, DisplayList, Encoder, FillRule, LineCap, LineJoin,
    Path, StrokeStyle, rgba,
};
use optics_app::ui::{Color, FontFamily, Frame, Insets};

use super::image::RasterSurface;
use crate::ui::theme::Palette;

/// Maximum vector ops eligible for the direct GPU `Frame::viewport` track.
pub(crate) const VECTOR_TRACK_MAX_OPS: usize = 128;
/// Maximum polyline vertices eligible for the direct GPU `Frame::viewport` track.
pub(crate) const VECTOR_TRACK_MAX_POINTS: usize = 512;
/// Encoder storage ceiling for fast vector track (64 KiB).
const VECTOR_ENCODER_MAX_BYTES: usize = 64 * 1024;
/// Encoder command ceiling for fast vector track.
const VECTOR_ENCODER_MAX_COMMANDS: u32 = 512;
/// Encoder storage ceiling for off-thread CPU raster track (256 KiB).
const RASTER_ENCODER_MAX_BYTES: usize = 256 * 1024;
/// Encoder command ceiling for off-thread CPU raster track.
const RASTER_ENCODER_MAX_COMMANDS: u32 = 4096;
/// Maximum physical edge (pixels) for off-thread CPU canvas rasterization.
pub(crate) const MAX_RASTER_EDGE: u32 = 1024;
/// Maximum physical pixel area for off-thread CPU canvas rasterization (1M px = 4 MiB RGBA8).
pub(crate) const MAX_RASTER_PIXELS: u32 = 1_048_576;
/// Wall-clock ceiling for one off-thread CPU rasterization job.
pub(crate) const CPU_RASTER_TIME_BUDGET: Duration = Duration::from_millis(100);

/// Execution track selected by Desktop for a `UiNode::Canvas`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasTrack {
    /// Lightweight vector scene rendered via immutable `DisplayList` + `Frame::viewport`.
    Vector,
    /// Heavy vector scene isolated onto off-thread `Canvas::new_cpu` + `optics_ui_image`.
    CpuRaster,
}

/// Plain-data snapshot of theme colors safe to send to the background stage worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanvasPalette {
    pub(crate) dark: bool,
    pub(crate) bg_base: u32,
    pub(crate) panel: u32,
    pub(crate) border: u32,
    pub(crate) code_bg: u32,
    pub(crate) text: u32,
    pub(crate) muted: u32,
    pub(crate) accent: u32,
    pub(crate) success: u32,
    pub(crate) warning: u32,
    pub(crate) danger: u32,
}

impl CanvasPalette {
    pub(crate) fn from_palette(p: &Palette) -> Self {
        Self {
            dark: p.dark,
            bg_base: p.bg_base.raw(),
            panel: p.layer1.raw(),
            border: p.border.raw(),
            code_bg: p.code_bg.raw(),
            text: p.text.raw(),
            muted: p.muted.raw(),
            accent: p.accent.raw(),
            success: p.success.raw(),
            warning: p.warning.raw(),
            danger: p.danger.raw(),
        }
    }

    pub(crate) fn fingerprint(&self) -> u64 {
        let words = [
            u32::from(self.dark),
            self.bg_base,
            self.panel,
            self.border,
            self.code_bg,
            self.text,
            self.muted,
            self.accent,
            self.success,
            self.warning,
            self.danger,
        ];
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for w in words {
            for b in w.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    pub(crate) fn resolve_u32(&self, color: UiColor) -> u32 {
        match color {
            UiColor::Tone { tone, alpha } => {
                let base = match tone {
                    UiTone::Default => self.text,
                    UiTone::Muted => self.muted,
                    UiTone::Accent => self.accent,
                    UiTone::Success => self.success,
                    UiTone::Warning => self.warning,
                    UiTone::Danger => self.danger,
                };
                scale_alpha(base, alpha)
            }
            UiColor::Surface { role, alpha } => {
                let base = match role {
                    UiSurfaceRole::Base => self.bg_base,
                    UiSurfaceRole::Panel => self.panel,
                    UiSurfaceRole::Border => self.border,
                    UiSurfaceRole::Code => self.code_bg,
                };
                scale_alpha(base, alpha)
            }
            UiColor::Rgba { r, g, b, a } => rgba(r, g, b, a),
        }
    }

    pub(crate) fn resolve_ui_color(&self, color: UiColor) -> Color {
        let raw = self.resolve_u32(color);
        let a = ((raw >> 24) & 0xff) as u8;
        let r = ((raw >> 16) & 0xff) as u8;
        let g = ((raw >> 8) & 0xff) as u8;
        let b = (raw & 0xff) as u8;
        Color::rgba(r, g, b, a)
    }
}

#[inline]
fn scale_alpha(packed_argb: u32, alpha: u8) -> u32 {
    if alpha == 255 {
        return packed_argb;
    }
    let base_a = (packed_argb >> 24) & 0xff;
    let combined = (base_a * u32::from(alpha) + 127) / 255;
    (packed_argb & 0x00ff_ffff) | (combined << 24)
}

/// Classify a validated canvas workload into Fast Vector vs Isolated CPU Raster.
pub(crate) fn classify_canvas(ops: &[UiCanvasOp]) -> CanvasTrack {
    let mut vector_ops = 0usize;
    let mut points = 0usize;
    for op in ops {
        match op {
            UiCanvasOp::Label { .. } => {}
            UiCanvasOp::Polyline { points: pts, .. } => {
                vector_ops += 1;
                points = points.saturating_add(pts.len());
            }
            UiCanvasOp::Rect { .. } | UiCanvasOp::Circle { .. } | UiCanvasOp::Line { .. } => {
                vector_ops += 1;
            }
        }
    }
    if vector_ops <= VECTOR_TRACK_MAX_OPS && points <= VECTOR_TRACK_MAX_POINTS {
        CanvasTrack::Vector
    } else {
        CanvasTrack::CpuRaster
    }
}

/// Compute aspect-preserving logical stage dimensions fitted within `max_width`.
pub(crate) fn fit_stage_size(canvas_w: u32, canvas_h: u32, max_width: f32) -> (f32, f32) {
    let cw = canvas_w.max(1) as f32;
    let ch = canvas_h.max(1) as f32;
    let avail = max_width.max(1.0);
    let scale = (avail / cw).min(1.0);
    let w = (cw * scale).max(1.0);
    let h = (ch * scale).clamp(1.0, 640.0);
    if (ch * scale) > 640.0 {
        let h_scale = 640.0 / ch;
        ((cw * h_scale).max(1.0), 640.0)
    } else {
        (w, h)
    }
}

/// Compute capped physical pixel dimensions for off-thread CPU rasterization.
pub(crate) fn capped_raster_size(stage_w: f32, stage_h: f32, dpi_scale: f32) -> (u32, u32) {
    let scale = if dpi_scale.is_finite() && dpi_scale > 0.0 {
        dpi_scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    let mut pw = (stage_w * scale).round().max(1.0);
    let mut ph = (stage_h * scale).round().max(1.0);
    let edge_max = MAX_RASTER_EDGE as f32;
    if pw > edge_max || ph > edge_max {
        let shrink = (edge_max / pw).min(edge_max / ph);
        pw = (pw * shrink).floor().max(1.0);
        ph = (ph * shrink).floor().max(1.0);
    }
    let area = pw * ph;
    let area_max = MAX_RASTER_PIXELS as f32;
    if area > area_max {
        let shrink = (area_max / area).sqrt();
        pw = (pw * shrink).floor().max(1.0);
        ph = (ph * shrink).floor().max(1.0);
    }
    (pw as u32, ph as u32)
}

/// Encode `UiCanvasOp` vector geometry into an immutable Optics `DisplayList`.
///
/// Strictly forbids `save_layer`, dynamic image slots, and unbounded allocations.
pub(crate) fn encode_display_list(
    canvas_w: u32,
    canvas_h: u32,
    ops: &[UiCanvasOp],
    palette: CanvasPalette,
    target_w: f32,
    target_h: f32,
    heavy: bool,
) -> Result<DisplayList, &'static str> {
    let (max_bytes, max_cmds) = if heavy {
        (RASTER_ENCODER_MAX_BYTES, RASTER_ENCODER_MAX_COMMANDS)
    } else {
        (VECTOR_ENCODER_MAX_BYTES, VECTOR_ENCODER_MAX_COMMANDS)
    };
    let mut enc = Encoder::with_budget(max_bytes, max_cmds, 0)
        .map_err(|_| "failed to create display-list encoder")?;

    let cw = canvas_w.max(1) as f32;
    let ch = canvas_h.max(1) as f32;
    let sx = (target_w / cw).max(0.001);
    let sy = (target_h / ch).max(0.001);
    let stroke_scale = sx.min(sy);

    // Arena reused across path ops; sized generously for bounded polylines.
    let mut arena = Arena::with_capacity(64 * 1024).map_err(|_| "failed to create path arena")?;

    enc.clip_rect((0.0, 0.0, target_w.max(1.0), target_h.max(1.0)));

    for op in ops {
        match op {
            UiCanvasOp::Rect {
                x,
                y,
                w,
                h,
                radius,
                fill,
                stroke,
            } => {
                let rx = *x * sx;
                let ry = *y * sy;
                let rw = *w * sx;
                let rh = *h * sy;
                if rw <= 0.0 || rh <= 0.0 {
                    continue;
                }
                let rad = radius.unwrap_or(0.0) * stroke_scale;
                if let Some(fill_color) = fill {
                    let c = palette.resolve_u32(*fill_color);
                    if rad > 0.0 {
                        enc.fill_rrect(rx, ry, rw, rh, rad, 0.0, c);
                    } else {
                        enc.fill_rect(rx, ry, rw, rh, c);
                    }
                }
                if let Some(st) = stroke {
                    let c = palette.resolve_u32(st.color);
                    let sw = (st.width * stroke_scale).clamp(0.5, 64.0);
                    if rad > 0.0 {
                        enc.stroke_rrect(rx, ry, rw, rh, rad, 0.0, c, sw);
                    } else {
                        enc.stroke_rect(rx, ry, rw, rh, c, sw);
                    }
                }
            }
            UiCanvasOp::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => {
                let sr = *r * stroke_scale;
                if sr <= 0.0 {
                    continue;
                }
                arena.reset();
                let path = Path::new(&arena).map_err(|_| "failed to allocate circle path")?;
                path.add_circle(*cx * sx, *cy * sy, sr);
                if path.dropped_count() > 0 {
                    return Err("circle path overflowed arena");
                }
                if let Some(fill_color) = fill {
                    enc.fill_path(
                        &path,
                        FillRule::NonZero,
                        &Brush::solid(palette.resolve_u32(*fill_color)),
                    );
                }
                if let Some(st) = stroke {
                    let style = StrokeStyle {
                        width: (st.width * stroke_scale).clamp(0.5, 64.0),
                        miter_limit: 4.0,
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                    };
                    enc.stroke_path(&path, style, &Brush::solid(palette.resolve_u32(st.color)));
                }
            }
            UiCanvasOp::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
            } => {
                arena.reset();
                let path = Path::new(&arena).map_err(|_| "failed to allocate line path")?;
                path.move_to(*x1 * sx, *y1 * sy);
                path.line_to(*x2 * sx, *y2 * sy);
                if path.dropped_count() > 0 {
                    return Err("line path overflowed arena");
                }
                let style = StrokeStyle {
                    width: (stroke.width * stroke_scale).clamp(0.5, 64.0),
                    miter_limit: 4.0,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                };
                enc.stroke_path(
                    &path,
                    style,
                    &Brush::solid(palette.resolve_u32(stroke.color)),
                );
            }
            UiCanvasOp::Polyline {
                points,
                closed,
                fill,
                stroke,
            } => {
                let Some((first, rest)) = points.split_first() else {
                    continue;
                };
                arena.reset();
                let path = Path::new(&arena).map_err(|_| "failed to allocate polyline path")?;
                path.move_to(first.x * sx, first.y * sy);
                for pt in rest {
                    path.line_to(pt.x * sx, pt.y * sy);
                }
                if *closed {
                    path.close();
                }
                if path.dropped_count() > 0 {
                    return Err("polyline path overflowed arena");
                }
                if *closed && let Some(fill_color) = fill {
                    enc.fill_path(
                        &path,
                        FillRule::NonZero,
                        &Brush::solid(palette.resolve_u32(*fill_color)),
                    );
                }
                if let Some(st) = stroke {
                    let style = StrokeStyle {
                        width: (st.width * stroke_scale).clamp(0.5, 64.0),
                        miter_limit: 4.0,
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                    };
                    enc.stroke_path(&path, style, &Brush::solid(palette.resolve_u32(st.color)));
                }
            }
            UiCanvasOp::Label { .. } => {}
        }
    }

    let list = enc
        .finish()
        .map_err(|_| "canvas exceeded display-list budget")?;
    if list.input_mask() != 0 {
        return Err("unexpected unbound image slot in canvas display list");
    }
    Ok(list)
}

/// Software-rasterize a heavy `UiNode::Canvas` off-thread using `Canvas::new_cpu`.
pub(crate) fn rasterize_cpu(
    canvas_w: u32,
    canvas_h: u32,
    ops: &[UiCanvasOp],
    palette: CanvasPalette,
    phys_w: u32,
    phys_h: u32,
    time_budget: Duration,
) -> Result<RasterSurface, &'static str> {
    let start = Instant::now();
    if phys_w == 0
        || phys_h == 0
        || phys_w > MAX_RASTER_EDGE
        || phys_h > MAX_RASTER_EDGE
        || u64::from(phys_w) * u64::from(phys_h) > u64::from(MAX_RASTER_PIXELS)
    {
        return Err("canvas raster dimensions exceed budget");
    }
    let dl = encode_display_list(
        canvas_w,
        canvas_h,
        ops,
        palette,
        phys_w as f32,
        phys_h as f32,
        true,
    )?;
    if start.elapsed() > time_budget {
        return Err("canvas encoding exceeded time budget");
    }

    let mut cpu =
        Canvas::new_cpu(phys_w, phys_h, 1.0).map_err(|_| "failed to allocate CPU canvas")?;
    {
        let session = cpu
            .begin_session(
                (),
                CanvasPassOptions {
                    clear: Some(0x0000_0000),
                    ..Default::default()
                },
            )
            .map_err(|_| "failed to begin CPU canvas pass")?;
        session
            .submit_display_list(&dl)
            .map_err(|_| "failed to submit display list to CPU canvas")?;
        session
            .end()
            .map_err(|_| "CPU canvas pass failed on close")?;
    }
    if start.elapsed() > time_budget {
        return Err("canvas CPU rasterization exceeded time budget");
    }
    let pixels = cpu
        .pixels()
        .ok_or("failed to read back CPU canvas pixels")?
        .to_vec();
    Ok(RasterSurface {
        width: phys_w,
        height: phys_h,
        pixels,
    })
}

/// Render native, accessible, stage-bounded labels on top of the graphics layer.
pub(crate) fn render_labels(
    f: &mut Frame<'_>,
    stage_size: (f32, f32),
    canvas_size: (u32, u32),
    ops: &[UiCanvasOp],
    palette: CanvasPalette,
    text_scale: f32,
) {
    let (stage_w, stage_h) = stage_size;
    let (canvas_w, canvas_h) = canvas_size;
    let cw = canvas_w.max(1) as f32;
    let ch = canvas_h.max(1) as f32;
    let sx = stage_w / cw;
    let sy = stage_h / ch;
    let font_scale = sx.min(sy).clamp(0.5, 1.25);

    for (idx, op) in ops.iter().enumerate() {
        let UiCanvasOp::Label {
            x,
            y,
            text,
            size,
            color,
            align,
            mono,
        } = op
        else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let anchor_x = *x * sx;
        let anchor_y = *y * sy;
        if anchor_y < -8.0 || anchor_y >= stage_h || anchor_x >= stage_w + 8.0 || anchor_x < -8.0 {
            continue;
        }
        let px = (size.unwrap_or(11.5) * font_scale).clamp(8.0, 48.0);
        let measured = f.measure_text(text, px * text_scale.max(0.75));
        let left = match align {
            UiTextAlign::Start => anchor_x,
            UiTextAlign::Center => anchor_x - measured.width * 0.5,
            UiTextAlign::End => anchor_x - measured.width,
        }
        .clamp(0.0, (stage_w - 4.0).max(0.0));
        let top = anchor_y.clamp(0.0, (stage_h - px).max(0.0));
        let max_w = (stage_w - left).max(1.0);

        f.push_id_int(idx as i64);
        f.row()
            .padding(Insets::trbl(top, 0.0, 0.0, left))
            .show(|f| {
                let mut lbl = f
                    .text(text)
                    .size(px)
                    .max_width(max_w)
                    .ellipsis()
                    .color(palette.resolve_ui_color(*color));
                if *mono {
                    lbl = lbl.family(FontFamily::Mono);
                }
                lbl.show();
            });
        f.pop_id();
    }
}
