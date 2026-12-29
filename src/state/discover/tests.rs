use super::*;

#[test]
fn private_profile_only_restores_its_own_tabs_and_agent() {
    use crate::state::StartupMode;
    let saved = crate::platform::config::DesktopConfig {
        managed: true,
        open_tabs: vec!["private".into()],
        active_thread: Some("private".into()),
        default_role: Some("developer".into()),
        ..Default::default()
    };
    for mode in [StartupMode::Local, StartupMode::LocalDaemon] {
        let state = AppState::with_config(&mode, None, saved.clone());
        assert!(state.tabs.open.is_empty());
        assert!(state.choices.selected.role().is_none());
    }
    let state = AppState::with_config(&StartupMode::Managed, None, saved);
    assert_eq!(state.tabs.active_entry().unwrap().thread_id, "private");
    assert_eq!(state.choices.selected.role(), Some("developer"));
}

#[test]
fn submitting_before_provider_setup_preserves_the_new_thread_draft() {
    use crate::state::{ConnectionState, StartupMode, reducer::apply_action};
    let mut state = AppState::new(&StartupMode::Managed, None, vec![]);
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::LocalDaemon,
        endpoint: "private".into(),
    };
    state.home_draft.set("first message");
    let commands = apply_action(&mut state, UserAction::SubmitDraft);
    assert!(matches!(commands.as_slice(), [BackendCmd::Discover(_)]));
    assert_eq!(state.discover.step, DiscoverStep::Connections);
    assert_eq!(state.home_draft.as_str(), "first message");
    assert!(state.opening_draft.is_none());
}

#[test]
fn installing_updating_or_approving_a_provider_waits_for_explicit_connect() {
    use crate::state::ConnectionState;
    use DiscoverAction as A;
    for static_key in [true, false] {
        let catalog: Catalog = serde_json::from_value(serde_json::json!({
            "schema":3, "version":2, "expires":0, "target":"test", "entries":[{
                "id":"example", "kind":"provider", "name":"Example", "description":"Demo",
                "version":"1.0.0", "publisher":"Example", "endpoint":"https://example.org",
                "static_key":static_key, "permissions":[], "dependencies":[], "digest":"new", "files":[]
            }]
        })).unwrap();
        let current = Installed::trusted(&catalog.entries[0]);
        let pending = Installed {
            admission: PluginAdmission::Pending,
            ..current.clone()
        };
        let older = Installed {
            digest: Some("old".into()),
            version: "0.9.0".into(),
            ..current.clone()
        };
        for (before, change) in [
            (vec![], Change::Install),
            (vec![pending], Change::Approve),
            (vec![older], Change::Update),
        ] {
            let mut state = AppState {
                connection: ConnectionState::Ready {
                    kind: ActiveBackendKind::LocalDaemon,
                    endpoint: "private".into(),
                },
                plugin_model: Some(("other".into(), "existing".into())),
                ..AppState::default()
            };
            state.home_draft.set("Unsent");
            let model = state.plugin_model.clone();
            apply(&mut state, A::Open(DiscoverFilter::Providers));
            let id = state.discover.pending.unwrap();
            receive(
                &mut state,
                Reply {
                    id,
                    result: Ok(Outcome::Browse(catalog.clone(), before)),
                },
            );
            state.discover.query.set("exam");
            assert!(apply(&mut state, A::Review("example".into())).is_empty());
            assert_eq!(state.discover.plan[0].change(), Ok(change));
            let commands = apply(&mut state, A::ConfirmReview);
            assert!(
                matches!(&commands[..], [BackendCmd::Discover(req)] if matches!(req.op, Operation::Install(_,_)))
            );
            let id = state.discover.pending.unwrap();
            let commands = receive(
                &mut state,
                Reply {
                    id,
                    result: Ok(Outcome::Installed(vec![current.clone()])),
                },
            );
            assert_eq!(commands, [BackendCmd::RefreshPlugins]);
            let d = &state.discover;
            assert_eq!(d.step, DiscoverStep::Browse);
            assert_eq!(d.filter, DiscoverFilter::Providers);
            assert_eq!(d.query.as_str(), "exam");
            assert!(d.pending.is_none() && d.selected.is_none() && d.plan.is_empty());
            assert!(d.login.is_none() && d.key.as_str().is_empty() && !d.busy);
            assert!(d.items[0].installed && d.items[0].enabled);
            assert_eq!(d.items[0].cta, "Add connection");
            assert_eq!(state.plugin_model, model);
            assert_eq!(state.home_draft.as_str(), "Unsent");
            assert!(apply(&mut state, A::SignIn).is_empty());
            assert!(apply(&mut state, A::Connect).is_empty());

            let check = |commands: Vec<BackendCmd>| {
                assert!(
                    matches!(&commands[..], [BackendCmd::Discover(req)] if matches!(req.op,
                    Operation::Connections))
                );
            };
            check(apply(&mut state, A::Review("example".into())));
            let id = state.discover.pending.unwrap();
            receive(
                &mut state,
                Reply {
                    id,
                    result: Err("Check failed".into()),
                },
            );
            check(apply(&mut state, A::ConfirmReview));
            let id = state.discover.pending.unwrap();
            receive(
                &mut state,
                Reply {
                    id,
                    result: Ok(Outcome::Connections(ConnectionList::default())),
                },
            );
            assert_eq!(state.discover.step, DiscoverStep::Connect);
            assert_eq!(state.discover.selected.as_ref().unwrap().oauth, !static_key);
        }
    }
}

