//! Discover extensions, review exact packages and connect a provider.

mod accounts;
mod review;

use super::{dialog, field_style};
use crate::state::discover::{
    DiscoverAction as Action, DiscoverFilter as Filter, DiscoverItem, DiscoverStep as Step,
    InstallPhase,
};
use crate::state::{AppState, UserAction};
use crate::ui::marketplace::badge;
use crate::ui::{flex_spacer, layout::text, theme};
use optics_app::ui::{Align, Frame, Input, Style, patterns::DialogSize};

pub(super) fn show(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let selected = state.discover.selected.as_ref();
    let oauth = selected.is_some_and(|item| item.oauth);
    let (title, loading) = match state.discover.step {
        Step::Closed | Step::Browse | Step::Connections | Step::Workflows => return,
        Step::ChooseProvider if state.discover.account().is_some() => {
            ("Update credentials", "Checking installed provider…")
        }
        Step::ChooseProvider => ("Add connection", "Checking installed providers…"),
        Step::PickModel => ("Choose a model", "Loading connections…"),
        Step::Rename => ("Rename connection", "Renaming connection…"),
        Step::Delete => ("Delete connection?", "Deleting connection…"),
        Step::Review if !state.supports_extension_install() => ("Package details", "Loading…"),
        Step::Review if state.discover.can_connect_provider() => {
            ("Add connection", "Checking connections…")
        }
        Step::Review => ("Review installation", "Preparing packages…"),
        Step::Connect if state.discover.account().is_some() => {
            ("Update credentials", "Saving credentials…")
        }
        Step::Connect => ("Add connection", "Saving connection…"),
        Step::Models => ("Connection details", "Updating models…"),
    };
    let scale = state.text_scale.max(1.);
    let (width, height) = match state.discover.step {
        Step::ChooseProvider => (
            520.,
            203. + 68. * state.discover.provider_choices().count().clamp(1, 5) as f32,
        ),
        Step::Rename | Step::Delete => (465., 239.),
        Step::PickModel => (600., 512.),
        Step::Connect if oauth => (504., 340.),
        Step::Connect => (504., 410.),
        Step::Review if selected.is_some_and(|item| item.filter == Filter::Workflows) => {
            (640., 536.)
        }
        Step::Review if let [item] = state.discover.review.as_slice() => {
            let rows = item.permissions.len().clamp(1, 6);
            let extra = if item.filter == Filter::Providers {
                0.
            } else {
                32.
            };
            let expanded = state.discover.expanded_package.is_some();
            let height = 324. + rows as f32 * 32. + extra + if expanded { 134. } else { 0. };
            (584., height)
        }
        Step::Models => (
            568.,
            264. + 43.
                * state
                    .discover
                    .account()
                    .map_or(0, |row| row.models.len())
                    .clamp(2, 8) as f32,
        ),
        _ => (660., 560.),
    };
    let width = (width * scale).min(input.display_size().0 - 32.);
    let height = height
        + 96. * (scale - 1.)
        + if state.discover.error.is_some() {
            48.
        } else {
            0.
        };
    let out = dialog(
        f,
        input,
        "discover",
        title,
        DialogSize::new(width, height),
        state,
        |f, state| {
            let p = theme::palette(f);
            let content = width - 32.;
            let d = &state.discover;
            if d.busy && !d.signing_in {
                f.column()
                    .align(Align::Center)
                    .items_center()
                    .flex(1.)
                    .gap(12.)
                    .show(|f| {
                        if let Some(progress) = d.progress
                            && let Some(item) = d.review.get(progress.index)
                        {
                            badge(f, state, &p, item, 52.);
                            let phase = match progress.phase {
                                InstallPhase::Preparing => "Preparing",
                                InstallPhase::Installing => "Installing",
                                InstallPhase::Verifying => "Verifying",
                            };
                            f.text(&format!(
                                "{phase} · {} of {}",
                                progress.index + 1,
                                d.review.len()
                            ))
                            .size(text::UI)
                            .color(p.muted)
                            .show();
                            f.text(&item.name)
                                .weight(580.)
                                .size(text::H3)
                                .color(p.text)
                                .max_width(content)
                                .ellipsis()
                                .show();
                            catalog_source(f, &d.source);
                        } else {
                            if let Some(item) = &d.selected {
                                badge(f, state, &p, item, 48.);
                            }
                            f.text(loading).size(text::UI).color(p.muted).show();
                        }
                    });
                return;
            }
            if let Some(error) = &d.error {
                f.text(error)
                    .size(text::UI)
                    .color(p.danger)
                    .wrap(true)
                    .max_width(content)
                    .show();
            }
            match d.step {
                Step::Browse | Step::Connections | Step::Workflows => {}
                Step::ChooseProvider => accounts::providers(state, f, actions),
                Step::PickModel => accounts::picker(state, f, actions),
                Step::Rename | Step::Delete => accounts::confirm(state, f, actions),
                Step::Review => review::show(state, f, actions, content),
                Step::Connect if oauth => sign_in(state, f, actions),
                Step::Connect => connect(state, f, actions, content),
                Step::Models => accounts::models(state, f, actions),
                Step::Closed => {}
            }
        },
    );
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::Discover(Action::Back));
    }
}

