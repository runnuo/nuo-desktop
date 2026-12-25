//! Monolithic in-process agent orchestrator for `nuo-desktop`.
//!
//! Runs `nuo-agent` + `nuo-model-wire` + `nuo-authorization` directly inside the
//! desktop process over [`DesktopThreadStore`] (`$XDG_DATA_HOME/nuo-desktop/threads/`),
//! without a listener or dependencies on server packages.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use nuo_agent::orchestration::{InteractiveRoundContext, start_interactive_round};
use nuo_agent::session::ConversationStore;
use nuo_agent::{Agent, RoundLifecycle, SessionPort};
use nuo_context::budget::ContextProjectionSettings;
use nuo_model_wire::adapters::anthropic::AnthropicMessagesProvider;
use nuo_model_wire::adapters::openai::chat_completions::OpenAiChatCompletionsProvider;
use nuo_protocol::unavailable::NoProvider;
use nuo_protocol::{AgentIdentity, Provider};
use nuo_protocol::{
    AgentResponse, ConnectionAuth, PermissionDecision, ProviderModelInfo, ProviderPickerRow,
    ProviderPickerSnapshot, ThreadSnapshot,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::backend::{WakeFn, forward_agent_response, send_and_wake};
use crate::platform::store::{DesktopSession, DesktopThreadStore};
use crate::state::UiEvent;

/// Active local desktop thread binding (`DesktopSession` + `Agent` + `RoundLifecycle`).
struct ActiveLocalSession {
    thread_id: String,
    session: Arc<DesktopSession>,
    agent: Arc<Agent>,
    lifecycle: Arc<RoundLifecycle>,
}

/// Monolithic in-process orchestrator for `nuo-desktop`.
pub struct LocalOrchestrator {
    store: DesktopThreadStore,
    provider: Arc<dyn Provider>,
    provider_picker: ProviderPickerSnapshot,
    active: Option<ActiveLocalSession>,
    resp_tx: mpsc::UnboundedSender<AgentResponse>,
    pump_task: Option<JoinHandle<()>>,
    ui_tx: Option<super::bridge::UiSender>,
    on_wake: WakeFn,
}

impl LocalOrchestrator {
    /// Start the local monolithic orchestrator backed by `nuo-desktop`'s own
    /// XDG thread store and emit the initial thread list to `ui_tx`.
    pub async fn start(
        store: DesktopThreadStore,
        ui_tx: Option<super::bridge::UiSender>,
        on_wake: WakeFn,
    ) -> Self {
        let provider = resolve_local_provider();
        let provider_picker = build_provider_picker(&provider);
        let (resp_tx, mut resp_rx) = mpsc::unbounded_channel::<AgentResponse>();

        let pump_task = ui_tx.as_ref().map(|tx| {
            let tx = tx.clone();
            let wake = Arc::clone(&on_wake);
            tokio::spawn(async move {
                while let Some(resp) = resp_rx.recv().await {
                    forward_agent_response(&tx, resp, &wake).await;
                }
            })
        });

        let threads = store.list();
        if let Some(tx) = ui_tx.as_ref() {
            send_and_wake(tx, UiEvent::ThreadsLoaded(threads), &on_wake).await;
        }

        Self {
            store,
            provider,
            provider_picker,
            active: None,
            resp_tx,
            pump_task,
            ui_tx,
            on_wake,
        }
    }

    /// Display label for the header status badge.
    pub fn endpoint_label(&self) -> String {
        let provider = self.provider.provider_id();
        let model = self.provider.model();
        if provider == nuo_protocol::unavailable::NO_PROVIDER_ID {
            "in-process (no API key configured)".to_string()
        } else {
            format!("in-process ({provider}/{model})")
        }
    }

    pub async fn refresh_threads(&self) {
        let threads = self.store.list();
        if let Some(tx) = self.ui_tx.as_ref() {
            send_and_wake(tx, UiEvent::ThreadsLoaded(threads), &self.on_wake).await;
        }
    }

    pub async fn create_thread(
        &mut self,
        workspace: String,
        title: Option<String>,
    ) -> Result<(), String> {
        let ws = (!workspace.trim().is_empty()).then(|| PathBuf::from(workspace));
        let session = Arc::new(self.store.create(ws, title)?);
        let thread_id = session.id().await;
        self.activate_session(thread_id, session).await;
        self.refresh_threads().await;
        Ok(())
    }

    pub async fn select_thread(&mut self, thread_id: String) -> Result<(), String> {
        let session = Arc::new(self.store.load(&thread_id)?);
        self.activate_session(thread_id, session).await;
        Ok(())
    }

    pub async fn delete_thread(&mut self, thread_id: String) -> Result<(), String> {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.thread_id == thread_id)
        {
            self.interrupt();
            self.active = None;
        }
        // The bridge acknowledges successful deletion for all transports.
        self.store.delete(&thread_id)
    }

    pub async fn send_prompt(&mut self, thread_id: &str, text: String) -> Result<(), String> {
        let Some(active) = self.active.as_ref().filter(|a| a.thread_id == thread_id) else {
            return Err("Session is no longer active. Reopen it to send your message.".into());
        };
        let window = self.provider.model_capabilities().context_window;
        let projection = ContextProjectionSettings::for_window(window);
        let session_port: Arc<dyn SessionPort> = active.session.clone();
        let ctx = InteractiveRoundContext {
            agent: Arc::clone(&active.agent),
            tx: self.resp_tx.clone(),
            lifecycle: Arc::clone(&active.lifecycle),
            session: session_port,
            session_id: active.thread_id.clone(),
            projection,
            retry_max_attempts: 2,
            stream_restart_max_attempts: 1,
            retry_base_ms: 500,
            retry_max_ms: 5_000,
        };
        let _admitted =
            start_interactive_round(ctx, nuo_agent::orchestration::RoundInput::fresh(text)).await;
        Ok(())
    }

    /// Re-emit the provider-picker snapshot to the UI.
    pub async fn refresh_provider_picker(&self) {
        if let Some(tx) = self.ui_tx.as_ref() {
            send_and_wake(
                tx,
                UiEvent::ProviderPickerLoaded(self.provider_picker.clone()),
                &self.on_wake,
            )
            .await;
        }
    }

    /// Toggle the favorite flag on the local provider's model.
    pub async fn toggle_favorite(&mut self, model: String) {
        for row in &mut self.provider_picker.rows {
            for info in &mut row.model_info {
                if info.model == model {
                    info.favorite = !info.favorite;
                }
            }
        }
        self.refresh_provider_picker().await;
    }

    /// Rename a local thread and publish the refreshed sidebar row.
    pub async fn rename_thread(&self, id: String, title: Option<String>) -> Result<(), String> {
        let item = self.store.rename(&id, title)?;
        if let Some(tx) = self.ui_tx.as_ref() {
            send_and_wake(tx, UiEvent::ThreadUpserted(item), &self.on_wake).await;
        }
        Ok(())
    }

    pub fn interrupt(&self) {
        if let Some(active) = self.active.as_ref() {
            active.lifecycle.supersede();
        }
    }

    pub fn reply_permission(
        &self,
        id: String,
        decision: PermissionDecision,
        _scope: Option<String>,
    ) -> Result<(), String> {
        let Some(active) = self.active.as_ref() else {
            return Err("no active local thread".to_string());
        };
        active.agent.reply_permission(&id, decision);
        Ok(())
    }

    pub fn reply_user_question(&self, id: String, answers: Vec<Vec<String>>) -> Result<(), String> {
        let Some(active) = self.active.as_ref() else {
            return Err("no active local thread".to_string());
        };
        active.agent.reply_user_question(&id, answers);
        Ok(())
    }

    pub fn reply_stdin(&self, id: String, value: Option<String>) -> Result<(), String> {
        let Some(active) = self.active.as_ref() else {
            return Err("no active local thread".to_string());
        };
        active.agent.reply_input(&id, value.unwrap_or_default());
        Ok(())
    }

    pub async fn shutdown(mut self) {
        self.interrupt();
        self.active = None;
        if let Some(task) = self.pump_task.take() {
            task.abort();
        }
    }

    async fn activate_session(&mut self, thread_id: String, session: Arc<DesktopSession>) {
        self.interrupt();
        let identity = AgentIdentity {
            name: "developer".to_string(),
            mission: "You are Nuo Desktop's local assistant running in monolithic mode."
                .to_string(),
            directive: None,
        };
        let agent = Arc::new(
            Agent::builder(Arc::clone(&self.provider), Vec::new(), identity)
                .with_host(
                    nuo_agent::KernelHost::none()
                        .with_workspace(Arc::new(nuo_workspace::local::LocalWorkspace::default()))
                        .with_tool_policy(authorize_local),
                )
                .build(),
        );
        let record = session.snapshot().await;
        let snapshot = ThreadSnapshot {
            pricing: BTreeMap::new(),
            thread_id: thread_id.clone(),
            round_counter: record.round_counter,
            messages: record.messages,
            provider: self.provider.provider_id(),
            model: self.provider.model(),
            effort: self
                .provider
                .effort()
                .map(|e| format!("{e:?}").to_lowercase()),
            thinking: None,
            todos: record.todos.items,
            context_tokens: None,
            harness_state: Some(nuo_protocol::HarnessSnapshot {
                loop_status: nuo_protocol::LoopStatus::Idle,
                round_counter: record.round_counter,
                unattended: agent.unattended(),
                confined: agent.is_confined(),
                workspace_security: agent.workspace_security(),
                retry_pending: false,
                role: agent.active_role(),
                agent_name: agent.active_agent_name(),
                room: agent.room_config(),
                workspace: agent
                    .workspace_root()
                    .map(|p| p.to_string_lossy().to_string()),
            }),
            activity: None,
            provider_picker: Some(self.provider_picker.clone()),
            provider_keys: None,
            commands: Vec::new(),
            round_interrupts: Vec::new(),
            command_catalog: None,
            tool_display: agent.snapshot_tool_display(),
            watermark_seq: record.revision,
        };
        let lifecycle = Arc::new(RoundLifecycle::new());
        self.active = Some(ActiveLocalSession {
            thread_id: thread_id.clone(),
            session,
            agent,
            lifecycle,
        });
        if let Some(tx) = self.ui_tx.as_ref() {
            send_and_wake(
                tx,
                UiEvent::ProviderPickerLoaded(self.provider_picker.clone()),
                &self.on_wake,
            )
            .await;
            send_and_wake(
                tx,
                UiEvent::ThreadSubscribed {
                    thread_id: thread_id.clone(),
                },
                &self.on_wake,
            )
            .await;
            send_and_wake(
                tx,
                UiEvent::ThreadSnapshotLoaded(Box::new(snapshot)),
                &self.on_wake,
            )
            .await;
        }
    }
}

