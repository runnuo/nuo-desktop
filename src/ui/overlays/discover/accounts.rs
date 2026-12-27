//! Named provider connections share the workbench's native review dialogs.
use super::{
    Action, Align, AppState, Filter, Frame, Hint, Step, Style, UserAction, back, badge, detail,
    field_style, flex_spacer, search, text, theme,
};
use crate::state::discover::{ConnectionInfo, Discover};
use crate::ui::marketplace::{auth_method, category_badge};

pub(super) fn providers(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let d = &state.discover;
    f.scroll_area("provider_choices").flex(1.).show(|f| {
        f.column().gap(6.).cross(Align::Stretch).show(|f| {
            if d.error.is_some() {
                return;
            }
            if d.provider_choices().next().is_none() {
                detail(f, "Install or approve a provider in Extensions to add a connection.");
                return;
            }
            detail(f, "Choose an installed provider. You can add several connections to the same provider.");
            for item in d.provider_choices() {
                f.push_id(&item.id);
                let (row, ()) = f.row()
                    .id_label("provider", &item.name)
                    .items_center().gap(12.).padding(10.)
                    .corner_radii(10.)
                    .style(Style::new().with_bg_hover(p.hover).with_bg_pressed(p.pressed))
                    .show(|f| {
                        badge(f, state, &p, item, 38.);
                        f.column().flex(1.).cross(Align::Stretch).gap(3.).show(|f| {
                            f.text(&item.name).size(text::UI).weight(600.).color(p.text).ellipsis().show();
                            detail(f, auth_method(item));
                        });
                        f.icon(state.icons.right, 15.);
                    });
                if row.clicked {
                    actions.push(UserAction::Discover(Action::ChooseProvider(item.id.clone())));
                }
                f.pop_id();
            }
        });
    });
    f.row().items_center().gap(8.).show(|f| {
        back(f, actions);
        flex_spacer(f);
        if d.error.is_some() && f.action("Retry").height(34.).show().clicked {
            actions.push(UserAction::Discover(Action::Refresh));
        }
        if f.action("Browse providers")
            .icon(state.icons.extensions)
            .height(34.)
            .show()
            .clicked
        {
            actions.push(UserAction::Discover(Action::Open(Filter::Providers)));
        }
    });
}

pub(super) fn name_field(d: &mut Discover, f: &mut Frame<'_>) -> bool {
    let p = theme::palette(f);
    if d.step == Step::Connect && (d.account().is_some() || d.signing_in) {
        f.text(&d.connection_name.as_str())
            .size(text::UI)
            .weight(600.)
            .color(p.text)
            .wrap(true)
            .show();
        return false;
    }
    f.text("Connection name")
        .size(text::UI)
        .weight(560.)
        .color(p.text)
        .show();
    let focus = std::mem::take(&mut d.focus_name);
    if focus {
        f.focus("connection_name");
    }
    let field = f
        .field("connection_name", &mut d.connection_name)
        .placeholder("Personal or Work")
        .style(field_style(&p))
        .height(38.)
        .show();
    if focus {
        f.textedit_set_selection(
            "connection_name",
            0,
            d.connection_name.as_str().len() as u32,
        );
    }
    if field.changed {
        d.error = None;
    }
    field.submitted
}

pub(super) fn confirm(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let d = &mut state.discover;
    let Some(row) = d.account() else { return };
    let name = row.name.clone();
    let delete = d.step == Step::Delete;
    let mut submit = false;
    f.scroll_area("confirm_account").flex(1.).show(|f| {
        f.column().cross(Align::Stretch).gap(8.).show(|f| {
            if delete {
                f.text(&name).weight(610.).size(text::H3).color(p.text).wrap(true).show();
                detail(f, "This removes the connection and its saved credentials from this server. Threads using it may need another connection. The provider stays installed.");
            } else {
                submit = name_field(d, f);
                detail(f, "The connection keeps its credentials and model settings.");
            }
        });
    });
    f.row().items_center().gap(8.).show(|f| {
        if f.action("Cancel").subtle().height(35.).show().clicked {
            actions.push(UserAction::Discover(Action::Back));
        }
        flex_spacer(f);
        if delete {
            if f.action("Delete connection")
                .icon(state.icons.trash)
                .style(Style::new().with_fg(p.danger))
                .height(35.)
                .show()
                .clicked
            {
                actions.push(UserAction::Discover(Action::ConfirmDelete));
            }
        } else {
            let value = d.connection_name.as_str();
            let enabled = !value.trim().is_empty() && value.trim() != name;
            let button = f
                .action("Rename")
                .primary()
                .height(35.)
                .disabled(!enabled)
                .show();
            if enabled && (submit || button.clicked) {
                actions.push(UserAction::Discover(Action::ConfirmRename));
            }
        }
    });
}

