//! Zero-polling, wake-coalesced Tokio <-> `optics` main-thread bridge using
//! `optics_window::post_to_main_thread`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot};

use crate::backend::{BackendManager, WakeFn, send_and_wake as emit};
use crate::state::{BackendCmd, PluginSummary, UiEvent};
use nuo_protocol::ControlRequest;

/// The Tokio -> main-thread event queue.
///
/// Lossless and backpressured (`[INV-FLOW-01]`): a full queue parks the
/// producer until the UI drains a slot. A slow UI is a delay, never a dropped
/// event and never a fault reported to the user. Only a closed receiver — the
/// window is gone — ends a send.
#[derive(Clone)]
pub struct UiSender {
    tx: mpsc::Sender<UiEvent>,
}
impl UiSender {
    pub(super) fn channel(capacity: usize) -> (Self, mpsc::Receiver<UiEvent>) {
        let (tx, rx) = mpsc::channel(capacity);
        (Self { tx }, rx)
    }
    pub(super) async fn send(&self, event: UiEvent, wake: &WakeFn) {
        if self.tx.send(event).await.is_ok() {
            wake();
        }
    }
}

/// Main-thread handle to the background Tokio backend worker.
pub struct BackendBridge {
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    event_rx: mpsc::Receiver<UiEvent>,
    wake_pending: Arc<AtomicBool>,
    shutdown_ack: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    _runtime: Runtime,
}

impl BackendBridge {
    /// Spawn the background multi-thread Tokio runtime and backend actor.
    pub fn start() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("nuo-desktop-tokio")
            .build()
            .map_err(|err| format!("failed to build Tokio runtime: {err}"))?;

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCmd>();
        let (event_tx, event_rx) = UiSender::channel(1024);
        let (done_tx, done_rx) = oneshot::channel::<()>();
        let wake_pending = Arc::new(AtomicBool::new(false));
        let wake_flag = Arc::clone(&wake_pending);
        let on_wake: WakeFn = Arc::new(move || {
            // Coalesce bursts (e.g., 200 tokens/sec) to at most one in-flight
            // main-thread wakeup closure at a time.
            if !wake_flag.swap(true, Ordering::AcqRel) {
                let _ = optics_window::post_to_main_thread(|| {});
            }
        });

