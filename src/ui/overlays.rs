//! Overlay surfaces: docked security checkpoints, modal dialogs (settings,
//! model picker, connections, plugins), and the command palette.

use nuo_protocol::{PluginAdmission, PluginKind};
use optics_ui::patterns::{Dialog, DialogSize, Palette as CommandPalette, PaletteCommand};
use optics_ui::{Align, BorderEdges, Color, FontFamily, Frame, Input, Insets, Style};

use crate::platform::config::RemoteProfile;
use crate::state::PluginSummary;
use crate::state::reducer;
use crate::state::session_view::{ModelOption, transcript_markdown};
use crate::state::settings::{AccentChoice, SettingsTab, ThemeMode};
use crate::state::{AppState, ConnectionState, UserAction};
use crate::ui::icons::IconSet;
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

/// Docked security checkpoints (permission / ask-user / stdin) above the composer.
pub fn checkpoints(
    width: f32,
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    if let Some(perm) = state.session.pending_permission.clone() {
        f.push_id("permission_overlay");
        f.column()
            .cross(Align::Stretch)
            .gap(8.0)
            .padding(12.0)
            .bg(p.composer_fill)
            .border(p.warning.with_alpha(80))
            .border_width(1.0)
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
                let title = if perm.request.label.is_empty() {
                    perm.request.tool.clone()
                } else {
                    perm.request.label.clone()
                };
                f.text(&title)
                    .size(text::H3)
                    .weight(600.0)
                    .color(p.text)
                    .max_width(width - 48.0)
                    .wrap(true)
                    .show();
                if !perm.request.description.is_empty() {
                    f.text(&perm.request.description)
                        .size(text::UI)
                        .color(p.muted)
                        .max_width(width - 48.0)
                        .wrap(true)
                        .show();
                }
                if !perm.request.arguments.trim().is_empty() {
                    f.column()
                        .cross(Align::Stretch)
                        .padding(8.0)
                        .bg(p.code_bg)
                        .border(p.border_muted)
                        .border_width(1.0)
                        .corner_radii(metric::RADIUS)
                        .show(|f| {
                            f.text(&perm.request.arguments)
                                .family(FontFamily::Mono)
                                .size(text::SMALL)
                                .color(p.muted)
                                .max_width(width - 48.0)
                                .wrap(true)
                                .show();
                        });
                }
                if !perm.request.scope.is_empty() {
                    f.text(&format!("Scope · {}", perm.request.scope))
                        .size(text::SMALL)
                        .color(p.faint)
                        .max_width(width - 48.0)
                        .wrap(true)
                        .show();
                }
                f.row().items_center().gap(6.0).show(|f| {
                    if f.action("Allow once")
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
                    if f.action("Allow session")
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
                    if !perm.request.one_off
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
    }

    if let Some(pending) = state.session.pending_question.clone() {
        f.push_id("ask_user_overlay");
        f.column()
            .cross(Align::Stretch)
            .gap(8.0)
            .padding(12.0)
            .bg(p.composer_fill)
            .border(p.border)
            .border_width(1.0)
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
            .border(p.warning.with_alpha(80))
            .border_width(1.0)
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
                                .with_bg(p.layer1)
                                .with_border(p.border_muted)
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
        .border(if selected { p.accent } else { p.border_muted })
        .border_width(1.0)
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
        let p = theme::palette(f);
        let result = dialog(
            f,
            input,
            "delete_confirmation",
            "Delete session?",
            DialogSize::new(460.0, 240.0),
            state.icons,
            |f| {
                f.column()
                    .cross(Align::Stretch)
                    .padding_xy(18.0, 10.0)
                    .gap(12.0)
                    .show(|f| {
                        f.text(title)
                            .size(text::PROSE)
                            .weight(560.0)
                            .ellipsis()
                            .show();
                        f.text("Messages and drafts will be permanently deleted.")
                            .size(text::UI)
                            .color(p.muted)
                            .max_width(390.0)
                            .wrap(true)
                            .show();
                        f.row().align(Align::End).gap(8.0).show(|f| {
                            if f.action("Cancel").height(30.0).show().clicked {
                                actions.push(UserAction::CloseTopOverlay);
                            }
                            if f.action("Delete")
                                .icon(state.icons.trash)
                                .height(30.0)
                                .style(
                                    Style::new()
                                        .with_fg(p.danger)
                                        .with_bg(p.danger.with_alpha(24)),
                                )
                                .show()
                                .clicked
                            {
                                actions.push(UserAction::ConfirmDelete);
                            }
                        });
                    });
            },
        );
        if matches!(result, Some((true, _))) {
            actions.push(UserAction::CloseTopOverlay);
        }
        return;
    }
    if state.show_model_picker {
        model_picker_modal(state, f, input, actions);
    }
    if state.settings_open {
        settings_modal(state, f, input, actions);
    }
    if state.show_connection_panel {
        connection_modal(state, f, input, actions);
    }
    if state.show_plugins_drawer {
        plugins_modal(state, f, input, actions);
    }
    palette(state, f, actions);
}

fn dialog<R>(
    f: &mut Frame<'_>,
    input: &Input,
    id: &str,
    title: &str,
    size: DialogSize,
    icons: IconSet,
    body: impl FnOnce(&mut Frame<'_>) -> R,
) -> Option<(bool, R)> {
    let scrim = theme::palette(f).scrim;
    let displayed = Dialog::new(id, title)
        .size(size)
        .close_icon(icons.close)
        .scrim_color(scrim)
        .show(f, input.display_size(), body);
    displayed.map(|(chrome, body)| (chrome.close_clicked, body))
}

fn palette(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    if !state.palette.open {
        return;
    }
    let commands = reducer::palette_commands(state);
    let icon = state.icons.command;
    let items: Vec<PaletteCommand> = commands
        .iter()
        .map(|cmd| {
            if matches!(cmd, crate::state::ShellCommand::OpenThread { .. }) {
                return PaletteCommand::new(cmd.label()).icon(state.icons.folder);
            }
            let mut item = PaletteCommand::new(cmd.label()).icon(icon);
            if let Some(hint) = cmd.hint() {
                item = item.hint(hint);
            }
            item
        })
        .collect();
    let palette = CommandPalette::new("command_palette")
        .label("Command palette")
        .placeholder("Search sessions and commands…")
        .empty_text("No matching commands")
        .width(520.0)
        .max_height(360.0);
    let palette_state = &mut state.palette;
    let result = palette.show(f, &items, &mut palette_state.open, &mut palette_state.query);
    if result.activated >= 0
        && let Some(cmd) = commands.get(result.activated as usize)
    {
        actions.push(UserAction::RunCommand(cmd.clone()));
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
        icons,
        |f| {
            let p = theme::palette(f);
            f.row().items_center().gap(6.0).show(|f| {
                f.row()
                    .height(34.0)
                    .flex(1.0)
                    .items_center()
                    .gap(6.0)
                    .padding_xy(8.0, 0.0)
                    .bg(p.layer1)
                    .border(p.border_muted)
                    .border_width(1.0)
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
                if f.icon_action("model_refresh", icons.refresh)
                    .tooltip("Refresh models")
                    .subtle()
                    .size(30.0, metric::ROW)
                    .show()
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
                        f.text("No models match. Open a session to load the provider catalog.")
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
                                    .tooltip(if opt.favorite {
                                        "Remove favorite"
                                    } else {
                                        "Favorite"
                                    })
                                    .active(opt.favorite)
                                    .subtle()
                                    .size(24.0, 24.0)
                                    .show()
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
        icons,
        |f| {
            let p = theme::palette(f);
            f.row().flex(1.0).cross(Align::Stretch).gap(14.0).show(|f| {
                // Left navigation
                f.column()
                    .width(156.0)
                    .cross(Align::Stretch)
                    .gap(2.0)
                    .border(p.border_muted)
                    .border_width(1.0)
                    .border_edges(BorderEdges::RIGHT)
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
                            f.row().height(1.0).bg(p.border_muted).show(|_| {});
                            match current_tab {
                                SettingsTab::Appearance => settings_appearance(state, f, actions),
                                SettingsTab::General => settings_general(state, f, actions),
                                SettingsTab::Providers => {
                                    settings_providers(state, f, actions, icons)
                                }
                                SettingsTab::Plugins => settings_plugins(state, f, actions, icons),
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
                    .border(if active { p.accent } else { p.border_muted })
                    .border_width(1.0)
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
    let opts = optics_ui::SliderOpts {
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
    let workspace = state.workspace_path.display().to_string();
    f.column().cross(Align::Stretch).gap(6.0).show(|f| {
        f.text("Workspace")
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        f.column()
            .cross(Align::Stretch)
            .padding(8.0)
            .bg(p.layer1)
            .border(p.border_muted)
            .border_width(1.0)
            .corner_radii(metric::RADIUS)
            .show(|f| {
                f.text(&workspace)
                    .family(FontFamily::Mono)
                    .size(text::SMALL)
                    .color(p.muted)
                    .wrap(true)
                    .show();
            });
        f.row().gap(6.0).show(|f| {
            if f.action("Choose folder…")
                .id("general_choose_folder")
                .icon(icons.folder)
                .subtle()
                .height(metric::ROW)
                .show()
                .clicked
                && let Some(uri) = optics_window::pick_folder(Some("Select Nuo Workspace"))
                && let Some(path) = optics_window::file_uri_to_path(&uri)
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

    f.row().height(1.0).bg(p.border_muted).show(|_| {});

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

    f.row().height(1.0).bg(p.border_muted).show(|_| {});
    let role_label = state
        .selected_role
        .clone()
        .unwrap_or_else(|| "Plain (default)".to_string());
    f.row().items_center().gap(10.0).show(|f| {
        f.column().flex(1.0).show(|f| {
            f.text("Default agent")
                .size(text::UI)
                .weight(530.0)
                .color(p.text)
                .show();
            f.text("Agent assigned when a new session starts.")
                .size(text::SMALL)
                .color(p.muted)
                .show();
        });
        f.text(&role_label).size(text::SMALL).color(p.muted).show();
    });
}

fn settings_providers(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: IconSet,
) {
    let p = theme::palette(f);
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
                .bg(p.layer1)
                .border(p.border_muted)
                .border_width(1.0)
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
                        f.text(if row.key_ready { "key ready" } else { "no key" })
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
        f.text("Open a session to load the provider picker snapshot.")
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
    }
    if !state.session.available_models.is_empty() {
        f.row().height(1.0).bg(p.border_muted).show(|_| {});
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
                    .tooltip(if model.favorite { "Unstar" } else { "Star" })
                    .active(model.favorite)
                    .subtle()
                    .size(24.0, 24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::ToggleFavorite(model.model.clone()));
                }
            });
            f.pop_id();
        }
    }
}

fn settings_plugins(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: IconSet,
) {
    let p = theme::palette(f);
    let local = &state.desktop_plugins;
    f.text(&format!("Desktop plugins ({})", local.active.len()))
        .size(text::UI)
        .weight(530.0)
        .color(p.text)
        .show();
    f.text("Local display settings load at startup. Restart Desktop after changes.")
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
    for row in local.extensions.describe(
        crate::platform::plugins::EXTENSION_HOST,
        state
            .session
            .tool_display
            .values()
            .filter_map(|s| s.ui.as_ref()),
    ) {
        f.text(&row)
            .size(text::SMALL)
            .color(p.text)
            .wrap(true)
            .show();
    }
    for id in &local.active {
        f.text(id).size(text::SMALL).color(p.text).show();
    }
    for message in &local.diagnostics {
        f.text(message)
            .size(text::SMALL)
            .color(p.warning)
            .wrap(true)
            .show();
    }
    f.row().items_center().gap(6.0).show(|f| {
        f.text(&format!("Server plugins ({})", state.server_plugins.len()))
            .size(text::UI)
            .weight(530.0)
            .color(p.text)
            .show();
        super::flex_spacer(f);
        if f.action("Refresh")
            .id("settings_refresh_plugins")
            .icon(icons.refresh)
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::RefreshPlugins);
        }
        if f.action("Manage…")
            .id("settings_manage_plugins")
            .icon(icons.plug)
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::TogglePluginsDrawer);
        }
    });
    plugin_rows(&state.server_plugins, "", f, actions);
}

fn settings_shortcuts(f: &mut Frame<'_>) {
    let p = theme::palette(f);
    let rows = [
        ("Ctrl+K", "Command palette"),
        ("Ctrl+N", "New session"),
        ("Ctrl+B", "Toggle sidebar"),
        ("Ctrl+Alt+B", "Toggle inspector"),
        ("Ctrl+,", "Settings"),
        ("Ctrl+M", "Switch model"),
        ("Ctrl+F", "Find in session"),
        ("Ctrl+W", "Close current tab"),
        ("Ctrl+Shift+T", "Reopen closed tab"),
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
                .border(p.border_muted)
                .border_width(1.0)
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
        ("Optics UI", optics_ui::version().to_string()),
        ("Optics window", optics_window::version().to_string()),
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
    f.row().height(1.0).bg(p.border_muted).show(|_| {});
    f.text("Built on nuo-lib Wire 50 and the optics native GPU UI stack. The interface speaks only the Wire protocol over IPC or WebSocket or the embedded local runtime.")
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
}

fn matches_extension(
    query: &str,
    id: &str,
    name: &str,
    description: Option<&str>,
    keywords: &[String],
) -> bool {
    [id, name, description.unwrap_or_default()]
        .into_iter()
        .chain(keywords.iter().map(String::as_str))
        .any(|field| field.to_lowercase().contains(query))
}

#[cfg(test)]
#[test]
fn extensions_are_searchable_by_purpose() {
    assert!(matches_extension(
        "public",
        "web",
        "Web",
        Some("Read Public pages"),
        &[]
    ));
    assert!(matches_extension(
        "search",
        "web",
        "Web",
        None,
        &["Search".into()]
    ));
    assert!(!matches_extension("shell", "web", "Web", None, &[]));
}

fn plugin_rows(
    plugins: &[PluginSummary],
    query: &str,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let q = query.trim().to_lowercase();
    let filtered: Vec<&PluginSummary> = plugins
        .iter()
        .filter(|p| {
            matches_extension(&q, &p.id, &p.name, p.description.as_deref(), &p.keywords)
                || p.runtime.to_lowercase().contains(&q)
        })
        .collect();
    if filtered.is_empty() {
        let message = if plugins.is_empty() {
            "No plugins reported by the active backend."
        } else {
            "No plugins match this search."
        };
        f.text(message)
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
        return;
    }
    for (idx, plugin) in filtered.iter().enumerate() {
        f.push_id_int(idx as i64);
        f.column()
            .cross(Align::Stretch)
            .gap(2.0)
            .padding_xy(8.0, 6.0)
            .bg(p.layer1)
            .border(p.border_muted)
            .border_width(1.0)
            .corner_radii(metric::RADIUS)
            .show(|f| {
                f.row().items_center().gap(6.0).show(|f| {
                    let label = format!("{}  {}", plugin.name, plugin.id);
                    f.text(&label)
                        .size(text::UI)
                        .weight(530.0)
                        .color(p.text)
                        .ellipsis()
                        .flex(1.0)
                        .show();
                    let tone = match plugin.admission {
                        PluginAdmission::Trusted => p.success,
                        PluginAdmission::NotRequired => p.faint,
                        PluginAdmission::Pending
                        | PluginAdmission::Expired
                        | PluginAdmission::DigestChanged => p.warning,
                        PluginAdmission::Revoked | PluginAdmission::Invalid => p.danger,
                    };
                    f.text(plugin.admission.as_str())
                        .size(text::MICRO)
                        .color(tone)
                        .show();
                });
                if let Some(description) = &plugin.description {
                    f.text(description)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
                let mut info = format!("{:?} · {}", plugin.kind, plugin.runtime);
                if let Some(version) = &plugin.version {
                    info.push_str(&format!(" · {version}"));
                }
                f.text(&info).size(text::MICRO).color(p.faint).show();
                f.row().gap(4.0).show(|f| {
                    if matches!(
                        plugin.admission,
                        PluginAdmission::Pending
                            | PluginAdmission::DigestChanged
                            | PluginAdmission::Revoked
                            | PluginAdmission::Expired
                    ) && f
                        .action("Approve")
                        .id("plugin_approve")
                        .primary()
                        .height(24.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ApprovePlugin {
                            kind: plugin.kind,
                            id: plugin.id.clone(),
                        });
                    }
                    if plugin.admission == PluginAdmission::Trusted
                        && f.action("Revoke")
                            .id("plugin_revoke")
                            .subtle()
                            .height(24.0)
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::RevokePlugin {
                            kind: plugin.kind,
                            id: plugin.id.clone(),
                        });
                    }
                    if f.action("Uninstall")
                        .id("plugin_uninstall")
                        .subtle()
                        .height(24.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::UninstallPlugin {
                            kind: plugin.kind,
                            id: plugin.id.clone(),
                        });
                    }
                });
            });
        f.pop_id();
    }
}

fn connection_modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let profiles = state.profiles.clone();
    let out = dialog(
        f,
        input,
        "connection_modal",
        "Connections",
        DialogSize::LARGE,
        icons,
        |f| {
            let p = theme::palette(f);
            f.row().items_center().gap(6.0).show(|f| {
                if f.action("Local")
                    .id("conn_local")
                    .primary()
                    .height(metric::ROW)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::SwitchLocal);
                }
                if f.action("Local daemon")
                    .id("conn_local_daemon")
                    .height(metric::ROW)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::SwitchLocalDaemon);
                }
                if f.action("Disconnect")
                    .id("conn_disconnect")
                    .subtle()
                    .height(metric::ROW)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Disconnect);
                }
                super::flex_spacer(f);
                let status = match &state.connection {
                    ConnectionState::Ready { kind, endpoint } => {
                        format!("{} · {endpoint}", kind.label())
                    }
                    ConnectionState::Connecting { label } => label.clone(),
                    ConnectionState::Disconnected => "Disconnected".to_string(),
                    ConnectionState::Error(err) => format!("Error · {err}"),
                };
                f.text(&status)
                    .size(text::SMALL)
                    .color(match &state.connection {
                        ConnectionState::Error(_) => p.danger,
                        ConnectionState::Ready { .. } => p.success,
                        _ => p.muted,
                    })
                    .ellipsis()
                    .max_width(220.0)
                    .show();
            });
            f.row().height(1.0).bg(p.border_muted).show(|_| {});
            f.scroll_area("connection_scroll").flex(1.0).show(|f| {
                f.column().cross(Align::Stretch).gap(10.0).show(|f| {
                    f.column().cross(Align::Stretch).gap(6.0).show(|f| {
                        f.text("Remote server")
                            .size(text::UI)
                            .weight(530.0)
                            .color(p.text)
                            .show();
                        f.field("remote_name", &mut state.remote_name_buf)
                            .placeholder("Profile name")
                            .height(30.0)
                            .style(
                                Style::new()
                                    .with_bg(p.layer1)
                                    .with_border(p.border_muted)
                                    .with_padding(6.0),
                            )
                            .show();
                        f.field("remote_url", &mut state.remote_url_buf)
                            .placeholder("ws://host:9800 or wss://…")
                            .height(30.0)
                            .style(
                                Style::new()
                                    .with_bg(p.layer1)
                                    .with_border(p.border_muted)
                                    .with_padding(6.0),
                            )
                            .show();
                        f.field("remote_token", &mut state.remote_token_buf)
                            .password(true)
                            .placeholder("Bearer token (optional)")
                            .height(30.0)
                            .style(
                                Style::new()
                                    .with_bg(p.layer1)
                                    .with_border(p.border_muted)
                                    .with_padding(6.0),
                            )
                            .show();
                        f.row().gap(6.0).show(|f| {
                            if f.action("Connect")
                                .id("conn_connect_remote")
                                .primary()
                                .height(metric::ROW)
                                .show()
                                .clicked
                            {
                                let url = state.remote_url_buf.as_str().into_owned();
                                let token = state.remote_token_buf.as_str().into_owned();
                                actions.push(UserAction::SwitchRemote {
                                    url,
                                    token: if token.trim().is_empty() {
                                        None
                                    } else {
                                        Some(token)
                                    },
                                });
                            }
                            if f.action("Save profile")
                                .id("conn_save_profile")
                                .subtle()
                                .height(metric::ROW)
                                .show()
                                .clicked
                            {
                                let name = state.remote_name_buf.as_str().into_owned();
                                let url = state.remote_url_buf.as_str().into_owned();
                                let token = state.remote_token_buf.as_str().into_owned();
                                actions.push(UserAction::SaveRemoteProfile {
                                    name,
                                    url,
                                    token: if token.trim().is_empty() {
                                        None
                                    } else {
                                        Some(token)
                                    },
                                });
                            }
                        });
                    });
                    f.row().height(1.0).bg(p.border_muted).show(|_| {});
                    f.text("Saved profiles")
                        .size(text::UI)
                        .weight(530.0)
                        .color(p.text)
                        .show();
                    if profiles.is_empty() {
                        f.text("No saved profiles yet.")
                            .size(text::SMALL)
                            .color(p.muted)
                            .show();
                    }
                    for (idx, profile) in profiles.iter().enumerate() {
                        f.push_id_int(idx as i64);
                        profile_row(f, &p, profile, actions);
                        f.pop_id();
                    }
                });
            });
        },
    );
    if let Some((close_clicked, _)) = out
        && close_clicked
    {
        actions.push(UserAction::ToggleConnectionPanel);
    }
}

