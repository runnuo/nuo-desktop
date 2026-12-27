//! The extension catalog is a workbench destination. Review and authorization
//! stay in the same modal flow as provider setup from the composer.
use super::{
    hints::Hint,
    icons::IconSet,
    layout::{LayoutMetrics, text},
    overlays::field_style,
    theme::{self, Palette},
};
use crate::state::{
    AppState, UserAction,
    discover::{
        DiscoverAction as Action, DiscoverFilter as Filter, DiscoverItem as Item, package_id,
    },
};
use optics_app::ui::{Align, Color, Frame, IconId, Insets, Style};

const CATEGORIES: [Filter; 7] = [
    Filter::All,
    Filter::Providers,
    Filter::Tools,
    Filter::Agents,
    Filter::Workflows,
    Filter::Scenarios,
    Filter::Installed,
];

fn category(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "All",
        Filter::Providers => "Providers",
        Filter::Tools => "Tools",
        Filter::Agents => "Agents",
        Filter::Workflows => "Workflows",
        Filter::Scenarios => "Scenarios",
        Filter::Installed => "Installed",
    }
}

fn matches(item: &Item, filter: Filter, query: &str) -> bool {
    let category = match filter {
        Filter::All => item.filter != Filter::Scenarios || !query.is_empty(),
        Filter::Installed => item.filter != Filter::Scenarios && item.installed,
        other => other == item.filter,
    };
    category
        && (query.is_empty()
            || [
                &item.name,
                &item.id,
                &item.description,
                &item.publisher,
                &item.endpoint,
            ]
            .iter()
            .any(|s| s.to_lowercase().contains(query)))
}

// A trusted tool has no install action. Its row still opens its permissions
// and management controls, as do installed packages with a version conflict.
fn open_item(item: &Item) -> UserAction {
    UserAction::Discover(if item.enabled {
        Action::Review(item.id.clone())
    } else {
        Action::Manage(item.id.clone())
    })
}

pub(super) fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    m: &LayoutMetrics,
) {
    let p = theme::palette(f);
    let padding = if m.main_w < 680. { 16. } else { 36. };
    let width = (m.main_w - 2. * padding - 2.).clamp(180., 1080.);
    let available = width / state.text_scale.max(1.);
    f.push_id("marketplace");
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
                    heading(state, f, actions, &p, available);
                    let submitted = search(state, f, actions, &p);
                    categories(state, f, actions, &p, width);
                    results(state, f, actions, &p, available, submitted);
                    status(state, f, &p);
                });
        });
    f.pop_id();
}

fn results(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    available: f32,
    submitted: bool,
) {
    let d = &state.discover;
    if d.items.is_empty() && d.busy {
        message(f, p, state.icons.extensions, "Loading extensions…");
        return;
    }
    let query = d.query.as_str().trim().to_lowercase();
    let items: Vec<_> = d
        .items
        .iter()
        .filter(|item| matches(item, d.filter, &query))
        .collect();
    if submitted
        && !query.is_empty()
        && !d.busy
        && !state.modal_open()
        && let [item] = items.as_slice()
        && (item.enabled || item.installed)
    {
        actions.push(open_item(item));
    }
    f.scroll_area("catalog").flex(1.).show(|f| {
        f.column()
            .cross(Align::Stretch)
            .gap(14.)
            .padding(Insets::trbl(4., 6., 20., 0.))
            .show(|f| {
                if let Some(error) = &d.error
                    && !d.modal()
                {
                    f.text(error)
                        .size(text::UI)
                        .color(p.danger)
                        .wrap(true)
                        .show();
                }
                if d.filter == Filter::All && query.is_empty() {
                    scenarios(state, f, actions, p, available);
                }
                if items.is_empty() {
                    if d.error.is_none() {
                        empty(state, f, actions, p);
                    }
                    return;
                }
                let label = match d.filter {
                    _ if !query.is_empty() => "Search results",
                    Filter::All => "All extensions",
                    Filter::Installed => "Installed from this catalog",
                    other => category(other),
                };
                section(f, p, label, items.len());
                let cols = if available >= 795. && items.len() > 1 {
                    2
                } else {
                    1
                };
                f.grid(cols)
                    .gap(4.)
                    .col_gap(20.)
                    .align(Align::Stretch)
                    .show(|f| {
                        for item in items {
                            f.push_id(&item.id);
                            listing(state, f, actions, p, item, available / cols as f32);
                            f.pop_id();
                        }
                    });
            });
    });
}

