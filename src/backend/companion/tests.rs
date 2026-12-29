use super::*;
use crate::platform::paths::TestDesktopPathsGuard;
use futures::{SinkExt, StreamExt};
use nuo_protocol::{
    AgentResponse, ThreadTarget,
    wire::{Wire, WireFrame},
};

#[test]
fn debug_host_matches_the_desktop_checkout() {
    for (desktop, server) in [
        ("workspace/nuo-desktop-local", "workspace/nuo-server-local"),
        ("main/nuo-desktop", "main/nuo-server"),
        ("nuo-desktop", "nuo-server"),
    ] {
        assert_eq!(server_checkout(Path::new(desktop)), Path::new(server));
    }
}

#[cfg(unix)]
#[test]
fn refuses_redirected_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(tmp.path());
    let other = tmp.path().join("unrelated");
    fs::create_dir(&other).unwrap();
    fs::create_dir(tmp.path().join("data")).unwrap();
    std::os::unix::fs::symlink(&other, tmp.path().join("data/runtime")).unwrap();
    assert!(profile().is_err());
    assert_eq!(other.read_dir().unwrap().count(), 0);
}

async fn subscribe(socket: Socket, target: ThreadTarget) -> String {
    let Socket::Native(mut io) = socket else {
        panic!("expected private owner IPC");
    };
    io.send(Wire::Subscribe {
        request_id: 1,
        target,
        project: None,
    })
    .await
    .unwrap();
    let mut subscribed = None;
    let mut snapshot = false;
    loop {
        match io.next().await.unwrap().unwrap() {
            WireFrame::Wire(Wire::Subscribed { thread_id, .. }) => subscribed = Some(thread_id),
            WireFrame::Wire(Wire::Response {
                thread_id,
                response,
                ..
            }) => {
                assert_eq!(subscribed.as_ref(), Some(&thread_id));
                match response {
                    AgentResponse::ThreadSnapshot(s) => {
                        assert!(s.messages.is_empty());
                        snapshot = true;
                    }
                    AgentResponse::ProviderPicker(picker) => {
                        assert!(snapshot && picker.rows.is_empty());
                        return thread_id;
                    }
                    _ => {}
                }
            }
            WireFrame::Wire(Wire::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
}

#[tokio::test]
#[ignore = "requires the matching nuo-server debug binary in the adjacent checkout"]
async fn private_runtime_owns_both_links_and_stops_with_the_window() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("long-profile-".repeat(10));
    let _guard = TestDesktopPathsGuard::install(&root);
    let (mut companion, main, hello) = Companion::start().await.unwrap();
    let runtime = companion.runtime.as_ref().unwrap();
    let identity = runtime.identity;
    let record = root.join("data/runtime/nuo-server/instance/server.json");
    let mut info = discovery::read_at(&record).unwrap();
    assert_eq!(info.pid, identity.pid);
    assert_eq!(info.port, 0);
    assert!(hello.phase.admits_work());
    assert!(Companion::start().await.is_err());
    info.port = 1;
    assert!(runtime.dial(info.clone()).await.is_err());
    info.port = 0;
    info.protocol += 1;
    assert!(runtime.dial(info).await.is_err());
    let (picker, other) = companion.open().await.unwrap();
    assert_eq!(hello.server_id, other.server_id);
    tokio::time::timeout(Duration::from_secs(10), async {
        let setup = subscribe(picker, ThreadTarget::Picker { options: None }).await;
        let chat = subscribe(main, ThreadTarget::New { options: None }).await;
        assert_ne!(setup, chat);
    })
    .await
    .unwrap();
    companion.shutdown().await;
    assert!(!process::process_is_alive(identity));
    assert!(!record.exists());
    assert!(companion.open().await.is_err());
    let (next, _socket, fresh) = Companion::start().await.unwrap();
    assert_ne!(fresh.server_id, hello.server_id);
    let pid = next.runtime.as_ref().unwrap().identity;
    drop(next);
    assert!(!process::process_is_alive(pid));
    assert!(!record.exists());
}

#[tokio::test]
#[ignore = "requires the matching nuo-server debug binary in the adjacent checkout"]
async fn group_draft_waits_for_real_server_membership() {
    use crate::backend::{BackendManager, bridge};
    use crate::state::{
        AppState, BackendCmd, PluginSummary, StartupMode, UiEvent, UserAction,
        reducer::{apply_action, apply_event},
    };
    use nuo_protocol::{RoomConfig, RoomMember};
    let tmp = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(tmp.path());
    let (home, _alias) = profile().unwrap();
    let server = home.join("nuo-server");
    fs::write(
        server.join("config/model_providers.toml"),
        r#"version = 1
[providers.fixture]
root_url = "http://127.0.0.1:1/v1"
default_protocol = "openai-chat-completions"
catalog = { source = "none" }
[[model_providers.fixture.inject]]
id = "mock"
"#,
    )
    .unwrap();
    fs::write(
        server.join("config/client.toml"),
        r#"[connection]
default_connection = "test"
default_model = "mock"
"#,
    )
    .unwrap();
    fs::write(
        server.join("state/connections.toml"),
        r#"[[connections]]
name = "test"
provider = "fixture"
"#,
    )
    .unwrap();
    fs::write(
        server.join("state/credentials.toml"),
        r#"[connections]
test = "unused"
"#,
    )
    .unwrap();
    let dir = server.join("config/roles/reviewer");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("agent.toml"),
        r#"schema_version = 5
id = "reviewer"
name = "Code Reviewer"
version = "0.1.0"
description = "Reviews edge cases"
workspace = "bound"
instructions = "Focus on failure modes."
[capabilities]
tools = ["read"]
[permissions]
confined = true
"#,
    )
    .unwrap();
    let (tx, mut rx) = bridge::UiSender::channel(256);
    let mut manager = BackendManager::new();
    let info = manager
        .connect(StartupMode::Managed, Some(tx), std::sync::Arc::new(|| {}))
        .await
        .unwrap();
    let mut state = AppState::new(&StartupMode::Managed, None, vec![]);
    apply_event(
        &mut state,
        UiEvent::Connected {
            kind: info.kind,
            endpoint: info.endpoint,
        },
    );
    state.plugin_model = Some(("fixture".into(), "mock".into()));
    state.workspace_path = tmp.path().to_owned();
    state.server_plugins =
        PluginSummary::from_inventory(&manager.query_plugin_inventory().await.unwrap());
    let mut room = RoomConfig::new(vec![
        RoomMember::new("developer", "Developer"),
        RoomMember::new("reviewer", "Reviewer"),
    ])
    .unwrap();
    room.name = Some("Design \"Review\"".into());
    apply_action(&mut state, UserAction::SaveGroup(room));
    assert_eq!(
        state.target_label(),
        "Design \"Review\"",
        "{:?}",
        state.server_plugins
    );
    state.home_draft.set("Check the design");
    let Some(BackendCmd::CreateThread {
        project,
        role,
        draft_id,
    }) = apply_action(&mut state, UserAction::SubmitDraft).pop()
    else {
        panic!("expected thread creation")
    };
    manager
        .create_thread(project, role, draft_id)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(event) = rx.recv().await {
            if let UiEvent::BackendError(e) = &event {
                panic!("{e}");
            }
            for cmd in apply_event(&mut state, event) {
                match cmd {
                    BackendCmd::SlashCommand { thread_id, text } => {
                        manager.slash_command(thread_id, text).unwrap()
                    }
                    BackendCmd::SendPrompt { text, .. } => {
                        assert_eq!(text, "Check the design");
                        assert_eq!(
                            state.session.room.as_ref().unwrap().members[1].id,
                            "reviewer"
                        );
                        return;
                    }
                    BackendCmd::UnsubscribeThread => panic!("group creation rejected"),
                    _ => {}
                }
            }
        }
        panic!("server disconnected");
    })
    .await
    .unwrap();
    manager.disconnect().await;
}
