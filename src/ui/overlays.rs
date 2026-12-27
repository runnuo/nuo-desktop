//! Overlay surfaces: docked security checkpoints, modal dialogs (settings,
//! model picker, connections, plugins), and the command palette.

mod connection;
mod discover;
mod local_provider;
mod mcp;
mod plugins;
use optics_app::ui::patterns::{DialogSize, Palette as CommandPalette, PaletteCommand};
use optics_app::ui::{
    Align, Band, Color, FontFamily, Frame, Input, Insets, LayoutOpts, PlaceMode, PlaceOpts, Rect,
    Style,
};
use optics_app::window::FileDialog;

use crate::state::reducer;
use crate::state::session_view::{ModelOption, transcript_markdown};
use crate::state::settings::{AccentChoice, SettingsTab, ThemeMode};
use crate::state::{AppState, ConnectionState, ShellCommand, UserAction};
use crate::ui::hints::Hint;
use crate::ui::icons::IconSet;
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

/// Inset controls keep a stable fill as the pointer moves between fields.
pub(super) fn field_style(p: &Palette) -> Style {
    Style::new()
        .with_bg(p.field_fill)
        .with_bg_hover(Color::TRANSPARENT)
        .with_border_width(0.)
        .with_corner_radius(9.)
        .with_padding(10.)
}

fn permission_details(f: &mut Frame<'_>, request: &nuo_protocol::PermissionRequest, width: f32) {
    let p = theme::palette(f);
    let tessera = crate::state::computer_use::operation(&request.tool);
    let title = if let Some(title) = crate::state::computer_use::label(&request.tool) {
        format!("Tessera · {title}")
    } else if request.label.is_empty() {
        request.tool.clone()
    } else {
        request.label.clone()
    };
    f.text(&title)
        .size(text::H3)
        .weight(600.0)
        .color(p.text)
        .max_width(width - 48.0)
        .wrap(true)
        .show();
    let description = match tessera {
        Some("reset") => {
            "Returns transferred windows and stops apps launched in the Tessera domain."
        }
        Some("act") => {
            "No matching click preview. Review the exact input and target before allowing."
        }
        Some("capture") => "The model will receive an image of the selected Tessera workspace.",
        _ => &request.description,
    };
    if !description.is_empty() {
        f.text(description)
            .size(text::UI)
            .color(p.muted)
            .max_width(width - 48.)
            .wrap(true)
            .show();
    }
    let mut arguments = request.arguments.clone();
    if tessera == Some("act") {
        arguments = serde_json::from_str::<serde_json::Value>(&arguments)
            .ok()
            .and_then(|mut v| {
                v.as_object_mut()?.remove("observation_token");
                Some(v.to_string())
            })
            .unwrap_or_else(|| "Invalid input request".into());
    }
    if !(arguments.trim().is_empty() || tessera.is_some() && arguments.trim() == "{}") {
        f.column()
            .cross(Align::Stretch)
            .padding(8.0)
            .bg(p.code_bg)
            .corner_radii(metric::RADIUS)
            .show(|f| {
                let render = |f: &mut Frame<'_>| {
                    f.text(&arguments)
                        .family(FontFamily::Mono)
                        .size(text::SMALL)
                        .color(p.muted)
                        .max_width(width - 48.)
                        .wrap(true)
                        .show();
                };
                if tessera.is_some() && arguments.len() > 128 {
                    f.scroll_area("tessera_args").height(84.).show(render);
                } else {
                    render(f);
                }
            });
    }
    if !request.scope.is_empty() {
        f.text(&format!("Scope · {}", request.scope))
            .size(text::SMALL)
            .color(p.faint)
            .max_width(width - 48.0)
            .wrap(true)
            .show();
    }
}

