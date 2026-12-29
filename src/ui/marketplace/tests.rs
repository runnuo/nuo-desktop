use super::{Action, AppState, Filter, Item, UserAction};
use crate::state::{
    ActiveBackendKind, ConnectionState, discover::DiscoverStep, reducer::apply_action,
    settings::ThemeMode,
};
use crate::ui::{build, tests::click_named};
use optics_app::ui::{A11yRole, Input, Ui, key};

fn catalog() -> AppState {
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "local".into(),
        },
        ..Default::default()
    };
    state.discover.step = DiscoverStep::Browse;
    state.discover.items = [
        (
            "commandcode-goat",
            "Command Code GOAT",
            Filter::Providers,
            false,
        ),
        ("web", "Web search", Filter::Tools, true),
        ("developer", "Software Developer", Filter::Agents, false),
    ]
    .into_iter()
    .map(|(id, name, filter, installed)| Item {
        id: id.into(),
        name: name.into(),
        filter,
        installed,
        enabled: true,
        cta: "Review".into(),
        ..Default::default()
    })
    .collect();
    state
}

fn frame(ui: &mut Ui, state: &mut AppState, input: &Input) -> Vec<UserAction> {
    let actions = ui.frame(input, |f| build(state, f, input));
    let snap = ui.snapshot().unwrap();
    ui.activate(&snap).unwrap();
    assert_eq!(ui.stats().duplicate_count, 0);
    assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    actions
}

fn navigate(ui: &mut Ui, state: &mut AppState, label: &str, expected: Action) {
    let actions = click_named(ui, state, label);
    assert_eq!(actions, [UserAction::Discover(expected)]);
    for action in actions {
        apply_action(state, action);
    }
}

#[test]
fn home_focuses_search_and_enter_only_reviews_a_unique_enabled_match() {
    let mut ui = Ui::headless().unwrap();
    let mut state = catalog();
    state.discover.step = DiscoverStep::Closed;
    state.home_draft.set("Unsent draft");
    navigate(&mut ui, &mut state, "Browse packages", Action::Resume);
    state.discover.busy = false;
    let mut show = |input: &Input| frame(&mut ui, &mut state, input);
    let input = || Input::new((1118., 740.), 1. / 60.);
    assert!(show(&input()).is_empty());
    assert!(show(input().set_text("de")).is_empty());
    assert!(show(input().push_key(key::RETURN, true, false)).is_empty());
    assert!(show(input().set_text("-GOAT ")).is_empty());
    assert_eq!(
        show(input().push_key(key::RETURN, true, false)),
        [UserAction::Discover(Action::Review(
            "commandcode-goat".into()
        ))]
    );
    state.discover.items[0].enabled = false;
    let mut enter = input();
    enter.push_key(key::RETURN, true, false);
    assert!(frame(&mut ui, &mut state, &enter).is_empty());
    assert_eq!(state.home_draft.as_str(), "Unsent draft");
}

#[test]
fn installed_excludes_available_agents_and_empty_search_can_reset_both_filters() {
    let mut ui = Ui::headless().unwrap();
    let mut state = catalog();
    navigate(
        &mut ui,
        &mut state,
        "Installed",
        Action::Filter(Filter::Installed),
    );
    let input = Input::new((1118., 740.), 1. / 60.);
    assert!(frame(&mut ui, &mut state, &input).is_empty());
    let nodes = ui.snapshot().unwrap().accessibility_nodes();
    let has = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
    assert!(has("Web search") && !has("Software Developer") && !has("Command Code GOAT"));

    state.discover.query.set("GOAT");
    navigate(
        &mut ui,
        &mut state,
        "Show all packages",
        Action::Open(Filter::All),
    );
    assert!(state.discover.query.as_str().is_empty());
    assert_eq!(state.discover.filter, Filter::All);
    assert_eq!(
        click_named(&mut ui, &mut state, "Software Developer"),
        [UserAction::Discover(Action::Review("developer".into()))]
    );
}

#[test]
fn catalog_controls_stay_accessible_as_cards_reflow() {
    let mut ui = Ui::headless().unwrap();
    let mut state = catalog();
    for (size, scale, mode) in [
        ((760., 520.), 1.5, ThemeMode::Light),
        ((1440., 900.), 1., ThemeMode::Dark),
    ] {
        state.text_scale = scale;
        state.theme_mode = mode;
        let input = Input::new(size, 1. / 60.);
        assert!(frame(&mut ui, &mut state, &input).is_empty());
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let button = |name| {
            let mut matches = nodes
                .iter()
                .filter(|n| n.role == A11yRole::Button && n.name.as_deref() == Some(name));
            let b = matches.next().expect(name).bounds;
            assert!(matches.next().is_none(), "duplicate {name}");
            assert!(b.w > 0. && b.x >= 0. && b.x + b.w <= size.0, "{name} {b:?}");
            b
        };
        for label in [
            "All",
            "Providers",
            "Tools",
            "Agents",
            "Workflows",
            "Skills",
            "Bundles",
            "Installed",
        ] {
            let b = button(label);
            assert!(b.h > 0. && b.y >= 0. && b.y + b.h <= size.1);
        }
        let first = button("Command Code GOAT");
        let second = button("Web search");
        if scale > 1. {
            assert!(first.y + first.h <= second.y);
        } else {
            assert!(first.x + first.w <= second.x);
            assert!(button("Software Developer").y >= first.y + first.h);
        }
    }
}

#[test]
fn installed_tool_opens_its_management_controls_and_returns_to_the_same_list() {
    use crate::state::PluginTab;
    let mut state = catalog();
    let mut ui = Ui::headless().unwrap();
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::LocalDaemon,
        endpoint: "ipc".into(),
    };
    state.discover.items[1].enabled = false;
    state.discover.filter = Filter::Installed;
    state.discover.query.set("search");
    navigate(
        &mut ui,
        &mut state,
        "Web search",
        Action::Manage("web".into()),
    );
    assert!(state.show_plugins_drawer);
    assert_eq!(state.plugin_tab, PluginTab::Server);
    assert_eq!(state.plugin_search_buf.as_str(), "web");
    apply_action(&mut state, UserAction::CloseTopOverlay);
    assert!(!state.show_plugins_drawer && state.discover.active());
    assert_eq!(state.discover.filter, Filter::Installed);
    assert_eq!(state.discover.query.as_str(), "search");
}

#[test]
fn provider_login_methods_and_host_search_work_without_artwork() {
    let mut state = catalog();
    let mut ui = Ui::headless().unwrap();
    state.discover.filter = Filter::Providers;
    let mut browser = state.discover.items[0].clone();
    browser.id = "other-provider".into();
    browser.name = "Example provider".into();
    browser.endpoint = "https://provider.example:8443/v1".into();
    browser.oauth = true;
    state.discover.items.push(browser);
    let input = Input::new((1200., 780.), 1. / 60.);
    assert!(frame(&mut ui, &mut state, &input).is_empty());
    let snapshot = ui.snapshot().unwrap();
    let labels = format!("{:?}", snapshot.accessibility_nodes());
    for label in ["API key", "Browser sign-in", "provider.example:8443"] {
        assert!(labels.contains(label), "{label}");
    }
    assert!(!labels.contains("/v1"));
    state.discover.query.set("PROVIDER.EXAMPLE");
    assert!(frame(&mut ui, &mut state, &input).is_empty());
    let labels = format!("{:?}", ui.snapshot().unwrap().accessibility_nodes());
    assert!(labels.contains("Example provider") && !labels.contains("Command Code GOAT"));
}
