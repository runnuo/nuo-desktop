//! Session inspector. Task progress and recent tool results share a view.
//! Management and approval actions live in the plugin dialog.
use nuo_protocol::TodoStatus;
use optics_app::ui::{Align, Color, Frame, Style};

use crate::state::settings::InspectorTab;
use crate::state::{ActiveBackendKind, AppState, ConnectionState, PluginTab, UserAction};
use crate::ui::hints::Hint;
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

pub fn build(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, width: f32) {
    let icons = state.icons;
    let p = theme::palette(f);
    let current_tab = state.inspector_tab;
    let title = state
        .current_thread()
        .map(|t| t.title.clone())
        .unwrap_or_else(|| "Inspector".to_string());

    f.push_id("inspector");
    f.column()
        .width(width)
        .cross(Align::Stretch)
        .gap(12.0)
        .padding_xy(12.0, 8.0)
        .bg(p.bg_deep)
        .show(|f| {
            f.row().items_center().gap(6.0).height(32.0).show(|f| {
                f.text("Inspector")
                    .size(text::H3)
                    .weight(590.0)
                    .color(p.text)
                    .show();
                super::flex_spacer(f);
                if f.icon_action("inspector_open_plugins", icons.plug)
                    .subtle()
                    .size(26.0, 26.0)
                    .show()
                    .hint(&state.hints, "Manage plugins")
                    .clicked
                {
                    actions.push(UserAction::TogglePluginsDrawer);
                }
                if f.icon_action("inspector_close", icons.close)
                    .subtle()
                    .size(26.0, 26.0)
                    .show()
                    .hint(&state.hints, "Close inspector")
                    .clicked
                {
                    actions.push(UserAction::ToggleInspector);
                }
            });

            let compact = width < 270. * state.text_scale;
            let selected = if p.dark { p.layer2 } else { p.dialog_fill };
            f.row()
                .gap(3.)
                .padding(3.)
                .bg(if p.dark { p.bg_base } else { p.layer2 })
                .corner_radii(11.)
                .show(|f| {
                    for tab in InspectorTab::ALL {
                        let active = tab == current_tab;
                        let (resp, ()) = f
                            .row()
                            .id_label(tab_id(tab.label()), tab.label())
                            .height(30.)
                            .flex(1.)
                            .align(Align::Center)
                            .items_center()
                            .corner_radii(metric::RADIUS)
                            .bg(if active { selected } else { Color::TRANSPARENT })
                            .style(
                                Style::new()
                                    .with_bg_hover(p.hover)
                                    .with_bg_pressed(p.pressed),
                            )
                            .show(|f| {
                                if compact {
                                    let icon = match tab {
                                        InspectorTab::Todos => icons.tasks,
                                        InspectorTab::Thread => icons.chat,
                                        InspectorTab::Queue => icons.layers,
                                        InspectorTab::Plugins => icons.plug,
                                    };
                                    f.push_style(Style::new().with_fg(if active {
                                        p.accent
                                    } else {
                                        p.muted
                                    }));
                                    f.icon(icon, 17.);
                                    f.pop_style();
                                    return;
                                }
                                f.text(tab.label())
                                    .size(text::SMALL)
                                    .weight(if active { 560.0 } else { 440.0 })
                                    .color(if active { p.text } else { p.muted })
                                    .show();
                            });
                        if compact {
                            resp.hint(&state.hints, tab.label());
                        }
                        if resp.clicked {
                            actions.push(UserAction::SelectInspectorTab(tab));
                        }
                    }
                });

            f.scroll_area("inspector_scroll").flex(1.0).show(|f| {
                let content_width = width - 24.;
                f.column()
                    .width(content_width)
                    .cross(Align::Stretch)
                    .gap(8.0)
                    .show(|f| match current_tab {
                        InspectorTab::Todos => {
                            f.column()
                                .cross(Align::Stretch)
                                .gap(12.)
                                .padding(12.)
                                .corner_radii(13.)
                                .bg(p.rail_fill())
                                .show(|f| {
                                    render_todos(content_width - 24., state, f, actions, &p);
                                });
                            results(content_width, state, f, actions, &p);
                        }
                        InspectorTab::Queue => {
                            render_queue(content_width, state, f, actions, icons, &p)
                        }
                        InspectorTab::Thread => {
                            render_thread(content_width, state, f, &title, actions, &p)
                        }
                        InspectorTab::Plugins => render_plugins(state, f, actions, icons, &p),
                    });
            });
        });
    f.pop_id();
}

