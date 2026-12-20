//! Left navigation rail: compact workspace/session navigation styled after
//! OpenCode Desktop (28px rows, 13px type, `bg-deep` chrome, project groups).

use optics_ui::{Align, BorderEdges, Color, Frame, IconId, Style};

use crate::state::session_view::ThreadItem;
use crate::state::{AppState, UserAction};
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

pub fn build(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, width: f32) {
    let p = theme::palette(f);

    let workspace = state.workspace_path.display().to_string();
    let active_id = state.session.thread_id.clone();
    let theme_short = state.theme_mode.short_label().to_string();
    let pinned_ids = &state.pinned_threads;
    let threads = &state.threads;
    let is_pinned = |id: &str| pinned_ids.iter().any(|p| p == id);
    let icons = state.icons;

    f.push_id("sidebar");
    f.column()
        .width(width)
        .cross(Align::Stretch)
        .gap(4.0)
        .padding_xy(8.0, 8.0)
        .bg(p.bg_deep)
        .border(p.border_muted)
        .border_width(1.0)
        .border_edges(BorderEdges::RIGHT)
        .show(|f| {
            if nav_row(f, &p, "sidebar_new_thread", icons.plus, "New session") {
                actions.push(UserAction::CreateThread);
            }
            if nav_row(f, &p, "sidebar_search", icons.command, "Commands") {
                actions.push(UserAction::OpenPalette);
            }

            // Compact filter field
            f.field("search_threads", &mut state.thread_filter_buf)
                .placeholder("Filter sessions…")
                .height(metric::ROW)
                .style(
                    Style::new()
                        .with_bg(p.layer1)
                        .with_border(p.border_muted)
                        .with_padding(6.0),
                )
                .show();

            f.spacer(2.0);

            // Workspace / project header
            f.push_id("workspace");
            f.row()
                .items_center()
                .gap(6.0)
                .padding_xy(8.0, 2.0)
                .show(|f| {
                    f.icon(icons.folder, 14.0);
                    f.text(super::project_name(&workspace))
                        .size(text::SMALL)
                        .weight(530.0)
                        .color(p.muted)
                        .ellipsis()
                        .flex(1.0)
                        .show();
                    if f.action("Change")
                        .id("workspace_change")
                        .subtle()
                        .height(22.0)
                        .show()
                        .clicked
                    {
                        super::choose_workspace(actions);
                    }
                });
            f.pop_id();

            // Filtered list
            let query = state.thread_filter_buf.as_str().trim().to_lowercase();
            let filtered: Vec<&ThreadItem> = threads
                .iter()
                .filter(|t| {
                    query.is_empty()
                        || t.title.to_lowercase().contains(&query)
                        || t.id.to_lowercase().contains(&query)
                        || t.workspace.to_lowercase().contains(&query)
                })
                .collect();
            let pinned_rows: Vec<&ThreadItem> = filtered
                .iter()
                .copied()
                .filter(|t| is_pinned(&t.id))
                .collect();
            let mut groups: Vec<(String, Vec<&ThreadItem>)> = Vec::new();
            for thread in filtered.iter().copied().filter(|t| !is_pinned(&t.id)) {
                let ws = if thread.workspace.trim().is_empty() {
                    "Workspace".to_string()
                } else {
                    thread.workspace.clone()
                };
                if let Some((_, rows)) = groups.iter_mut().find(|(key, _)| *key == ws) {
                    rows.push(thread);
                } else {
                    groups.push((ws, vec![thread]));
                }
            }

            f.scroll_area("threads_scroll").flex(1.0).show(|f| {
                f.column().cross(Align::Stretch).gap(1.0).show(|f| {
                    let mut any = false;
                    if !pinned_rows.is_empty() {
                        any = true;
                        section_header(f, &p, icons.pin, "Pinned", pinned_rows.len(), None);
                        for thread in pinned_rows {
                            f.push_id(&thread.id);
                            thread_row(f, &p, icons, thread, active_id.as_deref(), true, actions);
                            f.pop_id();
                        }
                        f.spacer(4.0);
                    }

                    for (workspace_key, rows) in &groups {
                        any = true;
                        f.push_id(workspace_key);
                        let collapsed =
                            query.is_empty() && state.collapsed_projects.contains(workspace_key);
                        if section_header(
                            f,
                            &p,
                            icons.folder,
                            super::project_name(workspace_key),
                            rows.len(),
                            query.is_empty().then_some(if collapsed {
                                icons.down
                            } else {
                                icons.up
                            }),
                        ) {
                            if collapsed {
                                state.collapsed_projects.remove(workspace_key);
                            } else {
                                state.collapsed_projects.insert(workspace_key.clone());
                            }
                        }
                        if collapsed {
                            f.pop_id();
                            continue;
                        }
                        for thread in rows {
                            f.push_id(&thread.id);
                            thread_row(f, &p, icons, thread, active_id.as_deref(), false, actions);
                            f.pop_id();
                        }
                        f.spacer(4.0);
                        f.pop_id();
                    }

                    if !any {
                        let message = if query.is_empty() {
                            "No sessions yet."
                        } else {
                            "No sessions match."
                        };
                        f.row().padding_xy(8.0, 6.0).show(|f| {
                            f.text(message).size(text::SMALL).color(p.faint).show();
                        });
                    }
                });
            });

            // Footer: theme + shortcuts/help
            f.row().height(1.0).bg(p.border_muted).show(|_| {});
            f.row()
                .items_center()
                .gap(4.0)
                .padding_xy(2.0, 2.0)
                .show(|f| {
                    if f.action(&format!("Theme · {theme_short}"))
                        .id("sidebar_theme")
                        .subtle()
                        .height(metric::ROW)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::CycleTheme);
                    }
                    super::flex_spacer(f);
                    if width >= 220.0
                        && f.action("Shortcuts")
                            .id("sidebar_shortcuts")
                            .subtle()
                            .height(metric::ROW)
                            .show()
                            .clicked
                    {
                        actions.push(UserAction::SelectSettingsTab(
                            crate::state::settings::SettingsTab::Shortcuts,
                        ));
                    }
                });
        });
    f.pop_id();
}