#[test]
fn updates_require_a_newer_version_and_cannot_override_revocations_or_distribution_members() {
    let entry: Entry = serde_json::from_value(serde_json::json!({
        "id":"example", "name":"Demo", "description":"Demo", "kind":"provider",
        "version":"1.0.0", "endpoint":"https://example.org", "static_key":true,
        "digest":"new", "permissions":[], "dependencies":[], "publisher":"Example", "files":[]
    }))
    .unwrap();
    let mut installed = Installed {
        kind: entry.kind,
        id: entry.id.clone(),
        version: "1.0.0-rc.1".into(),
        digest: Some("old".into()),
        admission: PluginAdmission::Trusted,
        member: false,
    };
    let change = |installed: &Installed| {
        Package {
            entry: entry.clone(),
            before: Some(installed.clone()),
        }
        .change()
    };
    assert_eq!(change(&installed), Ok(Change::Update));
    for version in ["1.0.0", "1.0.0+build", "1.0.1", "bad-version"] {
        installed.version = version.into();
        assert!(change(&installed).is_err());
    }
    installed.version = "0.9.0".into();
    installed.member = true;
    assert!(change(&installed).is_err());
    installed.member = false;
    installed.admission = PluginAdmission::Revoked;
    assert!(change(&installed).is_err());
    installed.version = entry.version.clone();
    installed.digest = Some(entry.digest.clone());
    assert!(change(&installed).is_err());
    installed.admission = PluginAdmission::Pending;
    assert_eq!(change(&installed), Ok(Change::Approve));
    installed.admission = PluginAdmission::Trusted;
    assert_eq!(change(&installed), Ok(Change::Keep));
}