fn profile_row(
    f: &mut Frame<'_>,
    p: &Palette,
    profile: &RemoteProfile,
    actions: &mut Vec<UserAction>,
) {
    f.row()
        .items_center()
        .gap(6.0)
        .padding_xy(8.0, 5.0)
        .bg(p.layer1)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS)
        .show(|f| {
            f.column().flex(1.0).gap(1.0).show(|f| {
                f.text(&profile.name)
                    .size(text::UI)
                    .weight(530.0)
                    .color(p.text)
                    .show();
                f.text(&profile.url)
                    .family(FontFamily::Mono)
                    .size(text::MICRO)
                    .color(p.faint)
                    .ellipsis()
                    .show();
            });
            if f.action("Connect")
                .id("profile_connect")
                .subtle()
                .height(24.0)
                .show()
                .clicked
            {
                actions.push(UserAction::SwitchRemote {
                    url: profile.url.clone(),
                    token: profile.token.clone(),
                });
            }
            if f.action("Delete")
                .id("profile_delete")
                .subtle()
                .height(24.0)
                .show()
                .clicked
            {
                actions.push(UserAction::DeleteRemoteProfile(profile.name.clone()));
            }
        });
}

fn workflow_inputs(
    f: &mut Frame<'_>,
    revision: &nuo_protocol::plugin::bundle::Revision,
    buffers: &mut std::collections::BTreeMap<String, optics_ui::TextBuf>,
    editing: bool,
) -> nuo_protocol::plugin::inputs::Values {
    use nuo_protocol::plugin::inputs::{POLICY_FIELDS, Values, fields};
    let p = theme::palette(f);
    let mut current = revision.input_defaults.clone();
    current.extend(
        buffers
            .iter()
            .map(|(k, b)| (k.clone(), b.as_str().to_string())),
    );
    let mut changes = Values::new();
    let plugin_fields = fields(&revision.manifest.inputs, &current);
    for (key, label) in plugin_fields
        .into_iter()
        .chain(
            [
                ("plan.prompt", "Objective"),
                (
                    "plan.every_secs",
                    "Automatic interval in seconds (60–31536000, requires spending cap)",
                ),
            ]
            .into_iter()
            .filter(|_| editing)
            .map(|(k, l)| (k.into(), l.into())),
        )
        .chain(POLICY_FIELDS.map(|(k, l)| (k.to_owned(), l.to_owned())))
    {
        let default = revision
            .input_defaults
            .get(&key)
            .map(String::as_str)
            .unwrap_or_default();
        let buf = buffers.entry(key.clone()).or_insert_with(|| {
            optics_ui::TextBuf::new(if key == "plan.prompt" { 32768 } else { 4096 }, default)
        });
        f.text(&label)
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
        f.field(
            &format!("workflow-{editing}-{}-{key}", revision.digest),
            buf,
        )
        .placeholder(if key.starts_with("plan.") {
            "Use preset"
        } else {
            "Required"
        })
        .height(28.0)
        .show();
        let value = buf.as_str();
        if value.as_ref() != default {
            changes.insert(key, value.to_string());
        }
    }
    changes
}

