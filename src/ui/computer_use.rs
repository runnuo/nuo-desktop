//! Human review of the latest Tessera capture and its matching input receipt.
use optics_app::ui::{Align, Color, Frame, Input, Insets, Style, patterns::DialogSize};

use super::{hints::Hint, layout::text, theme};
use crate::state::{
    AppState, UserAction,
    computer_use::{Capture, Click, ComputerUse, InputState, Side, operation},
};

fn review(state: &AppState) -> Option<(&ComputerUse, &Click)> {
    let pending = state.session.pending_permission.as_ref()?;
    let view = state.session.computer.as_ref()?;
    let req = &pending.request;
    if req.elevation
        || operation(&req.tool) != Some("act")
        || state.session.thread_id.as_ref() != Some(&pending.thread_id)
    {
        return None;
    }
    Some((view, view.review(&req.arguments)?))
}

// The marker lives in the same layout stack as the PNG. Scroll, DPI and
// dialog movement apply to both, and the original capture stays untouched.
fn image(
    f: &mut Frame<'_>,
    state: &AppState,
    shot: &Capture,
    click: Option<&Click>,
    max_width: f32,
    max_height: f32,
) {
    let scale = (max_width / shot.width as f32).min(max_height / shot.height as f32);
    let (w, h) = (shot.width as f32 * scale, shot.height as f32 * scale);
    let p = theme::palette(f);
    f.centered(max_width, max_height, |f| {
        f.stack().width(w).height(h).show(|f| {
            if !state.capture_textures.paint(f, &shot.png, w, h) {
                f.centered(w, h, |f| {
                    f.text("Preview unavailable")
                        .size(text::SMALL)
                        .color(p.muted)
                        .max_width(w)
                        .ellipsis()
                        .show();
                });
                return;
            }
            if let Some(point) = click {
                let x = (point.x as f32 + 0.5) * scale;
                let y = (point.y as f32 + 0.5) * scale;
                // Insets clamp negative values. Clip a crosshair at the edges
                // so an off-center ring never points at an adjacent control.
                if x.min(w - x).min(y).min(h - y) < 11. {
                    for (stroke, color) in [
                        (4., Color::rgb(255, 255, 255)),
                        (2., Color::rgb(79, 88, 224)),
                    ] {
                        for (dx, dy) in [(11., stroke / 2.), (stroke / 2., 11.)] {
                            let left = (x - dx).max(0.);
                            let top = (y - dy).max(0.);
                            f.row().padding(Insets::trbl(top, 0., 0., left)).show(|f| {
                                f.row()
                                    .width((x + dx).min(w) - left)
                                    .height((y + dy).min(h) - top)
                                    .bg(color)
                                    .empty();
                            });
                        }
                    }
                    return;
                }
                for (radius, color, stroke) in [
                    (11., Color::rgba(12, 16, 37, 180), 2.),
                    (9., Color::rgb(255, 255, 255), 2.),
                    (7., Color::rgb(79, 88, 224), 2.),
                    (2., Color::rgb(255, 255, 255), 2.),
                ] {
                    f.row()
                        .padding(Insets::trbl(y - radius, 0., 0., x - radius))
                        .show(|f| {
                            f.row()
                                .width(radius * 2.)
                                .height(radius * 2.)
                                .corner_radii(radius)
                                .border(color)
                                .border_width(stroke)
                                .empty();
                        });
                }
            }
        });
    });
}

fn caption(shot: &Capture) -> String {
    format!(
        "Window {}  ·  {} × {}",
        shot.window, shot.width, shot.height
    )
}

/// Return true when a narrow, fully decoded single click replaces generic JSON.
pub(super) fn review_panel(
    f: &mut Frame<'_>,
    state: &AppState,
    width: f32,
    actions: &mut Vec<UserAction>,
) -> bool {
    let Some((view, click)) = review(state) else {
        return false;
    };
    let p = theme::palette(f);
    let shot = &view.before;
    let wide = width >= 545. * state.text_scale;
    let size = if wide { width * 0.53 } else { width - 24. };
    let height = if wide { size * 0.5625 } else { 132. };
    let layout = if wide {
        f.row().items_center()
    } else {
        f.column().cross(Align::Stretch)
    };
    layout.gap(14.).show(|f| {
        let (preview, ()) = f
            .column()
            .id_label("review_preview", "Enlarge capture")
            .width(size)
            .show(|f| image(f, state, shot, Some(click), size, height));
        if preview.hint(&state.hints, "Enlarge capture").clicked {
            actions.push(UserAction::InspectCapture(Side::Before));
        }
        f.column()
            .flex(if wide { 1. } else { 0. })
            .cross(Align::Stretch)
            .gap(6.)
            .show(|f| {
                f.text("Computer use · Tessera")
                    .size(text::SMALL)
                    .weight(590.)
                    .color(p.accent)
                    .show();
                f.text(&click.label())
                    .size(text::H2)
                    .weight(610.)
                    .color(p.text)
                    .wrap(true)
                    .show();
                f.text(&caption(shot))
                    .size(text::SMALL)
                    .color(p.muted)
                    .show();
                f.row().align(Align::Start).show(|f| {
                    if f.action("Enlarge")
                        .subtle()
                        .icon(state.icons.search)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::InspectCapture(Side::Before));
                    }
                });
            });
    });
    true
}

