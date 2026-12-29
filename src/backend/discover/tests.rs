use super::*;
use crate::platform::paths::TestDesktopPathsGuard;
use crate::state::{
    AppState, BackendCmd, ConnectionState, UserAction,
    discover::{DiscoverAction, DiscoverFilter, DiscoverStep},
    reducer::{apply_action, apply_event},
};
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[test]
fn endpoint_must_be_under_the_reviewed_root() {
    let base = "https://api.commandcode.ai/provider/v1";
    assert!(matches_endpoint(base, &format!("{base}/responses")));
    assert!(!matches_endpoint(base, &format!("{base}0/responses")));
    assert!(!matches_endpoint(
        "https://example.com",
        "https://example.com.evil/v1"
    ));
    assert!(!matches_endpoint(base, "https://other.example/v1"));
    for suffix in [
        "/../other",
        "/%2e%2e/other",
        "/v2?token=1",
        "#frag",
        "/%2Fother",
    ] {
        assert!(!matches_endpoint(base, &format!("{base}{suffix}")));
    }
    for wrong in [
        "https://api.commandcode.ai:444/provider/v1",
        "https://user@api.commandcode.ai/provider/v1",
        "http://api.commandcode.ai/provider/v1",
        "file:///provider/v1",
    ] {
        assert!(!matches_endpoint(base, wrong));
    }
}

#[tokio::test]
async fn remote_connections_cannot_install_or_request_provider_credentials() {
    let mut manager = BackendManager::new();
    manager.active_kind = Some(ActiveBackendKind::Remote);
    assert!(manager.install_reviewed(&[], None, None).await.is_err());
    assert!(manager.picker().await.is_err());
}

struct Harness {
    tx: UiSender,
    rx: tokio::sync::mpsc::Receiver<UiEvent>,
    wake: WakeFn,
    manager: BackendManager,
    state: AppState,
    progress: Vec<InstallProgress>,
    test_api: Option<Entry>,
}

impl Harness {
    async fn new(root: &std::path::Path) -> Self {
        let (tx, rx) = UiSender::channel(256);
        let mut manager = BackendManager::new();
        let wake: WakeFn = Arc::new(|| {});
        let mut state = AppState::default();
        let info = manager
            .connect(StartupMode::Local, Some(tx.clone()), wake.clone())
            .await
            .unwrap();
        state.workspace_path = root.into();
        state.connection = ConnectionState::Ready {
            kind: info.kind,
            endpoint: info.endpoint,
        };
        state.home_draft.set("Check the onboarding flow");
        Self {
            tx,
            rx,
            wake,
            manager,
            state,
            progress: vec![],
            test_api: None,
        }
    }

    async fn step(&mut self, action: DiscoverAction) {
        self.progress.clear();
        let mut pending = apply_action(&mut self.state, UserAction::Discover(action));
        while let Some(cmd) = pending.pop() {
            match cmd {
                BackendCmd::Discover(request) => {
                    assert!(!format!("{request:?}").contains("test-secret"));
                    let id = request.id;
                    self.manager.discover(*request, &self.tx, &self.wake).await;
                    while let Ok(mut event) = self.rx.try_recv() {
                        if let UiEvent::Discover(reply) = &mut event {
                            assert_eq!(reply.id, id);
                            match &mut reply.result {
                                Ok(Outcome::Progress(progress)) => self.progress.push(*progress),
                                // Keep the loopback fixture visible when Add or Edit reloads
                                // the catalog. Inventory and credential checks use the host.
                                Ok(Outcome::Browse(catalog, _)) => {
                                    if let Some(entry) = &self.test_api {
                                        catalog.entries.push(entry.clone());
                                    }
                                }
                                _ => {}
                            }
                        }
                        pending.extend(apply_event(&mut self.state, event));
                    }
                }
                BackendCmd::RefreshPlugins
                | BackendCmd::RefreshThreads
                | BackendCmd::SaveConfig(_) => {}
                other => panic!("unexpected action {other:?}"),
            }
        }
        assert!(!self.state.discover.busy);
    }

