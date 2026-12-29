//! Named connections belong to the active server. A provider can have several.
use super::{
    layout::text,
    marketplace::{category_badge, glyph},
    pages::{self, icon_button},
    theme::{self, Palette},
};
use crate::state::{
    ActiveBackendKind, AppState, UserAction,
    discover::{ConnectionInfo, DiscoverAction as Action, DiscoverFilter as Filter},
};
use nuo_protocol::{PluginAdmission, PluginKind};
use optics_app::ui::{Align, Frame, Insets, Style};
use std::collections::BTreeMap;

pub(super) fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    width: f32,
) {
    let p = theme::palette(f);
    if state.active_kind() != Some(ActiveBackendKind::LocalDaemon) {
        mode_help(state, f, actions, &p, width);
        return;
    }
    let compact = width / state.text_scale.max(1.) < 390.;
    let submitted = pages::search(state, f, actions, compact);
    f.scroll_area("accounts").flex(1.).show(|f| {
        f.column()
            .items_stretch()
            .gap(if compact { 14. } else { 20. })
            .padding(Insets::trbl(4., 6., 8., 0.))
            .show(|f| list(state, f, actions, &p, submitted));
    });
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
        .items_center()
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
        f.column().items_stretch().gap(8.).show(|f| {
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
                .items_stretch()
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
            .items_center()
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
            .items_center()
            .gap(12.)
            .padding_xy(0., 28.)
            .show(|f| {
                glyph(f, state.icons.plug, 32., p.icon_muted);
                f.text("No connections yet")
                    .size(text::H2)
                    .weight(600.)
                    .color(p.text)
                    .show();
                f.text(
                    "Install or approve a provider in Marketplace to add your first connection.",
                )
                .size(text::UI)
                .color(p.muted)
                .align(Align::Center)
                .wrap(true)
                .show();
                browse(f, actions);
            });
        return;
    }
    f.column().items_stretch().gap(10.).show(|f| {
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
        let clicked = icon_button(f, &label, state.icons.plus, p, state.discover.busy).clicked;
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
        .tooltip("Choose a model or manage this connection")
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
            f.column().flex(1.).items_stretch().gap(4.).show(|f| {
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
            f.column().items_end().gap(4.).show(|f| {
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
    button.clicked
}

#[cfg(test)]
mod tests;
