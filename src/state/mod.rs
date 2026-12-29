//! Pure, IO-free application state for `nuo-desktop` (`[INV-DESK-03]`).

pub(crate) mod capabilities;
pub(crate) mod computer_use;
pub(crate) mod conversation;
pub(crate) mod discover;
pub(crate) mod folders;
pub mod reducer;
pub mod session_view;
pub mod settings;
pub(crate) mod workflow;

use std::path::PathBuf;

pub use crate::platform::config::ThreadFolder;
use crate::platform::config::{DesktopConfig, RemoteProfile};
use crate::state::settings::{
    AccentChoice, InspectorTab, SettingsTab, ThemeMode, default_inspector_width,
    default_sidebar_width, default_text_scale,
};
use nuo_protocol::{
    ComposerCompletion, PermissionDecision, PluginAdmission, PluginInventory, PluginKind,
    ProviderPickerSnapshot, QueuedMessage, RoundEvent, StateDelta, ThreadSnapshot, TodoStatus,
};
use optics_app::ui::TextBuf;
use optics_app::ui::patterns::{ToastLevel, ToastQueue};

#[cfg(test)]
pub use session_view::{
    ChatMessage, ChatRole, PendingPermission, PendingQuestion, ToolCard, ToolCardStatus,
};
pub use session_view::{SessionView, ThreadItem};
const COMPOSER_CAPACITY: usize = 16 * 1024;

/// Explicit startup / connection mode selected by CLI flags or the user.
#[derive(Clone, PartialEq, Eq)]
pub enum StartupMode {
    /// Monolithic in-process agent orchestration backed by `nuo-desktop`'s own
    /// XDG thread store (no external `nuo-server` required).
    Local,
    /// Private native plugin host launched and owned by this desktop.
    Managed,
    /// Connect as a pure Wire client to a live local `nuo-server` daemon.
    LocalDaemon,
    /// Connect as a pure Wire client to a remote `ws://` or `wss://` `nuo-server`.
    Remote { url: String, token: Option<String> },
}

impl StartupMode {
    pub fn progress(&self) -> &'static str {
        match self {
            Self::Local => "Starting Nuo…",
            Self::Managed => "Starting local plugins…",
            Self::LocalDaemon => "Finding the Nuo server…",
            Self::Remote { .. } => "Connecting to the Nuo server…",
        }
    }
}

// The connection label is also visible in logs and diagnostic snapshots.
// Never render credentials or an unvalidated, possibly credential-bearing URL.
impl std::fmt::Debug for StartupMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Local => "Local",
            Self::Managed => "Local plugins",
            Self::LocalDaemon => "LocalDaemon",
            Self::Remote { .. } => "Remote",
        })
    }
}

/// Which backend is currently driving the desktop workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveBackendKind {
    Local,
    LocalDaemon,
    Remote,
}

/// Both network transports are the same product mode. Their actual
/// capabilities still depend on the authenticated transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    Standalone,
    Managed,
    Client,
}

impl RunMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standalone => "Standalone",
            Self::Managed => "Local plugins",
            Self::Client => "Client",
        }
    }
}

impl ActiveBackendKind {
    pub fn mode(self) -> RunMode {
        match self {
            Self::Local => RunMode::Standalone,
            Self::LocalDaemon | Self::Remote => RunMode::Client,
        }
    }

    pub fn label(self) -> &'static str {
        self.mode().label()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionPage {
    #[default]
    Modes,
    Socket,
    WebSocket,
    SaveProfile,
    Profiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionChange {
    Standalone,
    Managed,
    Socket,
    WebSocket,
    Disconnect,
}

#[derive(Default)]
pub struct ConnectionPanel {
    pub page: ConnectionPage,
    pub pending: Option<ConnectionChange>,
    pub issue: Option<String>,
}

/// Connection lifecycle state rendered in the top bar and status footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting {
        label: String,
    },
    Ready {
        kind: ActiveBackendKind,
        endpoint: String,
    },
    Error(String),
}

/// Lightweight UI projection of a [`nuo_protocol::PluginInventoryEntry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSummary {
    pub version: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub kind: PluginKind,
    pub id: String,
    pub name: String,
    pub runtime: String,
    pub admission: PluginAdmission,
}