    async fn action(&mut self, action: DiscoverAction) {
        self.step(action).await;
        assert!(
            self.state.discover.error.is_none(),
            "{:?}",
            self.state.discover.error
        );
    }

    fn assert_accounts(&self, default: &str, expected: &[(&str, &[&str])]) {
        assert_eq!(self.state.discover.step, DiscoverStep::Connections);
        let list = self.state.discover.connections.as_ref().unwrap();
        assert_eq!(list.default_id, default);
        assert_eq!(list.rows.len(), expected.len());
        for &(name, models) in expected {
            let row = list.rows.iter().find(|row| row.name == name).unwrap();
            assert_eq!(row.provider, "test-api");
            assert!(row.ready && !row.oauth && !row.builtin);
            assert_eq!(row.models.len(), models.len());
            for &model in models {
                assert!(row.models.iter().any(|id| id == model));
            }
        }
    }
}

#[tokio::test]
#[ignore = "requires a matching built server and the pinned local catalog"]
async fn private_goat_onboarding_and_developer_scenario() {
    // Keep the profile and its native binaries on the bundle's filesystem.
    // This scenario must also work when the system temp volume is full.
    let dir = tempfile::tempdir_in(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))
        .unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    h.action(DiscoverAction::Goat).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Review);
    assert!(h.manager.companion.is_none());
    let goat = h.state.discover.review.first().unwrap();
    assert_eq!(goat.id, "commandcode-goat");
    assert!(
        goat.permissions
            .iter()
            .any(|p| p.contains("api.commandcode.ai"))
    );
    // Staging failure must not disconnect the original editor.
    let mut bad = catalog::load(false)
        .await
        .unwrap()
        .entries
        .into_iter()
        .find(|p| p.id == "commandcode-goat")
        .unwrap();
    bad.digest = "0".repeat(64);
    let op = Operation::Install(
        vec![Package {
            entry: bad,
            before: None,
        }],
        None,
    );
    assert!(h.manager.discover_op(op, &h.tx, &h.wake).await.is_err());
    assert!(h.manager.local.is_some() && h.manager.companion.is_none());
    assert!(!matches!(h.rx.try_recv(), Ok(UiEvent::ManagedStarted)));
    h.action(DiscoverAction::ConfirmReview).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Browse);
    assert!(h.state.managed);
    assert!(h.state.plugin_model.is_none());
    assert_eq!(h.state.home_draft.as_str(), "Check the onboarding flow");
    let goat = h
        .state
        .discover
        .items
        .iter()
        .find(|i| i.id == "commandcode-goat")
        .unwrap();
    assert!(goat.installed && goat.enabled);
    assert_eq!(goat.cta, "Add connection");
    let plugins = h.manager.query_plugin_inventory().await.unwrap();
    assert!(
        plugins
            .entries
            .iter()
            .any(|p| p.id == "commandcode-goat" && p.admission == PluginAdmission::Trusted)
    );
    assert!(
        h.manager
            .list_threads()
            .await
            .unwrap()
            .iter()
            .all(|t| t.message_count == 0)
    );
    h.action(DiscoverAction::Close).await;
    h.action(DiscoverAction::Open(DiscoverFilter::Installed))
        .await;
    h.action(DiscoverAction::Review("commandcode-goat".into()))
        .await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);
    h.action(DiscoverAction::Back).await;
    h.action(DiscoverAction::Review("scenario/developer".into()))
        .await;
    assert_eq!(h.state.discover.review.len(), 4);
    h.action(DiscoverAction::ConfirmReview).await;
    let expected: Vec<_> = [InstallPhase::Preparing, InstallPhase::Installing]
        .into_iter()
        .flat_map(|phase| (0..4).map(move |index| InstallProgress { phase, index }))
        .collect();
    assert_eq!(h.progress, expected);
    assert!(h.state.discover.progress.is_none());
    let plugins = h.manager.query_plugin_inventory().await.unwrap();
    for id in ["filesystem", "web", "shell", "developer"] {
        let p = plugins.entries.iter().find(|p| p.id == id).unwrap();
        assert!(matches!(
            p.admission,
            PluginAdmission::Trusted | PluginAdmission::NotRequired
        ));
    }
    assert_eq!(h.state.home_draft.as_str(), "Check the onboarding flow");
    assert_eq!(h.state.choices.selected.role(), Some("developer"));
    // A new thread must mount the new tools immediately, before any restart.
    let (mut socket, _) = h.manager.companion.as_ref().unwrap().open().await.unwrap();
    socket
        .send(Wire::Subscribe {
            request_id: 1,
            project: Some(dir.path().into()),
            target: ThreadTarget::New {
                options: Some(nuo_protocol::ThreadInitOptions {
                    role: Some("developer".into()),
                    ..Default::default()
                }),
            },
        })
        .await
        .unwrap();
    let tools = timeout(Duration::from_secs(10), async {
        loop {
            match socket.recv().await.unwrap() {
                WireFrame::Wire(Wire::Response {
                    thread_id,
                    response: AgentResponse::ThreadPhase(p),
                    ..
                }) if p.phase == ThreadPhase::Ready => {
                    socket
                        .send(Wire::Request {
                            thread_id,
                            request: AgentRequest::QueryThreadContext,
                        })
                        .await
                        .unwrap();
                }
                WireFrame::Wire(Wire::Response {
                    thread_id,
                    response: AgentResponse::ThreadContext(ctx),
                    ..
                }) => {
                    socket
                        .send(Wire::Request {
                            thread_id,
                            request: AgentRequest::EndThread,
                        })
                        .await
                        .unwrap();
                    break ctx.tools;
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    // The reviewed package owns the capability set, including memory access.
    let catalog = catalog::load(false).await.unwrap();
    let developer = catalog
        .entries
        .iter()
        .find(|p| p.id == "developer")
        .unwrap();
    let stage = catalog::stage(developer).await.unwrap();
    let manifest: nuo_protocol::AgentDefinitionManifest =
        toml::from_str(&std::fs::read_to_string(stage.path().join("agent.toml")).unwrap()).unwrap();
    assert_eq!(
        tools.iter().any(|t| t.enabled && t.name == "recall_memory"),
        manifest
            .capabilities
            .tools
            .iter()
            .any(|tool| tool == "recall_memory")
    );
    for tool in [
        "execute_command",
        "read",
        "write_file",
        "find_files",
        "search_text",
        "search_web",
    ] {
        assert!(
            tools.iter().any(|t| t.enabled && t.name == tool),
            "expected enabled {tool}, got {:?}",
            tools
                .iter()
                .map(|t| (&t.name, t.enabled))
                .collect::<Vec<_>>()
        );
    }
    h.manager.disconnect().await;
    h.manager
        .connect(StartupMode::Managed, Some(h.tx.clone()), h.wake.clone())
        .await
        .unwrap();
    let (mut picker, snapshot) = h.manager.picker().await.unwrap();
    picker.finish().await;
    assert!(
        snapshot
            .templates
            .iter()
            .any(|p| p.id == "commandcode-goat")
    );
    let inventory = h.manager.query_plugin_inventory().await.unwrap();
    let mut installed: Vec<_> = inventory.entries.iter().map(|p| p.id.as_str()).collect();
    installed.sort_unstable();
    assert_eq!(
        installed,
        [
            "commandcode-goat",
            "developer",
            "filesystem",
            "shell",
            "web"
        ]
    );
    h.manager.disconnect().await;
}

async fn mock_model(listener: TcpListener) {
    loop {
        let mut stream = BufReader::new(listener.accept().await.unwrap().0);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        let models = line.contains("/models ");
        let chat = line.contains("/chat/completions ");
        let mut streamed = false;
        let mut size = 0;
        let mut credential = None;
        loop {
            line.clear();
            assert!(stream.read_line(&mut line).await.unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            let lower = line.to_lowercase();
            if let Some(value) = lower.trim().strip_prefix("authorization: bearer ") {
                assert!(credential.replace(value.to_owned()).is_none());
            }
            if let Some(value) = lower.strip_prefix("content-length:") {
                size = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; size];
        stream.read_exact(&mut body).await.unwrap();
        if credential.as_deref() == Some("bad-test-secret") {
            assert!(models);
            stream
                .get_mut()
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            continue;
        }
        let (mime, content) = if models {
            let catalog = match credential.as_deref() {
                Some("personal-test-secret") => {
                    r#"{"object":"list","data":[{"id":"personal-model","object":"model"}]}"#
                }
                Some("work-test-secret") => {
                    r#"{"object":"list","data":[{"id":"work-model","object":"model"}]}"#
                }
                Some("updated-test-secret") => {
                    r#"{"object":"list","data":[{"id":"check-model","object":"model"},{"id":"second-model","object":"model"}]}"#
                }
                _ => panic!("expected a fixture credential"),
            };
            ("application/json", catalog)
        } else {
            assert!(chat);
            assert!(credential.as_deref() == Some("updated-test-secret"));
            let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
            streamed = data["stream"] == true;
            assert_eq!(data["model"], "second-model");
            assert!(
                data["messages"]
                    .to_string()
                    .contains("Check the onboarding flow")
            );
            if !streamed {
                (
                    "application/json",
                    r#"{"id":"title","object":"chat.completion","model":"second-model","choices":[{"index":0,"message":{"role":"assistant","content":"Onboarding"},"finish_reason":"stop"}]}"#,
                )
            } else {
                (
                    "text/event-stream",
                    r#"data: {"id":"chatcmpl-test","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"OK"}}]}

data: {"id":"chatcmpl-test","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]

"#,
                )
            }
        };
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",
            content.len()
        );
        stream.get_mut().write_all(reply.as_bytes()).await.unwrap();
        if streamed {
            break;
        }
    }
}

#[tokio::test]
#[ignore = "requires a matching built server and the pinned local catalog"]
async fn private_native_picker_authenticates_selects_and_chats() {
    use DiscoverAction as A;

    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let mock = tokio::spawn(mock_model(listener));
    h.manager
        .connect(StartupMode::Managed, Some(h.tx.clone()), h.wake.clone())
        .await
        .unwrap();
    let package = dir.path().join("test-api");
    std::fs::create_dir(&package).unwrap();
    std::fs::write(
        package.join("provider.toml"),
        format!(
            r#"
schema_version = 1
id = "test-api"
name = "Test API"
version = "0.0.1"
description = "Offline integration fixture"
root_url = "{endpoint}"
default_protocol = "openai-chat-completions"
[catalog]
source = "endpoint"
shape = "openai"
"#
        ),
    )
    .unwrap();
    h.manager
        .install_plugin(package.display().to_string())
        .await
        .unwrap();
    let plugins = h.manager.query_plugin_inventory().await.unwrap();
    let mut entry = catalog::load(false)
        .await
        .unwrap()
        .entries
        .into_iter()
        .find(|p| p.id == "commandcode-goat")
        .unwrap();
    entry.id = "test-api".into();
    entry.name = "Test API".into();
    entry.endpoint = endpoint;
    entry.digest = plugins.entries[0].digest.clone().unwrap();
    h.test_api = Some(entry);
    apply_event(&mut h.state, UiEvent::ManagedStarted);
    h.action(A::Open(DiscoverFilter::Providers)).await;
    h.action(A::Review("test-api".into())).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);
    h.state.discover.connection_name.set("Personal");
    h.state.discover.key.set("bad-test-secret");
    h.step(A::Connect).await;
    assert!(h.state.discover.error.is_some());
    assert!(h.state.discover.key.as_str().is_empty());
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);

    // The host persists a connection before discovery. Correct the credential
    // through its named row instead of adding a duplicate on retry.
    h.action(A::Back).await;
    h.action(A::Connections).await;
    h.action(A::Account("Personal".into())).await;
    h.action(A::EditKey).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);
    h.state.discover.key.set("personal-test-secret");
    h.action(A::Connect).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connections);
    h.action(A::PickModel).await;
    h.action(A::Pick("Personal".into(), "personal-model".into()))
        .await;
    assert_eq!(
        h.state.plugin_model,
        Some(("Personal".into(), "personal-model".into()))
    );
    h.action(A::Connections).await;
    let personal = ("Personal", &["personal-model"][..]);
    h.assert_accounts("Personal", &[personal]);

    h.action(A::AddConnection).await;
    h.action(A::ChooseProvider("test-api".into())).await;
    h.state.discover.connection_name.set("PERSONAL");
    h.state.discover.key.set("work-test-secret");
    h.step(A::Connect).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);
    assert!(h.state.discover.error.is_some());
    h.state.discover.connection_name.set("Work");
    h.state.discover.key.set("work-test-secret");
    h.action(A::Connect).await;
    h.assert_accounts("Personal", &[personal, ("Work", &["work-model"])]);

    h.action(A::Account("Work".into())).await;
    h.action(A::EditKey).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);
    assert!(h.state.discover.key.as_str().is_empty());
    h.state.discover.key.set("updated-test-secret");
    h.action(A::Connect).await;
    let updated = &["check-model", "second-model"][..];
    h.assert_accounts("Personal", &[personal, ("Work", updated)]);
    h.action(A::Account("Work".into())).await;
    h.action(A::Rename).await;
    h.state.discover.connection_name.set("Personal");
    h.step(A::ConfirmRename).await;
    assert!(h.state.discover.error.is_some());
    h.state.discover.connection_name.set("Studio");
    h.action(A::ConfirmRename).await;
    h.assert_accounts("Personal", &[personal, ("Studio", updated)]);

    h.action(A::Account("Studio".into())).await;
    h.action(A::Refresh).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Models);
    assert!(
        h.state
            .discover
            .account()
            .unwrap()
            .models
            .iter()
            .any(|id| id == "second-model")
    );
    assert!(h.state.discover.key.as_str().is_empty());
    assert!(
        !serde_json::to_string(&h.state.config_snapshot())
            .unwrap()
            .contains("test-secret")
    );
    h.action(A::Model("second-model".into())).await;
    let expected_route = Some(("Studio".to_owned(), "second-model".to_owned()));
    assert_eq!(h.state.plugin_model, expected_route);
    h.action(A::Connections).await;
    h.assert_accounts("Studio", &[personal, ("Studio", updated)]);
    h.action(A::Account("Personal".into())).await;
    h.action(A::Delete).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Delete);
    h.action(A::ConfirmDelete).await;
    h.assert_accounts("Studio", &[("Studio", updated)]);
    assert_eq!(h.state.home_draft.as_str(), "Check the onboarding flow");
    h.manager.disconnect().await;
    let (tx, mut rx) = UiSender::channel(256);
    h.manager
        .connect(StartupMode::Managed, Some(tx), h.wake.clone())
        .await
        .unwrap();
    let Outcome::Connections(stored) = h
        .manager
        .discover_op(Operation::Connections, &h.tx, &h.wake)
        .await
        .unwrap()
    else {
        panic!("missing connections after restarting the private host")
    };
    assert_eq!(stored.default_id, "Studio");
    assert_eq!(stored.rows.len(), 1);
    assert_eq!(stored.rows[0].name, "Studio");
    assert_eq!(stored.rows[0].model, "second-model");
    let mut state = AppState::new(&StartupMode::Managed, None, vec![]);
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::LocalDaemon,
        endpoint: String::new(),
    };
    state.workspace_path = dir.path().to_owned();
    state.home_draft.set("Check the onboarding flow");
    apply_event(&mut state, UiEvent::PluginConnections(stored));
    assert_eq!(state.plugin_model, expected_route);
    let Some(BackendCmd::CreateThread {
        project,
        role,
        draft_id,
    }) = apply_action(&mut state, UserAction::SubmitDraft).pop()
    else {
        panic!("start thread")
    };
    h.manager
        .create_thread(project, role, draft_id)
        .await
        .unwrap();
    timeout(Duration::from_secs(15), async {
        while let Some(event) = rx.recv().await {
            if let UiEvent::BackendError(e) = &event {
                panic!("{e}")
            }
            if let UiEvent::RoundEventReceived { event, .. } = &event {
                if let nuo_protocol::RoundEvent::Error(e) = event.as_ref() {
                    panic!("{e}")
                }
                if matches!(event.as_ref(), nuo_protocol::RoundEvent::RoundCompleted(_)) {
                    break;
                }
            }
            for cmd in apply_event(&mut state, event) {
                if let BackendCmd::SendPrompt { thread_id, text } = cmd {
                    h.manager.send_prompt(thread_id, text).await.unwrap();
                }
            }
        }
        mock.await.unwrap();
    })
    .await
    .unwrap();
    h.manager.disconnect().await;
}