fn model_row(f: &mut Frame<'_>, state: &AppState, model: &str, selected: bool) -> bool {
    let p = theme::palette(f);
    f.row()
        .id_label(model, model)
        .items_center()
        .gap(10.)
        .padding_xy(12., 0.)
        .height(40.)
        .corner_radii(9.)
        .bg(if selected { p.selection } else { p.bg_base })
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.text(model)
                .size(text::UI)
                .color(p.text)
                .ellipsis()
                .flex(1.)
                .show();
            f.icon(
                if selected {
                    state.icons.check
                } else {
                    state.icons.right
                },
                15.,
            );
        })
        .0
        .hint(&state.hints, model)
        .clicked
}

fn heading(state: &AppState, f: &mut Frame<'_>, row: &ConnectionInfo) {
    let p = theme::palette(f);
    f.row().items_center().gap(10.).show(|f| {
        if !state.listing_images.paint(f, &row.provider, 34.) {
            category_badge(f, state.icons, &p, Filter::Providers, 34.);
        }
        f.column().flex(1.).cross(Align::Stretch).gap(2.).show(|f| {
            f.text(&row.name)
                .size(text::UI)
                .weight(620.)
                .color(p.text)
                .ellipsis()
                .show();
            f.text(&row.provider)
                .size(text::SMALL)
                .color(p.muted)
                .ellipsis()
                .show();
        });
        if state
            .discover
            .connections
            .as_ref()
            .is_some_and(|list| list.default_id == row.name)
        {
            f.text("Default").size(text::SMALL).color(p.accent).show();
        }
    });
}

pub(super) fn models(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let Some(row) = state.discover.account() else {
        return;
    };
    heading(state, f, row);
    detail(f, "Choose the default model for new threads.");
    search(state, f, actions, "Search models…");
    let d = &state.discover;
    let Some(row) = d.account() else { return };
    let query = d.model_query.as_str().trim().to_lowercase();
    f.scroll_area("provider_models").flex(1.).show(|f| {
        f.column().cross(Align::Stretch).gap(3.).show(|f| {
            if !row.ready {
                detail(f, "Set up credentials to use this connection.");
                return;
            }
            let mut found = false;
            for model in &row.models {
                if !model.to_lowercase().contains(&query) {
                    continue;
                }
                found = true;
                let selected = state
                    .plugin_model
                    .as_ref()
                    .is_some_and(|(name, m)| m == model && row.name == *name);
                if model_row(f, state, model, selected) {
                    actions.push(UserAction::Discover(Action::Model(model.clone())));
                }
            }
            if !found && d.error.is_none() {
                detail(
                    f,
                    if row.models.is_empty() {
                        "No models available. Refresh models or check your account."
                    } else {
                        "No matching models."
                    },
                );
            }
        });
    });
    f.row().items_center().gap(6.).show(|f| {
        back(f, actions);
        flex_spacer(f);
        if row.builtin {
            return;
        }
        if crate::ui::connections::icon_button(
            f,
            "Delete connection",
            state.icons.trash,
            &theme::palette(f),
            false,
        )
        .hint(&state.hints, "Delete connection")
        .clicked
        {
            actions.push(UserAction::Discover(Action::Delete));
        }
        if f.action("Rename").subtle().height(34.).show().clicked {
            actions.push(UserAction::Discover(Action::Rename));
        }
        let label = match (row.oauth, row.ready) {
            (false, true) if row.models.is_empty() => "Set API key",
            (true, true) => "Sign in again",
            (true, false) => "Sign in",
            (false, true) => "Change API key",
            (false, false) => "Add API key",
        };
        if f.action(label).height(34.).show().clicked {
            actions.push(UserAction::Discover(Action::EditKey));
        }
    });
}

pub(super) fn picker(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    search(state, f, actions, "Search connections or models…");
    let d = &state.discover;
    let query = d.model_query.as_str().trim().to_lowercase();
    f.scroll_area("connection_models").flex(1.).show(|f| {
        f.column().cross(Align::Stretch).gap(6.).show(|f| {
            let mut found = false;
            for row in d
                .connections
                .iter()
                .flat_map(|list| list.rows.iter())
                .filter(|row| row.ready)
            {
                let all = row.name.to_lowercase().contains(&query)
                    || row.provider.to_lowercase().contains(&query);
                let mut shown = false;
                f.push_id(&row.name);
                for model in &row.models {
                    if !all && !model.to_lowercase().contains(&query) {
                        continue;
                    }
                    if !shown {
                        heading(state, f, row);
                        shown = true;
                        found = true;
                    }
                    let selected = state
                        .plugin_model
                        .as_ref()
                        .is_some_and(|(name, m)| *name == row.name && m == model);
                    if model_row(f, state, model, selected) {
                        actions.push(UserAction::Discover(Action::Pick(
                            row.name.clone(),
                            model.clone(),
                        )));
                    }
                }
                f.pop_id();
            }
            if !found {
                detail(
                    f,
                    if query.is_empty() {
                        "No models available. Check your connections."
                    } else {
                        "No matching models."
                    },
                );
            }
        });
    });
    f.row().items_center().show(|f| {
        back(f, actions);
        flex_spacer(f);
        if f.action("Manage connections")
            .icon(state.icons.plug)
            .height(34.)
            .show()
            .clicked
        {
            actions.push(UserAction::Discover(Action::Connections));
        }
    });
}