fn workflow_view(schedule: String) -> UserAction {
    use nuo_protocol::plugin::management::{Change, WorkflowChange};
    UserAction::ManageWorkflow(WorkflowChange {
        schedule,
        operation: Change::View,
        values: Default::default(),
        confirm: None,
    })
}

fn workflow_management(f: &mut Frame<'_>, state: &mut AppState, actions: &mut Vec<UserAction>) {
    use nuo_protocol::plugin::{management::Change, runtime::WorkflowState};
    let p = theme::palette(f);
    f.row().gap(6.0).items_center().show(|f| {
        f.field("workflow_lookup", &mut state.workflow_id)
            .placeholder("Plan ID including archived plans")
            .height(28.0)
            .show();
        if f.action("View history").height(26.0).show().clicked {
            let id = state.workflow_id.as_str();
            if !id.trim().is_empty() {
                actions.push(workflow_view(id.trim().into()));
            }
        }
    });
    let Some(review) = state.workflow_review.clone() else {
        return;
    };
    if f.action("Close workflow")
        .subtle()
        .height(24.0)
        .show()
        .clicked
    {
        state.workflow_review = None;
        state.workflow_history = None;
        state.workflow_values.clear();
        return;
    }
    if review.history.iter().any(|run| run.structured.is_some())
        || review.latest_diff.is_some()
        || review.retention.is_some()
    {
        f.text(&format!(
            "{} · {}",
            review.request.schedule,
            review.runtime.summary()
        ))
        .size(text::SMALL)
        .color(p.text)
        .wrap(true)
        .show();
        for line in review.runtime.details() {
            f.text(&line)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
        }
        if let Some(retention) = &review.retention {
            f.text(&retention.summary())
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
        }
        if let Some(diff) = &review.latest_diff {
            let diff_view = diff.to_ui_view(&review.request.schedule);
            super::view_renderer::render(
                f,
                &format!(
                    "workflow-diff-{}-{}-{}",
                    review.request.schedule, diff.from_cycle, diff.to_cycle
                ),
                &diff_view,
                super::view_renderer::ViewContext {
                    state: &state.session.ui_view_state,
                    plugins: &state.desktop_plugins,
                },
                560.0,
                actions,
            );
        }
        if review.confirm.is_none() {
            use nuo_protocol::plugin::history::{ExportFormat, HistoryOperation, HistoryQuery};
            f.row().gap(6.0).items_center().show(|f| {
                if f.action("Load full history")
                    .id("workflow_load_history")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Search {
                            key: None,
                            status: None,
                            from_cycle: None,
                            to_cycle: None,
                            limit: Some(50),
                        },
                    }));
                }
                if f.action("Export Markdown")
                    .id("workflow_export_md")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Export {
                            format: ExportFormat::Markdown,
                            cycle: None,
                            from_cycle: None,
                            to_cycle: None,
                        },
                    }));
                }
                if f.action("Export JSON")
                    .id("workflow_export_json")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Export {
                            format: ExportFormat::Json,
                            cycle: None,
                            from_cycle: None,
                            to_cycle: None,
                        },
                    }));
                }
            });
        }
        if let Some(hist) = state
            .workflow_history
            .as_ref()
            .filter(|h| h.schedule == review.request.schedule)
            .cloned()
        {
            if let Some(export) = &hist.export {
                f.text(&format!(
                    "Filtered export ready ({:?}) · {} cycles · redacted: {}",
                    export.format,
                    export.cycles.len(),
                    export.redacted.join(", ")
                ))
                .size(text::SMALL)
                .color(p.accent)
                .wrap(true)
                .show();
                let ext = match export.format {
                    nuo_protocol::plugin::history::ExportFormat::Markdown => "md",
                    nuo_protocol::plugin::history::ExportFormat::Json => "json",
                };
                if f.action("Save export…")
                    .id("workflow_save_export")
                    .height(26.0)
                    .show()
                    .clicked
                    && let Ok(path) = optics_window::pick_save_path(
                        Some("Save Workflow Evidence Export"),
                        Some(&format!("{}-evidence.{ext}", review.request.schedule)),
                    )
                {
                    actions.push(UserAction::ExportTranscriptTo {
                        path,
                        content: export.content.clone(),
                    });
                }
            }
            if hist.runs.len() > review.history.len() {
                f.text(&format!(
                    "Loaded {} retained runs (including {} archived)",
                    hist.runs.len(),
                    hist.retention.archived_count
                ))
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
            }
        }
        let runs_to_show = state
            .workflow_history
            .as_ref()
            .filter(|h| h.schedule == review.request.schedule && !h.runs.is_empty())
            .map(|h| h.runs.clone())
            .unwrap_or_else(|| review.history.clone());
        for run in &runs_to_show {
            f.text(&format!(
                "Run {} · {} · {:?} · {} changes",
                run.attempt,
                run.finished,
                run.outcome,
                run.changes.unwrap_or_default()
            ))
            .size(text::SMALL)
            .color(p.text)
            .wrap(true)
            .show();
            if let Some(structured) = &run.structured {
                let view = structured.to_ui_view(
                    &review.request.schedule,
                    Some(run.finished),
                    Some(run.outcome),
                );
                super::view_renderer::render(
                    f,
                    &format!(
                        "workflow-history-{}-{}",
                        review.request.schedule, run.attempt
                    ),
                    &view,
                    super::view_renderer::ViewContext {
                        state: &state.session.ui_view_state,
                        plugins: &state.desktop_plugins,
                    },
                    560.0,
                    actions,
                );
            } else if let Some(detail) = &run.report {
                for line in detail.lines() {
                    f.text(&format!("Report | {}", line.replace(char::is_control, " ")))
                        .size(text::SMALL)
                        .color(p.text)
                        .wrap(true)
                        .show();
                }
            }
            if run.truncated {
                f.text("Report truncated")
                    .size(text::SMALL)
                    .color(p.warning)
                    .show();
            }
        }
        for notice in &review.notices {
            f.text(notice)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
        }
        if !review.current.is_empty() {
            f.text("Current configuration")
                .size(text::SMALL)
                .color(p.muted)
                .show();
            for line in review.current.lines() {
                f.text(line)
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .show();
            }
        }
    } else {
        for line in review.lines() {
            f.text(&line)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
        }
    }
    if let Some(token) = &review.confirm {
        if f.action(&format!(
            "Confirm {:?} · {}",
            review.request.operation, review.request.schedule
        ))
        .height(28.0)
        .show()
        .clicked
        {
            let mut request = review.request.clone();
            request.confirm = Some(token.clone());
            actions.push(UserAction::ManageWorkflow(request));
        }
        if f.action("Back to plan")
            .subtle()
            .height(26.0)
            .show()
            .clicked
        {
            actions.push(workflow_view(review.request.schedule.clone()));
        }
        return;
    }
    let mut preview = |operation, values| {
        let mut change = review.request.clone();
        change.operation = operation;
        change.values = values;
        actions.push(UserAction::ManageWorkflow(change));
    };
    match review.runtime.state {
        WorkflowState::Archived => {}
        WorkflowState::Paused => {
            if let Some(mut revision) = state
                .revisions
                .iter()
                .find(|r| r.digest == review.digest)
                .cloned()
            {
                revision.input_defaults.clone_from(&review.defaults);
                let values = workflow_inputs(f, &revision, &mut state.workflow_values, true);
                if !values.is_empty() && f.action("Review edits").height(26.0).show().clicked {
                    preview(Change::Edit, values);
                }
            }
            for (op, label) in [
                (Change::Resume, "Review resume"),
                (Change::Archive, "Review archive"),
            ] {
                if f.action(label).height(26.0).show().clicked {
                    preview(op, Default::default());
                }
            }
        }
        _ => {
            if f.action("Review pause").height(26.0).show().clicked {
                preview(Change::Pause, Default::default());
            }
        }
    }
}

