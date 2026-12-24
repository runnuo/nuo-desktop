//! Navigation, project history and application preferences.

use optics_ui::{Align, Color, Frame, IconId, Style};

use crate::state::session_view::ThreadItem;
use crate::state::{AppState, UserAction};
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

pub fn build(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, width: f32) {
    let p = theme::palette(f);

    let workspace = state.workspace_path.display().to_string();
    let active_id = state.session.thread_id.clone();
    let hints = width >= 222.0 && state.text_scale <= 1.15;
    let pinned_ids = &state.pinned_threads;
    let threads = &state.threads;
    let is_pinned = |id: &str| pinned_ids.iter().any(|p| p == id);
    let icons = state.icons;

    f.push_id("sidebar");
    f.column()
        .width(width)
        .cross(Align::Stretch)
        .gap(2.0)
        .padding_xy(10.0, 8.0)
        .bg(p.bg_deep)
        .show(|f| {
            if active_id.is_some()
                && nav_row(
                    f,
                    &p,
                    "sidebar_new_thread",
                    icons.compose,
                    "New session",
                    hints.then_some("Ctrl N"),
                    None,
                )
            {
                actions.push(UserAction::CreateThread);
            }
            if nav_row(
                f,
                &p,
                "sidebar_search",
                icons.command,
                "Commands",
                hints.then_some("Ctrl K"),
                None,
            ) {
                actions.push(UserAction::OpenPalette);
            }
            if nav_row(
                f,
                &p,
                "sidebar_plugins",
                icons.plug,
                "Server plugins",
                None,
                None,
            ) {
                actions.push(UserAction::TogglePluginsDrawer);
            }
            if active_id.is_some()
                && nav_row(
                    f,
                    &p,
                    "workspace_change",
                    icons.folder,
                    super::project_name(&workspace),
                    Some("Change"),
                    Some(&workspace),
                )
            {
                super::choose_workspace(actions);
            }
            f.spacer(14.0);
            f.row()
                .padding_xy(10.0, 4.0)
                .items_center()
                .gap(8.0)
                .show(|f| {
                    f.text("Sessions")
                        .size(text::SMALL)
                        .weight(580.0)
                        .color(p.faint)
                        .show();
                    super::flex_spacer(f);
                    if !threads.is_empty() {
                        f.text(&threads.len().to_string())
                            .size(text::SMALL)
                            .color(p.faint)
                            .show();
                    }
                });
            if threads.len() > 1
                || (!threads.is_empty() && !state.thread_filter_buf.as_str().is_empty())
            {
                f.field("search_threads", &mut state.thread_filter_buf)
                    .placeholder("Filter sessions…")
                    .height(32.0)
                    .style(
                        Style::new()
                            .with_bg(p.layer1)
                            .with_border(Color::TRANSPARENT)
                            .with_padding(8.0),
                    )
                    .show();
                f.spacer(5.0);
            }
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
                                icons.right
                            } else {
                                icons.down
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
                        f.row()
                            .padding_xy(10.0, 8.0)
                            .items_center()
                            .gap(8.0)
                            .show(|f| {
                                f.push_style(Style::new().with_fg(p.faint));
                                f.icon(
                                    if threads.is_empty() {
                                        icons.history
                                    } else {
                                        icons.search
                                    },
                                    16.0,
                                );
                                f.pop_style();
                                f.text(if threads.is_empty() {
                                    "No sessions yet"
                                } else {
                                    "No matches"
                                })
                                .size(text::SMALL)
                                .color(p.faint)
                                .flex(1.0)
                                .ellipsis()
                                .show();
                                if !threads.is_empty()
                                    && f.icon_action("clear_filter", icons.close)
                                        .size(24.0, 24.0)
                                        .tooltip("Clear filter")
                                        .show()
                                        .clicked
                                {
                                    state.thread_filter_buf.set("");
                                }
                            });
                    }
                });
            });

            if nav_row(
                f,
                &p,
                "sidebar_shortcuts",
                icons.keyboard,
                "Shortcuts",
                None,
                None,
            ) {
                actions.push(UserAction::SelectSettingsTab(
                    crate::state::settings::SettingsTab::Shortcuts,
                ));
            }
            f.row().items_center().gap(2.0).show(|f| {
                f.column().flex(1.0).cross(Align::Stretch).show(|f| {
                    if nav_row(
                        f,
                        &p,
                        "sidebar_settings",
                        icons.settings,
                        "Settings",
                        None,
                        None,
                    ) {
                        actions.push(UserAction::OpenSettings);
                    }
                });
                if f.icon_action("sidebar_theme", icons.theme)
                    .size(32.0, 32.0)
                    .tooltip(&format!(
                        "Theme · {} · Click to cycle",
                        state.theme_mode.short_label()
                    ))
                    .show()
                    .clicked
                {
                    actions.push(UserAction::CycleTheme);
                }
            });
        });
    f.pop_id();
}