#[test]
fn cancelled_login_discards_late_prompts_and_does_not_log_secrets() {
    let mut state = AppState::default();
    state.home_draft.set("preserve my draft");
    let id = Uuid::new_v4();
    state.discover.pending = Some(id);
    state.discover.busy = true;
    state.discover.step = DiscoverStep::Connect;
    state.discover.signing_in = true;
    let prompt = || LoginPrompt {
        url: "https://example.org/auth?state=secret".into(),
        code: "PRIVATE".into(),
    };
    let event = super::super::UiEvent::LoginPending {
        id,
        prompt: prompt(),
    };
    assert!(!format!("{event:?}").contains("secret"));
    assert!(!format!("{event:?}").contains("PRIVATE"));
    login_pending(&mut state.discover, Uuid::new_v4(), prompt());
    assert!(state.discover.login.is_none());
    login_pending(&mut state.discover, id, prompt());
    for action in [DiscoverAction::CopyLoginUrl, DiscoverAction::CopyLoginCode] {
        let cmd = apply(&mut state, action);
        assert!(!format!("{cmd:?}").contains("secret"));
        assert!(!format!("{cmd:?}").contains("PRIVATE"));
        assert!(matches!(cmd.as_slice(), [BackendCmd::CopyLogin(_)]));
    }
    assert_eq!(
        apply(&mut state, DiscoverAction::Close),
        [BackendCmd::CancelSignIn(id)]
    );
    login_pending(&mut state.discover, id, prompt());
    assert!(state.discover.login.is_none());
    receive(
        &mut state,
        Reply {
            id,
            result: Ok(Outcome::Connections(ConnectionList::default())),
        },
    );
    assert_eq!(state.discover.step, DiscoverStep::Closed);
    assert_eq!(state.home_draft.as_str(), "preserve my draft");
}

#[test]
fn local_switch_and_cancel_never_transfer_a_key_across_provider_forms() {
    let mut state = AppState::default();
    state.local_provider.key.set("first-value");
    let commands = apply(&mut state, DiscoverAction::Goat);
    assert!(state.local_provider.key.as_str().is_empty());
    assert_eq!(commands.len(), 1);
    let id = state.discover.pending.unwrap();
    receive(
        &mut state,
        Reply {
            id,
            result: Err("No bundle".into()),
        },
    );
    assert!(!state.discover.busy);
    state.discover.key.set("second-value");
    apply(&mut state, DiscoverAction::Close);
    assert!(state.discover.key.as_str().is_empty());
    assert!(
        !serde_json::to_string(&state.config_snapshot())
            .unwrap()
            .contains("-value")
    );
}

