//! Prompt editor, session controls and completion menus.

use nuo_protocol::unavailable::NO_PROVIDER_ID;
use nuo_protocol::{ComposerCompletion, PluginAdmission, PluginKind, QueuedMessage};
use optics_app::ui::patterns::{MenuItem, PopupMenu};
use optics_app::ui::{
    Align, Band, Color, Frame, IconId, Input, Insets, LayoutOpts, PlaceOpts, Rect, Response, Style,
    key, mods,
};
use optics_app::window::FileDialog;

use crate::state::{ActiveBackendKind, AppState, PluginSummary, UserAction};
use crate::ui::hints::Hint;
use crate::ui::layout::{LayoutMetrics, metric, text};
use crate::ui::theme::{self, Palette};

const BUILTIN_SLASH: &[(&str, &str)] = &[
    ("new", "Start a new thread"),
    ("settings", "Open settings"),
    ("model", "Switch the active model"),
    ("mcp", "View MCP servers or reconnect one by name"),
    ("extensions", "Browse the extension marketplace"),
    ("plugins", "Manage plugins"),
    ("connection", "Choose Standalone, Local plugins or Client"),
    ("theme", "Cycle the color scheme"),
    ("find", "Find in the thread"),
    ("copy", "Copy the transcript as Markdown"),
    ("export", "Export the transcript to a file"),
    ("sidebar", "Toggle the sidebar"),
    ("inspector", "Toggle the inspector"),
    ("queue", "Show the follow-up queue"),
    ("tasks", "Show the task list"),
    ("agent", "Set the agent for the next thread"),
    ("help", "Show keyboard shortcuts"),
];

fn wire_connected(state: &AppState) -> bool {
    matches!(
        state.active_kind(),
        Some(ActiveBackendKind::Remote | ActiveBackendKind::LocalDaemon)
    )
}