impl PluginSummary {
    pub fn from_inventory(inventory: &PluginInventory) -> Vec<Self> {
        inventory
            .entries
            .iter()
            .map(|entry| Self {
                kind: entry.kind,
                id: entry.id.clone(),
                name: entry.origin.as_ref().map_or_else(
                    || entry.name.clone(),
                    |o| {
                        format!(
                            "{} · {}/{}@{}",
                            entry.name,
                            o.extension,
                            o.member,
                            o.revision.chars().take(12).collect::<String>()
                        )
                    },
                ),
                version: entry.version.clone(),
                description: entry.description.clone(),
                keywords: entry.metadata.keywords.clone(),
                runtime: entry.runtime.clone(),
                admission: entry.admission,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginTab {
    Desktop,
    Server,
}

/// Events emitted by the background Tokio runtime to the `optics` main thread.
#[derive(Debug)]
pub enum UiEvent {
    LoginPending {
        id: uuid::Uuid,
        prompt: discover::LoginPrompt,
    },
    ManagedStarted,
    PluginConnections(discover::ConnectionList),
    CachedArtwork(std::sync::Arc<crate::backend::catalog::artwork::Artwork>),
    Discover(Box<discover::Reply>),
    ConnectionArtwork(
        uuid::Uuid,
        std::sync::Arc<crate::backend::catalog::artwork::Artwork>,
    ),
    ListingArtwork(std::sync::Arc<crate::backend::catalog::artwork::Artwork>),
    Connecting {
        label: String,
    },
    Connected {
        kind: ActiveBackendKind,
        endpoint: String,
    },
    Disconnected,
    DesktopPluginsUpdated(Result<Box<crate::platform::plugins::DesktopPlugins>, String>),
    PluginInventoryLoaded(Vec<PluginSummary>),
    ExtensionsLoaded(
        Vec<nuo_protocol::extension_contract::ExtensionRevision>,
        Vec<nuo_protocol::plugin::bundle::Revision>,
        Vec<nuo_protocol::plugin::bundle::Binding>,
    ),
    ChangeReviewed(Box<nuo_protocol::plugin::management::ChangeReview>),
    WorkflowHistoryLoaded(Box<nuo_protocol::plugin::history::HistoryResponse>),
    WorkflowReviewed(Box<nuo_protocol::plugin::setup::SetupReview>),
    ExtensionResult(nuo_ui_view::UiView),
    PluginActionCompleted {
        summary: String,
        plugins: Vec<PluginSummary>,
    },
    ThreadsLoaded(Vec<ThreadItem>),
    ThreadUpserted(ThreadItem),
    ThreadRemoved(String),
    ThreadSubscribed {
        thread_id: String,
        draft_id: Option<uuid::Uuid>,
    },
    ThreadCreationFailed {
        draft_id: uuid::Uuid,
        error: String,
    },
    ThreadSnapshotLoaded(Box<ThreadSnapshot>),
    ThreadPhaseChanged(nuo_protocol::ThreadPhaseUpdate),
    PermissionsCleared {
        thread_id: String,
    },
    Capabilities {
        thread_id: String,
        snapshot: capabilities::Inventory,
    },
    SkillPreview {
        thread_id: String,
        id: uuid::Uuid,
        preview: Option<nuo_protocol::SkillPreview>,
    },
    ProviderPickerLoaded(ProviderPickerSnapshot),
    LocalProviderConfigured,
    ProviderSwitched {
        provider: String,
        model: String,
    },
    ConversationCleared {
        thread_id: String,
    },
    RoundEventReceived {
        thread_id: String,
        event: Box<RoundEvent>,
    },
    StateDeltaUpdated {
        thread_id: String,
        delta: Box<StateDelta>,
    },
    ComposerCompletions {
        text: String,
        cursor: usize,
        items: Vec<ComposerCompletion>,
    },
    ClipboardCopied(String),
    StatusUpdated(String),
    SlashFailed {
        thread_id: String,
        text: String,
        error: String,
    },
    BackendError(String),
}

/// Commands shared by the command palette, menus, and keyboard shortcuts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellCommand {
    NewThread,
    RefreshThreads,
    ToggleSidebar,
    ToggleInspector,
    OpenSettings,
    OpenModelPicker,
    OpenConnection,
    OpenProviderConnections,
    OpenWorkflows,
    OpenMarketplace,
    OpenPlugins,
    OpenMcp,
    OpenSkills,
    ToggleFind,
    CopyTranscript,
    ExportTranscript,
    InterruptRound,
    CloseTab,
    ReopenClosedTab,
    CycleTheme,
    SelectTheme(ThemeMode),
    SelectAccent(AccentChoice),
    SelectInspector(InspectorTab),
    OpenThread { id: String, label: String },
}

impl ShellCommand {
    pub fn label(&self) -> String {
        match self {
            Self::NewThread => "New thread".to_string(),
            Self::RefreshThreads => "Refresh threads".to_string(),
            Self::ToggleSidebar => "Toggle sidebar".to_string(),
            Self::ToggleInspector => "Toggle inspector".to_string(),
            Self::OpenSettings => "Open settings".to_string(),
            Self::OpenModelPicker => "Switch model".to_string(),
            Self::OpenConnection => "Run mode and servers".to_string(),
            Self::OpenProviderConnections => "Connections".to_string(),
            Self::OpenWorkflows => "Workflows".to_string(),
            Self::OpenMarketplace => "Browse marketplace".to_string(),
            Self::OpenPlugins => "Open plugins".to_string(),
            Self::OpenSkills => "Skills".to_string(),
            Self::OpenMcp => "MCP servers".to_string(),
            Self::ToggleFind => "Find in transcript".to_string(),
            Self::CopyTranscript => "Copy transcript".to_string(),
            Self::ExportTranscript => "Export transcript…".to_string(),
            Self::InterruptRound => "Stop current turn".to_string(),
            Self::CloseTab => "Close current thread".to_string(),
            Self::ReopenClosedTab => "Reopen closed thread".to_string(),
            Self::CycleTheme => "Cycle color scheme".to_string(),
            Self::SelectTheme(mode) => format!("Color scheme: {}", mode.short_label()),
            Self::SelectAccent(accent) => format!("Accent: {}", accent.label()),
            Self::SelectInspector(tab) => format!("Inspector: {}", tab.label()),
            Self::OpenThread { label, .. } => label.clone(),
        }
    }

    pub fn hint(&self) -> Option<&'static str> {
        match self {
            Self::NewThread => Some("Ctrl+N"),
            Self::OpenMarketplace => Some("Ctrl+Shift+X"),
            Self::ToggleSidebar => Some("Ctrl+B"),
            Self::ToggleInspector => Some("Ctrl+Alt+B"),
            Self::OpenSettings => Some("Ctrl+,"),
            Self::OpenModelPicker => Some("Ctrl+M"),
            Self::ToggleFind => Some("Ctrl+F"),
            Self::CloseTab => Some("Ctrl+W"),
            Self::ReopenClosedTab => Some("Ctrl+Shift+T"),
            _ => None,
        }
    }
}

/// Actions emitted by immediate-mode UI interactions during a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum UserAction {
    Discover(discover::DiscoverAction),
    SwitchLocal,
    SwitchManaged,
    SwitchLocalDaemon,
    SwitchRemote {
        url: String,
        token: Option<String>,
    },
    UpdateDesktopPlugins(crate::platform::plugins::DesktopPluginChange),
    RefreshPlugins,
    ManageWorkflow(nuo_protocol::plugin::management::WorkflowChange),
    QueryWorkflowHistory(nuo_protocol::plugin::history::HistoryQuery),
    SetupWorkflow(nuo_protocol::plugin::setup::WorkflowSetup),
    InvokeExtension(nuo_protocol::plugin::bundle::Invocation),
    ApprovePlugin {
        kind: PluginKind,
        id: String,
    },
    RevokePlugin {
        kind: PluginKind,
        id: String,
    },
    ReloadPlugins(PluginKind),
    ActivateMember {
        digest: String,
        group: String,
        id: String,
    },
    RemoveDistribution(String),
    InstallPlugin {
        source: String,
    },
    UninstallPlugin {
        kind: PluginKind,
        id: String,
    },
    SaveRemoteProfile {
        name: String,
        url: String,
        token: Option<String>,
    },
    DeleteRemoteProfile(String),
    CycleTheme,
    SetThemeMode(ThemeMode),
    SetAccent(AccentChoice),
    SetReducedMotion(bool),
    SetTextScale(f32),
    RefreshThreads,
    ShowHome,
    CreateThread,
    SubmitDraft,
    ConfigureLocalProvider,
    SelectThread(String),
    CreateFolder(String),
    RenameFolder {
        id: String,
        name: String,
    },
    RemoveFolder(String),
    MoveToFolder {
        thread_id: String,
        folder_id: Option<String>,
    },
    RequestDelete(String),
    ConfirmDelete,
    SetWorkspace(String),
    SwitchWorkspace(String),
    SendPrompt(String),
    InspectCapture(computer_use::Side),
    DismissCaptures,
    Capability(capabilities::CapabilityAction),
    InterruptRound,
    ResolvePermission {
        thread_id: String,
        request_id: String,
        decision: PermissionDecision,
    },
    ToggleQuestionOption {
        question_idx: usize,
        option_label: String,
        multi_select: bool,
    },
    SubmitQuestion,
    SelectTarget(conversation::Target),
    SaveGroup(nuo_protocol::RoomConfig),
    DeleteGroup(String),
    Invite(String),
    MentionMember(String),
    SwitchModel {
        provider: String,
        model: String,
    },
    OpenModelPicker,
    CloseModelPicker,
    ToggleFavorite(String),
    RefreshProviderModels,
    SubmitStdin(String),
    CancelStdin,
    ToggleCommandDetails(usize),
    ToggleReasoning {
        msg_idx: Option<usize>,
    },
    SetToolCardExpanded {
        tool_id: String,
        expanded: bool,
    },
    ToggleUiNode {
        key: String,
        default_open: bool,
    },
    SelectUiTab {
        key: String,
        index: usize,
    },
    RetryUiScope(String),
    ReportUiRenderIssue {
        scope: String,
        reason: String,
    },
    CopyText(String),
    CopyTranscript,
    ExportTranscript,
    ExportTranscriptTo {
        path: String,
        content: String,
    },
    RequestCompletion {
        text: String,
        cursor: usize,
    },
    RenameThread {
        id: String,
        title: String,
    },
    ResetLayout,
    TogglePluginsDrawer,
    OpenPluginTab(PluginTab),
    ToggleConnectionPanel,
    Disconnect,
    // ---- shell / layout / navigation -----------------------------------
    ToggleSidebar,
    ToggleInspector,
    ToggleTodos,
    SelectInspectorTab(InspectorTab),
    SetSidebarWidth(f32),
    SetInspectorWidth(f32),
    OpenPalette,
    RunCommand(ShellCommand),
    OpenSettings,
    CloseSettings,
    SelectSettingsTab(SettingsTab),
    ToggleFind,
    CloseFind,
    NextFindMatch,
    PrevFindMatch,
    TabSelect(usize),
    TabClose(usize),
    TabReopen,
    TogglePinThread(String),
    ToggleQueuePaused,
    RemoveQueued(String),
    ClearQueue,
    CloseTopOverlay,
}

/// Commands dispatched from the pure reducer to the background Tokio runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum BackendCmd {
    SignIn {
        id: uuid::Uuid,
        entry: Box<crate::backend::catalog::Entry>,
        target: discover::ConnectionTarget,
    },
    CancelSignIn(uuid::Uuid),
    CopyLogin(ProviderKey),
    Discover(Box<discover::Request>),
    Connect(StartupMode),
    ConfigureLocalProvider {
        provider: String,
        model: String,
        api_key: ProviderKey,
    },
    UpdateDesktopPlugins(crate::platform::plugins::DesktopPluginChange),
    RefreshPlugins,
    ManageWorkflow(nuo_protocol::plugin::management::WorkflowChange),
    QueryWorkflowHistory(nuo_protocol::plugin::history::HistoryQuery),
    SetupWorkflow(nuo_protocol::plugin::setup::WorkflowSetup),
    InvokeExtension(nuo_protocol::plugin::bundle::Invocation),
    ApprovePlugin {
        kind: PluginKind,
        id: String,
    },
    RevokePlugin {
        kind: PluginKind,
        id: String,
    },
    ReloadPlugins(PluginKind),
    ActivateMember {
        digest: String,
        group: String,
        id: String,
    },
    RemoveDistribution(String),
    InstallPlugin {
        source: String,
    },
    UninstallPlugin {
        kind: PluginKind,
        id: String,
    },
    SaveConfig(DesktopConfig),
    RefreshThreads,
    CreateThread {
        project: String,
        draft_id: Option<uuid::Uuid>,
        role: Option<String>,
    },
    SelectThread(String),
    UnsubscribeThread,
    DeleteThread(String),
    RenameThread {
        id: String,
        title: Option<String>,
    },
    SendPrompt {
        thread_id: String,
        text: String,
    },
    FollowUp {
        thread_id: String,
        text: String,
    },
    QueueSnapshot {
        thread_id: String,
    },
    SlashCommand {
        thread_id: String,
        text: String,
    },
    Capability {
        thread_id: String,
        action: capabilities::CapabilityAction,
    },
    PreviewSkill {
        thread_id: String,
        name: String,
        id: uuid::Uuid,
    },
    CompleteComposer {
        thread_id: Option<String>,
        request_id: u64,
        text: String,
        cursor: usize,
    },
    RemoveQueued {
        thread_id: String,
        input_id: String,
    },
    ClearQueue {
        thread_id: String,
    },
    SetQueuePaused {
        thread_id: String,
        paused: bool,
    },
    ToggleFavorite {
        model: String,
    },
    RefreshProviderModels,
    Interrupt {
        thread_id: String,
    },
    ResolvePermission {
        thread_id: String,
        request_id: String,
        decision: PermissionDecision,
    },
    AnswerQuestion {
        thread_id: String,
        request_id: String,
        answers: Vec<Vec<String>>,
    },
    ReplyStdin {
        thread_id: String,
        request_id: String,
        text: String,
    },
    SwitchModel {
        thread_id: String,
        provider: String,
        model: String,
    },
    CopyToClipboard(String),
    ExportTranscript {
        path: String,
        content: String,
    },
    Disconnect,
    Shutdown,
}

