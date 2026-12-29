//! Unified Wire-only backend connection manager (`[INV-DESK-01]`).

pub mod bridge;
pub(crate) mod catalog;
mod companion;
pub(crate) mod data;
mod discover;
pub mod local;

use std::path::PathBuf;
use std::sync::Arc;

#[cfg(all(test, target_os = "linux"))]
mod computer_use;
mod wire;
use nuo_protocol::{
    AgentRequest, AgentResponse, ControlRequest, MonitorAction, MonitorEvent, MonitoredThread,
    PermissionDecision, PluginActionReport, PluginInventory, PluginKind, QueuedMessage,
    ThreadFilter, ThreadInitOptions, ThreadTarget,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use wire::{Command, Socket};

use crate::backend::local::LocalOrchestrator;
use crate::platform::store::DesktopThreadStore;
use crate::state::capabilities::CapabilityAction;
use crate::state::{ActiveBackendKind, PluginSummary, StartupMode, ThreadItem, UiEvent};

/// Active Wire connection metadata returned on successful connect.
#[derive(Debug, Clone)]
pub struct ConnectedInfo {
    pub kind: ActiveBackendKind,
    pub endpoint: String,
}

/// Callback invoked by background tasks to wake the UI main thread (coalesced
/// by [`bridge::BackendBridge`]).
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Owns either the in-process monolithic [`LocalOrchestrator`] (default) OR an
/// active Wire client link to an external/remote `nuo-server`.
pub struct BackendManager {
    local: Option<LocalOrchestrator>,
    companion: Option<companion::Companion>,
    server_id: Option<String>,
    login: Option<discover::Login>,
    req_tx: Option<mpsc::Sender<Command>>,
    pump_task: Option<JoinHandle<()>>,
    active_kind: Option<ActiveBackendKind>,
}

impl BackendManager {
    pub fn new() -> Self {
        Self {
            local: None,
            companion: None,
            server_id: None,
            login: None,
            req_tx: None,
            pump_task: None,
            active_kind: None,
        }
    }

    /// Disconnect any existing backend and connect according to `mode`.
    pub async fn connect(
        &mut self,
        mode: StartupMode,
        event_tx: Option<bridge::UiSender>,
        on_wake: WakeFn,
    ) -> Result<ConnectedInfo, String> {
        self.disconnect().await;

        match mode {
            StartupMode::Local => {
                let store = DesktopThreadStore::open_default();
                let orch = LocalOrchestrator::start(store, event_tx, on_wake).await;
                let endpoint = orch.endpoint_label();
                self.local = Some(orch);
                self.active_kind = Some(ActiveBackendKind::Local);
                Ok(ConnectedInfo {
                    kind: ActiveBackendKind::Local,
                    endpoint,
                })
            }
            mode => {
                let managed = mode == StartupMode::Managed;
                let remote = match mode {
                    StartupMode::Remote { url, token } => {
                        let token = token
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| std::env::var("NUO_TOKEN").ok());
                        Some(nuo_host::websocket::RemoteServer::parse(&url, token)?)
                    }
                    _ => None,
                };
                let (endpoint, socket, hello) = if managed {
                    let (companion, socket, hello) = companion::Companion::start().await?;
                    self.companion = Some(companion);
                    ("Private plugin runtime".into(), socket, hello)
                } else {
                    Socket::open(remote).await?
                };
                let kind = socket.kind();
                self.attach_wire(socket, hello, event_tx, on_wake);
                Ok(ConnectedInfo { kind, endpoint })
            }
        }
    }

    fn attach_wire(
        &mut self,
        socket: Socket,
        hello: nuo_protocol::wire::ServerHelloInfo,
        events: Option<bridge::UiSender>,
        wake: WakeFn,
    ) {
        self.server_id = Some(hello.server_id.clone());
        let (tx, rx) = mpsc::channel(128);
        self.req_tx = Some(tx);
        self.active_kind = Some(socket.kind());
        self.pump_task = Some(tokio::spawn(socket.pump(rx, hello, events, wake)));
    }

    async fn send_control(&self, request: ControlRequest) -> Result<Option<String>, String> {
        Self::control_on(self.req_tx.as_ref(), request).await
    }

    async fn control_on(
        channel: Option<&mpsc::Sender<Command>>,
        request: ControlRequest,
    ) -> Result<Option<String>, String> {
        let Some(req_tx) = channel else {
            return Err("not connected to any Nuo backend".to_string());
        };
        let deadline = if matches!(request, ControlRequest::PurgeThreads { .. }) {
            std::time::Duration::from_secs(600)
        } else {
            wire::DEADLINE
        };
        let (reply_tx, reply_rx) = oneshot::channel();
        req_tx
            .try_send(Command::Control { request, reply_tx })
            .map_err(|e| format!("Wire queue: {e}"))?;
        tokio::time::timeout(deadline, reply_rx)
            .await
            .map_err(|_| "control reply timed out")?
            .map_err(|_| "Wire control reply dropped")?
    }

    /// Execute ADR-0011 session-free `ControlRequest::QueryPluginInventory`.
    pub async fn query_plugin_inventory(&self) -> Result<PluginInventory, String> {
        if self.local.is_some() {
            return Ok(PluginInventory::default());
        }
        Self::inventory_on(self.req_tx.as_ref()).await
    }

    async fn inventory_on(
        channel: Option<&mpsc::Sender<Command>>,
    ) -> Result<PluginInventory, String> {
        let payload = Self::control_on(channel, ControlRequest::QueryPluginInventory)
            .await?
            .ok_or_else(|| "QueryPluginInventory returned empty payload".to_string())?;
        let inventory: PluginInventory = serde_json::from_str(&payload)
            .map_err(|err| format!("invalid PluginInventory JSON: {err}"))?;
        Ok(inventory)
    }

    async fn extension_reply<T: serde::de::DeserializeOwned>(
        &self,
        request: ControlRequest,
    ) -> Result<T, String> {
        let payload = self
            .send_control(request)
            .await?
            .ok_or("empty extension response")?;
        serde_json::from_str(&payload).map_err(|_| "invalid extension response".into())
    }

    /// Execute an ADR-0011 session-free plugin lifecycle control verb.
    pub async fn run_plugin_action(
        &self,
        request: ControlRequest,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        let payload = self
            .send_control(request)
            .await?
            .ok_or_else(|| "plugin lifecycle RPC returned empty payload".to_string())?;
        let report: PluginActionReport = serde_json::from_str(&payload)
            .map_err(|err| format!("invalid PluginActionReport JSON: {err}"))?;
        Ok((
            report.summary,
            PluginSummary::from_inventory(&report.inventory),
        ))
    }

    pub async fn approve_plugin(
        &self,
        kind: PluginKind,
        id: String,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        self.run_plugin_action(ControlRequest::ApprovePlugin { kind, id })
            .await
    }

    pub async fn revoke_plugin(
        &self,
        kind: PluginKind,
        id: String,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        self.run_plugin_action(ControlRequest::RevokePlugin { kind, id })
            .await
    }

    pub async fn reload_plugins(
        &self,
        kind: PluginKind,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        self.run_plugin_action(ControlRequest::ReloadPlugins { kind })
            .await
    }

    pub async fn install_plugin(
        &self,
        source: String,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        self.run_plugin_action(ControlRequest::InstallPlugin {
            source,
            force: false,
        })
        .await
    }

    pub async fn uninstall_plugin(
        &self,
        kind: PluginKind,
        id: String,
    ) -> Result<(String, Vec<PluginSummary>), String> {
        self.run_plugin_action(ControlRequest::UninstallPlugin {
            kind,
            id,
            force: false,
        })
        .await
    }

    /// List threads across workspaces (local desktop store or remote `nuo-server`).
    pub async fn list_threads(&self) -> Result<Vec<ThreadItem>, String> {
        if self.local.is_some() {
            return Ok(DesktopThreadStore::open_default().list());
        }
        let payload = self
            .send_control(ControlRequest::ListThreads {
                filter: ThreadFilter::all(),
            })
            .await?
            .ok_or_else(|| "ListThreads returned empty payload".to_string())?;
        let rows: Vec<MonitoredThread> = serde_json::from_str(&payload)
            .map_err(|err| format!("invalid ListThreads JSON: {err}"))?;
        Ok(rows.into_iter().map(project_thread_item).collect())
    }

    /// Create and subscribe to a brand-new thread in `project` with optional `role`.
    pub async fn create_thread(
        &mut self,
        project: String,
        role: Option<String>,
        draft_id: Option<uuid::Uuid>,
    ) -> Result<(), String> {
        if let Some(local) = self.local.as_mut() {
            return local.create_thread(project, None, draft_id).await;
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        let options = role.map(|role_id| ThreadInitOptions {
            role: Some(role_id),
            ..ThreadInitOptions::default()
        });
        req_tx
            .try_send(Command::Subscribe {
                target: ThreadTarget::New { options },
                draft_id,
                project: (!project.trim().is_empty()).then(|| PathBuf::from(project)),
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Subscribe to an existing thread by id.
    pub async fn select_thread(&mut self, thread_id: String) -> Result<(), String> {
        if let Some(local) = self.local.as_mut() {
            return local.select_thread(thread_id).await;
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Subscribe {
                draft_id: None,
                target: ThreadTarget::Attach {
                    id: Some(thread_id),
                },
                project: None,
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Detach the active Wire subscription without ending the server thread.
    pub async fn unsubscribe_thread(&mut self) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Ok(());
        };
        req_tx
            .try_send(Command::Unsubscribe)
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Delete a thread.
    pub async fn delete_thread(&mut self, thread_id: String) -> Result<(), String> {
        if let Some(local) = self.local.as_mut() {
            return local.delete_thread(thread_id).await;
        }
        // Delete exactly the named thread, including dormant history. Killing
        // a driver is not a durable delete and can race a queued DeleteThread.
        let payload = self
            .send_control(ControlRequest::PurgeThreads {
                filter: None,
                ids: vec![thread_id],
            })
            .await?
            .ok_or("missing purge report")?;
        let report: nuo_protocol::ThreadRemovalReport =
            serde_json::from_str(&payload).map_err(|err| format!("invalid purge report: {err}"))?;
        if let Some(skip) = report.skipped.first() {
            return Err(format!("cannot delete {}: {}", skip.thread_id, skip.reason));
        }
        match (report.removed, report.already_gone) {
            (1, 0) | (0, 1) => Ok(()),
            _ => Err("unexpected result for single-thread deletion".into()),
        }
    }

    /// Submit a user prompt to `thread_id`.
    pub async fn send_prompt(&mut self, thread_id: String, text: String) -> Result<(), String> {
        if let Some(local) = self.local.as_mut() {
            return local.send_prompt(&thread_id, text).await;
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request {
                thread_id: Some(thread_id),
                request: AgentRequest::Prompt {
                    text,
                    images: Vec::new(),
                    sent_at_ms: None,
                },
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    fn send_request(&self, thread_id: Option<String>, request: AgentRequest) -> Result<(), String> {
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request { thread_id, request })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Re-read the authoritative follow-up queue for a Wire thread.
    pub fn queue_snapshot(&self, thread_id: String) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        self.send_request(
            Some(thread_id.clone()),
            AgentRequest::QueueSnapshot { thread_id },
        )
    }

    /// Enqueue a follow-up message into a running thread (server-owned queue).
    pub fn follow_up(&self, thread_id: String, text: String) -> Result<(), String> {
        let message = QueuedMessage {
            id: uuid::Uuid::new_v4().to_string(),
            text,
            display_text: None,
            images: Vec::new(),
            sent_at_ms: None,
        };
        if self.local.is_some() {
            return Err("local follow-ups are queued client-side".to_string());
        }
        self.send_request(
            Some(thread_id.clone()),
            AgentRequest::FollowUp { thread_id, message },
        )
    }

    pub fn remove_queued(&self, thread_id: String, input_id: String) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        self.send_request(
            Some(thread_id.clone()),
            AgentRequest::QueueRemove {
                thread_id,
                input_id,
            },
        )
    }

    pub fn clear_queue(&self, thread_id: String) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        self.send_request(
            Some(thread_id.clone()),
            AgentRequest::QueueClear { thread_id },
        )
    }

    pub fn set_queue_paused(&self, thread_id: String, paused: bool) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        self.send_request(
            Some(thread_id.clone()),
            AgentRequest::QueuePaused { thread_id, paused },
        )
    }

    /// Forward a typed slash command to the active Wire thread.
    pub fn slash_command(&self, thread_id: String, text: String) -> Result<(), String> {
        if self.local.is_some() {
            return Err("slash commands are not supported by the local backend".to_string());
        }
        self.send_request(Some(thread_id), AgentRequest::SlashCommand(text))
    }

    /// Only an owner socket may change the live session from Desktop.
    pub fn capability(&self, thread_id: String, action: CapabilityAction) -> Result<(), String> {
        use CapabilityAction::*;
        match self.active_kind {
            Some(ActiveBackendKind::LocalDaemon) => (),
            Some(ActiveBackendKind::Remote) if action == Refresh => (),
            _ => return Err("This request requires a local Socket connection".into()),
        }
        let request = match action {
            Refresh => AgentRequest::QueryThreadContext,
            ToggleSkill { name, enabled } => AgentRequest::ToggleSkill { name, enabled },
            ToggleTool { name, enabled } => AgentRequest::ToggleTool { name, enabled },
            ToggleServer { name, enabled } => AgentRequest::ToggleMcpServer { name, enabled },
            Reconnect(name) => AgentRequest::ReconnectMcpServer { name },
            _ => return Err("Invalid capability request".into()),
        };
        self.send_request(Some(thread_id), request)
    }

    async fn preview_skill(
        &self,
        thread_id: String,
        name: String,
    ) -> Option<nuo_protocol::SkillPreview> {
        if self.active_kind != Some(ActiveBackendKind::LocalDaemon) {
            return None;
        }
        let payload = self
            .send_control(ControlRequest::PreviewSkill { thread_id, name })
            .await
            .ok()??;
        serde_json::from_str(&payload).ok()
    }

    /// Ask the server for composer completions for the given text/cursor.
    pub fn complete_composer(
        &self,
        thread_id: Option<String>,
        request_id: u64,
        text: String,
        cursor: usize,
    ) -> Result<(), String> {
        if self.local.is_some() {
            return Ok(());
        }
        self.send_request(
            thread_id,
            AgentRequest::CompleteComposer {
                request_id,
                text,
                cursor,
            },
        )
    }

    /// Toggle a model favorite in the provider picker.
    pub async fn toggle_favorite(&mut self, model: String) -> Result<(), String> {
        if let Some(local) = self.local.as_mut() {
            local.toggle_favorite(model).await;
            return Ok(());
        }
        self.send_request(None, AgentRequest::ToggleFavorite { id: model })
    }

    /// Standalone credentials must never be routed to a Wire connection.
    async fn configure_local_provider(
        &mut self,
        provider: &str,
        model: &str,
        key: crate::state::ProviderKey,
    ) -> Result<(), String> {
        let local = self
            .local
            .as_mut()
            .ok_or("Switch to Standalone mode to set a local API key.")?;
        local
            .configure_provider(provider, model, key.into_inner())
            .await
    }

    /// Ask a Wire server to refresh provider model catalogs.
    pub async fn refresh_provider_models(&mut self) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            local.refresh_provider_picker().await;
            return Ok(());
        }
        self.send_request(None, AgentRequest::RefreshProviderModels)
    }

    /// Rename a thread (local store or Wire `RenameThread`).
    pub async fn rename_thread(&mut self, id: String, title: Option<String>) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            return local.rename_thread(id, title).await;
        }
        self.send_request(Some(id.clone()), AgentRequest::RenameThread { id, title })
    }

    /// Switch the active thread's provider/model via `AgentRequest::SwitchConnection`.
    pub fn switch_model(
        &self,
        thread_id: String,
        provider: String,
        model: String,
    ) -> Result<(), String> {
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request {
                thread_id: Some(thread_id),
                request: AgentRequest::SwitchConnection {
                    provider,
                    model,
                    api_key: None,
                    base_url: None,
                },
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Interrupt an active round on `thread_id`.
    pub async fn interrupt_round(&self, thread_id: String) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            local.interrupt(&thread_id).await;
            return Ok(());
        }
        let _ = self
            .send_control(ControlRequest::Interrupt { thread_id })
            .await?;
        Ok(())
    }

    /// Answer a human-in-the-loop permission confirmation checkpoint.
    pub fn resolve_permission(
        &self,
        thread_id: String,
        request_id: String,
        decision: PermissionDecision,
    ) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            return local.reply_permission(request_id, decision, None);
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request {
                thread_id: Some(thread_id),
                request: AgentRequest::PermissionReply {
                    request_id,
                    decision,
                    parent_call_id: None,
                },
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Answer an `ask_user` interactive question prompt.
    pub fn answer_question(
        &self,
        thread_id: String,
        request_id: String,
        answers: Vec<Vec<String>>,
    ) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            return local.reply_user_question(request_id, answers);
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request {
                thread_id: Some(thread_id),
                request: AgentRequest::UserQuestionReply {
                    request_id,
                    answers,
                    parent_call_id: None,
                },
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    /// Answer an interactive command's stdin prompt (`AgentRequest::StdinReply`).
    pub fn reply_stdin(
        &self,
        thread_id: String,
        request_id: String,
        text: String,
    ) -> Result<(), String> {
        if let Some(local) = self.local.as_ref() {
            return local.reply_stdin(request_id, Some(text));
        }
        let Some(req_tx) = self.req_tx.as_ref() else {
            return Err("not connected to any Nuo backend".to_string());
        };
        req_tx
            .try_send(Command::Request {
                thread_id: Some(thread_id),
                request: AgentRequest::StdinReply {
                    request_id,
                    text,
                    parent_call_id: None,
                },
            })
            .map_err(|e| format!("Wire queue: {e}"))
    }

    async fn stop_wire(&mut self) {
        self.req_tx = None;
        if let Some(mut task) = self.pump_task.take()
            && tokio::time::timeout(std::time::Duration::from_secs(1), &mut task)
                .await
                .is_err()
        {
            task.abort();
            let _ = task.await;
        }
    }

    /// Drop the active Wire link or shut down the in-process local orchestrator.
    pub async fn disconnect(&mut self) {
        self.cancel_login(None).await;
        self.stop_wire().await;
        if let Some(local) = self.local.take() {
            local.shutdown().await;
        }
        if let Some(mut companion) = self.companion.take() {
            companion.shutdown().await;
        }
        self.server_id = None;
        self.active_kind = None;
    }
}

fn project_thread_item(row: MonitoredThread) -> ThreadItem {
    let title = row
        .title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| (!row.overview.trim().is_empty()).then_some(row.overview))
        .unwrap_or_else(|| "Untitled thread".to_string());
    ThreadItem {
        id: row.id,
        title,
        workspace: row.project_root,
        status: format!("{:?}", row.status),
        message_count: row.message_count,
        updated_at: row.updated_at,
    }
}

pub(crate) async fn send_and_wake(tx: &bridge::UiSender, event: UiEvent, on_wake: &WakeFn) {
    tx.send(event, on_wake).await;
}

async fn forward_monitor_event(tx: &bridge::UiSender, event: MonitorEvent, on_wake: &WakeFn) {
    match event {
        MonitorEvent::Snapshot(snap) => {
            let items = snap.threads.into_iter().map(project_thread_item).collect();
            send_and_wake(tx, UiEvent::ThreadsLoaded(items), on_wake).await;
        }
        MonitorEvent::ThreadAdded(row) | MonitorEvent::ThreadUpdated(row) => {
            send_and_wake(
                tx,
                UiEvent::ThreadUpserted(project_thread_item(row)),
                on_wake,
            )
            .await;
        }
        MonitorEvent::ThreadRemoved { thread_id } => {
            send_and_wake(tx, UiEvent::ThreadRemoved(thread_id), on_wake).await;
        }
        _ => {}
    }
}

pub(crate) async fn forward_agent_response(
    tx: &bridge::UiSender,
    response: AgentResponse,
    on_wake: &WakeFn,
) {
    match response {
        AgentResponse::ThreadSubscribed { thread_id, .. } => {
            send_and_wake(
                tx,
                UiEvent::ThreadSubscribed {
                    thread_id,
                    draft_id: None,
                },
                on_wake,
            )
            .await;
        }
        AgentResponse::ThreadSnapshot(snapshot) => {
            send_and_wake(tx, UiEvent::ThreadSnapshotLoaded(snapshot), on_wake).await;
        }
        AgentResponse::ProviderPicker(picker) => {
            send_and_wake(tx, UiEvent::ProviderPickerLoaded(picker), on_wake).await;
        }
        AgentResponse::ProviderSwitched {
            provider, model, ..
        } => {
            send_and_wake(tx, UiEvent::ProviderSwitched { provider, model }, on_wake).await;
        }
        AgentResponse::ConversationCleared { thread_id, .. } => {
            send_and_wake(tx, UiEvent::ConversationCleared { thread_id }, on_wake).await;
        }
        AgentResponse::ThreadDeleted { thread_id, .. } => {
            send_and_wake(tx, UiEvent::ThreadRemoved(thread_id), on_wake).await;
        }
        AgentResponse::Round { thread_id, scope } => {
            let event = Box::new(scope.into_event());
            send_and_wake(
                tx,
                UiEvent::RoundEventReceived { thread_id, event },
                on_wake,
            )
            .await;
        }
        AgentResponse::StateDelta(delta) => {
            send_and_wake(
                tx,
                UiEvent::StateDeltaUpdated {
                    thread_id: delta.thread_id.clone(),
                    delta: Box::new(delta),
                },
                on_wake,
            )
            .await;
        }
        AgentResponse::ComposerCompletions {
            text,
            cursor,
            items,
            ..
        } => {
            send_and_wake(
                tx,
                UiEvent::ComposerCompletions {
                    text,
                    cursor,
                    items,
                },
                on_wake,
            )
            .await;
        }
        AgentResponse::CopyToClipboard { text } => {
            let tx_clone = tx.clone();
            let wake_clone = Arc::clone(on_wake);
            tokio::spawn(async move {
                match nuo_host::clipboard::PlatformClipboard::copy_text(&text).await {
                    Ok(_) => {
                        send_and_wake(
                            &tx_clone,
                            UiEvent::ClipboardCopied("Copied to clipboard".to_string()),
                            &wake_clone,
                        )
                        .await
                    }
                    Err(err) => {
                        send_and_wake(&tx_clone, UiEvent::BackendError(err), &wake_clone).await
                    }
                }
            });
        }
        AgentResponse::Error(err) => {
            send_and_wake(tx, UiEvent::BackendError(err), on_wake).await;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disconnected_backend_manager_rejects_control_rpcs() {
        let mut manager = BackendManager::new();
        assert!(manager.query_plugin_inventory().await.is_err());
        manager.disconnect().await;
        assert!(manager.query_plugin_inventory().await.is_err());
    }

    #[tokio::test]
    async fn local_sessions_restore_their_own_workspace_when_reopened() {
        let tmp = tempfile::tempdir().expect("test directory");
        let store = DesktopThreadStore::open_in(tmp.path().join("threads"));
        let (tx, mut rx) = bridge::UiSender::channel(32);
        let mut local = LocalOrchestrator::start(store, Some(tx), Arc::new(|| {})).await;
        let mut check_workspace = |path: &std::path::Path| {
            let snapshot = std::iter::from_fn(|| rx.try_recv().ok())
                .find_map(|event| match event {
                    UiEvent::ThreadSnapshotLoaded(snapshot) => Some(snapshot),
                    _ => None,
                })
                .expect("local session snapshot");
            let harness = snapshot.harness_state.expect("local harness state");
            assert_eq!(harness.workspace.as_deref(), path.to_str());
            snapshot.thread_id
        };

        let first = tmp.path().join("first project");
        let second = tmp.path().join("second");
        for project in [&first, &second] {
            std::fs::create_dir(project).expect("project directory");
        }
        local
            .create_thread(first.display().to_string(), None, None)
            .await
            .expect("first session");
        let id = check_workspace(&first);
        local
            .create_thread(second.display().to_string(), None, None)
            .await
            .expect("second session");
        assert_ne!(check_workspace(&second), id);
        local.select_thread(id.clone()).await.expect("reopen first");
        assert_eq!(check_workspace(&first), id);
        local.shutdown().await;
    }

    #[tokio::test]
    async fn local_monolithic_mode_creates_lists_and_deletes_threads_without_server() {
        use crate::state::{AppState, BackendCmd, ConnectionState, UserAction, reducer};

        let tmp = tempfile::tempdir().expect("tempdir");
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(tmp.path());

        let (tx, mut rx) = bridge::UiSender::channel(64);
        let noop_wake: WakeFn = Arc::new(|| {});

        let mut manager = BackendManager::new();
        let connected = manager
            .connect(StartupMode::Local, Some(tx), noop_wake)
            .await
            .expect("local monolithic connect succeeds");
        assert_eq!(connected.kind, ActiveBackendKind::Local);

        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: connected.kind,
            endpoint: connected.endpoint,
        };
        state.workspace_path = tmp.path().to_owned();
        reducer::apply_action(&mut state, UserAction::OpenModelPicker);
        state.local_provider.key.set("simulated-local-key");
        let mut configure = reducer::apply_action(&mut state, UserAction::ConfigureLocalProvider);
        assert!(state.local_provider.key.as_str().is_empty());
        assert!(!format!("{configure:?}").contains("simulated-local-key"));
        let Some(BackendCmd::ConfigureLocalProvider {
            provider,
            model,
            api_key,
        }) = configure.pop()
        else {
            panic!("expected standalone configuration");
        };
        manager
            .configure_local_provider(&provider, &model, api_key)
            .await
            .unwrap();
        while let Ok(event) = rx.try_recv() {
            reducer::apply_event(&mut state, event);
        }
        reducer::apply_event(&mut state, UiEvent::LocalProviderConfigured);
        assert_eq!(state.local_model(), Some("gpt-5.4"));
        let open = reducer::apply_action(&mut state, UserAction::CreateThread);
        assert!(
            !open
                .iter()
                .any(|cmd| matches!(cmd, BackendCmd::CreateThread { .. }))
        );
        assert!(manager.list_threads().await.unwrap().is_empty());
        assert!(reducer::apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        state.home_draft.set("A local draft");
        let commands = reducer::apply_action(&mut state, UserAction::SubmitDraft);
        let [
            BackendCmd::CreateThread {
                project,
                role,
                draft_id: Some(id),
            },
        ] = commands.as_slice()
        else {
            panic!("expected one tracked creation");
        };
        assert!(reducer::apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        manager
            .create_thread(project.clone(), role.clone(), Some(*id))
            .await
            .expect("create local thread succeeds");

        let mut pending = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let UiEvent::ThreadSubscribed { draft_id, .. } = &ev {
                assert_eq!(*draft_id, Some(*id));
            }
            pending.extend(reducer::apply_event(&mut state, ev));
        }
        let thread_id = state.session.thread_id.clone().expect("subscribed locally");
        assert!(pending.contains(&BackendCmd::SendPrompt {
            thread_id: thread_id.clone(),
            text: "A local draft".into(),
        }));

        assert!(
            manager
                .send_prompt("wrong-session".into(), "draft".into())
                .await
                .is_err()
        );
        let listed = manager.list_threads().await.expect("list local threads");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, thread_id);

        manager
            .rename_thread(thread_id.clone(), Some("Renamed desktop thread".into()))
            .await
            .expect("rename local thread");
        let listed = manager.list_threads().await.expect("list after rename");
        assert_eq!(listed[0].title, "Renamed desktop thread");

        manager
            .delete_thread(thread_id)
            .await
            .expect("delete local thread");
        assert!(
            manager
                .list_threads()
                .await
                .expect("list after delete")
                .is_empty()
        );

        manager.disconnect().await;
    }
}
