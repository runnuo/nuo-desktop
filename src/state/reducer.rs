//! Pure state transitions for `nuo-desktop` (`[INV-DESK-03]`).

use std::path::PathBuf;

use optics_ui::patterns::ToastLevel;

use crate::platform::config::RemoteProfile;
use crate::state::session_view::{ModelOption, message_matches, transcript_markdown};
use crate::state::settings::{
    AccentChoice, INSPECTOR_MAX, INSPECTOR_MIN, InspectorTab, SIDEBAR_MAX, SIDEBAR_MIN,
    SettingsTab, ThemeMode,
};
use crate::state::{
    AppState, BackendCmd, ConnectionState, ShellCommand, StartupMode, TabEntry, UiEvent, UserAction,
};
use nuo_protocol::{CommandResult, QueuedMessage, RoundEvent};

fn save_config(state: &AppState) -> BackendCmd {
    BackendCmd::SaveConfig(state.config_snapshot())
}

fn close_modals(state: &mut AppState) {
    state.show_model_picker = false;
    state.show_plugins_drawer = false;
    state.show_connection_panel = false;
    state.settings_open = false;
}

fn close_palette(state: &mut AppState) {
    state.palette.open = false;
    state.palette.query.set("");
}

fn find_match_count(state: &AppState) -> usize {
    let query = state.find.query.as_str();
    if query.trim().is_empty() {
        return 0;
    }
    state
        .session
        .messages
        .iter()
        .filter(|msg| message_matches(msg, &query))
        .count()
}

fn tab_title(state: &AppState, thread_id: &str) -> Option<String> {
    state
        .threads
        .iter()
        .find(|t| t.id == thread_id)
        .map(|t| t.title.clone())
}

// The active draft lives in the editor. Inactive drafts stay in memory only.
fn switch_editor(state: &mut AppState, next: Option<&str>) {
    if state.session.thread_id.as_deref() == next {
        return;
    }
    if let Some(id) = &state.session.thread_id {
        let draft = state.composer_buf.as_str();
        if !draft.is_empty() {
            state.drafts.insert(id.clone(), draft.into_owned());
        }
    }
    let draft = next
        .and_then(|id| state.drafts.remove(id))
        .unwrap_or_default();
    state.composer_buf.set(&draft);
    state.last_completion_draft.clear();
    state.completions.clear();
    state.find.current = 0;
    state.local_queue.clear();
}

fn reset_backend(state: &mut AppState) {
    state.setup_values.clear();
    state.setup_digest = None;
    state.setup_review = None;
    state.setup_id.set("");
    state.setup_prompt.set("");
    state.workflow_id.set("");
    state.workflow_review = None;
    state.workflow_history = None;
    state.workflow_export_verified_only = false;
    state.workflow_values.clear();
    state.distributions.clear();
    state.revisions.clear();
    state.bindings.clear();
    state.extension_result = None;
    state.threads.clear();
    state.pending_delete = None;
    state.drafts.clear();
    state.local_queue.clear();
    state.local_queue_paused = false;
    state.last_completion_draft.clear();
    state.composer_buf.set("");
    state.completions.clear();
    state.session.clear();
}

fn remove_tab_for_thread(state: &mut AppState, thread_id: &str) {
    state.tabs.closed.retain(|e| e.thread_id != thread_id);
    let Some(index) = state
        .tabs
        .open
        .iter()
        .position(|entry| entry.thread_id == thread_id)
    else {
        return;
    };
    state.tabs.open.remove(index);

    if state.tabs.open.is_empty() {
        state.tabs.active = 0;
    } else if index < state.tabs.active {
        state.tabs.active -= 1;
    } else if index == state.tabs.active {
        state.tabs.active = state.tabs.active.min(state.tabs.open.len() - 1);
    }
}

fn open_local_slash(state: &mut AppState, word: &str, args: &str) -> Option<Vec<BackendCmd>> {
    let cmd = match word {
        "new" => ShellCommand::NewThread,
        "settings" => ShellCommand::OpenSettings,
        "model" => ShellCommand::OpenModelPicker,
        "plugins" => ShellCommand::OpenPlugins,
        "connection" | "connect" => ShellCommand::OpenConnection,
        "theme" => ShellCommand::CycleTheme,
        "find" => ShellCommand::ToggleFind,
        "copy" => ShellCommand::CopyTranscript,
        "export" => ShellCommand::ExportTranscript,
        "sidebar" => ShellCommand::ToggleSidebar,
        "inspector" => ShellCommand::ToggleInspector,
        "queue" => ShellCommand::SelectInspector(InspectorTab::Queue),
        "tasks" | "todos" => ShellCommand::SelectInspector(InspectorTab::Todos),
        "help" => ShellCommand::OpenSettings,
        "agent" | "role" => {
            let role = args.trim();
            state.selected_role = (!role.is_empty()).then(|| role.to_string());
            state.status_message = Some(match &state.selected_role {
                Some(id) => format!("New thread agent set to '{id}'"),
                None => "New thread agent set to default (plain)".to_string(),
            });
            return Some(vec![save_config(state)]);
        }
        _ => return None,
    };
    if word == "help" {
        state.settings_tab = SettingsTab::Shortcuts;
    }
    state.composer_buf.set("");
    Some(apply_action(state, UserAction::RunCommand(cmd)))
}

fn normalize_model_search(state: &mut AppState) {
    if !state.show_model_picker {
        state.model_search_buf.set("");
    }
    state.completions.clear();
}

