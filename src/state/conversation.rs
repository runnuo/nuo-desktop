//! Desktop owns reusable choices. The server owns membership of a live thread.
use super::{ActiveBackendKind, AppState, PluginAdmission, PluginKind};
use nuo_protocol::{RoomConfig, RoomMember};
use optics_app::ui::TextBuf;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    #[default]
    Default,
    Agent(String),
    Group(String),
}

impl Target {
    pub fn agent(id: Option<String>) -> Self {
        id.map_or(Self::Default, Self::Agent)
    }

    pub fn role(&self) -> Option<&str> {
        match self {
            Self::Agent(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub selected: Target,
    pub groups: Vec<RoomConfig>,
    pub recent: Vec<Target>,
}

impl Choices {
    pub fn select(&mut self, target: Target) {
        self.recent.retain(|t| *t != target);
        self.recent.insert(0, target.clone());
        self.recent.truncate(3);
        self.selected = target;
    }

    pub fn group(&self, name: &str) -> Option<&RoomConfig> {
        self.groups.iter().find(|g| g.name.as_deref() == Some(name))
    }
}

/// Only new threads can release a first prompt. Invitations never send a draft.
#[derive(Debug)]
pub enum RoomSetup {
    AwaitReady(RoomConfig),
    Inviting(String),
    AwaitConfirmation {
        expected: RoomConfig,
        command: String,
    },
}

pub struct Picker {
    pub focus_input: bool,
    pub query: TextBuf,
    pub name: TextBuf,
    pub members: Option<Vec<RoomMember>>,
    pub editing: Option<String>,
    pub confirm_delete: bool,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            focus_input: true,
            query: TextBuf::new(256, ""),
            name: TextBuf::new(256, ""),
            members: None,
            editing: None,
            confirm_delete: false,
        }
    }
}

pub struct Agent {
    pub member: RoomMember,
    pub description: String,
    pub available: bool,
}

pub struct TargetInfo {
    pub label: String,
    pub detail: String,
    pub unavailable: bool,
}

impl AppState {
    pub fn supports_targets(&self) -> bool {
        matches!(
            self.active_kind(),
            Some(ActiveBackendKind::Remote | ActiveBackendKind::LocalDaemon)
        )
    }

    pub fn agents(&self) -> Vec<Agent> {
        let mut agents = self
            .server_plugins
            .iter()
            .filter(|p| p.kind == PluginKind::Agent)
            .map(|p| Agent {
                member: RoomMember::new(
                    &p.id,
                    if p.name.is_empty() || p.name.len() > 96 {
                        &p.id
                    } else {
                        &p.name
                    },
                ),
                description: p.description.clone().unwrap_or_default(),
                available: matches!(
                    p.admission,
                    PluginAdmission::Trusted | PluginAdmission::NotRequired
                ),
            })
            .collect::<Vec<_>>();
        if !agents.iter().any(|a| a.member.id == "developer") {
            agents.insert(
                0,
                Agent {
                    member: RoomMember::new("developer", "Developer"),
                    description: "Built-in coding agent".into(),
                    available: true,
                },
            );
        }
        agents
    }

    pub fn target_label(&self) -> String {
        self.target_info(&self.choices.selected, &self.agents())
            .label
    }

    pub fn target_info(&self, target: &Target, agents: &[Agent]) -> TargetInfo {
        match target {
            Target::Default => TargetInfo {
                label: "Nuo".into(),
                detail: "Default assistant".into(),
                unavailable: false,
            },
            Target::Agent(id) => {
                let agent = agents.iter().find(|a| a.member.id == *id);
                let unavailable = agent.is_some_and(|a| !a.available);
                let detail = if unavailable {
                    "Approval required".into()
                } else if let Some(a) = agent.filter(|a| !a.description.trim().is_empty()) {
                    a.description
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    format!("@{id}")
                };
                TargetInfo {
                    label: agent.map_or_else(|| id.clone(), |a| a.member.name.clone()),
                    detail,
                    unavailable,
                }
            }
            Target::Group(name) => {
                let group = self.choices.group(name);
                let error = group
                    .ok_or_else(|| "Group unavailable".to_owned())
                    .and_then(|room| Self::validate_members(room, agents))
                    .err();
                TargetInfo {
                    label: name.clone(),
                    unavailable: error.is_some(),
                    detail: error.unwrap_or_else(|| {
                        format!("{} members", group.map_or(0, |g| g.members.len()))
                    }),
                }
            }
        }
    }