        runtime.spawn(async move {
            let mut manager = BackendManager::new();
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    BackendCmd::Connect(mode) => {
                        emit(
                            &event_tx,
                            UiEvent::Connecting {
                                label: format!("Connecting ({mode:?})"),
                            },
                            &on_wake,
                        )
                        .await;
                        match manager
                            .connect(mode, Some(event_tx.clone()), Arc::clone(&on_wake))
                            .await
                        {
                            Ok(info) => {
                                emit(
                                    &event_tx,
                                    UiEvent::Connected {
                                        kind: info.kind,
                                        endpoint: info.endpoint,
                                    },
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::ManageWorkflow(request) => {
                        let event = if manager.active_kind
                            != Some(crate::state::ActiveBackendKind::LocalDaemon)
                        {
                            UiEvent::BackendError("Workflow management requires local IPC".into())
                        } else {
                            match manager
                                .extension_reply(ControlRequest::ManageWorkflow { request })
                                .await
                            {
                                Ok(review) => UiEvent::ChangeReviewed(Box::new(review)),
                                Err(err) => UiEvent::BackendError(err),
                            }
                        };
                        emit(&event_tx, event, &on_wake).await;
                    }
                    BackendCmd::QueryWorkflowHistory(request) => {
                        let event = if manager.active_kind
                            != Some(crate::state::ActiveBackendKind::LocalDaemon)
                        {
                            UiEvent::BackendError("Workflow history requires local IPC".into())
                        } else {
                            match manager
                                .extension_reply(ControlRequest::QueryWorkflowHistory { request })
                                .await
                            {
                                Ok(response) => UiEvent::WorkflowHistoryLoaded(Box::new(response)),
                                Err(err) => UiEvent::BackendError(err),
                            }
                        };
                        emit(&event_tx, event, &on_wake).await;
                    }
                    BackendCmd::SetupWorkflow(request) => {
                        let event = if manager.active_kind
                            != Some(crate::state::ActiveBackendKind::LocalDaemon)
                        {
                            UiEvent::BackendError("Workflow setup requires local IPC".into())
                        } else {
                            match manager
                                .extension_reply(ControlRequest::SetupWorkflow { request })
                                .await
                            {
                                Ok(review) => UiEvent::WorkflowReviewed(Box::new(review)),
                                Err(err) => UiEvent::BackendError(err),
                            }
                        };
                        emit(&event_tx, event, &on_wake).await;
                    }
                    BackendCmd::InvokeExtension(invocation) => {
                        let event = match manager
                            .extension_reply(ControlRequest::InvokeExtension { invocation })
                            .await
                        {
                            Ok(view) => UiEvent::ExtensionResult(view),
                            Err(err) => UiEvent::BackendError(err),
                        };
                        emit(&event_tx, event, &on_wake).await;
                    }
                    BackendCmd::RefreshPlugins
                        if manager.active_kind == Some(crate::state::ActiveBackendKind::Remote) =>
                    {
                        let result: Result<Vec<nuo_protocol::plugin::bundle::Binding>, _> = manager
                            .extension_reply(ControlRequest::ListExtensionActions)
                            .await;
                        match result {
                            Ok(bindings) => {
                                let mut revisions = Vec::new();
                                for binding in &bindings {
                                    if !revisions.contains(&binding.revision) {
                                        revisions.push(binding.revision.clone())
                                    }
                                }
                                emit(
                                    &event_tx,
                                    UiEvent::ExtensionsLoaded(vec![], revisions, bindings),
                                    &on_wake,
                                )
                                .await;
                                emit(&event_tx, UiEvent::PluginInventoryLoaded(vec![]), &on_wake)
                                    .await;
                            }
                            Err(e) => emit(&event_tx, UiEvent::BackendError(e), &on_wake).await,
                        }
                    }
                    BackendCmd::RefreshPlugins => match manager.query_plugin_inventory().await {
                        Ok(inventory) => {
                            let entries = PluginSummary::from_inventory(&inventory);
                            let bindings = if inventory.bundles.is_empty() {
                                vec![]
                            } else {
                                match manager
                                    .extension_reply(ControlRequest::ListExtensionActions)
                                    .await
                                {
                                    Ok(items) => items,
                                    Err(e) => {
                                        emit(&event_tx, UiEvent::BackendError(e), &on_wake).await;
                                        vec![]
                                    }
                                }
                            };
                            emit(
                                &event_tx,
                                UiEvent::ExtensionsLoaded(
                                    inventory.extensions,
                                    inventory.bundles,
                                    bindings,
                                ),
                                &on_wake,
                            )
                            .await;
                            emit(&event_tx, UiEvent::PluginInventoryLoaded(entries), &on_wake)
                                .await;
                        }
                        Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                    },
                    BackendCmd::ApprovePlugin { kind, id } => {
                        match manager.approve_plugin(kind, id).await {
                            Ok((summary, plugins)) => {
                                emit(
                                    &event_tx,
                                    UiEvent::PluginActionCompleted { summary, plugins },
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::RevokePlugin { kind, id } => {
                        match manager.revoke_plugin(kind, id).await {
                            Ok((summary, plugins)) => {
                                emit(
                                    &event_tx,
                                    UiEvent::PluginActionCompleted { summary, plugins },
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::ReloadPlugins(kind) => match manager.reload_plugins(kind).await {
                        Ok((summary, plugins)) => {
                            emit(
                                &event_tx,
                                UiEvent::PluginActionCompleted { summary, plugins },
                                &on_wake,
                            )
                            .await
                        }
                        Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                    },
                    action @ (BackendCmd::ActivateMember { .. }
                    | BackendCmd::RemoveDistribution(_)) => {
                        let request = match action {
                            BackendCmd::ActivateMember { digest, group, id } => {
                                ControlRequest::ActivateExtensionMember { digest, group, id }
                            }
                            BackendCmd::RemoveDistribution(digest) => {
                                ControlRequest::RemovePluginRevision { digest }
                            }
                            _ => continue,
                        };
                        let event = match manager.run_plugin_action(request).await {
                            Ok((summary, plugins)) => {
                                UiEvent::PluginActionCompleted { summary, plugins }
                            }
                            Err(e) => UiEvent::BackendError(e),
                        };
                        emit(&event_tx, event, &on_wake).await;
                    }
                    BackendCmd::InstallPlugin { source } => {
                        match manager.install_plugin(source).await {
                            Ok((summary, plugins)) => {
                                emit(
                                    &event_tx,
                                    UiEvent::PluginActionCompleted { summary, plugins },
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::UninstallPlugin { kind, id } => {
                        match manager.uninstall_plugin(kind, id).await {
                            Ok((summary, plugins)) => {
                                emit(
                                    &event_tx,
                                    UiEvent::PluginActionCompleted { summary, plugins },
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::SaveConfig(cfg) => {
                        if let Err(err) = cfg.save() {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::RefreshThreads => match manager.list_threads().await {
                        Ok(threads) => {
                            emit(&event_tx, UiEvent::ThreadsLoaded(threads), &on_wake).await
                        }
                        Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                    },
                    BackendCmd::CreateThread { project, role } => {
                        if let Err(err) = manager.create_thread(project, role).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::SelectThread(thread_id) => {
                        if let Err(err) = manager.select_thread(thread_id).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::UnsubscribeThread => {
                        if let Err(err) = manager.unsubscribe_thread().await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::DeleteThread(thread_id) => {
                        if let Err(err) = manager.delete_thread(thread_id.clone()).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        } else {
                            emit(&event_tx, UiEvent::ThreadRemoved(thread_id), &on_wake).await;
                        }
                    }
                    BackendCmd::SendPrompt { thread_id, text } => {
                        if let Err(err) = manager.send_prompt(thread_id.clone(), text.clone()).await
                        {
                            emit(
                                &event_tx,
                                UiEvent::RoundEventReceived {
                                    thread_id,
                                    event: Box::new(nuo_protocol::RoundEvent::UnsentInput {
                                        prompt: text,
                                        images: Vec::new(),
                                    }),
                                },
                                &on_wake,
                            )
                            .await;
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::SwitchModel {
                        thread_id,
                        provider,
                        model,
                    } => {
                        if let Err(err) = manager.switch_model(thread_id, provider, model) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::FollowUp { thread_id, text } => {
                        if let Err(err) = manager.follow_up(thread_id, text) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::QueueSnapshot { thread_id } => {
                        if let Err(err) = manager.queue_snapshot(thread_id) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::RemoveQueued {
                        thread_id,
                        input_id,
                    } => {
                        if let Err(err) = manager.remove_queued(thread_id, input_id) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::ClearQueue { thread_id } => {
                        if let Err(err) = manager.clear_queue(thread_id) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::SetQueuePaused { thread_id, paused } => {
                        if let Err(err) = manager.set_queue_paused(thread_id, paused) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::SlashCommand { thread_id, text } => {
                        if let Err(err) = manager.slash_command(thread_id, text) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::CompleteComposer {
                        thread_id,
                        request_id,
                        text,
                        cursor,
                    } => {
                        if let Err(err) =
                            manager.complete_composer(thread_id, request_id, text, cursor)
                        {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::ToggleFavorite { model } => {
                        if let Err(err) = manager.toggle_favorite(model).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::RefreshProviderModels => {
                        if let Err(err) = manager.refresh_provider_models().await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::RenameThread { id, title } => {
                        if let Err(err) = manager.rename_thread(id, title).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::ExportTranscript { path, content } => {
                        match std::fs::write(&path, content.as_bytes()) {
                            Ok(()) => {
                                emit(
                                    &event_tx,
                                    UiEvent::StatusUpdated(format!(
                                        "Exported transcript to {path}"
                                    )),
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => {
                                emit(
                                    &event_tx,
                                    UiEvent::BackendError(format!("failed to write {path}: {err}")),
                                    &on_wake,
                                )
                                .await
                            }
                        }
                    }
                    BackendCmd::Interrupt { thread_id } => {
                        if let Err(err) = manager.interrupt_round(thread_id).await {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::ResolvePermission {
                        thread_id,
                        request_id,
                        decision,
                    } => {
                        if let Err(err) =
                            manager.resolve_permission(thread_id, request_id, decision)
                        {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::AnswerQuestion {
                        thread_id,
                        request_id,
                        answers,
                    } => {
                        if let Err(err) = manager.answer_question(thread_id, request_id, answers) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::ReplyStdin {
                        thread_id,
                        request_id,
                        text,
                    } => {
                        if let Err(err) = manager.reply_stdin(thread_id, request_id, text) {
                            emit(&event_tx, UiEvent::BackendError(err), &on_wake).await;
                        }
                    }
                    BackendCmd::CopyToClipboard(text) => {
                        match nuo_host::clipboard::PlatformClipboard::copy_text(&text).await {
                            Ok(_) => {
                                emit(
                                    &event_tx,
                                    UiEvent::ClipboardCopied("Copied to clipboard".to_string()),
                                    &on_wake,
                                )
                                .await
                            }
                            Err(err) => emit(&event_tx, UiEvent::BackendError(err), &on_wake).await,
                        }
                    }
                    BackendCmd::Disconnect => {
                        manager.disconnect().await;
                        emit(&event_tx, UiEvent::Disconnected, &on_wake).await;
                    }
                    BackendCmd::Shutdown => {
                        manager.disconnect().await;
                        break;
                    }
                }
            }
            let _ = done_tx.send(());
        });

        Ok(Self {
            cmd_tx,
            event_rx,
            wake_pending,
            shutdown_ack: Arc::new(Mutex::new(Some(done_rx))),
            _runtime: runtime,
        })
    }

    /// Enqueue a command for the background Tokio worker (non-blocking).
    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Drain all pending [`UiEvent`]s without blocking the `optics` main thread
    /// and re-arm the wake coalescer.
    pub fn drain_events(&mut self) -> Vec<UiEvent> {
        self.wake_pending.store(false, Ordering::Release);
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Build a lightweight shutdown handle that can be moved into
    /// `optics_app::AppBuilder::on_stop`.
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        ShutdownHandle {
            cmd_tx: self.cmd_tx.clone(),
            shutdown_ack: Arc::clone(&self.shutdown_ack),
        }
    }
}

/// Cloneable shutdown trigger invoked from `optics_app::AppBuilder::on_stop`.
pub struct ShutdownHandle {
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    shutdown_ack: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
}

impl ShutdownHandle {
    /// Request graceful drain of any embedded runtime and wait synchronously
    /// for completion (bounded by the embedded runtime's grace window).
    pub fn shutdown_blocking(&self) {
        let _ = self.cmd_tx.send(BackendCmd::Shutdown);
        let rx = self
            .shutdown_ack
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(rx) = rx {
            let _ = rx.blocking_recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::UiEvent;

    /// `[INV-FLOW-01]`/`[INV-FLOW-02]`: a full queue parks the producer instead
    /// of dropping the frame or declaring a fault, and draining resumes it with
    /// every event intact and in order.
    #[tokio::test]
    async fn a_full_queue_parks_the_producer_instead_of_dropping_or_failing() {
        let (tx, mut rx) = UiSender::channel(1);
        let noop_wake: WakeFn = Arc::new(|| {});

        let producer = {
            let tx = tx.clone();
            let wake = Arc::clone(&noop_wake);
            tokio::spawn(async move {
                for i in 0..3 {
                    tx.send(UiEvent::StatusUpdated(format!("event {i}")), &wake)
                        .await;
                }
            })
        };

        // Let the producer fill the single slot and park on the second send.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !producer.is_finished(),
            "a producer must wait for capacity, never resolve the send as lost"
        );

        for i in 0..3 {
            let event = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
                .await
                .expect("a parked send resumes once a slot frees")
                .expect("the queue stays open until the receiver drops");
            match event {
                UiEvent::StatusUpdated(text) => assert_eq!(text, format!("event {i}")),
                other => panic!("unexpected event {other:?}"),
            }
        }
        producer
            .await
            .expect("the producer finishes after the drain");
    }
}