/// Fold one background [`UiEvent`] into [`AppState`], returning any follow-up
/// [`BackendCmd`]s to dispatch.
pub fn apply_event(state: &mut AppState, event: UiEvent) -> Vec<BackendCmd> {
    match event {
        UiEvent::Connecting { label } => {
            state.connection = ConnectionState::Connecting { label };
            state.status_message = None;
            Vec::new()
        }
        UiEvent::Connected { kind, endpoint } => {
            state.connection = ConnectionState::Ready { kind, endpoint };
            state.server_plugins_loading = true;
            state.status_message = Some(format!("Connected ({})", kind.label()));

            let mut cmds = vec![BackendCmd::RefreshPlugins, BackendCmd::RefreshThreads];
            if state.session.thread_id.is_none()
                && let Some(active) = state.tabs.active_entry()
            {
                let id = active.thread_id.clone();
                state.session.clear();
                state.session.thread_id = Some(id.clone());
                cmds.push(BackendCmd::SelectThread(id));
            }
            cmds
        }
        UiEvent::Disconnected => {
            state.connection = ConnectionState::Disconnected;
            state.server_plugins.clear();
            reset_backend(state);
            state.server_plugins_loading = false;
            state.status_message = Some("Disconnected".to_string());
            state.toast("Disconnected", ToastLevel::Warning);
            Vec::new()
        }
        UiEvent::ExtensionsLoaded(distributions, revisions, bindings) => {
            state.workflow_review = None;
            state.workflow_history = None;
            state.workflow_export_verified_only = false;
            state.workflow_values.clear();
            state.distributions = distributions;
            state.setup_review = None;
            state.revisions = revisions;
            state.bindings = bindings;
            state.extension_result = None;
            vec![]
        }
        UiEvent::ChangeReviewed(review) => {
            state.server_plugins_loading = false;
            state.workflow_values.clear();
            state.workflow_review = None;
            state.workflow_history = None;
            state.workflow_export_verified_only = false;
            if review.applied {
                state.toast(
                    format!(
                        "{:?} applied to {}",
                        review.request.operation, review.request.schedule
                    ),
                    ToastLevel::Success,
                );
                vec![BackendCmd::RefreshPlugins]
            } else {
                state.workflow_review = Some(review);
                vec![]
            }
        }
        UiEvent::WorkflowHistoryLoaded(response) => {
            state.server_plugins_loading = false;
            if let Some(export) = &response.export {
                state.toast(
                    format!("Filtered export ready ({} cycles)", export.cycles.len()),
                    ToastLevel::Success,
                );
            }
            state.workflow_history = Some(response);
            vec![]
        }
        UiEvent::WorkflowReviewed(review) => {
            state.server_plugins_loading = false;
            if review.applied {
                state.setup_values.clear();
                state.setup_digest = None;
                state.setup_review = None;
                state.toast(
                    format!(
                        "Created {}. Check readiness before running.",
                        review.request.schedule
                    ),
                    ToastLevel::Success,
                );
                vec![BackendCmd::RefreshPlugins]
            } else {
                state.setup_review = Some(review);
                vec![]
            }
        }
        UiEvent::ExtensionResult(view) => {
            state.server_plugins_loading = false;
            state.extension_result = Some(view);
            vec![]
        }
        UiEvent::PluginInventoryLoaded(entries) => {
            let count = entries.len() + state.distributions.len() + state.revisions.len();
            state.server_plugins = entries;
            state.server_plugins_loading = false;
            state.status_message = Some(format!("Loaded {count} server plugin(s)"));
            Vec::new()
        }
        UiEvent::PluginActionCompleted { summary, plugins } => {
            state.server_plugins = plugins;
            state.server_plugins_loading = false;
            state.status_message = Some(summary.clone());
            state.toast(summary, ToastLevel::Success);
            vec![BackendCmd::RefreshPlugins]
        }
        UiEvent::ThreadsLoaded(mut threads) => {
            threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
            state.threads = threads;
            state.tabs.retain_existing(&state.threads);
            // Inventory can arrive before Connected. It never establishes
            // a subscription or supplies the transcript.
            Vec::new()
        }
        UiEvent::ThreadUpserted(item) => {
            if let Some(existing) = state.threads.iter_mut().find(|t| t.id == item.id) {
                *existing = item.clone();
            } else {
                state.threads.push(item.clone());
            }
            state
                .threads
                .sort_by_key(|t| std::cmp::Reverse(t.updated_at));
            state.tabs.set_title(&item.id, &item.title);
            Vec::new()
        }
        UiEvent::ThreadRemoved(thread_id) => {
            if state.pending_delete.as_ref() == Some(&thread_id) {
                state.pending_delete = None;
            }
            state.drafts.remove(&thread_id);
            state.threads.retain(|t| t.id != thread_id);
            state.pinned_threads.retain(|id| id != &thread_id);
            remove_tab_for_thread(state, &thread_id);
            if state.session.thread_id.as_deref() == Some(thread_id.as_str()) {
                state.composer_buf.set("");
                state.session.clear();
                state.local_queue.clear();
                state.completions.clear();
                if let Some(id) = state.tabs.active_thread_id().map(str::to_owned) {
                    return apply_action(state, UserAction::SelectThread(id));
                }
            }
            state.status_message = Some(format!("Removed thread {thread_id}"));
            vec![save_config(state)]
        }
        UiEvent::ThreadSubscribed { thread_id } => {
            switch_editor(state, Some(&thread_id));
            let title = tab_title(state, &thread_id);
            state
                .tabs
                .focus(&thread_id, title.as_deref().or(Some(thread_id.as_str())));
            state.session.thread_id = Some(thread_id.clone());
            state
                .rename_title_buf
                .set(title.as_deref().unwrap_or(thread_id.as_str()));
            state.status_message = Some(format!("Attached to thread {thread_id}"));
            vec![save_config(state)]
        }
        UiEvent::ThreadSnapshotLoaded(snapshot) => {
            switch_editor(state, Some(&snapshot.thread_id));
            state.session.apply_snapshot(&snapshot);
            state.completions.clear();
            let mut cmds = Vec::new();
            if !state.is_local() {
                cmds.push(BackendCmd::QueueSnapshot {
                    thread_id: snapshot.thread_id.clone(),
                });
            }
            cmds
        }
        UiEvent::ProviderPickerLoaded(picker) => {
            state.session.available_models = ModelOption::from_picker(&picker);
            state.session.provider_picker = Some(picker);
            Vec::new()
        }
        UiEvent::ProviderSwitched { provider, model } => {
            state.session.provider = provider.clone();
            state.session.model = model.clone();
            state.show_model_picker = false;
            state.model_search_buf.set("");
            state.status_message = Some(format!("Switched model to {provider}/{model}"));
            state.toast(format!("Model: {provider}/{model}"), ToastLevel::Info);
            Vec::new()
        }
        UiEvent::ConversationCleared { thread_id } => {
            if state.session.thread_id.as_ref() != Some(&thread_id) {
                return Vec::new();
            }
            state.session.clear();
            state.session.thread_id = Some(thread_id.clone());
            state.tabs.focus(&thread_id, None);
            Vec::new()
        }
        UiEvent::RoundEventReceived { thread_id, event } => {
            if state.session.thread_id.as_deref() != Some(thread_id.as_str()) {
                return Vec::new();
            }
            let completed = matches!(
                event.as_ref(),
                RoundEvent::RoundCompleted(_)
                    | RoundEvent::RoundInterrupted(_)
                    | RoundEvent::Error(_)
            );
            let interrupted_mid_round = matches!(event.as_ref(), RoundEvent::RoundInterrupted(_));
            state.session.apply_round_event(&thread_id, &event);
            if let Some(prompt) = state.session.restore_prompt.take() {
                state.composer_buf.set(&prompt);
                state.status_message = Some("Unsent prompt restored to composer".to_string());
            }
            if let Some((text, is_fault)) = state.session.toast_notice.take() {
                state.toast(
                    text,
                    if is_fault {
                        ToastLevel::Warning
                    } else {
                        ToastLevel::Info
                    },
                );
            }
            if interrupted_mid_round {
                state.local_queue_paused = true;
            }
            if completed
                && state.is_local()
                && !state.local_queue_paused
                && let Some(next) = state.local_queue.first().cloned()
            {
                state.local_queue.remove(0);
                let display = next
                    .display_text
                    .clone()
                    .unwrap_or_else(|| next.text.clone());
                state.session.push_user_message(display);
                return vec![BackendCmd::SendPrompt {
                    thread_id,
                    text: next.text,
                }];
            }
            Vec::new()
        }
        UiEvent::StateDeltaUpdated { thread_id, delta } => {
            state.apply_state_delta(&thread_id, &delta);
            Vec::new()
        }
        UiEvent::ComposerCompletions {
            text,
            cursor,
            items,
        } => {
            let current = state.composer_buf.as_str();
            if current.as_ref() == text && cursor <= current.chars().count() + 1 {
                state.completions = items;
            }
            Vec::new()
        }
        UiEvent::ClipboardCopied(summary) => {
            state.status_message = Some(summary.clone());
            state.toast(summary, ToastLevel::Success);
            Vec::new()
        }
        UiEvent::StatusUpdated(summary) => {
            state.status_message = Some(summary.clone());
            state.toast(summary, ToastLevel::Info);
            Vec::new()
        }
        UiEvent::BackendError(err) => {
            state.server_plugins_loading = false;
            state.status_message = Some(err.clone());
            state.toast(err.clone(), ToastLevel::Error);
            if !matches!(state.connection, ConnectionState::Ready { .. }) {
                state.connection = ConnectionState::Error(err);
            }
            Vec::new()
        }
    }
}