fn needs_local_model(state: &AppState) -> bool {
    state.is_local()
        && state.session.provider == NO_PROVIDER_ID
        && state.session.model == NO_PROVIDER_ID
}

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    metrics: &LayoutMetrics,
) {
    let p = theme::palette(f);
    let icons = state.icons;

    let inspecting_tasks = metrics.inspector_w > 0.
        && state.inspector_tab == crate::state::settings::InspectorTab::Todos;
    if !inspecting_tasks && !state.session.todos.is_empty() {
        f.push_id("todo_dock");
        let (done, total) = state.todo_progress();
        let todos = &state.session.todos;
        let expanded = state.todos_expanded;
        f.row().align(Align::Start).show(|f| {
            f.column()
                .max_width(420.0)
                .cross(Align::Stretch)
                .bg(p.layer1)
                .corner_radii(metric::RADIUS_LG)
                .show(|f| {
                    f.row()
                        .items_center()
                        .gap(6.0)
                        .padding_xy(6.0, 2.0)
                        .show(|f| {
                            if f.action(&format!("{done}/{total} tasks"))
                                .id("todo_toggle")
                                .icon(icons.tasks)
                                .subtle()
                                .active(expanded)
                                .height(28.0)
                                .show()
                                .clicked
                            {
                                actions.push(UserAction::ToggleTodos);
                            }
                            let ratio = if total == 0 {
                                0.0
                            } else {
                                done as f32 / total as f32
                            };
                            f.progress(ratio, 110.0, 5.0);
                            if f.icon_action("open_tasks", icons.panel)
                                .size(26.0, 26.0)
                                .subtle()
                                .show()
                                .hint(&state.hints, "View all tasks")
                                .clicked
                            {
                                actions.push(UserAction::SelectInspectorTab(
                                    crate::state::settings::InspectorTab::Todos,
                                ));
                            }
                        });
                    if expanded {
                        f.column()
                            .cross(Align::Stretch)
                            .gap(2.0)
                            .padding_xy(10.0, 2.0)
                            .show(|f| {
                                for (idx, item) in todos.iter().take(3).enumerate() {
                                    f.push_id_int(idx as i64);
                                    let (glyph, color) = match item.status {
                                        nuo_protocol::TodoStatus::Completed => ("✓", p.success),
                                        nuo_protocol::TodoStatus::InProgress => ("●", p.accent),
                                        nuo_protocol::TodoStatus::Cancelled => ("–", p.faint),
                                        nuo_protocol::TodoStatus::Pending => ("○", p.faint),
                                    };
                                    f.row().cross(Align::Start).gap(8.0).show(|f| {
                                        f.text(glyph).size(text::SMALL).color(color).show();
                                        f.text(&item.content)
                                            .ellipsis()
                                            .size(text::SMALL)
                                            .color(
                                                if matches!(
                                                    item.status,
                                                    nuo_protocol::TodoStatus::Completed
                                                ) {
                                                    p.muted
                                                } else {
                                                    p.text
                                                },
                                            )
                                            .flex(1.0)
                                            .show();
                                    });
                                    f.pop_id();
                                }
                            });
                        if total > 3
                            && f.action(&format!("View all {total} tasks"))
                                .subtle()
                                .height(24.0)
                                .show()
                                .clicked
                        {
                            actions.push(UserAction::SelectInspectorTab(
                                crate::state::settings::InspectorTab::Todos,
                            ));
                        }
                        f.spacer(4.0);
                    }
                });
        });
        f.pop_id();
    }

    // Follow-up queue
    let (queue_items, queue_paused) = state.effective_queue();
    let queue_items: Vec<QueuedMessage> = queue_items.to_vec();
    if !queue_items.is_empty() || queue_paused {
        f.push_id("queue_dock");
        f.column()
            .cross(Align::Stretch)
            .padding_xy(8.0, 4.0)
            .bg(p.layer1)
            .corner_radii(metric::RADIUS_LG)
            .show(|f| {
                f.row().items_center().gap(6.0).show(|f| {
                    f.text(&format!("Queue · {}", queue_items.len()))
                        .size(text::SMALL)
                        .weight(530.0)
                        .color(if queue_paused { p.warning } else { p.muted })
                        .show();
                    if queue_paused {
                        f.text("paused").size(text::MICRO).color(p.warning).show();
                    }
                    super::flex_spacer(f);
                    if f.action(if queue_paused { "Resume" } else { "Pause" })
                        .id("queue_toggle_pause")
                        .subtle()
                        .height(24.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ToggleQueuePaused);
                    }
                    if f.action("Clear")
                        .id("queue_clear")
                        .subtle()
                        .height(24.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ClearQueue);
                    }
                });
                for (idx, item) in queue_items.iter().take(4).enumerate() {
                    f.push_id_int(idx as i64);
                    f.row()
                        .items_center()
                        .gap(6.0)
                        .padding_xy(2.0, 1.0)
                        .show(|f| {
                            let text = item
                                .display_text
                                .clone()
                                .unwrap_or_else(|| item.text.clone());
                            f.text(&text)
                                .size(text::SMALL)
                                .ellipsis()
                                .flex(1.0)
                                .color(p.muted)
                                .show();
                            if f.icon_action("queue_remove", icons.close)
                                .subtle()
                                .size(22.0, 22.0)
                                .show()
                                .hint(&state.hints, "Remove queued message")
                                .clicked
                            {
                                actions.push(UserAction::RemoveQueued(item.id.clone()));
                            }
                        });
                    f.pop_id();
                }
                if queue_items.len() > 4 {
                    f.text(&format!("… {} more queued", queue_items.len() - 4))
                        .size(text::MICRO)
                        .color(p.faint)
                        .show();
                }
            });
        f.pop_id();
    }

    f.push_id("composer");
    let draft = state.composer_buf.as_str();
    let max_rows = if metrics.window_h < 640.0 { 2 } else { 5 };
    let rows = draft.split('\n').take(max_rows).count().max(2) as u32;
    let has_suggestions = input.pressed_keys().any(|ev| ev.key == key::TAB)
        && (!state.completions.is_empty() || !slash_suggestions(state, &draft).is_empty());
    let can_submit = state.session.first_prompt.is_none()
        && !state.modal_open()
        && !f.has_open_overlay()
        && input.preedit().is_none()
        && input.text().is_empty();
    let submit_key = input
        .pressed_keys()
        .any(|ev| ev.key == key::RETURN && !ev.repeat)
        && matches!(input.mods(), 0 | mods::CTRL | mods::SUPER);
    let mut trigger_send = false;
    f.column()
        .cross(Align::Stretch)
        .gap(8.0)
        .padding(Insets::trbl(14.0, 10.0, 8.0, 10.0))
        .bg(p.composer_fill)
        .corner_radii(20.0)
        .shadow(p.raised_shadow)
        .show(|f| {
            f.column().padding_xy(6.0, 0.0).show(|f| {
                // Look up the field within its layout scope. An ID on the outer
                // column would turn the whole card into a hoverable button.
                let anchor = f.node_bounds("composer_input").map(|r| Rect {
                    x: r.x - 16.,
                    y: r.y - 14.,
                    w: metrics.dock_w,
                    ..r
                });
                let hint = if state.session.is_streaming {
                    "Queue a follow-up…"
                } else if metrics.dock_w < 400.0 {
                    "Ask Nuo…"
                } else if !wire_connected(state) {
                    "Ask Nuo anything, or type / for commands"
                } else {
                    "Ask Nuo, / for commands, @ for files and skills"
                };
                let focus = std::mem::take(&mut state.focus_draft);
                if focus {
                    f.focus("composer_input");
                }
                let field = f
                    .field("composer_input", &mut state.composer_buf)
                    .width(metrics.dock_w - 34.0)
                    .multiline(true)
                    .rows(rows)
                    // Optics inserts a newline in multiline fields on every Return.
                    // Keep the draft intact on submit, including in the middle of a line.
                    .readonly(submit_key && input.text().is_empty())
                    .accept_tab(has_suggestions && can_submit && input.mods() == 0)
                    .placeholder(hint)
                    .style(
                        Style::new()
                            .with_font_size(15.0)
                            .with_bg(Color::TRANSPARENT)
                            .with_padding(0.0),
                    )
                    .show();
                trigger_send = submit_key && can_submit && (field.focused || input.mods() != 0);
                if focus {
                    f.textedit_set_caret(
                        "composer_input",
                        state.composer_buf.as_str().len() as u32,
                    );
                }
                if !trigger_send {
                    suggestions(state, f, actions, anchor, field.tabbed, &p);
                }
            });
            trigger_send |= toolbar(state, f, actions, metrics.dock_w, &p);
        });

    if trigger_send {
        let text = state.composer_buf.as_str().into_owned();
        if !text.trim().is_empty() {
            if needs_local_model(state) && !text.trim_start().starts_with('/') {
                actions.push(UserAction::OpenModelPicker);
            } else {
                actions.push(UserAction::SendPrompt(text));
            }
        }
    }
    f.pop_id();
    super::workspace::picker(state, f, actions, metrics, 0.);
}

