//! Compact top chrome: sidebar toggle, mark/navigation, session tabs,
//! connection status, inspector toggle, and settings.

use optics_ui::patterns::{TabAction, TabItem, TabStrip};
use optics_ui::{Align, BorderEdges, ButtonVariant, Frame};

use crate::state::{AppState, ConnectionState, UserAction};
use crate::ui::layout::{TITLEBAR_H, metric};
use crate::ui::theme;

// Reserve the fixed navigation, connection and overflow controls before
// asking Optics to measure the strip. Its intrinsic width is otherwise unbounded.
fn visible_tabs(width: f32, len: usize, active: usize) -> (std::ops::Range<usize>, f32) {
    let available = (width - 400.0).max(100.0);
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
        .padding_xy(8.0, 5.0)
        .bg(p.bg_deep)
        .border(p.border_muted)
        .border_width(1.0)
        .border_edges(BorderEdges::BOTTOM)
        .show(|f| {
            if f.icon_action("title_sidebar", icons.sidebar)
                .tooltip("Toggle sidebar (Ctrl+B)")
                .active(metrics.sidebar_w > 0.0)
                .subtle()
                .size(30.0, metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::ToggleSidebar);
            }

            f.icon(icons.brand, 17.0);
            f.spacer(2.0);

            if f.icon_action("title_new", icons.plus)
                .tooltip("New thread (Ctrl+N)")
                .subtle()
                .size(30.0, metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::TabNew);
            }
            if f.icon_action("title_palette", icons.search)
                .tooltip("Search or run a command (Ctrl+K)")
                .subtle()
                .size(30.0, metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::OpenPalette);
            }

            // Session tabs
            if !state.tabs.open.is_empty() {
                f.spacer(4.0);
                let len = state.tabs.open.len();
                let active = state.tabs.active.min(len - 1);
                let (range, tab_width) = visible_tabs(metrics.window_w, len, active);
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

            let conn_label = match &state.connection {
                ConnectionState::Disconnected => "Offline".to_string(),
                ConnectionState::Connecting { .. } => "Connecting".to_string(),
                ConnectionState::Ready { kind, .. } => kind.label().to_string(),
                ConnectionState::Error(_) => "Error".to_string(),
            };
            if f.action(&format!("● {conn_label}"))
                .id("title_connection")
                .variant(ButtonVariant::Subtle)
                .height(metric::ROW)
                .tooltip("Connections")
                .show()
                .clicked
            {
                actions.push(UserAction::ToggleConnectionPanel);
            }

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

            if f.icon_action("title_settings", icons.settings)
                .tooltip("Settings (Ctrl+,)")
                .active(state.settings_open)
                .subtle()
                .size(30.0, metric::ROW)
                .show()
                .clicked
            {
                actions.push(UserAction::OpenSettings);
            }
        });
    f.pop_id();
}