fn nav_row(
    f: &mut Frame<'_>,
    p: &Palette,
    id: &str,
    icon: IconId,
    label: &str,
    hint: Option<&str>,
    tooltip: Option<&str>,
) -> bool {
    let row = f.row().id_label(id, label);
    let row = if let Some(tip) = tooltip {
        row.tooltip(tip)
    } else {
        row
    };
    let (resp, ()) = row
        .height(34.0)
        .padding_xy(10.0, 0.0)
        .gap(10.0)
        .items_center()
        .corner_radii(metric::RADIUS)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.push_style(Style::new().with_fg(p.icon_muted));
            f.icon(icon, 18.0);
            f.pop_style();
            f.text(label)
                .size(text::UI)
                .color(p.text)
                .flex(1.0)
                .ellipsis()
                .show();
            if let Some(hint) = hint {
                f.text(hint).size(text::MICRO).color(p.faint).show();
            }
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
    let lower = thread.status.to_lowercase();
    let busy = lower.contains("run") || lower == "active" || lower.contains("stream");
    let failed = lower.contains("fail") || lower.contains("error");
    let status_ink = if failed {
        p.danger
    } else if busy {
        p.accent
    } else {
        p.muted
    };

    let (resp, (pin_clicked, delete_clicked)) = f
        .row()
        .id_label("thread_row", label)
        .tooltip(label)
        .height(34.0)
        .padding_xy(7.0, 0.0)
        .gap(5.0)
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
            f.push_style(Style::new().with_fg(if active && !failed {
                p.accent
            } else {
                status_ink
            }));
            f.icon(
                if failed || busy {
                    icons.dot
                } else {
                    icons.chat
                },
                15.0,
            );
            f.pop_style();
            f.text(label)
                .size(text::UI)
                .weight(if active { 530.0 } else { 440.0 })
                .color(if active { p.text } else { p.muted })
                .ellipsis()
                .flex(1.0)
                .show();
            if (failed || busy) && !show_actions {
                f.text(if failed { "Error" } else { "Active" })
                    .size(text::MICRO)
                    .color(status_ink)
                    .show();
            }
            if show_actions {
                let pin_clicked = f
                    .icon_action("thread_pin", icons.pin)
                    .tooltip(if pinned { "Unpin" } else { "Pin" })
                    .style(
                        Style::new()
                            .with_fg(if pinned { p.accent } else { p.muted })
                            .with_font_size(15.0),
                    )
                    .subtle()
                    .size(24.0, 24.0)
                    .show()
                    .clicked;
                let delete_clicked = (active || hovered)
                    && f.icon_action("thread_delete", icons.trash)
                        .tooltip("Delete session")
                        .style(
                            Style::new()
                                .with_fg(p.muted)
                                .with_font_size(15.0)
                                .with_bg_hover(p.danger.with_alpha(46)),
                        )
                        .subtle()
                        .size(24.0, 24.0)
                        .show()
                        .clicked;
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