/// Docked security checkpoints (permission / ask-user / stdin) above the composer.
pub fn checkpoints(
    width: f32,
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    if let Some(perm) = &state.session.pending_permission {
        f.push_id("permission_overlay");
        f.push_id(&perm.request.id);
        f.column()
            .cross(Align::Stretch)
            .gap(8.0)
            .padding(12.0)
            .bg(p.composer_fill)
            .corner_radii(metric::RADIUS_LG)
            .shadow(p.raised_shadow)
            .show(|f| {
                f.row().items_center().gap(6.0).show(|f| {
                    f.text("●").size(7.0).color(p.warning).show();
                    f.text(if perm.request.elevation {
                        "Elevated permission required"
                    } else {
                        "Permission required"
                    })
                    .size(text::SMALL)
                    .weight(530.0)
                    .color(p.warning)
                    .show();
                    if let Some(origin) = &perm.request.origin {
                        f.text(origin)
                            .size(text::MICRO)
                            .color(p.faint)
                            .ellipsis()
                            .show();
                    }
                });
                let tessera = crate::state::computer_use::operation(&perm.request.tool);
                if !super::computer_use::review_panel(f, state, width, actions) {
                    permission_details(f, &perm.request, width);
                }
                let approve = if tessera == Some("reset") && !perm.request.elevation {
                    "Release control"
                } else {
                    "Allow once"
                };
                f.row().items_center().gap(6.0).show(|f| {
                    if f.action(approve)
                        .id("perm_allow_once")
                        .primary()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ResolvePermission {
                            thread_id: perm.thread_id.clone(),
                            request_id: perm.request.id.clone(),
                            decision: nuo_protocol::PermissionDecision::Once,
                        });
                    }
                    if tessera.is_none()
                        && f.action("Allow session")
                            .id("perm_allow_session")
                            .height(metric::ROW)
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::ResolvePermission {
                            thread_id: perm.thread_id.clone(),
                            request_id: perm.request.id.clone(),
                            decision: nuo_protocol::PermissionDecision::Session,
                        });
                    }
                    if tessera.is_none()
                        && !perm.request.one_off
                        && !perm.request.elevation
                        && f.action("Allow always")
                            .id("perm_allow_always")
                            .height(metric::ROW)
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::ResolvePermission {
                            thread_id: perm.thread_id.clone(),
                            request_id: perm.request.id.clone(),
                            decision: nuo_protocol::PermissionDecision::Always,
                        });
                    }
                    super::flex_spacer(f);
                    if tessera.is_some()
                        && state.session.is_streaming
                        && f.action("Stop turn")
                            .id("stop_tessera_turn")
                            .icon(state.icons.stop)
                            .subtle()
                            .height(metric::ROW)
                            .show()
                            .hint(
                                &state.hints,
                                "Stop the agent. Tessera may still hold the window.",
                            )
                            .clicked
                    {
                        actions.push(UserAction::InterruptRound);
                    }
                    if f.action("Deny")
                        .id("perm_deny")
                        .subtle()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ResolvePermission {
                            thread_id: perm.thread_id.clone(),
                            request_id: perm.request.id.clone(),
                            decision: nuo_protocol::PermissionDecision::Reject,
                        });
                    }
                });
            });
        f.pop_id();
        f.pop_id();
    }

    if let Some(pending) = state.session.pending_question.clone() {
        f.push_id("ask_user_overlay");
        f.column()
            .cross(Align::Stretch)
            .gap(8.0)
            .padding(12.0)
            .bg(p.composer_fill)
            .corner_radii(metric::RADIUS_LG)
            .shadow(p.raised_shadow)
            .show(|f| {
                f.row().items_center().gap(6.0).show(|f| {
                    f.text("●").size(7.0).color(p.accent).show();
                    f.text("Question")
                        .size(text::SMALL)
                        .weight(530.0)
                        .color(p.muted)
                        .show();
                    if let Some(origin) = &pending.request.origin {
                        f.text(origin)
                            .size(text::MICRO)
                            .color(p.faint)
                            .ellipsis()
                            .show();
                    }
                });
                for (q_idx, q) in pending.request.questions.iter().enumerate() {
                    f.push_id_int(q_idx as i64);
                    if let Some(header) = &q.header {
                        f.text(header)
                            .size(text::MICRO)
                            .weight(530.0)
                            .color(p.muted)
                            .show();
                    }
                    f.text(&q.question)
                        .size(text::H3)
                        .weight(600.0)
                        .color(p.text)
                        .max_width(width - 48.0)
                        .wrap(true)
                        .show();
                    if q.multi_select {
                        f.text("Select one or more")
                            .size(text::MICRO)
                            .color(p.faint)
                            .show();
                    }
                    let chosen = pending.selected.get(q_idx);
                    f.column().cross(Align::Stretch).gap(4.0).show(|f| {
                        for (opt_idx, opt) in q.options.iter().enumerate() {
                            f.push_id_int(opt_idx as i64);
                            let selected = chosen.is_some_and(|list| list.contains(&opt.label));
                            if option_row(
                                width,
                                f,
                                &p,
                                "question_option",
                                &opt.label,
                                opt.description.as_deref().unwrap_or(""),
                                selected,
                            ) {
                                actions.push(UserAction::ToggleQuestionOption {
                                    question_idx: q_idx,
                                    option_label: opt.label.clone(),
                                    multi_select: q.multi_select,
                                });
                            }
                            f.pop_id();
                        }
                    });
                    f.pop_id();
                }
                f.row().items_center().gap(6.0).show(|f| {
                    if f.action("Submit")
                        .id("question_submit")
                        .primary()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::SubmitQuestion);
                    }
                });
            });
        f.pop_id();
    }

    if let Some(stdin_req) = state.session.pending_stdin.clone() {
        f.push_id("stdin_overlay");
        f.column()
            .cross(Align::Stretch)
            .gap(8.0)
            .padding(12.0)
            .bg(p.composer_fill)
            .corner_radii(metric::RADIUS_LG)
            .shadow(p.raised_shadow)
            .show(|f| {
                f.text("Input required")
                    .size(text::SMALL)
                    .weight(530.0)
                    .color(p.warning)
                    .show();
                f.text(&stdin_req.request.prompt)
                    .size(text::H3)
                    .weight(600.0)
                    .color(p.text)
                    .max_width(width - 48.0)
                    .wrap(true)
                    .show();
                if !stdin_req.request.command.is_empty() {
                    f.text(&format!("$ {}", stdin_req.request.command))
                        .family(FontFamily::Mono)
                        .size(text::SMALL)
                        .color(p.muted)
                        .max_width(width - 48.0)
                        .wrap(true)
                        .show();
                }
                f.row().gap(6.0).items_center().show(|f| {
                    f.field("stdin_input", &mut state.stdin_reply_buf)
                        .password(stdin_req.request.secret)
                        .placeholder("Type input…")
                        .height(30.0)
                        .style(
                            Style::new()
                                .with_bg(p.field_fill)
                                .with_border_width(0.)
                                .with_padding(6.0),
                        )
                        .flex(1.0)
                        .show();
                    if f.action("Send")
                        .id("stdin_send")
                        .primary()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        let text = state.stdin_reply_buf.as_str().into_owned();
                        actions.push(UserAction::SubmitStdin(text));
                    }
                    if f.action("Cancel")
                        .id("stdin_cancel")
                        .subtle()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::CancelStdin);
                    }
                });
            });
        f.pop_id();
    }
}

fn option_row(
    width: f32,
    f: &mut Frame<'_>,
    p: &Palette,
    id: &str,
    label: &str,
    description: &str,
    selected: bool,
) -> bool {
    let a11y = if description.is_empty() {
        label.to_string()
    } else {
        format!("{label} — {description}")
    };
    let (resp, ()) = f
        .row()
        .id_label(id, &a11y)
        .cross(Align::Start)
        .gap(8.0)
        .padding_xy(10.0, 7.0)
        .corner_radii(metric::RADIUS)
        .bg(if selected {
            p.selection
        } else {
            Color::TRANSPARENT
        })
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.text(if selected { "●" } else { "○" })
                .size(if selected { 7.0 } else { text::SMALL })
                .color(if selected { p.accent } else { p.faint })
                .show();
            f.column()
                .cross(Align::Stretch)
                .gap(2.0)
                .flex(1.0)
                .show(|f| {
                    f.text(label)
                        .size(text::UI)
                        .weight(530.0)
                        .color(p.text)
                        .show();
                    if !description.is_empty() {
                        f.text(description)
                            .size(text::SMALL)
                            .color(p.muted)
                            .max_width(width - 80.0)
                            .wrap(true)
                            .show();
                    }
                });
        });
    resp.clicked
}

