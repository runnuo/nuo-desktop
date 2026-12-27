//! Navigation, personal thread folders and application preferences.

mod folders;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use optics_app::ui::{
    Align, Color, Frame, IconId, Input, MouseButton, Response, Style,
    patterns::{MenuItem, PopupMenu},
};

use crate::state::session_view::ThreadItem;
use crate::state::{ActiveBackendKind, AppState, PluginTab, ThreadFolder, UserAction};
use crate::ui::hints::{Hint, Hints};
use crate::ui::layout::{metric, text};
use crate::ui::theme::{self, Palette};

use folders::{Drag, FolderEditor};

#[derive(Default)]
pub(crate) struct SidebarState {
    editor: Option<FolderEditor>,
    drag: Option<Drag>,
}

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    width: f32,
    input: &Input,
) {
    let p = theme::palette(f);

    let kind = state.active_kind();
    let shortcuts = width >= 222.0 && state.text_scale <= 1.15;
    let icons = state.icons;
    f.push_id("sidebar");
    f.column()
        .width(width)
        .cross(Align::Stretch)
        .gap(2.0)
        .padding_xy(10.0, 8.0)
        .bg(p.bg_deep)
        .show(|f| {
            if nav_row(
                f,
                &p,
                "sidebar_new_thread",
                icons.compose,
                "New thread",
                false,
                shortcuts.then_some("Ctrl N"),
            )
            .clicked
            {
                actions.push(UserAction::CreateThread);
            }
            if nav_row(
                f,
                &p,
                "sidebar_search",
                icons.command,
                "Commands",
                false,
                shortcuts.then_some("Ctrl K"),
            )
            .clicked
            {
                actions.push(UserAction::OpenPalette);
            }
            if nav_row(
                f,
                &p,
                "sidebar_extensions",
                icons.extensions,
                "Extensions",
                state.discover.active() && !state.discover.connections_page(),
                if !state.desktop_plugins.diagnostics.is_empty() {
                    Some("!")
                } else {
                    (shortcuts && width >= 232.).then_some("Ctrl Shift X")
                },
            )
            .hint(&state.hints, "Extension marketplace (Ctrl+Shift+X)")
            .clicked
            {
                actions.push(UserAction::Discover(
                    crate::state::discover::DiscoverAction::Resume,
                ));
            }
            if nav_row(
                f,
                &p,
                "sidebar_connections",
                icons.plug,
                "Connections",
                state.discover.connections_page(),
                None,
            )
            .hint(&state.hints, "Manage provider connections")
            .clicked
            {
                actions.push(UserAction::Discover(
                    crate::state::discover::DiscoverAction::Connections,
                ));
            }
            if matches!(
                kind,
                Some(ActiveBackendKind::LocalDaemon | ActiveBackendKind::Remote)
            ) && nav_row(
                f,
                &p,
                "sidebar_workflows",
                icons.branch,
                "Workflows",
                false,
                None,
            )
            .hint(&state.hints, "Schedules and shared actions")
            .clicked
            {
                actions.push(UserAction::OpenPluginTab(PluginTab::Workflows));
            }
            f.spacer(14.);
            history(state, f, actions, input, &p, shortcuts);

            f.spacer(8.);
            if nav_row(
                f,
                &p,
                "sidebar_shortcuts",
                icons.keyboard,
                "Shortcuts",
                false,
                None,
            )
            .clicked
            {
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
                        false,
                        None,
                    )
                    .clicked
                    {
                        actions.push(UserAction::OpenSettings);
                    }
                });
                if f.icon_action("sidebar_theme", icons.theme)
                    .subtle()
                    .size(32.0, 32.0)
                    .show()
                    .hint(
                        &state.hints,
                        &format!(
                            "Theme · {} · Click to cycle",
                            state.theme_mode.short_label()
                        ),
                    )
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
    selected: bool,
    hint: Option<&str>,
) -> Response {
    let primary = id == "sidebar_new_thread";
    let (resp, ()) = f
        .row()
        .id_label(id, label)
        .height(if primary { 38. } else { 34. })
        .padding_xy(10.0, 0.0)
        .gap(10.0)
        .items_center()
        .corner_radii(metric::RADIUS)
        .bg(if selected {
            p.selection
        } else {
            Color::TRANSPARENT
        })
        .style(
            Style::new()
                .with_bg_hover(if selected { p.selection } else { p.hover })
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.push_style(Style::new().with_fg(if primary || selected {
                p.accent
            } else {
                p.icon_muted
            }));
            f.icon(icon, 18.0);
            f.pop_style();
            f.text(label)
                .size(text::UI)
                .weight(if primary || selected { 590. } else { 460. })
                .color(if selected { p.accent } else { p.text })
                .flex(1.0)
                .ellipsis()
                .show();
            if let Some(hint) = hint {
                f.text(hint).size(text::MICRO).color(p.faint).show();
            }
        });
    resp
}