fn nav_row(f: &mut Frame<'_>, p: &Palette, id: &str, icon: IconId, label: &str) -> bool {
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
            f.push_style(Style::new().with_fg(p.icon_muted));
            f.icon(icon, 15.0);
            f.text(label).size(text::UI).color(p.muted).show();
            f.pop_style();
        });
    resp.clicked
}

fn section_header(
    f: &mut Frame<'_>,
    p: &Palette,
    icon: IconId,
    label: &str,
    count: usize,
    toggle: Option<IconId>,
) -> bool {
    let mut clicked = false;
    f.row()
        .height(30.0)
        .padding_xy(8.0, 0.0)
        .gap(6.0)
        .items_center()
        .show(|f| {
            f.push_style(Style::new().with_fg(p.icon_muted));
            f.icon(icon, 13.0);
            f.pop_style();
            f.text(label)
                .size(text::SMALL)
                .weight(550.0)
                .color(p.muted)
                .ellipsis()
                .flex(1.0)
                .show();
            f.text(&count.to_string())
                .size(text::MICRO)
                .color(p.faint)
                .show();
            if let Some(icon) = toggle {
                clicked = f
                    .icon_action("toggle_project", icon)
                    .size(22.0, 22.0)
                    .subtle()
                    .tooltip("Expand or collapse project")
                    .show()
                    .clicked;
            }
        });
    clicked
}

fn thread_row(
    f: &mut Frame<'_>,
    p: &Palette,
    icons: crate::ui::icons::IconSet,
    thread: &ThreadItem,
    active_id: Option<&str>,
    pinned: bool,
    actions: &mut Vec<UserAction>,
) {
    let active = active_id == Some(thread.id.as_str());
    let hovered = f.motion("thread_row").hover_t > 0.05;
    let show_actions = active || pinned || hovered;
    let label = thread.title.as_str();
    let initial = thread
        .title
        .chars()
        .find(|c| !c.is_whitespace())
        .unwrap_or('·')
        .to_uppercase()
        .to_string();
    let lower = thread.status.to_lowercase();
    let busy = lower.contains("run") || lower == "active" || lower.contains("stream");
    let failed = lower.contains("fail") || lower.contains("error");
    let avatar_bg = if failed {
        p.danger.with_alpha(36)
    } else if busy {
        p.accent.with_alpha(36)
    } else {
        p.layer3
    };
    let avatar_ink = if failed {
        p.danger
    } else if busy {
        p.accent
    } else {
        p.muted
    };

    let (resp, (pin_clicked, delete_clicked)) = f
        .row()
        .id_label("thread_row", label)
        .height(metric::ROW)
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
                .width(16.0)
                .height(16.0)
                .align(Align::Center)
                .cross(Align::Center)
                .bg(avatar_bg)
                .corner_radii(4.0)
                .show(|f| {
                    f.text(&initial)
                        .size(9.0)
                        .weight(530.0)
                        .color(avatar_ink)
                        .show();
                });
            f.text(label)
                .size(text::UI)
                .weight(if active { 530.0 } else { 440.0 })
                .color(if active { p.text } else { p.muted })
                .ellipsis()
                .flex(1.0)
                .show();
            if failed || busy {
                f.text(if failed { "Error" } else { "Active" })
                    .size(text::MICRO)
                    .color(avatar_ink)
                    .show();
            }
            if show_actions {
                let mut pin_clicked = false;
                let mut delete_clicked = false;
                if pinned || hovered || active {
                    pin_clicked = f
                        .icon_action("thread_pin", icons.pin)
                        .tooltip(if pinned { "Unpin" } else { "Pin" })
                        .active(pinned)
                        .subtle()
                        .size(22.0, 22.0)
                        .show()
                        .clicked;
                }
                if hovered || active {
                    delete_clicked = f
                        .icon_action("thread_delete", icons.trash)
                        .tooltip("Delete thread")
                        .subtle()
                        .size(22.0, 22.0)
                        .show()
                        .clicked;
                }
                (pin_clicked, delete_clicked)
            } else {
                if !failed && !busy && thread.message_count > 0 {
                    f.text(&thread.message_count.to_string())
                        .size(text::MICRO)
                        .color(p.faint)
                        .show();
                }
                (false, false)
            }
        });
    if pin_clicked {
        actions.push(UserAction::TogglePinThread(thread.id.clone()));
    } else if delete_clicked {
        actions.push(UserAction::RequestDelete(thread.id.clone()));
    } else if resp.clicked {
        actions.push(UserAction::SelectThread(thread.id.clone()));
    }
}