fn status(state: &AppState, f: &mut Frame<'_>, p: &Palette) {
    let d = &state.discover;
    if d.source.is_empty() {
        return;
    }
    f.row().gap(7.).items_center().show(|f| {
        glyph(f, state.icons.shield, 14., p.faint);
        f.text(&d.source)
            .size(text::SMALL)
            .color(p.faint)
            .flex(1.)
            .ellipsis()
            .show();
        if d.busy && !d.modal() {
            f.text("Refreshing…")
                .size(text::SMALL)
                .color(p.muted)
                .show();
        } else if !state.supports_extension_install() {
            f.text("Browse only")
                .size(text::SMALL)
                .color(p.muted)
                .show();
        }
    });
}

pub(super) fn glyph(f: &mut Frame<'_>, icon: IconId, size: f32, color: Color) {
    f.push_style(Style::new().with_fg(color));
    f.icon(icon, size);
    f.pop_style();
}

fn heading(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    space: f32,
) {
    f.row().items_center().gap(8.).show(|f| {
        if f.icon_action("marketplace_back", state.icons.chevron_left)
            .subtle()
            .size(32., 32.)
            .show()
            .hint(&state.hints, "Back to workspace (Esc)")
            .clicked
        {
            actions.push(UserAction::Discover(Action::Close));
        }
        f.text("Extensions")
            .size(if space < 390. { 19. } else { 25. })
            .weight(640.)
            .color(p.text)
            .flex(1.)
            .ellipsis()
            .show();
        let manage = if space < 335. {
            f.icon_action("manage_plugins", state.icons.settings)
                .size(32., 32.)
                .subtle()
                .show()
        } else {
            f.action("Manage")
                .icon(state.icons.settings)
                .height(32.)
                .show()
        };
        if manage
            .hint(&state.hints, "Manage desktop and server plugins")
            .clicked
        {
            actions.push(UserAction::TogglePluginsDrawer);
        }
    });
}

fn search(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
) -> bool {
    let modal = state.modal_open();
    let d = &mut state.discover;
    let (changed, submitted) = f.row().items_center().gap(6.).show_flat(|f| {
        let focus = !modal && std::mem::take(&mut d.focus_search);
        if focus {
            f.focus("discover_search");
        }
        let response = f
            .field("discover_search", &mut d.query)
            .leading(state.icons.search, 17.)
            .placeholder("Search extensions…")
            .style(field_style(p).with_bg(p.layer1))
            .height(40.)
            .flex(1.)
            .show();
        if focus {
            f.textedit_set_selection("discover_search", 0, d.query.as_str().len() as u32);
        }
        let clear = !d.query.as_str().is_empty()
            && f.icon_action("clear_search", state.icons.close)
                .subtle()
                .size(30., 30.)
                .show()
                .hint(&state.hints, "Clear search")
                .clicked;
        if clear {
            d.query.set("");
            d.focus_search = true;
        }
        let refresh = if d.error.is_some() && !d.modal() {
            f.action("Retry")
                .icon(state.icons.refresh)
                .height(34.)
                .disabled(d.busy)
                .show()
        } else {
            f.icon_action("refresh_catalog", state.icons.refresh)
                .subtle()
                .size(34., 34.)
                .disabled(d.busy)
                .show()
        };
        if refresh.hint(&state.hints, "Refresh catalog").clicked {
            actions.push(UserAction::Discover(Action::Refresh));
        }
        (clear || response.changed, response.submitted)
    });
    if changed {
        f.scroll_to("catalog", 0., 0.);
    }
    submitted
}

