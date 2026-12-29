//! The live thread owns its inventory. Closing the dialog discards all content.
use super::{ActiveBackendKind, AppState, BackendCmd, TextBuf, ToastLevel, reducer};
use nuo_protocol::{
    McpServerInfo, McpServerState, SkillInfo, SkillPreview, ThreadContextSnapshot, ToolInfo,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CapabilityTab {
    #[default]
    Skills,
    Mcp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityAction {
    Open(CapabilityTab),
    Select(Option<String>),
    Refresh,
    Insert(String),
    Preview(String),
    ToggleSkill { name: String, enabled: bool },
    ToggleServer { name: String, enabled: bool },
    ToggleTool { name: String, enabled: bool },
    Reconnect(String),
}

/// Project the context at the Wire boundary. The dialog has no use for
/// permission scopes, model routing, schemas or unrelated tool metadata.
#[derive(Default)]
pub struct Inventory {
    pub skills: Vec<SkillInfo>,
    pub mcp: Vec<McpServerInfo>,
    pub tools: Vec<ToolInfo>,
}

impl std::fmt::Debug for Inventory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inventory")
            .field("skills", &self.skills.len())
            .field("mcp", &self.mcp.len())
            .field("tools", &self.tools.len())
            .finish()
    }
}

impl From<ThreadContextSnapshot> for Inventory {
    fn from(snapshot: ThreadContextSnapshot) -> Self {
        let mut tools = snapshot.tools;
        tools.retain_mut(|tool| {
            tool.parameters = None;
            tool.source.starts_with("mcp:")
        });
        Self {
            skills: snapshot.skills,
            mcp: snapshot.mcp,
            tools,
        }
    }
}

pub struct CapabilityPanel {
    pub tab: CapabilityTab,
    pub query: TextBuf,
    pub focus_search: bool,
    pub selected: Option<String>,
    pub skills: Vec<SkillInfo>,
    pub servers: Vec<McpServerInfo>,
    pub tools: Vec<ToolInfo>,
    pub preview: Option<SkillPreview>,
    pub pending: bool,
    pub error: Option<String>,
    pub read_only: bool,
    pub preview_id: Option<uuid::Uuid>,
}

impl std::fmt::Debug for CapabilityPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapabilityPanel")
            .field("tab", &self.tab)
            .field("pending", &self.pending)
            .finish_non_exhaustive()
    }
}

impl Default for CapabilityPanel {
    fn default() -> Self {
        Self {
            tab: CapabilityTab::Skills,
            query: TextBuf::new(256, ""),
            focus_search: true,
            selected: None,
            skills: vec![],
            servers: vec![],
            tools: vec![],
            preview: None,
            pending: false,
            error: None,
            read_only: false,
            preview_id: None,
        }
    }
}

impl CapabilityPanel {
    fn select(&mut self, selected: Option<String>) {
        self.focus_search = selected.is_none();
        self.selected = selected;
        self.preview = None;
        if self.preview_id.take().is_some() {
            self.pending = false;
        }
        self.error = None;
    }

    fn skill(&self, name: &str) -> Option<&SkillInfo> {
        self.skills
            .iter()
            .find(|s| s.name == name && !s.quarantined)
    }

    pub fn server_tools<'a>(
        &'a self,
        server: &'a McpServerInfo,
    ) -> impl Iterator<Item = &'a ToolInfo> {
        self.tools.iter().filter(move |t| {
            t.source.strip_prefix("mcp:") == Some(server.name.as_str())
                && server.tool_names.contains(&t.name)
        })
    }

    fn can_change(&self, action: &CapabilityAction) -> bool {
        use CapabilityAction::*;
        match action {
            ToggleSkill { name, enabled } => self.skill(name).is_some_and(|skill| {
                if *enabled {
                    skill.session_disabled
                } else {
                    skill.enabled
                }
            }),
            ToggleServer { name, enabled } => self
                .servers
                .iter()
                .any(|s| &s.name == name && (s.state == McpServerState::Disabled) == *enabled),
            ToggleTool { name, enabled } => self.servers.iter().any(|server| {
                server.state == McpServerState::Connected
                    && self
                        .server_tools(server)
                        .any(|t| &t.name == name && t.enabled != *enabled)
            }),
            // The slash form can reconnect one server before the initial query.
            Reconnect(name) => !name.trim().is_empty(),
            _ => false,
        }
    }

    pub(super) fn receive(&mut self, snapshot: Inventory) {
        self.skills = snapshot.skills;
        self.servers = snapshot.mcp;
        self.tools = snapshot.tools;
        self.skills.sort_by_cached_key(|s| s.name.to_lowercase());
        self.servers.sort_by_cached_key(|s| s.name.to_lowercase());
        self.pending = false;
        self.preview_id = None;
        self.preview = None;
        self.error = None;
        if self.selected.as_ref().is_some_and(|name| match self.tab {
            CapabilityTab::Skills => !self.skills.iter().any(|s| &s.name == name),
            CapabilityTab::Mcp => !self.servers.iter().any(|s| &s.name == name),
        }) {
            self.selected = None;
        }
    }

    pub(super) fn receive_preview(&mut self, id: uuid::Uuid, result: Option<SkillPreview>) {
        if self.preview_id != Some(id) {
            return;
        }
        self.preview_id = None;
        self.pending = false;
        self.preview = result.filter(|p| Some(&p.name) == self.selected.as_ref());
        if self.preview.is_none() {
            self.error = Some("Preview unavailable. Refresh to check skill status.".into());
        }
    }
}