/// Fold one UI [`UserAction`] into [`AppState`], returning the [`BackendCmd`]s
/// required to carry it out.
pub fn apply_action(state: &mut AppState, action: UserAction) -> Vec<BackendCmd> {
    if state.pending_delete.is_some()
        && !matches!(
            action,
            UserAction::ConfirmDelete | UserAction::CloseTopOverlay
        )
    {
        return Vec::new();
    }
    match action {
        UserAction::SwitchLocal => {
            state.connection = ConnectionState::Connecting {
                label: "Starting local workbench".to_string(),
            };
            state.server_plugins.clear();
            reset_backend(state);
            state.server_plugins_loading = false;
            state.status_message = None;
            state.local_queue.clear();
            state.tabs = Default::default();
            vec![BackendCmd::Connect(StartupMode::Local)]
        }
        UserAction::SwitchLocalDaemon => {
            state.connection = ConnectionState::Connecting {
                label: "Connecting to local nuo-server".to_string(),
            };
            state.server_plugins.clear();
            reset_backend(state);
            state.server_plugins_loading = false;
            state.status_message = None;
            state.local_queue.clear();
            state.tabs = Default::default();
            vec![BackendCmd::Connect(StartupMode::LocalDaemon)]
        }
        UserAction::SwitchRemote { url, token } => {
            let trimmed = url.trim().to_string();
            if trimmed.is_empty() {
                state.status_message = Some("Remote URL cannot be empty".to_string());
                return Vec::new();
            }
            state.connection = ConnectionState::Connecting {
                label: format!("Connecting to {trimmed}"),
            };
            state.server_plugins.clear();
            reset_backend(state);
            state.server_plugins_loading = false;
            state.status_message = None;
            state.local_queue.clear();
            state.tabs = Default::default();
            let clean_token = token
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            vec![BackendCmd::Connect(StartupMode::Remote {
                url: trimmed,
                token: clean_token,
            })]
        }
        UserAction::ManageWorkflow(request) => {
            if state.server_plugins_loading
                || state.active_kind() != Some(crate::state::ActiveBackendKind::LocalDaemon)
            {
                return vec![];
            }
            if request.confirm.is_some()
                && !state.workflow_review.as_ref().is_some_and(|review| {
                    let mut expected = review.request.clone();
                    expected.confirm.clone_from(&review.confirm);
                    request == expected
                })
            {
                return vec![];
            }
            // Keep the editable form on validation errors. Retire a confirmation
            // immediately because the server may apply it even if the reply is lost.
            if request.confirm.is_some() {
                state.workflow_review = None;
            }
            state.server_plugins_loading = true;
            vec![BackendCmd::ManageWorkflow(request)]
        }
        UserAction::QueryWorkflowHistory(request) => {
            if state.server_plugins_loading
                || state.active_kind() != Some(crate::state::ActiveBackendKind::LocalDaemon)
            {
                return vec![];
            }
            state.server_plugins_loading = true;
            vec![BackendCmd::QueryWorkflowHistory(request)]
        }
        UserAction::SetupWorkflow(request) => {
            if state.server_plugins_loading
                || state.active_kind() != Some(crate::state::ActiveBackendKind::LocalDaemon)
                || state.session.thread_id.as_ref() != Some(&request.session)
                || state.setup_digest.as_ref() != Some(&request.digest)
                || !state
                    .revisions
                    .iter()
                    .any(|r| r.digest == request.digest && r.manifest.setup_trigger().is_some())
            {
                return vec![];
            }
            if request.confirm.is_some()
                && !state.setup_review.as_ref().is_some_and(|r| {
                    let mut expected = r.request.clone();
                    expected.confirm.clone_from(&r.confirm);
                    request == expected
                })
            {
                return vec![];
            }
            state.setup_review = None;
            state.server_plugins_loading = true;
            vec![BackendCmd::SetupWorkflow(request)]
        }
        UserAction::InvokeExtension(invocation) => {
            if state.server_plugins_loading {
                return vec![];
            }
            let Some(binding) = state.bindings.iter_mut().find(|b| {
                b.schedule == invocation.schedule && b.revision.digest == invocation.digest
            }) else {
                return vec![];
            };
            let Some(operation) = binding
                .available()
                .find(|a| a.id == invocation.action)
                .map(|a| a.operation)
            else {
                return vec![];
            };
            let trigger = operation == nuo_protocol::plugin::bundle::Operation::Trigger;
            if trigger != invocation.event_id.is_some() {
                return vec![];
            }
            if trigger {
                if binding
                    .runtime
                    .as_ref()
                    .is_some_and(|r| r.signal_pending == Some(true))
                {
                    return vec![];
                }
                // Each click creates a distinct event. Require a fresh snapshot
                // even if the reply is lost after the server accepted it.
                binding.can_trigger = false;
            }
            state.server_plugins_loading = true;
            state.extension_result = None;
            vec![BackendCmd::InvokeExtension(invocation)]
        }
        UserAction::RefreshPlugins => {
            if matches!(state.connection, ConnectionState::Ready { .. }) {
                state.server_plugins_loading = true;
                vec![BackendCmd::RefreshPlugins]
            } else {
                Vec::new()
            }
        }
        UserAction::ApprovePlugin { kind, id } => {
            state.server_plugins_loading = true;
            vec![BackendCmd::ApprovePlugin { kind, id }]
        }
        UserAction::RevokePlugin { kind, id } => {
            state.server_plugins_loading = true;
            vec![BackendCmd::RevokePlugin { kind, id }]
        }
        UserAction::ReloadPlugins(kind) => {
            state.server_plugins_loading = true;
            vec![BackendCmd::ReloadPlugins(kind)]
        }
        UserAction::ActivateMember { digest, group, id } => {
            state.server_plugins_loading = true;
            vec![BackendCmd::ActivateMember { digest, group, id }]
        }
        UserAction::RemoveDistribution(digest) => {
            state.server_plugins_loading = true;
            vec![BackendCmd::RemoveDistribution(digest)]
        }
        UserAction::InstallPlugin { source } => {
            if source.trim().is_empty() {
                return Vec::new();
            }
            state.server_plugins_loading = true;
            vec![BackendCmd::InstallPlugin { source }]
        }
        UserAction::UninstallPlugin { kind, id } => {
            state.server_plugins_loading = true;
            vec![BackendCmd::UninstallPlugin { kind, id }]
        }
        UserAction::SaveRemoteProfile { name, url, token } => {
            let clean_name = name.trim().to_string();
            let clean_url = url.trim().to_string();
            if clean_name.is_empty() || clean_url.is_empty() {
                state.status_message = Some("Profile name and URL are required".to_string());
                return Vec::new();
            }
            let clean_token = token
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            let profile = RemoteProfile {
                name: clean_name.clone(),
                url: clean_url,
                token: clean_token,
            };
            if let Some(existing) = state.profiles.iter_mut().find(|p| p.name == clean_name) {
                *existing = profile;
            } else {
                state.profiles.push(profile);
            }
            state.remote_name_buf.set("");
            state.status_message = Some(format!("Saved profile '{clean_name}'"));
            state.toast(format!("Saved profile '{clean_name}'"), ToastLevel::Success);
            vec![save_config(state)]
        }
        UserAction::DeleteRemoteProfile(name) => {
            state.profiles.retain(|p| p.name != name);
            state.status_message = Some(format!("Deleted profile '{name}'"));
            state.toast(format!("Deleted profile '{name}'"), ToastLevel::Info);
            vec![save_config(state)]
        }
        UserAction::CycleTheme => {
            state.theme_mode = state.theme_mode.cycle();
            state.status_message = Some(state.theme_mode.label().to_string());
            vec![save_config(state)]
        }
        UserAction::SetThemeMode(mode) => {
            state.theme_mode = mode;
            state.status_message = Some(mode.label().to_string());
            vec![save_config(state)]
        }
        UserAction::SetAccent(accent) => {
            state.accent = accent;
            state.status_message = Some(format!("Accent: {}", accent.label()));
            vec![save_config(state)]
        }
        UserAction::SetReducedMotion(enabled) => {
            state.reduced_motion = enabled;
            state.status_message = Some(if enabled {
                "Reduced motion enabled".to_string()
            } else {
                "Reduced motion disabled".to_string()
            });
            vec![save_config(state)]
        }
        UserAction::SetTextScale(scale) => {
            state.text_scale = if scale.is_finite() {
                scale.clamp(0.85, 1.5)
            } else {
                1.0
            };
            vec![save_config(state)]
        }
        UserAction::RefreshThreads => {
            if matches!(state.connection, ConnectionState::Ready { .. }) {
                vec![BackendCmd::RefreshThreads]
            } else {
                Vec::new()
            }
        }
        UserAction::CreateThread => {
            if !matches!(state.connection, ConnectionState::Ready { .. }) {
                state.show_connection_panel = true;
                return Vec::new();
            }
            switch_editor(state, None);
            state.session.clear();
            state.find.open = false;
            let project = state.workspace_path.display().to_string();
            let role = state.selected_role.clone();
            vec![BackendCmd::CreateThread { project, role }]
        }
        UserAction::SelectThread(thread_id) => {
            switch_editor(state, Some(&thread_id));
            let title = tab_title(state, &thread_id);
            let already_active = state.session.thread_id.as_deref() == Some(thread_id.as_str());
            state
                .tabs
                .focus(&thread_id, title.as_deref().or(Some(thread_id.as_str())));
            if already_active {
                state.find.current = 0;
                return vec![save_config(state)];
            }
            state.session.clear();
            state.session.thread_id = Some(thread_id.clone());
            state
                .rename_title_buf
                .set(title.as_deref().unwrap_or(thread_id.as_str()));
            vec![BackendCmd::SelectThread(thread_id), save_config(state)]
        }
        UserAction::RequestDelete(id) => {
            if state.threads.iter().any(|t| t.id == id) {
                state.pending_delete = Some(id);
            }
            Vec::new()
        }
        UserAction::ConfirmDelete => state
            .pending_delete
            .take()
            .filter(|id| state.threads.iter().any(|t| &t.id == id))
            .map(BackendCmd::DeleteThread)
            .into_iter()
            .collect(),
        UserAction::SetWorkspace(path) => {
            if !path.trim().is_empty() {
                state.workspace_path = PathBuf::from(path.trim());
                state.status_message = Some(format!(
                    "Workspace set to {}",
                    state.workspace_path.display()
                ));
                state.toast(
                    format!("Workspace: {}", state.workspace_path.display()),
                    ToastLevel::Info,
                );
                return vec![save_config(state)];
            }
            Vec::new()
        }
        UserAction::SendPrompt(raw) => {
            let text = raw.trim().to_string();
            if text.is_empty() {
                return Vec::new();
            }
            let Some(thread_id) = state.session.thread_id.clone() else {
                state.status_message =
                    Some("Create or select a thread before sending a message".to_string());
                return Vec::new();
            };
            if let Some(rest) = text.strip_prefix('/') {
                let mut parts = rest.splitn(2, char::is_whitespace);
                let word = parts.next().unwrap_or("").trim();
                let args = parts.next().unwrap_or("").trim();
                if let Some(cmds) = open_local_slash(state, word, args) {
                    return cmds;
                }
                if state.is_local() {
                    state.status_message = Some(format!("Unknown local command: /{word}"));
                    state.toast(
                        format!("Unknown local command: /{word}"),
                        ToastLevel::Warning,
                    );
                    return Vec::new();
                }
                state.composer_buf.set("");
                state.completions.clear();
                state.status_message = Some(format!("Running /{word}"));
                return vec![BackendCmd::SlashCommand {
                    thread_id,
                    text: text.clone(),
                }];
            }
            state.completions.clear();
            if state.session.is_streaming {
                state.composer_buf.set("");
                if state.is_local() {
                    state.local_queue.push(QueuedMessage {
                        id: uuid::Uuid::new_v4().to_string(),
                        text,
                        display_text: None,
                        images: Vec::new(),
                        sent_at_ms: None,
                    });
                    state.status_message = Some("Queued follow-up".to_string());
                    state.toast("Queued follow-up", ToastLevel::Info);
                    return Vec::new();
                }
                state.status_message = Some("Queued follow-up".to_string());
                return vec![BackendCmd::FollowUp { thread_id, text }];
            }
            state.composer_buf.set("");
            state.session.push_user_message(text.clone());
            vec![BackendCmd::SendPrompt { thread_id, text }]
        }
        UserAction::InterruptRound => {
            let Some(thread_id) = state.session.thread_id.clone() else {
                return Vec::new();
            };
            vec![BackendCmd::Interrupt { thread_id }]
        }
        UserAction::ResolvePermission {
            thread_id,
            request_id,
            decision,
        } => {
            state.session.pending_permission = None;
            vec![BackendCmd::ResolvePermission {
                thread_id,
                request_id,
                decision,
            }]
        }
        UserAction::ToggleQuestionOption {
            question_idx,
            option_label,
            multi_select,
        } => {
            if let Some(pending) = state.session.pending_question.as_mut()
                && let Some(slot) = pending.selected.get_mut(question_idx)
            {
                if multi_select {
                    if let Some(pos) = slot.iter().position(|x| x == &option_label) {
                        slot.remove(pos);
                    } else {
                        slot.push(option_label);
                    }
                } else {
                    slot.clear();
                    slot.push(option_label);
                }
            }
            Vec::new()
        }
        UserAction::SubmitQuestion => {
            let Some(pending) = state.session.pending_question.take() else {
                return Vec::new();
            };
            vec![BackendCmd::AnswerQuestion {
                thread_id: pending.thread_id,
                request_id: pending.request.id,
                answers: pending.selected,
            }]
        }
        UserAction::SelectRole(role) => {
            state.selected_role = role.clone();
            state.status_message = Some(match role {
                Some(id) => format!("New thread agent set to '{id}'"),
                None => "New thread agent set to default (plain)".to_string(),
            });
            vec![save_config(state)]
        }
        UserAction::SwitchModel { provider, model } => {
            let Some(thread_id) = state.session.thread_id.clone() else {
                state.status_message = Some("Open a thread before switching model".to_string());
                return Vec::new();
            };
            state.show_model_picker = false;
            state.model_search_buf.set("");
            vec![BackendCmd::SwitchModel {
                thread_id,
                provider,
                model,
            }]
        }
        UserAction::OpenModelPicker => {
            close_modals(state);
            close_palette(state);
            state.show_model_picker = true;
            normalize_model_search(state);
            Vec::new()
        }
        UserAction::CloseModelPicker => {
            state.show_model_picker = false;
            normalize_model_search(state);
            Vec::new()
        }
        UserAction::ToggleFavorite(model) => {
            for opt in &mut state.session.available_models {
                if opt.model == model {
                    opt.favorite = !opt.favorite;
                }
            }
            vec![BackendCmd::ToggleFavorite { model }]
        }
        UserAction::RefreshProviderModels => {
            state.status_message = Some("Refreshing provider models…".to_string());
            vec![BackendCmd::RefreshProviderModels]
        }
        UserAction::SubmitStdin(text) => {
            let Some(pending) = state.session.pending_stdin.take() else {
                return Vec::new();
            };
            state.stdin_reply_buf.set("");
            vec![BackendCmd::ReplyStdin {
                thread_id: pending.thread_id,
                request_id: pending.request.id,
                text,
            }]
        }
        UserAction::CancelStdin => {
            let Some(pending) = state.session.pending_stdin.take() else {
                return Vec::new();
            };
            state.stdin_reply_buf.set("");
            vec![BackendCmd::ReplyStdin {
                thread_id: pending.thread_id,
                request_id: pending.request.id,
                text: String::new(),
            }]
        }
        UserAction::ToggleReasoning { msg_idx } => {
            match msg_idx {
                Some(idx) => {
                    if let Some(msg) = state.session.messages.get_mut(idx) {
                        msg.reasoning_expanded = !msg.reasoning_expanded;
                    }
                }
                None => {
                    state.session.streaming_reasoning_expanded =
                        !state.session.streaming_reasoning_expanded;
                }
            }
            Vec::new()
        }
        UserAction::SetToolCardExpanded { tool_id, expanded } => {
            state
                .session
                .ui_view_state
                .set_card_expanded(tool_id, expanded);
            Vec::new()
        }
        UserAction::ToggleUiNode { key, default_open } => {
            state.session.ui_view_state.toggle_open(key, default_open);
            Vec::new()
        }
        UserAction::SelectUiTab { key, index } => {
            state.session.ui_view_state.select_tab(key, index);
            Vec::new()
        }
        UserAction::CopyText(text) => vec![BackendCmd::CopyToClipboard(text)],
        UserAction::CopyTranscript => {
            let title = state
                .session
                .thread_id
                .as_deref()
                .and_then(|id| tab_title(state, id))
                .unwrap_or_else(|| "Nuo Desktop transcript".to_string());
            let text = transcript_markdown(&title, &state.session);
            vec![BackendCmd::CopyToClipboard(text)]
        }
        UserAction::ExportTranscript => {
            state.pending_export = true;
            Vec::new()
        }
        UserAction::ExportTranscriptTo { path, content } => {
            state.status_message = Some(format!("Exporting transcript to {path}"));
            vec![BackendCmd::ExportTranscript { path, content }]
        }
        UserAction::RequestCompletion { text, cursor } => {
            if state.is_local() {
                return Vec::new();
            }
            let request_id = state.next_completion_request;
            state.next_completion_request = state.next_completion_request.saturating_add(1);
            vec![BackendCmd::CompleteComposer {
                thread_id: state.session.thread_id.clone(),
                request_id,
                text,
                cursor,
            }]
        }
        UserAction::RenameThread { id, title } => {
            let trimmed = title.trim().to_string();
            if trimmed.is_empty() {
                state.status_message = Some("Thread title cannot be empty".to_string());
                return Vec::new();
            }
            state.tabs.set_title(&id, &trimmed);
            state.status_message = Some(format!("Renamed thread to '{trimmed}'"));
            state.toast("Renamed session", ToastLevel::Success);
            vec![BackendCmd::RenameThread {
                id,
                title: Some(trimmed),
            }]
        }
        UserAction::ResetLayout => {
            state.reset_layout_defaults();
            state.status_message = Some("Layout reset to defaults".to_string());
            vec![save_config(state)]
        }
        UserAction::TogglePluginsDrawer => {
            let next = !state.show_plugins_drawer;
            close_modals(state);
            state.show_plugins_drawer = next;
            Vec::new()
        }
        UserAction::ToggleConnectionPanel => {
            let next = !state.show_connection_panel;
            close_modals(state);
            state.show_connection_panel = next;
            Vec::new()
        }
        UserAction::Disconnect => {
            state.server_plugins_loading = false;
            vec![BackendCmd::Disconnect]
        }
        UserAction::ToggleSidebar => {
            state.sidebar_open =
                !state.sidebar_open || (state.rails_compete && state.prefer_inspector);
            state.prefer_inspector = false;
            vec![save_config(state)]
        }
        UserAction::ToggleInspector => {
            state.inspector_open =
                !state.inspector_open || (state.rails_compete && !state.prefer_inspector);
            state.prefer_inspector = true;
            vec![save_config(state)]
        }
        UserAction::ToggleTodos => {
            state.todos_expanded = !state.todos_expanded;
            Vec::new()
        }
        UserAction::SelectInspectorTab(tab) => {
            state.prefer_inspector = true;
            state.inspector_tab = tab;
            state.inspector_open = true;
            vec![save_config(state)]
        }
        UserAction::SetSidebarWidth(width) => {
            let next = width.clamp(SIDEBAR_MIN, SIDEBAR_MAX);
            let changed = (state.sidebar_width - next).abs() >= 0.5;
            state.sidebar_width = next;
            if changed {
                vec![save_config(state)]
            } else {
                Vec::new()
            }
        }
        UserAction::SetInspectorWidth(width) => {
            let next = width.clamp(INSPECTOR_MIN, INSPECTOR_MAX);
            let changed = (state.inspector_width - next).abs() >= 0.5;
            state.inspector_width = next;
            if changed {
                vec![save_config(state)]
            } else {
                Vec::new()
            }
        }
        UserAction::OpenPalette => {
            close_modals(state);
            state.palette.open = true;
            state.palette.query.set("");
            state.completions.clear();
            Vec::new()
        }
        UserAction::RunCommand(command) => {
            close_palette(state);
            match command {
                ShellCommand::NewThread => apply_action(state, UserAction::CreateThread),
                ShellCommand::RefreshThreads => apply_action(state, UserAction::RefreshThreads),
                ShellCommand::ToggleSidebar => apply_action(state, UserAction::ToggleSidebar),
                ShellCommand::ToggleInspector => apply_action(state, UserAction::ToggleInspector),
                ShellCommand::OpenSettings => apply_action(state, UserAction::OpenSettings),
                ShellCommand::OpenModelPicker => apply_action(state, UserAction::OpenModelPicker),
                ShellCommand::OpenConnection => {
                    apply_action(state, UserAction::ToggleConnectionPanel)
                }
                ShellCommand::OpenPlugins => apply_action(state, UserAction::TogglePluginsDrawer),
                ShellCommand::ToggleFind => apply_action(state, UserAction::ToggleFind),
                ShellCommand::CopyTranscript => apply_action(state, UserAction::CopyTranscript),
                ShellCommand::ExportTranscript => apply_action(state, UserAction::ExportTranscript),
                ShellCommand::InterruptRound => apply_action(state, UserAction::InterruptRound),
                ShellCommand::CloseTab => {
                    let idx = state.tabs.active;
                    apply_action(state, UserAction::TabClose(idx))
                }
                ShellCommand::ReopenClosedTab => apply_action(state, UserAction::TabReopen),
                ShellCommand::CycleTheme => apply_action(state, UserAction::CycleTheme),
                ShellCommand::SelectTheme(mode) => {
                    apply_action(state, UserAction::SetThemeMode(mode))
                }
                ShellCommand::SelectAccent(accent) => {
                    apply_action(state, UserAction::SetAccent(accent))
                }
                ShellCommand::SelectInspector(tab) => {
                    apply_action(state, UserAction::SelectInspectorTab(tab))
                }
                ShellCommand::OpenThread { id, .. } => {
                    apply_action(state, UserAction::SelectThread(id))
                }
            }
        }
        UserAction::OpenSettings => {
            close_modals(state);
            close_palette(state);
            state.settings_open = true;
            Vec::new()
        }
        UserAction::CloseSettings => {
            state.settings_open = false;
            Vec::new()
        }
        UserAction::SelectSettingsTab(tab) => {
            state.settings_tab = tab;
            state.settings_open = true;
            Vec::new()
        }
        UserAction::ToggleFind => {
            state.find.open = !state.find.open;
            if !state.find.open {
                state.find.current = 0;
            }
            Vec::new()
        }
        UserAction::CloseFind => {
            state.find.open = false;
            state.find.current = 0;
            Vec::new()
        }
        UserAction::NextFindMatch => {
            let count = find_match_count(state);
            if count > 0 {
                state.find.current = (state.find.current + 1) % count;
            }
            Vec::new()
        }
        UserAction::PrevFindMatch => {
            let count = find_match_count(state);
            if count > 0 {
                state.find.current = if state.find.current == 0 {
                    count - 1
                } else {
                    state.find.current - 1
                };
            }
            Vec::new()
        }
        UserAction::TabSelect(index) => {
            if index >= state.tabs.open.len() {
                return Vec::new();
            }
            if index == state.tabs.active
                && state.session.thread_id.as_deref()
                    == Some(state.tabs.open[index].thread_id.as_str())
            {
                return Vec::new();
            }
            let thread_id = state.tabs.open[index].thread_id.clone();
            apply_action(state, UserAction::SelectThread(thread_id))
        }
        UserAction::TabClose(index) => {
            let closing_current = index == state.tabs.active;
            let next = state.tabs.close(index);
            if closing_current {
                if let Some(id) = next {
                    return apply_action(state, UserAction::SelectThread(id));
                }
                switch_editor(state, None);
                state.session.clear();
                return vec![BackendCmd::UnsubscribeThread, save_config(state)];
            }
            vec![save_config(state)]
        }
        UserAction::TabMove(from, to) => {
            state.tabs.move_tab(from, to);
            vec![save_config(state)]
        }
        UserAction::TabNew => apply_action(state, UserAction::CreateThread),
        UserAction::TabReopen => {
            if let Some(TabEntry {
                thread_id,
                title: _,
            }) = state.tabs.reopen()
            {
                return apply_action(state, UserAction::SelectThread(thread_id));
            }
            Vec::new()
        }
        UserAction::TogglePinThread(thread_id) => {
            state.toggle_pin(&thread_id);
            let pinned = state.is_pinned(&thread_id);
            state.status_message = Some(if pinned {
                "Pinned thread".to_string()
            } else {
                "Unpinned thread".to_string()
            });
            vec![save_config(state)]
        }
        UserAction::ToggleQueuePaused => {
            if state.is_local() {
                state.local_queue_paused = !state.local_queue_paused;
                state.status_message = Some(if state.local_queue_paused {
                    "Follow-up queue paused".to_string()
                } else {
                    "Follow-up queue resumed".to_string()
                });
                Vec::new()
            } else {
                let Some(thread_id) = state.session.thread_id.clone() else {
                    return Vec::new();
                };
                let paused = !state.session.queue_paused;
                state.session.queue_paused = paused;
                vec![BackendCmd::SetQueuePaused { thread_id, paused }]
            }
        }
        UserAction::RemoveQueued(input_id) => {
            if state.is_local() {
                state.local_queue.retain(|item| item.id != input_id);
                Vec::new()
            } else {
                let Some(thread_id) = state.session.thread_id.clone() else {
                    return Vec::new();
                };
                state.session.queue.retain(|item| item.id != input_id);
                vec![BackendCmd::RemoveQueued {
                    thread_id,
                    input_id,
                }]
            }
        }
        UserAction::ClearQueue => {
            if state.is_local() {
                state.local_queue.clear();
                Vec::new()
            } else {
                let Some(thread_id) = state.session.thread_id.clone() else {
                    return Vec::new();
                };
                state.session.queue.clear();
                vec![BackendCmd::ClearQueue { thread_id }]
            }
        }
        UserAction::CloseTopOverlay => {
            if state.pending_delete.take().is_some() {
                return Vec::new();
            }
            if state.palette.open {
                close_palette(state);
            } else if state.show_model_picker {
                state.show_model_picker = false;
                normalize_model_search(state);
            } else if state.settings_open {
                state.settings_open = false;
            } else if state.show_connection_panel {
                state.show_connection_panel = false;
            } else if state.show_plugins_drawer {
                state.show_plugins_drawer = false;
            } else if state.find.open {
                state.find.open = false;
                state.find.current = 0;
            } else {
                state.completions.clear();
            }
            Vec::new()
        }
    }
}