pub(super) fn timeline(
    f: &mut Frame<'_>,
    state: &AppState,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    let Some(view) = &state.session.computer else {
        return;
    };
    if review(state).is_some() {
        return;
    }
    let p = theme::palette(f);
    let pair = view.after.is_some();
    let col = if pair {
        (width - 34.) / 2.
    } else {
        width - 24.
    };
    let h = (col * 0.5625).min(230.);
    f.push_id("computer_use");
    f.column()
        .gap(10.)
        .padding(12.)
        .cross(Align::Stretch)
        .corner_radii(14.)
        .bg(p.layer1)
        .show(|f| {
            f.row().items_center().gap(7.).show(|f| {
                f.push_style(Style::new().with_fg(p.accent));
                f.icon(state.icons.standalone, 18.);
                f.pop_style();
                f.text("Computer use")
                    .size(text::H3)
                    .weight(620.)
                    .color(p.text)
                    .ellipsis()
                    .flex(1.)
                    .show();
                let (status, color) = if view.released {
                    ("Control released", p.success)
                } else if !state.session.is_streaming {
                    ("Release unconfirmed", p.warning)
                } else {
                    ("Tessera", p.muted)
                };
                f.text(status)
                    .size(text::SMALL)
                    .weight(560.)
                    .color(color)
                    .show();
                if f.icon_action("dismiss", state.icons.close)
                    .subtle()
                    .size(24., 24.)
                    .show()
                    .hint(&state.hints, "Dismiss screenshots")
                    .clicked
                {
                    actions.push(UserAction::DismissCaptures);
                }
            });
            f.row().gap(10.).show(|f| {
                for (side, shot, label) in [
                    (
                        Side::Before,
                        Some(&view.before),
                        if pair { "Before" } else { "Capture" },
                    ),
                    (Side::After, view.after.as_ref(), "After"),
                ] {
                    let Some(shot) = shot else { continue };
                    let (button, ()) = f
                        .column()
                        .id_label(label, label)
                        .width(col)
                        .gap(5.)
                        .corner_radii(8.)
                        .style(Style::new().with_bg_hover(p.hover))
                        .show(|f| {
                            let click = if side == Side::Before {
                                view.marker()
                            } else {
                                None
                            };
                            image(f, state, shot, click, col, h);
                            f.row().items_center().width(col).gap(6.).show(|f| {
                                f.text(label)
                                    .size(text::SMALL)
                                    .weight(560.)
                                    .color(p.muted)
                                    .show();
                                super::flex_spacer(f);
                                if col > 215. * state.text_scale {
                                    f.text(&format!("{} × {}", shot.width, shot.height))
                                        .size(text::MICRO)
                                        .color(p.faint)
                                        .show();
                                }
                                f.push_style(Style::new().with_fg(p.icon_muted));
                                f.icon(state.icons.search, 14.);
                                f.pop_style();
                            });
                        });
                    if button.hint(&state.hints, "Enlarge capture").clicked {
                        actions.push(UserAction::InspectCapture(side));
                    }
                }
            });
            let (action, color) = match &view.input {
                InputState::Captured => ("Captured".into(), p.muted),
                InputState::Proposed(_, click) => {
                    (format!("Requested · {}", click.label()), p.accent)
                }
                InputState::Sent(click) => (format!("Dispatched · {}", click.label()), p.text),
                InputState::Denied => ("Input denied".into(), p.danger),
                InputState::Unconfirmed => (
                    "Input unconfirmed · Check the window before retrying".into(),
                    p.warning,
                ),
            };
            f.text(&format!("Window {}   ·   {action}", view.before.window))
                .size(text::UI)
                .color(color)
                .max_width(width - 24.)
                .wrap(true)
                .show();
            if !view.released && !state.session.is_streaming {
                f.text("To take back a mirrored window, open Overview in the target Tessera session and drag the mirror to Physical desktop.")
                    .size(text::SMALL).color(p.muted).max_width(width - 24.).wrap(true).show();
            }
        });
    f.pop_id();
}

pub(super) fn detail(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let Some(side) = state.session.computer.as_ref().and_then(|v| v.detail) else {
        return;
    };
    let p = theme::palette(f);
    let (w, h) = input.display_size();
    let size = DialogSize::new((w - 48.).min(1440.), (h - 48.).min(980.));
    let out = super::overlays::dialog(
        f,
        input,
        "inspect_capture",
        "Computer use",
        size,
        state,
        |f, state| {
            let Some(view) = &state.session.computer else {
                return;
            };
            let (shot, click) = match (&view.after, side) {
                (Some(after), Side::After) => (after, None),
                _ => (&view.before, view.marker()),
            };
            image(f, state, shot, click, size.width - 32., size.height - 124.);
            f.row().items_center().gap(8.).show(|f| {
                if view.after.is_some() {
                    for (s, label) in [(Side::Before, "Before"), (Side::After, "After")] {
                        let tab = f.action(label).height(30.);
                        if (if side == s {
                            tab.primary()
                        } else {
                            tab.subtle()
                        })
                        .show()
                        .clicked
                        {
                            actions.push(UserAction::InspectCapture(s));
                        }
                    }
                }
                let label = match click {
                    Some(c) => format!("{}  ·  {}", caption(shot), c.label()),
                    None => caption(shot),
                };
                f.text(&label)
                    .size(text::UI)
                    .color(p.muted)
                    .flex(1.)
                    .ellipsis()
                    .show();
            });
        },
    );
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::CloseTopOverlay);
    }
}