pub(super) fn apply(state: &mut AppState, action: CapabilityAction) -> Vec<BackendCmd> {
    use CapabilityAction::*;
    let Some(kind @ (ActiveBackendKind::LocalDaemon | ActiveBackendKind::Remote)) =
        state.active_kind()
    else {
        state.toast(
            "Connect to a server to browse skills and MCP",
            ToastLevel::Warning,
        );
        return vec![];
    };
    let Some(thread_id) = state.session.thread_id.clone() else {
        state.toast(
            "Open a thread to browse skills and MCP",
            ToastLevel::Warning,
        );
        return vec![];
    };
    let remote = kind == ActiveBackendKind::Remote;
    if !matches!(action, Open(_) | Refresh | Select(_) | Insert(_)) && remote {
        state.toast(
            "Use a local Socket connection for previews and changes",
            ToastLevel::Warning,
        );
        return vec![];
    }
    if let Open(tab) = action
        && let Some(panel) = &mut state.session.capabilities
    {
        panel.tab = tab;
        panel.query.set("");
        panel.select(None);
        return vec![];
    }
    if let Select(selected) = action {
        if let Some(panel) = &mut state.session.capabilities {
            panel.select(selected);
        }
        return vec![];
    }
    if !matches!(action, Open(_) | Refresh)
        && (!state.is_idle() || state.session.activity.is_some())
    {
        state.toast(
            "Wait until the thread is idle to manage skills and MCP",
            ToastLevel::Warning,
        );
        return vec![];
    }
    if state
        .session
        .capabilities
        .as_ref()
        .is_some_and(|p| p.pending)
    {
        return vec![];
    }
    if state.session.capabilities.is_none() {
        let tab = match &action {
            Open(tab) => *tab,
            Reconnect(_) => CapabilityTab::Mcp,
            _ => return vec![],
        };
        reducer::close_modals(state);
        state.session.capabilities = Some(CapabilityPanel {
            tab,
            read_only: remote,
            ..Default::default()
        });
    }
    let Some(panel) = &mut state.session.capabilities else {
        return vec![];
    };
    let action = match action {
        Open(_) => Refresh,
        Insert(name) => {
            if !panel
                .skill(&name)
                .is_some_and(|s| s.enabled && s.allow_implicit_invocation)
                || !nuo_protocol::mention::can_mention_skill(&name)
            {
                panel.error = Some("This skill cannot be mentioned in a prompt.".into());
                return vec![];
            }
            let mut draft = state.composer_buf.as_str().into_owned();
            if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
                draft.push(' ');
            }
            draft.push_str(&format!("@skill:{name} "));
            if draft.len() >= super::COMPOSER_CAPACITY {
                panel.error = Some("The draft is too long to insert this skill.".into());
                return vec![];
            }
            state.composer_buf.set(&draft);
            state.last_completion_draft = draft;
            state.completions.clear();
            state.session.capabilities = None;
            state.focus_draft = true;
            return vec![];
        }
        Preview(name) => {
            if panel.selected.as_ref() != Some(&name)
                || panel.tab != CapabilityTab::Skills
                || !panel.skill(&name).is_some_and(|s| s.enabled)
            {
                return vec![];
            }
            let id = uuid::Uuid::new_v4();
            panel.preview_id = Some(id);
            panel.pending = true;
            panel.error = None;
            return vec![BackendCmd::PreviewSkill {
                thread_id,
                name,
                id,
            }];
        }
        Refresh => Refresh,
        _ if !panel.can_change(&action) => return vec![],
        Reconnect(ref name) | ToggleServer { ref name, .. } if name == "tessera" => {
            state.session.computer = None;
            action
        }
        _ => action,
    };
    panel.pending = true;
    panel.error = None;
    panel.preview = None;
    vec![BackendCmd::Capability { thread_id, action }]
}

#[cfg(test)]
mod tests {
    use super::CapabilityAction::*;
    use super::*;
    use crate::state::{ConnectionState, ShellCommand, UiEvent, UserAction};

