//! A desktop connection owns one socket and one command queue. UI delivery
//! is ordered with respect to acknowledgements, snapshots and disconnect.
use super::*;
use futures::future::Either::{Left as Inbound, Right as Outbound};
use futures::{SinkExt, StreamExt};
use nuo_host::{discovery, websocket};
use nuo_protocol::wire::{
    Generations, NativeWireCodec, ServerHelloInfo, Wire, WireFrame, decode_wire_payload,
};
use std::{collections::HashMap, time::Duration};
use tokio::time::timeout;
use tokio_util::codec::Framed;

pub(super) const DEADLINE: Duration = Duration::from_secs(10);
type Reply = oneshot::Sender<Result<Option<String>, String>>;
pub(super) enum Command {
    Request {
        thread_id: Option<String>,
        request: AgentRequest,
    },
    Subscribe {
        target: ThreadTarget,
        draft_id: Option<uuid::Uuid>,
        project: Option<PathBuf>,
    },
    Unsubscribe,
    Control {
        request: ControlRequest,
        reply_tx: Reply,
    },
}

pub(super) enum Socket {
    Native(Framed<nuo_host::ipc::BoxIo, NativeWireCodec>),
    Ws(Box<netune::WsSession<netune::WsIo>>),
}

impl Socket {
    /// Only a native connection has owner IPC privileges. A discovered
    /// loopback WebSocket has the same permissions as an explicit WebSocket.
    pub(super) fn kind(&self) -> ActiveBackendKind {
        match self {
            Self::Native(_) => ActiveBackendKind::LocalDaemon,
            Self::Ws(_) => ActiveBackendKind::Remote,
        }
    }

