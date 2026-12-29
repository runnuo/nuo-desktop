//! Application controls. Session navigation lives in the sidebar.

use optics_app::ui::{Align, Frame, Style};

use crate::state::{AppState, ConnectionState, UserAction, discover::DiscoverPage};
use crate::ui::layout::{TITLEBAR_H, metric};
use crate::ui::theme;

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
        .items_center()
        .gap(4.0)
        .bg(p.bg_base)
        .show(|f| {
            let expanded = metrics.sidebar_w > 0.0;
            f.row()
                .width(if expanded { metrics.sidebar_w } else { 150.0 })
                .height(TITLEBAR_H)
                .padding_xy(if expanded { 16.0 } else { 6.0 }, 0.0)
                .gap(6.0)
                .items_center()
                .bg(if expanded { p.bg_deep } else { p.bg_base })
                .show(|f| {
                    if expanded {
                        let (home, ()) = f
                            .row()
                            .id_label("home_link", "Home")
                            .tooltip("Return to workspace home")
                            .items_center()
                            .height(34.)
                            .gap(8.)
                            .corner_radii(8.)
                            .style(Style::new().with_bg_hover(p.hover))
                            .show(|f| {
                                f.push_style(Style::new().with_fg(p.accent));
                                f.icon(icons.brand, 24.);
                                f.pop_style();
                                f.text("Nuo").size(17.).weight(680.).color(p.text).show();
                            });
                        if home.clicked {
                            actions.push(UserAction::ShowHome);
                        }
                        super::flex_spacer(f);
                    }
                    f.push_style(Style::new().with_fg(p.muted).with_font_size(17.0));
                    if f.icon_action("title_sidebar", icons.sidebar)
                        .subtle()
                        .size(30.0, 30.0)
                        .tooltip("Toggle sidebar (Ctrl+B)")
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ToggleSidebar);
                    }
                    let (search, ()) = f
                        .row()
                        .id_label("title_palette", "Commands")
                        .tooltip("Search threads and commands (Ctrl+K)")
                        .width(30.)
                        .height(30.)
                        .items_center()
                        .align(Align::Center)
                        .corner_radii(metric::RADIUS)
                        .style(
                            Style::new()
                                .with_bg_hover(p.hover)
                                .with_bg_pressed(p.pressed),
                        )
                        .show(|f| {
                            f.icon(icons.search, 17.);
                        });
                    if search.clicked {
                        actions.push(UserAction::OpenPalette);
                    }
                    if !expanded {
                        if f.icon_action("title_new", icons.compose)
                            .size(30.0, 30.0)
                            .tooltip("New thread (Ctrl+N)")
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::CreateThread);
                        }
                        if f.icon_action("title_marketplace", icons.extensions)
                            .active(state.discover.page() == Some(DiscoverPage::Marketplace))
                            .size(30., 30.)
                            .tooltip("Marketplace (Ctrl+Shift+X)")
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::Discover(
                                crate::state::discover::DiscoverAction::Resume,
                            ));
                        }
                    }
                    f.pop_style();
                });

            super::flex_spacer(f);

            let (conn_label, color) = match &state.connection {
                ConnectionState::Disconnected => ("Offline", p.faint),
                ConnectionState::Connecting { .. } => ("Connecting", p.warning),
                ConnectionState::Ready { .. } if state.managed => ("Local plugins", p.success),
                ConnectionState::Ready { kind, .. } => (kind.label(), p.success),
                ConnectionState::Error(_) => ("Error", p.danger),
            };
            let (connection, ()) = f
                .row()
                .id_label("title_connection", conn_label)
                .bg(if state.show_connection_panel {
                    p.layer2
                } else {
                    p.layer1
                })
                .items_center()
                .height(30.0)
                .gap(6.0)
                .padding_xy(8.0, 0.0)
                .corner_radii(10.)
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
                .active(metrics.inspector_w > 0.0)
                .subtle()
                .size(30.0, metric::ROW)
                .tooltip("Toggle inspector (Ctrl+Alt+B)")
                .show()
                .clicked
            {
                actions.push(UserAction::ToggleInspector);
            }

            if !expanded
                && f.icon_action("title_settings", icons.settings)
                    .active(state.settings_open)
                    .subtle()
                    .size(30.0, metric::ROW)
                    .tooltip("Settings (Ctrl+,)")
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