fn toolbar(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    width: f32,
    p: &Palette,
) -> bool {
    let icons = state.icons;
    let streaming = state.session.is_streaming;
    let has_agents = has_agents(state);
    let commands = width >= 380.0;
    // Reserve the end controls and all inter-item gaps before fitting variable labels.
    let available =
        width - 110.0 - if commands { 36.0 } else { 0.0 } - if streaming { 40.0 } else { 0.0 };
    let agent_w = if has_agents {
        (available * 0.44).clamp(32.0, 174.0)
    } else {
        0.0
    };

    f.row()
        .height(metric::TOOLBAR)
        .gap(4.0)
        .items_center()
        .show_flat(|f| {
            let secondary = Style::new()
                .with_font_size(18.0)
                .with_fg(p.muted)
                .with_corner_radius(10.0);
            if f.icon_action("composer_attach", icons.attach)
                .subtle()
                .style(secondary)
                .size(32.0, 32.0)
                .show()
                .hint(&state.hints, "Insert a file path")
                .clicked
                && let Some(path) = super::dialogs::local_path(
                    FileDialog::new().title("Mention File").pick_path(),
                    &mut state.toasts,
                )
            {
                let mut next = state.composer_buf.as_str().into_owned();
                if !next.is_empty() && !next.ends_with(char::is_whitespace) {
                    next.push(' ');
                }
                next.push('@');
                next.push_str(&path);
                state.composer_buf.set(&next);
                state.focus_draft = true;
            }
            if commands
                && f.icon_action("composer_commands", icons.command)
                    .subtle()
                    .style(secondary)
                    .size(32.0, 32.0)
                    .show()
                    .hint(&state.hints, "Open commands (Ctrl+K)")
                    .clicked
            {
                actions.push(UserAction::OpenPalette);
            }
            let session = &state.session;
            let model = session
                .available_models
                .iter()
                .find(|m| m.model == session.model && m.provider == session.provider);
            let model_label = if needs_local_model(state) {
                "Set up model"
            } else if session.model.is_empty() || session.model == NO_PROVIDER_ID {
                "Select model"
            } else {
                model
                    .map(|m| m.display_name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&session.model)
            };
            let model_tip = if needs_local_model(state) {
                "Configure a local API key (Ctrl+M)".to_string()
            } else if session.provider.is_empty() {
                format!("{model_label} (Ctrl+M)")
            } else {
                format!("{} / {} (Ctrl+M)", session.provider, session.model)
            };
            if picker(
                state,
                f,
                "composer_model",
                icons.model,
                model_label,
                &model_tip,
                available - agent_w,
            )
            .clicked
            {
                actions.push(UserAction::OpenModelPicker);
            }
            if has_agents {
                agent_picker(state, f, actions, agent_w);
            }
            super::flex_spacer(f);

            if streaming
                && f.icon_action("composer_stop", icons.stop)
                    .style(
                        Style::new()
                            .with_corner_radius(18.0)
                            .with_font_size(18.0)
                            .with_fg(p.danger)
                            .with_bg(p.danger.with_alpha(25)),
                    )
                    .size(36.0, 36.0)
                    .show()
                    .hint(&state.hints, "Stop the current turn")
                    .clicked
            {
                actions.push(UserAction::InterruptRound);
            }

            let waiting = state.session.first_prompt.is_some();
            let (id, tip) = if waiting {
                ("composer_send", "Preparing the thread…")
            } else if needs_local_model(state)
                && !state.composer_buf.as_str().trim_start().starts_with('/')
            {
                ("composer_send", "Set up a model to send (Enter)")
            } else if streaming {
                ("composer_queue", "Queue follow-up (Enter)")
            } else {
                ("composer_send", "Send (Enter) · Shift+Enter for a new line")
            };
            let disabled = waiting || state.composer_buf.as_str().trim().is_empty();
            f.icon_action(id, icons.send)
                .style(
                    Style::new()
                        .with_corner_radius(18.)
                        .with_font_size(20.)
                        .with_accent(if disabled { p.faint } else { p.accent }),
                )
                .disabled(disabled)
                .primary()
                .size(36.0, 36.0)
                .show()
                .hint(&state.hints, tip)
                .clicked
        })
}