fn row_button(
    hints: &Hints,
    f: &mut Frame<'_>,
    p: &Palette,
    id: &str,
    label: &str,
    icon: IconId,
    disabled: bool,
) -> Response {
    f.row()
        .id_label(id, label)
        .disabled(disabled)
        .width(24.)
        .height(24.)
        .items_center()
        .align(Align::Center)
        .corner_radii(7.)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.push_style(Style::new().with_fg(if disabled { p.faint } else { p.muted }));
            f.icon(icon, 15.);
            f.pop_style();
        })
        .0
        .hint(hints, label)
}

fn history(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    input: &Input,
    p: &Palette,
    wide: bool,
) {
    let count = state.threads.iter().filter(|t| t.message_count > 0).count();
    let modal = state.modal_open() || f.has_open_overlay();
    let mut list = ThreadList {
        icons: state.icons,
        hints: &state.hints,
        active: state
            .session
            .thread_id
            .as_deref()
            .filter(|_| !state.discover.active()),
        folders: &state.thread_folders,
        sidebar: &mut state.sidebar,
        input,
        actions,
        p,
    };
    list.update_drag(modal);
    list.heading(f, count, wide);
    if list.edit_folder(f, modal) {
        state.thread_filter_buf.set("");
    }
    if count > 1 || !state.thread_filter_buf.as_str().is_empty() {
        f.field("search_threads", &mut state.thread_filter_buf)
            .leading(list.icons.search, 15.)
            .placeholder("Filter threads…")
            .height(32.)
            .style(
                Style::new()
                    .with_bg(p.rail_fill())
                    .with_bg_hover(Color::TRANSPARENT)
                    .with_corner_radius(9.)
                    .with_padding(10.),
            )
            .show();
        f.spacer(6.);
    }

    // Keep server order within each section and render each thread exactly once.
    let query = state.thread_filter_buf.as_str().trim().to_lowercase();
    let pins: HashSet<_> = state.pinned_threads.iter().collect();
    let mut membership = HashMap::new();
    for (i, folder) in list.folders.iter().enumerate() {
        for id in &folder.threads {
            membership.insert(id, i);
        }
    }
    let mut pinned = Vec::new();
    let mut grouped = vec![Vec::new(); list.folders.len()];
    let mut unfiled = Vec::new();
    let mut matches = 0;
    for thread in state.threads.iter().filter(|t| t.message_count > 0) {
        if !query.is_empty()
            && ![&thread.title, &thread.id, &thread.workspace]
                .iter()
                .any(|s| s.to_lowercase().contains(&query))
        {
            continue;
        }
        matches += 1;
        if pins.contains(&thread.id) {
            pinned.push(thread);
        } else if let Some(&index) = membership.get(&thread.id) {
            grouped[index].push(thread);
        } else {
            unfiled.push(thread);
        }
    }

    f.scroll_area("threads_scroll").flex(1.).show(|f| {
        f.column().cross(Align::Stretch).gap(1.).show(|f| {
            if !pinned.is_empty() {
                f.row()
                    .height(30.)
                    .padding_xy(10., 0.)
                    .gap(8.)
                    .items_center()
                    .show(|f| {
                        f.push_style(Style::new().with_fg(p.icon_muted));
                        f.icon(list.icons.pin, 15.);
                        f.pop_style();
                        f.text("Pinned")
                            .size(text::SMALL)
                            .weight(570.)
                            .color(p.text)
                            .flex(1.)
                            .show();
                        f.text(&pinned.len().to_string())
                            .size(text::MICRO)
                            .color(p.faint)
                            .show();
                    });
                for thread in pinned {
                    list.thread_row(f, thread, true, None);
                }
                f.spacer(6.);
            }
            for (folder, rows) in state.thread_folders.iter().zip(grouped) {
                f.push_id(&folder.id);
                let collapsed = query.is_empty() && state.collapsed_folders.contains(&folder.id);
                if list.folder_header(f, folder, rows.len(), collapsed, query.is_empty()) {
                    if collapsed {
                        state.collapsed_folders.remove(&folder.id);
                    } else {
                        state.collapsed_folders.insert(folder.id.clone());
                    }
                }
                if !collapsed {
                    for thread in rows {
                        list.thread_row(f, thread, false, Some(folder.id.as_str()));
                    }
                }
                f.pop_id();
            }
            if !list.folders.is_empty() && !unfiled.is_empty() {
                f.spacer(6.);
            }
            for thread in unfiled {
                list.thread_row(f, thread, false, None);
            }
            if matches == 0 {
                f.row()
                    .padding_xy(10., 8.)
                    .items_center()
                    .gap(8.)
                    .show(|f| {
                        f.push_style(Style::new().with_fg(p.faint));
                        f.icon(
                            if query.is_empty() {
                                list.icons.history
                            } else {
                                list.icons.search
                            },
                            16.,
                        );
                        f.pop_style();
                        f.text(if query.is_empty() {
                            "No threads yet"
                        } else {
                            "No matches"
                        })
                        .size(text::SMALL)
                        .color(p.faint)
                        .flex(1.)
                        .ellipsis()
                        .show();
                        if !query.is_empty()
                            && f.icon_action("clear_filter", list.icons.close)
                                .size(24., 24.)
                                .show()
                                .hint(list.hints, "Clear filter")
                                .clicked
                        {
                            state.thread_filter_buf.set("");
                        }
                    });
            }
        });
    });
    if !input.mouse_down(MouseButton::Left) || input.mouse_released(MouseButton::Left) {
        state.sidebar.drag = None;
    }
}

