//! A new thread lives in the editor until the first explicit send.
use super::{
    layout::{LayoutMetrics, text},
    theme,
};
use crate::state::{AppState, ConnectionState, UserAction};
use optics_app::ui::{Align, Color, Frame, Input, Insets, Rect, Style, key, mods};

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    m: &LayoutMetrics,
) -> Option<Rect> {
    let mut anchor = None;
    let p = theme::palette(f);
    let ready = state.active_kind().is_some();
    let needs_provider = state.needs_provider();
    let compact = m.window_h < 610. || state.text_scale > 1.25;
    let waiting = matches!(state.connection, ConnectionState::Connecting { .. })
        || state.opening_draft.is_some();
    let icons = state.icons;
    let mut start = false;
    f.push_id("home");
    f.column()
        .flex(1.)
        .align(Align::Center)
        .items_stretch()
        .gap(6.)
        .show(|f| {
            hero(state, f, m);
            f.spacer(if compact { 8. } else { 16. });
            f.column()
                .items_stretch()
                .gap(10.)
                .padding(Insets::trbl(
                    if state.supports_targets() { 10. } else { 16. },
                    12.,
                    12.,
                    16.,
                ))
                .corner_radii(20.)
                .bg(p.composer_fill)
                .shadow(p.raised_shadow)
                .show(|f| {
                    if state.supports_targets() {
                        f.row().show(|f| {
                            anchor = Some(recipient(state, f, m));
                        });
                    }
                    if ready {
                        let shortcut = !state.modal_open()
                            && !f.has_open_overlay()
                            && input.preedit().is_none()
                            && input.text().is_empty()
                            && matches!(input.mods(), 0 | mods::CTRL | mods::SUPER)
                            && input
                                .pressed_keys()
                                .any(|e| e.key == key::RETURN && !e.repeat);
                        let focus = std::mem::take(&mut state.focus_draft);
                        if focus {
                            f.focus("home_draft");
                        }
                        let field = f
                            .field("home_draft", &mut state.home_draft)
                            .multiline(true)
                            .rows(if compact { 2 } else { 3 })
                            .width(m.dock_w - 32.)
                            .placeholder(
                                if matches!(
                                    state.choices.selected,
                                    crate::state::conversation::Target::Group(_)
                                ) {
                                    "Message the group, or @mention a member…"
                                } else {
                                    "Ask anything…"
                                },
                            )
                            .readonly(waiting || shortcut)
                            .style(
                                Style::new()
                                    .with_font_size(15.)
                                    .with_bg(Color::TRANSPARENT)
                                    .with_padding(0.),
                            )
                            .show();
                        if focus {
                            f.textedit_set_caret(
                                "home_draft",
                                state.home_draft.as_str().len() as u32,
                            );
                        }
                        start = shortcut && (field.focused || input.mods() != 0);
                    } else {
                        f.text(if waiting {
                            "Waiting for a connection…"
                        } else {
                            "Run Nuo on this device or connect to a server."
                        })
                        .size(text::UI)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                    }
                    f.row().items_center().gap(8.).show(|f| {
                        if !waiting && needs_provider {
                            f.push_style(Style::new().with_fg(p.icon_muted));
                            f.icon(icons.chat, 16.);
                            f.pop_style();
                            f.text("Chat").size(text::UI).color(p.muted).show();
                        } else if !waiting
                            && state.is_local()
                            && let Some(model) = state.local_model()
                        {
                            if super::composer::picker(
                                state,
                                f,
                                "draft_model",
                                icons.model,
                                model,
                                "Configure provider and model (Ctrl+M)",
                                (m.dock_w - 140. * state.text_scale).clamp(40., 270.),
                            )
                            .clicked
                            {
                                actions.push(UserAction::OpenModelPicker);
                            }
                        } else if !waiting
                            && !needs_provider
                            && state.active_kind()
                                == Some(crate::state::ActiveBackendKind::LocalDaemon)
                        {
                            let (label, tip) = match &state.plugin_model {
                                Some(route) => (
                                    state
                                        .plugin_model_names
                                        .get(route)
                                        .unwrap_or(&route.1)
                                        .as_str(),
                                    format!("{} / {} (Ctrl+M)", route.0, route.1),
                                ),
                                None => (
                                    "Connections",
                                    "Choose a connection and model (Ctrl+M)".into(),
                                ),
                            };
                            if super::composer::picker(
                                state,
                                f,
                                "discover_model",
                                icons.model,
                                label,
                                &tip,
                                (m.dock_w - 140. * state.text_scale).clamp(40., 400.),
                            )
                            .clicked
                            {
                                actions.push(UserAction::OpenModelPicker);
                            }
                        }
                        super::flex_spacer(f);
                        let label = if state.opening_draft.is_some() {
                            "Opening…"
                        } else if waiting {
                            "Connecting…"
                        } else if !ready {
                            "Choose run mode"
                        } else if needs_provider {
                            "Connect provider"
                        } else {
                            "Send"
                        };
                        let disabled = waiting
                            || (ready
                                && !needs_provider
                                && state.home_draft.as_str().trim().is_empty());
                        let ink = if disabled {
                            p.muted
                        } else if p.dark {
                            p.bg_deep
                        } else {
                            p.bg_base
                        };
                        let (button, ()) = f
                            .row()
                            .id_label("start_session", label)
                            .tooltip(if waiting {
                                ""
                            } else if needs_provider {
                                "Choose a provider and model for new threads"
                            } else if ready {
                                "Send the first message"
                            } else {
                                "Run mode"
                            })
                            .height(34.)
                            .padding_xy(15., 0.)
                            .gap(8.)
                            .items_center()
                            .corner_radii(17.)
                            .bg(if disabled { p.layer2 } else { p.accent })
                            .disabled(disabled)
                            .style(
                                Style::new()
                                    .with_bg_hover(p.accent_hover)
                                    .with_bg_pressed(p.accent_hover),
                            )
                            .show(|f| {
                                f.text(label).size(text::UI).weight(590.).color(ink).show();
                                f.push_style(Style::new().with_fg(ink));
                                if !waiting {
                                    f.icon(
                                        if ready && !needs_provider {
                                            icons.send
                                        } else {
                                            icons.plug
                                        },
                                        16.,
                                    );
                                }
                                f.pop_style();
                            });
                        start |= button.clicked;
                    });
                });
            if ready {
                f.row().items_center().gap(8.).show(|f| {
                    let browse = !waiting
                        && !state.session.unattended
                        && state.session.confinement != Some(false);
                    let label = if m.dock_w / state.text_scale < 400. {
                        "Marketplace"
                    } else {
                        "Browse packages"
                    };
                    let reserved = if browse {
                        f.measure_text(label, text::SMALL * state.text_scale).width + 64.
                    } else {
                        0.
                    };
                    f.column().flex(1.).items_stretch().show(|f| {
                        super::workspace::picker(state, f, actions, m, reserved);
                    });
                    if browse
                        && f.action(label)
                            .icon(icons.extensions)
                            .subtle()
                            .height(30.)
                            .style(Style::new().with_fg(p.muted).with_font_size(text::SMALL))
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::Discover(
                            crate::state::discover::DiscoverAction::Resume,
                        ));
                    }
                });
            }
        });
    if start && !waiting {
        actions.push(if needs_provider {
            UserAction::OpenModelPicker
        } else if ready {
            UserAction::SubmitDraft
        } else {
            UserAction::ToggleConnectionPanel
        });
    }
    f.pop_id();
    anchor
}

