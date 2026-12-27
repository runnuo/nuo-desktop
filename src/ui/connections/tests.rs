use super::*;
use crate::state::{
    BackendCmd, ConnectionState, PluginSummary,
    discover::{ConnectionList, Outcome, Reply, receive},
    reducer::apply_action,
    settings::ThemeMode,
};
use crate::ui::{build, tests::click_named};
use optics_app::ui::{A11yRole, Input, Ui, key};

fn page(kind: ActiveBackendKind) -> AppState {
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind,
            endpoint: "example".into(),
        },
        ..Default::default()
    };
    let commands = apply_action(&mut state, UserAction::Discover(Action::Connections));
    state.server_plugins.push(PluginSummary {
        kind: PluginKind::Provider,
        id: "sample".into(),
        name: "Example Provider".into(),
        admission: PluginAdmission::Trusted,
        version: None,
        runtime: "data".into(),
        description: None,
        keywords: vec![],
    });
    let account = |name: &str, provider: &str| ConnectionInfo {
        name: name.into(),
        provider: provider.into(),
        ready: name == "Work",
        oauth: name == "Travel",
        model: "fast".into(),
        models: vec!["fast".into()],
        ..Default::default()
    };
    let mut work = account("Work", "sample");
    work.models.push("reasoning".into());
    let list = ConnectionList {
        rows: vec![
            work,
            account("Travel", "test-provider"),
            account("Home", "sample"),
        ],
        default_id: "Work".into(),
        ..Default::default()
    };
    if kind == ActiveBackendKind::LocalDaemon {
        let [BackendCmd::Discover(request)] = commands.as_slice() else {
            panic!("Connections should request a list");
        };
        receive(
            &mut state,
            Reply {
                id: request.id,
                result: Ok(Outcome::Connections(list)),
            },
        );
    } else {
        assert!(commands.is_empty());
        // A stale response from a previous server must never appear in another run mode.
        state.discover.connections = Some(list);
    }
    state
}

fn render(ui: &mut Ui, state: &mut AppState, input: &Input) -> Vec<UserAction> {
    let actions = ui.frame(input, |f| build(state, f, input));
    let snapshot = ui.snapshot().unwrap();
    ui.activate(&snapshot).unwrap();
    assert_eq!(ui.stats().duplicate_count, 0);
    assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    actions
}

#[test]
fn account_rows_and_search_resolve_connection_names_even_for_a_shared_provider() {
    let mut ui = Ui::headless().unwrap();
    let mut state = page(ActiveBackendKind::LocalDaemon);
    let input = || Input::new((1118., 740.), 1. / 60.);
    let enter = || {
        let mut input = input();
        input.push_key(key::RETURN, true, false);
        input
    };
    assert!(render(&mut ui, &mut state, &input()).is_empty());
    assert_eq!(
        click_named(
            &mut ui,
            &mut state,
            "Add another Example Provider connection"
        ),
        [UserAction::Discover(Action::ChooseProvider(
            "sample".into()
        ))]
    );
    state.discover.focus_search = true;
    render(&mut ui, &mut state, &input());
    assert!(render(&mut ui, &mut state, input().set_text(" EXAMPLE ")).is_empty());
    assert!(render(&mut ui, &mut state, &enter()).is_empty());
    let nodes = ui.snapshot().unwrap().accessibility_nodes();
    let has = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
    assert!(has("Work") && has("Home") && !has("Travel"));
    assert_eq!(
        click_named(&mut ui, &mut state, "Home"),
        [UserAction::Discover(Action::Account("Home".into()))]
    );

    state.discover.connection_query.set("REASONING");
    state.discover.focus_search = true;
    render(&mut ui, &mut state, &input());
    assert_eq!(
        render(&mut ui, &mut state, &enter()),
        [UserAction::Discover(Action::Account("Work".into()))]
    );
    state.discover.connection_query.set("absent");
    assert!(render(&mut ui, &mut state, &enter()).is_empty());
    let nodes = ui.snapshot().unwrap().accessibility_nodes();
    assert!(
        nodes
            .iter()
            .any(|n| n.name.as_deref() == Some("No matching connections"))
    );
    assert!(click_named(&mut ui, &mut state, "Clear search").is_empty());
    assert!(state.discover.connection_query.as_str().is_empty());
    state.discover.busy = true;
    assert!(render(&mut ui, &mut state, &enter()).is_empty());
    assert!(click_named(&mut ui, &mut state, "Work").is_empty());
}