/// Render all modal dialogs and the command palette.
pub fn modals(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    if let Some(id) = &state.pending_delete {
        let title = state
            .threads
            .iter()
            .find(|t| &t.id == id)
            .map_or(id.as_str(), |t| t.title.as_str());
        delete_confirmation(f, input, title, actions);
        return;
    }
    if state.discover.modal() {
        discover::show(state, f, input, actions);
        return;
    }
    super::computer_use::detail(state, f, input, actions);
    if state.show_model_picker {
        if state.is_local() {
            local_provider::show(state, f, input, actions);
        } else {
            model_picker_modal(state, f, input, actions);
        }
    }
    if state.session.mcp_panel.is_some() {
        mcp::modal(state, f, input, actions);
    }
    if state.settings_open {
        settings_modal(state, f, input, actions);
    }
    if state.show_connection_panel {
        connection::show(state, f, input, actions);
    }
    if state.show_plugins_drawer {
        plugins::modal(state, f, input, actions);
    }
    palette(state, f, input, actions);
}

fn delete_confirmation(
    f: &mut Frame<'_>,
    input: &Input,
    title: &str,
    actions: &mut Vec<UserAction>,
) {
    use optics_app::ui::{TextSpan, key, mods};
    let p = theme::palette(f);
    let mut chars = title.trim().chars();
    let mut name = chars
        .by_ref()
        .take(48)
        .collect::<String>()
        .replace(char::is_whitespace, " ");
    if name.is_empty() {
        name.push_str("Untitled thread");
    } else if chars.next().is_some() {
        name.push('…');
    }
    // An intrinsic height keeps the buttons below wrapped names at every text scale.
    modal_surface(
        f,
        input,
        "delete_confirmation",
        DialogSize::new(368., 0.),
        |f, width| {
            f.column()
                .padding(4.)
                .gap(20.)
                .cross(Align::Stretch)
                .show(|f| {
                    f.column().gap(8.).cross(Align::Stretch).show(|f| {
                        f.text("Delete thread?")
                            .size(text::H2)
                            .weight(620.)
                            .color(p.text)
                            .show();
                        f.rich_text(&[
                            TextSpan::new(&format!("“{name}”"))
                                .weight(550.)
                                .color(p.text),
                            TextSpan::new(
                                " will be permanently deleted, including all messages and drafts.",
                            ),
                        ])
                        .size(text::UI)
                        .color(p.muted)
                        .max_width((width - 8.).max(1.))
                        .wrap(true)
                        .show();
                    });
                    f.row().align(Align::End).gap(8.).show(|f| {
                        let button = Style::new().with_padding(14.).with_border_width(0.);
                        let cancel = f
                            .action("Cancel")
                            .id("cancel")
                            .style(button.with_bg(p.layer2).with_bg_hover(p.layer3))
                            .show();
                        let delete = f
                            .action("Delete")
                            .id("confirm")
                            .primary()
                            .style(button.with_accent(p.danger))
                            .show();
                        if cancel.clicked {
                            actions.push(UserAction::CloseTopOverlay);
                        } else if delete.clicked {
                            actions.push(UserAction::ConfirmDelete);
                        }
                        // Start on the safe action and keep keyboard focus inside the dialog.
                        if !cancel.focused && !delete.focused {
                            f.focus("cancel");
                        }
                        if input.pressed_keys().any(|event| event.key == key::TAB) {
                            let back = input.mods() & mods::SHIFT != 0;
                            if (back && cancel.focused) || (!back && delete.focused) {
                                f.consume_key(key::TAB);
                                f.focus(if back { "confirm" } else { "cancel" });
                            }
                        }
                    });
                });
        },
    );
}