fn scope(state: &AppState) -> &'static str {
    if let Some(message) = state.extension_install_blocker() {
        message
    } else if state.managed {
        "Desktop’s private local server keeps its own thread history."
    } else if state.is_local() {
        "Installs on a private local server with separate threads. Your existing threads are preserved."
    } else {
        "Packages install on the connected local server."
    }
}

fn search(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    placeholder: &str,
) {
    let p = theme::palette(f);
    let d = &mut state.discover;
    f.row().gap(8.).items_center().show(|f| {
        if std::mem::take(&mut d.focus_search) {
            f.focus("model_search");
        }
        f.field("model_search", &mut d.model_query)
            .leading(state.icons.search, 16.)
            .placeholder(placeholder)
            .style(field_style(&p))
            .height(36.)
            .flex(1.)
            .show();
        if f.action(if d.error.is_some() {
            "Retry"
        } else {
            "Refresh"
        })
        .icon(state.icons.refresh)
        .subtle()
        .height(34.)
        .tooltip(if d.step == Step::Models {
            "Refresh models for all connections"
        } else {
            "Reload connections"
        })
        .show()
        .clicked
        {
            actions.push(UserAction::Discover(Action::Refresh));
        }
    });
}

fn catalog_source(f: &mut Frame<'_>, source: &str) {
    if !source.is_empty() {
        let p = theme::palette(f);
        f.text(source)
            .size(text::MICRO)
            .color(p.faint)
            .ellipsis()
            .show();
    }
}

fn detail(f: &mut Frame<'_>, message: &str) {
    let p = theme::palette(f);
    f.text(message)
        .color(p.muted)
        .size(text::SMALL)
        .wrap(true)
        .show();
}

fn back(f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    if f.action("Back").subtle().height(34.).show().clicked {
        actions.push(UserAction::Discover(Action::Back));
    }
}

fn review_label<'a>(selected: Option<&'a DiscoverItem>, packages: &[DiscoverItem]) -> &'a str {
    if selected.is_some_and(|s| s.filter == Filter::Skills) {
        return "Install skill";
    }
    if let Some(item) = selected.filter(|s| s.filter == Filter::Workflows && packages.len() <= 1) {
        return if item.status == "Installed" {
            &item.cta
        } else {
            "Install only"
        };
    }
    if packages.iter().any(|p| p.status.starts_with("Update to ")) {
        return "Update and approve";
    }
    if !packages.is_empty() && packages.iter().all(|p| p.status == "Installed") {
        match selected.map(|s| s.filter) {
            Some(Filter::Providers) => return "Add connection",
            Some(Filter::Agents | Filter::Scenarios) => return "Use agent",
            _ => {}
        }
    }
    "Install and approve"
}

fn connect(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, width: f32) {
    let p = theme::palette(f);
    let private = state.is_local() || state.managed;
    let mut submit = false;
    f.scroll_area("provider_details").flex(1.).show(|f| {
        f.column().items_stretch().gap(12.).show(|f| {
            let Some(item) = &state.discover.selected else { return; };
            review::provider_header(f, state, item, width - 12.);
            if accounts::name_field(&mut state.discover, f) {
                f.focus("extension_key");
            }
            f.text("API key").size(text::UI).weight(560.).color(p.text).show();
            submit = f.field("extension_key", &mut state.discover.key)
                .password(true)
                .placeholder("Enter your API key")
                .style(field_style(&p))
                .height(38.)
                .show()
                .submitted;
            detail(f, if private {
                "The local server saves this key in Desktop’s private profile and uses it to fetch models from the provider."
            } else {
                "The connected local server saves this key and uses it to fetch models from the provider."
            });
        });
    });
    let d = &state.discover;
    f.row().items_center().gap(8.).show(|f| {
        back(f, actions);
        flex_spacer(f);
        let ready = d.selected.is_some()
            && !d.key.as_str().trim().is_empty()
            && !d.connection_name.as_str().trim().is_empty();
        let button = f
            .action(if d.account().is_some() {
                "Save key"
            } else {
                "Save connection"
            })
            .disabled(!ready)
            .primary()
            .height(36.)
            .show();
        if ready && (button.clicked || submit) {
            actions.push(UserAction::Discover(Action::Connect));
        }
    });
}