#[test]
fn connections_group_by_provider_and_keep_controls_visible_across_themes() {
    let mut ui = Ui::headless().unwrap();
    let mut state = page(ActiveBackendKind::LocalDaemon);
    let rows = &mut state.discover.connections.as_mut().unwrap().rows;
    rows[2].name = "Home".repeat(16);
    rows[2].model = "long-model-id".repeat(12);
    for (size, scale, theme) in [
        ((760., 520.), 1.5, ThemeMode::Light),
        ((1440., 900.), 1., ThemeMode::Dark),
    ] {
        state.text_scale = scale;
        state.theme_mode = theme;
        assert!(render(&mut ui, &mut state, &Input::new(size, 1. / 60.)).is_empty());
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let row = |name: &str| {
            let b = nodes
                .iter()
                .find(|n| n.role == A11yRole::Button && n.name.as_deref() == Some(name))
                .expect(name)
                .bounds;
            assert!(b.w > 0. && b.x >= 0. && b.x + b.w <= size.0, "{name} {b:?}");
            b
        };
        let add = row("Add connection");
        let work = row("Work");
        let home = row(&"Home".repeat(16));
        assert!(add.y + add.h <= work.y && work.y + work.h <= home.y);
        let travel = row("Travel");
        assert!(home.y + home.h <= travel.y && travel.y + travel.h <= size.1);
        for label in [
            "Example Provider",
            "2 connections",
            "Default",
            "Ready",
            "Needs API key",
            "Sign-in required",
            "fast",
        ] {
            assert!(
                nodes.iter().any(|n| n.name.as_deref() == Some(label)),
                "{label}"
            );
        }
    }
}

#[test]
fn empty_state_supports_installed_and_new_providers_and_refresh_retry() {
    let mut ui = Ui::headless().unwrap();
    let mut state = page(ActiveBackendKind::LocalDaemon);
    state.discover.connections = Some(ConnectionList::default());
    for (label, action) in [
        ("Example Provider", Action::ChooseProvider("sample".into())),
        ("Add connection", Action::AddConnection),
        ("Browse providers", Action::Open(Filter::Providers)),
        ("Refresh connections", Action::Refresh),
        ("Back to workspace", Action::Close),
    ] {
        assert_eq!(
            click_named(&mut ui, &mut state, label),
            [UserAction::Discover(action)]
        );
    }
    state.server_plugins.clear();
    assert_eq!(
        click_named(&mut ui, &mut state, "Browse providers"),
        [UserAction::Discover(Action::Open(Filter::Providers))]
    );
    state.discover.error = Some("Could not refresh.".into());
    assert_eq!(
        click_named(&mut ui, &mut state, "Retry"),
        [UserAction::Discover(Action::Refresh)]
    );
}

#[test]
fn other_run_modes_hide_stale_accounts_and_never_switch_implicitly() {
    for kind in [ActiveBackendKind::Local, ActiveBackendKind::Remote] {
        let mut ui = Ui::headless().unwrap();
        let mut state = page(kind);
        state.text_scale = 1.5;
        assert!(render(&mut ui, &mut state, &Input::new((760., 520.), 1. / 60.)).is_empty());
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let has = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
        assert!(!has("Work") && !has("Add connection"));
        assert_eq!(has("Browse providers"), kind == ActiveBackendKind::Local);
        assert_eq!(
            click_named(&mut ui, &mut state, "Run mode"),
            [UserAction::ToggleConnectionPanel]
        );
    }
}