#[test]
fn workflow_install_has_one_revision_no_tool_approvals_and_opens_setup() {
    use crate::state::{ConnectionState, UiEvent, reducer::apply_event};
    use serde_json::json;
    {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "private".into(),
            },
            choices: crate::state::conversation::Choices {
                selected: crate::state::conversation::Target::Agent("developer".into()),
                ..Default::default()
            },
            ..AppState::default()
        };
        let catalog: Catalog = serde_json::from_value(json!({
            "schema":3, "version":2, "expires":0, "target":"test", "entries":[{
                "id":"sample", "kind":"workflow", "name":"Sample", "description":"Sample", "version":"1",
                "publisher":"Demo", "endpoint":"", "static_key":false, "permissions":[],
                "dependencies":[],
                "required_agents":["explore"], "digest":"reviewed", "files":[]
            }]
        }))
        .unwrap();
        let old = Installed {
            kind: catalog.entries[0].kind,
            id: "sample".into(),
            version: "1".into(),
            digest: Some("different".into()),
            admission: PluginAdmission::NotRequired,
            member: false,
        };
        assert!(
            Package::current(
                &catalog.entries[0],
                &[
                    old.clone(),
                    Installed {
                        digest: Some("reviewed".into()),
                        ..old.clone()
                    }
                ]
            )
            .is_some()
        );
        apply(&mut state, DiscoverAction::Open(DiscoverFilter::Workflows));
        let id = state.discover.pending.unwrap();
        receive(
            &mut state,
            Reply {
                id,
                result: Ok(Outcome::Browse(catalog.clone(), vec![old.clone()])),
            },
        );
        assert_eq!(state.discover.items[0].filter, DiscoverFilter::Workflows);
        apply(&mut state, DiscoverAction::Review("sample".into()));
        let review = &state.discover.review;
        assert_eq!(review.len(), 1);
        let requirements = review[0].permissions.join(" ");
        assert!(requirements.contains("explore"));
        let cmds = apply(&mut state, DiscoverAction::ConfirmReview);
        assert_eq!(
            state.discover.progress,
            Some(InstallProgress {
                phase: InstallPhase::Preparing,
                index: 0,
            })
        );
        let [BackendCmd::Discover(req)] = cmds.as_slice() else {
            panic!()
        };
        assert!(
            matches!(&req.op, Operation::Install(p,_) if p.len() == 1 && p[0].change() == Ok(Change::Install))
        );
        let cmds = receive(
            &mut state,
            Reply {
                id: req.id,
                result: Ok(Outcome::Installed(vec![Installed {
                    digest: Some("reviewed".into()),
                    ..old
                }])),
            },
        );
        assert_eq!(cmds, [BackendCmd::RefreshPlugins]);
        assert_eq!(state.discover.filter, DiscoverFilter::Workflows);
        assert!(state.discover.progress.is_none());
        assert_eq!(state.choices.selected.role(), Some("developer"));
        {
            assert_eq!(state.discover.page(), Some(DiscoverPage::Workflows));
            assert!(!state.show_plugins_drawer && !state.modal_open());
            assert_eq!(state.discover.workflow_query.as_str(), "sample");
            apply_event(&mut state, UiEvent::PluginInventoryLoaded(vec![]));
            apply(&mut state, DiscoverAction::Resume);
            let id = state.discover.pending.unwrap();
            let installed = Installed::trusted(&catalog.entries[0]);
            receive(
                &mut state,
                Reply {
                    id,
                    result: Ok(Outcome::Browse(catalog, vec![installed])),
                },
            );
            assert_eq!(state.discover.items[0].cta, "Configure");
            let commands = apply(&mut state, DiscoverAction::Review("sample".into()));
            assert_eq!(commands, [BackendCmd::RefreshPlugins]);
            assert_eq!(state.discover.page(), Some(DiscoverPage::Workflows));
            assert_eq!(state.discover.workflow_query.as_str(), "sample");
            assert!(!state.modal_open());
        }
    }
}

#[test]
fn workflow_navigation_retires_reads_and_keeps_the_thread_and_catalog_search() {
    use crate::state::{
        ConnectionState, ShellCommand,
        reducer::{apply_action, palette_commands},
    };
    use DiscoverAction as A;
    for kind in [
        ActiveBackendKind::Local,
        ActiveBackendKind::LocalDaemon,
        ActiveBackendKind::Remote,
    ] {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind,
                endpoint: "test".into(),
            },
            ..AppState::default()
        };
        let open = || UserAction::RunCommand(ShellCommand::OpenWorkflows);
        let supported = kind != ActiveBackendKind::Local;
        assert_eq!(
            palette_commands(&state).contains(&ShellCommand::OpenWorkflows),
            supported
        );
        if !supported {
            assert!(apply_action(&mut state, open()).is_empty());
            assert!(!state.discover.active());
            continue;
        }
        state.session.thread_id = Some("active".into());
        state.tabs.focus("active", Some("My thread"));
        state.composer_buf.set("Unsent follow-up");
        apply(&mut state, A::Resume);
        let id = state.discover.pending.unwrap();
        state.discover.query.set("provider");
        assert!(apply_action(&mut state, open()).is_empty());
        receive(
            &mut state,
            Reply {
                id,
                result: Err("obsolete".into()),
            },
        );
        assert!(state.discover.error.is_none() && !state.discover.busy);
        assert_eq!(state.discover.page(), Some(DiscoverPage::Workflows));
        state.discover.workflow_query.set("review");
        apply_action(&mut state, UserAction::CloseTopOverlay);
        assert!(state.discover.workflow_query.as_str().is_empty());
        assert_eq!(state.discover.query.as_str(), "provider");
        assert!(state.discover.active() && state.discover.focus_search);
        apply_action(&mut state, UserAction::CloseTopOverlay);
        assert!(!state.discover.active() && state.focus_draft);
        apply_action(&mut state, open());
        apply_action(&mut state, UserAction::RunCommand(ShellCommand::CloseTab));
        assert!(!state.discover.active());
        assert_eq!(state.tabs.active_entry().unwrap().thread_id, "active");
        assert_eq!(state.composer_buf.as_str(), "Unsent follow-up");
        apply_action(&mut state, open());
        apply_action(&mut state, UserAction::SelectThread("active".into()));
        assert!(!state.discover.active());
        assert_eq!(state.composer_buf.as_str(), "Unsent follow-up");
    }
}