fn sign_in(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let d = &state.discover;
    let Some(item) = d.selected.clone() else {
        return;
    };
    let p = theme::palette(f);
    // Only the host belongs in the rendered frame and accessibility tree.
    let login = d.login.as_ref().filter(|_| d.signing_in);
    let link = login
        .and_then(|prompt| url::Url::parse(&prompt.url).ok())
        .filter(|url| {
            url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
        });
    let host = link.as_ref().and_then(url::Url::host_str);
    let pending = login.is_some();
    let has_code = login.is_some_and(|prompt| !prompt.code.is_empty());
    f.scroll_area("account_sign_in").flex(1.).show(|f| {
        f.column().items_stretch().gap(10.).show(|f| {
            f.row().items_center().gap(10.).show(|f| {
                badge(f, state, &p, &item, 38.);
                f.text(&item.name).size(text::H2).weight(610.).color(p.text).flex(1.).wrap(true).show();
            });
            accounts::name_field(&mut state.discover, f);
            if !state.discover.signing_in {
                detail(f, "Select Sign in, then open the link in your browser.");
                let notice = if state.is_local() || state.managed {
                    "The local server saves your sign-in tokens in Desktop’s private profile."
                } else {
                    "The connected local server saves your sign-in tokens."
                };
                detail(f, notice);
            } else if let Some(host) = host {
                f.text(host)
                    .size(text::UI)
                    .weight(560.)
                    .color(p.accent)
                    .wrap(true)
                    .show();
                let instructions = if has_code {
                    "Open the link in your browser and paste the code when prompted. Keep both private."
                } else {
                    "Open the link in your browser to finish signing in. Keep the link private."
                };
                detail(f, instructions);
                detail(f, "Waiting for sign-in…");
            } else if pending {
                detail(f, "Invalid sign-in link. Cancel and try again.");
            } else {
                detail(f, "Preparing sign-in…");
            }
        });
    });
    f.row().items_center().gap(8.).show(|f| {
        if !state.discover.signing_in {
            back(f, actions);
            flex_spacer(f);
            if f.action("Sign in")
                .primary()
                .disabled(state.discover.connection_name.as_str().trim().is_empty())
                .height(36.)
                .show()
                .clicked
            {
                actions.push(UserAction::Discover(Action::SignIn));
            }
            return;
        }
        if f.action("Cancel").subtle().height(34.).show().clicked {
            actions.push(UserAction::Discover(Action::Back));
        }
        if host.is_some() {
            flex_spacer(f);
            if has_code && f.action("Copy code").height(36.).show().clicked {
                actions.push(UserAction::Discover(Action::CopyLoginCode));
            }
            if f.action("Copy link")
                .icon(state.icons.copy)
                .primary()
                .height(36.)
                .show()
                .clicked
            {
                actions.push(UserAction::Discover(Action::CopyLoginUrl));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ActiveBackendKind, ConnectionState};
    use crate::ui::{build, tests::click_named};
    use optics_app::ui::Ui;

    fn local() -> AppState {
        AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::Local,
                endpoint: "local".into(),
            },
            ..AppState::default()
        }
    }

    fn package(id: &str) -> DiscoverItem {
        DiscoverItem {
            installed: false,
            can_connect: false,
            id: id.into(),
            name: format!("Test {id}"),
            description: "A provider with a model catalog".into(),
            version: "1.0.2".into(),
            digest: "0123456789abcdef".repeat(4),
            publisher: "Example publisher".into(),
            endpoint: "https://provider.example/v1".into(),
            status: "Available".into(),
            cta: "Review".into(),
            files: vec![],
            exports: vec![],
            permissions: vec!["Connect to provider.example".into()],
            filter: Filter::Providers,
            enabled: true,
            oauth: false,
        }
    }

    fn mock_account(state: &mut AppState) {
        use crate::state::discover::{ConnectionInfo, ConnectionList};
        state.discover.connections = Some(ConnectionList {
            rows: vec![ConnectionInfo {
                name: "Personal".into(),
                provider: "demo".into(),
                ready: true,
                oauth: state
                    .discover
                    .selected
                    .as_ref()
                    .is_some_and(|item| item.oauth),
                ..Default::default()
            }],
            ..Default::default()
        });
        state.discover.show_account("Personal".into());
    }

    fn compact(ui: &mut Ui, state: &mut AppState) -> String {
        let input = Input::new((760., 520.), 1. / 60.);
        state.text_scale = 1.5;
        let actions = ui.frame(&input, |f| build(state, f, &input));
        assert!(actions.is_empty());
        let snap = ui.snapshot().unwrap();
        ui.activate(&snap).unwrap();
        assert_eq!(ui.stats().duplicate_count, 0);
        assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
        format!("{:?}", snap.accessibility_nodes())
    }

    #[test]
    fn permissions_are_visible_before_expanding_and_copying_the_package_digest() {
        use crate::state::{BackendCmd, reducer::apply_action};
        let mut state = local();
        let mut ui = Ui::headless().unwrap();
        let mut item = package("commandcode-goat");
        item.permissions = vec![
            "Network: provider.example".into(),
            "WASM: fetch_usage".into(),
            "Unrecognized permission from the catalog".into(),
        ];
        state.discover.step = Step::Review;
        state.discover.review = vec![item.clone()];
        state.discover.selected = Some(item.clone());
        let nodes = compact(&mut ui, &mut state);
        for label in [
            &item.endpoint[..],
            "Add your API key later",
            "Network access",
            "Check account usage",
            "WASM: fetch_usage",
            &item.permissions[2],
        ] {
            assert!(nodes.contains(label), "{label}");
        }
        assert!(!nodes.contains(&item.digest));
        state.text_scale = 1.;
        let actions = click_named(&mut ui, &mut state, "Package details");
        assert_eq!(actions, [UserAction::Discover(Action::ToggleDetails(0))]);
        assert!(apply_action(&mut state, actions[0].clone()).is_empty());
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains(&item.digest) && nodes.contains(&item.description));
        state.text_scale = 1.;
        let actions = click_named(&mut ui, &mut state, "Copy digest");
        assert_eq!(actions, [UserAction::Discover(Action::CopyDigest(0))]);
        assert_eq!(
            apply_action(&mut state, actions[0].clone()),
            [BackendCmd::CopyToClipboard(item.digest)]
        );
        assert_eq!(state.discover.step, Step::Review);
        apply_action(&mut state, UserAction::CloseTopOverlay);
        assert!(state.discover.expanded_package.is_none());
        assert!(apply_action(&mut state, UserAction::Discover(Action::CopyDigest(0))).is_empty());
    }

    #[test]
    fn installed_scenario_still_requires_approval_for_new_or_updated_dependencies() {
        let mut scenario = package("scenario/demo");
        scenario.filter = Filter::Scenarios;
        scenario.status = "Installed".into();
        let mut required = package("tool");
        required.filter = Filter::Tools;
        for (status, expected) in [
            ("Installed", "Use agent"),
            ("Update to 1.0.2", "Update and approve"),
            ("Approval required", "Install and approve"),
            ("", "Install and approve"),
        ] {
            required.status = status.into();
            assert_eq!(
                review_label(Some(&scenario), &[required.clone(), scenario.clone()]),
                expected
            );
        }
    }

    #[test]
    fn remote_and_busy_threads_can_review_but_cannot_approve_installations() {
        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.discover.step = Step::Review;
        state.discover.selected = Some(package("demo"));
        state.discover.review = vec![package("demo")];
        state.session.is_streaming = true;
        assert!(compact(&mut ui, &mut state).contains("Finish the current turn"));
        assert!(click_named(&mut ui, &mut state, "Install and approve").is_empty());
        state.session.is_streaming = false;
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Remote,
            endpoint: "remote".into(),
        };
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains("Package details") && nodes.contains("local Socket"));
        assert!(click_named(&mut ui, &mut state, "Install and approve").is_empty());
        state.discover.step = Step::Browse;
        state.discover.source = "Nuo Hub".into();
        state.discover.items = vec![package("demo")];
        assert!(compact(&mut ui, &mut state).contains("Browse only"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Details"),
            [UserAction::Discover(Action::Review("demo".into()))]
        );
    }

    #[test]
    fn workflow_review_offers_installation_without_approval() {
        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.discover.step = Step::Browse;
        let item = DiscoverItem {
            filter: Filter::Workflows,
            endpoint: String::new(),
            permissions: vec!["Configure in Workflows.".into()],
            ..package("scout")
        };
        state.discover.items = vec![item.clone()];
        state.discover.source = "Nuo Hub · Signed catalog · Revision 2".into();
        assert!(compact(&mut ui, &mut state).contains("Nuo Hub"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Workflows"),
            [UserAction::Discover(Action::Filter(Filter::Workflows))]
        );
        state.discover.step = Step::Review;
        state.discover.selected = Some(item.clone());
        state.discover.review = vec![item];
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains("Nuo Hub"));
        assert!(
            nodes.contains("Workflows stay inactive") && !nodes.contains("Install and approve")
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Install only"),
            [UserAction::Discover(Action::ConfirmReview)]
        );
    }

    #[test]
    fn scenario_shows_source_and_the_current_package_during_each_install_phase() {
        use crate::state::discover::InstallProgress;
        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.discover.step = Step::Review;
        state.discover.selected = Some(DiscoverItem {
            filter: Filter::Scenarios,
            ..package("scenario/developer")
        });
        state.discover.source = "Nuo Hub · Signed catalog · Revision 2".into();
        state.discover.review = vec![package("web"), package("developer")];
        assert!(compact(&mut ui, &mut state).contains("Nuo Hub"));
        state.discover.busy = true;
        for (phase, index, label, name) in [
            (InstallPhase::Preparing, 0, "Preparing · 1 of 2", "Test web"),
            (
                InstallPhase::Installing,
                1,
                "Installing · 2 of 2",
                "Test developer",
            ),
            (
                InstallPhase::Verifying,
                1,
                "Verifying · 2 of 2",
                "Test developer",
            ),
        ] {
            state.discover.progress = Some(InstallProgress { phase, index });
            let nodes = compact(&mut ui, &mut state);
            assert!(nodes.contains(label) && nodes.contains(name) && nodes.contains("Nuo Hub"));
            assert!(!nodes.contains("Install and approve"));
        }
    }

    #[test]
    fn standalone_entry_points_and_catalog_stop_at_review() {
        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.show_model_picker = true;
        assert!(compact(&mut ui, &mut state).contains("Browse providers"));
        for (label, action) in [
            ("Command Code GOAT", Action::Goat),
            ("Browse providers", Action::Open(Filter::Providers)),
        ] {
            assert_eq!(
                click_named(&mut ui, &mut state, label),
                [UserAction::Discover(action)]
            );
        }
        state.show_model_picker = false;
        state.show_plugins_drawer = true;
        assert_eq!(
            click_named(&mut ui, &mut state, "Browse marketplace"),
            [UserAction::Discover(Action::Resume)]
        );
        state.show_plugins_drawer = false;
        state.discover.step = Step::Browse;
        state.discover.filter = Filter::Providers;
        state.discover.items = vec![package("first"), package("second")];
        state.discover.query.set("SEC");
        let nodes = compact(&mut ui, &mut state);
        assert!(!nodes.contains("Test first") && nodes.contains("Test second"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Review"),
            [UserAction::Discover(Action::Review("second".into()))]
        );
        state.discover.step = Step::Review;
        state.discover.selected = Some(package("second"));
        state.discover.review = vec![package("second"), package("dependency")];
        let nodes = compact(&mut ui, &mut state);
        for text in [
            "Example publisher",
            "Connect to provider.example",
            "Test dependency",
            "Package details",
            "separate threads",
        ] {
            assert!(nodes.contains(text), "{text}");
        }
        assert_eq!(
            click_named(&mut ui, &mut state, "Install and approve"),
            [UserAction::Discover(Action::ConfirmReview)]
        );
    }

    #[test]
    fn account_login_requires_explicit_actions_and_keeps_the_link_and_code_private() {
        use crate::state::discover::LoginPrompt;

        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.discover.step = Step::Connect;
        state.discover.connection_name.set("Personal");
        state.discover.selected = Some(DiscoverItem {
            oauth: true,
            ..package("account")
        });
        let nodes = compact(&mut ui, &mut state);
        assert!(!nodes.contains("Enter your API key") && !nodes.contains("Copy link"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Sign in"),
            [UserAction::Discover(Action::SignIn)]
        );
        state.discover.busy = true;
        state.discover.signing_in = true;
        assert!(compact(&mut ui, &mut state).contains("Preparing sign-in"));
        state.discover.login = Some(LoginPrompt {
            url: "https://login.example/hidden-path?ticket=secret-query".into(),
            code: "secret-code".into(),
        });
        let nodes = compact(&mut ui, &mut state);
        let debug = format!("{:?}", state.discover.login);
        assert!(nodes.contains("login.example"));
        for private in ["hidden-path", "secret-query", "secret-code"] {
            assert!(!nodes.contains(private) && !debug.contains(private));
        }
        for (name, action) in [
            ("Copy link", Action::CopyLoginUrl),
            ("Copy code", Action::CopyLoginCode),
            ("Cancel", Action::Back),
        ] {
            assert_eq!(
                click_named(&mut ui, &mut state, name),
                [UserAction::Discover(action)]
            );
        }
        state.discover.login.as_mut().unwrap().code.clear();
        assert!(!compact(&mut ui, &mut state).contains("Copy code"));
        state.discover.login.as_mut().unwrap().url = "not a link".into();
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains("Invalid sign-in link") && !nodes.contains("Copy link"));
        state.discover.login = None;
        state.discover.signing_in = false;
        state.discover.busy = false;
        mock_account(&mut state);
        assert_eq!(
            click_named(&mut ui, &mut state, "Sign in again"),
            [UserAction::Discover(Action::EditKey)]
        );
    }

    #[test]
    fn key_is_masked_and_model_choice_is_explicit() {
        let mut ui = Ui::headless().unwrap();
        let mut state = local();
        state.discover.step = Step::Connect;
        state.discover.connection_name.set("Personal");
        state.discover.selected = Some(package("provider"));
        assert!(click_named(&mut ui, &mut state, "Save connection").is_empty());
        state.discover.key.set("synthetic-test-input");
        let nodes = compact(&mut ui, &mut state);
        assert!(!nodes.contains("synthetic-test-input"));
        assert!(nodes.contains("https://provider.example/v1"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Save connection"),
            [UserAction::Discover(Action::Connect)]
        );
        mock_account(&mut state);
        state.discover.connections.as_mut().unwrap().rows[0].models =
            vec!["example/alpha".into(), "example/beta".into()];
        state.discover.model_query.set("BET");
        let nodes = compact(&mut ui, &mut state);
        assert!(!nodes.contains("example/alpha") && nodes.contains("example/beta"));
        assert_eq!(
            click_named(&mut ui, &mut state, "example/beta"),
            [UserAction::Discover(Action::Model("example/beta".into()))]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Change API key"),
            [UserAction::Discover(Action::EditKey)]
        );
    }

    #[test]
    fn compact_account_actions_require_explicit_confirmation_and_keep_identical_models_distinct() {
        use crate::state::reducer::apply_action;
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "private".into(),
            },
            ..Default::default()
        };
        let mut ui = Ui::headless().unwrap();
        mock_account(&mut state);
        let list = state.discover.connections.as_mut().unwrap();
        list.rows[0].models = vec!["common-model".into()];
        let mut other = list.rows[0].clone();
        other.name = "Work".into();
        list.rows.push(other);
        state.discover.step = Step::PickModel;
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains("Personal") && nodes.contains("Work"));
        state.discover.model_query.set("work");
        assert_eq!(
            click_named(&mut ui, &mut state, "common-model"),
            [UserAction::Discover(Action::Pick(
                "Work".into(),
                "common-model".into()
            ))]
        );
        state.discover.show_account("Personal".into());
        compact(&mut ui, &mut state);
        let rename = click_named(&mut ui, &mut state, "Rename");
        assert_eq!(rename, [UserAction::Discover(Action::Rename)]);
        assert!(apply_action(&mut state, rename[0].clone()).is_empty());
        compact(&mut ui, &mut state);
        assert!(click_named(&mut ui, &mut state, "Rename").is_empty());
        state.discover.connection_name.set("Studio");
        assert_eq!(
            click_named(&mut ui, &mut state, "Rename"),
            [UserAction::Discover(Action::ConfirmRename)]
        );
        apply_action(&mut state, UserAction::CloseTopOverlay);
        assert_eq!(state.discover.step, Step::Models);
        let delete = click_named(&mut ui, &mut state, "Delete connection");
        assert_eq!(delete, [UserAction::Discover(Action::Delete)]);
        assert!(apply_action(&mut state, delete[0].clone()).is_empty());
        let nodes = compact(&mut ui, &mut state);
        assert!(nodes.contains("Personal") && nodes.contains("Delete connection?"));
        assert_eq!(
            click_named(&mut ui, &mut state, "Delete connection"),
            [UserAction::Discover(Action::ConfirmDelete)]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Cancel"),
            [UserAction::Discover(Action::Back)]
        );
    }
}