/// Session retained for keyboard navigation and startup restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabEntry {
    pub thread_id: String,
    pub title: String,
}

/// Session history, persisted using the original open_tabs config key.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TabBarState {
    pub open: Vec<TabEntry>,
    pub active: usize,
    pub closed: Vec<TabEntry>,
}

impl TabBarState {
    pub const MAX_CLOSED: usize = 24;

    pub fn active_entry(&self) -> Option<&TabEntry> {
        self.open.get(self.active)
    }

    pub fn active_thread_id(&self) -> Option<&str> {
        self.active_entry().map(|e| e.thread_id.as_str())
    }

    /// Ensure `thread_id` is open and becomes the active tab.
    pub fn focus(&mut self, thread_id: &str, title: Option<&str>) {
        let idx = if let Some(idx) = self
            .open
            .iter()
            .position(|entry| entry.thread_id == thread_id)
        {
            if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
                self.open[idx].title = title.to_string();
            }
            idx
        } else {
            self.open.push(TabEntry {
                thread_id: thread_id.to_string(),
                title: title
                    .filter(|t| !t.trim().is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| short_id(thread_id)),
            });
            self.open.len() - 1
        };
        self.active = idx;
    }

    /// Close the tab at `index`, returning the thread id to select next (if any).
    pub fn close(&mut self, index: usize) -> Option<String> {
        if index >= self.open.len() {
            return None;
        }
        let removed = self.open.remove(index);
        self.closed.push(removed);
        if self.closed.len() > Self::MAX_CLOSED {
            let overflow = self.closed.len() - Self::MAX_CLOSED;
            self.closed.drain(..overflow);
        }
        if self.open.is_empty() {
            self.active = 0;
            return None;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = self.active.min(self.open.len() - 1);
        }
        self.active_thread_id().map(str::to_string)
    }

    /// Reopen the most recently closed tab and focus it.
    pub fn reopen(&mut self) -> Option<TabEntry> {
        let entry = self.closed.pop()?;
        self.open.push(entry.clone());
        self.active = self.open.len() - 1;
        Some(entry)
    }

    /// Refresh cached titles from the latest thread list and drop stale tabs.
    pub fn retain_existing(&mut self, threads: &[ThreadItem]) {
        let active_id = self.active_thread_id().map(str::to_string);
        self.open
            .retain(|tab| threads.iter().any(|thread| thread.id == tab.thread_id));
        for tab in &mut self.open {
            if let Some(thread) = threads.iter().find(|t| t.id == tab.thread_id) {
                tab.title = thread.title.clone();
            }
        }

        if let Some(active_id) = active_id
            && let Some(idx) = self.open.iter().position(|t| t.thread_id == active_id)
        {
            self.active = idx;
        } else {
            self.active = self.active.min(self.open.len().saturating_sub(1));
        }
    }

    pub fn set_title(&mut self, thread_id: &str, title: &str) {
        if let Some(entry) = self.open.iter_mut().find(|e| e.thread_id == thread_id)
            && !title.trim().is_empty()
        {
            entry.title = title.to_string();
        }
    }
}