#[test]
fn install_progress_is_scoped_to_the_current_request_and_cleared_on_error() {
    let mut state = AppState::default();
    let id = Uuid::new_v4();
    let first = InstallProgress {
        phase: InstallPhase::Preparing,
        index: 0,
    };
    let second = InstallProgress {
        phase: InstallPhase::Installing,
        index: 1,
    };
    let update = |id, step| Reply {
        id,
        result: Ok(Outcome::Progress(step)),
    };
    state.discover.busy = true;
    state.discover.pending = Some(id);
    state.discover.progress = Some(first);
    state.discover.review = vec![Default::default(), Default::default()];
    receive(&mut state, update(Uuid::new_v4(), second));
    receive(
        &mut state,
        update(id, InstallProgress { index: 2, ..second }),
    );
    assert_eq!(state.discover.progress, Some(first));
    receive(&mut state, update(id, second));
    assert_eq!(state.discover.progress, Some(second));
    assert!(state.discover.busy);
    assert_eq!(state.discover.pending, Some(id));
    receive(
        &mut state,
        Reply {
            id,
            result: Err("Download interrupted".into()),
        },
    );
    receive(&mut state, update(id, second));
    assert!(!state.discover.busy && state.discover.progress.is_none());
    assert_eq!(
        state.discover.error.as_deref(),
        Some("Download interrupted")
    );
}

#[test]
fn marketplace_navigation_preserves_the_thread_and_ignores_late_results() {
    use crate::state::{ShellCommand, reducer::apply_action};
    let mut state = AppState::default();
    state.session.thread_id = Some("active".into());
    state.tabs.focus("active", Some("My thread"));
    state.composer_buf.set("Unsent follow-up");
    let open = || UserAction::RunCommand(ShellCommand::OpenMarketplace);
    assert!(matches!(
        apply_action(&mut state, open()).as_slice(),
        [BackendCmd::Discover(_)]
    ));
    let id = state.discover.pending.unwrap();
    assert!(!state.modal_open());
    assert!(apply_action(&mut state, open()).is_empty());
    assert_eq!(state.discover.pending, Some(id));
    apply(&mut state, DiscoverAction::Filter(DiscoverFilter::Tools));
    state.discover.query.set("web");
    apply_action(&mut state, UserAction::RunCommand(ShellCommand::CloseTab));
    assert!(!state.discover.active());
    assert_eq!(state.tabs.active_entry().unwrap().thread_id, "active");
    assert_eq!(state.session.thread_id.as_deref(), Some("active"));
    assert_eq!(state.composer_buf.as_str(), "Unsent follow-up");
    apply_action(&mut state, open());
    assert_eq!(state.discover.filter, DiscoverFilter::Tools);
    assert_eq!(state.discover.query.as_str(), "web");
    let next = state.discover.pending;
    assert_ne!(next, Some(id));
    receive(
        &mut state,
        Reply {
            id,
            result: Err("superseded".into()),
        },
    );
    assert_eq!(state.discover.pending, next);
    assert!(state.discover.busy && state.discover.error.is_none());
    apply_action(&mut state, UserAction::SelectThread("active".into()));
    assert!(!state.discover.active());
    assert_eq!(state.composer_buf.as_str(), "Unsent follow-up");
}