fn tab_id(label: &str) -> &str {
    match label {
        "Tasks" => "inspector_tab_todos",
        "Queue" => "inspector_tab_queue",
        "Thread" => "inspector_tab_thread",
        _ => "inspector_tab_plugins",
    }
}

fn render_todos(
    width: f32,
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
) {
    let (done, total) = state.todo_progress();
    if total == 0 {
        f.text("No tasks yet").size(text::UI).weight(550.0).show();
        f.text("The agent’s plan will appear here.")
            .size(text::SMALL)
            .color(p.muted)
            .max_width(width - 24.0)
            .wrap(true)
            .show();
        return;
    }
    f.row().items_center().gap(8.0).show(|f| {
        f.text(&format!("{done} of {total} complete"))
            .size(text::SMALL)
            .color(p.muted)
            .show();
        super::flex_spacer(f);
        if f.icon_action("toggle_dock", state.icons.panel)
            .size(24., 24.)
            .subtle()
            .height(24.0)
            .show()
            .hint(&state.hints, "Expand or collapse tasks above the composer")
            .clicked
        {
            actions.push(UserAction::ToggleTodos);
        }
    });
    f.progress(done as f32 / total as f32, width, 5.0);
    for (idx, item) in state.session.todos.iter().enumerate() {
        f.push_id_int(idx as i64);
        let (glyph, color) = match item.status {
            TodoStatus::Completed => ("✓", p.success),
            TodoStatus::InProgress => ("●", p.accent),
            TodoStatus::Cancelled => ("–", p.faint),
            TodoStatus::Pending => ("○", p.faint),
        };
        f.row().cross(Align::Start).gap(8.0).show(|f| {
            f.text(glyph).size(text::SMALL).color(color).show();
            f.text(&item.content)
                .max_width(width - 24.0)
                .wrap(true)
                .size(text::UI)
                .color(match item.status {
                    TodoStatus::Completed | TodoStatus::Cancelled => p.faint,
                    TodoStatus::InProgress => p.accent,
                    TodoStatus::Pending => p.text,
                })
                .flex(1.0)
                .show();
        });
        f.pop_id();
    }
}

fn render_queue(
    width: f32,
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: crate::ui::icons::IconSet,
    p: &Palette,
) {
    let (items, paused) = state.effective_queue();
    if items.is_empty() && !paused {
        f.text("Queue is empty").size(text::UI).weight(550.0).show();
        f.text("Send a follow-up during a turn to queue it.")
            .size(text::SMALL)
            .color(p.muted)
            .max_width(width - 24.0)
            .wrap(true)
            .show();
        return;
    }
    f.row().items_center().gap(6.0).show(|f| {
        f.text(&format!("{} queued", items.len()))
            .size(text::SMALL)
            .color(if paused { p.warning } else { p.muted })
            .show();
        if paused {
            f.text("paused").size(text::MICRO).color(p.warning).show();
        }
        super::flex_spacer(f);
        if f.action(if paused { "Resume" } else { "Pause" })
            .id("inspector_queue_pause")
            .subtle()
            .height(24.0)
            .show()
            .clicked
        {
            actions.push(UserAction::ToggleQueuePaused);
        }
        if f.action("Clear")
            .id("inspector_queue_clear")
            .subtle()
            .height(24.0)
            .show()
            .clicked
        {
            actions.push(UserAction::ClearQueue);
        }
    });
    if items.is_empty() {
        f.text("Follow-ups queued while a turn is running appear here.")
            .size(text::SMALL)
            .color(p.muted)
            .max_width(width - 24.0)
            .wrap(true)
            .show();
        return;
    }
    for (idx, item) in items.iter().enumerate() {
        f.push_id_int(idx as i64);
        f.row().cross(Align::Start).gap(6.0).show(|f| {
            f.text(&format!("{}.", idx + 1))
                .size(text::MICRO)
                .color(p.faint)
                .show();
            let text = item
                .display_text
                .clone()
                .unwrap_or_else(|| item.text.clone());
            f.text(&text)
                .max_width(width - 62.0)
                .wrap(true)
                .size(text::UI)
                .flex(1.0)
                .show();
            if f.icon_action("inspector_queue_remove", icons.close)
                .subtle()
                .size(20.0, 20.0)
                .show()
                .hint(&state.hints, "Remove")
                .clicked
            {
                actions.push(UserAction::RemoveQueued(item.id.clone()));
            }
        });
        f.pop_id();
    }
}

