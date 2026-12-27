//! Named connections belong to the active server. A provider can have several.
use super::{
    hints::Hint,
    layout::{LayoutMetrics, text},
    marketplace::{category_badge, glyph},
    overlays::field_style,
    theme::{self, Palette},
};
use crate::state::{
    ActiveBackendKind, AppState, UserAction,
    discover::{ConnectionInfo, DiscoverAction as Action, DiscoverFilter as Filter},
};
use nuo_protocol::{PluginAdmission, PluginKind};
use optics_app::ui::{Align, Frame, IconId, Insets, Response, Style};
use std::collections::BTreeMap;

pub(super) fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    m: &LayoutMetrics,
) {
    let p = theme::palette(f);
    let width = (m.main_w - if m.main_w < 680. { 34. } else { 74. }).clamp(180., 940.);
    let compact = width / state.text_scale.max(1.) < 390.;
    let local_server = state.active_kind() == Some(ActiveBackendKind::LocalDaemon);
    f.push_id("connections");
    f.row()
        .flex(1.)
        .align(Align::Center)
        .cross(Align::Stretch)
        .show(|f| {
            f.column()
                .width(width)
                .cross(Align::Stretch)
                .padding(Insets::trbl(
                    if m.window_h < 600. { 4. } else { 15. },
                    0.,
                    12.,
                    0.,
                ))
                .gap(if m.window_h < 600. { 8. } else { 14. })
                .show(|f| {
                    heading(state, f, actions, &p, compact, local_server);
                    if !local_server {
                        mode_help(state, f, actions, &p, width);
                        return;
                    }
                    let submitted = search(state, f, actions, &p, compact);
                    f.scroll_area("accounts").flex(1.).show(|f| {
                        f.column()
                            .cross(Align::Stretch)
                            .gap(if compact { 14. } else { 20. })
                            .padding(Insets::trbl(4., 6., 8., 0.))
                            .show(|f| list(state, f, actions, &p, submitted));
                    });
                });
        });
    f.pop_id();
}