/// Build a palette command table from current state.
pub fn palette_commands(state: &AppState) -> Vec<ShellCommand> {
    let mut commands = vec![
        ShellCommand::NewThread,
        ShellCommand::OpenModelPicker,
        ShellCommand::OpenSettings,
        ShellCommand::OpenConnection,
        ShellCommand::OpenPlugins,
        ShellCommand::ToggleSidebar,
        ShellCommand::ToggleInspector,
        ShellCommand::ToggleFind,
        ShellCommand::CopyTranscript,
        ShellCommand::ExportTranscript,
        ShellCommand::RefreshThreads,
        ShellCommand::CycleTheme,
        ShellCommand::SelectTheme(ThemeMode::Dark),
        ShellCommand::SelectTheme(ThemeMode::Light),
        ShellCommand::SelectTheme(ThemeMode::System),
        ShellCommand::SelectAccent(AccentChoice::Blue),
        ShellCommand::SelectAccent(AccentChoice::Violet),
        ShellCommand::SelectAccent(AccentChoice::Emerald),
        ShellCommand::SelectAccent(AccentChoice::Amber),
        ShellCommand::SelectAccent(AccentChoice::Rose),
        ShellCommand::SelectInspector(InspectorTab::Todos),
        ShellCommand::SelectInspector(InspectorTab::Queue),
        ShellCommand::SelectInspector(InspectorTab::Thread),
        ShellCommand::SelectInspector(InspectorTab::Plugins),
        ShellCommand::CloseTab,
        ShellCommand::ReopenClosedTab,
    ];
    if state.session.is_streaming {
        commands.insert(0, ShellCommand::InterruptRound);
    }
    for thread in &state.threads {
        if state.session.thread_id.as_deref() != Some(thread.id.as_str()) {
            let project = std::path::Path::new(&thread.workspace)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Workspace");
            commands.push(ShellCommand::OpenThread {
                id: thread.id.clone(),
                label: format!("{} · {project}", thread.title),
            });
        }
    }
    commands
}

