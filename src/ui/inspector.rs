//! Right inspector rail: compact tabs for tasks, queue, thread metadata, and
//! plugin admission, styled after OpenCode's side panels.

use nuo_protocol::TodoStatus;
use optics_ui::{Align, BorderEdges, Color, Frame, Style};

use crate::state::settings::InspectorTab;
use crate::state::{AppState, ConnectionState, UserAction};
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
        .gap(8.0)
        .padding_xy(10.0, 8.0)
        .bg(p.bg_deep)
        .border(p.border_muted)
        .border_width(1.0)
        .border_edges(BorderEdges::LEFT)
        .show(|f| {
            f.row().items_center().gap(6.0).height(32.0).show(|f| {
                f.text("Inspector")
                    .size(text::UI)
                    .weight(530.0)
                    .color(p.text)
                    .show();
                super::flex_spacer(f);
                if f.icon_action("inspector_open_plugins", icons.plug)
                    .tooltip("Server plugins")
                    .subtle()
                    .size(26.0, 26.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::TogglePluginsDrawer);
                }
                if f.icon_action("inspector_close", icons.close)
                    .tooltip("Close inspector")
                    .subtle()
                    .size(26.0, 26.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::ToggleInspector);
                }
            });

            f.row().gap(2.0).show(|f| {
                for tab in InspectorTab::ALL {
                    let active = tab == current_tab;
                    let (resp, ()) = f
                        .row()
                        .id_label(tab_id(tab.label()), tab.label())
                        .height(24.0)
                        .padding_xy(4.0, 0.0)
                        .items_center()
                        .corner_radii(metric::RADIUS)
                        .bg(if active { p.layer2 } else { Color::TRANSPARENT })
                        .style(
                            Style::new()
                                .with_bg_hover(p.hover)
                                .with_bg_pressed(p.pressed),
                        )
                        .show(|f| {
                            f.text(tab.label())
                                .size(text::SMALL)
                                .weight(if active { 530.0 } else { 440.0 })
                                .color(if active { p.text } else { p.muted })
                                .show();
                        });
                    if resp.clicked {
                        actions.push(UserAction::SelectInspectorTab(tab));
                    }
                }
            });

            f.row().height(1.0).bg(p.border_muted).show(|_| {});

            f.scroll_area("inspector_scroll").flex(1.0).show(|f| {
                f.column()
                    .width(width - 22.0)
                    .cross(Align::Stretch)
                    .gap(8.0)
                    .show(|f| match current_tab {
                        InspectorTab::Todos => render_todos(width - 22.0, state, f, actions, &p),
                        InspectorTab::Queue => {
                            render_queue(width - 22.0, state, f, actions, icons, &p)
                        }
                        InspectorTab::Thread => {
                            render_thread(width - 22.0, state, f, &title, actions, &p)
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
        if f.action("Dock")
            .id("inspector_todo_dock")
            .subtle()
            .height(24.0)
            .show()
            .clicked
        {
            actions.push(UserAction::ToggleTodos);
        }
    });
    f.progress(done as f32 / total as f32, 160.0, 5.0);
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
                .color(if matches!(item.status, TodoStatus::Completed) {
                    p.muted
                } else {
                    p.text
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
                .tooltip("Remove")
                .subtle()
                .size(20.0, 20.0)
                .show()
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
        f.row().height(1.0).bg(p.border_muted).show(|_| {});
        f.column().cross(Align::Stretch).gap(6.0).show(|f| {
            f.text("Rename session")
                .size(text::UI)
                .weight(530.0)
                .color(p.text)
                .show();
            f.field("inspector_rename_input", &mut state.rename_title_buf)
                .placeholder("Session title")
                .height(30.0)
                .style(
                    Style::new()
                        .with_bg(p.layer1)
                        .with_border(p.border_muted)
                        .with_padding(6.0),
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

fn render_plugins(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    icons: crate::ui::icons::IconSet,
    p: &Palette,
) {
    f.row().items_center().gap(6.0).show(|f| {
        f.text(&format!("{} server plugins", state.server_plugins.len()))
            .size(text::SMALL)
            .color(p.muted)
            .show();
        super::flex_spacer(f);
        if f.action("Refresh")
            .id("inspector_refresh_plugins")
            .icon(icons.refresh)
            .subtle()
            .height(24.0)
            .show()
            .clicked
        {
            actions.push(UserAction::RefreshPlugins);
        }
    });
    if state.server_plugins.is_empty() {
        f.text("No plugins reported.")
            .size(text::SMALL)
            .color(p.muted)
            .show();
        return;
    }
    for (idx, plugin) in state.server_plugins.iter().enumerate() {
        f.push_id_int(idx as i64);
        f.column()
            .cross(Align::Stretch)
            .gap(2.0)
            .padding_xy(8.0, 6.0)
            .bg(p.layer1)
            .corner_radii(metric::RADIUS)
            .show(|f| {
                f.text(&format!("{}  {}", plugin.name, plugin.id))
                    .size(text::SMALL)
                    .weight(530.0)
                    .color(p.text)
                    .ellipsis()
                    .show();
                f.text(&format!(
                    "{:?} · {} · {}",
                    plugin.kind,
                    plugin.runtime,
                    plugin.admission.as_str()
                ))
                .size(text::MICRO)
                .color(p.faint)
                .show();
                f.row().gap(4.0).show(|f| {
                    if matches!(
                        plugin.admission,
                        nuo_protocol::PluginAdmission::Pending
                            | nuo_protocol::PluginAdmission::DigestChanged
                            | nuo_protocol::PluginAdmission::Revoked
                            | nuo_protocol::PluginAdmission::Expired
                    ) && f
                        .action("Approve")
                        .id("inspector_plugin_approve")
                        .subtle()
                        .height(22.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ApprovePlugin {
                            kind: plugin.kind,
                            id: plugin.id.clone(),
                        });
                    }
                    if plugin.admission == nuo_protocol::PluginAdmission::Trusted
                        && f.action("Revoke")
                            .id("inspector_plugin_revoke")
                            .subtle()
                            .height(22.0)
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::RevokePlugin {
                            kind: plugin.kind,
                            id: plugin.id.clone(),
                        });
                    }
                });
            });
        f.pop_id();
    }
}
