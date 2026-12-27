//! Window-local hover hints. Use the widget for hit testing and the pointer for placement.
use super::{layout::text, theme};
use optics_app::ui::{Align, Band, Frame, Input, Insets, MouseButton, PlaceOpts, Rect, Response};
use optics_app::window;
use std::cell::Cell;

const DELAY: f32 = 0.35;
const EDGE: f32 = 8.;
const PAD: f32 = 10.;

#[derive(Default)]
pub(crate) struct Hints {
    candidate: Cell<Option<(u64, String)>>,
    target: Option<u64>,
    elapsed: f32,
    dismissed_at: Option<(f32, f32)>,
}

pub(super) trait Hint {
    fn hint(self, hints: &Hints, text: &str) -> Self;
}

impl Hint for Response {
    fn hint(self, hints: &Hints, text: &str) -> Self {
        if self.hovered && !text.is_empty() {
            // A nested button finishes before the row containing it. Keep its hint.
            let slot = &hints.candidate;
            slot.set(slot.take().or_else(|| Some((self.id, text.to_owned()))));
        }
        self
    }
}

impl Hints {
    pub(super) fn show(&mut self, f: &mut Frame<'_>, input: &Input, scale: f32, above_panel: bool) {
        let candidate = self.candidate.take();
        let busy = [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
            .iter()
            .any(|&b| input.mouse_down(b) || input.mouse_pressed(b) || input.mouse_released(b))
            || input.scroll() != (0., 0.)
            || input.scroll_pixels() != (0., 0.)
            || input.pressed_keys().next().is_some()
            || !input.text().is_empty();
        // A click or Escape should keep the hint dismissed until the pointer moves.
        let cursor = input.cursor();
        if busy {
            self.dismissed_at = Some(cursor);
        } else if self.dismissed_at != Some(cursor) {
            self.dismissed_at = None;
        }
        let Some((id, label)) = candidate.filter(|_| self.dismissed_at.is_none()) else {
            self.target = None;
            return;
        };
        if self.target != Some(id) {
            self.target = Some(id);
            self.elapsed = 0.;
        } else {
            self.elapsed += input.dt();
        }
        if self.elapsed < DELAY {
            window::schedule_wake_ms(((DELAY - self.elapsed) * 1000.).ceil() as u32);
            return;
        }

        let label = label.replace(['\r', '\n'], " ");
        let metrics = f.measure_text(&label, text::SMALL * scale);
        let size = (metrics.width.ceil() + PAD * 2., metrics.height.ceil() + 12.);
        let Some(rect) = position(cursor, input.display_size(), size) else {
            return;
        };
        let p = theme::palette(f);
        let bubble = |f: &mut Frame<'_>| {
            f.row()
                .width(rect.w)
                .height(rect.h)
                .items_center()
                .padding_xy(PAD, 0.)
                .corner_radii(8.)
                .bg(if p.dark { p.layer2 } else { p.dialog_fill })
                .shadow(p.raised_shadow)
                .show(|f| {
                    f.text(&label)
                        .size(text::SMALL)
                        .color(p.text)
                        .max_width(rect.w - PAD * 2.)
                        .ellipsis()
                        .show();
                });
        };
        if above_panel {
            let opts = PlaceOpts {
                band: Band::Tooltip,
                ..PlaceOpts::exact(rect)
            };
            f.place("hover_hint", &opts, bubble);
        } else {
            // Ordinary stack children have no hit region. A click can cross the hint
            // and land on the control underneath it in the same frame.
            f.column()
                .cross(Align::Start)
                .padding(Insets::trbl(rect.y, 0., 0., rect.x))
                .show(bubble);
        }
    }
}

