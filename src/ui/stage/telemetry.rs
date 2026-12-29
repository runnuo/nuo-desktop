//! Mid-frame Optics telemetry for per-scope overflow attribution and budgets ([ADR-0011]).

use std::time::Duration;

use optics_app::ui::{Frame, Overflow, Ui};

/// Per-scope per-frame Optics arena ceiling (192 KiB).
pub(crate) const PER_SCOPE_ARENA_BUDGET: usize = 192 * 1024;
/// Per-scope UI-thread build budget before recording a slow-frame strike.
pub(crate) const PER_SCOPE_BUILD_BUDGET: Duration = Duration::from_millis(25);
/// Number of consecutive slow UI builds required to trip the per-scope breaker.
pub(crate) const CONSECUTIVE_SLOW_FRAMES_TO_TRIP: u8 = 3;

/// Snapshot of Optics UI resource counters taken before and after rendering one scope.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FrameTelemetry {
    pub(crate) arena_used: usize,
    pub(crate) overflow: Overflow,
}

impl FrameTelemetry {
    /// Sample current frame counters from the live Optics UI context.
    pub(crate) fn sample(f: &mut Frame<'_>) -> Self {
        // SAFETY: `f` exclusively borrows a live `optics_ui` context for this frame;
        // `Ui::borrow_raw` creates a non-owning view dropped immediately after `stats()`,
        // and `optics_ui_get_stats` is a pure read-only query valid mid-frame.
        #[allow(unsafe_code)]
        let stats = unsafe { Ui::borrow_raw(f.as_raw()) }.stats();
        Self {
            arena_used: stats.arena_used,
            overflow: stats.overflow,
        }
    }

    /// Arena bytes allocated between `self` (before) and `after`.
    #[inline]
    pub(crate) fn arena_delta(self, after: Self) -> usize {
        after.arena_used.saturating_sub(self.arena_used)
    }

    /// True if `after` introduced any new Optics overflow condition not present in `self`.
    #[inline]
    pub(crate) fn introduced_overflow(self, after: Self) -> bool {
        !after.overflow.is_empty() && after.overflow != self.overflow
    }
}
