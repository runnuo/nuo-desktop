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
        draft_id: Option<uuid::Uuid>,
    ) -> Result<(), String> {
        let ws = (!workspace.trim().is_empty()).then(|| PathBuf::from(workspace));
        let session = Arc::new(self.store.create(ws, title)?);
        let thread_id = session.id().await;
        self.activate_session(thread_id, session, draft_id).await;
        self.refresh_threads().await;
        Ok(())
    }

    pub async fn select_thread(&mut self, thread_id: String) -> Result<(), String> {
        let session = Arc::new(self.store.load(&thread_id)?);
        self.activate_session(thread_id, session, None).await;
        Ok(())
    }

    pub async fn delete_thread(&mut self, thread_id: String) -> Result<(), String> {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.thread_id == thread_id)
        {
            self.detach().await;
            self.active = None;
        }
        // The bridge acknowledges successful deletion for all transports.
        self.store.delete(&thread_id)
    }

    pub async fn send_prompt(&mut self, thread_id: &str, text: String) -> Result<(), String> {
        let Some(active) = self.active.as_ref().filter(|a| a.thread_id == thread_id) else {
            return Err("Thread is no longer active. Reopen it to send your message.".into());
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

    /// Change the in-process provider without restarting the session or
    /// writing its credentials to desktop settings, the environment or Wire.
    pub(super) async fn configure_provider(
        &mut self,
        provider: &str,
        model: &str,
        key: String,
    ) -> Result<(), String> {
        let provider = local_provider(provider, model, key)?;
        if let Some(active) = self.active.as_mut() {
            const BUSY: &str = "Wait for the current turn to finish before changing providers.";
            if active.lifecycle.is_running().await {
                return Err(BUSY.into());
            }
            // A cancelled round may still be unwinding. Only replace the
            // provider when the local session exclusively owns its agent.
            let agent = Arc::get_mut(&mut active.agent).ok_or(BUSY)?;
            agent.provider = Arc::clone(&provider);
            agent.set_variant_selection(Default::default());
            agent.clear_image_pause();
        }
        self.provider_picker = build_provider_picker(&provider);
        self.provider = provider;
        self.refresh_provider_picker().await;
        Ok(())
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

    pub async fn interrupt(&self, thread_id: &str) {
        if let Some(active) = self.active.as_ref().filter(|a| a.thread_id == thread_id) {
            active
                .lifecycle
                .record_interrupt(nuo_protocol::RoundInterruptReason::User);
            active.lifecycle.cancel_current().await;
        }
    }

    async fn detach(&self) {
        if let Some(active) = self.active.as_ref() {
            active.lifecycle.supersede();
            active.lifecycle.cancel_current().await;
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
        self.detach().await;
        self.active = None;
        if let Some(task) = self.pump_task.take() {
            task.abort();
        }
    }

    async fn activate_session(
        &mut self,
        thread_id: String,
        session: Arc<DesktopSession>,
        draft_id: Option<uuid::Uuid>,
    ) {
        self.detach().await;
        let role = super::data::ROLE;
        let identity = AgentIdentity {
            name: role.to_string(),
            mission: "You are Nuo Desktop's local assistant running in monolithic mode."
                .to_string(),
            directive: None,
        };
        let mut host = nuo_agent::KernelHost::none()
            .with_workspace(Arc::new(nuo_workspace::local::LocalWorkspace::default()))
            .with_tool_policy(authorize_local);
        if let Some(port) = super::data::Retrieval::load(&thread_id) {
            host = host.with_retrieval(port);
        }
        let agent = Arc::new(
            Agent::builder(Arc::clone(&self.provider), Vec::new(), identity)
                .with_host(host)
                .build(),
        );
        agent.set_active_role(Some(role.into()));
        let record = session.snapshot().await;
        // Bind the agent to this session's persisted root on both creation and resume.
        agent.set_permission_scope(role, record.workspace);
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
                    draft_id,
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
    let model = std::env::var("NUO_DESKTOP_MODEL").unwrap_or_default();
    for (id, variable) in [
        ("anthropic", "ANTHROPIC_API_KEY"),
        ("openai", "OPENAI_API_KEY"),
    ] {
        if let Ok(key) = std::env::var(variable)
            && let Ok(provider) = local_provider(id, &model, key)
        {
            return provider;
        }
    }
    Arc::new(NoProvider)
}

fn local_provider(id: &str, model: &str, key: String) -> Result<Arc<dyn Provider>, String> {
    let model = model.trim();
    if model.chars().any(char::is_control) {
        return Err("Enter a single model ID.".into());
    }
    let key = if key.trim().len() == key.len() {
        key
    } else {
        key.trim().to_owned()
    };
    if key.is_empty() {
        return Err("Enter an API key.".into());
    }
    if !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Enter a single API key without spaces or line breaks.".into());
    }
    let selected_model = |default: &str| {
        if model.is_empty() {
            default.to_owned()
        } else {
            model.to_owned()
        }
    };
    match id {
        "anthropic" => Ok(Arc::new(AnthropicMessagesProvider::new(
            key,
            selected_model("claude-sonnet-4-6"),
            "https://api.anthropic.com/v1/messages",
        ))),
        "openai" => Ok(Arc::new(OpenAiChatCompletionsProvider::new(
            key,
            selected_model("gpt-5.4"),
        ))),
        _ => Err("Choose OpenAI or Anthropic for Standalone mode.".into()),
    }
}

/// Project the local provider into the shared
/// ProviderPickerSnapshot shape so the desktop model picker works identically
/// in monolithic and Wire modes.
pub(crate) fn build_provider_picker(provider: &Arc<dyn Provider>) -> ProviderPickerSnapshot {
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
mod roundtrip;

#[cfg(test)]
mod provider_tests {
    use super::*;
    use crate::backend::bridge::UiSender;

    #[test]
    fn standalone_defaults_and_picker_do_not_expose_credentials() {
        let missing: Arc<dyn Provider> = Arc::new(NoProvider);
        let picker = build_provider_picker(&missing);
        assert_eq!(picker.rows[0].provider, NoProvider::ID);
        assert!(!picker.rows[0].key_ready);
        assert!(picker.rows[0].models.is_empty());

        for (id, default) in [("openai", "gpt-5.4"), ("anthropic", "claude-sonnet-4-6")] {
            let provider = local_provider(id, "  ", "private-test-key".into()).unwrap();
            let picker = build_provider_picker(&provider);
            assert_eq!(picker.rows[0].provider, id);
            assert_eq!(picker.rows[0].model, default);
            assert!(picker.rows[0].key_ready);
            assert!(!format!("{picker:?}").contains("private-test-key"));
        }
        assert!(local_provider("openai", "", "  ".into()).is_err());
        assert!(local_provider("anthropic", "", "a\nb".into()).is_err());
        assert!(local_provider("unknown", "", "test-key".into()).is_err());
    }

    #[tokio::test]
    async fn standalone_rebinds_only_while_idle_and_preserves_the_active_thread() {
        let tmp = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(tmp.path());
        let store = DesktopThreadStore::open_default();
        let (tx, mut rx) = UiSender::channel(16);
        let mut local = LocalOrchestrator::start(store, Some(tx), Arc::new(|| {})).await;
        local
            .configure_provider("anthropic", "", "test-key".into())
            .await
            .unwrap();
        local
            .create_thread(tmp.path().display().to_string(), None, None)
            .await
            .unwrap();
        let active = local.active.as_ref().unwrap();
        let id = active.thread_id.clone();
        let session = Arc::clone(&active.session);
        let lifecycle = Arc::clone(&active.lifecycle);
        let record = crate::platform::paths::threads_dir().join(format!("{id}.json"));
        let original = std::fs::read(&record).unwrap();
        let snapshot = std::iter::from_fn(|| rx.try_recv().ok())
            .find_map(|event| match event {
                UiEvent::ThreadSnapshotLoaded(snapshot) => Some(snapshot),
                _ => None,
            })
            .unwrap();
        assert_eq!(snapshot.provider, "anthropic");
        assert_eq!(snapshot.model, "claude-sonnet-4-6");
        assert_eq!(
            snapshot.provider_picker.unwrap().rows[0].model,
            snapshot.model
        );
        while rx.try_recv().is_ok() {}

        let round = lifecycle.begin().await;
        assert!(
            local
                .configure_provider("openai", "", "test-key".into())
                .await
                .is_err()
        );
        assert!(lifecycle.is_current(round.generation));
        assert!(!round.token.is_cancelled());
        assert_eq!(local.provider.provider_id(), "anthropic");
        assert!(rx.try_recv().is_err());
        local.interrupt("unrelated").await;
        assert!(!round.token.is_cancelled());
        local.interrupt(&id).await;
        assert!(round.token.is_cancelled());
        assert!(lifecycle.finish(round.generation).await);
        assert!(!lifecycle.is_running().await);

        local
            .configure_provider("openai", " my-model ", "private-test-key".into())
            .await
            .unwrap();
        let current = local.active.as_ref().unwrap();
        assert!(Arc::ptr_eq(&current.session, &session));
        assert!(Arc::ptr_eq(&current.lifecycle, &lifecycle));
        assert!(Arc::ptr_eq(&current.agent.provider, &local.provider));
        assert_eq!(current.agent.workspace_root().as_deref(), Some(tmp.path()));
        assert_eq!(current.agent.provider.model(), "my-model");
        assert!(
            matches!(rx.try_recv(), Ok(UiEvent::ProviderPickerLoaded(picker))
            if picker.rows[0].provider == "openai" && picker.rows[0].model == "my-model")
        );
        assert!(rx.try_recv().is_err());
        assert_eq!(std::fs::read(record).unwrap(), original);
        assert!(!crate::platform::paths::config_file().exists());
        local.shutdown().await;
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

#[cfg(test)]
mod data_tests {
    use super::*;
    use crate::{backend::data, platform::paths, state::StartupMode};
    use serde_json::json;
    use std::fs;

    #[tokio::test]
    async fn standalone_only_injects_authorized_data_for_the_active_thread() {
        let temp = tempfile::tempdir().unwrap();
        let _paths = paths::TestDesktopPathsGuard::install(temp.path());
        let dirs = paths::get();
        let store = DesktopThreadStore::open_default();
        let mut local = LocalOrchestrator::start(store, None, Arc::new(|| {})).await;
        local
            .create_thread(String::new(), None, None)
            .await
            .unwrap();
        let active = local.active.as_ref().unwrap();
        let id = active.thread_id.clone();
        let request = temp.path().join("input.json");
        let send = async |body: serde_json::Value| {
            fs::write(&request, body.to_string()).unwrap();
            data::run(
                StartupMode::Local,
                &["request".into(), request.to_str().unwrap().into()],
            )
            .await
        };
        send(json!({"kind":"documents","request":{"action":"put","scope":"default",
            "document":{"id":"rule","source":"policy.txt","text":"code PAPAYA718","readers":[{"session":id}]}}})).await.unwrap();
        assert!(
            active
                .agent
                .prepare_round_material(&id, "code")
                .await
                .evidence
                .is_none()
        );
        fs::create_dir_all(&dirs.config_dir).unwrap();
        fs::write(
            dirs.config_dir.join("retrieval.json"),
            r#"{"auto":true,"producers":["knowledge:default","artifacts"],"max_latency_ms":5000}"#,
        )
        .unwrap();
        local.select_thread(id.clone()).await.unwrap();
        let agent = local.active.as_ref().unwrap().agent.clone();
        assert_eq!(agent.active_role().as_deref(), Some("developer"));
        let ask = async |s: &str, q: &str| {
            agent
                .prepare_round_material(s, q)
                .await
                .evidence
                .unwrap_or_default()
        };
        assert!(ask(&id, "code").await.contains("PAPAYA718"));
        assert!(ask("another", "code").await.is_empty());
        agent.set_active_role(Some("other".into()));
        assert!(ask(&id, "code").await.is_empty());
        agent.set_active_role(Some("developer".into()));
        send(json!({"kind":"documents","request":{"action":"set_readers","scope":"default","id":"rule","readers":[]}})).await.unwrap();
        assert!(ask(&id, "code").await.is_empty());

        let path = temp.path().join("numbers");
        fs::write(&path, "42\n-3").unwrap();
        let reply = data::run(
            StartupMode::Local,
            &[
                "upload".into(),
                path.to_str().unwrap().into(),
                "text/plain".into(),
                "60".into(),
            ],
        )
        .await
        .unwrap();
        let artifact: serde_json::Value = serde_json::from_str(&reply).unwrap();
        let query = format!("artifact:{}", artifact["id"].as_str().unwrap());
        assert!(ask(&id, &query).await.is_empty());
        send(json!({"kind":"artifact","request":{"action":"grant","id":artifact["id"],"reader":{"role":"developer"}}})).await.unwrap();
        let evidence = ask(&id, &query).await;
        assert!(evidence.contains("integer_column") && evidence.contains("39"));
        agent.seed_permissions_from_config(
            &[],
            &[nuo_authorization::config::PermissionRuleConfig {
                tool: "*".into(),
                scope: "*".into(),
            }],
        );
        assert!(ask(&id, &query).await.is_empty());
        assert!(send(json!({"kind":"memory","request":{"action":"status","role":"developer","session":id}})).await.unwrap_err().contains("persistent role memory"));
        local.shutdown().await;
    }
}