fn categories(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    width: f32,
) {
    let mut reset = false;
    f.wrap()
        .width(width)
        .gap(4.)
        .row_gap(4.)
        .items_center()
        .show(|f| {
            for filter in CATEGORIES {
                let label = category(filter);
                let selected = state.discover.filter == filter;
                let fill = p.bg_base.lerp(p.accent, if p.dark { 0.07 } else { 0.12 });
                let style = Style::new()
                    .with_padding(11.)
                    .with_corner_radius(9.)
                    .with_fg(if selected { p.accent } else { p.muted })
                    .with_bg(if selected { fill } else { Color::TRANSPARENT })
                    .with_bg_hover(if selected { fill } else { p.hover })
                    .with_bg_pressed(if selected { fill } else { p.pressed });
                if f.action(label)
                    .active(selected)
                    .style(style)
                    .height(31.)
                    .show()
                    .clicked
                    && !selected
                {
                    actions.push(UserAction::Discover(Action::Filter(filter)));
                    reset = true;
                }
            }
        });
    if reset {
        f.scroll_to("catalog", 0., 0.);
    }
}

fn section(f: &mut Frame<'_>, p: &Palette, label: &str, count: usize) {
    f.row().items_center().gap(9.).show(|f| {
        f.text(label)
            .size(text::H2)
            .weight(610.)
            .color(p.text)
            .ellipsis()
            .show();
        if count != 0 {
            f.text(&count.to_string())
                .size(text::UI)
                .color(p.faint)
                .show();
        }
    });
}

fn scenarios(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    space: f32,
) {
    let d = &state.discover;
    let scenes = d
        .items
        .iter()
        .filter(|item| item.filter == Filter::Scenarios)
        .collect::<Vec<_>>();
    if scenes.is_empty() || space < 710. {
        return;
    }
    section(f, p, "Get started", 0);
    f.grid(scenes.len() as u32)
        .gap(12.)
        .align(Align::Stretch)
        .show(|f| {
            for item in scenes {
                let count = d.scenario_tools(&item.id);
                let subtitle = format!(
                    "Agent + {count} {}",
                    if count == 1 { "tool" } else { "tools" }
                );
                let (row, ()) = f
                    .row()
                    .id_label(&item.id, &item.name)
                    .gap(12.)
                    .items_center()
                    .padding_xy(14., 16.)
                    .bg(p.layer1)
                    .corner_radii(14.)
                    .disabled(!(item.enabled || item.installed) || d.busy)
                    .style(
                        Style::new()
                            .with_bg_hover(p.layer2)
                            .with_bg_pressed(p.pressed),
                    )
                    .show(|f| {
                        badge(f, state, p, item, if space >= 860. { 50. } else { 40. });
                        f.column().flex(1.).cross(Align::Stretch).gap(4.).show(|f| {
                            f.text(&item.name)
                                .size(text::UI)
                                .weight(600.)
                                .color(p.text)
                                .ellipsis()
                                .show();
                            f.text(&subtitle)
                                .size(text::SMALL)
                                .color(p.muted)
                                .ellipsis()
                                .show();
                        });
                        glyph(f, state.icons.right, 14., p.icon_muted);
                    });
                if row.clicked {
                    actions.push(open_item(item));
                }
            }
        });
    f.spacer(1.);
}

pub(super) fn badge(f: &mut Frame<'_>, state: &AppState, p: &Palette, item: &Item, size: f32) {
    if !state.listing_images.paint(f, package_id(&item.id), size) {
        category_badge(f, state.icons, p, item.filter, size);
    }
}

pub(super) fn category_badge(
    f: &mut Frame<'_>,
    icons: IconSet,
    p: &Palette,
    filter: Filter,
    size: f32,
) {
    let (icon, tint) = match filter {
        Filter::Providers => (icons.model, p.accent),
        Filter::Tools => (icons.terminal, p.success),
        Filter::Agents | Filter::Scenarios => (icons.sparkles, p.warning),
        _ => (icons.branch, p.accent),
    };
    f.row()
        .width(size)
        .height(size)
        .items_center()
        .align(Align::Center)
        .corner_radii(size * 0.26)
        .bg(p.bg_base.lerp(tint, if p.dark { 0.065 } else { 0.13 }))
        .show(|f| glyph(f, icon, size * 0.52, tint));
}