pub(super) fn picker(
    state: &AppState,
    f: &mut Frame<'_>,
    id: &str,
    icon: IconId,
    label: &str,
    tooltip: &str,
    max_width: f32,
) -> Response {
    let p = theme::palette(f);
    let show_label = max_width >= 94.0;
    let width = if show_label {
        (f.measure_text(label, text::UI * state.text_scale).width + 62.0).min(max_width)
    } else {
        32.0
    };
    f.row()
        .id_label(id, label)
        .width(width)
        .height(32.0)
        .padding_xy(8.0, 0.0)
        .gap(6.0)
        .items_center()
        .corner_radii(10.0)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.push_style(Style::new().with_fg(p.muted));
            f.icon(icon, 16.0);
            if show_label {
                f.text(label)
                    .size(text::UI)
                    .weight(510.0)
                    .color(p.text)
                    .flex(1.0)
                    .ellipsis()
                    .show();
                f.icon(state.icons.down, 12.0);
            }
            f.pop_style();
        })
        .0
        .hint(&state.hints, tooltip)
}

pub(super) fn has_agents(state: &AppState) -> bool {
    wire_connected(state)
        && (state.selected_role.is_some()
            || state
                .server_plugins
                .iter()
                .any(|p| p.kind == PluginKind::Agent))
}