fn render_thread(
    width: f32,
    state: &mut AppState,
    f: &mut Frame<'_>,
    title: &str,
    actions: &mut Vec<UserAction>,
    p: &Palette,
) {
    let session_thread = state.session.thread_id.clone();
    let info = [
        ("Title", title.to_string()),
        (
            "Thread",
            state
                .session
                .thread_id
                .clone()
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Backend",
            match &state.connection {
                ConnectionState::Ready { kind, endpoint } => {
                    format!("{} · {endpoint}", kind.label())
                }
                ConnectionState::Connecting { label } => format!("Connecting · {label}"),
                ConnectionState::Disconnected => "Disconnected".to_string(),
                ConnectionState::Error(err) => format!("Error · {err}"),
            },
        ),
        ("Workspace", state.session_workspace()),
        (
            "Agent",
            state
                .session
                .header_identity_label()
                .unwrap_or_else(|| "—".into()),
        ),
        (
            "Provider",
            if state.session.provider.is_empty() {
                "—".to_string()
            } else {
                state.session.provider.clone()
            },
        ),
        (
            "Model",
            if state.session.model.is_empty() {
                "—".to_string()
            } else {
                state.session.model.clone()
            },
        ),
        (
            "Effort",
            state
                .session
                .effort
                .clone()
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Thinking",
            state
                .session
                .thinking
                .map(|t| if t { "on" } else { "off" }.to_string())
                .unwrap_or_else(|| "—".to_string()),
        ),
        ("Round", state.session.round_counter.to_string()),
        ("Messages", state.session.messages.len().to_string()),
        (
            "Context",
            state
                .session
                .context_tokens
                .map(|t| format!("{t} tokens"))
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Mode",
            format!(
                "{}{}",
                if state.session.unattended {
                    "unattended"
                } else {
                    "attended"
                },
                match state.session.confinement {
                    Some(true) => " · confined",
                    Some(false) => " · unconfined",
                    None => "",
                }
            ),
        ),
        (
            "Commands",
            format!("{} recorded", state.session.commands.len()),
        ),
    ];
    for (key, value) in info {
        f.row().cross(Align::Start).gap(8.0).show(|f| {
            f.text(key)
                .size(text::SMALL)
                .color(p.faint)
                .width(64.0)
                .show();
            f.text(&value)
                .size(text::SMALL)
                .color(p.muted)
                .max_width(width - 72.0)
                .wrap(true)
                .flex(1.0)
                .show();
        });
    }
    if let Some(thread_id) = session_thread {
        f.spacer(8.);
        f.column().cross(Align::Stretch).gap(6.0).show(|f| {
            f.text("Rename thread")
                .size(text::UI)
                .weight(530.0)
                .color(p.text)
                .show();
            f.field("inspector_rename_input", &mut state.rename_title_buf)
                .placeholder("Thread title")
                .height(30.0)
                .style(
                    Style::new()
                        .with_bg(p.rail_fill())
                        .with_bg_hover(Color::TRANSPARENT)
                        .with_padding(8.0),
                )
                .show();
            if f.action("Save title")
                .id("inspector_rename_save")
                .primary()
                .height(metric::ROW)
                .show()
                .clicked
            {
                let new_title = state.rename_title_buf.as_str().into_owned();
                actions.push(UserAction::RenameThread {
                    id: thread_id.clone(),
                    title: new_title,
                });
            }
        });
    }
}

