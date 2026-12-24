//! Compact top chrome: sidebar toggle, mark/navigation, session tabs,
//! connection status, inspector toggle, and settings.

use optics_ui::patterns::{TabAction, TabItem, TabStrip};
use optics_ui::{Align, Frame, Style};

use crate::state::{AppState, ConnectionState, UserAction};
use crate::ui::layout::{TITLEBAR_H, metric};
use crate::ui::theme;

// Reserve the fixed navigation, connection and overflow controls before
// asking Optics to measure the strip. Its intrinsic width is otherwise unbounded.
fn visible_tabs(width: f32, len: usize, active: usize) -> (std::ops::Range<usize>, f32) {
    let available = width.max(100.0);
    let count = ((available / 104.0) as usize).max(1).min(len);
    let start = active.saturating_sub(count / 2).min(len - count);
    let tab_width = (available / count.max(1) as f32 - 4.0).min(168.0);
    (start..start + count, tab_width)
}

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    metrics: &super::layout::LayoutMetrics,
) {
    let p = theme::palette(f);
    let icons = state.icons;
    f.push_id("titlebar");
    f.row()
        .height(TITLEBAR_H)
        .cross(Align::Center)
        .gap(4.0)
        .bg(p.bg_base)
        .show(|f| {
            let expanded = metrics.sidebar_w > 0.0;
            f.row()
                .width(if expanded { metrics.sidebar_w } else { 114.0 })
                .height(TITLEBAR_H)
                .padding_xy(if expanded { 16.0 } else { 6.0 }, 0.0)
                .gap(6.0)
                .items_center()
                .bg(if expanded { p.bg_deep } else { p.bg_base })
                .show(|f| {
                    if expanded {
                        f.push_style(Style::new().with_fg(p.accent));
                        f.icon(icons.brand, 23.0);
                        f.pop_style();
                        f.text("Nuo").size(16.0).weight(650.0).color(p.text).show();
                        super::flex_spacer(f);
                    }
                    f.push_style(Style::new().with_fg(p.muted).with_font_size(17.0));
                    if f.icon_action("title_sidebar", icons.sidebar)
                        .tooltip("Toggle sidebar (Ctrl+B)")
                        .subtle()
                        .size(30.0, 30.0)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ToggleSidebar);
                    }
                    if !expanded {
                        if state.session.thread_id.is_some()
                            && f.icon_action("title_new", icons.compose)
                                .tooltip("New session (Ctrl+N)")
                                .size(30.0, 30.0)
                                .show()
                                .clicked
                        {
                            actions.push(UserAction::TabNew);
                        }
                        if f.icon_action("title_palette", icons.search)
                            .tooltip("Search sessions and commands (Ctrl+K)")
                            .size(30.0, 30.0)
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::OpenPalette);
                        }
                    }
                    f.pop_style();
                });

            // Session tabs
            if state.tabs.open.len() > 1 {
                f.spacer(4.0);
                let len = state.tabs.open.len();
                let active = state.tabs.active.min(len - 1);
                let fixed = if expanded { metrics.sidebar_w } else { 148.0 };
                let controls = 204.0 + 88.0 * (state.text_scale - 1.0).max(0.0);
                let (range, tab_width) =
                    visible_tabs(metrics.window_w - fixed - controls, len, active);
                let start = range.start;
                let tabs: Vec<TabItem> = state.tabs.open[range]
                    .iter()
                    .map(|entry| {
                        let title = if state.drafts.contains_key(&entry.thread_id) {
                            format!("• {}", entry.title)
                        } else {
                            entry.title.clone()
                        };
                        TabItem::new(title).closable(true)
                    })
                    .collect();
                f.push_id_int(start as i64);
                let action = TabStrip::new("session_tabs")
                    .height(30.0)
                    .min_tab_width(88.0)
                    .max_tab_width(tab_width)
                    .close_icon(icons.close)
                    .show_new_button(false)
                    .show(f, &tabs, active - start);
                f.pop_id();
                match action {
                    TabAction::Select(i) => actions.push(UserAction::TabSelect(start + i)),
                    TabAction::Close(i) => actions.push(UserAction::TabClose(start + i)),
                    TabAction::NewTab => actions.push(UserAction::TabNew),
                    TabAction::Move(from, to) => {
                        actions.push(UserAction::TabMove(start + from, start + to))
                    }
                    TabAction::PressedOnTab | TabAction::None => {}
                }
                if len > tabs.len()
                    && f.icon_action("more_tabs", icons.more)
                        .tooltip("Switch sessions (Ctrl+K)")
                        .subtle()
                        .size(26.0, metric::ROW)
                        .show()
                        .clicked
                {
                    actions.push(UserAction::OpenPalette);
                }
            }

            super::flex_spacer(f);

            let (conn_label, color) = match &state.connection {
                ConnectionState::Disconnected => ("Offline", p.faint),
                ConnectionState::Connecting { .. } => ("Connecting", p.warning),
                ConnectionState::Ready { kind, .. } => (kind.label(), p.success),
                ConnectionState::Error(_) => ("Error", p.danger),
            };
            let (connection, ()) = f
                .row()
                .id_label("title_connection", conn_label)
                .tooltip("Manage connections")
                .items_center()
                .height(30.0)
                .gap(6.0)
                .padding_xy(8.0, 0.0)
                .corner_radii(metric::RADIUS)
                .style(
                    Style::new()
                        .with_bg_hover(p.hover)
                        .with_bg_pressed(p.pressed),
                )
                .show(|f| {
                    f.push_style(Style::new().with_fg(color));
                    f.icon(icons.dot, 11.0);
                    f.pop_style();
                    f.text(conn_label)
                        .size(12.0)
                        .weight(500.0)
                        .color(p.muted)
                        .show();
                    f.push_style(Style::new().with_fg(p.faint));
                    f.icon(icons.down, 12.0);
                    f.pop_style();
                });
            if connection.clicked {
                actions.push(UserAction::ToggleConnectionPanel);
            }
            f.push_style(Style::new().with_fg(p.muted).with_font_size(17.0));
            if f.icon_action("title_inspector", icons.panel)
                .tooltip("Toggle inspector (Ctrl+Alt+B)")
                .active(metrics.inspector_w > 0.0)
                .subtle()
                .size(30.0, metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::ToggleInspector);
            }

            if !expanded
                && f.icon_action("title_settings", icons.settings)
                    .tooltip("Settings (Ctrl+,)")
                    .active(state.settings_open)
                    .subtle()
                    .size(30.0, metric::ROW)
                    .show()
                    .clicked
            {
                actions.push(UserAction::OpenSettings);
            }
            f.pop_style();
            f.spacer(22.0);
        });
    f.pop_id();
}