    pub fn blocked_agent(&self, id: &str) -> bool {
        self.server_plugins.iter().any(|p| {
            p.kind == PluginKind::Agent
                && p.id == id
                && !matches!(
                    p.admission,
                    PluginAdmission::Trusted | PluginAdmission::NotRequired
                )
        })
    }

    pub fn can_invite(&self, id: &str) -> bool {
        self.supports_targets()
            && self.is_idle()
            && self.session.activity.is_none()
            && self.session.thread_id.is_some()
            && self.session.first_prompt.is_none()
            && match &self.session.room {
                Some(room) => {
                    room.members.len() < nuo_protocol::room::MAX_ROOM_MEMBERS
                        && !room.members.iter().any(|m| m.id == id)
                }
                None => self
                    .session
                    .agent_id
                    .as_deref()
                    .is_some_and(|lead| lead != id),
            }
    }

    pub fn invite(&self, id: &str) -> Option<String> {
        if !self.can_invite(id)
            || !self
                .agents()
                .iter()
                .any(|a| a.available && a.member.id == id)
        {
            return None;
        }
        let text = if let Some(room) = &self.session.room {
            let mut next = room.clone();
            next.members.push(RoomMember::new(id, id));
            next.validate().ok()?;
            format!("/room add {id}")
        } else {
            let lead = self.session.agent_id.as_deref()?;
            room_command(
                &RoomConfig::new(vec![RoomMember::new(lead, lead), RoomMember::new(id, id)])
                    .ok()?,
            )
            .ok()?
        };
        Some(text)
    }
}

pub fn room_command(room: &RoomConfig) -> Result<String, String> {
    room.validate()?;
    let ids = room
        .members
        .iter()
        .map(|m| m.id.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut cmd = format!(
        "/room create {ids} --mode {} --max-turns {}",
        room.mode.as_str(),
        room.max_turns_per_round
    );
    if let Some(name) = &room.name {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        cmd.push_str(&format!(" --name \"{escaped}\""));
    }
    Ok(cmd)
}

pub fn matches_room(expected: &RoomConfig, actual: &RoomConfig) -> bool {
    expected.name == actual.name
        && expected.mode == actual.mode
        && expected.max_turns_per_round == actual.max_turns_per_round
        && expected
            .members
            .iter()
            .map(|m| &m.id)
            .eq(actual.members.iter().map(|m| &m.id))
}

pub fn scope(mode: &super::StartupMode) -> Option<&'static str> {
    match mode {
        super::StartupMode::Managed => Some("managed"),
        super::StartupMode::LocalDaemon => Some("socket"),
        _ => None,
    }
}

impl AppState {
    pub fn change_choices(&mut self, mode: &super::StartupMode) {
        if let Some(key) = self.choice_scope {
            self.saved_choices
                .insert(key.into(), std::mem::take(&mut self.choices));
        }
        self.choice_scope = scope(mode);
        self.choices = self
            .choice_scope
            .and_then(|key| self.saved_choices.remove(key))
            .unwrap_or_default();
        self.target_picker = None;
    }
    pub fn validate_group(&self, room: &RoomConfig) -> Result<(), String> {
        Self::validate_members(room, &self.agents())
    }

