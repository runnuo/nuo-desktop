//! Desktop layout metrics shared by the shell, session column, and composer dock.
//!
//! These follow OpenCode Desktop's proportions: a compact chrome row, a centered
//! session column capped at 696pt of prose width, and a dock 12pt wider on each
//! side capped at 720pt.

use optics_ui::Input;

use crate::state::AppState;

pub const TITLEBAR_H: f32 = 48.0;
pub use crate::state::settings::{INSPECTOR_MAX, INSPECTOR_MIN, SIDEBAR_MAX, SIDEBAR_MIN};
pub const MAIN_MIN: f32 = 440.0;
pub const CONTENT_MAX: f32 = 696.0;
pub const DOCK_MAX: f32 = 720.0;
pub const DOCK_SIDE: f32 = 12.0;
pub const NARROW_BREAKPOINT: f32 = 768.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMetrics {
    pub window_w: f32,
    pub window_h: f32,
    pub sidebar_w: f32,
    pub inspector_w: f32,
    pub main_w: f32,
    /// Reply text column (<= 696).
    pub content_w: f32,
    /// Composer dock column (<= 720, 12pt wider per side than `content_w`).
    pub dock_w: f32,
    /// Window is below the narrow breakpoint.
    pub narrow: bool,
}

impl LayoutMetrics {
    pub fn compute(state: &AppState, input: &Input) -> Self {
        let (window_w, window_h) = input.display_size();
        // Keep resize preferences intact while the viewport constrains the rails.
        let budget = (window_w - MAIN_MIN).max(0.0);
        let mut sidebar_w = if state.sidebar_open {
            state.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX)
        } else {
            0.0
        };
        let mut inspector_w = if state.inspector_open {
            state.inspector_width.clamp(INSPECTOR_MIN, INSPECTOR_MAX)
        } else {
            0.0
        };
        if sidebar_w + inspector_w > budget {
            if state.prefer_inspector && inspector_w > 0.0 {
                sidebar_w = 0.0;
            } else if sidebar_w > 0.0 {
                inspector_w = 0.0;
            }
            sidebar_w = sidebar_w.min(budget);
            inspector_w = inspector_w.min(budget);
        }
        let main_w = window_w - sidebar_w - inspector_w;
        let narrow = main_w < NARROW_BREAKPOINT;
        let dock_w = if narrow {
            (main_w - 16.0).clamp(220.0, DOCK_MAX)
        } else {
            (main_w - 48.0).clamp(320.0, DOCK_MAX)
        };
        let content_w = (dock_w - 2.0 * DOCK_SIDE).clamp(200.0, CONTENT_MAX);
        Self {
            window_w,
            window_h,
            sidebar_w,
            inspector_w,
            main_w,
            content_w,
            dock_w,
            narrow,
        }
    }
}

/// Compact typography scale (logical px).
pub mod text {
    pub const UI: f32 = 13.0;
    pub const SMALL: f32 = 12.0;
    pub const MICRO: f32 = 11.0;
    pub const PROSE: f32 = 14.0;
    pub const H1: f32 = 17.0;
    pub const H2: f32 = 15.0;
    pub const H3: f32 = 14.0;
    pub const CODE: f32 = 13.0;
}

/// Standard control heights.
pub mod metric {
    pub const ROW: f32 = 28.0;
    pub const TOOLBAR: f32 = 40.0;
    pub const HEADER: f32 = 44.0;
    pub const RADIUS: f32 = 8.0;
    pub const RADIUS_LG: f32 = 14.0;
}