pub(super) fn dialog<R>(
    f: &mut Frame<'_>,
    input: &Input,
    id: &str,
    title: &str,
    size: DialogSize,
    state: &mut AppState,
    body: impl FnOnce(&mut Frame<'_>, &mut AppState) -> R,
) -> Option<(bool, R)> {
    let p = theme::palette(f);
    modal_surface(f, input, id, size, |f, _| {
        let mut close = false;
        f.row().items_center().gap(8.).show(|f| {
            f.text(title)
                .size(18.)
                .weight(620.)
                .color(p.text)
                .flex(1.)
                .ellipsis()
                .show();
            close = f
                .icon_action("close", state.icons.close)
                .subtle()
                .size(30., 30.)
                .show()
                .hint(&state.hints, "Close")
                .clicked;
        });
        (close, body(f, state))
    })
}

// Place the scrim immediately before its panel. Both must sit above the
// workbench so background controls cannot receive a dismissal click.
fn modal_scrim(viewport: Rect, bg: Color) -> PlaceOpts {
    PlaceOpts {
        band: Band::Modal,
        interactive: true,
        layout: LayoutOpts {
            bg,
            ..Default::default()
        },
        ..PlaceOpts::exact(viewport)
    }
}

fn modal_surface<R>(
    f: &mut Frame<'_>,
    input: &Input,
    id: &str,
    size: DialogSize,
    body: impl FnOnce(&mut Frame<'_>, f32) -> R,
) -> Option<R> {
    let p = theme::palette(f);
    let (w, h) = input.display_size();
    let viewport = Rect { x: 0., y: 0., w, h };
    f.push_id(id);
    f.place("scrim", &modal_scrim(viewport, p.scrim), |_| {});
    let surface = PlaceOpts {
        band: Band::Modal,
        mode: PlaceMode::Centered,
        bounds: viewport,
        interactive: true,
        layout: LayoutOpts {
            width: size.width.min((w - 32.).max(160.)),
            height: size.height.min((h - 32.).max(120.)),
            gap: 10.,
            padding: 16.0.into(),
            cross: Align::Stretch,
            bg: p.dialog_fill,
            corner_radii: 18.0.into(),
            shadow: p.overlay_shadow,
            ..Default::default()
        },
        ..Default::default()
    };
    let padding = surface.layout.padding;
    let content_width = surface.layout.width - padding.left - padding.right;
    let result = f.place("surface", &surface, |f| body(f, content_width));
    f.pop_id();
    result
}

fn palette(state: &mut AppState, f: &mut Frame<'_>, input: &Input, actions: &mut Vec<UserAction>) {
    if !state.palette.open {
        return;
    }
    let (w, h) = input.display_size();
    let scrim = modal_scrim(Rect { x: 0., y: 0., w, h }, theme::palette(f).scrim);
    let dismiss = f
        .place("command_scrim", &scrim, |f| {
            f.row()
                .id_label("dismiss_commands", "Dismiss commands")
                .style(
                    Style::new()
                        .with_bg_hover(Color::TRANSPARENT)
                        .with_bg_pressed(Color::TRANSPARENT),
                )
                .width(w)
                .height(h)
                .show(|_| {})
                .0
                .clicked
        })
        .unwrap_or(false);
    let commands = reducer::palette_commands(state);
    let icons = state.icons;
    let items: Vec<PaletteCommand> = commands
        .iter()
        .map(|cmd| {
            let icon = match cmd {
                ShellCommand::NewThread => icons.compose,
                ShellCommand::RefreshThreads => icons.refresh,
                ShellCommand::ToggleSidebar => icons.sidebar,
                ShellCommand::ToggleInspector | ShellCommand::SelectInspector(_) => icons.panel,
                ShellCommand::OpenSettings => icons.settings,
                ShellCommand::OpenModelPicker => icons.model,
                ShellCommand::OpenConnection => icons.client,
                ShellCommand::OpenProviderConnections => icons.plug,
                ShellCommand::OpenExtensions => icons.extensions,
                ShellCommand::OpenPlugins | ShellCommand::OpenMcp => icons.plug,
                ShellCommand::ToggleFind => icons.search,
                ShellCommand::CopyTranscript => icons.copy,
                ShellCommand::ExportTranscript => icons.export,
                ShellCommand::InterruptRound => icons.stop,
                ShellCommand::CloseTab => icons.close,
                ShellCommand::ReopenClosedTab => icons.history,
                ShellCommand::CycleTheme | ShellCommand::SelectTheme(_) => icons.theme,
                ShellCommand::SelectAccent(_) => icons.dot,
                ShellCommand::OpenThread { .. } => icons.chat,
            };
            let mut item = PaletteCommand::new(cmd.label()).icon(icon);
            if let Some(hint) = cmd.hint() {
                item = item.hint(hint);
            }
            item
        })
        .collect();
    let palette = CommandPalette::new("command_palette")
        .label("Command palette")
        .placeholder("Search threads and commands…")
        .empty_text("No matching commands")
        .width(520_f32.min((w - 32.).max(160.)))
        .max_height(380_f32.min((h * 0.8).max(140.)));
    let mut open = state.palette.open;
    let result = palette.show(f, &items, &mut open, &mut state.palette.query);
    if let Ok(index) = usize::try_from(result.activated)
        && let Some(command) = commands.into_iter().nth(index)
    {
        actions.push(UserAction::RunCommand(command));
    } else if dismiss || !result.open {
        actions.push(UserAction::CloseTopOverlay);
    }
}

fn model_picker_modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let current_provider = state.session.provider.clone();
    let current_model = state.session.model.clone();
    let models = state.session.available_models.clone();
    let out = dialog(
        f,
        input,
        "model_picker_modal",
        "Model",
        DialogSize::LARGE,
        state,
        |f, state| {
            let p = theme::palette(f);
            f.row().items_center().gap(6.0).show(|f| {
                f.row()
                    .height(34.0)
                    .flex(1.0)
                    .items_center()
                    .gap(6.0)
                    .padding_xy(8.0, 0.0)
                    .bg(p.field_fill)
                    .corner_radii(metric::RADIUS)
                    .show(|f| {
                        f.push_style(Style::new().with_fg(p.icon_muted));
                        f.icon(icons.search, 14.0);
                        f.pop_style();
                        f.field("model_search", &mut state.model_search_buf)
                            .placeholder("Search models…")
                            .height(28.0)
                            .style(
                                Style::new()
                                    .with_bg(Color::TRANSPARENT)
                                    .with_border_width(0.0)
                                    .with_padding(0.0),
                            )
                            .flex(1.0)
                            .show();
                    });
                if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon)
                    && super::connections::icon_button(
                        f,
                        "Manage provider connections",
                        icons.plug,
                        &p,
                        false,
                    )
                    .hint(&state.hints, "Manage provider connections")
                    .clicked
                {
                    actions.push(UserAction::Discover(
                        crate::state::discover::DiscoverAction::Connections,
                    ));
                }
                if f.icon_action("model_refresh", icons.refresh)
                    .subtle()
                    .size(30.0, metric::ROW)
                    .show()
                    .hint(&state.hints, "Refresh models")
                    .clicked
                {
                    actions.push(UserAction::RefreshProviderModels);
                }
            });
            let query = state.model_search_buf.as_str().trim().to_lowercase();
            let filtered: Vec<ModelOption> = models
                .iter()
                .filter(|m| {
                    query.is_empty()
                        || m.provider_name.to_lowercase().contains(&query)
                        || m.provider.to_lowercase().contains(&query)
                        || m.model.to_lowercase().contains(&query)
                        || m.display_name.to_lowercase().contains(&query)
                })
                .cloned()
                .collect();
            f.scroll_area("model_list_scroll").flex(1.0).show(|f| {
                f.column().cross(Align::Stretch).gap(2.0).show(|f| {
                    if filtered.is_empty() {
                        let message = if !models.is_empty() {
                            "No matching models. Try a different search."
                        } else if state.session.thread_id.is_none() {
                            "Open a thread to load its provider catalog."
                        } else {
                            "No models available. Refresh the catalog or check your connection."
                        };
                        f.text(message)
                            .size(text::UI)
                            .color(p.muted)
                            .wrap(true)
                            .show();
                        return;
                    }
                    let mut last_provider = String::new();
                    for (idx, opt) in filtered.iter().enumerate() {
                        f.push_id_int(idx as i64);
                        if opt.provider != last_provider {
                            f.row().padding_xy(4.0, 4.0).show(|f| {
                                f.text(&opt.provider_name)
                                    .size(text::MICRO)
                                    .weight(530.0)
                                    .color(p.faint)
                                    .show();
                            });
                            last_provider = opt.provider.clone();
                        }
                        let active = opt.provider == current_provider && opt.model == current_model;
                        let (resp, fav_clicked) = f
                            .row()
                            .id_label(
                                "model_row",
                                &format!("{} {}", opt.provider_name, opt.display_name),
                            )
                            .height(32.0)
                            .padding_xy(8.0, 0.0)
                            .gap(8.0)
                            .items_center()
                            .corner_radii(metric::RADIUS)
                            .bg(if active {
                                p.selection
                            } else {
                                Color::TRANSPARENT
                            })
                            .style(
                                Style::new()
                                    .with_bg_hover(p.hover)
                                    .with_bg_pressed(p.pressed),
                            )
                            .show(|f| {
                                f.column()
                                    .cross(Align::Stretch)
                                    .gap(1.0)
                                    .flex(1.0)
                                    .show(|f| {
                                        let label = if opt.display_name != opt.model {
                                            format!("{}  {}", opt.display_name, opt.model)
                                        } else {
                                            opt.model.clone()
                                        };
                                        f.text(&label)
                                            .size(text::UI)
                                            .weight(if active { 530.0 } else { 440.0 })
                                            .color(p.text)
                                            .ellipsis()
                                            .show();
                                        let mut meta = Vec::new();
                                        if let Some(effort) = &opt.effort {
                                            meta.push(format!("effort {effort}"));
                                        }
                                        if let Some(thinking) = opt.thinking {
                                            meta.push(
                                                if thinking { "thinking" } else { "no thinking" }
                                                    .to_string(),
                                            );
                                        }
                                        if !opt.key_ready {
                                            meta.push("no key".to_string());
                                        }
                                        if !meta.is_empty() {
                                            f.text(&meta.join(" · "))
                                                .size(text::MICRO)
                                                .color(p.faint)
                                                .ellipsis()
                                                .show();
                                        }
                                    });
                                f.icon_action("model_favorite", icons.star)
                                    .active(opt.favorite)
                                    .subtle()
                                    .size(24.0, 24.0)
                                    .show()
                                    .hint(
                                        &state.hints,
                                        if opt.favorite {
                                            "Remove favorite"
                                        } else {
                                            "Favorite"
                                        },
                                    )
                                    .clicked
                            });
                        if fav_clicked {
                            actions.push(UserAction::ToggleFavorite(opt.model.clone()));
                        } else if resp.clicked {
                            actions.push(UserAction::SwitchModel {
                                provider: opt.provider.clone(),
                                model: opt.model.clone(),
                            });
                        }
                        f.pop_id();
                    }
                });
            });
        },
    );
    if let Some((close_clicked, _)) = out
        && close_clicked
    {
        actions.push(UserAction::CloseModelPicker);
    }
}

