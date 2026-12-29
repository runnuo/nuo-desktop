//! The sidebar selection, heading and search field share one workspace destination.
use super::{
    connections,
    layout::LayoutMetrics,
    marketplace::{self, glyph},
    overlays::field_style,
    theme::{self, Palette},
    workflows,
};
use crate::state::{
    ActiveBackendKind, AppState, UserAction,
    discover::{DiscoverAction as Action, DiscoverPage as Page},
};
use optics_app::ui::{Align, Frame, IconId, Insets, Response, Style};

pub(super) fn build(
    page: Page,
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    m: &LayoutMetrics,
) {
    let (id, limit) = match page {
        Page::Marketplace => ("marketplace", 1080.),
        Page::Connections => ("connections", 940.),
        Page::Workflows => ("workflows", 940.),
    };
    let width = (m.main_w - if m.main_w < 680. { 34. } else { 74. }).clamp(180., limit);
    let space = width / state.text_scale.max(1.);
    let short = m.window_h < 600.;
    f.push_id(id);
    f.row()
        .flex(1.)
        .align(Align::Center)
        .items_stretch()
        .show(|f| {
            f.column()
                .width(width)
                .items_stretch()
                .padding(Insets::trbl(if short { 4. } else { 15. }, 0., 12., 0.))
                .gap(if short { 8. } else { 14. })
                .show(|f| {
                    heading(page, state, f, actions, space);
                    match page {
                        Page::Marketplace => marketplace::build(state, f, actions, width),
                        Page::Connections => connections::build(state, f, actions, width),
                        Page::Workflows => workflows::build(state, f, actions, width),
                    }
                });
        });
    f.pop_id();
}

fn heading(
    page: Page,
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    space: f32,
) {
    let p = theme::palette(f);
    f.row().items_center().gap(8.).show(|f| {
        if icon_button(f, "Back to workspace", state.icons.chevron_left, &p, false).clicked {
            actions.push(UserAction::Discover(Action::Close));
        }
        f.text(page.label())
            .size(if space < 390. { 19. } else { 25. })
            .weight(640.)
            .color(p.text)
            .flex(1.)
            .ellipsis()
            .show();
        match page {
            Page::Marketplace => {
                let manage = if space < 335. {
                    f.icon_action("manage_plugins", state.icons.settings)
                        .tooltip("Manage desktop and server plugins")
                        .size(32., 32.)
                        .subtle()
                        .show()
                } else {
                    f.action("Manage")
                        .tooltip("Manage desktop and server plugins")
                        .icon(state.icons.settings)
                        .height(32.)
                        .show()
                };
                if manage.clicked {
                    actions.push(UserAction::TogglePluginsDrawer);
                }
            }
            Page::Connections if state.active_kind() == Some(ActiveBackendKind::LocalDaemon) => {
                let add = f
                    .action("Add connection")
                    .primary()
                    .height(35.)
                    .disabled(state.discover.busy || state.discover.connections.is_none());
                let add = if space < 390. {
                    add
                } else {
                    add.icon(state.icons.plus)
                };
                if add.show().clicked {
                    actions.push(UserAction::Discover(Action::AddConnection));
                }
            }
            Page::Connections | Page::Workflows => {}
        }
    });
}

pub(super) fn search(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    compact: bool,
) -> bool {
    let Some(page) = state.discover.page() else {
        return false;
    };
    let (id, list, label, placeholder) = match page {
        Page::Marketplace => (
            "discover_search",
            "catalog",
            "Refresh catalog",
            "Search packages…",
        ),
        Page::Connections => (
            "connection_search",
            "accounts",
            "Refresh connections",
            if compact {
                "Search connections…"
            } else {
                "Search connections, providers or models…"
            },
        ),
        Page::Workflows => (
            "workflow_search",
            "plans",
            "Refresh workflows",
            if compact {
                "Search workflows…"
            } else {
                "Search workflows and schedules…"
            },
        ),
    };
    let p = theme::palette(f);
    let modal = state.modal_open();
    let d = &mut state.discover;
    let busy = if page == Page::Workflows {
        state.server_plugins_loading
    } else {
        d.busy
    };
    let (changed, submitted) = f.row().items_center().gap(6.).show_flat(|f| {
        let focus = !modal && std::mem::take(&mut d.focus_search);
        if focus {
            f.focus(id);
        }
        let query = page.query_mut(d);
        let field = f
            .field(id, query)
            .leading(state.icons.search, 17.)
            .placeholder(placeholder)
            .style(field_style(&p).with_bg(p.layer1))
            .height(40.)
            .flex(1.)
            .show();
        if focus {
            f.textedit_set_selection(id, 0, query.as_str().len() as u32);
        }
        let clear = !query.as_str().is_empty()
            && icon_button(f, "Clear search", state.icons.close, &p, false).clicked;
        if clear {
            d.clear_search();
        }
        let refresh = if page != Page::Workflows && d.error.is_some() && !d.modal() {
            f.action("Retry")
                .tooltip(label)
                .icon(state.icons.refresh)
                .height(34.)
                .disabled(busy)
                .show()
        } else {
            icon_button(f, label, state.icons.refresh, &p, busy)
        };
        if refresh.clicked {
            actions.push(match page {
                Page::Workflows => UserAction::RefreshPlugins,
                Page::Connections | Page::Marketplace => UserAction::Discover(Action::Refresh),
            });
        }
        (
            clear || field.changed,
            field.submitted && !modal && !clear && !busy,
        )
    });
    if changed {
        f.scroll_to(list, 0., 0.);
    }
    submitted
}

// Use a labelled row so icon-only controls have accessible names.
pub(super) fn icon_button(
    f: &mut Frame<'_>,
    name: &str,
    icon: IconId,
    p: &Palette,
    disabled: bool,
) -> Response {
    f.row()
        .id_label(name, name)
        .tooltip(name)
        .width(34.)
        .height(34.)
        .items_center()
        .align(Align::Center)
        .corner_radii(9.)
        .disabled(disabled)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| glyph(f, icon, 17., p.icon_muted))
        .0
}