/// Command palette state.
pub struct PaletteState {
    pub open: bool,
    pub query: TextBuf,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self {
            open: false,
            query: TextBuf::new(256, ""),
        }
    }
}

/// In-transcript find bar state.
pub struct FindState {
    pub open: bool,
    pub query: TextBuf,
    pub current: usize,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            open: false,
            query: TextBuf::new(256, ""),
            current: 0,
        }
    }
}

enum DraftSource {
    Home,
    Session(String),
}

/// Only the matching subscription may transfer the draft.
pub struct OpeningDraft {
    id: uuid::Uuid,
    workspace: PathBuf,
    room: Option<nuo_protocol::RoomConfig>,
    source: DraftSource,
}

#[derive(Clone, PartialEq)]
pub struct ProviderKey(String);

impl ProviderKey {
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for ProviderKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProviderKey([redacted])")
    }
}

pub struct LocalProviderForm {
    pub anthropic: bool,
    pub model: TextBuf,
    pub key: TextBuf,
}

impl Default for LocalProviderForm {
    fn default() -> Self {
        Self {
            anthropic: false,
            model: TextBuf::new(256, ""),
            key: TextBuf::new(8192, ""),
        }
    }
}

/// Root UI state owned on the `optics` main thread.
pub struct AppState {
    pub discover: discover::Discover,
    pub managed: bool,
    pub plugin_model: Option<(String, String)>,
    pub plugin_model_names: std::collections::HashMap<(String, String), String>,
    pub connection: ConnectionState,
    pub workspace_path: PathBuf,
    /// Server paths belong only to this connection, never the desktop config.
    pub server_workspace: PathBuf,
    pub threads: Vec<ThreadItem>,
    pub thread_filter_buf: TextBuf,
    pub session: SessionView,
    pub pending_delete: Option<String>,
    pub drafts: std::collections::HashMap<String, String>,
    pub thread_folders: Vec<ThreadFolder>,
    pub collapsed_folders: std::collections::HashSet<String>,
    pub sidebar: crate::ui::sidebar::SidebarState,
    pub prefer_inspector: bool,
    pub rails_compete: bool,
    pub composer_buf: TextBuf,
    /// The home draft is never persisted or sent through the backend.
    pub home_draft: TextBuf,
    pub focus_draft: bool,
    pub opening_draft: Option<OpeningDraft>,
    pub server_workspace_buf: TextBuf,
    pub stdin_reply_buf: TextBuf,
    pub choices: conversation::Choices,
    pub target_picker: Option<conversation::Picker>,
    pub saved_choices: std::collections::BTreeMap<String, conversation::Choices>,
    pub choice_scope: Option<&'static str>,
    pub show_model_picker: bool,
    pub local_picker: Option<ProviderPickerSnapshot>,
    pub local_provider: LocalProviderForm,
    pub desktop_plugins: crate::platform::plugins::DesktopPlugins,
    pub desktop_plugins_loading: bool,
    pub desktop_plugin_error: Option<String>,
    pub plugin_tab: PluginTab,
    pub server_plugins: Vec<PluginSummary>,
    pub distributions: Vec<nuo_protocol::extension_contract::ExtensionRevision>,
    pub revisions: Vec<nuo_protocol::plugin::bundle::Revision>,
    pub bindings: Vec<nuo_protocol::plugin::bundle::Binding>,
    pub setup_values: std::collections::BTreeMap<String, TextBuf>,
    pub workflow_id: TextBuf,
    pub workflow_review: Option<Box<nuo_protocol::plugin::management::ChangeReview>>,
    pub(crate) workflow_form: Option<workflow::FormDraft>,
    pub(crate) pending_wait_change: Option<workflow::PendingWait>,
    pub workflow_history: Option<Box<nuo_protocol::plugin::history::HistoryResponse>>,
    pub workflow_export_verified_only: bool,
    pub workflow_values: std::collections::BTreeMap<String, TextBuf>,
    pub setup_digest: Option<String>,
    pub setup_id: TextBuf,
    pub setup_prompt: TextBuf,
    pub setup_review: Option<Box<nuo_protocol::plugin::setup::SetupReview>>,
    pub(crate) pending_setup: Option<nuo_protocol::plugin::setup::WorkflowSetup>,
    pub extension_result: Option<nuo_ui_view::UiView>,
    pub server_plugins_loading: bool,
    pub show_plugins_drawer: bool,
    pub show_connection_panel: bool,
    pub connection_panel: ConnectionPanel,
    pub theme_mode: ThemeMode,
    pub profiles: Vec<RemoteProfile>,
    pub remote_name_buf: TextBuf,
    pub status_message: Option<String>,
    pub sandbox_dir: Option<String>,
    pub remote_url_buf: TextBuf,
    pub remote_token_buf: TextBuf,
    // ---- workspace shell ------------------------------------------------
    pub accent: AccentChoice,
    pub reduced_motion: bool,
    pub text_scale: f32,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub inspector_open: bool,
    pub inspector_width: f32,
    pub inspector_tab: InspectorTab,
    pub todos_expanded: bool,
    pub pinned_threads: Vec<String>,
    pub tabs: TabBarState,
    pub palette: PaletteState,
    pub find: FindState,
    pub settings_open: bool,
    pub settings_tab: SettingsTab,
    pub model_search_buf: TextBuf,
    pub plugin_search_buf: TextBuf,
    pub toasts: ToastQueue,
    /// Client-side follow-up queue used by the monolithic local backend (the
    /// Wire backends own their queue server-side and push `QueueUpdated`).
    pub local_queue: Vec<QueuedMessage>,
    pub local_queue_paused: bool,
    /// Next client request id for `CompleteComposer` round trips.
    pub next_completion_request: u64,
    /// Latest completion items from the backend.
    pub completions: Vec<ComposerCompletion>,
    /// Last composer draft sent for completion (avoids re-querying every frame).
    pub last_completion_draft: String,
    /// Editable thread title bound to the inspector's rename row.
    pub rename_title_buf: TextBuf,
    /// One-shot request for the UI thread to open the transcript save dialog.
    pub pending_export: bool,
    pub icons: crate::ui::icons::IconSet,
    pub(crate) listing_images: crate::ui::listing_images::ListingImages,
    pub(crate) capture_textures: crate::ui::capture_texture::CaptureTextures,
    pub(crate) view_stage: crate::ui::stage::ViewStage,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(&StartupMode::Local, None, Vec::new())
    }
}