fn recipient(state: &mut AppState, f: &mut Frame<'_>, m: &LayoutMetrics) -> Rect {
    let p = theme::palette(f);
    let target = &state.choices.selected;
    let info = state.target_info(target, &state.agents());
    let accessible = format!("Chat with {}", info.label);
    let group = matches!(target, crate::state::conversation::Target::Group(_));
    let width = (m.dock_w - if group { 154. } else { 98. }).max(1.);
    let (button, _) = f
        .row()
        .id_label("conversation_target", &accessible)
        .height(34.0_f32.max(24. * state.text_scale))
        .items_center()
        .gap(7.)
        .padding_xy(7., 0.)
        .corner_radii(9.)
        .disabled(state.opening_draft.is_some())
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            super::identity::recipient_avatar(f, state, target, &info.label);
            f.text(&info.label)
                .size(text::UI)
                .weight(580.)
                .color(p.text)
                .max_width(width)
                .ellipsis()
                .show();
            super::marketplace::glyph(f, state.icons.down, 13., p.muted);
        });
    if info.unavailable {
        f.text(&info.detail)
            .size(text::SMALL)
            .color(p.warning)
            .max_width(m.dock_w - 32.)
            .wrap(true)
            .show();
    }
    if button.clicked {
        state.target_picker = Some(Default::default());
    }
    button.rect
}

fn hero(state: &AppState, f: &mut Frame<'_>, m: &LayoutMetrics) {
    let p = theme::palette(f);
    let compact = m.window_h < 610. || state.text_scale > 1.25;
    let size = if compact { 21. } else { 26. };
    f.column()
        .items_center()
        .gap(if compact { 8. } else { 16. })
        .show(|f| {
            if !compact || m.window_h >= 520. {
                f.icon(state.icons.aurora, if compact { 36. } else { 54. });
            }
            let label = if state.session.pending_room.is_some() {
                "Preparing group…"
            } else if state.active_kind().is_some() {
                "What can I help with?"
            } else {
                "Welcome to Nuo"
            };
            f.text(label).size(size).weight(590.).color(p.text).show();
        });
}

pub fn heading(f: &mut Frame<'_>, state: &mut AppState, m: &LayoutMetrics) {
    f.column()
        .flex(1.)
        .align(Align::End)
        .items_center()
        .gap(16.)
        .show(|f| {
            hero(state, f, m);
            f.spacer(8.);
        });
}