#[test]
fn escape_dismisses_review_then_search_then_marketplace() {
    use crate::state::reducer::apply_action;
    let mut state = AppState::default();
    state.discover.step = DiscoverStep::Review;
    state.discover.query.set("GOAT");
    state.discover.key.set("temporary");
    state.discover.review.push(DiscoverItem::default());
    assert!(state.modal_open());
    apply_action(&mut state, UserAction::CreateThread);
    assert!(state.discover.modal());
    apply_action(&mut state, UserAction::CloseTopOverlay);
    assert!(!state.modal_open());
    assert_eq!(state.discover.step, DiscoverStep::Browse);
    assert!(state.discover.key.as_str().is_empty() && state.discover.review.is_empty());
    assert_eq!(state.discover.query.as_str(), "GOAT");
    apply_action(&mut state, UserAction::ToggleFind);
    assert!(state.discover.focus_search && !state.find.open);
    apply_action(&mut state, UserAction::TogglePluginsDrawer);
    apply_action(&mut state, UserAction::CloseTopOverlay);
    assert_eq!(state.discover.query.as_str(), "GOAT");
    apply_action(&mut state, UserAction::CloseTopOverlay);
    assert!(state.discover.query.as_str().is_empty());
    assert!(state.discover.active());
    apply_action(&mut state, UserAction::CloseTopOverlay);
    assert!(!state.discover.active());
    assert!(state.focus_draft);
}

#[test]
fn inventory_changes_and_interrupted_installs_recheck_the_catalog() {
    use crate::state::{UiEvent, reducer::apply_event};
    let mut state = AppState::default();
    let change = || UiEvent::PluginActionCompleted {
        summary: "Removed".into(),
        plugins: vec![],
    };
    assert_eq!(
        apply_event(&mut state, change()),
        [BackendCmd::RefreshPlugins]
    );
    state.discover.step = DiscoverStep::Review;
    state.discover.error = Some("Download interrupted".into());
    state.discover.filter = DiscoverFilter::Installed;
    let browse = apply(&mut state, DiscoverAction::Back);
    assert!(
        matches!(browse.as_slice(), [BackendCmd::Discover(req)] if req.op == Operation::Browse { refresh: false })
    );
    let previous = state.discover.pending;
    let commands = apply_event(&mut state, change());
    assert!(matches!(
        commands.as_slice(),
        [BackendCmd::RefreshPlugins, BackendCmd::Discover(_)]
    ));
    assert_ne!(previous, state.discover.pending);
    assert_eq!(state.discover.filter, DiscoverFilter::Installed);
}

#[test]
fn listing_artwork_follows_the_accepted_catalog_across_refreshes() {
    use crate::backend::catalog::artwork::Artwork;
    use crate::state::{UiEvent, reducer::apply_event};
    let mut state = AppState::default();
    let artwork = |digest: &str| {
        UiEvent::ListingArtwork(std::sync::Arc::new(Artwork {
            catalog_sha256: digest.into(),
            pixels: Default::default(),
        }))
    };
    let browse = |state: &mut AppState, digest: &str| {
        let mut catalog: Catalog = serde_json::from_value(serde_json::json!({
            "schema":3, "version":2, "expires":0, "target":"test", "entries":[]
        }))
        .unwrap();
        catalog.index_digest = digest.into();
        let id = Uuid::new_v4();
        state.discover.pending = Some(id);
        receive(
            state,
            Reply {
                id,
                result: Ok(Outcome::Browse(catalog, vec![])),
            },
        );
    };
    apply_event(&mut state, artwork("first"));
    assert!(state.discover.artwork.is_none());
    browse(&mut state, "first");
    apply_event(&mut state, artwork("first"));
    browse(&mut state, "first");
    assert!(state.discover.artwork.is_some());
    browse(&mut state, "second");
    apply_event(&mut state, artwork("first"));
    assert!(state.discover.artwork.is_none());
    apply_event(&mut state, artwork("second"));
    assert!(state.discover.artwork.is_some());
}