fn settings_modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let current_tab = state.settings_tab;
    let out = dialog(
        f,
        input,
        "settings_modal",
        "Settings",
        DialogSize::XLARGE,
        state,
        |f, state| {
            let p = theme::palette(f);
            f.row().flex(1.0).cross(Align::Stretch).gap(14.0).show(|f| {
                // Left navigation
                f.column()
                    .width(156.0)
                    .cross(Align::Stretch)
                    .gap(4.0)
                    .padding(Insets::trbl(0.0, 10.0, 0.0, 0.0))
                    .show(|f| {
                        for tab in SettingsTab::ALL {
                            let active = tab == current_tab;
                            let (resp, ()) = f
                                .row()
                                .id_label(settings_tab_id(tab), tab.label())
                                .height(metric::ROW)
                                .padding_xy(8.0, 0.0)
                                .corner_radii(metric::RADIUS)
                                .bg(if active { p.layer2 } else { Color::TRANSPARENT })
                                .style(
                                    Style::new()
                                        .with_bg_hover(p.hover)
                                        .with_bg_pressed(p.pressed),
                                )
                                .show(|f| {
                                    f.text(tab.label())
                                        .size(text::UI)
                                        .weight(if active { 530.0 } else { 440.0 })
                                        .color(if active { p.text } else { p.muted })
                                        .show();
                                });
                            if resp.clicked {
                                actions.push(UserAction::SelectSettingsTab(tab));
                            }
                        }
                    });

                // Right content
                f.scroll_area("settings_scroll").flex(1.0).show(|f| {
                    f.column()
                        .cross(Align::Stretch)
                        .gap(12.0)
                        .padding(Insets::trbl(0.0, 2.0, 4.0, 0.0))
                        .show(|f| {
                            f.text(current_tab.label())
                                .size(text::H2)
                                .weight(600.0)
                                .color(p.text)
                                .show();
                            match current_tab {
                                SettingsTab::Appearance => settings_appearance(state, f, actions),
                                SettingsTab::General => settings_general(state, f, actions),
                                SettingsTab::Providers => {
                                    settings_providers(state, f, actions, icons)
                                }
                                SettingsTab::Plugins => plugins::settings(state, f, actions),
                                SettingsTab::Shortcuts => settings_shortcuts(f),
                                SettingsTab::About => settings_about(state, f),
                            }
                        });
                });
            });
        },
    );
    if let Some((close_clicked, _)) = out
        && close_clicked
    {
        actions.push(UserAction::CloseSettings);
    }
}

