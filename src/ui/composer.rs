//! Composer dock: compact suggestion popup, task/queue pills, and the unified
//! OpenCode-style editor card with an inside toolbar.

use nuo_protocol::{ComposerCompletion, QueuedMessage};
use optics_ui::{
    Align, Band, Color, Frame, Input, Insets, LayoutOpts, PlaceMode, PlaceOpts, Rect, Style, key,
    mods,
};

use crate::state::AppState;
use crate::state::UserAction;
use crate::ui::layout::{LayoutMetrics, metric, text};
use crate::ui::theme::{self, Palette};

const BUILTIN_SLASH: &[(&str, &str)] = &[
    ("new", "Start a new session"),
    ("settings", "Open settings"),
    ("model", "Switch the active model"),
    ("plugins", "Manage server plugins"),
    ("connection", "Manage local and remote connections"),
    ("theme", "Cycle the color scheme"),
    ("find", "Find in the session"),
    ("copy", "Copy the transcript as Markdown"),
    ("export", "Export the transcript to a file"),
    ("sidebar", "Toggle the sidebar"),
    ("inspector", "Toggle the inspector"),
    ("queue", "Show the follow-up queue"),
    ("tasks", "Show the task list"),
    ("agent", "Set the agent for the next session"),
    ("help", "Show keyboard shortcuts"),
];

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    metrics: &LayoutMetrics,
) {
    let p = theme::palette(f);
    let icons = state.icons;

    // Completion request (Wire backends) / local catalog suggestions
    let draft = state.composer_buf.as_str().into_owned();
    let cursor_chars = draft.chars().count();
    if draft != state.last_completion_draft {
        state.last_completion_draft = draft.clone();
        state.completions.clear();
        let trimmed = draft.trim_start();
        if !state.is_local() && (trimmed.starts_with('/') || trimmed.starts_with('@')) {
            actions.push(UserAction::RequestCompletion {
                text: draft.clone(),
                cursor: cursor_chars,
            });
        }
    }
    let completion_items: Vec<ComposerCompletion> = state.completions.clone();
    let slash_suggestions = if completion_items.is_empty() {
        slash_suggestions(state, &draft)
    } else {
        Vec::new()
    };

    let suggestions_w = (metrics.dock_w * 0.62).clamp(260.0, 440.0);

    // Task pill
    if !state.session.todos.is_empty() {
        f.push_id("todo_dock");
        let (done, total) = state.todo_progress();
        let todos = &state.session.todos;
        let expanded = state.todos_expanded;
        f.row().align(Align::Start).show(|f| {
            f.column()
                .max_width(420.0)
                .cross(Align::Stretch)
                .bg(p.composer_fill)
                .border(p.border_muted)
                .border_width(1.0)
                .corner_radii(metric::RADIUS_LG)
                .shadow(p.raised_shadow)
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
                                .tooltip("View all tasks")
                                .show()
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
            .bg(p.composer_fill)
            .border(p.border_muted)
            .border_width(1.0)
            .corner_radii(metric::RADIUS_LG)
            .shadow(p.raised_shadow)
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
                                .tooltip("Remove queued message")
                                .subtle()
                                .size(22.0, 22.0)
                                .show()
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

    // Composer card
    let model_label = if state.session.model.is_empty()
        || state.session.model == nuo_protocol::unavailable::NO_PROVIDER_ID
    {
        "Select model".to_string()
    } else {
        state.session.model.clone()
    };
    let roles: Vec<(String, String)> = state
        .server_plugins
        .iter()
        .filter(|p| p.kind == nuo_protocol::PluginKind::Agent)
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();
    let selected_role = state.selected_role.clone();
    let role_label = selected_role
        .as_ref()
        .and_then(|id| roles.iter().find(|(rid, _)| rid == id))
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| "Plain".to_string());

    let mut trigger_send = false;

    f.push_id("composer");
    let composer_anchor = f.node_bounds("composer");
    f.column()
        .id("composer")
        .cross(Align::Stretch)
        .bg(p.composer_fill)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .shadow(p.raised_shadow)
        .show(|f| {
            f.column()
                .cross(Align::Stretch)
                .padding(Insets::trbl(10.0, 12.0, 2.0, 12.0))
                .show(|f| {
                    let local = state.is_local();
                    let field = f
                        .field("composer_input", &mut state.composer_buf)
                        .width(metrics.dock_w - 26.0)
                        .multiline(true)
                        .rows(2)
                        .placeholder(if local {
                            "Ask Nuo…   / commands"
                        } else {
                            "Ask Nuo…   / commands   @ files"
                        })
                        .style(
                            Style::new()
                                .with_bg(Color::TRANSPARENT)
                                .with_border_width(0.0)
                                .with_padding(0.0),
                        )
                        .show();
                    let pressed_return = input
                        .pressed_keys()
                        .any(|ev| ev.key == key::RETURN && !ev.repeat);
                    let mods = input.mods();
                    let ctrl_or_cmd = (mods & (mods::CTRL | mods::SUPER)) != 0
                        && (mods & (mods::SHIFT | mods::ALT)) == 0;
                    let plain = field.focused && mods == 0;
                    if pressed_return && (ctrl_or_cmd || plain) && !state.modal_open() {
                        trigger_send = true;
                    }
                });

            f.row()
                .height(metric::TOOLBAR)
                .padding_xy(8.0, 0.0)
                .gap(4.0)
                .items_center()
                .show(|f| {
                    if f.icon_action("composer_attach", icons.attach)
                        .style(Style::new().with_font_size(17.0))
                        .tooltip("Insert a file path mention")
                        .subtle()
                        .size(28.0, metric::ROW)
                        .show()
                        .clicked
                        && let Some(uri) = optics_window::pick_file(Some("Mention File"))
                        && let Some(path) = optics_window::file_uri_to_path(&uri)
                    {
                        let mut next = state.composer_buf.as_str().into_owned();
                        if !next.is_empty() && !next.ends_with(' ') {
                            next.push(' ');
                        }
                        next.push('@');
                        next.push_str(&path);
                        state.composer_buf.set(&next);
                    }

                    let compact = metrics.dock_w < 570.0 || state.text_scale > 1.15;
                    let short_model = abbreviated(&model_label, if compact { 12 } else { 26 });
                    if f.action(&short_model)
                        .id("composer_model")
                        .icon(icons.model)
                        .subtle()
                        .height(metric::ROW)
                        .tooltip(&format!("{model_label} (Ctrl+M)"))
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::OpenModelPicker);
                    }

                    if !state.is_local()
                        && (!roles.is_empty() || selected_role.is_some())
                        && f.action(&abbreviated(&role_label, if compact { 7 } else { 16 }))
                            .id("composer_role")
                            .subtle()
                            .height(metric::ROW)
                            .tooltip(&format!("Next session agent · {role_label}"))
                            .show()
                            .clicked
                    {
                        let next = if roles.is_empty() {
                            None
                        } else {
                            match selected_role
                                .as_ref()
                                .and_then(|id| roles.iter().position(|(rid, _)| rid == id))
                            {
                                None => Some(roles[0].0.clone()),
                                Some(idx) if idx + 1 < roles.len() => {
                                    Some(roles[idx + 1].0.clone())
                                }
                                Some(_) => None,
                            }
                        };
                        actions.push(UserAction::SelectRole(next));
                    }

                    super::flex_spacer(f);

                    if state.session.is_streaming {
                        if f.icon_action("composer_stop", icons.stop)
                            .style(Style::new().with_corner_radius(15.0).with_font_size(17.0))
                            .tooltip("Stop the current turn")
                            .subtle()
                            .size(28.0, metric::ROW)
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::InterruptRound);
                        }
                        if f.icon_action("composer_queue", icons.send)
                            .style(Style::new().with_corner_radius(15.0).with_font_size(17.0))
                            .disabled(state.composer_buf.as_str().trim().is_empty())
                            .tooltip("Queue follow-up (Enter)")
                            .primary()
                            .size(28.0, metric::ROW)
                            .show()
                            .clicked
                        {
                            trigger_send = true;
                        }
                    } else if f
                        .icon_action("composer_send", icons.send)
                        .style(Style::new().with_corner_radius(15.0).with_font_size(17.0))
                        .disabled(state.composer_buf.as_str().trim().is_empty())
                        .tooltip("Send (Enter)")
                        .primary()
                        .size(28.0, metric::ROW)
                        .show()
                        .clicked
                    {
                        trigger_send = true;
                    }
                });
        });

    // Floating suggestions popup anchored above the composer (does not reflow chat)
    if (!completion_items.is_empty() || !slash_suggestions.is_empty())
        && let Some(anchor) = composer_anchor
    {
        let rows = if !completion_items.is_empty() {
            completion_items.len()
        } else {
            slash_suggestions.len()
        };
        let panel_h = 8.0 + rows as f32 * metric::ROW;
        let rect = Rect {
            x: anchor.x,
            y: (anchor.y - panel_h - 6.0).max(44.0),
            w: suggestions_w,
            h: panel_h,
        };
        let layout = LayoutOpts {
            width: suggestions_w,
            height: panel_h,
            gap: 1.0,
            padding: 4.0.into(),
            bg: p.composer_fill,
            border: p.border_muted,
            border_width: 1.0,
            corner_radii: metric::RADIUS_LG.into(),
            shadow: p.raised_shadow,
            cross: Align::Stretch,
            ..LayoutOpts::default()
        };
        let place_opts = PlaceOpts {
            band: Band::Popup,
            mode: PlaceMode::Exact,
            rect,
            interactive: true,
            layout,
            ..PlaceOpts::default()
        };
        let _ = f.place("suggestions_popup", &place_opts, |f| {
            if !completion_items.is_empty() {
                for (idx, item) in completion_items.iter().enumerate() {
                    f.push_id_int(idx as i64);
                    let description = item.description.clone();
                    if menu_row(f, &p, "completion_row", &item.label, &description) {
                        apply_completion(&mut state.composer_buf, item);
                        state.last_completion_draft = state.composer_buf.as_str().into_owned();
                        state.completions.clear();
                    }
                    f.pop_id();
                }
            } else {
                for (idx, (name, summary)) in slash_suggestions.iter().enumerate() {
                    f.push_id_int(idx as i64);
                    let label = format!("/{name}");
                    let summary = summary.clone();
                    if menu_row(f, &p, "slash_row", &label, &summary) {
                        let next = format!("/{name} ");
                        state.composer_buf.set(&next);
                        state.last_completion_draft = next;
                    }
                    f.pop_id();
                }
            }
        });
    }
    f.pop_id();

    if trigger_send {
        let text = state.composer_buf.as_str().into_owned();
        if !text.trim().is_empty() {
            actions.push(UserAction::SendPrompt(text));
        }
    }
}