impl AppState {
    pub fn current_thread(&self) -> Option<&ThreadItem> {
        let id = self.session.thread_id.as_deref()?;
        self.threads.iter().find(|t| t.id == id)
    }

    pub fn default_workspace(&self) -> &std::path::Path {
        if self.active_kind() == Some(ActiveBackendKind::Remote) {
            &self.server_workspace
        } else {
            &self.workspace_path
        }
    }

    fn set_default_workspace(&mut self, path: PathBuf) {
        if self.active_kind() == Some(ActiveBackendKind::Remote) {
            self.server_workspace = path;
        } else {
            self.workspace_path = path;
        }
    }

    pub fn session_workspace(&self) -> String {
        if let Some(root) = &self.session.workspace_root {
            return root.display().to_string();
        }
        self.current_thread()
            .map(|t| t.workspace.clone())
            .unwrap_or_else(|| self.default_workspace().display().to_string())
    }

    pub fn local_model(&self) -> Option<&str> {
        self.local_picker
            .as_ref()?
            .rows
            .iter()
            .find(|row| row.key_ready && !row.model.trim().is_empty())
            .map(|row| row.model.as_str())
    }

    pub fn is_idle(&self) -> bool {
        self.active_kind().is_some()
            && self.opening_draft.is_none()
            && self.session.pending_room.is_none()
            && !self.session.is_streaming
            && self.effective_queue().0.is_empty()
            && self.session.pending_permission.is_none()
            && self.session.pending_question.is_none()
            && self.session.pending_stdin.is_none()
    }

