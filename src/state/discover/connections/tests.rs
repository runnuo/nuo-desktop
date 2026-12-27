use super::*;
use crate::backend::catalog::{Catalog, artwork::Artwork};
use crate::state::{
    ActiveBackendKind, ConnectionState, UiEvent, UserAction,
    discover::{Installed, Outcome, Reply, apply, receive},
    reducer::{apply_action, apply_event},
};

const LEGACY: &str = "desktop-commandcode-goat";

fn provider(static_key: bool) -> Outcome {
    let catalog: Catalog = serde_json::from_value(serde_json::json!({
        "schema":2, "version":3, "expires":0, "target":"test", "entries":[{
            "id":"commandcode-goat", "kind":"provider", "name":"Example", "description":"Demo",
            "version":"1.0.0", "publisher":"Example", "endpoint":"https://example.org",
            "static_key":static_key, "permissions":[], "dependencies":[], "digest":"new", "files":[]
        }]
    }))
    .unwrap();
    let installed = Installed::trusted(&catalog.entries[0]);
    Outcome::Browse(catalog, vec![installed])
}

fn reply(state: &mut AppState, result: Outcome) {
    let id = state.discover.pending.unwrap();
    assert!(
        receive(
            state,
            Reply {
                id,
                result: Ok(result)
            }
        )
        .is_empty()
    );
}

fn local() -> AppState {
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "private".into(),
        },
        managed: true,
        ..AppState::default()
    };
    state.home_draft.set("unsent");
    state
}

fn accounts() -> Outcome {
    Outcome::Connections(ConnectionList {
        rows: [LEGACY, "Example"]
            .into_iter()
            .map(|name| ConnectionInfo {
                name: name.into(),
                provider: "commandcode-goat".into(),
                model: "shared".into(),
                models: vec!["shared".into()],
                ready: true,
                ..Default::default()
            })
            .collect(),
        default_id: LEGACY.into(),
        ..Default::default()
    })
}

#[test]
fn adding_from_a_group_never_reuses_a_legacy_account_or_its_credentials() {
    let mut state = local();
    apply(&mut state, Action::Connections);
    reply(&mut state, accounts());
    for static_key in [true, false] {
        apply(
            &mut state,
            Action::ChooseProvider("commandcode-goat".into()),
        );
        reply(&mut state, provider(static_key));
        assert_eq!(state.discover.step, Step::Connect);
        assert_eq!(state.discover.connection_name.as_str(), "Example 2");
        assert!(state.discover.key.as_str().is_empty());
        state.discover.connection_name.set(" example ");
        state.discover.key.set("synthetic-credential");
        assert!(
            apply(
                &mut state,
                if static_key {
                    Action::Connect
                } else {
                    Action::SignIn
                }
            )
            .is_empty()
        );
        assert!(state.discover.error.is_some());
        apply(&mut state, Action::Back);
        assert!(state.discover.key.as_str().is_empty());
        assert_eq!(state.discover.step, Step::Connections);
        reply(&mut state, accounts());
    }
    apply(&mut state, Action::Account(LEGACY.into()));
    apply(&mut state, Action::EditKey);
    reply(&mut state, provider(true));
    state.discover.connection_name.set("Example");
    state.discover.key.set("synthetic-credential");
    let commands = apply(&mut state, Action::Connect);
    assert!(!format!("{commands:?}").contains("synthetic-credential"));
    let [BackendCmd::Discover(request)] = commands.as_slice() else {
        panic!()
    };
    assert!(
        matches!(&request.op,Operation::Provider {action:ProviderAction::Save{target, ..},..}
        if target.edit && target.name == LEGACY)
    );
    assert!(apply(&mut state, Action::Connect).is_empty());
    reply(&mut state, accounts());
    assert_eq!(state.home_draft.as_str(), "unsent");
    assert!(state.session.thread_id.is_none());
}

#[test]
fn same_model_on_two_connections_uses_the_selected_name_without_creating_a_thread() {
    let mut state = local();
    state.plugin_model = Some((LEGACY.into(), "shared".into()));
    apply_action(&mut state, UserAction::OpenModelPicker);
    reply(&mut state, accounts());
    assert_eq!(state.discover.step, Step::PickModel);
    assert!(apply(&mut state, Action::Pick("missing".into(), "shared".into())).is_empty());
    let cmds = apply(&mut state, Action::Pick("Example".into(), "shared".into()));
    let [BackendCmd::Discover(req)] = cmds.as_slice() else {
        panic!()
    };
    assert!(
        matches!(&req.op, Operation::Manage { name, action: ConnectionAction::Select(model), .. }
        if name == "Example" && model == "shared")
    );
    apply(&mut state, Action::Back);
    assert!(state.discover.busy);
    reply(
        &mut state,
        Outcome::Selected("Example".into(), "shared".into()),
    );
    assert_eq!(
        state.plugin_model,
        Some(("Example".into(), "shared".into()))
    );
    assert_eq!(state.home_draft.as_str(), "unsent");
    assert!(state.session.thread_id.is_none() && !state.discover.active());
}

#[test]
fn cancelled_visits_discard_late_inventory_and_artwork() {
    let mut state = local();
    apply(&mut state, Action::PickModel);
    let old = state.discover.pending.unwrap();
    apply(&mut state, Action::Back);
    assert!(!state.discover.active());
    apply(&mut state, Action::Connections);
    let current = state.discover.pending.unwrap();
    receive(
        &mut state,
        Reply {
            id: old,
            result: Ok(accounts()),
        },
    );
    let icons = |id| {
        UiEvent::ConnectionArtwork(
            id,
            std::sync::Arc::new(Artwork {
                catalog_sha256: "digest".into(),
                pixels: Default::default(),
            }),
        )
    };
    apply_event(&mut state, icons(old));
    assert!(state.discover.connections.is_none() && state.discover.artwork.is_none());
    reply(&mut state, accounts());
    apply_event(&mut state, icons(current));
    assert!(state.discover.artwork.is_some());
    apply(&mut state, Action::AddConnection);
    let visit = state.discover.pending.unwrap();
    apply(&mut state, Action::Back);
    receive(
        &mut state,
        Reply {
            id: visit,
            result: Ok(provider(true)),
        },
    );
    assert_eq!(state.discover.step, Step::Connections);
    assert!(state.discover.items.is_empty());
}

#[test]
fn changing_or_deleting_the_default_leaves_the_existing_thread_and_draft_alone() {
    let mut state = local();
    state.session.thread_id = Some("active".into());
    state.session.provider = LEGACY.into();
    state.session.model = "shared".into();
    state.composer_buf.set("do not send");
    apply(&mut state, Action::Connections);
    reply(&mut state, accounts());
    apply(&mut state, Action::Account(LEGACY.into()));
    apply(&mut state, Action::Delete);
    state.session.is_streaming = true;
    assert!(apply(&mut state, Action::ConfirmDelete).is_empty());
    assert_eq!(state.discover.step, Step::Delete);
    state.session.is_streaming = false;
    apply(&mut state, Action::ConfirmDelete);
    reply(&mut state, Outcome::Connections(ConnectionList::default()));
    assert!(state.plugin_model.is_none());
    assert_eq!(state.session.thread_id.as_deref(), Some("active"));
    assert_eq!(state.session.provider, LEGACY);
    assert_eq!(state.session.model, "shared");
    assert_eq!(state.composer_buf.as_str(), "do not send");
}