/// Compute the command descriptor for a completed command record for rendering.
pub fn command_result_summary(record: &nuo_protocol::CommandRecord) -> String {
    match &record.result {
        Some(CommandResult::Ack { title, detail }) => {
            if let Some(detail) = detail
                && !detail.is_empty()
            {
                format!("{title}\n{}", detail.join("\n"))
            } else {
                title.clone()
            }
        }
        Some(result) => result.to_text(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ActiveBackendKind;
    use nuo_protocol::ThreadSnapshot;

    fn ready_state(kind: ActiveBackendKind) -> AppState {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = ConnectionState::Ready {
            kind,
            endpoint: "test".into(),
        };
        state
    }

    #[test]
    fn management_is_local_and_requires_a_review_before_confirmation() {
        use nuo_protocol::plugin::management::{Change, WorkflowChange};
        let mut request = WorkflowChange {
            schedule: "survey".into(),
            operation: Change::Pause,
            values: Default::default(),
            confirm: None,
        };
        let action = UserAction::ManageWorkflow(request.clone());
        let mut remote = ready_state(ActiveBackendKind::Remote);
        assert!(apply_action(&mut remote, action.clone()).is_empty());
        let mut local = ready_state(ActiveBackendKind::LocalDaemon);
        request.confirm = Some("unreviewed".into());
        assert!(apply_action(&mut local, UserAction::ManageWorkflow(request.clone())).is_empty());
        request.confirm = None;
        assert_eq!(
            apply_action(&mut local, action.clone()),
            vec![BackendCmd::ManageWorkflow(request)]
        );
        assert!(apply_action(&mut local, action).is_empty());
        local.workflow_id.set("survey");
        reset_backend(&mut local);
        assert!(local.workflow_id.as_str().is_empty());
    }

    #[test]
    fn workflow_history_query_is_local_only_and_clears_on_reset() {
        use nuo_protocol::plugin::history::{HistoryOperation, HistoryQuery};
        let query = HistoryQuery {
            schedule: "survey".into(),
            operation: HistoryOperation::Diff {
                from_cycle: None,
                to_cycle: None,
            },
        };
        let action = UserAction::QueryWorkflowHistory(query.clone());
        let mut remote = ready_state(ActiveBackendKind::Remote);
        assert!(apply_action(&mut remote, action.clone()).is_empty());

        let mut local = ready_state(ActiveBackendKind::LocalDaemon);
        assert_eq!(
            apply_action(&mut local, action.clone()),
            vec![BackendCmd::QueryWorkflowHistory(query)]
        );
        assert!(apply_action(&mut local, action).is_empty());
        reset_backend(&mut local);
        assert!(local.workflow_history.is_none());
    }

    #[test]
    fn setup_requires_local_backend_matching_thread_and_review() {
        use nuo_protocol::plugin::setup::WorkflowSetup;
        let mut state = ready_state(ActiveBackendKind::Remote);
        let revision:nuo_protocol::plugin::bundle::Revision=serde_json::from_value(serde_json::json!({
            "digest":"a".repeat(64),"manifest":{"id":"demo","name":"Demo","version":"1","preset":true,
            "schema_version":1,"orchestration":{"abi":2,"roles":["reader"],"state_version":1},
            "actions":[{"id":"start","operation":"trigger","title":"Start"}]}
        })).unwrap();
        let mut request = WorkflowSetup {
            values: Default::default(),
            digest: revision.digest.clone(),
            schedule: "survey".into(),
            session: "thread".into(),
            prompt: None,
            confirm: None,
        };
        state.setup_digest = Some(revision.digest.clone());
        state.revisions.push(revision);
        state.session.thread_id = Some(request.session.clone());
        let preview = UserAction::SetupWorkflow(request.clone());
        assert!(apply_action(&mut state, preview.clone()).is_empty());
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "local".into(),
        };
        request.confirm = Some("unseen".into());
        assert!(apply_action(&mut state, UserAction::SetupWorkflow(request.clone())).is_empty());
        request.confirm = None;
        state.session.thread_id = None;
        assert!(apply_action(&mut state, preview.clone()).is_empty());
        state.session.thread_id = Some(request.session.clone());
        assert_eq!(
            apply_action(&mut state, preview.clone()),
            vec![BackendCmd::SetupWorkflow(request)]
        );
        assert!(apply_action(&mut state, preview).is_empty());
        reset_backend(&mut state);
        assert!(state.setup_digest.is_none());
    }

    #[test]
    fn extensions_follow_the_backend_and_require_a_current_binding() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        let binding:nuo_protocol::plugin::bundle::Binding=serde_json::from_value(serde_json::json!({
            "schedule":"daily","can_trigger":false,
            "revision":{"digest":"a".repeat(64),"manifest":{"id":"demo","name":"Demo","version":"1",
            "schema_version":1,"orchestration":{"abi":2,"roles":["reader"],"state_version":1},
            "actions":[{"id":"read","operation":"status","title":"Read"},{"id":"start","operation":"trigger","title":"Start"}]}}
        })).unwrap();
        let read = binding.invocation(&binding.revision.manifest.actions[0], None);
        let start = binding.invocation(&binding.revision.manifest.actions[1], Some("once".into()));
        apply_event(
            &mut state,
            UiEvent::ExtensionsLoaded(vec![], vec![binding.revision.clone()], vec![binding]),
        );
        assert!(apply_action(&mut state, UserAction::InvokeExtension(start.clone())).is_empty());
        assert_eq!(
            apply_action(&mut state, UserAction::InvokeExtension(read.clone())),
            vec![BackendCmd::InvokeExtension(read.clone())]
        );
        assert!(apply_action(&mut state, UserAction::InvokeExtension(read.clone())).is_empty());
        apply_event(
            &mut state,
            UiEvent::ExtensionResult(nuo_protocol::plugin::bundle::text_view("ready".into())),
        );
        assert_eq!(state.extension_result.as_ref().unwrap().fallback, "ready");
        state.bindings[0].can_trigger = true;
        assert_eq!(
            apply_action(&mut state, UserAction::InvokeExtension(start.clone())),
            vec![BackendCmd::InvokeExtension(start.clone())]
        );
        apply_event(
            &mut state,
            UiEvent::ExtensionResult(nuo_protocol::plugin::bundle::text_view("requested".into())),
        );
        assert!(apply_action(&mut state, UserAction::InvokeExtension(start)).is_empty());
        apply_event(&mut state, UiEvent::Disconnected);
        assert!(state.extension_result.is_none() && state.bindings.is_empty());
        assert!(apply_action(&mut state, UserAction::InvokeExtension(read)).is_empty());
    }

    #[test]
    fn connected_event_triggers_plugin_and_thread_refresh() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        let cmds = apply_event(
            &mut state,
            UiEvent::Connected {
                kind: ActiveBackendKind::Local,
                endpoint: "in-process".to_string(),
            },
        );
        assert_eq!(
            cmds,
            vec![BackendCmd::RefreshPlugins, BackendCmd::RefreshThreads]
        );
        assert!(state.server_plugins_loading);
        assert_eq!(state.active_kind(), Some(ActiveBackendKind::Local));
    }

    #[test]
    fn switch_remote_rejects_blank_url() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        let cmds = apply_action(
            &mut state,
            UserAction::SwitchRemote {
                url: "   ".to_string(),
                token: None,
            },
        );
        assert!(cmds.is_empty());
        assert_eq!(
            state.status_message.as_deref(),
            Some("Remote URL cannot be empty")
        );
    }

    #[test]
    fn send_prompt_appends_user_message_and_dispatches_cmd() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.session.thread_id = Some("thread-1".to_string());
        let cmds = apply_action(&mut state, UserAction::SendPrompt("hello nuo".to_string()));
        assert_eq!(
            cmds,
            vec![BackendCmd::SendPrompt {
                thread_id: "thread-1".to_string(),
                text: "hello nuo".to_string(),
            }]
        );
        assert_eq!(state.session.messages.len(), 1);
        assert!(state.session.is_streaming);
    }

    #[test]
    fn palette_commands_include_thread_switch_and_streaming_stop() {
        let mut state = ready_state(ActiveBackendKind::Local);
        state.threads.push(crate::state::ThreadItem {
            id: "t-1".into(),
            title: "One".into(),
            workspace: ".".into(),
            status: "Idle".into(),
            message_count: 0,
            updated_at: 1,
        });
        state.session.thread_id = Some("t-2".into());
        state.session.is_streaming = true;
        let commands = palette_commands(&state);
        assert!(commands.contains(&ShellCommand::InterruptRound));
        assert!(commands.iter().any(|cmd| matches!(cmd, ShellCommand::OpenThread{id,label} if id == "t-1" && label.starts_with("One"))));
        assert!(
            !commands
                .iter()
                .any(|cmd| matches!(cmd, ShellCommand::OpenThread{id,..} if id == "t-2"))
        );
    }

    #[test]
    fn tabs_focus_close_and_reopen_preserve_active_thread() {
        let mut state = ready_state(ActiveBackendKind::Local);
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "t-1".into(),
            },
        );
        apply_action(&mut state, UserAction::SelectThread("t-2".into()));
        assert_eq!(state.tabs.open.len(), 2);
        assert_eq!(state.tabs.active_thread_id(), Some("t-2"));

        let cmds = apply_action(&mut state, UserAction::TabClose(1));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, BackendCmd::SelectThread(id) if id == "t-1"))
        );
        assert_eq!(state.tabs.open.len(), 1);
        assert_eq!(state.tabs.active_thread_id(), Some("t-1"));

        let cmds = apply_action(&mut state, UserAction::TabReopen);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, BackendCmd::SelectThread(id) if id == "t-2"))
        );
        assert_eq!(state.tabs.open.len(), 2);
        assert_eq!(state.tabs.active_thread_id(), Some("t-2"));
    }

    #[test]
    fn local_follow_up_is_queued_and_shipped_after_round_completion() {
        let mut state = ready_state(ActiveBackendKind::Local);
        state.session.thread_id = Some("t-1".into());
        apply_action(&mut state, UserAction::SendPrompt("first".into()));
        let cmds = apply_action(&mut state, UserAction::SendPrompt("second".into()));
        assert!(cmds.is_empty());
        assert_eq!(state.local_queue.len(), 1);

        let cmds = apply_event(
            &mut state,
            UiEvent::RoundEventReceived {
                thread_id: "t-1".into(),
                event: Box::new(RoundEvent::RoundCompleted(nuo_protocol::RoundSummary {
                    round: 1,
                    output_tokens: 1,
                    duration_ms: 1,
                    paused_ms: 0,
                    generation_ms: 1,
                    session_revision: 0,
                })),
            },
        );
        assert_eq!(
            cmds,
            vec![BackendCmd::SendPrompt {
                thread_id: "t-1".into(),
                text: "second".into(),
            }]
        );
        assert!(state.local_queue.is_empty());
    }

    #[test]
    fn slash_model_opens_picker_locally_and_wire_command_is_forwarded() {
        let mut local = ready_state(ActiveBackendKind::Local);
        local.session.thread_id = Some("t-1".into());
        local.composer_buf.set("/model");
        let cmds = apply_action(&mut local, UserAction::SendPrompt("/model".into()));
        assert!(cmds.is_empty());
        assert!(local.show_model_picker);

        let mut remote = ready_state(ActiveBackendKind::Remote);
        remote.session.thread_id = Some("t-1".into());
        let cmds = apply_action(&mut remote, UserAction::SendPrompt("/compact".into()));
        assert_eq!(
            cmds,
            vec![BackendCmd::SlashCommand {
                thread_id: "t-1".into(),
                text: "/compact".into(),
            }]
        );
    }

    #[test]
    fn theme_and_settings_changes_persist_config() {
        let mut state = ready_state(ActiveBackendKind::Local);
        let cmds = apply_action(&mut state, UserAction::SetAccent(AccentChoice::Rose));
        assert!(
            matches!(cmds.as_slice(), [BackendCmd::SaveConfig(cfg)] if cfg.accent == AccentChoice::Rose)
        );
        let cmds = apply_action(&mut state, UserAction::SetThemeMode(ThemeMode::Dark));
        assert!(
            matches!(cmds.as_slice(), [BackendCmd::SaveConfig(cfg)] if cfg.theme_mode == ThemeMode::Dark)
        );
    }

    #[test]
    fn find_navigation_cycles_through_matching_messages() {
        let mut state = ready_state(ActiveBackendKind::Local);
        state.session.messages.push(crate::state::ChatMessage {
            role: crate::state::ChatRole::User,
            text: "hello needle".into(),
            reasoning: None,
            reasoning_expanded: false,
            tool_cards: Vec::new(),
            speaker_id: None,
            speaker_name: None,
        });
        state.session.messages.push(crate::state::ChatMessage {
            role: crate::state::ChatRole::Assistant,
            text: "another needle".into(),
            reasoning: None,
            reasoning_expanded: false,
            tool_cards: Vec::new(),
            speaker_id: None,
            speaker_name: None,
        });
        apply_action(&mut state, UserAction::ToggleFind);
        state.find.query.set("needle");
        apply_action(&mut state, UserAction::NextFindMatch);
        assert_eq!(state.find.current, 1);
        apply_action(&mut state, UserAction::NextFindMatch);
        assert_eq!(state.find.current, 0);
        apply_action(&mut state, UserAction::PrevFindMatch);
        assert_eq!(state.find.current, 1);
        assert!(crate::state::session_view::message_matches(
            &state.session.messages[1],
            "needle"
        ));
    }

    #[test]
    fn completion_requests_are_scoped_to_wire_backends() {
        let mut local = ready_state(ActiveBackendKind::Local);
        local.session.thread_id = Some("t-1".into());
        let cmds = apply_action(
            &mut local,
            UserAction::RequestCompletion {
                text: "/co".into(),
                cursor: 3,
            },
        );
        assert!(cmds.is_empty());

        let mut remote = ready_state(ActiveBackendKind::Remote);
        remote.session.thread_id = Some("t-1".into());
        let cmds = apply_action(
            &mut remote,
            UserAction::RequestCompletion {
                text: "/co".into(),
                cursor: 3,
            },
        );
        assert_eq!(
            cmds,
            vec![BackendCmd::CompleteComposer {
                thread_id: Some("t-1".into()),
                request_id: 1,
                text: "/co".into(),
                cursor: 3,
            }]
        );
        assert_eq!(remote.next_completion_request, 2);
    }

    #[test]
    fn rename_and_export_actions_are_dispatched_correctly() {
        let mut state = ready_state(ActiveBackendKind::Local);
        state.tabs.focus("t-1", Some("Old"));
        let cmds = apply_action(
            &mut state,
            UserAction::RenameThread {
                id: "t-1".into(),
                title: "New title".into(),
            },
        );
        assert_eq!(
            cmds,
            vec![BackendCmd::RenameThread {
                id: "t-1".into(),
                title: Some("New title".into()),
            }]
        );
        assert_eq!(state.tabs.open[0].title, "New title");

        let cmds = apply_action(&mut state, UserAction::ExportTranscript);
        assert!(cmds.is_empty());
        assert!(state.pending_export);
    }

    #[test]
    fn snapshot_clears_pending_state_and_requests_queue_snapshot_on_wire() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        let snap = ThreadSnapshot {
            pricing: Default::default(),
            thread_id: "t-1".into(),
            round_counter: 2,
            messages: Vec::new(),
            provider: "anthropic".into(),
            model: "claude".into(),
            effort: Some("high".into()),
            thinking: Some(true),
            todos: Vec::new(),
            context_tokens: None,
            harness_state: None,
            activity: None,
            provider_picker: None,
            provider_keys: None,
            commands: Vec::new(),
            round_interrupts: Vec::new(),
            command_catalog: None,
            tool_display: Default::default(),
            watermark_seq: 0,
        };
        let cmds = apply_event(&mut state, UiEvent::ThreadSnapshotLoaded(Box::new(snap)));
        assert_eq!(
            cmds,
            vec![BackendCmd::QueueSnapshot {
                thread_id: "t-1".into()
            }]
        );
        assert_eq!(state.session.effort.as_deref(), Some("high"));
        assert_eq!(state.session.thinking, Some(true));
        assert_eq!(state.session.round_counter, 2);
    }

    #[test]
    fn drafts_follow_sessions_through_close_reopen_and_backend_reset() {
        let mut state = ready_state(ActiveBackendKind::Local);
        apply_action(&mut state, UserAction::SelectThread("a".into()));
        state.composer_buf.set("草稿 A");
        apply_action(&mut state, UserAction::SelectThread("b".into()));
        assert!(state.composer_buf.as_str().is_empty());
        state.composer_buf.set("B");
        apply_action(&mut state, UserAction::TabClose(1));
        assert_eq!(state.composer_buf.as_str(), "草稿 A");
        apply_action(&mut state, UserAction::TabReopen);
        assert_eq!(state.composer_buf.as_str(), "B");
        apply_action(&mut state, UserAction::CreateThread);
        assert!(state.composer_buf.as_str().is_empty());
        apply_event(&mut state, UiEvent::Disconnected);
        assert!(state.drafts.is_empty());
    }

    #[test]
    fn deletion_requires_confirmation_and_backend_ack_before_switching() {
        let mut state = ready_state(ActiveBackendKind::Local);
        for id in ["first", "second"] {
            state.threads.push(crate::state::ThreadItem {
                id: id.into(),
                title: id.into(),
                workspace: "/project".into(),
                status: "Idle".into(),
                message_count: 0,
                updated_at: 0,
            });
            apply_action(&mut state, UserAction::SelectThread(id.into()));
            state.composer_buf.set(id);
        }
        state.pinned_threads.push("second".into());
        let request = UserAction::RequestDelete("second".into());
        assert!(apply_action(&mut state, request.clone()).is_empty());
        assert!(apply_action(&mut state, UserAction::TabClose(1)).is_empty());
        apply_action(&mut state, UserAction::CloseTopOverlay);
        assert!(apply_action(&mut state, UserAction::ConfirmDelete).is_empty());
        apply_action(&mut state, request);
        assert!(
            matches!(apply_action(&mut state, UserAction::ConfirmDelete).as_slice(),[BackendCmd::DeleteThread(id)] if id=="second")
        );
        apply_event(&mut state, UiEvent::BackendError("denied".into()));
        assert_eq!(state.threads.len(), 2);
        assert!(state.is_pinned("second"));
        assert_eq!(state.composer_buf.as_str(), "second");
        let cmds = apply_event(&mut state, UiEvent::ThreadRemoved("second".into()));
        assert!(
            cmds.iter()
                .any(|c| matches!(c,BackendCmd::SelectThread(id) if id=="first"))
        );
        assert_eq!(state.composer_buf.as_str(), "first");
        assert_eq!(state.session_workspace(), "/project");
        assert!(!state.drafts.contains_key("second"));
        assert!(!state.is_pinned("second"));
        assert_eq!(state.tabs.active_thread_id(), Some("first"));
    }

    #[test]
    fn inventory_before_connection_preserves_selected_tab_and_requests_transcript() {
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        for id in ["stale", "selected", "other"] {
            state.tabs.focus(id, Some(id));
        }
        state.tabs.active = 1;
        let rows = ["selected", "other"].map(|id| crate::state::ThreadItem {
            id: id.into(),
            title: id.into(),
            workspace: "/project".into(),
            status: "Idle".into(),
            message_count: 2,
            updated_at: 0,
        });
        apply_event(&mut state, UiEvent::ThreadsLoaded(rows.to_vec()));
        assert_eq!(state.tabs.active_thread_id(), Some("selected"));
        assert!(state.session.thread_id.is_none());
        let cmds = apply_event(
            &mut state,
            UiEvent::Connected {
                kind: ActiveBackendKind::Local,
                endpoint: "in-process".into(),
            },
        );
        assert!(
            cmds.iter()
                .any(|c| matches!(c,BackendCmd::SelectThread(id) if id=="selected"))
        );
    }
}