    pub fn modal_open(&self) -> bool {
        self.pending_delete.is_some()
            || self
                .session
                .computer
                .as_ref()
                .is_some_and(|c| c.detail.is_some())
            || self.session.capabilities.is_some()
            || self.discover.modal()
            || self.target_picker.is_some()
            || self.show_model_picker
            || self.settings_open
            || self.show_connection_panel
            || self.show_plugins_drawer
            || self.palette.open
    }

    pub fn new(
        initial_mode: &StartupMode,
        sandbox_dir: Option<String>,
        profiles: Vec<RemoteProfile>,
    ) -> Self {
        let mut config = DesktopConfig {
            profiles,
            ..DesktopConfig::default()
        };
        config.sidebar_open = true;
        Self::with_config(initial_mode, sandbox_dir, config)
    }

    pub fn with_config(
        initial_mode: &StartupMode,
        sandbox_dir: Option<String>,
        config: DesktopConfig,
    ) -> Self {
        let mut config = config.sanitized();
        let choice_scope = conversation::scope(initial_mode);
        if let Some(role) = config.default_role.take() {
            let key = if config.managed { "managed" } else { "socket" };
            config
                .conversations
                .entry(key.into())
                .or_default()
                .select(conversation::Target::Agent(role));
        }
        let choices = choice_scope
            .and_then(|key| config.conversations.remove(key))
            .unwrap_or_default();
        // A command-line mode override must never subscribe to another
        // profile's tabs or start a thread with an unavailable agent.
        if config.managed != (*initial_mode == StartupMode::Managed) {
            config.open_tabs.clear();
            config.active_thread = None;
        }
        let (initial_url, initial_token) = match initial_mode {
            StartupMode::Remote { url, token } => (url.as_str(), token.as_deref().unwrap_or("")),
            _ => ("", ""),
        };
        let workspace_path = config
            .workspace_path
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let mut tabs = TabBarState::default();
        for id in &config.open_tabs {
            tabs.open.push(TabEntry {
                thread_id: id.clone(),
                title: short_id(id),
            });
        }
        if let Some(active) = &config.active_thread
            && !tabs.open.iter().any(|t| &t.thread_id == active)
        {
            tabs.open.push(TabEntry {
                thread_id: active.clone(),
                title: short_id(active),
            });
        }
        tabs.active = config
            .active_thread
            .as_ref()
            .and_then(|id| tabs.open.iter().position(|t| &t.thread_id == id))
            .unwrap_or(0);
        if tabs.open.is_empty() {
            tabs.active = 0;
        }
        Self {
            connection: ConnectionState::Disconnected,
            workspace_path,
            server_workspace: PathBuf::new(),
            threads: Vec::new(),
            thread_filter_buf: TextBuf::new(256, ""),
            session: SessionView::default(),
            pending_delete: None,
            drafts: Default::default(),
            thread_folders: config.thread_folders,
            collapsed_folders: Default::default(),
            sidebar: Default::default(),
            prefer_inspector: false,
            rails_compete: false,
            composer_buf: TextBuf::new(COMPOSER_CAPACITY, ""),
            home_draft: TextBuf::new(16 * 1024, ""),
            opening_draft: None,
            server_workspace_buf: TextBuf::new(4096, ""),
            focus_draft: false,
            stdin_reply_buf: TextBuf::new(512, ""),
            choices,
            choice_scope,
            saved_choices: config.conversations,
            target_picker: None,
            show_model_picker: false,
            managed: *initial_mode == StartupMode::Managed,
            discover: Default::default(),
            plugin_model: None,
            plugin_model_names: Default::default(),
            local_picker: None,
            local_provider: Default::default(),
            desktop_plugins: Default::default(),
            desktop_plugins_loading: false,
            desktop_plugin_error: None,
            plugin_tab: PluginTab::Desktop,
            server_plugins: Vec::new(),
            distributions: vec![],
            revisions: vec![],
            bindings: vec![],
            setup_values: Default::default(),
            workflow_id: TextBuf::new(48, ""),
            workflow_review: None,
            workflow_form: None,
            pending_wait_change: None,
            workflow_history: None,
            workflow_export_verified_only: false,
            workflow_values: Default::default(),
            setup_digest: None,
            setup_id: TextBuf::new(128, ""),
            setup_prompt: TextBuf::new(4096, ""),
            setup_review: None,
            pending_setup: None,
            extension_result: None,
            server_plugins_loading: false,
            show_plugins_drawer: false,
            show_connection_panel: false,
            connection_panel: ConnectionPanel::default(),
            theme_mode: config.theme_mode,
            profiles: config.profiles.clone(),
            remote_name_buf: TextBuf::new(128, ""),
            status_message: None,
            sandbox_dir,
            remote_url_buf: TextBuf::new(512, initial_url),
            remote_token_buf: TextBuf::new(512, initial_token),
            accent: config.accent,
            reduced_motion: config.reduced_motion,
            text_scale: config.text_scale,
            sidebar_open: config.sidebar_open,
            sidebar_width: config.sidebar_width,
            inspector_open: config.inspector_open,
            inspector_width: config.inspector_width,
            inspector_tab: InspectorTab::Todos,
            todos_expanded: false,
            pinned_threads: config.pinned_threads.clone(),
            tabs,
            palette: PaletteState::default(),
            find: FindState::default(),
            settings_open: false,
            settings_tab: SettingsTab::Appearance,
            model_search_buf: TextBuf::new(128, ""),
            plugin_search_buf: TextBuf::new(128, ""),
            toasts: ToastQueue::new(),
            local_queue: Vec::new(),
            local_queue_paused: false,
            next_completion_request: 1,
            completions: Vec::new(),
            last_completion_draft: String::new(),
            rename_title_buf: TextBuf::new(256, ""),
            pending_export: false,
            icons: crate::ui::icons::IconSet::default(),
            listing_images: Default::default(),
            capture_textures: Default::default(),
            view_stage: Default::default(),
        }
    }