    fn open(kind: ActiveBackendKind) -> AppState {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind,
                endpoint: "test".into(),
            },
            ..Default::default()
        };
        state.session.thread_id = Some("a".into());
        state.composer_buf.set("unsent 草稿");
        assert!(reducer::palette_commands(&state).contains(&ShellCommand::OpenSkills));
        assert_eq!(
            reducer::apply_action(&mut state, UserAction::RunCommand(ShellCommand::OpenSkills)),
            [BackendCmd::Capability {
                thread_id: "a".into(),
                action: Refresh
            }]
        );
        let skill = |name: &str| SkillInfo {
            name: name.into(),
            description: "Review".into(),
            version: None,
            enabled: true,
            session_disabled: false,
            allow_implicit_invocation: true,
            source: "user".into(),
            tags: vec![],
            quarantined: false,
        };
        let snapshot = ThreadContextSnapshot {
            skills: vec![
                skill("review"),
                skill("invalid target"),
                SkillInfo {
                    allow_implicit_invocation: false,
                    ..skill("tool")
                },
                SkillInfo {
                    enabled: false,
                    quarantined: true,
                    ..skill("blocked")
                },
                SkillInfo {
                    enabled: false,
                    session_disabled: true,
                    ..skill("off")
                },
            ],
            ..Default::default()
        };
        reducer::apply_event(
            &mut state,
            UiEvent::Capabilities {
                thread_id: "a".into(),
                snapshot: snapshot.into(),
            },
        );
        state
    }

    #[test]
    fn remote_browsing_and_insertion_do_not_send_or_change_a_session() {
        let mut state = open(ActiveBackendKind::Remote);
        assert!(state.session.capabilities.as_ref().unwrap().read_only);
        for action in [
            Reconnect("server".into()),
            Preview("review".into()),
            ToggleSkill {
                name: "review".into(),
                enabled: false,
            },
            ToggleTool {
                name: "tool".into(),
                enabled: false,
            },
            ToggleServer {
                name: "server".into(),
                enabled: true,
            },
        ] {
            assert!(apply(&mut state, action).is_empty());
        }
        for name in ["tool", "blocked", "invalid target", "off", "missing"] {
            assert!(apply(&mut state, Insert(name.into())).is_empty());
            assert_eq!(state.composer_buf.as_str(), "unsent 草稿");
        }
        assert!(apply(&mut state, Insert("review".into())).is_empty());
        assert_eq!(state.composer_buf.as_str(), "unsent 草稿 @skill:review ");
        assert!(state.focus_draft && !state.modal_open() && state.session.messages.is_empty());
    }

    #[test]
    fn reject_draft_truncation_and_host_denials_without_an_optimistic_change() {
        let mut state = open(ActiveBackendKind::LocalDaemon);
        let draft = "a".repeat(super::super::COMPOSER_CAPACITY - 1);
        state.composer_buf.set(&draft);
        apply(&mut state, Insert("review".into()));
        assert_eq!(state.composer_buf.as_str(), draft);
        assert!(state.modal_open());
        assert!(
            apply(
                &mut state,
                ToggleSkill {
                    name: "blocked".into(),
                    enabled: true
                }
            )
            .is_empty()
        );
        let enable = ToggleSkill {
            name: "off".into(),
            enabled: true,
        };
        assert_eq!(
            apply(&mut state, enable.clone()),
            [BackendCmd::Capability {
                thread_id: "a".into(),
                action: enable.clone()
            }]
        );
        assert!(apply(&mut state, enable).is_empty());
        assert!(
            !state
                .session
                .capabilities
                .as_ref()
                .unwrap()
                .skills
                .iter()
                .find(|s| s.name == "off")
                .unwrap()
                .enabled
        );
    }

    #[test]
    fn preview_replies_require_the_original_selection_and_request() {
        let mut state = open(ActiveBackendKind::LocalDaemon);
        let start = |state: &mut AppState| {
            apply(state, Select(Some("review".into())));
            let cmd = apply(state, Preview("review".into()));
            let [BackendCmd::PreviewSkill { id, .. }] = cmd.as_slice() else {
                panic!("no preview")
            };
            *id
        };
        let reply = |id| UiEvent::SkillPreview {
            thread_id: "a".into(),
            id,
            preview: Some(SkillPreview {
                name: "review".into(),
                body: "private body".into(),
                truncated: false,
            }),
        };
        let old = start(&mut state);
        apply(&mut state, Open(CapabilityTab::Mcp));
        apply(&mut state, Open(CapabilityTab::Skills));
        let current = start(&mut state);
        reducer::apply_event(&mut state, reply(old));
        assert!(state.session.capabilities.as_ref().unwrap().pending);
        reducer::apply_event(&mut state, reply(current));
        assert!(
            state
                .session
                .capabilities
                .as_ref()
                .unwrap()
                .preview
                .is_some()
        );
        assert!(!format!("{:?}", state.session).contains("private body"));
        reducer::apply_event(&mut state, UiEvent::Disconnected);
        reducer::apply_event(&mut state, reply(current));
        assert!(state.session.capabilities.is_none());
    }
}