#[tokio::test]
#[ignore = "requires a matching built server and the pinned local catalog"]
async fn every_bundled_provider_loads_its_declared_login_method() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    let catalog = catalog::load(false).await.unwrap();
    let providers: Vec<_> = catalog
        .entries
        .into_iter()
        .filter(|e| e.kind == catalog::CatalogKind::Provider)
        .collect();
    for entry in &providers {
        let pkg = Package {
            entry: entry.clone(),
            before: None,
        };
        h.manager
            .discover_op(Operation::Install(vec![pkg], None), &h.tx, &h.wake)
            .await
            .unwrap();
    }
    let (mut picker, snapshot) = h.manager.picker().await.unwrap();
    for entry in &providers {
        let outcome = Picker::validate_template(entry, &snapshot);
        assert!(outcome.is_ok(), "{}: {outcome:?}", entry.id);
    }
    picker.finish().await;
    assert!(snapshot.rows.is_empty());
    h.manager.disconnect().await;
}

#[tokio::test]
#[ignore = "requires a matching built server and the pinned local catalog"]
async fn cancelling_browser_sign_in_releases_the_private_callback_listener() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    h.action(DiscoverAction::Open(DiscoverFilter::Providers))
        .await;
    h.action(DiscoverAction::Review("antigravity".into())).await;
    h.action(DiscoverAction::ConfirmReview).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Browse);
    assert!(h.state.discover.login.is_none());
    h.action(DiscoverAction::Review("antigravity".into())).await;
    assert_eq!(h.state.discover.step, DiscoverStep::Connect);

    h.state.discover.connection_name.set("Browser");
    let cmd = apply_action(&mut h.state, UserAction::Discover(DiscoverAction::SignIn));
    let [BackendCmd::SignIn { id, entry, target }] = cmd.as_slice() else {
        panic!("expected a browser sign-in request");
    };
    assert_eq!(target.name, "Browser");
    assert!(!target.edit);
    h.manager
        .begin_login(
            *id,
            *entry.clone(),
            target.clone(),
            h.tx.clone(),
            h.wake.clone(),
        )
        .await
        .unwrap();
    let address = timeout(Duration::from_secs(10), async {
        loop {
            match h.rx.recv().await.unwrap() {
                UiEvent::LoginPending {
                    id: current,
                    prompt,
                } => {
                    assert_eq!(current, *id);
                    assert!(prompt.code.is_empty());
                    let address = callback_address(&prompt.url);
                    apply_event(
                        &mut h.state,
                        UiEvent::LoginPending {
                            id: current,
                            prompt,
                        },
                    );
                    break address;
                }
                UiEvent::Discover(reply) if reply.id == *id => {
                    panic!("sign-in ended before the callback")
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    assert!(TcpListener::bind(address).await.is_err());
    let cancel = apply_action(&mut h.state, UserAction::Discover(DiscoverAction::Close));
    assert_eq!(cancel, [BackendCmd::CancelSignIn(*id)]);
    h.manager.cancel_login(Some(*id)).await;
    assert!(h.state.discover.login.is_none());
    assert_callback_released(address).await;
    assert!(h.manager.login.is_none());
    let (mut picker, snapshot) = h.manager.picker().await.unwrap();
    assert!(snapshot.rows.is_empty());
    picker.finish().await;
    h.manager.disconnect().await;
}

fn callback_address(url: &str) -> (std::net::Ipv4Addr, u16) {
    // Inspect only the loopback redirect. Never open the provider URL.
    let link = url::Url::parse(url).unwrap();
    let callback = link
        .query_pairs()
        .find(|(k, _)| k == "redirect_uri")
        .unwrap()
        .1;
    let callback = url::Url::parse(&callback).unwrap();
    assert_eq!(callback.host_str(), Some("127.0.0.1"));
    assert_eq!(callback.path(), "/callback");
    (std::net::Ipv4Addr::LOCALHOST, callback.port().unwrap())
}

async fn assert_callback_released(address: (std::net::Ipv4Addr, u16)) {
    timeout(Duration::from_secs(3), async {
        while TcpListener::bind(address).await.is_err() {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("the callback listener was left open after ending provider setup");
}

#[tokio::test]
#[ignore = "requires a matching built server and the pinned local catalog"]
async fn ending_a_picker_without_a_cancel_request_releases_the_callback_listener() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    h.action(DiscoverAction::Open(DiscoverFilter::Providers))
        .await;
    h.action(DiscoverAction::Review("antigravity".into())).await;
    h.action(DiscoverAction::ConfirmReview).await;
    let (mut picker, _) = h.manager.picker().await.unwrap();
    picker
        .send(AgentRequest::AuthorizeOAuth {
            auth: ConnectionAuth::negotiated("antigravity"),
            method: nuo_protocol::LoginMethod::Browser,
        })
        .await
        .unwrap();
    let address = timeout(Duration::from_secs(10), async {
        loop {
            if let AgentResponse::ConnectStatus(ConnectStatus::Pending { url, .. }) =
                picker.next().await.unwrap()
            {
                break callback_address(&url);
            }
        }
    })
    .await
    .unwrap();
    assert!(TcpListener::bind(address).await.is_err());
    // EndThread may reach the registry before queued driver requests.
    picker.finish().await;
    assert_callback_released(address).await;
    h.manager.disconnect().await;
}

#[tokio::test]
#[ignore = "requires a pinned schema 3 candidate and the matching private server"]
async fn portable_skill_and_workflow_bundle_share_the_review_path() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let mut h = Harness::new(dir.path()).await;
    h.action(DiscoverAction::Open(DiscoverFilter::Skills)).await;
    h.action(DiscoverAction::Review("release-review".into()))
        .await;
    let plan = h.state.discover.preview.as_ref().unwrap();
    let skill = plan.items[0].skill.as_ref().unwrap();
    assert!(skill.instructions.contains("Review a release candidate"));
    assert!(skill.path.ends_with("skills/release-review"));
    let path = std::path::PathBuf::from(&skill.path);
    assert!(!path.exists());
    h.action(DiscoverAction::ConfirmReview).await;
    assert!(path.join("SKILL.md").is_file());
    h.action(DiscoverAction::Filter(DiscoverFilter::Bundles))
        .await;
    h.action(DiscoverAction::Review("scout-suite".into())).await;
    let plan = h.state.discover.preview.as_ref().unwrap();
    assert_eq!(plan.items.iter().filter(|p| p.id == "web").count(), 1);
    assert_eq!(plan.items.last().unwrap().id, "scout-suite");
    h.action(DiscoverAction::ConfirmReview).await;
    assert!(
        h.state
            .discover
            .items
            .iter()
            .any(|item| item.id == "scout-suite" && item.installed)
    );
    for id in ["scout-suite", "release-review"] {
        h.action(DiscoverAction::Review(id.into())).await;
        h.action(DiscoverAction::RemovePackage).await;
        assert!(h.state.discover.confirm_removal && path.exists());
        h.action(DiscoverAction::RemovePackage).await;
        assert!(
            h.state
                .discover
                .items
                .iter()
                .any(|item| item.id == id && !item.installed)
        );
    }
    assert!(!path.exists());
    assert!(
        h.state
            .discover
            .items
            .iter()
            .any(|item| item.id == "web" && item.installed)
    );
    h.manager.disconnect().await;
}
