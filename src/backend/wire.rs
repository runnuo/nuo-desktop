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
        let info = info.ok_or("nuo-server is not running")?;
        info.check_protocol()?;
        let label = if info.port > 0 {
            format!("127.0.0.1:{}", info.port)
        } else {
            "local UDS".into()
        };
        if let Some(endpoint) = info.local_endpoint.clone()
            && let Ok(io) = nuo_host::ipc::connect(&endpoint).await
        {
            return Ok((label, Self::Native(Framed::new(io, NativeWireCodec))));
        }
        if info.port == 0 {
            return Err("local IPC unavailable".into());
        }
        let socket = Self::ws(&format!("ws://{label}/"), info.token.as_deref()).await?;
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
    async fn handshake(&mut self) -> Result<ServerHelloInfo, String> {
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
    async fn send(&mut self, frame: Wire) -> Result<(), String> {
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
    async fn recv(&mut self) -> Result<WireFrame, String> {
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
                        Command::Subscribe { target, project } => {
                            if let Some(thread_id) = generations.sole_thread() {
                                generations.retire(&thread_id);
                                if let Err(err) = self.send(Wire::Unsubscribe { thread_id }).await {
                                    break Some(err);
                                }
                            }
                            subscribing = Some(id);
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
                    if request_id.is_some() && request_id == subscribing {
                        subscribing = None;
                    }
                    let error = code.map_or_else(|| message.clone(), |c| format!("{c}: {message}"));
                    if let Some(tx) = request_id.and_then(|id| pending.remove(&id)) {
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
                    phase,
                } if subscribing == Some(request_id)
                    && generations.accept(&thread_id, generation) =>
                {
                    subscribing = None;
                    if let Some(tx) = &events {
                        forward_agent_response(
                            tx,
                            AgentResponse::ThreadSubscribed { thread_id, phase },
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
                    if let AgentResponse::ThreadPhase(update) = &response
                        && let nuo_protocol::ThreadPhase::Failed { message, .. } = &update.phase
                    {
                        generations.retire(&thread_id);
                        notify(message.clone()).await;
                        continue;
                    }
                    if let Some(tx) = &events {
                        forward_agent_response(tx, response, &wake).await
                    }
                }
                Wire::Pick { request_id, .. } if subscribing == Some(request_id) => {
                    subscribing = None;
                    notify("Select an explicit thread".into()).await;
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
        if let Some(tx) = &events {
            send_and_wake(tx, UiEvent::Disconnected, &wake).await
        }
        if let Some(err) = reason {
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
        for id in ["a", "b"] {
            tx.send(Command::Subscribe {
                target: ThreadTarget::Attach {
                    id: Some(id.into()),
                },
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
        drop(peer);
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(reply_rx.await.unwrap().is_err());
        for id in ["a", "b"] {
            assert!(
                matches!(events.recv().await,Some(UiEvent::ThreadSubscribed {thread_id}) if thread_id==id)
            );
        }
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

    #[tokio::test]
    #[ignore = "requires a private running daemon with NUO_HOME, DAEMON_URL and DAEMON_TOKEN"]
    async fn desktop_live_ipc_then_authenticated_websocket() {
        let mut manager = BackendManager::new();
        let wake: WakeFn = Arc::new(|| {});
        let url = std::env::var("DAEMON_URL").unwrap();
        let token = Some(std::env::var("DAEMON_TOKEN").unwrap());
        assert!(std::env::var_os("NUO_HOME").is_some());
        manager
            .connect(StartupMode::LocalDaemon, None, wake.clone())
            .await
            .unwrap();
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
        manager
            .connect(StartupMode::Remote { url, token }, None, wake)
            .await
            .unwrap();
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

    #[test]
    fn connecting_label_never_renders_credentials() {
        let mode = StartupMode::Remote {
            url: "ws://user:secret@host".into(),
            token: Some("bearer-secret".into()),
        };
        assert!(!format!("{mode:?}").contains("secret"));
    }
}