struct ThreadList<'a> {
    icons: crate::ui::icons::IconSet,
    p: &'a Palette,
    hints: &'a Hints,
    active: Option<&'a str>,
    folders: &'a [ThreadFolder],
    sidebar: &'a mut SidebarState,
    input: &'a Input,
    actions: &'a mut Vec<UserAction>,
}

impl ThreadList<'_> {
    fn thread_row(
        &mut self,
        f: &mut Frame<'_>,
        thread: &ThreadItem,
        pinned: bool,
        folder: Option<&str>,
    ) {
        f.push_id(&thread.id);
        self.render_row(f, thread, pinned, folder);
        f.pop_id();
    }

    fn render_row(
        &mut self,
        f: &mut Frame<'_>,
        thread: &ThreadItem,
        pinned: bool,
        folder: Option<&str>,
    ) {
        let (p, icons) = (self.p, self.icons);
        let active = self.active == Some(thread.id.as_str());
        let dragging = self.dragging();
        let show_actions = !dragging
            && (active
                || f.motion("thread_row").hover_t > 0.05
                || f.place_is_open("thread_menu")
                || f.place_is_open("folder_picker"));
        let label = thread.title.as_str();
        let lower = thread.status.to_lowercase();
        let busy = lower.contains("run") || lower == "active" || lower.contains("stream");
        let failed = lower.contains("fail") || lower.contains("error");
        let ink = if failed { p.danger } else { p.accent };
        let (resp, menu_button) = f
            .row()
            .id_label("thread_row", label)
            .height(33.)
            .padding_xy(10., 0.)
            .gap(8.)
            .items_center()
            .corner_radii(metric::RADIUS)
            .bg(if active {
                p.selection
            } else {
                Color::TRANSPARENT
            })
            .style(
                Style::new()
                    .with_bg_hover(if dragging && !pinned {
                        p.selection
                    } else {
                        p.hover
                    })
                    .with_bg_pressed(p.pressed),
            )
            .show(|f| {
                if folder.is_some() {
                    f.spacer(8.);
                }
                if failed || busy {
                    f.push_style(Style::new().with_fg(ink));
                    f.icon(icons.dot, 15.);
                    f.pop_style();
                } else {
                    f.spacer(15.);
                }
                f.text(label)
                    .size(text::UI)
                    .weight(if active { 530. } else { 440. })
                    .color(if active { p.text } else { p.muted })
                    .ellipsis()
                    .flex(1.)
                    .show();
                if show_actions {
                    Some(row_button(
                        self.hints,
                        f,
                        p,
                        "thread_options",
                        &format!("Options for {label}"),
                        icons.more,
                        false,
                    ))
                } else {
                    if failed || busy {
                        f.text(if failed { "Error" } else { "Active" })
                            .size(text::MICRO)
                            .color(ink)
                            .show();
                    } else {
                        f.text(&thread.message_count.to_string())
                            .size(text::MICRO)
                            .color(p.faint)
                            .show();
                    }
                    None
                }
            });
        resp.hint(self.hints, label);
        if dragging {
            if !pinned {
                self.drop_on(resp, folder);
            }
            return;
        }
        if let Some(button) = menu_button
            && self.thread_menu(f, button, thread, pinned, folder)
        {
            return;
        }
        if resp.pressed
            && self.input.mouse_pressed(MouseButton::Left)
            && !menu_button.is_some_and(|b| b.hovered)
        {
            self.sidebar.drag = Some(Drag::new(thread, folder, pinned, self.input.cursor()));
        }
        if resp.clicked {
            self.actions
                .push(UserAction::SelectThread(thread.id.clone()));
        }
    }

    fn thread_menu(
        &mut self,
        f: &mut Frame<'_>,
        button: Response,
        thread: &ThreadItem,
        pinned: bool,
        folder: Option<&str>,
    ) -> bool {
        const MENU: &str = "thread_menu";
        if button.clicked {
            f.place_toggle(MENU);
        }
        if f.place_is_open(MENU) {
            let mut items = vec![
                MenuItem::new(if pinned { "Unpin thread" } else { "Pin thread" })
                    .icon(self.icons.pin),
            ];
            let can_move = self
                .folders
                .iter()
                .any(|other| Some(other.id.as_str()) != folder);
            if can_move {
                items.push(MenuItem::new("Move to folder…").icon(self.icons.folder));
            }
            if folder.is_some() {
                items.push(MenuItem::new("Move out of folder").icon(self.icons.arrow_right));
            }
            items.push(MenuItem::new("Delete thread").icon(self.icons.trash));
            match PopupMenu::new(MENU)
                .width(226.)
                .show(f, button.rect, &items)
            {
                Some(0) => self
                    .actions
                    .push(UserAction::TogglePinThread(thread.id.clone())),
                Some(i) if i == items.len() - 1 => self
                    .actions
                    .push(UserAction::RequestDelete(thread.id.clone())),
                Some(1) if can_move => f.place_open("folder_picker"),
                Some(_) => self.actions.push(UserAction::MoveToFolder {
                    thread_id: thread.id.clone(),
                    folder_id: None,
                }),
                None => {}
            }
            return true;
        }
        if f.place_is_open("folder_picker") {
            self.folder_picker(f, button.rect, thread, folder);
            return true;
        }
        button.clicked
    }
}
