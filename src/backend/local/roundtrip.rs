//! Exercise the first Standalone turn through a loopback Chat Completions endpoint.

use super::*;
use crate::backend::bridge::UiSender;
use crate::state::{
    ActiveBackendKind, AppState, BackendCmd, StartupMode, UserAction,
    reducer::{apply_action, apply_event},
};
use nuo_protocol::RoundEvent;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const PROMPT: &str = "Check my first draft";

async fn serve_one_turn(listener: TcpListener) {
    let mut stream = BufReader::new(listener.accept().await.unwrap().0);
    let mut line = String::new();
    let mut length = None;
    loop {
        line.clear();
        assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    let mut body = vec![0; length.unwrap()];
    stream.read_exact(&mut body).await.unwrap();
    let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(request["stream"], true);
    assert!(request["messages"].to_string().contains(PROMPT));
    let sse = r#"data: {"id":"chatcmpl-test","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"OK"}}]}

data: {"id":"chatcmpl-test","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]

"#;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
        sse.len()
    );
    stream.get_mut().write_all(reply.as_bytes()).await.unwrap();
}

#[tokio::test]
async fn standalone_drafts_create_one_titled_thread_on_first_send() {
    let tmp = tempfile::tempdir().unwrap();
    let _guard = crate::platform::paths::TestDesktopPathsGuard::install(tmp.path());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        listener.local_addr().unwrap()
    );
    let (tx, mut rx) = UiSender::channel(64);
    let mut local = LocalOrchestrator::start(
        DesktopThreadStore::open_default(),
        Some(tx),
        Arc::new(|| {}),
    )
    .await;
    local.provider = Arc::new(OpenAiChatCompletionsProvider::with_base_url(
        "test-key".into(),
        "gpt-5.4".into(),
        &url,
    ));
    local.provider_picker = build_provider_picker(&local.provider);
    local.refresh_provider_picker().await;
    let mut state = AppState::new(&StartupMode::Local, None, vec![]);
    state.workspace_path = tmp.path().to_owned();
    apply_event(
        &mut state,
        UiEvent::Connected {
            kind: ActiveBackendKind::Local,
            endpoint: local.endpoint_label(),
        },
    );
    while let Ok(event) = rx.try_recv() {
        apply_event(&mut state, event);
    }
    for _ in 0..3 {
        assert!(apply_action(&mut state, UserAction::CreateThread).is_empty());
    }
    state.home_draft.set(PROMPT);
    assert!(state.threads.is_empty() && local.store.list().is_empty());
    let commands = apply_action(&mut state, UserAction::SubmitDraft);
    let [
        BackendCmd::CreateThread {
            project,
            draft_id: Some(id),
            ..
        },
    ] = commands.as_slice()
    else {
        panic!("expected one tracked creation");
    };
    local
        .create_thread(project.clone(), None, Some(*id))
        .await
        .unwrap();
    let mut sends = Vec::new();
    while let Ok(event) = rx.try_recv() {
        for command in apply_event(&mut state, event) {
            if let BackendCmd::SendPrompt { thread_id, text } = command {
                sends.push((thread_id, text));
            }
        }
    }
    let [(id, text)] = sends.as_slice() else {
        panic!("expected one initial prompt")
    };
    assert_eq!(text, PROMPT);
    assert_eq!(state.threads.len(), 1);
    assert_eq!(state.threads[0].title, PROMPT);
    assert_eq!(state.threads[0].message_count, 1);
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(serve_one_turn(listener), async {
            local.send_prompt(id, text.clone()).await.unwrap();
            loop {
                let event = rx.recv().await.unwrap();
                if let UiEvent::RoundEventReceived {
                    thread_id,
                    event: round,
                } = &event
                {
                    assert_eq!(thread_id, id);
                    match round.as_ref() {
                        RoundEvent::Error(reason) => panic!("turn failed: {reason}"),
                        RoundEvent::RoundCompleted(_) => {
                            assert_eq!(
                                apply_event(&mut state, event),
                                [BackendCmd::RefreshThreads]
                            );
                            break;
                        }
                        _ => {}
                    }
                }
                apply_event(&mut state, event);
            }
        });
    })
    .await
    .expect("Standalone turn must complete");
    local.refresh_threads().await;
    while let Ok(event) = rx.try_recv() {
        apply_event(&mut state, event);
    }
    let rows = local.store.list();
    assert_eq!(rows.len(), 1);
    assert_eq!(state.threads, rows);
    assert_eq!(rows[0].title, PROMPT);
    assert_eq!(rows[0].message_count, 2);
    let transcript = local.store.load(id).unwrap().full_transcript().await;
    assert_eq!(transcript[0].content, PROMPT);
    assert_eq!(transcript[1].content, "OK");
    local.shutdown().await;
}