pub(super) fn agent_picker(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    width: f32,
) {
    const MENU: &str = "agent_menu";
    let icons = state.icons;
    let agents = state
        .server_plugins
        .iter()
        .filter(|p| p.kind == PluginKind::Agent);
    let selected = state.selected_role.as_deref();
    fn name(agent: &PluginSummary) -> &str {
        if agent.name.is_empty() {
            &agent.id
        } else {
            &agent.name
        }
    }
    let label = agents
        .clone()
        .find(|p| Some(p.id.as_str()) == selected)
        .map(name)
        .or(selected)
        .unwrap_or("Server default");
    let button = picker(
        state,
        f,
        "composer_role",
        icons.sparkles,
        &format!("Next · {label}"),
        &format!("Agent for new threads · {label}"),
        width,
    );
    if button.clicked {
        f.place_toggle(MENU);
    }
    if !f.place_is_open(MENU) {
        return;
    }
    let mut items = vec![if selected.is_none() {
        MenuItem::new("Server default").icon(icons.check)
    } else {
        MenuItem::new("Server default")
    }];
    for agent in agents.clone() {
        let mut item = MenuItem::new(name(agent)).disabled(!matches!(
            agent.admission,
            PluginAdmission::Trusted | PluginAdmission::NotRequired
        ));
        if Some(agent.id.as_str()) == selected {
            item = item.icon(icons.check);
        }
        items.push(item);
    }
    if let Some(index) = PopupMenu::new(MENU)
        .width(240.0)
        .show(f, button.rect, &items)
    {
        let next = index
            .checked_sub(1)
            .and_then(|i| agents.clone().nth(i))
            .map(|agent| agent.id.clone());
        actions.push(UserAction::SelectRole(next));
    }
}

