//! Browse the active thread's capabilities. The server owns every mutation.

mod mcp;
mod skills;
#[cfg(test)]
mod tests;

use super::{dialog, field_style};
use crate::state::capabilities::{
    CapabilityAction as Action, CapabilityPanel, CapabilityTab as Tab,
};
use crate::state::{AppState, UserAction};
use crate::ui::{
    flex_spacer,
    layout::{metric, text},
    theme,
};
use optics_app::ui::patterns::DialogSize;
use optics_app::ui::{Color, Frame, Input, Style};
use std::borrow::Cow;

// An explicit upper bound lets Optics honor line breaks even in short text.
const WIDTH: f32 = 760.;

pub(super) fn modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let out = dialog(
        f,
        input,
        "capabilities",
        "Thread capabilities",
        DialogSize::new(WIDTH, 588.),
        state,
        |f, state| {
            let p = theme::palette(f);
            let idle = state.is_idle() && state.session.activity.is_none();
            let Some(panel) = &mut state.session.capabilities else {
                return;
            };
            let busy = !idle || panel.pending;
            let icons = state.icons;
            f.row().items_center().gap(4.).show(|f| {
                for (tab, icon, label) in [
                    (Tab::Skills, icons.book, "Skills"),
                    (Tab::Mcp, icons.plug, "MCP servers"),
                ] {
                    let active = panel.tab == tab;
                    if f.action(label)
                        .icon(icon)
                        .subtle()
                        .active(active)
                        .style(
                            Style::new()
                                .with_bg(if active { p.layer2 } else { Color::TRANSPARENT })
                                .with_fg(if active { p.text } else { p.muted }),
                        )
                        .height(36.)
                        .show()
                        .clicked
                        && !active
                    {
                        actions.push(UserAction::Capability(Action::Open(tab)));
                    }
                }
                flex_spacer(f);
                if f.action(if panel.pending {
                    "Loading…"
                } else {
                    "Refresh"
                })
                .id("refresh")
                .subtle()
                .icon(icons.refresh)
                .disabled(panel.pending)
                .show()
                .clicked
                {
                    actions.push(UserAction::Capability(Action::Refresh));
                }
            });
            f.row().items_center().gap(8.).show(|f| {
                if panel.selected.is_some()
                    && f.action("Back")
                        .icon(icons.chevron_left)
                        .subtle()
                        .show()
                        .clicked
                {
                    actions.push(UserAction::Capability(Action::Select(None)));
                }
                if panel.selected.is_none() || panel.tab == Tab::Mcp {
                    if std::mem::take(&mut panel.focus_search) {
                        f.focus("search");
                    }
                    f.field("search", &mut panel.query)
                        .leading(icons.search, 16.)
                        .placeholder(match panel.tab {
                            Tab::Skills => "Search skills, sources and tags…",
                            Tab::Mcp => "Search servers and tools…",
                        })
                        .style(field_style(&p))
                        .height(36.)
                        .flex(1.)
                        .show();
                    if !panel.query.as_str().is_empty() && f.action("Clear").subtle().show().clicked
                    {
                        panel.query.set("");
                        f.focus("search");
                    }
                }
            });
            let query = panel.query.as_str().trim().to_lowercase();
            let view = View {
                panel,
                busy,
                query: &query,
            };
            // Each tab and detail has an independent scroll position.
            f.push_id(match panel.tab {
                Tab::Skills => "skills",
                Tab::Mcp => "mcp",
            });
            let scroll_id = panel
                .selected
                .as_deref()
                .map(|name| format!("detail-{}", plain(name)));
            f.scroll_area(scroll_id.as_deref().unwrap_or("list"))
                .flex(1.)
                .show(|f| {
                    f.column()
                        .gap(10.)
                        .items_stretch()
                        .padding_xy(2., 4.)
                        .show(|f| {
                            if let Some(error) = &panel.error {
                                f.text(&plain(error))
                                    .size(text::UI)
                                    .color(p.danger)
                                    .wrap(true)
                                    .show();
                            }
                            match panel.tab {
                                Tab::Skills => skills::show(f, &view, actions),
                                Tab::Mcp => mcp::show(f, &view, actions),
                            }
                        });
                });
            f.pop_id();
            hint(
                f,
                if panel.read_only {
                    "Read-only connection. Use a local server connection for previews and changes."
                } else if !idle {
                    "Wait for this turn to finish before making changes."
                } else {
                    "Changes apply to this live session only."
                },
            );
        },
    );
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::CloseTopOverlay);
    }
}

struct View<'a> {
    panel: &'a CapabilityPanel,
    busy: bool,
    query: &'a str,
}

impl View<'_> {
    fn matches(&self, text: &str) -> bool {
        self.query.is_empty() || text.to_lowercase().contains(self.query)
    }

    fn empty(&self, f: &mut Frame<'_>, no_items: bool, message: &str) {
        if no_items && (self.panel.pending || self.panel.error.is_some()) {
            return;
        }
        hint(
            f,
            if no_items {
                message
            } else {
                "No matches. Try another search."
            },
        );
    }
}

// The native label API requires C strings. Keep the original wire values for actions.
fn plain(text: &str) -> Cow<'_, str> {
    if text.contains('\0') {
        Cow::Owned(text.replace('\0', "�"))
    } else {
        Cow::Borrowed(text)
    }
}

fn card(f: &mut Frame<'_>, id: &str, body: impl FnOnce(&mut Frame<'_>)) {
    let p = theme::palette(f);
    f.push_id(&plain(id));
    f.column()
        .items_stretch()
        .gap(8.)
        .padding(14.)
        .bg(p.bg_base)
        .corner_radii(metric::RADIUS_LG)
        .show(body);
    f.pop_id();
}

fn title(f: &mut Frame<'_>, value: &str) {
    let p = theme::palette(f);
    f.text(&plain(value))
        .size(text::H3)
        .weight(600.)
        .color(p.text)
        .max_width(WIDTH)
        .wrap(true)
        .show();
}

fn hint(f: &mut Frame<'_>, value: &str) {
    let p = theme::palette(f);
    f.text(&plain(value))
        .size(text::SMALL)
        .color(p.muted)
        .max_width(WIDTH)
        .wrap(true)
        .show();
}

fn details(f: &mut Frame<'_>, actions: &mut Vec<UserAction>, name: &str) {
    if f.action("Details")
        .subtle()
        .tooltip(&format!("View {}", plain(name)))
        .show()
        .clicked
    {
        actions.push(UserAction::Capability(Action::Select(Some(
            name.to_owned(),
        ))));
    }
}