fn plugins_modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let out = dialog(
        f,
        input,
        "plugins_modal",
        "Server plugins",
        DialogSize::XLARGE,
        icons,
        |f| {
            let p = theme::palette(f);
            f.row().items_center().gap(6.0).show(|f| {
                f.row()
                    .height(34.0)
                    .flex(1.0)
                    .items_center()
                    .gap(6.0)
                    .padding_xy(8.0, 0.0)
                    .bg(p.layer1)
                    .border(p.border_muted)
                    .border_width(1.0)
                    .corner_radii(metric::RADIUS)
                    .show(|f| {
                        f.push_style(Style::new().with_fg(p.icon_muted));
                        f.icon(icons.search, 14.0);
                        f.pop_style();
                        f.field("plugin_search", &mut state.plugin_search_buf)
                            .placeholder("Search server plugins…")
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
                    && f.action("Install folder…")
                        .id("plugins_install")
                        .icon(icons.folder)
                        .subtle()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    && let Some(uri) =
                        optics_window::pick_folder(Some("Select server plugin directory"))
                    && let Some(path) = optics_window::file_uri_to_path(&uri)
                {
                    actions.push(UserAction::InstallPlugin { source: path });
                }
            });
            f.row().items_center().gap(4.0).show(|f| {
                if f.action("Refresh")
                    .id("plugins_refresh_actions")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::RefreshPlugins);
                }
                if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon) {
                    for (label, kind) in [
                        ("Reload providers", PluginKind::Provider),
                        ("Reload tools", PluginKind::Tool),
                        ("Reload agents", PluginKind::Agent),
                    ] {
                        if f.action(label)
                            .id(match kind {
                                PluginKind::Provider => "plugins_reload_providers",
                                PluginKind::Tool => "plugins_reload_tools",
                                _ => "plugins_reload_roles",
                            })
                            .subtle()
                            .height(24.0)
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::ReloadPlugins(kind));
                        }
                    }
                }
                if state.server_plugins_loading {
                    f.text("loading…").size(text::MICRO).color(p.accent).show();
                }
            });
            f.row().height(1.0).bg(p.border_muted).show(|_| {});
            let query = state.plugin_search_buf.as_str().trim().to_lowercase();
            let plugins = state.server_plugins.clone();
            f.scroll_area("plugins_scroll").flex(1.0).show(|f| {
                f.column().cross(Align::Stretch).gap(4.0).show(|f| {
                    use nuo_protocol::plugin::bundle::Operation;
                    if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon) {
                        workflow_management(f, state, actions);
                    }
                    if let Some(view) = &state.extension_result {
                        super::view_renderer::render(
                            f,
                            "plugin-result",
                            view,
                            super::view_renderer::ViewContext {
                                state: &state.session.ui_view_state,
                                plugins: &state.desktop_plugins,
                            },
                            560.0,
                            actions,
                        );
                    }
                    for revision in &state.distributions {
                        let m = &revision.metadata;
                        let contract = &revision.contract;
                        if !matches_extension(
                            &query,
                            &m.id,
                            &m.name,
                            Some(&m.description),
                            &m.details.keywords,
                        ) && !contract.provides.groups().into_iter().any(|(group, ids)| {
                            !ids.is_empty()
                                && (group.contains(&query)
                                    || ids.iter().any(|id| id.contains(&query)))
                        }) {
                            continue;
                        }
                        f.text(&format!(
                            "{} · {} · {}",
                            m.name,
                            m.version,
                            revision.digest.chars().take(12).collect::<String>()
                        ))
                        .size(text::UI)
                        .color(p.text)
                        .show();
                        f.text(&m.description)
                            .size(text::SMALL)
                            .color(p.muted)
                            .wrap(true)
                            .show();
                        for (label, ids) in [
                            ("Requires tools", &contract.dependencies.tools),
                            ("Requires agents", &contract.dependencies.agents),
                        ] {
                            if !ids.is_empty() {
                                f.text(&format!("{label} · {}", ids.join(", ")))
                                    .size(text::SMALL)
                                    .color(p.muted)
                                    .wrap(true)
                                    .show();
                            }
                        }
                        for (group, ids) in contract.provides.groups() {
                            for id in ids {
                                let key = format!("{group}/{id}");
                                if let Some(request) = contract.permissions.get(&key) {
                                    f.text(&format!("{key} · {request}"))
                                        .size(text::SMALL)
                                        .color(p.muted)
                                        .wrap(true)
                                        .show();
                                }
                                let owner = nuo_protocol::extension_contract::MemberOrigin {
                                    extension: m.id.clone(),
                                    revision: revision.digest.clone(),
                                    member: id.clone(),
                                };
                                let runtime = owner.runtime_id();
                                let active = if group == "workflows" {
                                    state
                                        .revisions
                                        .iter()
                                        .any(|r| r.manifest.origin.as_ref() == Some(&owner))
                                } else {
                                    plugins.iter().any(|p| {
                                        p.id == runtime
                                            && p.kind.heading().eq_ignore_ascii_case(group)
                                    })
                                };
                                if active {
                                    f.text(&format!("Installed · {key}"))
                                        .size(text::SMALL)
                                        .color(p.muted)
                                        .show();
                                    continue;
                                }
                                if f.action(&format!("Activate {key}"))
                                    .id(&format!("activate-{}-{key}", revision.digest))
                                    .subtle()
                                    .height(24.0)
                                    .show()
                                    .clicked
                                {
                                    actions.push(UserAction::ActivateMember {
                                        digest: revision.digest.clone(),
                                        group: group.to_owned(),
                                        id: id.clone(),
                                    });
                                }
                            }
                        }
                        if f.action("Remove staged copy (keep installed members)")
                            .id(&format!("remove-{}", revision.digest))
                            .subtle()
                            .height(24.0)
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::RemoveDistribution(revision.digest.clone()));
                        }
                    }
                    for revision in &state.revisions {
                        let m = &revision.manifest;
                        if !matches_extension(
                            &query,
                            &m.id,
                            &m.name,
                            m.description.as_deref(),
                            &m.metadata.keywords,
                        ) {
                            continue;
                        }
                        let label = format!(
                            "{} · {} · {}",
                            m.name,
                            m.version,
                            revision.digest.chars().take(12).collect::<String>()
                        );
                        f.text(&label).size(text::UI).color(p.text).show();
                        if let Some(description) = &m.description {
                            f.text(description)
                                .size(text::SMALL)
                                .color(p.muted)
                                .wrap(true)
                                .show();
                        }
                        if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon)
                            && m.setup_trigger().is_some()
                        {
                            let open = state.setup_digest.as_ref() == Some(&revision.digest);
                            if f.action(if open {
                                "Cancel setup"
                            } else {
                                "Set up workflow"
                            })
                            .id(&format!("setup-{}", revision.digest))
                            .subtle()
                            .height(26.0)
                            .show()
                            .clicked
                            {
                                state.setup_digest = (!open).then(|| revision.digest.clone());
                                state.setup_review = None;
                                state.setup_values.clear();
                                state.setup_id.set("");
                                state.setup_prompt.set("");
                            }
                            if state.setup_digest.as_ref() == Some(&revision.digest) {
                                if let Some(session) = state.session.thread_id.clone() {
                                    f.text(&format!("Parent thread · {session}"))
                                        .size(text::SMALL)
                                        .color(p.muted)
                                        .wrap(true)
                                        .show();
                                    f.field("setup_id", &mut state.setup_id)
                                        .placeholder("New plan ID")
                                        .height(28.0)
                                        .show();
                                    f.field("setup_prompt", &mut state.setup_prompt)
                                        .placeholder("Objective (leave blank to use preset)")
                                        .height(28.0)
                                        .show();
                                    let input = state.setup_prompt.as_str();
                                    let prompt = input.trim();
                                    let mut request = nuo_protocol::plugin::setup::WorkflowSetup {
                                        values: workflow_inputs(
                                            f,
                                            revision,
                                            &mut state.setup_values,
                                            false,
                                        ),
                                        digest: revision.digest.clone(),
                                        schedule: state.setup_id.as_str().trim().into(),
                                        session,
                                        prompt: (!prompt.is_empty()).then(|| prompt.to_owned()),
                                        confirm: None,
                                    };
                                    if !state.server_plugins_loading
                                        && !request.schedule.is_empty()
                                        && f.action("Preview permissions and plan")
                                            .height(26.0)
                                            .show()
                                            .clicked
                                    {
                                        actions.push(UserAction::SetupWorkflow(request.clone()));
                                    }
                                    if let Some(review) =
                                        state.setup_review.as_ref().filter(|r| r.request == request)
                                    {
                                        for line in review.lines() {
                                            f.text(&line)
                                                .size(text::SMALL)
                                                .color(p.text)
                                                .wrap(true)
                                                .show();
                                        }
                                        if review.confirm.is_some()
                                            && !state.server_plugins_loading
                                            && f.action(
                                                "Accept server grants and create manual plan",
                                            )
                                            .height(28.0)
                                            .show()
                                            .clicked
                                        {
                                            request.confirm.clone_from(&review.confirm);
                                            actions.push(UserAction::SetupWorkflow(request));
                                        }
                                    }
                                } else {
                                    f.text("Open a saved user thread to set up this workflow.")
                                        .size(text::SMALL)
                                        .color(p.muted)
                                        .show();
                                }
                            }
                        }
                        for b in state
                            .bindings
                            .iter()
                            .filter(|b| b.revision.digest == revision.digest)
                        {
                            f.row().gap(6.0).items_center().show(|f| {
                                f.text(&b.schedule).size(text::SMALL).color(p.faint).show();
                                if state.active_kind()
                                    == Some(crate::state::ActiveBackendKind::LocalDaemon)
                                    && f.action("Manage")
                                        .id(&format!("manage-{}", b.schedule))
                                        .subtle()
                                        .height(24.0)
                                        .show()
                                        .clicked
                                {
                                    actions.push(workflow_view(b.schedule.clone()));
                                }
                                for a in b.available() {
                                    let trigger = a.operation == Operation::Trigger;
                                    if trigger
                                        && b.runtime
                                            .as_ref()
                                            .is_some_and(|r| r.signal_pending == Some(true))
                                    {
                                        continue;
                                    }
                                    let label = if trigger {
                                        format!("New run · {}", a.title)
                                    } else {
                                        a.title.clone()
                                    };
                                    if f.action(&label)
                                        .id(&format!("extension-{}-{}", b.schedule, a.id))
                                        .subtle()
                                        .height(24.0)
                                        .show()
                                        .clicked
                                    {
                                        actions.push(UserAction::InvokeExtension(b.invocation(
                                            a,
                                            trigger.then(|| uuid::Uuid::new_v4().to_string()),
                                        )));
                                    }
                                }
                            });
                            if let Some(runtime) = &b.runtime {
                                let attention = runtime
                                    .readiness
                                    .as_ref()
                                    .is_some_and(|r| r.needs_attention());
                                f.text(&runtime.summary())
                                    .size(text::SMALL)
                                    .color(if attention { p.warning } else { p.muted })
                                    .wrap(true)
                                    .show();
                                for line in runtime.details() {
                                    f.text(&line)
                                        .size(text::SMALL)
                                        .color(p.muted)
                                        .wrap(true)
                                        .show();
                                }
                            }
                        }
                    }
                    if !plugins.is_empty()
                        || (state.revisions.is_empty() && state.distributions.is_empty())
                    {
                        plugin_rows(&plugins, &query, f, actions);
                    }
                });
            });
        },
    );
    if let Some((close_clicked, _)) = out
        && close_clicked
    {
        actions.push(UserAction::TogglePluginsDrawer);
    }
}

pub(crate) fn export_transcript_dialog(state: &AppState, actions: &mut Vec<UserAction>) {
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
    if let Ok(path) = optics_window::pick_save_path(Some("Export Transcript"), Some(&default_name))
    {
        let content = transcript_markdown(&title, &state.session);
        actions.push(UserAction::ExportTranscriptTo { path, content });
    }
}