/// Resolve a local LLM provider from standard environment credentials, falling
/// back to [`NoProvider`] so the desktop workbench opens immediately even
/// without an API key configured.
fn resolve_local_provider() -> Arc<dyn Provider> {
    if let Ok(key) = std::env::var("ANTHROPIC_API_KEY")
        && !key.trim().is_empty()
    {
        let model = std::env::var("NUO_DESKTOP_MODEL")
            .ok()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "claude-sonnet-4-6".to_string());
        return Arc::new(AnthropicMessagesProvider::new(
            key,
            model,
            "https://api.anthropic.com/v1/messages",
        ));
    }
    if let Ok(key) = std::env::var("OPENAI_API_KEY")
        && !key.trim().is_empty()
    {
        let model = std::env::var("NUO_DESKTOP_MODEL")
            .ok()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "gpt-5.4".to_string());
        return Arc::new(OpenAiChatCompletionsProvider::new(key, model));
    }
    Arc::new(NoProvider)
}

/// Project the environment-resolved local provider into the shared
/// ProviderPickerSnapshot shape so the desktop model picker works identically
/// in monolithic and Wire modes.
fn build_provider_picker(provider: &Arc<dyn Provider>) -> ProviderPickerSnapshot {
    let provider_id = provider.provider_id();
    let model = provider.model();
    let is_no_provider = provider_id == nuo_protocol::unavailable::NO_PROVIDER_ID;
    let capabilities = provider.model_capabilities();
    let key_ready = !is_no_provider;
    let display_name = match provider_id.as_str() {
        "anthropic" => "Anthropic".to_string(),
        "openai" => "OpenAI".to_string(),
        "" => "Local".to_string(),
        other => other.to_string(),
    };
    let models = if model.trim().is_empty() || is_no_provider {
        Vec::new()
    } else {
        vec![model.clone()]
    };
    let model_info = if models.is_empty() {
        Vec::new()
    } else {
        vec![ProviderModelInfo {
            model: model.clone(),
            name: Some(model.clone()),
            protocol: String::new(),
            effort: None,
            thinking: None,
            effort_levels: Vec::new(),
            favorite: false,
            last_used_ms: None,
            vision: Some(capabilities.accepts_images()),
            context_window: capabilities.context_window,
            max_output_tokens: None,
            availability: None,
            availability_overridden: false,
            advertised: None,
            availability_stale: false,
        }]
    };
    let row = ProviderPickerRow {
        id: if is_no_provider {
            "local".to_string()
        } else {
            provider_id.clone()
        },
        name: if is_no_provider {
            "Local (no API key)".to_string()
        } else {
            display_name
        },
        model: if is_no_provider { String::new() } else { model },
        models,
        model_info,
        builtin: true,
        protocol: String::new(),
        base_url: String::new(),
        key_ready,
        provider: provider_id,
        headers: BTreeMap::new(),
        last_used_ms: None,
        auth: ConnectionAuth::Static,
    };
    ProviderPickerSnapshot {
        default_id: row.id.clone(),
        rows: vec![row],
        templates: Vec::new(),
    }
}

