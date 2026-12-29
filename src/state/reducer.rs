//! Pure state transitions for `nuo-desktop` (`[INV-DESK-03]`).

use std::path::PathBuf;

use optics_app::ui::patterns::ToastLevel;

use super::capabilities::{self, CapabilityAction as Cap, CapabilityTab};
use super::conversation::{RoomSetup, Target, matches_room, room_command};
use crate::platform::config::RemoteProfile;
use crate::state::session_view::{ModelOption, message_matches, transcript_markdown};
use crate::state::settings::{
    AccentChoice, INSPECTOR_MAX, INSPECTOR_MIN, InspectorTab, SIDEBAR_MAX, SIDEBAR_MIN,
    SettingsTab, ThemeMode,
};
use crate::state::{
    ActiveBackendKind, AppState, BackendCmd, ConnectionState, DraftSource, OpeningDraft, PluginTab,
    ShellCommand, StartupMode, TabEntry, UiEvent, UserAction,
};
use nuo_protocol::workflow::Timestamp;
use nuo_protocol::{CommandResult, QueuedMessage, RoundEvent, ThreadPhase};

fn save_config(state: &AppState) -> BackendCmd {
    BackendCmd::SaveConfig(state.config_snapshot())
}

pub(super) fn close_modals(state: &mut AppState) {
    if let Some(view) = &mut state.session.computer {
        view.detail = None;
    }
    state.session.capabilities = None;
    state.target_picker = None;
    state.show_model_picker = false;
    state.local_provider.key.set("");
    state.show_plugins_drawer = false;
    state.show_connection_panel = false;
    state.connection_panel = Default::default();
    state.settings_open = false;
}