fn results(
    width: f32,
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
) {
    let session = &state.session;
    let cards = session
        .messages
        .iter()
        .flat_map(|msg| msg.tool_cards.iter())
        .chain(&session.streaming_tools)
        .rev()
        .take(5);
    for (i, card) in cards.enumerate() {
        if i == 0 {
            f.spacer(6.);
            f.row().items_center().gap(6.).show(|f| {
                f.push_style(Style::new().with_fg(p.muted));
                f.icon(state.icons.terminal, 16.);
                f.pop_style();
                f.text("Recent tools")
                    .size(text::UI)
                    .weight(590.)
                    .color(p.text)
                    .show();
            });
        }
        f.push_id(&card.id);
        super::chat::render_tool_rows(
            f,
            width,
            std::slice::from_ref(card),
            &session.tool_display,
            session.workspace_root.as_deref(),
            super::view_renderer::ViewContext {
                state: &session.ui_view_state,
                plugins: &state.desktop_plugins,
            },
            state.icons,
            actions,
        );
        f.pop_id();
    }
}

fn render_plugins(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: crate::ui::icons::IconSet,
    p: &Palette,
) {
    let local = &state.desktop_plugins;
    let errors = local.diagnostics.len() + local.extensions.diagnostics.len();
    let daemon = state.active_kind() == Some(ActiveBackendKind::LocalDaemon);
    let remote = state.active_kind() == Some(ActiveBackendKind::Remote);
    for (tab, icon, title, summary) in [
        (
            PluginTab::Desktop,
            icons.layers,
            "Desktop",
            format!("{} display plugins · {errors} issues", local.active.len()),
        ),
        (
            PluginTab::Server,
            icons.plug,
            "Server",
            format!("{} plugins", state.server_plugins.len()),
        ),
        (
            PluginTab::Workflows,
            icons.branch,
            "Workflows",
            format!("{} schedules", state.bindings.len()),
        ),
    ] {
        if (tab == PluginTab::Server && !daemon)
            || (tab == PluginTab::Workflows && !(daemon || remote))
        {
            continue;
        }
        let (row, ()) = f
            .row()
            .id_label(title, title)
            .items_center()
            .padding(10.)
            .gap(9.)
            .bg(p.rail_fill())
            .corner_radii(11.)
            .style(
                Style::new()
                    .with_bg_hover(p.hover)
                    .with_bg_pressed(p.pressed),
            )
            .show(|f| {
                f.push_style(Style::new().with_fg(p.accent));
                f.icon(icon, 18.);
                f.column().flex(1.).cross(Align::Stretch).gap(3.).show(|f| {
                    f.text(title)
                        .size(text::UI)
                        .weight(580.)
                        .color(p.text)
                        .ellipsis()
                        .show();
                    f.text(&summary)
                        .size(text::SMALL)
                        .color(if tab == PluginTab::Desktop && errors > 0 {
                            p.danger
                        } else {
                            p.muted
                        })
                        .ellipsis()
                        .show();
                });
                f.icon(icons.right, 14.);
                f.pop_style();
            });
        if row.clicked {
            actions.push(UserAction::OpenPluginTab(tab));
        }
    }
    if !remote
        && !daemon
        && f.action("Run mode and servers")
            .icon(icons.plug)
            .subtle()
            .height(32.)
            .show()
            .clicked
    {
        actions.push(UserAction::ToggleConnectionPanel);
    }
}