fn abbreviated(label: &str, limit: usize) -> String {
    if let Some((end, _)) = label.char_indices().nth(limit) {
        format!("{}…", &label[..end])
    } else {
        label.to_string()
    }
}

fn menu_row(f: &mut Frame<'_>, p: &Palette, id: &str, label: &str, description: &str) -> bool {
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
            f.text(label).size(text::UI).color(p.text).ellipsis().show();
            if !description.is_empty() {
                f.text(description)
                    .size(text::SMALL)
                    .color(p.faint)
                    .ellipsis()
                    .flex(1.0)
                    .show();
            }
        });
    resp.clicked
}

fn apply_completion(buf: &mut optics_ui::TextBuf, item: &ComposerCompletion) {
    let current = buf.as_str().into_owned();
    let chars: Vec<char> = current.chars().collect();
    let len = chars.len();
    let start = item.replace_start.min(len);
    let end = item.replace_end.min(len).max(start);
    let mut next: String = chars[..start].iter().collect();
    next.push_str(&item.insert_text);
    next.extend(chars[end..].iter());
    buf.set(&next);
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
        if name.starts_with(&prefix) && !out.iter().any(|(n, _)| n == name) {
            out.push(((*name).to_string(), (*summary).to_string()));
        }
    }
    out.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(&b.0)));
    out.truncate(6);
    out
}