    fn validate_members(room: &RoomConfig, agents: &[Agent]) -> Result<(), String> {
        room.validate()?;
        for m in &room.members {
            if !agents.iter().any(|a| a.member.id == m.id && a.available) {
                return Err(format!(
                    "Agent @{} is unavailable. Check the group and installed agents.",
                    m.id
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        BackendCmd, ConnectionState, PluginSummary, StartupMode, UiEvent, UserAction,
        reducer::{apply_action, apply_event},
    };

    fn group_state() -> AppState {
        let mut state = AppState::new(&StartupMode::LocalDaemon, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        };
        state.server_plugins.push(PluginSummary {
            version: None,
            description: None,
            keywords: vec![],
            kind: PluginKind::Agent,
            id: "reviewer".into(),
            name: "Reviewer".into(),
            runtime: "data".into(),
            admission: PluginAdmission::Trusted,
        });
        let mut group =
            RoomConfig::new(state.agents().into_iter().map(|a| a.member).collect()).unwrap();
        group.name = Some("Team".into());
        apply_action(&mut state, UserAction::SaveGroup(group));
        state
    }

    #[test]
    fn group_choices_round_trip_in_their_own_profile() {
        let mut state = group_state();
        let json = serde_json::to_string(&state.config_snapshot()).unwrap();
        let saved = serde_json::from_str(&json).unwrap();
        let restored = AppState::with_config(&StartupMode::LocalDaemon, None, saved);
        assert_eq!(restored.choices, state.choices);
        state.change_choices(&StartupMode::Managed);
        assert_eq!(state.choices, Choices::default());
        state.change_choices(&StartupMode::LocalDaemon);
        assert_eq!(state.choices, restored.choices);
        state.server_plugins.clear();
        state.home_draft.set("unsent");
        assert!(apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        assert_eq!(state.home_draft.as_str(), "unsent");
        apply_action(&mut state, UserAction::DeleteGroup("Team".into()));
        assert_eq!(state.choices, Choices::default());
    }

    #[test]
    fn invite_keeps_live_identity_draft_and_saved_groups_independent() {
        let mut state = group_state();
        state.session.thread_id = Some("current".into());
        state.session.agent_id = Some("developer".into());
        state.composer_buf.set("unfinished");
        let before = state.choices.clone();
        assert!(state.invite("developer").is_none());
        assert!(state.invite("missing").is_none());
        let cmds = apply_action(&mut state, UserAction::Invite("reviewer".into()));
        assert!(
            matches!(cmds.as_slice(),[BackendCmd::SlashCommand{thread_id,text}] if thread_id=="current" && text.starts_with("/room create developer reviewer "))
        );
        assert_eq!(state.composer_buf.as_str(), "unfinished");
        assert!(state.session.room.is_none());
        assert_eq!(state.choices, before);
        assert!(state.invite("reviewer").is_none());
        state.session.pending_room = None;
        state.session.room = before.groups.first().cloned();
        assert!(state.invite("reviewer").is_none());
        apply_action(&mut state, UserAction::MentionMember("reviewer".into()));
        assert_eq!(state.composer_buf.as_str(), "unfinished @reviewer ");
        state.session.is_streaming = true;
        assert!(state.invite("developer").is_none());
    }

    #[test]
    fn group_launch_freezes_membership_and_never_falls_back_to_lead() {
        use nuo_protocol::{
            CommandEffect, CommandResult, RoundEvent, ThreadPhase, ThreadPhaseUpdate,
        };
        for failure in ["rejection", "mismatch", "navigation", "disconnect"] {
            let mut state = group_state();
            state.home_draft.set("unsent");
            let cmds = apply_action(&mut state, UserAction::SubmitDraft);
            let [
                BackendCmd::CreateThread {
                    role: Some(role),
                    draft_id,
                    ..
                },
            ] = cmds.as_slice()
            else {
                panic!("expected group lead")
            };
            assert_eq!(role, "developer");
            state.choices.groups.clear();
            apply_event(
                &mut state,
                UiEvent::ThreadSubscribed {
                    thread_id: "group".into(),
                    draft_id: *draft_id,
                },
            );
            let ready = || {
                UiEvent::ThreadPhaseChanged(ThreadPhaseUpdate {
                    thread_id: "group".into(),
                    phase: ThreadPhase::Ready,
                })
            };
            assert!(apply_event(&mut state, ready()).is_empty());
            state.session.snapshot_received = true;
            let cmds = apply_event(&mut state, ready());
            let [BackendCmd::SlashCommand { text, .. }] = cmds.as_slice() else {
                panic!("expected room setup")
            };
            assert!(text.starts_with("/room create developer reviewer "));
            assert!(apply_event(&mut state, ready()).is_empty());
            state.composer_buf.set("latest");
            assert!(apply_action(&mut state, UserAction::SendPrompt("latest".into())).is_empty());
            let ack = || UiEvent::RoundEventReceived {
                thread_id: "group".into(),
                event: Box::new(RoundEvent::CommandResult {
                    name: "room".into(),
                    args: text.strip_prefix("/room ").unwrap().into(),
                    result: if failure == "rejection" {
                        CommandResult::Error {
                            message: "denied".into(),
                            detail: None,
                        }
                    } else {
                        CommandResult::Ack {
                            title: "ready".into(),
                            detail: None,
                        }
                    },
                    effect: CommandEffect::Mutation,
                }),
            };
            match failure {
                "navigation" => {
                    apply_action(&mut state, UserAction::CreateThread);
                }
                "disconnect" => {
                    apply_event(&mut state, UiEvent::Disconnected);
                }
                _ => assert!(matches!(
                    apply_event(&mut state, ack()).as_slice(),
                    [BackendCmd::UnsubscribeThread, BackendCmd::SaveConfig(_)]
                )),
            }
            assert!(apply_event(&mut state, ack()).is_empty());
            assert_eq!(state.home_draft.as_str(), "latest");
            assert!(state.session.thread_id.is_none());
        }
    }
}