fn suggestions(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    anchor: Option<Rect>,
    complete_first: bool,
    p: &Palette,
) {
    let draft = state.composer_buf.as_str();
    if draft != state.last_completion_draft {
        state.completions.clear();
        if wire_connected(state)
            && (draft.starts_with('/')
                || nuo_protocol::mention::mention_range_at(&draft, draft.len()).is_some())
        {
            actions.push(UserAction::RequestCompletion {
                text: draft.to_string(),
                cursor: draft.chars().count(),
            });
        }
        state.last_completion_draft = draft.to_string();
    }
    let Some(anchor) = anchor else { return };
    if state.modal_open() || f.has_open_overlay() {
        return;
    }
    let slash = if state.completions.is_empty() {
        slash_suggestions(state, &draft)
    } else {
        Vec::new()
    };
    let count = state.completions.len().max(slash.len());
    if count == 0 {
        return;
    }
    let panel_h =
        (8.0 + count.min(6) as f32 * metric::ROW).min((anchor.y - 54.0).max(metric::ROW + 8.0));
    let rect = Rect {
        x: anchor.x,
        y: (anchor.y - panel_h - 6.0).max(0.0),
        w: anchor.w.min(460.0),
        h: panel_h,
    };
    let place_opts = PlaceOpts {
        band: Band::Popup,
        interactive: true,
        layout: LayoutOpts {
            width: rect.w,
            height: rect.h,
            padding: 4.0.into(),
            bg: p.dialog_fill,
            corner_radii: metric::RADIUS_LG.into(),
            shadow: p.overlay_shadow,
            cross: Align::Stretch,
            ..LayoutOpts::default()
        },
        ..PlaceOpts::exact(rect)
    };
    let mut chosen = complete_first.then_some(0);
    let _ = f.place("suggestions_popup", &place_opts, |f| {
        f.scroll_area("suggestions_scroll").flex(1.0).show(|f| {
            f.column()
                .width(rect.w - 18.0)
                .gap(0.0)
                .cross(Align::Stretch)
                .show(|f| {
                    let rows = state
                        .completions
                        .iter()
                        .map(|item| (&item.label, &item.description))
                        .chain(slash.iter().map(|(name, summary)| (name, summary)));
                    for (idx, (label, description)) in rows.enumerate() {
                        f.push_id_int(idx as i64);
                        if menu_row(f, p, "suggestion", label, description, idx == 0) {
                            chosen = Some(idx);
                        }
                        f.pop_id();
                    }
                });
        });
    });
    if let Some(idx) = chosen {
        let caret = if let Some(item) = state.completions.get(idx) {
            apply_completion(&mut state.composer_buf, item)
        } else {
            let next = format!("{} ", slash[idx].0);
            state.composer_buf.set(&next);
            next.len()
        };
        state.last_completion_draft = state.composer_buf.as_str().into_owned();
        state.completions.clear();
        f.focus("composer_input");
        f.textedit_set_caret("composer_input", caret as u32);
    }
}

fn menu_row(
    f: &mut Frame<'_>,
    p: &Palette,
    id: &str,
    label: &str,
    description: &str,
    first: bool,
) -> bool {
    let (resp, ()) = f
        .row()
        .id_label(id, label)
        .height(metric::ROW)
        .padding_xy(8.0, 0.0)
        .gap(8.0)
        .items_center()
        .corner_radii(metric::RADIUS)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.text(label)
                .size(text::UI)
                .max_width(160.0)
                .color(p.text)
                .ellipsis()
                .show();
            if !description.is_empty() {
                f.text(description)
                    .size(text::SMALL)
                    .color(p.faint)
                    .ellipsis()
                    .flex(1.0)
                    .show();
            }
            if first {
                f.text("Tab").size(text::MICRO).color(p.muted).show();
            }
        });
    resp.clicked
}

fn apply_completion(buf: &mut optics_app::ui::TextBuf, item: &ComposerCompletion) -> usize {
    let current = buf.as_str().into_owned();
    let chars: Vec<char> = current.chars().collect();
    let len = chars.len();
    let start = item.replace_start.min(len);
    let end = item.replace_end.min(len).max(start);
    let mut next: String = chars[..start].iter().collect();
    next.push_str(&item.insert_text);
    let caret = next.len();
    next.extend(chars[end..].iter());
    buf.set(&next);
    caret
}