pub(super) fn auth_method(item: &Item) -> &'static str {
    if item.oauth {
        "Browser sign-in"
    } else {
        "API key"
    }
}

fn listing(
    state: &AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    p: &Palette,
    item: &Item,
    space: f32,
) {
    let enabled = (item.enabled || item.installed) && !state.discover.busy;
    let label = match item.filter {
        Filter::Providers => "Provider",
        Filter::Tools => "Tool",
        Filter::Agents => "Agent",
        Filter::Scenarios => "Scenario",
        _ => "Workflow",
    };
    let provider = item.filter == Filter::Providers;
    let status = if item.status.is_empty() {
        &item.publisher
    } else {
        &item.status
    };
    let meta = if provider {
        let auth = auth_method(item);
        if state.discover.filter == Filter::Providers {
            format!("{auth}  ·  {status}")
        } else {
            format!("{label}  ·  {auth}  ·  {status}")
        }
    } else {
        format!("{label}  ·  {status}")
    };
    let url = url::Url::parse(&item.endpoint)
        .ok()
        .filter(url::Url::has_host);
    let summary = url.as_ref().map_or(item.description.as_str(), |u| {
        &u[url::Position::BeforeHost..url::Position::AfterPort]
    });
    let compact = space < 365.;
    let cta = if !item.enabled && item.installed {
        "Manage"
    } else if item.enabled && !state.supports_extension_install() {
        "Details"
    } else {
        &item.cta
    };
    let fill = p.bg_base.lerp(p.accent, if p.dark { 0.048 } else { 0.09 });
    let (row, button) = f
        .row()
        .id_label("listing", &item.name)
        .items_center()
        .gap(12.)
        .padding_xy(10., 13.)
        .corner_radii(12.)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .disabled(!enabled)
        .show(|f| {
            if space >= 290. {
                badge(f, state, p, item, if compact { 32. } else { 44. });
            }
            f.column().flex(1.).gap(3.).cross(Align::Stretch).show(|f| {
                f.text(&item.name)
                    .size(text::H3)
                    .weight(590.)
                    .color(p.text)
                    .ellipsis()
                    .show();
                f.text(summary)
                    .size(text::SMALL)
                    .color(p.muted)
                    .ellipsis()
                    .show();
                f.text(&meta)
                    .size(text::MICRO)
                    .color(p.faint)
                    .ellipsis()
                    .show();
            });
            f.action(cta)
                .id("review_extension")
                .height(31.)
                .disabled(!enabled)
                .style(
                    Style::new()
                        .with_padding(13.)
                        .with_corner_radius(16.)
                        .with_fg(p.accent)
                        .with_bg(fill)
                        .with_bg_hover(p.selection),
                )
                .show()
        });
    if (row.clicked || button.clicked) && enabled {
        actions.push(open_item(item));
    }
}

fn message(f: &mut Frame<'_>, p: &Palette, icon: IconId, content: &str) {
    f.column()
        .flex(1.)
        .align(Align::Center)
        .cross(Align::Center)
        .gap(12.)
        .show(|f| {
            glyph(f, icon, 32., p.icon_muted);
            f.text(content)
                .size(text::H3)
                .weight(550.)
                .color(p.muted)
                .show();
        });
}

fn empty(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, p: &Palette) {
    let d = &state.discover;
    let label = if d.filter == Filter::Installed && d.query.as_str().trim().is_empty() {
        "No installed extensions in this catalog"
    } else {
        "No matching extensions"
    };
    f.column()
        .cross(Align::Center)
        .gap(14.)
        .padding_xy(0., 26.)
        .show(|f| {
            glyph(f, state.icons.search, 28., p.icon_muted);
            f.text(label)
                .size(text::UI)
                .color(p.muted)
                .wrap(true)
                .show();
            if f.action("Show all extensions").height(34.).show().clicked {
                actions.push(UserAction::Discover(Action::Open(Filter::All)));
            }
        });
}

#[cfg(test)]
mod tests;