    /// Snapshot the persisted portion of UI state.
    pub fn config_snapshot(&self) -> DesktopConfig {
        DesktopConfig {
            profiles: self.profiles.clone(),
            theme_mode: self.theme_mode,
            accent: self.accent,
            reduced_motion: self.reduced_motion,
            text_scale: self.text_scale,
            sidebar_open: self.sidebar_open,
            sidebar_width: self.sidebar_width,
            inspector_open: self.inspector_open,
            inspector_width: self.inspector_width,
            managed: self.managed,
            pinned_threads: self.pinned_threads.clone(),
            thread_folders: self.thread_folders.clone(),
            open_tabs: self
                .tabs
                .open
                .iter()
                .map(|tab| tab.thread_id.clone())
                .collect(),
            active_thread: self
                .tabs
                .active_entry()
                .map(|entry| entry.thread_id.clone())
                .or_else(|| self.session.thread_id.clone()),
            default_role: None,
            conversations: {
                let mut saved = self.saved_choices.clone();
                if let Some(key) = self.choice_scope {
                    saved.insert(key.into(), self.choices.clone());
                }
                saved
            },
            workspace_path: Some(self.workspace_path.display().to_string()),
        }
        .sanitized()
    }

    pub fn active_kind(&self) -> Option<ActiveBackendKind> {
        match &self.connection {
            ConnectionState::Ready { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self.active_kind(), Some(ActiveBackendKind::Local))
    }

    pub fn needs_provider(&self) -> bool {
        (self.is_local() && self.local_model().is_none())
            || (self.managed && self.plugin_model.is_none())
    }

    pub fn is_pinned(&self, thread_id: &str) -> bool {
        self.pinned_threads.iter().any(|id| id == thread_id)
    }

    pub fn toggle_pin(&mut self, thread_id: &str) {
        if let Some(pos) = self.pinned_threads.iter().position(|id| id == thread_id) {
            self.pinned_threads.remove(pos);
        } else {
            self.pinned_threads.push(thread_id.to_string());
        }
    }

    /// Push a transient toast notification.
    pub fn toast(&mut self, text: impl Into<String>, level: ToastLevel) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.toasts.push(&text, level, 0.0);
    }