fn settings_tab_id(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Appearance => "settings_tab_appearance",
        SettingsTab::General => "settings_tab_general",
        SettingsTab::Providers => "settings_tab_providers",
        SettingsTab::Plugins => "settings_tab_plugins",
        SettingsTab::Shortcuts => "settings_tab_shortcuts",
        SettingsTab::About => "settings_tab_about",
    }
}

fn settings_appearance(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let modes = ["Auto", "Dark", "Light"];
    let mut mode_idx = match state.theme_mode {
        ThemeMode::System => 0usize,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
    };
    if f.setting_segmented(
        "setting_theme_mode",
        "Color scheme",
        "Follow the desktop preference or force light or dark.",
        &mut mode_idx,
        &modes,
    ) {
        let mode = match mode_idx {
            1 => ThemeMode::Dark,
            2 => ThemeMode::Light,
            _ => ThemeMode::System,
        };
        actions.push(UserAction::SetThemeMode(mode));
    }

    let p = theme::palette(f);
    f.column().cross(Align::Stretch).gap(4.0).show(|f| {
        f.text("Accent color")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        f.text("Tint links, focus rings, and active indicators.")
            .size(text::SMALL)
            .color(p.muted)
            .show();
        f.row().gap(4.0).show(|f| {
            for accent in AccentChoice::ALL {
                let active = accent == state.accent;
                let swatch = theme::Palette::for_mode(
                    if p.dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    },
                    p.dark,
                    accent,
                )
                .accent;
                let (resp, ()) = f
                    .row()
                    .id_label(accent_id(accent), accent.label())
                    .height(metric::ROW)
                    .padding_xy(8.0, 0.0)
                    .gap(6.0)
                    .items_center()
                    .corner_radii(metric::RADIUS)
                    .bg(if active { p.layer2 } else { Color::TRANSPARENT })
                    .style(
                        Style::new()
                            .with_bg_hover(p.hover)
                            .with_bg_pressed(p.pressed),
                    )
                    .show(|f| {
                        f.column()
                            .width(10.0)
                            .height(10.0)
                            .bg(swatch)
                            .corner_radii(5.0)
                            .show(|_| {});
                        f.text(accent.label())
                            .size(text::UI)
                            .weight(if active { 530.0 } else { 440.0 })
                            .color(if active { p.text } else { p.muted })
                            .show();
                    });
                if resp.clicked {
                    actions.push(UserAction::SetAccent(accent));
                }
            }
        });
    });

    let mut scale = state.text_scale;
    let opts = optics_app::ui::SliderOpts {
        step: 0.05,
        ..Default::default()
    };
    if f.slider_with("Text scale", &mut scale, 0.85, 1.5, &opts) {
        actions.push(UserAction::SetTextScale(scale));
    }
    let mut reduced = state.reduced_motion;
    let resp = f.setting_switch(
        "setting_reduced_motion",
        "Reduce motion",
        "Snap transitions and easing to their target values.",
        &mut reduced,
        false,
    );
    if resp.changed {
        actions.push(UserAction::SetReducedMotion(reduced));
    }
    f.row().items_center().gap(6.0).show(|f| {
        if f.action("Reset layout")
            .id("setting_reset_layout")
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::ResetLayout);
        }
        if f.action("Cycle theme")
            .id("setting_cycle_theme")
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::CycleTheme);
        }
    });
}

fn accent_id(accent: AccentChoice) -> &'static str {
    match accent {
        AccentChoice::Blue => "accent_blue",
        AccentChoice::Violet => "accent_violet",
        AccentChoice::Emerald => "accent_emerald",
        AccentChoice::Amber => "accent_amber",
        AccentChoice::Rose => "accent_rose",
    }
}

fn settings_general(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let icons = state.icons;
    let remote = state.active_kind() == Some(crate::state::ActiveBackendKind::Remote);
    let workspace = state.default_workspace().display().to_string();
    f.column().cross(Align::Stretch).gap(6.0).show(|f| {
        f.text("Default workspace")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        f.column()
            .cross(Align::Stretch)
            .padding(8.0)
            .bg(p.field_fill)
            .corner_radii(metric::RADIUS)
            .show(|f| {
                f.text(if workspace.is_empty() {
                    "Select a server folder below the editor."
                } else {
                    &workspace
                })
                .family(FontFamily::Mono)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
            });
        f.row().gap(6.0).show(|f| {
            if !remote
                && f.action("Choose folder…")
                    .id("general_choose_folder")
                    .icon(icons.folder)
                    .subtle()
                    .height(metric::ROW)
                    .show()
                    .clicked
                && let Some(path) = super::dialogs::choose_workspace(&mut state.toasts)
            {
                actions.push(UserAction::SetWorkspace(path));
            }
            if f.action("Copy transcript")
                .id("general_copy_transcript")
                .icon(icons.copy)
                .subtle()
                .height(metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::CopyTranscript);
            }
            if f.action("Export transcript…")
                .id("general_export_transcript")
                .icon(icons.export)
                .subtle()
                .height(metric::ROW)
                .show()
                .clicked
            {
                export_transcript_dialog(state, actions);
            }
        });
    });

    f.column().cross(Align::Stretch).gap(6.0).show(|f| {
        f.text("Storage")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        for (key, value) in [
            (
                "Config",
                crate::platform::paths::config_file().display().to_string(),
            ),
            (
                "Threads",
                crate::platform::paths::threads_dir().display().to_string(),
            ),
        ] {
            f.row().cross(Align::Start).gap(10.0).show(|f| {
                f.text(key)
                    .size(text::SMALL)
                    .color(p.faint)
                    .width(56.0)
                    .show();
                f.text(&value)
                    .family(FontFamily::Mono)
                    .size(text::SMALL)
                    .color(p.muted)
                    .wrap(true)
                    .flex(1.0)
                    .show();
            });
        }
        if let Some(sandbox) = &state.sandbox_dir {
            f.row().cross(Align::Start).gap(10.0).show(|f| {
                f.text("Sandbox")
                    .size(text::SMALL)
                    .color(p.faint)
                    .width(56.0)
                    .show();
                f.text(sandbox)
                    .family(FontFamily::Mono)
                    .size(text::SMALL)
                    .color(p.muted)
                    .wrap(true)
                    .flex(1.0)
                    .show();
            });
        }
    });

    let role_label = if state.is_local() {
        "Nuo · Chat"
    } else {
        state.selected_role.as_deref().unwrap_or("Server default")
    };
    f.row().items_center().gap(10.0).show(|f| {
        f.column().flex(1.0).show(|f| {
            f.text("Default agent")
                .size(text::UI)
                .weight(530.0)
                .color(p.text)
                .show();
            f.text("Agent assigned when a new thread starts.")
                .size(text::SMALL)
                .color(p.muted)
                .show();
        });
        f.text(role_label).size(text::SMALL).color(p.muted).show();
    });
}