/// Local chat installs only the engine's session-local todo tool.
/// Adding a filesystem, process or external tool requires an explicit decision.
fn authorize_local(
    access: nuo_authorization::permission_policy::ToolAccess<'_>,
) -> nuo_authorization::permission_policy::Authorization {
    if access.tool == nuo_protocol::BuiltinTool::Todo.as_str()
        && access.safe_without_target
        && !access.one_off
    {
        nuo_authorization::permission_policy::Authorization::Allow
    } else {
        nuo_authorization::permission_policy::Authorization::Deny
    }
}

#[cfg(test)]
mod authorization_tests {
    use super::authorize_local;
    use nuo_authorization::permission_policy::{Authorization, ToolAccess};

    #[test]
    fn local_chat_does_not_inherit_server_grants_or_unattended_authority() {
        let mut access = ToolAccess {
            tool: "todo",
            unattended: false,
            safe_without_target: true,
            granted: false,
            one_off: false,
        };
        assert_eq!(authorize_local(access), Authorization::Allow);
        access.safe_without_target = false;
        assert_eq!(authorize_local(access), Authorization::Deny);
        access.tool = "execute_command";
        access.granted = true;
        access.unattended = true;
        assert_eq!(authorize_local(access), Authorization::Deny);
        access.safe_without_target = true;
        assert_eq!(authorize_local(access), Authorization::Deny);
    }
}