fn position((x, y): (f32, f32), (vw, vh): (f32, f32), (w, h): (f32, f32)) -> Option<Rect> {
    let w = w.min(vw - 2. * EDGE);
    if w <= PAD * 2. || h > vh - 2. * EDGE || !(0.0..vw).contains(&x) || !(0.0..vh).contains(&y) {
        return None;
    }
    let left = if x + 12. + w <= vw - EDGE {
        x + 12.
    } else {
        x - 12. - w
    };
    let top = if y + 20. + h <= vh - EDGE {
        y + 20.
    } else if y - 10. - h >= EDGE {
        y - 10. - h
    } else {
        return None;
    };
    Some(Rect {
        x: left.round().clamp(EDGE, vw - EDGE - w),
        y: top.round().clamp(EDGE, vh - EDGE - h),
        w,
        h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ActiveBackendKind, AppState, ConnectionState, UserAction};
    use optics_app::ui::{A11yRole, Ui};

    #[test]
    fn position_flips_at_edges_and_limits_long_paths() {
        let screen = (440., 320.);
        let size = (180., 30.);
        for (x, y) in [(1., 1.), (439., 1.), (1., 319.), (439., 319.)] {
            let r = position((x, y), screen, size).unwrap();
            assert!(r.x >= EDGE && r.x + r.w <= screen.0 - EDGE);
            assert!(r.y >= EDGE && r.y + r.h <= screen.1 - EDGE);
            assert!(if x < 2. { r.x > x } else { r.x + r.w < x });
            assert!(if y < 2. { r.y > y } else { r.y + r.h < y });
        }
        let wide = position((250., 90.), screen, (2000., 34.)).unwrap();
        assert_eq!((wide.x, wide.w), (EDGE, screen.0 - 2. * EDGE));
        assert!(position((1., 1.), (10., 10.), size).is_none());
    }

    #[test]
    fn extensions_hint_follows_the_pointer_and_passes_clicks_to_connections() {
        const TIP: &str = "Extension marketplace (Ctrl+Shift+X)";
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "ipc".into(),
            },
            ..AppState::default()
        };
        let mut render = |input: &Input| {
            let actions = ui.frame(input, |f| super::super::build(&mut state, f, input));
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
            let nodes = snapshot.accessibility_nodes();
            let bounds = |label: &str, button: bool| {
                nodes
                    .iter()
                    .find(|n| {
                        n.name.as_deref() == Some(label) && (!button || n.role == A11yRole::Button)
                    })
                    .map(|n| n.bounds)
            };
            assert!(ui.stats().overflow.is_empty());
            assert_eq!(ui.stats().duplicate_count, 0);
            (
                bounds("Extensions", true).unwrap(),
                bounds(TIP, false),
                actions,
            )
        };
        let mut input = Input::new((1118., 740.), 0.1);
        let (row, _, _) = render(&input);
        let (x, y) = (row.x + 35., row.y + row.h / 2.);
        input.set_cursor(x, y);
        for _ in 0..4 {
            assert!(render(&input).1.is_none());
        }
        let first = render(&input).1.expect("hint appears after a short dwell");
        assert!(first.x > x && first.y > y);
        input.set_cursor(x + 64., y + 5.);
        let next = render(&input).1.unwrap();
        assert_eq!((next.x - first.x, next.y - first.y), (64., 5.));

        let mut scroll = input.clone();
        scroll.set_scroll_pixels(0., 12.);
        assert!(render(&scroll).1.is_none());
        for _ in 0..6 {
            assert!(render(&input).1.is_none());
        }
        input.set_cursor(x, y);
        for _ in 0..4 {
            assert!(render(&input).1.is_none());
        }
        let next = render(&input).1.unwrap();
        // Jump directly to the row behind the hint and click in a single frame.
        input
            .set_cursor(next.x + 4., next.y + 4.)
            .set_mouse_pressed(MouseButton::Left, true)
            .set_mouse_released(MouseButton::Left, true);
        let (_, hint, actions) = render(&input);
        assert!(hint.is_none());
        assert_eq!(
            actions,
            [UserAction::Discover(
                crate::state::discover::DiscoverAction::Connections
            )]
        );
    }
}