    /// Number of tasks in the active session plus progress counts.
    pub fn todo_progress(&self) -> (usize, usize) {
        let total = self.session.todos.len();
        let done = self
            .session
            .todos
            .iter()
            .filter(|t| matches!(t.status, TodoStatus::Completed | TodoStatus::Cancelled))
            .count();
        (done, total)
    }

    /// Combined queue rows for the active session (server queue for Wire
    /// backends, local queue for the monolithic backend).
    pub fn effective_queue(&self) -> (&[QueuedMessage], bool) {
        if self.is_local() {
            (&self.local_queue, self.local_queue_paused)
        } else {
            (&self.session.queue, self.session.queue_paused)
        }
    }

    /// Apply a backend `StateDelta` to the active session projection.
    pub fn apply_state_delta(&mut self, thread_id: &str, delta: &StateDelta) {
        if self.session.thread_id.as_deref() != Some(thread_id) {
            return;
        }
        if let Some(provider) = &delta.provider {
            self.session.provider = provider.clone();
        }
        if let Some(model) = &delta.model {
            self.session.model = model.clone();
        }
        if let Some(effort) = &delta.effort {
            self.session.effort = Some(effort.clone());
        }
        if delta.thinking.is_some() {
            self.session.thinking = delta.thinking;
        }
        if let Some(tokens) = &delta.context_tokens {
            self.session.context_tokens = Some(tokens.tokens);
        }
        if let Some(activity) = &delta.activity {
            self.session.activity = Some(activity.clone());
        }
    }

    pub fn reset_layout_defaults(&mut self) {
        self.sidebar_open = true;
        self.sidebar_width = default_sidebar_width();
        self.inspector_open = false;
        self.inspector_width = default_inspector_width();
        self.text_scale = default_text_scale();
        self.reduced_motion = false;
    }
}

fn short_id(id: &str) -> String {
    let trimmed: String = id.chars().take(8).collect();
    if id.len() > 8 {
        format!("{trimmed}…")
    } else {
        trimmed
    }
}