    async fn ws(url: &str, token: Option<&str>) -> Result<Self, String> {
        let session = websocket::dial(url, token, Default::default()).await?;
        Ok(Self::Ws(Box::new(session)))
    }
    async fn local() -> Result<(String, Self), String> {
        let mut info = discovery::discover().await;
        if info.is_none() && discovery::wake(None).await {
            for _ in 0..50 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                info = discovery::discover().await;
                if info.is_some() {
                    break;
                }
            }
        }
        Self::dial_local(info.ok_or("nuo-server is not running")?).await
    }

    pub(super) async fn dial_local(info: discovery::Discovery) -> Result<(String, Self), String> {
        info.check_protocol()?;
        if let Some(endpoint) = info.local_endpoint
            && let Ok(io) = nuo_host::ipc::connect(&endpoint).await
        {
            return Ok((
                endpoint.to_string(),
                Self::Native(Framed::new(io, NativeWireCodec)),
            ));
        }
        if info.port == 0 {
            return Err("local IPC unavailable".into());
        }
        // The private discovery record carries the local listener's own
        // token. Never send a remote profile or NUO_TOKEN to a fallback port.
        let label = format!("ws://127.0.0.1:{}", info.port);
        let socket = Self::ws(&format!("{label}/"), info.token.as_deref()).await?;
        Ok((label, socket))
    }
    pub(super) async fn open(
        remote: Option<websocket::RemoteServer>,
    ) -> Result<(String, Self, ServerHelloInfo), String> {
        timeout(Duration::from_secs(20), async {
            let (endpoint, mut socket) = match remote {
                Some(server) => (
                    server.endpoint_display(),
                    Self::ws(&server.url(), Some(&server.token)).await?,
                ),
                None => Self::local().await?,
            };
            let hello = socket.handshake().await?;
            Ok((endpoint, socket, hello))
        })
        .await
        .map_err(|_| "desktop connection timed out")?
    }
    pub(super) async fn handshake(&mut self) -> Result<ServerHelloInfo, String> {
        self.send(Wire::hello(
            env!("CARGO_PKG_VERSION"),
            Default::default(),
            Some(MonitorAction {
                watch: true,
                include_idle: true,
            }),
        ))
        .await?;
        let frame = timeout(Duration::from_secs(5), self.recv())
            .await
            .map_err(|_| "Hello timed out")??;
        ServerHelloInfo::decode(frame).map_err(|e| format!("handshake failed: {e:?}"))
    }
    pub(super) async fn send(&mut self, frame: Wire) -> Result<(), String> {
        timeout(DEADLINE, async {
            match self {
                Self::Native(io) => io.send(frame).await.map_err(|e| e.to_string()),
                Self::Ws(ws) => ws
                    .send_text(serde_json::to_string(&frame).map_err(|e| e.to_string())?)
                    .await
                    .map_err(|e| e.to_string()),
            }
        })
        .await
        .map_err(|_| "Wire send timed out")?
    }
    pub(super) async fn recv(&mut self) -> Result<WireFrame, String> {
        const EOF: &str = "server closed connection unexpectedly";
        match self {
            Self::Native(io) => io.next().await.ok_or(EOF)?.map_err(|e| e.to_string()),
            Self::Ws(ws) => loop {
                match ws.next().await.map_err(|e| e.to_string())? {
                    Some(netune::WsMessage::Text(s)) => {
                        return Ok(decode_wire_payload(s.as_bytes()));
                    }
                    Some(netune::WsMessage::Binary(b)) => return Ok(decode_wire_payload(&b)),
                    Some(netune::WsMessage::Close(_)) | None => return Err(EOF.into()),
                    _ => continue,
                }
            },
        }
    }
    pub(super) async fn pump(
        mut self,
        mut commands: mpsc::Receiver<Command>,
        hello: ServerHelloInfo,
        events: Option<bridge::UiSender>,
        wake: WakeFn,
    ) {
        // Every UI delivery awaits capacity (`[INV-FLOW-01]`): a UI that is
        // behind parks this pump, which stops reading the socket, which is the
        // whole flow-control story. It never ends the link.
        let notify = async |message: String| {
            if let Some(tx) = &events {
                send_and_wake(tx, UiEvent::BackendError(message), &wake).await
            }
        };
        if let (Some(tx), Some(snapshot)) = (&events, hello.monitor) {
            forward_monitor_event(tx, MonitorEvent::Snapshot(snapshot), &wake).await
        }
        let mut pending = HashMap::<u64, Reply>::new();
        let mut generations = Generations::default();
        // The desktop owns a single view. Serialize switches through their
        // acknowledgements so even A -> B -> A retires the right route.
        let mut subscribing = None;
        // Correlate the local draft with this request only. No draft data goes on Wire.
        let mut opening_draft = None;
        let mut deadline = tokio::time::Instant::now();
        let mut id = 0u64;
        let mut phase = hello.phase;
        let reason = loop {
            let incoming = tokio::select! {
                _ = tokio::time::sleep_until(deadline), if subscribing.is_some() => break Some("thread subscription timed out".into()),
                command = commands.recv(), if subscribing.is_none() => Outbound(command),
                incoming = self.recv() => Inbound(incoming),
            };
            let incoming = match incoming {
                Inbound(frame) => frame,
                Outbound(command) => {
                    let Some(command) = command else { break None };
                    id += 1;
                    let frame = match command {
                        Command::Request { thread_id, request } => {
                            let Some(thread_id) = thread_id.or_else(|| generations.sole_thread())
                            else {
                                notify("Select a thread before sending a request".into()).await;
                                continue;
                            };
                            Wire::Request { thread_id, request }
                        }
                        Command::Subscribe {
                            target,
                            project,
                            draft_id,
                        } => {
                            if let Some(thread_id) = generations.sole_thread() {
                                generations.retire(&thread_id);
                                if let Err(err) = self.send(Wire::Unsubscribe { thread_id }).await {
                                    break Some(err);
                                }
                            }
                            subscribing = Some(id);
                            opening_draft = draft_id;
                            deadline = tokio::time::Instant::now() + DEADLINE;
                            Wire::Subscribe {
                                request_id: id,
                                target,
                                project,
                            }
                        }
                        Command::Unsubscribe => {
                            let Some(thread_id) = generations.sole_thread() else {
                                continue;
                            };
                            generations.retire(&thread_id);
                            Wire::Unsubscribe { thread_id }
                        }
                        Command::Control { request, reply_tx } => {
                            pending.retain(|_, tx| !tx.is_closed());
                            if reply_tx.is_closed() {
                                continue;
                            }
                            pending.insert(id, reply_tx);
                            Wire::Control {
                                request_id: id,
                                request,
                            }
                        }
                    };
                    if let Err(err) = self.send(frame).await {
                        break Some(err);
                    }
                    continue;
                }
            };
            let wire = match incoming {
                Ok(WireFrame::Wire(w)) => w,
                Ok(WireFrame::Undecodable { envelope, .. }) => {
                    notify(format!("Unknown server frame {envelope:?}")).await;
                    continue;
                }
                Err(err) => break Some(err),
            };
            match wire {
                Wire::ControlReply {
                    request_id,
                    ok,
                    error,
                    payload,
                    code,
                    ..
                } => {
                    if let Some(tx) = pending.remove(&request_id) {
                        let _ = tx.send(if ok {
                            Ok(payload)
                        } else {
                            Err(format!(
                                "{}: {}",
                                code.as_deref().unwrap_or("control"),
                                error.as_deref().unwrap_or("request refused")
                            ))
                        });
                    }
                }
                Wire::Error {
                    request_id,
                    message,
                    code,
                } => {
                    let error = code.map_or_else(|| message.clone(), |c| format!("{c}: {message}"));
                    if request_id.is_some() && request_id == subscribing {
                        subscribing = None;
                        if let Some(tx) = &events {
                            tx.subscription_failed(opening_draft.take(), error, &wake)
                                .await;
                        }
                    } else if let Some(tx) = request_id.and_then(|id| pending.remove(&id)) {
                        let _ = tx.send(Err(error));
                    } else {
                        notify(error).await
                    }
                }
                Wire::Monitor { event } => {
                    if let MonitorEvent::ServerPhaseChanged(next) = &event {
                        phase = next.clone()
                    }
                    if let Some(tx) = &events {
                        forward_monitor_event(tx, event, &wake).await
                    }
                }
                Wire::Subscribed {
                    request_id,
                    thread_id,
                    generation,
                    phase: _,
                } if subscribing == Some(request_id)
                    && generations.accept(&thread_id, generation) =>
                {
                    subscribing = None;
                    if let Some(tx) = &events {
                        send_and_wake(
                            tx,
                            UiEvent::ThreadSubscribed {
                                thread_id,
                                draft_id: opening_draft.take(),
                            },
                            &wake,
                        )
                        .await
                    }
                }
                Wire::Response {
                    thread_id,
                    response,
                    generation,
                } if generations.accept_response(&thread_id, generation, &response) => {
                    if matches!(response, AgentResponse::Exit) {
                        generations.retire(&thread_id);
                        continue;
                    }
                    if let AgentResponse::ThreadPhase(update) = response {
                        if update.thread_id != thread_id {
                            continue;
                        }
                        if matches!(update.phase, nuo_protocol::ThreadPhase::Failed { .. }) {
                            generations.retire(&thread_id);
                        }
                        if let Some(tx) = &events {
                            send_and_wake(tx, UiEvent::ThreadPhaseChanged(update), &wake).await;
                        }
                        continue;
                    }
                    if let Some(tx) = &events {
                        // ThreadContext has no thread ID of its own. Keep the
                        // accepted Wire route and discard unrelated context.
                        if matches!(response, AgentResponse::PermissionsCleared) {
                            send_and_wake(tx, UiEvent::PermissionsCleared { thread_id }, &wake)
                                .await;
                        } else if let AgentResponse::ThreadContext(context) = response {
                            send_and_wake(
                                tx,
                                UiEvent::Capabilities {
                                    thread_id,
                                    snapshot: context.into(),
                                },
                                &wake,
                            )
                            .await;
                        } else {
                            forward_agent_response(tx, response, &wake).await
                        }
                    }
                }
                Wire::Pick { request_id, .. } if subscribing == Some(request_id) => {
                    subscribing = None;
                    if let Some(tx) = &events {
                        tx.subscription_failed(
                            opening_draft.take(),
                            "Select an explicit thread".into(),
                            &wake,
                        )
                        .await;
                    }
                }
                _ => {}
            }
        };
        let reason = reason.map(|err| match phase {
            nuo_protocol::ServerPhase::Draining { reason } => {
                reason.unwrap_or_else(|| "server is shutting down".into())
            }
            _ => err,
        });
        commands.close();
        for (_, tx) in pending {
            let _ = tx.send(Err(reason
                .clone()
                .unwrap_or_else(|| "connection closed".into())));
        }
        // The bridge owns explicit disconnects and transport switches. A
        // retiring pump must not reset the connection that is replacing it.
        if let Some(err) = reason {
            if let Some(tx) = &events {
                send_and_wake(tx, UiEvent::Disconnected, &wake).await
            }
            notify(format!("Wire link closed: {err}")).await
        }
        if let Self::Ws(ws) = &mut self {
            let _ = timeout(
                Duration::from_secs(1),
                ws.close(netune::CloseCode::NORMAL, ""),
            )
            .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn discovery_prefers_the_actual_socket_even_when_tcp_is_advertised() {
        let tmp = tempfile::tempdir().unwrap();
        let endpoint = nuo_host::ipc::LocalEndpoint::UnixSocket(tmp.path().join("server.sock"));
        let _listener = nuo_host::ipc::LocalListener::bind(&endpoint).unwrap();
        let info = discovery::Discovery {
            protocol: nuo_protocol::PROTOCOL_VERSION,
            local_endpoint: Some(endpoint.clone()),
            port: 9800,
            token: Some("test-token".into()),
            ..Default::default()
        };
        let (label, socket) = Socket::dial_local(info).await.unwrap();
        assert_eq!(socket.kind(), ActiveBackendKind::LocalDaemon);
        assert_eq!(label, endpoint.to_string());
    }

    #[tokio::test]
    async fn capability_mutations_use_typed_native_ipc_only() {
        let mut manager = BackendManager::new();
        let (tx, mut rx) = mpsc::channel(4);
        manager.req_tx = Some(tx);
        for kind in [ActiveBackendKind::Remote, ActiveBackendKind::Local] {
            manager.active_kind = Some(kind);
            assert!(
                manager
                    .capability(
                        "id".into(),
                        CapabilityAction::ToggleSkill {
                            name: "a".into(),
                            enabled: false
                        }
                    )
                    .is_err()
            );
            assert!(
                manager
                    .capability("id".into(), CapabilityAction::Reconnect("tessera".into()))
                    .is_err()
            );
            assert!(rx.try_recv().is_err());
        }
        manager.active_kind = Some(ActiveBackendKind::LocalDaemon);
        manager
            .capability("id".into(), CapabilityAction::Refresh)
            .unwrap();
        manager
            .capability("id".into(), CapabilityAction::Reconnect("tessera".into()))
            .unwrap();
        assert!(matches!(rx.try_recv(), Ok(Command::Request {
            thread_id: Some(id),
            request: AgentRequest::QueryThreadContext,
        }) if id == "id"));
        assert!(matches!(rx.try_recv(), Ok(Command::Request {
            thread_id: Some(id),
            request: AgentRequest::ReconnectMcpServer { name },
        }) if id == "id" && name == "tessera"));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn only_the_matching_subscription_failure_consumes_a_creation_id() {
        let (io, peer) = tokio::io::duplex(16384);
        let mut peer = Framed::new(peer, NativeWireCodec);
        let socket = Socket::Native(Framed::new(Box::new(io), NativeWireCodec));
        let hello = ServerHelloInfo {
            server_id: "mock".into(),
            protocol: nuo_protocol::PROTOCOL_VERSION,
            version: "mock".into(),
            started_at: 0,
            phase: nuo_protocol::ServerPhase::Ready,
            persistence_health: None,
            monitor: None,
        };
        let (tx, rx) = mpsc::channel(4);
        let (ui, mut events) = bridge::UiSender::channel(8);
        let task = tokio::spawn(socket.pump(rx, hello, Some(ui), Arc::new(|| {})));
        let first = uuid::Uuid::new_v4();
        let second = uuid::Uuid::new_v4();
        for draft_id in [Some(first), Some(second), None] {
            tx.send(Command::Subscribe {
                target: ThreadTarget::New { options: None },
                project: None,
                draft_id,
            })
            .await
            .unwrap();
            let Some(Ok(WireFrame::Wire(Wire::Subscribe { request_id, .. }))) =
                timeout(Duration::from_secs(2), peer.next()).await.unwrap()
            else {
                panic!("expected a subscription");
            };
            if draft_id == Some(first) {
                peer.send(Wire::Error {
                    request_id: Some(request_id + 99),
                    code: None,
                    message: "unrelated".into(),
                })
                .await
                .unwrap();
            }
            let reply = if draft_id == Some(second) {
                Wire::Pick {
                    request_id,
                    threads: Vec::new(),
                }
            } else {
                Wire::Error {
                    request_id: Some(request_id),
                    code: Some("project".into()),
                    message: "not found".into(),
                }
            };
            peer.send(reply).await.unwrap();
        }
        drop(tx);
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            events.recv().await,
            Some(UiEvent::BackendError(error)) if error == "unrelated"
        ));
        for (id, message) in [
            (first, "project: not found"),
            (second, "Select an explicit thread"),
        ] {
            assert!(matches!(
                events.recv().await,
                Some(UiEvent::ThreadCreationFailed { draft_id, error })
                    if draft_id == id && error == message
            ));
        }
        assert!(matches!(
            events.recv().await,
            Some(UiEvent::BackendError(error)) if error == "project: not found"
        ));
        assert!(events.recv().await.is_none());
    }

    #[tokio::test]
    async fn disconnect_fails_pending_control_and_drops_stale_subscription() {
        let (io, peer) = tokio::io::duplex(16384);
        let mut peer = Framed::new(peer, NativeWireCodec);
        let mut socket = Socket::Native(Framed::new(Box::new(io), NativeWireCodec));
        let (hello, ()) = tokio::join!(socket.handshake(), async {
            assert!(matches!(
                peer.next().await,
                Some(Ok(WireFrame::Wire(Wire::Hello {
                    monitor: Some(_),
                    ..
                })))
            ));
            peer.send(Wire::ServerHello {
                server_id: "mock".into(),
                protocol: nuo_protocol::PROTOCOL_VERSION,
                version: "mock".into(),
                started_at: 0,
                phase: nuo_protocol::ServerPhase::Ready,
                persistence_health: None,
                monitor: None,
            })
            .await
            .unwrap();
        });
        let (tx, rx) = mpsc::channel(8);
        let (ui, mut events) = bridge::UiSender::channel(10);
        let task = tokio::spawn(socket.pump(rx, hello.unwrap(), Some(ui), Arc::new(|| {})));
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(Command::Control {
            request: ControlRequest::GetServerEndpoints,
            reply_tx,
        })
        .await
        .unwrap();
        assert!(matches!(
            peer.next().await,
            Some(Ok(WireFrame::Wire(Wire::Control { .. })))
        ));
        let draft = uuid::Uuid::new_v4();
        for (target, draft_id) in [
            (
                ThreadTarget::Attach {
                    id: Some("a".into()),
                },
                None,
            ),
            (ThreadTarget::New { options: None }, Some(draft)),
        ] {
            tx.send(Command::Subscribe {
                draft_id,
                target,
                project: None,
            })
            .await
            .unwrap();
        }
        assert!(matches!(
            peer.next().await,
            Some(Ok(WireFrame::Wire(Wire::Subscribe { request_id: 2, .. })))
        ));
        for generation in [2, 1] {
            peer.send(Wire::Subscribed {
                thread_id: "a".into(),
                generation,
                request_id: 2,
                phase: nuo_protocol::ThreadPhase::Ready,
            })
            .await
            .unwrap();
        }
        assert!(
            matches!(peer.next().await,Some(Ok(WireFrame::Wire(Wire::Unsubscribe{thread_id}))) if thread_id=="a")
        );
        assert!(matches!(
            peer.next().await,
            Some(Ok(WireFrame::Wire(Wire::Subscribe { request_id: 3, .. })))
        ));
        peer.send(Wire::Subscribed {
            thread_id: "b".into(),
            generation: 3,
            request_id: 3,
            phase: nuo_protocol::ThreadPhase::Ready,
        })
        .await
        .unwrap();
        peer.send(Wire::Response {
            thread_id: "a".into(),
            generation: 2,
            response: AgentResponse::Error("retired".into()),
        })
        .await
        .unwrap();
        for (thread_id, generation) in [("a", 2), ("b", 2), ("b", 3)] {
            peer.send(Wire::Response {
                thread_id: thread_id.into(),
                generation,
                response: AgentResponse::ThreadContext(Default::default()),
            })
            .await
            .unwrap();
        }
        for (id, generation) in [("a", 3), ("b", 2), ("b", 3)] {
            peer.send(Wire::Response {
                thread_id: "b".into(),
                generation,
                response: AgentResponse::ThreadPhase(nuo_protocol::ThreadPhaseUpdate {
                    thread_id: id.into(),
                    phase: nuo_protocol::ThreadPhase::Ready,
                }),
            })
            .await
            .unwrap();
        }
        drop(peer);
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(reply_rx.await.unwrap().is_err());
        for (id, expected) in [("a", None), ("b", Some(draft))] {
            assert!(
                matches!(events.recv().await,Some(UiEvent::ThreadSubscribed {thread_id, draft_id}) if thread_id==id && draft_id==expected)
            );
        }
        assert!(matches!(events.recv().await,
            Some(UiEvent::Capabilities { thread_id, snapshot }) if thread_id == "b" && snapshot.mcp.is_empty()));
        assert!(matches!(events.recv().await,
            Some(UiEvent::ThreadPhaseChanged(update)) if update.thread_id == "b" && update.phase == nuo_protocol::ThreadPhase::Ready));
        assert!(matches!(events.recv().await, Some(UiEvent::Disconnected)));
        assert!(matches!(
            events.recv().await,
            Some(UiEvent::BackendError(_))
        ));
        assert!(tx.is_closed());
    }

    #[tokio::test]
    async fn deletion_requires_a_confirmed_single_target_purge() {
        let mut manager = BackendManager::new();
        assert!(manager.delete_thread("dormant".into()).await.is_err());
        let (tx, mut rx) = mpsc::channel(1);
        manager.req_tx = Some(tx);
        for (payload, ok) in [
            (
                r#"{"removed":0,"already_gone":0,"subagents_removed":0,"skipped":[{"thread_id":"dormant","reason":"busy"}]}"#,
                false,
            ),
            (
                r#"{"removed":1,"already_gone":0,"subagents_removed":0,"skipped":[]}"#,
                true,
            ),
            ("{}", false),
        ] {
            let (result, ()) = tokio::join!(manager.delete_thread("dormant".into()), async {
                let Some(Command::Control {
                    request: ControlRequest::PurgeThreads { ids, filter: None },
                    reply_tx,
                }) = rx.recv().await
                else {
                    panic!("expected exact purge")
                };
                assert_eq!(ids, ["dormant"]);
                reply_tx.send(Ok(Some(payload.to_string()))).unwrap();
            });
            assert_eq!(result.is_ok(), ok);
        }
    }

    async fn next_inventory(
        rx: &mut mpsc::Receiver<UiEvent>,
        id: &str,
    ) -> crate::state::capabilities::Inventory {
        loop {
            if let UiEvent::Capabilities {
                thread_id,
                snapshot,
            } = rx.recv().await.unwrap()
            {
                assert_eq!(thread_id, id);
                return snapshot;
            }
        }
    }

    async fn check_live_capabilities(
        manager: &mut BackendManager,
        rx: &mut mpsc::Receiver<UiEvent>,
        name: &str,
    ) {
        manager
            .create_thread(std::env::var("NUO_HOME").unwrap(), None, None)
            .await
            .unwrap();
        let id = loop {
            match rx.recv().await.unwrap() {
                UiEvent::ThreadSnapshotLoaded(snap) => break snap.thread_id,
                UiEvent::BackendError(err) => panic!("thread failed: {err}"),
                _ => {}
            }
        };
        let unavailable = manager
            .preview_skill("unsubscribed".into(), name.into())
            .await;
        assert!(unavailable.is_none());
        assert!(
            manager
                .preview_skill(id.clone(), "../SKILL.md".into())
                .await
                .is_none()
        );
        for enabled in [true, false, true] {
            manager
                .capability(
                    id.clone(),
                    CapabilityAction::ToggleSkill {
                        name: name.into(),
                        enabled,
                    },
                )
                .unwrap();
            let snapshot = next_inventory(rx, &id).await;
            let skill = snapshot.skills.iter().find(|s| s.name == name).unwrap();
            assert_eq!(skill.enabled, enabled);
            assert_eq!(skill.session_disabled, !enabled);
            assert_eq!(skill.tags, ["review"]);
            assert!(!format!("{snapshot:?}").contains("Private fixture body"));
            let preview = manager.preview_skill(id.clone(), name.into()).await;
            assert_eq!(
                preview.as_ref().map(|p| p.body.as_str()),
                enabled.then_some("Private fixture body")
            );
            manager
                .complete_composer(Some(id.clone()), 1, "@skill:".into(), 7)
                .unwrap();
            loop {
                if let UiEvent::ComposerCompletions { items, .. } = rx.recv().await.unwrap() {
                    assert_eq!(
                        items.iter().any(|s| s.label == format!("@skill:{name}")),
                        enabled
                    );
                    break;
                }
            }
        }

        use nuo_protocol::{McpConnectionFailure, McpServerState as State};
        let blocked = State::Failed(McpConnectionFailure::TrustRequired);
        let toggle = |enabled| CapabilityAction::ToggleServer {
            name: "fixture".into(),
            enabled,
        };
        for (action, expected) in [
            (CapabilityAction::Refresh, State::Disabled),
            (toggle(true), blocked),
            (CapabilityAction::Reconnect("fixture".into()), blocked),
            (toggle(false), State::Disabled),
        ] {
            manager.capability(id.clone(), action).unwrap();
            let inventory = next_inventory(rx, &id).await;
            let server = inventory.mcp.iter().find(|s| s.name == "fixture").unwrap();
            assert_eq!(server.state, expected);
            assert!(server.tool_names.is_empty() && inventory.tools.is_empty());
        }
    }

    #[tokio::test]
    #[ignore = "requires a private running daemon with NUO_HOME, DAEMON_URL and DAEMON_TOKEN"]
    async fn desktop_live_ipc_then_authenticated_websocket() {
        let mut manager = BackendManager::new();
        let wake: WakeFn = Arc::new(|| {});
        let url = std::env::var("DAEMON_URL").unwrap();
        let token = Some(std::env::var("DAEMON_TOKEN").unwrap());
        assert!(std::env::var_os("NUO_HOME").is_some());
        let (tx, mut rx) = bridge::UiSender::channel(256);
        let ipc = manager
            .connect(StartupMode::LocalDaemon, Some(tx), wake.clone())
            .await
            .unwrap();
        let mut info = discovery::discover().await.unwrap();
        assert_eq!(ipc.kind, ActiveBackendKind::LocalDaemon);
        assert_eq!(
            ipc.endpoint,
            info.local_endpoint.take().unwrap().to_string()
        );

        // Exercise the authenticated fallback using an in-memory copy of the
        // discovery record without the socket. Keep the real fixture intact.
        let expected_loopback = format!("ws://127.0.0.1:{}", info.port);
        let (fallback_label, mut fallback) = Socket::dial_local(info).await.unwrap();
        fallback.handshake().await.unwrap();
        assert_eq!(fallback.kind(), ActiveBackendKind::Remote);
        assert_eq!(fallback_label, expected_loopback);
        drop(fallback);
        let data = || ControlRequest::ManageKnowledge {
            request: Box::new(nuo_protocol::knowledge::Request::Artifact(
                nuo_protocol::knowledge::ArtifactRequest::List {},
            )),
        };
        let objects: Vec<nuo_protocol::knowledge::artifact::ArtifactRef> =
            manager.extension_reply(data()).await.unwrap();
        assert!(objects.is_empty());
        assert_eq!(
            super::super::data::run(StartupMode::LocalDaemon, &["artifacts".into()])
                .await
                .unwrap(),
            "[]"
        );
        let inventory = manager.query_plugin_inventory().await.unwrap();
        use nuo_protocol::plugin::bundle::{Binding, UiView};
        let local: Vec<Binding> = manager
            .extension_reply(ControlRequest::ListExtensionActions)
            .await
            .unwrap();
        use nuo_protocol::plugin::management::{Change, ChangeReview, WorkflowChange};
        let view_plan = |id: &str| ControlRequest::ManageWorkflow {
            request: WorkflowChange {
                schedule: id.into(),
                operation: Change::View,
                values: Default::default(),
                confirm: None,
            },
        };
        let check = std::env::var("NUO_TEST_EXTENSION_PLAN").ok();
        if let Some(id) = &check {
            let current: ChangeReview = manager.extension_reply(view_plan(id)).await.unwrap();
            assert!(current.current.contains("wire-session") && current.confirm.is_none());
            let b = local.iter().find(|b| &b.schedule == id).unwrap();
            assert!(
                b.runtime
                    .as_ref()
                    .and_then(|r| r.readiness.as_ref())
                    .is_some()
            );
            if b.revision.manifest.setup_trigger().is_some() {
                use nuo_protocol::plugin::{
                    readiness::ParentCheck,
                    setup::{SetupReview, WorkflowSetup},
                };
                let installed = inventory
                    .bundles
                    .iter()
                    .find(|r| r.digest == b.revision.digest)
                    .unwrap();
                let values = installed.input_defaults.clone();
                assert_eq!(
                    values.len(),
                    nuo_protocol::plugin::inputs::fields(&installed.manifest.inputs, &values).len()
                );
                let blocked: SetupReview = manager
                    .extension_reply(ControlRequest::SetupWorkflow {
                        request: WorkflowSetup {
                            values,
                            digest: b.revision.digest.clone(),
                            schedule: "desktop-preview".into(),
                            session: "wire-session".into(),
                            prompt: None,
                            confirm: None,
                        },
                    })
                    .await
                    .unwrap();
                assert_eq!(blocked.readiness.parent, ParentCheck::Missing);
                assert!(blocked.confirm.is_none() && !blocked.applied);
            }
            let action = b.available().find(|a| a.id == "status").unwrap();
            let view: UiView = manager
                .extension_reply(ControlRequest::InvokeExtension {
                    invocation: b.invocation(action, None),
                })
                .await
                .unwrap();
            assert!(view.fallback.contains(id));
        }
        if let Ok(name) = std::env::var("NUO_TEST_SKILL") {
            timeout(
                Duration::from_secs(30),
                check_live_capabilities(&mut manager, &mut rx, &name),
            )
            .await
            .unwrap();
        }
        let remote = manager
            .connect(StartupMode::Remote { url, token }, None, wake)
            .await
            .unwrap();
        assert_eq!(remote.kind, ActiveBackendKind::Remote);
        assert!(
            manager
                .send_control(ControlRequest::PreviewSkill {
                    thread_id: "remote".into(),
                    name: "wire-review".into()
                })
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        assert!(
            manager
                .send_control(data())
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        manager.list_threads().await.unwrap();
        assert!(
            manager
                .extension_reply::<ChangeReview>(view_plan("wire-review"))
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        assert!(
            manager
                .extension_reply::<nuo_protocol::plugin::history::HistoryResponse>(
                    ControlRequest::QueryWorkflowHistory {
                        request: nuo_protocol::plugin::history::HistoryQuery {
                            schedule: "wire-review".into(),
                            operation: nuo_protocol::plugin::history::HistoryOperation::Search {
                                key: None,
                                status: None,
                                from_cycle: None,
                                to_cycle: None,
                                limit: Some(10),
                            },
                        }
                    }
                )
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        if let Some(id) = check {
            let shared: Vec<Binding> = manager
                .extension_reply(ControlRequest::ListExtensionActions)
                .await
                .unwrap();
            let b = shared.iter().find(|b| b.schedule == id).unwrap();
            assert!(b.runtime.is_none());
            assert!(b.revision.input_defaults.is_empty() && b.revision.manifest.inputs.is_empty());
            assert!(!b.can_trigger);
            let actions = b.available().collect::<Vec<_>>();
            assert_eq!(actions.len(), 1);
            let mut invocation = b.invocation(actions[0], None);
            let view: UiView = manager
                .extension_reply(ControlRequest::InvokeExtension {
                    invocation: invocation.clone(),
                })
                .await
                .unwrap();
            assert!(view.fallback.contains(&id));
            invocation.action = "report".into();
            assert!(
                manager
                    .extension_reply::<UiView>(ControlRequest::InvokeExtension { invocation })
                    .await
                    .is_err()
            );
        }
        assert!(
            manager
                .query_plugin_inventory()
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        assert!(
            manager
                .extension_reply::<nuo_protocol::plugin::setup::SetupReview>(
                    ControlRequest::SetupWorkflow {
                        request: nuo_protocol::plugin::setup::WorkflowSetup {
                            values: Default::default(),
                            digest: "invalid".into(),
                            schedule: "audit".into(),
                            session: "parent".into(),
                            prompt: None,
                            confirm: None
                        }
                    }
                )
                .await
                .unwrap_err()
                .contains("owner_ipc_required")
        );
        manager.disconnect().await;
    }

    #[tokio::test]
    async fn connecting_label_never_renders_credentials() {
        let mode = StartupMode::Remote {
            url: "ws://user:secret@host".into(),
            token: Some("bearer-secret".into()),
        };
        assert!(!format!("{mode:?}").contains("secret"));
        let error = BackendManager::new()
            .connect(mode, None, Arc::new(|| {}))
            .await
            .unwrap_err();
        assert!(!error.contains("secret"));
    }
}