pub(super) fn close_palette(state: &mut AppState) {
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

// The first inventory update can describe the empty thread created just
// before Send. Show the same optimistic message as the active transcript.
fn show_first_message(state: &mut AppState) {
    let Some(id) = state.session.thread_id.as_ref() else {
        return;
    };
    if !state.session.is_streaming || state.current_thread().is_some_and(|t| t.message_count > 0) {
        return;
    }
    let Some(first) = state
        .session
        .messages
        .first()
        .filter(|m| matches!(m.role, super::session_view::ChatRole::User))
    else {
        return;
    };
    let title: String = first
        .text
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(48)
        .collect();
    let workspace = state.session_workspace();
    state.tabs.set_title(id, &title);
    state.threads.retain(|t| t.id != *id);
    state.threads.insert(
        0,
        super::ThreadItem {
            id: id.clone(),
            title,
            workspace,
            status: "Running".into(),
            message_count: 1,
            updated_at: state.threads.first().map_or(0, |t| t.updated_at),
        },
    );
}

fn group_failed(state: &mut AppState, error: String) -> Vec<BackendCmd> {
    state.toast(error, ToastLevel::Error);
    if matches!(state.session.pending_room, Some(RoomSetup::Inviting(_))) {
        state.session.pending_room = None;
        return vec![];
    }
    if let Some(id) = state.session.thread_id.clone() {
        switch_editor(state, None);
        remove_tab_for_thread(state, &id);
    }
    state.session.clear();
    state.focus_draft = true;
    vec![BackendCmd::UnsubscribeThread, save_config(state)]
}

// The initial snapshot replaces the transcript. Wire additionally requires
// a subsequent Ready transition before the first turn (INV-ATTACH-04).
fn send_first_prompt(state: &mut AppState) -> Vec<BackendCmd> {
    if state.session.snapshot_received
        && let Some(prompt) = state.session.first_prompt.take()
        && state.composer_buf.as_str() == prompt
    {
        return apply_action(state, UserAction::SendPrompt(prompt));
    }
    Vec::new()
}

// The active draft lives in the editor. Inactive drafts stay in memory only.
fn switch_editor(state: &mut AppState, next: Option<&str>) {
    if state.session.thread_id.as_deref() == next {
        return;
    }
    if state.session.pending_room.is_some() && state.session.first_prompt.is_some() {
        state.home_draft.set(&state.composer_buf.as_str());
        state.composer_buf.set("");
    }
    state.session.pending_room = None;
    state.session.first_prompt = None;
    state.session.snapshot_received = false;
    state.session.capabilities = None;
    state.target_picker = None;
    state.session.computer = None;
    state.session.pending_permission = None;
    if let Some(id) = &state.session.thread_id {
        let draft = state.composer_buf.as_str();
        if !draft.is_empty() {
            state.drafts.insert(id.clone(), draft.into_owned());
        }
    }
    let draft = next
        .and_then(|id| state.drafts.remove(id))
        .unwrap_or_default();
    state.focus_draft = false;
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
    state.pending_setup = None;
    state.setup_id.set("");
    state.setup_prompt.set("");
    state.workflow_id.set("");
    state.workflow_review = None;
    state.pending_wait_change = None;
    state.workflow_form = None;
    state.workflow_history = None;
    state.workflow_export_verified_only = false;
    state.workflow_values.clear();
    state.distributions.clear();
    state.revisions.clear();
    state.bindings.clear();
    state.extension_result = None;
    state.threads.clear();
    state.local_picker = None;
    state.plugin_model = None;
    state.plugin_model_names.clear();
    state.discover = Default::default();
    state.local_provider = Default::default();
    state.sidebar = Default::default();
    state.pending_delete = None;
    state.drafts.clear();
    state.focus_draft = false;
    state.home_draft.set("");
    state.server_workspace_buf.set("");
    state.server_workspace.clear();
    state.opening_draft = None;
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
        "mcp" | "skills" => {
            let action = match (word, args.split_whitespace().collect::<Vec<_>>().as_slice()) {
                ("skills", []) => Cap::Open(CapabilityTab::Skills),
                ("mcp", []) => Cap::Open(CapabilityTab::Mcp),
                ("mcp", ["reconnect", name]) => Cap::Reconnect((*name).into()),
                _ => {
                    state.toast(
                        "Use /skills, /mcp or /mcp reconnect NAME",
                        ToastLevel::Warning,
                    );
                    return Some(Vec::new());
                }
            };
            let commands = capabilities::apply(state, action);
            if !commands.is_empty() {
                state.composer_buf.set("");
                state.completions.clear();
            }
            return Some(commands);
        }
        "extensions" | "marketplace" => ShellCommand::OpenExtensions,
        "plugins" => ShellCommand::OpenPlugins,
        "connections" => ShellCommand::OpenProviderConnections,
        "workflows" if state.supports_workflows() => ShellCommand::OpenWorkflows,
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
            state.composer_buf.set("");
            let role = args.trim();
            return Some(apply_action(
                state,
                UserAction::SelectTarget(Target::agent(
                    (!role.is_empty()).then(|| role.to_string()),
                )),
            ));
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
        UiEvent::LoginPending { id, prompt } => {
            super::discover::login_pending(&mut state.discover, id, prompt);
            vec![]
        }
        UiEvent::Discover(reply) => super::discover::receive(state, *reply),
        UiEvent::ConnectionArtwork(id, icons) => {
            state.discover.accept_connection_artwork(id, icons);
            vec![]
        }
        UiEvent::ListingArtwork(icons) => {
            state.discover.accept_artwork(icons);
            vec![]
        }
        UiEvent::CachedArtwork(icons) => {
            if state.managed && !state.discover.active() && state.discover.artwork.is_none() {
                state.discover.artwork = Some(icons);
            }
            vec![]
        }
        UiEvent::PluginConnections(list) => {
            if state.managed {
                list.update_home(state);
            }
            vec![]
        }
        UiEvent::ManagedStarted => {
            // The user accepted a private runtime in the package review.
            // Preserve the editor and keep unrelated thread drafts in memory.
            switch_editor(state, None);
            state.session.clear();
            state.tabs = Default::default();
            state.local_picker = None;
            state.local_provider = Default::default();
            state.threads.clear();
            state.server_plugins.clear();
            state.change_choices(&StartupMode::Managed);
            state.managed = true;
            state.connection = ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "Private plugin runtime".into(),
            };
            vec![
                save_config(state),
                BackendCmd::RefreshThreads,
                BackendCmd::RefreshPlugins,
            ]
        }
        UiEvent::Connecting { label } => {
            state.connection = ConnectionState::Connecting { label };
            state.status_message = None;
            Vec::new()
        }
        UiEvent::Connected { kind, endpoint } => {
            let switched = matches!(state.connection, ConnectionState::Connecting { .. });
            state.connection = ConnectionState::Ready { kind, endpoint };
            if switched {
                state.show_connection_panel = false;
                state.connection_panel = Default::default();
            }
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
            let unsent = if state.session.first_prompt.is_some() {
                state.composer_buf.as_str().into_owned()
            } else if state.opening_draft.is_some() {
                state.home_draft.as_str().into_owned()
            } else {
                String::new()
            };
            state.connection = ConnectionState::Disconnected;
            state.server_plugins.clear();
            reset_backend(state);
            state.home_draft.set(&unsent);
            state.server_plugins_loading = false;
            state.status_message = Some("Disconnected".to_string());
            state.toast("Disconnected", ToastLevel::Warning);
            Vec::new()
        }
        UiEvent::ExtensionsLoaded(distributions, revisions, bindings) => {
            state.workflow_review = None;
            state.workflow_form = None;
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
            super::workflow::reviewed(state, review, Timestamp::now())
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
            super::workflow::setup_reviewed(state, review, Timestamp::now())
        }
        UiEvent::ExtensionResult(view) => {
            state.server_plugins_loading = false;
            state.extension_result = Some(view);
            vec![]
        }
        UiEvent::DesktopPluginsUpdated(result) => {
            state.desktop_plugins_loading = false;
            match result {
                Ok(plugins) => {
                    let issues = plugins.diagnostics.len() + plugins.extensions.diagnostics.len();
                    state.desktop_plugin_error = None;
                    state.desktop_plugins = *plugins;
                    if issues == 0 {
                        state.toast("Desktop plugins reloaded", ToastLevel::Success);
                    } else {
                        state.toast(
                            format!("Desktop plugins reloaded with {issues} issues"),
                            ToastLevel::Warning,
                        );
                    }
                }
                Err(message) => {
                    state.desktop_plugin_error = Some(message.clone());
                    state.toast(message, ToastLevel::Error);
                }
            }
            Vec::new()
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
            let mut commands = vec![BackendCmd::RefreshPlugins];
            if state.discover.step == super::discover::DiscoverStep::Browse {
                commands.extend(
                    state
                        .discover
                        .request(super::discover::Operation::Browse { refresh: false }),
                );
            }
            commands
        }
        UiEvent::ThreadsLoaded(mut threads) => {
            threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
            state.threads = threads;
            show_first_message(state);
            if state.active_kind().is_none() {
                // Discard old empty startup tabs without deleting any stored records.
                state.threads.retain(|t| t.message_count > 0);
            }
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
            if state.session.thread_id.as_ref() == Some(&item.id) {
                show_first_message(state);
            }
            Vec::new()
        }
        UiEvent::ThreadRemoved(thread_id) => {
            if state.pending_delete.as_ref() == Some(&thread_id) {
                state.pending_delete = None;
            }
            state.drafts.remove(&thread_id);
            state.threads.retain(|t| t.id != thread_id);
            state.pinned_threads.retain(|id| id != &thread_id);
            super::folders::remove_thread(state, &thread_id);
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
        UiEvent::ThreadSubscribed {
            thread_id,
            draft_id,
        } => {
            if draft_id != state.opening_draft.as_ref().map(|d| d.id)
                || (draft_id.is_none() && state.session.thread_id.as_ref() != Some(&thread_id))
            {
                return Vec::new();
            }
            switch_editor(state, Some(&thread_id));
            if let Some(opening) = state.opening_draft.take() {
                match opening.source {
                    DraftSource::Home => {
                        state.composer_buf.set(&state.home_draft.as_str());
                        state.session.first_prompt = Some(state.home_draft.as_str().into_owned());
                        state.home_draft.set("");
                    }
                    DraftSource::Session(source) => {
                        state.set_default_workspace(opening.workspace);
                        if let Some(draft) = state.drafts.get(&source) {
                            state.composer_buf.set(draft);
                        }
                    }
                }
                state.session.pending_room = opening.room.map(RoomSetup::AwaitReady);
                state.focus_draft = true;
            }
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
        UiEvent::ThreadCreationFailed { draft_id, error } => {
            if state.opening_draft.as_ref().map(|d| d.id) == Some(draft_id) {
                state.opening_draft = None;
                state.focus_draft = true;
                state.status_message = Some(error.clone());
                state.toast(error, ToastLevel::Error);
            }
            Vec::new()
        }
        UiEvent::ThreadSnapshotLoaded(snapshot) => {
            // A late snapshot must not reactivate a creation abandoned by navigation.
            if state.session.thread_id.as_ref() != Some(&snapshot.thread_id) {
                return Vec::new();
            }
            state.session.apply_snapshot(&snapshot);
            state.completions.clear();
            if state.is_local() {
                send_first_prompt(state)
            } else {
                vec![BackendCmd::QueueSnapshot {
                    thread_id: snapshot.thread_id.clone(),
                }]
            }
        }
        UiEvent::ThreadPhaseChanged(update) => {
            if state.session.thread_id.as_ref() != Some(&update.thread_id) {
                return Vec::new();
            }
            match update.phase {
                ThreadPhase::Preparing { .. } => Vec::new(),
                ThreadPhase::Ready => {
                    if !state.session.snapshot_received {
                        return vec![];
                    }
                    match state.session.pending_room.as_ref() {
                        Some(RoomSetup::AwaitConfirmation { .. } | RoomSetup::Inviting(_)) => {
                            return vec![];
                        }
                        Some(RoomSetup::AwaitReady(room)) => {
                            let text = match room_command(room) {
                                Ok(cmd) => cmd,
                                Err(e) => return group_failed(state, e),
                            };
                            state.session.pending_room = Some(RoomSetup::AwaitConfirmation {
                                expected: room.clone(),
                                command: text.clone(),
                            });
                            return vec![BackendCmd::SlashCommand {
                                thread_id: update.thread_id,
                                text,
                            }];
                        }
                        None => {}
                    }
                    send_first_prompt(state)
                }
                ThreadPhase::Failed { message, .. } => {
                    if state.session.pending_room.is_some() {
                        return group_failed(state, message);
                    }
                    state.toast(message.clone(), ToastLevel::Error);
                    state.status_message = Some(message);
                    if state.session.first_prompt.is_none() {
                        return Vec::new();
                    }
                    // The server has retired the subscription. Keep the user's
                    // latest edits available for a fresh retry from Home.
                    state.home_draft.set(&state.composer_buf.as_str());
                    state.composer_buf.set("");
                    state.session.clear();
                    remove_tab_for_thread(state, &update.thread_id);
                    state.focus_draft = true;
                    vec![save_config(state)]
                }
            }
        }
        UiEvent::PermissionsCleared { thread_id } => {
            if state.session.thread_id.as_ref() == Some(&thread_id) {
                state.session.pending_permission = None;
                if let Some(view) = &mut state.session.computer {
                    view.finish();
                    view.detail = None;
                }
            }
            Vec::new()
        }
        UiEvent::Capabilities {
            thread_id,
            snapshot,
        } => {
            if state.session.thread_id.as_ref() == Some(&thread_id)
                && let Some(panel) = &mut state.session.capabilities
            {
                panel.receive(snapshot);
            }
            Vec::new()
        }
        UiEvent::SkillPreview {
            thread_id,
            id,
            preview,
        } => {
            if state.session.thread_id.as_ref() == Some(&thread_id)
                && let Some(panel) = &mut state.session.capabilities
            {
                panel.receive_preview(id, preview);
            }
            Vec::new()
        }
        UiEvent::ProviderPickerLoaded(picker) => {
            if state.is_local() {
                state.local_picker = Some(picker.clone());
            }
            state.session.available_models = ModelOption::from_picker(&picker);
            state.session.provider_picker = Some(picker);
            Vec::new()
        }
        UiEvent::LocalProviderConfigured => {
            if state.is_local()
                && let Some(row) = state.local_picker.as_ref().and_then(|p| p.rows.first())
            {
                state.session.provider = row.provider.clone();
                state.session.model = row.model.clone();
                if let ConnectionState::Ready { endpoint, .. } = &mut state.connection {
                    *endpoint = format!("in-process ({}/{})", row.provider, row.model);
                }
                state.show_model_picker = false;
                state.local_provider = Default::default();
                state.focus_draft = true;
                state.toast("Provider configured for this run", ToastLevel::Success);
            }
            Vec::new()
        }
        UiEvent::ProviderSwitched { provider, model } => {
            if state.managed {
                state.plugin_model = Some((provider.clone(), model.clone()));
            }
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
            state.view_stage.clear_session_faults();
            state.session.thread_id = Some(thread_id.clone());
            state.tabs.focus(&thread_id, None);
            Vec::new()
        }
        UiEvent::RoundEventReceived { thread_id, event } => {
            let completed = matches!(
                event.as_ref(),
                RoundEvent::RoundCompleted(_)
                    | RoundEvent::RoundInterrupted(_)
                    | RoundEvent::Error(_)
            );
            if state.session.thread_id.as_deref() != Some(thread_id.as_str()) {
                return if completed && state.is_local() {
                    vec![BackendCmd::RefreshThreads]
                } else {
                    vec![]
                };
            }
            let interrupted_mid_round = matches!(event.as_ref(), RoundEvent::RoundInterrupted(_));
            state.session.apply_round_event(&thread_id, &event);
            if let RoundEvent::CommandResult {
                name, args, result, ..
            } = event.as_ref()
                && name == "room"
            {
                if let Some(RoomSetup::Inviting(command)) = &state.session.pending_room
                    && command.strip_prefix("/room ") == Some(args.as_str())
                {
                    state.session.pending_room = None;
                }
                if let Some(RoomSetup::AwaitConfirmation { expected, command }) =
                    &state.session.pending_room
                    && command.strip_prefix("/room ") == Some(args.as_str())
                {
                    if matches!(result, CommandResult::Ack { .. })
                        && state
                            .session
                            .room
                            .as_ref()
                            .is_some_and(|r| matches_room(expected, r))
                    {
                        state.session.pending_room = None;
                        return send_first_prompt(state);
                    }
                    return group_failed(
                        state,
                        match result {
                            CommandResult::Error { message, .. } => message.clone(),
                            _ => "Server did not confirm the selected group".into(),
                        },
                    );
                }
                if let CommandResult::Error { message, .. } = result {
                    state.toast(message.clone(), ToastLevel::Error);
                }
            }
            if state.session.pending_room.is_some() && completed {
                return group_failed(state, "Group setup interrupted".into());
            }
            if let Some(prompt) = state.session.restore_prompt.take() {
                state.composer_buf.set(&prompt);
                state.status_message = Some("Unsent prompt restored to composer".to_string());
                if state.session.messages.is_empty() {
                    return vec![BackendCmd::RefreshThreads];
                }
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
            if completed
                && (state.is_local()
                    || state.current_thread().is_some_and(|t| t.message_count == 1))
            {
                return vec![BackendCmd::RefreshThreads];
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
        UiEvent::SlashFailed {
            thread_id,
            text,
            error,
        } => {
            if state.session.thread_id.as_ref() != Some(&thread_id) {
                return vec![];
            }
            if matches!(&state.session.pending_room,Some(RoomSetup::AwaitConfirmation{command,..}|RoomSetup::Inviting(command)) if command==&text)
            {
                return group_failed(state, error);
            }
            state.toast(error, ToastLevel::Error);
            vec![]
        }
        UiEvent::BackendError(err) => {
            if let Some(panel) = &mut state.session.capabilities
                && panel.pending
            {
                panel.pending = false;
                panel.preview_id = None;
                panel.error = Some("Request failed. Refresh to check the current status.".into());
            }
            state.pending_setup = None;
            if state.pending_wait_change.take().is_some() {
                state.workflow_review = None;
                state.workflow_form = None;
            }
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
    if state.discover.modal()
        && !matches!(
            action,
            UserAction::Discover(_) | UserAction::CloseTopOverlay | UserAction::SendPrompt(_)
        )
    {
        return vec![];
    }
    if state.discover.active()
        && matches!(
            &action,
            UserAction::CreateThread | UserAction::ShowHome | UserAction::SelectThread(_)
        )
    {
        state.discover.leave();
        state.focus_draft = true;
    }
    match action {
        UserAction::Discover(action) => super::discover::apply(state, action),
        UserAction::SwitchLocal
        | UserAction::SwitchManaged
        | UserAction::SwitchLocalDaemon
        | UserAction::SwitchRemote { .. } => {
            if matches!(state.connection, ConnectionState::Connecting { .. }) {
                return vec![];
            }
            let mode = match action {
                UserAction::SwitchLocal => StartupMode::Local,
                UserAction::SwitchManaged => StartupMode::Managed,
                UserAction::SwitchLocalDaemon => StartupMode::LocalDaemon,
                UserAction::SwitchRemote { url, token } => {
                    let url = url.trim().to_owned();
                    if url.is_empty() {
                        state.status_message = Some("Remote URL cannot be empty".into());
                        return vec![];
                    }
                    let token = token
                        .map(|value| value.trim().to_owned())
                        .filter(|value| !value.is_empty());
                    StartupMode::Remote { url, token }
                }
                _ => unreachable!(),
            };
            state.change_choices(&mode);
            state.managed = mode == StartupMode::Managed;
            state.connection = ConnectionState::Connecting {
                label: mode.progress().into(),
            };
            state.server_plugins.clear();
            reset_backend(state);
            state.server_plugins_loading = false;
            state.status_message = None;
            state.tabs = Default::default();
            vec![BackendCmd::Connect(mode)]
        }
        UserAction::ManageWorkflow(request) => {
            super::workflow::manage(state, request, Timestamp::now())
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
            super::workflow::setup(state, request, Timestamp::now())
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
        UserAction::UpdateDesktopPlugins(change) => {
            if state.desktop_plugins_loading {
                return Vec::new();
            }
            state.desktop_plugins_loading = true;
            state.desktop_plugin_error = None;
            vec![BackendCmd::UpdateDesktopPlugins(change)]
        }
        UserAction::RefreshPlugins => {
            if !state.server_plugins_loading
                && matches!(
                    state.active_kind(),
                    Some(ActiveBackendKind::Remote | ActiveBackendKind::LocalDaemon)
                )
            {
                state.server_plugins_loading = true;
                vec![BackendCmd::RefreshPlugins]
            } else {
                Vec::new()
            }
        }
        UserAction::ApprovePlugin { .. }
        | UserAction::RevokePlugin { .. }
        | UserAction::ReloadPlugins(_)
        | UserAction::ActivateMember { .. }
        | UserAction::RemoveDistribution(_)
        | UserAction::InstallPlugin { .. }
        | UserAction::UninstallPlugin { .. }
            if state.server_plugins_loading
                || state.active_kind() != Some(ActiveBackendKind::LocalDaemon) =>
        {
            Vec::new()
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
        UserAction::CreateFolder(_)
        | UserAction::RenameFolder { .. }
        | UserAction::RemoveFolder(_)
        | UserAction::MoveToFolder { .. } => super::folders::apply(state, action),
        UserAction::ShowHome | UserAction::CreateThread => {
            if state.opening_draft.is_some() {
                return vec![];
            }
            if state.session.thread_id.is_none() {
                state.focus_draft = true;
                return vec![];
            }
            switch_editor(state, None);
            state.session.clear();
            state.find.open = false;
            state.focus_draft = true;
            vec![BackendCmd::UnsubscribeThread]
        }
        UserAction::SubmitDraft | UserAction::SwitchWorkspace(_) => {
            if !matches!(state.connection, ConnectionState::Ready { .. }) {
                state.show_connection_panel = true;
                return Vec::new();
            }
            if state.opening_draft.is_some() {
                return Vec::new();
            }
            let mut workspace = state.default_workspace().to_path_buf();
            let source = if let UserAction::SwitchWorkspace(path) = action {
                let Some(source) = state.session.thread_id.clone() else {
                    return vec![];
                };
                if !state.is_idle()
                    || path.trim().is_empty()
                    || std::path::Path::new(&path)
                        == std::path::Path::new(&state.session_workspace())
                {
                    return vec![];
                }
                workspace = path.into();
                DraftSource::Session(source)
            } else {
                if state.session.thread_id.is_some() || state.home_draft.as_str().trim().is_empty()
                {
                    return Vec::new();
                }
                if state.home_draft.as_str().trim() == "/new" {
                    state.home_draft.set("");
                    state.focus_draft = true;
                    return vec![];
                }
                if state.needs_provider() {
                    return apply_action(state, UserAction::OpenModelPicker);
                }
                DraftSource::Home
            };
            let id = uuid::Uuid::new_v4();
            let project = workspace.display().to_string();
            let (role, room) = if !state.supports_targets() {
                (None, None)
            } else if matches!(source, DraftSource::Session(_)) {
                (state.session.agent_id.clone(), state.session.room.clone())
            } else if let Target::Group(name) = &state.choices.selected {
                let Some(room) = state.choices.group(name).cloned() else {
                    state.toast("Select an existing group", ToastLevel::Error);
                    return vec![];
                };
                if let Err(error) = state.validate_group(&room) {
                    state.toast(error, ToastLevel::Error);
                    return vec![];
                }
                (None, Some(room))
            } else {
                let role = state.choices.selected.role();
                if role.is_some_and(|id| state.blocked_agent(id)) {
                    state.toast("This agent requires approval", ToastLevel::Error);
                    return vec![];
                }
                (role.map(str::to_owned), None)
            };
            let role = room
                .as_ref()
                .and_then(|g| g.members.first())
                .map(|m| m.id.clone())
                .or(role);
            state.opening_draft = Some(OpeningDraft {
                id,
                workspace,
                room,
                source,
            });
            switch_editor(state, None);
            state.session.clear();
            state.find.open = false;
            vec![BackendCmd::CreateThread {
                project,
                role,
                draft_id: Some(id),
            }]
        }
        UserAction::SelectThread(thread_id) => {
            state.opening_draft = None;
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
            state.view_stage.clear_session_faults();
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
            if path.trim().is_empty() || state.opening_draft.is_some() {
                return vec![];
            }
            state.set_default_workspace(PathBuf::from(&path));
            state.status_message = Some(format!("Workspace set to {path}"));
            vec![save_config(state)]
        }
        UserAction::InspectCapture(side) => {
            if let Some(view) = &mut state.session.computer
                && (side == super::computer_use::Side::Before || view.after.is_some())
            {
                view.detail = Some(side);
            }
            Vec::new()
        }
        UserAction::DismissCaptures => {
            state.session.computer = None;
            Vec::new()
        }
        UserAction::Capability(action) => capabilities::apply(state, action),
        UserAction::SendPrompt(raw) => {
            if state.session.first_prompt.is_some() || state.session.pending_room.is_some() {
                return Vec::new();
            }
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
            show_first_message(state);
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
            if state.session.thread_id.as_ref() != Some(&thread_id)
                || state
                    .session
                    .pending_permission
                    .as_ref()
                    .is_none_or(|pending| {
                        pending.thread_id != thread_id || pending.request.id != request_id
                    })
            {
                return Vec::new();
            }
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
        UserAction::MentionMember(id) => {
            if !state
                .session
                .room
                .as_ref()
                .is_some_and(|room| room.members.iter().any(|m| m.id == id))
                || !nuo_protocol::is_valid_agent_definition_id(&id)
            {
                return vec![];
            }
            let mut draft = state.composer_buf.as_str().into_owned();
            if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
                draft.push(' ');
            }
            draft.push_str(&format!("@{id} "));
            if draft.len() >= super::COMPOSER_CAPACITY {
                state.toast("Draft too long to add this mention", ToastLevel::Error);
                return vec![];
            }
            state.composer_buf.set(&draft);
            state.last_completion_draft = draft;
            state.completions.clear();
            state.target_picker = None;
            state.focus_draft = true;
            vec![]
        }
        UserAction::Invite(id) => {
            let (Some(text), Some(thread_id)) =
                (state.invite(&id), state.session.thread_id.clone())
            else {
                return vec![];
            };
            state.session.pending_room = Some(RoomSetup::Inviting(text.clone()));
            state.target_picker = None;
            vec![BackendCmd::SlashCommand { thread_id, text }]
        }
        UserAction::DeleteGroup(name) => {
            state
                .choices
                .groups
                .retain(|g| g.name.as_ref() != Some(&name));
            let target = Target::Group(name);
            state.choices.recent.retain(|t| *t != target);
            if state.choices.selected == target {
                state.choices.selected = Target::Default;
            }
            state.target_picker = Some(Default::default());
            vec![save_config(state)]
        }
        UserAction::SaveGroup(room) => {
            let Some(name) = room.name.clone() else {
                return vec![];
            };
            if let Err(error) = state.validate_group(&room) {
                state.toast(error, ToastLevel::Error);
                return vec![];
            }
            let editing = state.target_picker.as_ref().and_then(|p| p.editing.clone());
            if state.choices.group(&name).is_some() && editing.as_ref() != Some(&name) {
                state.toast("Choose a unique group name", ToastLevel::Error);
                return vec![];
            }
            if let Some(old) = editing {
                state
                    .choices
                    .groups
                    .retain(|g| g.name.as_ref() != Some(&old));
                state
                    .choices
                    .recent
                    .retain(|t| *t != Target::Group(old.clone()));
            }
            state.choices.groups.push(room);
            apply_action(state, UserAction::SelectTarget(Target::Group(name)))
        }
        UserAction::SelectTarget(target) => {
            if let Target::Group(name) = &target
                && state.choices.group(name).is_none()
            {
                return vec![];
            }
            if let Target::Agent(id) = &target
                && state.blocked_agent(id)
            {
                state.toast("This agent requires approval", ToastLevel::Error);
                return vec![];
            }
            state.choices.select(target);
            state.target_picker = None;
            state.focus_draft = true;
            state.status_message = Some(format!("New conversations · {}", state.target_label()));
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
            if state.session.thread_id.is_none()
                && state.active_kind() == Some(ActiveBackendKind::LocalDaemon)
            {
                use super::discover::DiscoverAction;
                let action = if state.plugin_model.is_some() {
                    DiscoverAction::PickModel
                } else {
                    DiscoverAction::Connections
                };
                return super::discover::apply(state, action);
            }
            close_modals(state);
            close_palette(state);
            if state.is_local() {
                state.local_provider = Default::default();
                if let Some(row) = state.local_picker.as_ref().and_then(|p| p.rows.first()) {
                    state.local_provider.anthropic = row.provider == "anthropic";
                    state.local_provider.model.set(&row.model);
                }
            }
            state.show_model_picker = true;
            normalize_model_search(state);
            Vec::new()
        }
        UserAction::ConfigureLocalProvider => {
            if !state.is_local() || !state.show_model_picker || !state.is_idle() {
                return vec![];
            }
            let form = &mut state.local_provider;
            let key = form.key.as_str().trim().to_owned();
            if key.is_empty() {
                return vec![];
            }
            form.key.set("");
            vec![BackendCmd::ConfigureLocalProvider {
                provider: if form.anthropic {
                    "anthropic"
                } else {
                    "openai"
                }
                .into(),
                model: form.model.as_str().trim().into(),
                api_key: super::ProviderKey(key),
            }]
        }
        UserAction::CloseModelPicker => {
            state.show_model_picker = false;
            state.local_provider.key.set("");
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
        UserAction::ToggleCommandDetails(index) => {
            if let Some(row) = state.session.commands.get_mut(index) {
                row.expanded = !row.expanded;
            }
            vec![]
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
        UserAction::RetryUiScope(scope) => {
            state.view_stage.retry_scope(&scope);
            Vec::new()
        }
        UserAction::ReportUiRenderIssue { scope, reason } => {
            let prompt = format!(
                "The visual output (scope `{scope}`) failed to render locally in Nuo Desktop: {reason}. \
                 Please simplify the visual or reduce its element/label count and render it again."
            );
            state.composer_buf.set(&prompt);
            state.focus_draft = true;
            state.status_message =
                Some("Drafted render error feedback — send to notify the agent".to_string());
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
            state.toast("Renamed thread", ToastLevel::Success);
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
            if state.show_plugins_drawer {
                close_modals(state);
                return Vec::new();
            }
            let tab = match state.active_kind() {
                Some(ActiveBackendKind::LocalDaemon) => PluginTab::Server,
                _ => PluginTab::Desktop,
            };
            apply_action(state, UserAction::OpenPluginTab(tab))
        }
        UserAction::OpenPluginTab(tab) => {
            close_modals(state);
            close_palette(state);
            state.show_plugins_drawer = true;
            state.plugin_tab = tab;
            state.plugin_search_buf.set("");
            Vec::new()
        }
        UserAction::ToggleConnectionPanel => {
            let next = !state.show_connection_panel;
            close_modals(state);
            state.show_connection_panel = next;
            Vec::new()
        }
        UserAction::Disconnect => {
            state.show_connection_panel = false;
            state.connection_panel = Default::default();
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
                ShellCommand::OpenProviderConnections => {
                    super::discover::apply(state, super::discover::DiscoverAction::Connections)
                }
                ShellCommand::OpenWorkflows => {
                    super::discover::apply(state, super::discover::DiscoverAction::Workflows)
                }
                ShellCommand::OpenConnection => {
                    apply_action(state, UserAction::ToggleConnectionPanel)
                }
                ShellCommand::OpenExtensions => {
                    super::discover::apply(state, super::discover::DiscoverAction::Resume)
                }
                ShellCommand::OpenPlugins => apply_action(state, UserAction::TogglePluginsDrawer),
                ShellCommand::OpenMcp => capabilities::apply(state, Cap::Open(CapabilityTab::Mcp)),
                ShellCommand::OpenSkills => {
                    capabilities::apply(state, Cap::Open(CapabilityTab::Skills))
                }
                ShellCommand::ToggleFind => apply_action(state, UserAction::ToggleFind),
                ShellCommand::CopyTranscript => apply_action(state, UserAction::CopyTranscript),
                ShellCommand::ExportTranscript => apply_action(state, UserAction::ExportTranscript),
                ShellCommand::InterruptRound => apply_action(state, UserAction::InterruptRound),
                ShellCommand::CloseTab if state.discover.active() => {
                    if state.modal_open() {
                        return apply_action(state, UserAction::CloseTopOverlay);
                    }
                    super::discover::apply(state, super::discover::DiscoverAction::Close)
                }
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
        UserAction::ToggleFind if state.discover.active() => {
            state.discover.focus_search = true;
            vec![]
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
            if !state.discover.active()
                && index == state.tabs.active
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
            if state.discover.modal() {
                return super::discover::apply(state, super::discover::DiscoverAction::Back);
            }
            if state.pending_delete.take().is_some() {
                return Vec::new();
            }
            if state.palette.open {
                close_palette(state);
            } else if let Some(view) = &mut state.session.computer
                && view.detail.is_some()
            {
                view.detail = None;
            } else if state.session.capabilities.is_some() {
                state.session.capabilities = None;
            } else if state.target_picker.take().is_some() {
                state.focus_draft = true;
            } else if state.show_model_picker {
                state.show_model_picker = false;
                state.local_provider.key.set("");
                normalize_model_search(state);
            } else if state.settings_open {
                state.settings_open = false;
            } else if state.show_connection_panel {
                state.show_connection_panel = false;
                state.connection_panel = Default::default();
            } else if state.show_plugins_drawer {
                state.show_plugins_drawer = false;
            } else if state.discover.active() {
                if !state.discover.clear_search() {
                    return super::discover::apply(state, super::discover::DiscoverAction::Close);
                }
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
        ShellCommand::OpenProviderConnections,
        ShellCommand::OpenExtensions,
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
    if state.supports_workflows() {
        commands.push(ShellCommand::OpenWorkflows);
    }
    if matches!(
        state.active_kind(),
        Some(ActiveBackendKind::LocalDaemon | ActiveBackendKind::Remote)
    ) && state.session.thread_id.is_some()
    {
        commands.push(ShellCommand::OpenSkills);
        commands.push(ShellCommand::OpenMcp);
    }
    for thread in &state.threads {
        if thread.message_count > 0
            && (state.discover.active()
                || state.session.thread_id.as_deref() != Some(thread.id.as_str()))
        {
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

#[cfg(test)]
mod tests {
    use super::*;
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
    fn stored_empty_thread_does_not_reopen_on_launch() {
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.tabs.focus("empty", Some("New thread"));
        let row = crate::state::ThreadItem {
            id: "empty".into(),
            title: "New thread".into(),
            workspace: "/project".into(),
            status: "Idle".into(),
            message_count: 0,
            updated_at: 1,
        };
        apply_event(&mut state, UiEvent::ThreadsLoaded(vec![row]));
        let commands = apply_event(
            &mut state,
            UiEvent::Connected {
                kind: ActiveBackendKind::Local,
                endpoint: "test".into(),
            },
        );
        assert!(state.tabs.open.is_empty());
        assert!(state.session.thread_id.is_none());
        assert!(
            !commands
                .iter()
                .any(|cmd| matches!(cmd, BackendCmd::SelectThread(_)))
        );
    }

    #[test]
    fn new_thread_always_returns_to_the_same_unsubmitted_draft() {
        let mut state = ready_state(ActiveBackendKind::LocalDaemon);
        state.home_draft.set("unsent draft");
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        state.composer_buf.set("old task");
        assert_eq!(
            apply_action(&mut state, UserAction::CreateThread),
            [BackendCmd::UnsubscribeThread]
        );
        assert_eq!(state.drafts["old"], "old task");
        for action in [
            UserAction::CreateThread,
            UserAction::RunCommand(ShellCommand::NewThread),
            UserAction::CreateThread,
        ] {
            state.focus_draft = false;
            assert!(apply_action(&mut state, action).is_empty());
            assert!(state.focus_draft);
            assert!(state.session.thread_id.is_none());
            assert!(state.opening_draft.is_none());
            assert!(state.threads.is_empty());
            assert_eq!(state.home_draft.as_str(), "unsent draft");
        }
        apply_action(&mut state, UserAction::SetWorkspace("/next".into()));
        apply_action(
            &mut state,
            UserAction::SelectTarget(Target::Agent("review".into())),
        );
        let commands = apply_action(&mut state, UserAction::SubmitDraft);
        assert!(
            matches!(commands.as_slice(), [BackendCmd::CreateThread {project, role: Some(role), draft_id: Some(_)}] if project == "/next" && role == "review")
        );
        assert!(apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        assert!(apply_action(&mut state, UserAction::CreateThread).is_empty());
        assert_eq!(state.home_draft.as_str(), "unsent draft");
    }

    #[test]
    fn only_matching_results_finish_a_creation() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        state.home_draft.set("first task");
        apply_action(&mut state, UserAction::SubmitDraft);
        let first = state.opening_draft.as_ref().unwrap().id;
        apply_event(&mut state, UiEvent::BackendError("plugin failed".into()));
        assert!(apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        let failure = || UiEvent::ThreadCreationFailed {
            draft_id: first,
            error: "refused".into(),
        };
        apply_event(&mut state, failure());
        assert!(state.opening_draft.is_none());
        apply_action(&mut state, UserAction::SubmitDraft);
        let retry = state.opening_draft.as_ref().unwrap().id;
        assert_ne!(retry, first);
        apply_event(&mut state, failure());
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "late".into(),
                draft_id: Some(first),
            },
        );
        assert!(state.session.thread_id.is_none());
        assert_eq!(state.opening_draft.as_ref().unwrap().id, retry);
        apply_event(&mut state, UiEvent::Disconnected);
        assert!(state.opening_draft.is_none());
    }

    #[test]
    fn switching_workspaces_copies_only_the_session_draft_after_acknowledgement() {
        let mut state = ready_state(ActiveBackendKind::Local);
        state.workspace_path = "/original".into();
        state.home_draft.set("another task");
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        state.composer_buf.set("给新目录的草稿");
        let change = || UserAction::SwitchWorkspace("/target".into());
        assert!(
            apply_action(&mut state, UserAction::SwitchWorkspace("/original/".into())).is_empty()
        );
        state.session.is_streaming = true;
        assert!(apply_action(&mut state, change()).is_empty());
        state.session.is_streaming = false;
        let commands = apply_action(&mut state, change());
        let [
            BackendCmd::CreateThread {
                project,
                draft_id: Some(request),
                ..
            },
        ] = commands.as_slice()
        else {
            panic!("expected a single thread creation");
        };
        assert_eq!(project, "/target");
        assert_eq!(state.default_workspace(), std::path::Path::new("/original"));
        assert!(apply_action(&mut state, change()).is_empty());
        assert_eq!(state.drafts["old"], "给新目录的草稿");
        let ack = apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "fresh".into(),
                draft_id: Some(*request),
            },
        );
        assert!(matches!(ack.as_slice(), [BackendCmd::SaveConfig(_)]));
        assert_eq!(state.composer_buf.as_str(), "给新目录的草稿");
        assert_eq!(state.session_workspace(), "/target");
        assert_eq!(state.home_draft.as_str(), "another task");
        assert!(
            !serde_json::to_string(&state.config_snapshot())
                .unwrap()
                .contains("草稿")
        );
        state.composer_buf.set("edit");
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        assert_eq!(state.composer_buf.as_str(), "给新目录的草稿");
    }

    #[test]
    fn server_paths_are_connection_scoped_and_a_refused_change_keeps_the_draft() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        state.workspace_path = "/local".into();
        state.home_draft.set("first task");
        assert!(
            matches!(apply_action(&mut state, UserAction::SubmitDraft).as_slice(),
            [BackendCmd::CreateThread { project, .. }] if project.is_empty())
        );
        let draft_id = state.opening_draft.as_ref().map(|d| d.id);
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "first".into(),
                draft_id,
            },
        );
        apply_action(&mut state, UserAction::SetWorkspace("/server".into()));
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        state.composer_buf.set("unfinished");
        apply_action(&mut state, UserAction::SwitchWorkspace("/missing".into()));
        let draft_id = state.opening_draft.as_ref().unwrap().id;
        apply_event(
            &mut state,
            UiEvent::ThreadCreationFailed {
                draft_id,
                error: "No such directory".into(),
            },
        );
        assert!(state.opening_draft.is_none());
        assert_eq!(state.default_workspace(), std::path::Path::new("/server"));
        assert_eq!(
            state.config_snapshot().workspace_path.as_deref(),
            Some("/local")
        );
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        assert_eq!(state.composer_buf.as_str(), "unfinished");
        apply_event(&mut state, UiEvent::Disconnected);
        assert!(state.server_workspace.as_os_str().is_empty());
        assert_eq!(state.session_workspace(), "/local");
    }

    #[test]
    fn opening_or_failing_a_different_subscription_never_takes_the_home_draft() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        state.home_draft.set("private idea");
        apply_action(&mut state, UserAction::SubmitDraft);
        let draft_id = state.opening_draft.as_ref().unwrap().id;
        apply_event(
            &mut state,
            UiEvent::ThreadCreationFailed {
                draft_id,
                error: "request refused".into(),
            },
        );
        assert!(state.opening_draft.is_none());
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "late".into(),
                draft_id: Some(draft_id),
            },
        );
        assert_eq!(state.session.thread_id.as_deref(), Some("old"));
        assert!(state.composer_buf.as_str().is_empty());
        state.composer_buf.set("old draft");
        apply_action(&mut state, UserAction::ShowHome);
        assert_eq!(state.home_draft.as_str(), "private idea");
        assert_eq!(state.drafts["old"], "old draft");
        assert!(state.session.thread_id.is_none());
        apply_action(&mut state, UserAction::SelectThread("old".into()));
        assert_eq!(state.composer_buf.as_str(), "old draft");
        apply_event(&mut state, UiEvent::Disconnected);
        assert!(state.home_draft.as_str().is_empty());
    }

    #[test]
    fn plugins_follow_connection_and_keep_desktop_operations_independent() {
        use crate::platform::plugins::DesktopPluginChange;
        for (kind, tab) in [
            (ActiveBackendKind::Local, PluginTab::Desktop),
            (ActiveBackendKind::Remote, PluginTab::Desktop),
            (ActiveBackendKind::LocalDaemon, PluginTab::Server),
        ] {
            let mut state = ready_state(kind);
            state.plugin_search_buf.set("stale");
            assert!(apply_action(&mut state, UserAction::TogglePluginsDrawer).is_empty());
            assert!(state.show_plugins_drawer && state.plugin_search_buf.as_str().is_empty());
            assert_eq!(state.plugin_tab, tab);
            let install = UserAction::InstallPlugin {
                source: "pkg".into(),
            };
            assert_eq!(
                !apply_action(&mut state, install.clone()).is_empty(),
                kind == ActiveBackendKind::LocalDaemon
            );
            assert!(apply_action(&mut state, install).is_empty());
            let reload = UserAction::UpdateDesktopPlugins(DesktopPluginChange::Reload);
            assert_eq!(
                apply_action(&mut state, reload.clone()),
                vec![BackendCmd::UpdateDesktopPlugins(
                    DesktopPluginChange::Reload
                )]
            );
            assert!(apply_action(&mut state, reload).is_empty());
            state.desktop_plugins.active.push("review".into());
            apply_event(
                &mut state,
                UiEvent::DesktopPluginsUpdated(Err("invalid".into())),
            );
            assert_eq!(state.desktop_plugins.active, ["review"]);
            assert_eq!(state.desktop_plugin_error.as_deref(), Some("invalid"));
            assert_eq!(state.active_kind(), Some(kind));
            assert_eq!(
                state.server_plugins_loading,
                kind == ActiveBackendKind::LocalDaemon
            );
            apply_event(
                &mut state,
                UiEvent::DesktopPluginsUpdated(Ok(Box::default())),
            );
            assert!(
                state.desktop_plugins.active.is_empty() && state.desktop_plugin_error.is_none()
            );
            assert!(!state.desktop_plugins_loading);
        }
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
    fn a_replayed_setup_preview_cannot_reopen_the_apply_control() {
        let mut state = ready_state(ActiveBackendKind::LocalDaemon);
        let digest = "a".repeat(64);
        state.revisions.push(
            serde_json::from_value(serde_json::json!({
                "digest":digest,"manifest":{"id":"demo","name":"Demo","version":"1","preset":true,
                "schema_version":1,"orchestration":{"abi":2,"roles":["reader"],"state_version":1},
                "actions":[{"id":"start","operation":"trigger","title":"Start"}]}
            }))
            .unwrap(),
        );
        state.setup_digest = Some(digest.clone());
        state.session.thread_id = Some("thread".into());
        let mut review: Box<nuo_protocol::plugin::setup::SetupReview> =
            serde_json::from_value(serde_json::json!({
                "request":{"digest":digest,"schedule":"survey","session":"thread"},
                "trigger":"start","max_runs":1,"max_tasks":1,"plan":"reviewed",
                "added_grants":[],"readiness":{"parent":"hosted","default_route":"configured",
                "issues":[],"truncated":false},"decision":"tool","confirm":"b".repeat(64),"applied":false
            })).unwrap();
        let request = review.request.clone();
        let submit =
            |state: &mut AppState| apply_action(state, UserAction::SetupWorkflow(request.clone()));
        assert_eq!(
            submit(&mut state),
            [BackendCmd::SetupWorkflow(request.clone())]
        );
        apply_event(&mut state, UiEvent::BackendError("lost reply".into()));
        assert!(apply_event(&mut state, UiEvent::WorkflowReviewed(review.clone())).is_empty());
        assert!(state.setup_review.is_none());
        assert_eq!(
            submit(&mut state),
            [BackendCmd::SetupWorkflow(request.clone())]
        );
        review.request.schedule = "another".into();
        assert!(apply_event(&mut state, UiEvent::WorkflowReviewed(review.clone())).is_empty());
        assert!(state.setup_review.is_none() && !state.server_plugins_loading);
        assert_eq!(
            submit(&mut state),
            [BackendCmd::SetupWorkflow(request.clone())]
        );
        review.request = request.clone();
        review.confirm_expires_at = Some(Timestamp::UNIX_EPOCH);
        assert!(apply_event(&mut state, UiEvent::WorkflowReviewed(review)).is_empty());
        assert!(state.setup_review.is_none() && !state.server_plugins_loading);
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
            message_count: 1,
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
        apply_action(&mut state, UserAction::SelectThread("t-1".into()));
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "t-1".into(),
                draft_id: None,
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
    fn mcp_commands_require_an_idle_socket_session_and_an_explicit_server() {
        let submit = |state: &mut AppState, text: &str| {
            apply_action(state, UserAction::SendPrompt(text.into()))
        };
        {
            let mut state = ready_state(ActiveBackendKind::Local);
            state.session.thread_id = Some("t".into());
            assert!(!palette_commands(&state).contains(&ShellCommand::OpenMcp));
            assert!(submit(&mut state, "/mcp").is_empty());
            assert!(submit(&mut state, "/mcp reconnect tessera").is_empty());
            assert!(!state.modal_open());
        }
        let mut state = ready_state(ActiveBackendKind::LocalDaemon);
        assert!(submit(&mut state, "/mcp").is_empty());
        state.session.thread_id = Some("t".into());
        assert!(palette_commands(&state).contains(&ShellCommand::OpenMcp));
        state.session.is_streaming = true;
        assert!(submit(&mut state, "/mcp reconnect tessera").is_empty());
        state.session.is_streaming = false;
        for text in ["/mcp trust", "/mcp reconnect", "/mcp reconnect a b"] {
            assert!(submit(&mut state, text).is_empty());
        }
        assert!(!state.modal_open());
        state.composer_buf.set("/mcp reconnect tessera");
        assert_eq!(
            submit(&mut state, "/mcp reconnect tessera"),
            [BackendCmd::Capability {
                thread_id: "t".into(),
                action: Cap::Reconnect("tessera".into()),
            }]
        );
        assert!(state.composer_buf.as_str().is_empty());
        assert!(submit(&mut state, "/mcp reconnect tessera").is_empty());
        assert!(state.session.messages.is_empty());
        assert!(!state.session.is_streaming);
    }

    #[test]
    fn mcp_replies_never_reopen_a_closed_or_switched_session() {
        let mut state = ready_state(ActiveBackendKind::LocalDaemon);
        state.session.thread_id = Some("a".into());
        assert_eq!(
            apply_action(&mut state, UserAction::SendPrompt("/mcp".into())),
            [BackendCmd::Capability {
                thread_id: "a".into(),
                action: Cap::Refresh
            }]
        );
        let reply = |id: &str| UiEvent::Capabilities {
            thread_id: id.into(),
            snapshot: Default::default(),
        };
        apply_event(&mut state, reply("b"));
        assert!(state.session.capabilities.as_ref().unwrap().pending);
        apply_event(&mut state, reply("a"));
        assert!(!state.session.capabilities.as_ref().unwrap().pending);
        apply_action(&mut state, UserAction::CloseTopOverlay);
        apply_event(&mut state, reply("a"));
        assert!(!state.modal_open());
        state.composer_buf.set("unsent draft");
        apply_action(&mut state, UserAction::RunCommand(ShellCommand::OpenMcp));
        assert_eq!(state.composer_buf.as_str(), "unsent draft");
        apply_action(&mut state, UserAction::SelectThread("b".into()));
        apply_event(&mut state, reply("a"));
        assert!(!state.modal_open());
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

    fn wire_snapshot(round_counter: u64) -> ThreadSnapshot {
        ThreadSnapshot {
            pricing: Default::default(),
            thread_id: "t-1".into(),
            round_counter,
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
        }
    }

    fn opening_wire_thread() -> AppState {
        let mut state = ready_state(ActiveBackendKind::Remote);
        state.home_draft.set("First message");
        apply_action(&mut state, UserAction::SubmitDraft);
        let id = state.opening_draft.as_ref().unwrap().id;
        apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "t-1".into(),
                draft_id: Some(id),
            },
        );
        state
    }

    fn phase(id: &str, phase: ThreadPhase) -> UiEvent {
        UiEvent::ThreadPhaseChanged(nuo_protocol::ThreadPhaseUpdate {
            thread_id: id.into(),
            phase,
        })
    }

    #[test]
    fn wire_first_message_waits_for_snapshot_then_matching_ready_and_sends_once() {
        let mut state = opening_wire_thread();
        let ready = || phase("t-1", ThreadPhase::Ready);
        assert!(apply_event(&mut state, ready()).is_empty());
        assert!(matches!(
            apply_event(
                &mut state,
                UiEvent::ThreadSnapshotLoaded(Box::new(wire_snapshot(0)))
            )
            .as_slice(),
            [BackendCmd::QueueSnapshot { .. }]
        ));
        assert!(apply_event(&mut state, phase("other", ThreadPhase::Ready)).is_empty());
        assert!(state.threads.is_empty());
        assert_eq!(
            apply_event(&mut state, ready()),
            [BackendCmd::SendPrompt {
                thread_id: "t-1".into(),
                text: "First message".into()
            }]
        );
        assert!(apply_event(&mut state, ready()).is_empty());
        assert_eq!(state.threads.len(), 1);
        assert_eq!(state.threads[0].title, "First message");
    }

    #[test]
    fn failed_wire_preparation_keeps_edits_for_an_explicit_retry() {
        let mut state = opening_wire_thread();
        state.composer_buf.set("Updated message");
        let failure = || ThreadPhase::Failed {
            code: None,
            message: "Workspace unavailable".into(),
        };
        apply_event(&mut state, phase("other", failure()));
        assert!(state.session.first_prompt.is_some());
        apply_event(&mut state, phase("t-1", failure()));
        assert!(state.session.thread_id.is_none());
        assert!(state.tabs.open.is_empty());
        assert_eq!(state.home_draft.as_str(), "Updated message");
        assert!(apply_event(&mut state, phase("t-1", ThreadPhase::Ready)).is_empty());
        assert!(matches!(
            apply_action(&mut state, UserAction::SubmitDraft).as_slice(),
            [BackendCmd::CreateThread { .. }]
        ));
    }

    #[test]
    fn snapshot_clears_pending_state_and_requests_queue_snapshot_on_wire() {
        let mut state = ready_state(ActiveBackendKind::Remote);
        apply_action(&mut state, UserAction::SelectThread("t-1".into()));
        let snap = wire_snapshot(2);
        let mut late = snap.clone();
        late.thread_id = "other".into();
        assert!(apply_event(&mut state, UiEvent::ThreadSnapshotLoaded(Box::new(late))).is_empty());
        assert_eq!(state.session.thread_id.as_deref(), Some("t-1"));
        assert!(state.session.pending_room.is_none());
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
        assert!(state.session.pending_room.is_none());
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