fn settings_providers(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: IconSet,
) {
    let p = theme::palette(f);
    if state.is_local() {
        f.text("Standalone provider")
            .size(text::UI)
            .weight(550.)
            .color(p.text)
            .show();
        f.text(state.local_model().unwrap_or("No model configured"))
            .size(text::UI)
            .color(p.muted)
            .wrap(true)
            .show();
        if f.action(if state.local_model().is_some() {
            "Change provider"
        } else {
            "Connect provider"
        })
        .icon(icons.plug)
        .height(metric::ROW)
        .show()
        .clicked
        {
            actions.push(UserAction::OpenModelPicker);
        }
        return;
    }
    if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon) {
        use crate::state::discover::{DiscoverAction, DiscoverFilter};
        f.text("Each connection has its own name and credentials. You can use the same provider more than once.")
            .size(text::UI)
            .color(p.muted)
            .wrap(true)
            .show();
        if f.action("Manage connections")
            .icon(icons.plug)
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::Discover(DiscoverAction::Connections));
        }
        if f.action("Browse providers")
            .icon(icons.extensions)
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::Discover(DiscoverAction::Open(
                DiscoverFilter::Providers,
            )));
        }
        if state.session.thread_id.is_some()
            && f.action("Switch thread model")
                .icon(icons.model)
                .height(metric::ROW)
                .show()
                .clicked
        {
            actions.push(UserAction::OpenModelPicker);
        }
        return;
    }
    f.row().items_center().gap(6.0).show(|f| {
        f.text("Connections")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        super::flex_spacer(f);
        if f.action("Model picker")
            .id("settings_open_models")
            .icon(icons.model)
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::OpenModelPicker);
        }
        if f.action("Refresh")
            .id("settings_refresh_models")
            .icon(icons.refresh)
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::RefreshProviderModels);
        }
    });
    if let Some(picker) = &state.session.provider_picker {
        for (idx, row) in picker.rows.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.column()
                .cross(Align::Stretch)
                .gap(3.0)
                .padding(10.0)
                .bg(p.field_fill)
                .corner_radii(metric::RADIUS)
                .show(|f| {
                    f.row().items_center().gap(6.0).show(|f| {
                        f.text(&row.name)
                            .size(text::UI)
                            .weight(530.0)
                            .color(p.text)
                            .show();
                        if row.id == picker.default_id {
                            f.text("default").size(text::MICRO).color(p.accent).show();
                        }
                        super::flex_spacer(f);
                        f.text(if row.key_ready {
                            "Ready"
                        } else {
                            "Needs setup"
                        })
                        .size(text::MICRO)
                        .color(if row.key_ready { p.success } else { p.warning })
                        .show();
                    });
                    if !row.base_url.is_empty() {
                        f.text(&row.base_url)
                            .family(FontFamily::Mono)
                            .size(text::MICRO)
                            .color(p.faint)
                            .wrap(true)
                            .show();
                    }
                    f.text(&format!("{} · {} model(s)", row.id, row.models.len()))
                        .size(text::MICRO)
                        .color(p.faint)
                        .show();
                });
            f.pop_id();
        }
    } else {
        f.text("Open a thread to load the provider picker snapshot.")
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
    }
    if !state.session.available_models.is_empty() {
        f.text("Models")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        for (idx, model) in state.session.available_models.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.row().items_center().gap(6.0).show(|f| {
                let label = model.display_label();
                f.text(&label)
                    .size(text::SMALL)
                    .color(p.muted)
                    .ellipsis()
                    .flex(1.0)
                    .show();
                if f.icon_action("settings_star_model", icons.star)
                    .active(model.favorite)
                    .subtle()
                    .size(24.0, 24.0)
                    .show()
                    .hint(&state.hints, if model.favorite { "Unstar" } else { "Star" })
                    .clicked
                {
                    actions.push(UserAction::ToggleFavorite(model.model.clone()));
                }
            });
            f.pop_id();
        }
    }
}

