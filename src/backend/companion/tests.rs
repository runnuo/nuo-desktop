use super::*;
use crate::platform::paths::TestDesktopPathsGuard;
use futures::{SinkExt, StreamExt};
use nuo_protocol::{
    AgentResponse, ThreadTarget,
    wire::{Wire, WireFrame},
};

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