fn slash_suggestions(state: &AppState, draft: &str) -> Vec<(String, String)> {
    let trimmed = draft.trim_start();
    let Some(rest) = trimmed.strip_prefix('/') else {
        return Vec::new();
    };
    if rest.contains(char::is_whitespace) {
        return Vec::new();
    }
    let prefix = rest.to_lowercase();
    let mut out: Vec<(String, String)> = Vec::new();
    for spec in &state.session.command_catalog.commands {
        if spec.name.to_lowercase().starts_with(&prefix) {
            out.push((spec.name.clone(), spec.summary.clone()));
        }
    }
    for (name, summary) in BUILTIN_SLASH {
        if *name == "mcp" && state.active_kind() != Some(ActiveBackendKind::LocalDaemon) {
            continue;
        }
        if name.starts_with(&prefix) && !out.iter().any(|(n, _)| n == name) {
            out.push(((*name).to_string(), (*summary).to_string()));
        }
    }
    out.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(&b.0)));
    for (name, _) in &mut out {
        name.insert(0, '/');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ConnectionState, StartupMode};
    use optics_app::ui::Ui;

    fn render(ui: &mut Ui, state: &mut AppState, input: &Input) -> Vec<UserAction> {
        let metrics = LayoutMetrics::compute(state, input);
        let mut actions = Vec::new();
        ui.frame(input, |f| {
            state.icons.ensure(f);
            f.set_text_scale(state.text_scale);
            f.column()
                .width(metrics.dock_w)
                .cross(Align::Stretch)
                .show(|f| {
                    f.spacer(220.0);
                    build(state, f, input, &mut actions, &metrics);
                });
        });
        let snapshot = ui.snapshot().unwrap();
        ui.activate(&snapshot).unwrap();
        assert!(ui.stats().overflow.is_empty());
        assert_eq!(ui.stats().duplicate_count, 0);
        actions
    }

    #[test]
    fn tab_completes_command_then_enter_submits_without_an_extra_newline() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.composer_buf.set("/plug");
        state.focus_draft = true;
        let mut ui = Ui::headless().unwrap();
        let input = || Input::new((720.0, 600.0), 1.0 / 60.0);
        render(&mut ui, &mut state, &input());
        assert!(render(&mut ui, &mut state, input().push_key(key::TAB, true, false)).is_empty());
        assert_eq!(state.composer_buf.as_str(), "/plugins ");
        assert_eq!(
            render(
                &mut ui,
                &mut state,
                input().push_key(key::RETURN, true, false)
            ),
            [UserAction::SendPrompt("/plugins ".into())]
        );
    }

    #[test]
    fn missing_local_provider_preserves_drafts_and_allows_commands() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "test".into(),
        };
        state.session.provider = NO_PROVIDER_ID.into();
        state.session.model = NO_PROVIDER_ID.into();
        let mut ui = Ui::headless().unwrap();
        let mut input = Input::new((720.0, 600.0), 1.0 / 60.0);
        input
            .set_mods(mods::CTRL)
            .push_key(key::RETURN, true, false);
        state.composer_buf.set("my draft");
        assert_eq!(
            render(&mut ui, &mut state, &input),
            [UserAction::OpenModelPicker]
        );
        assert_eq!(state.composer_buf.as_str(), "my draft");
        state.composer_buf.set("/plugins");
        assert_eq!(
            render(&mut ui, &mut state, &input),
            [UserAction::SendPrompt("/plugins".into())]
        );
        state.session.provider = "openai".into();
        state.session.model = "configured".into();
        state.composer_buf.set("my draft");
        assert_eq!(
            render(&mut ui, &mut state, &input),
            [UserAction::SendPrompt("my draft".into())]
        );
    }

    #[test]
    fn inline_wire_mentions_keep_unicode_offsets_and_do_not_match_email() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Remote,
            endpoint: "test".into(),
        };
        state.text_scale = 1.5;
        state.session.model = "很长的模型名".repeat(20);
        state.selected_role = Some("long-agent-name".repeat(30));
        state.session.is_streaming = true;
        let mut ui = Ui::headless().unwrap();
        let input = Input::new((440.0, 550.0), 1.0 / 60.0);
        state.composer_buf.set("查找 @file:文");
        assert_eq!(
            render(&mut ui, &mut state, &input),
            [UserAction::RequestCompletion {
                text: "查找 @file:文".into(),
                cursor: 10
            }]
        );
        assert!(render(&mut ui, &mut state, &input).is_empty());
        state.composer_buf.set("name@example.com");
        assert!(render(&mut ui, &mut state, &input).is_empty());
    }
}