fn settings_shortcuts(f: &mut Frame<'_>) {
    let p = theme::palette(f);
    let rows = [
        ("Ctrl+K", "Command palette"),
        ("Ctrl+N", "New thread"),
        ("Ctrl+B", "Toggle sidebar"),
        ("Ctrl+Alt+B", "Toggle inspector"),
        ("Ctrl+,", "Settings"),
        ("Ctrl+M", "Switch model"),
        ("Ctrl+Shift+X", "Extension marketplace"),
        ("Ctrl+F", "Find in thread"),
        ("Ctrl+W", "Close current thread"),
        ("Ctrl+Shift+T", "Reopen closed thread"),
        ("Ctrl+Enter", "Send or queue follow-up"),
        ("Esc", "Close palette, dialog, or find bar"),
    ];
    for (chord, action) in rows {
        f.row().items_center().gap(10.0).show(|f| {
            f.row()
                .height(20.0)
                .padding_xy(6.0, 0.0)
                .items_center()
                .bg(p.layer2)
                .corner_radii(4.0)
                .show(|f| {
                    f.text(chord)
                        .size(text::MICRO)
                        .weight(530.0)
                        .color(p.muted)
                        .show();
                });
            f.text(action).size(text::UI).color(p.muted).show();
        });
    }
}

fn settings_about(state: &AppState, f: &mut Frame<'_>) {
    let p = theme::palette(f);
    let info = [
        ("Nuo Desktop", env!("CARGO_PKG_VERSION").to_string()),
        ("Optics UI", optics_app::ui::version().to_string()),
        ("Optics window", optics_app::window::version().to_string()),
        (
            "Backend",
            match &state.connection {
                ConnectionState::Ready { kind, endpoint } => {
                    format!("{} · {endpoint}", kind.label())
                }
                ConnectionState::Disconnected => "Disconnected".to_string(),
                ConnectionState::Connecting { label } => label.clone(),
                ConnectionState::Error(err) => format!("Error · {err}"),
            },
        ),
    ];
    for (key, value) in info {
        f.row().items_center().gap(10.0).show(|f| {
            f.text(key)
                .size(text::SMALL)
                .color(p.faint)
                .width(96.0)
                .show();
            f.text(&value)
                .family(FontFamily::Mono)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .flex(1.0)
                .show();
        });
    }
    f.text("Standalone runs Nuo on this device. Client connects to a Nuo server over a socket or WebSocket.")
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
}

pub(crate) fn export_transcript_dialog(state: &mut AppState, actions: &mut Vec<UserAction>) {
    let title = state
        .session
        .thread_id
        .as_deref()
        .and_then(|id| state.threads.iter().find(|t| t.id == id))
        .map(|t| t.title.clone())
        .unwrap_or_else(|| "nuo-transcript".to_string());
    let default_name = format!(
        "{}.md",
        title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    );
    let dialog = FileDialog::new().title("Export Transcript");
    if let Some(path) = super::dialogs::local_path(
        dialog.pick_save_path(Some(&default_name)),
        &mut state.toasts,
    ) {
        let content = transcript_markdown(&title, &state.session);
        actions.push(UserAction::ExportTranscriptTo { path, content });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::click_named;
    use optics_app::ui::{Ui, key, mods};

    #[test]
    fn provider_settings_open_extensions_with_or_without_a_thread() {
        use crate::state::{
            ActiveBackendKind,
            discover::{DiscoverAction, DiscoverFilter},
        };
        for thread in [None, Some("thread".into())] {
            let mut state = AppState {
                connection: ConnectionState::Ready {
                    kind: ActiveBackendKind::LocalDaemon,
                    endpoint: "private".into(),
                },
                settings_open: true,
                settings_tab: SettingsTab::Providers,
                ..AppState::default()
            };
            state.session.thread_id = thread;
            let mut ui = Ui::headless().unwrap();
            let actions = click_named(&mut ui, &mut state, "Browse providers");
            assert_eq!(
                actions,
                [UserAction::Discover(DiscoverAction::Open(
                    DiscoverFilter::Providers
                ))]
            );
            reducer::apply_action(&mut state, actions[0].clone());
            assert!(!state.settings_open);
            assert_eq!(state.discover.filter, DiscoverFilter::Providers);
        }
    }

    #[test]
    fn confirmation_intercepts_background_clicks_and_dispatches_only_the_clicked_action() {
        let mut state = AppState {
            pending_delete: Some("New thread".into()),
            ..AppState::default()
        };
        let mut ui = Ui::headless().unwrap();
        assert!(click_named(&mut ui, &mut state, "Extensions").is_empty());
        assert_eq!(
            click_named(&mut ui, &mut state, "Cancel"),
            [UserAction::CloseTopOverlay],
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Delete"),
            [UserAction::ConfirmDelete],
        );
    }

    #[test]
    fn confirmation_fits_scaled_titles_and_cycles_from_cancel() {
        let title = "很长的会话标题\n".repeat(24);
        let mut ui = Ui::headless().unwrap();
        let mut render = |input: &Input| {
            let out = ui.frame(input, |f| {
                let mut actions = Vec::new();
                f.set_text_scale(1.5);
                f.action("Behind").show();
                delete_confirmation(f, input, &title, &mut actions);
                actions
            });
            let snapshot = ui.snapshot().unwrap();
            let nodes = snapshot.accessibility_nodes();
            let bounds = |name: &str| {
                nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .unwrap()
                    .bounds
            };
            let cancel = bounds("Cancel");
            let delete = bounds("Delete");
            assert!(bounds("Delete thread?").y > 0.);
            assert!(cancel.x > 0. && cancel.x + cancel.w < delete.x);
            assert!(delete.y + delete.h < 400. && delete.x + delete.w < 320.);
            assert!(ui.stats().overflow.is_empty());
            ui.activate(&snapshot).unwrap();
            out
        };
        let input = || Input::new((320., 400.), 1. / 60.);
        let enter = || {
            let mut i = input();
            i.push_key(key::RETURN, true, false);
            i
        };
        assert!(render(&input()).is_empty());
        assert_eq!(render(&enter()), [UserAction::CloseTopOverlay]);
        for modifiers in [0, mods::SHIFT] {
            for expected in [UserAction::ConfirmDelete, UserAction::CloseTopOverlay] {
                let mut tab = input();
                tab.set_mods(modifiers).push_key(key::TAB, true, false);
                assert!(render(&tab).is_empty());
                assert_eq!(render(&enter()), [expected]);
            }
        }
    }
}