fn heading(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    compact: bool,
    local_server: bool,
) {
    f.row().items_center().gap(8.).show(|f| {
        if icon_button(f, "Back to workspace", state.icons.chevron_left, p, false)
            .hint(&state.hints, "Back to workspace (Esc)")
            .clicked
        {
            actions.push(UserAction::Discover(Action::Close));
        }
        f.text("Connections")
            .size(if compact { 19. } else { 25. })
            .weight(640.)
            .color(p.text)
            .flex(1.)
            .ellipsis()
            .show();
        if local_server {
            let add = f
                .action("Add connection")
                .primary()
                .height(35.)
                .disabled(state.discover.busy || state.discover.connections.is_none());
            let add = if compact {
                add
            } else {
                add.icon(state.icons.plus)
            };
            if add.show().clicked {
                actions.push(UserAction::Discover(Action::AddConnection));
            }
        }
    });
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

fn browse(f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    if f.action("Browse providers").height(35.).show().clicked {
        actions.push(UserAction::Discover(Action::Open(Filter::Providers)));
    }
}

fn mode_help(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    width: f32,
) {
    let local = state.is_local();
    let message = if local {
        "Choose Local plugins in Run mode to manage connections. Desktop keeps these accounts and threads separate from Standalone."
    } else {
        "To manage provider connections, choose Local plugins or connect to a server over a native socket."
    };
    f.column()
        .flex(1.)
        .align(Align::Center)
        .cross(Align::Center)
        .gap(16.)
        .show(|f| {
            glyph(f, state.icons.plug, 36., p.icon_muted);
            f.text(message)
                .size(text::PROSE)
                .color(p.muted)
                .max_width((width - 32.).min(430.))
                .align(Align::Center)
                .wrap(true)
                .show();
            f.row().items_center().gap(8.).show(|f| {
                if local {
                    browse(f, actions);
                }
                if f.action("Run mode").primary().height(35.).show().clicked {
                    actions.push(UserAction::ToggleConnectionPanel);
                }
            });
        });
}

fn search(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    compact: bool,
) -> bool {
    let modal = state.modal_open();
    let d = &mut state.discover;
    f.row().items_center().gap(6.).show_flat(|f| {
        let focus = !modal && std::mem::take(&mut d.focus_search);
        if focus {
            f.focus("connection_search");
        }
        let field = f
            .field("connection_search", &mut d.connection_query)
            .leading(state.icons.search, 17.)
            .placeholder(if compact {
                "Search connections…"
            } else {
                "Search connections, providers or models…"
            })
            .style(field_style(p).with_bg(p.layer1))
            .height(40.)
            .flex(1.)
            .show();
        if focus {
            f.textedit_set_selection(
                "connection_search",
                0,
                d.connection_query.as_str().len() as u32,
            );
        }
        let clear = !d.connection_query.as_str().is_empty()
            && icon_button(f, "Clear search", state.icons.close, p, false)
                .hint(&state.hints, "Clear search")
                .clicked;
        if clear {
            d.connection_query.set("");
            d.focus_search = true;
        }
        if clear || field.changed {
            f.scroll_to("accounts", 0., 0.);
        }
        let refresh = if d.error.is_some() && !d.modal() {
            f.action("Retry")
                .icon(state.icons.refresh)
                .height(34.)
                .disabled(d.busy)
                .show()
        } else {
            icon_button(f, "Refresh connections", state.icons.refresh, p, d.busy)
        };
        if refresh.hint(&state.hints, "Refresh connections").clicked {
            actions.push(UserAction::Discover(Action::Refresh));
        }
        field.submitted && !modal && !clear && !d.busy
    })
}

fn list(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    submitted: bool,
) {
    let d = &state.discover;
    if !d.modal() {
        if let Some(error) = &d.error {
            f.text(error)
                .size(text::UI)
                .color(p.danger)
                .wrap(true)
                .show();
        } else if d.busy {
            f.text("Refreshing connections…")
                .size(text::UI)
                .color(p.muted)
                .show();
        }
    }
    let Some(list) = &d.connections else { return };
    let query = d.connection_query.as_str().trim().to_lowercase();
    let matches = |s: &str| s.to_lowercase().contains(&query);
    if list.rows.is_empty() && !d.busy && d.error.is_none() {
        first_connection(state, f, actions, p, matches);
        return;
    }
    let mut groups = BTreeMap::<&str, Vec<&ConnectionInfo>>::new();
    for row in &list.rows {
        groups.entry(&row.provider).or_default().push(row);
    }
    let mut count = 0;
    let mut first = None;
    for (id, mut rows) in groups {
        let plugin = state
            .server_plugins
            .iter()
            .find(|p| p.kind == PluginKind::Provider && p.id == id);
        let name = plugin
            .map(|p| p.name.as_str())
            .or_else(|| {
                d.items
                    .iter()
                    .find(|item| item.filter == Filter::Providers && item.id == id)
                    .map(|item| item.name.as_str())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        if !query.is_empty() && !matches(name) && !matches(id) {
            rows.retain(|r| {
                matches(&r.name) || matches(&r.model) || r.models.iter().any(|m| matches(m))
            });
        }
        if rows.is_empty() {
            continue;
        }
        count += rows.len();
        first.get_or_insert(&rows[0].name);
        let blocked = plugin.is_some_and(|p| {
            !matches!(
                p.admission,
                PluginAdmission::Trusted | PluginAdmission::NotRequired
            )
        });
        f.column().cross(Align::Stretch).gap(8.).show(|f| {
            if provider_header(
                state,
                f,
                p,
                id,
                name,
                rows.len(),
                plugin.is_some() && !blocked,
            ) {
                actions.push(UserAction::Discover(Action::ChooseProvider(id.to_owned())));
            }
            f.column()
                .cross(Align::Stretch)
                .padding(4.)
                .gap(2.)
                .corner_radii(14.)
                .bg(p.layer1)
                .show(|f| {
                    for row in rows {
                        if account(state, f, p, row, row.name == list.default_id, blocked) {
                            actions.push(UserAction::Discover(Action::Account(row.name.clone())));
                        }
                    }
                });
        });
    }
    if submitted
        && !query.is_empty()
        && count == 1
        && let Some(name) = first
    {
        actions.push(UserAction::Discover(Action::Account(name.clone())));
    }
    if count == 0 && !d.busy && d.error.is_none() {
        f.column()
            .cross(Align::Center)
            .gap(12.)
            .padding_xy(0., 28.)
            .show(|f| {
                glyph(f, state.icons.search, 30., p.icon_muted);
                f.text("No matching connections")
                    .size(text::UI)
                    .color(p.muted)
                    .show();
            });
    }
}

fn first_connection(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    matches: impl Fn(&str) -> bool,
) {
    let mut providers = state
        .server_plugins
        .iter()
        .filter(|item| {
            item.kind == PluginKind::Provider
                && matches!(
                    item.admission,
                    PluginAdmission::Trusted | PluginAdmission::NotRequired
                )
        })
        .peekable();
    if providers.peek().is_none() {
        f.column()
            .cross(Align::Center)
            .gap(12.)
            .padding_xy(0., 28.)
            .show(|f| {
                glyph(f, state.icons.plug, 32., p.icon_muted);
                f.text("No connections yet")
                    .size(text::H2)
                    .weight(600.)
                    .color(p.text)
                    .show();
                f.text("Install or approve a provider in Extensions to add your first connection.")
                    .size(text::UI)
                    .color(p.muted)
                    .align(Align::Center)
                    .wrap(true)
                    .show();
                browse(f, actions);
            });
        return;
    }
    f.column().cross(Align::Stretch).gap(10.).show(|f| {
        f.text("Choose a provider for your first connection")
            .size(text::H2)
            .weight(610.)
            .color(p.text)
            .wrap(true)
            .show();
        let mut found = false;
        for item in providers.filter(|item| matches(&item.name) || matches(&item.id)) {
            found = true;
            f.push_id(&item.id);
            let (row, ()) = f
                .row()
                .id_label("first_connection", &item.name)
                .items_center()
                .gap(12.)
                .padding(12.)
                .corner_radii(10.)
                .bg(p.layer1)
                .style(
                    Style::new()
                        .with_bg_hover(p.hover)
                        .with_bg_pressed(p.pressed),
                )
                .show(|f| {
                    if !state.listing_images.paint(f, &item.id, 36.) {
                        category_badge(f, state.icons, p, Filter::Providers, 36.);
                    }
                    f.text(&item.name)
                        .size(text::H3)
                        .weight(590.)
                        .color(p.text)
                        .ellipsis()
                        .flex(1.)
                        .show();
                    glyph(f, state.icons.plus, 18., p.accent);
                });
            if row.clicked {
                actions.push(UserAction::Discover(Action::ChooseProvider(
                    item.id.clone(),
                )));
            }
            f.pop_id();
        }
        if !found {
            f.text("No matching providers")
                .size(text::UI)
                .color(p.muted)
                .show();
        }
        f.row().items_center().show(|f| browse(f, actions));
    });
}

fn provider_header(
    state: &AppState,
    f: &mut Frame<'_>,
    p: &Palette,
    id: &str,
    name: &str,
    count: usize,
    can_add: bool,
) -> bool {
    let unit = if count == 1 {
        "connection"
    } else {
        "connections"
    };
    f.row().gap(10.).items_center().show_flat(|f| {
        if !state.listing_images.paint(f, id, 34.) {
            category_badge(f, state.icons, p, Filter::Providers, 34.);
        }
        f.text(if name.is_empty() {
            "Other providers"
        } else {
            name
        })
        .size(text::H2)
        .weight(610.)
        .color(p.text)
        .ellipsis()
        .flex(1.)
        .show();
        f.text(&format!("{count} {unit}"))
            .size(text::SMALL)
            .color(p.faint)
            .show();
        if !can_add {
            return false;
        }
        let label = format!("Add another {name} connection");
        f.push_id(id);
        let clicked = icon_button(f, &label, state.icons.plus, p, state.discover.busy)
            .hint(&state.hints, &label)
            .clicked;
        f.pop_id();
        clicked
    })
}

fn account(
    state: &AppState,
    f: &mut Frame<'_>,
    p: &Palette,
    row: &ConnectionInfo,
    default: bool,
    blocked: bool,
) -> bool {
    let (status, tone) = if blocked {
        ("Provider blocked", p.warning)
    } else if !row.ready {
        (
            if row.oauth {
                "Sign-in required"
            } else {
                "Needs API key"
            },
            p.warning,
        )
    } else if row.models.is_empty() {
        ("No models", p.warning)
    } else {
        ("Ready", p.success)
    };
    let model = if row.model.is_empty() {
        "No model selected"
    } else {
        &row.model
    };
    f.push_id(&row.name);
    let (button, ()) = f
        .row()
        .id_label("account", &row.name)
        .items_center()
        .gap(12.)
        .padding_xy(12., if state.text_scale > 1.2 { 8. } else { 11. })
        .corner_radii(10.)
        .disabled(state.discover.busy)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.column().flex(1.).cross(Align::Stretch).gap(4.).show(|f| {
                f.text(&row.name)
                    .size(text::H3)
                    .weight(590.)
                    .color(p.text)
                    .ellipsis()
                    .show();
                f.text(model)
                    .size(text::SMALL)
                    .color(p.muted)
                    .ellipsis()
                    .show();
            });
            f.column().cross(Align::End).gap(4.).show(|f| {
                if default {
                    f.text("Default")
                        .size(text::SMALL)
                        .weight(600.)
                        .color(p.accent)
                        .show();
                }
                f.text(status).size(text::SMALL).color(tone).show();
            });
            glyph(f, state.icons.right, 15., p.icon_muted);
        });
    f.pop_id();
    button
        .hint(&state.hints, "Choose a model or manage this connection")
        .clicked
}

#[cfg(test)]
mod tests;
