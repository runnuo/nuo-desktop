use super::*;
use crate::state::{ActiveBackendKind, ConnectionState};
use crate::ui::tests::click_named;
use nuo_protocol::{
    McpConnectionFailure as Failure, McpServerInfo, McpServerState as State, SkillInfo,
    SkillPreview, ToolInfo,
};
use optics_app::ui::Ui;

fn state(tab: Tab) -> AppState {
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "socket".into(),
        },
        ..Default::default()
    };
    state.session.thread_id = Some("test".into());
    state.session.capabilities = Some(CapabilityPanel {
        tab,
        skills: vec![SkillInfo {
            name: "review".into(),
            description: "Review a change.\nFocus on functional correctness.".into(),
            version: Some("1.2.3".into()),
            enabled: true,
            source: "repo".into(),
            tags: vec!["Quality".into(), "rust".into()],
            quarantined: false,
            session_disabled: false,
            allow_implicit_invocation: true,
        }],
        servers: vec![McpServerInfo {
            name: "design.studio".into(),
            state: State::Connected,
            tool_names: vec!["mcp__design_studio__capture".into()],
        }],
        tools: vec![ToolInfo {
            name: "mcp__design_studio__capture".into(),
            source: "mcp:design.studio".into(),
            enabled: true,
            description: "Take a screenshot of the workspace.".into(),
            parameters: None,
            risk: Some("read_only".into()),
            requires_user: true,
            requires_vision: false,
        }],
        ..Default::default()
    });
    state
}

fn panel(state: &mut AppState) -> &mut CapabilityPanel {
    state.session.capabilities.as_mut().unwrap()
}

fn compact(ui: &mut Ui, state: &mut AppState) -> String {
    let input = Input::new((760., 520.), 1. / 60.);
    let mut actions = vec![];
    ui.frame(&input, |f| {
        f.set_text_scale(1.5);
        state.icons.ensure(f);
        modal(state, f, &input, &mut actions);
    });
    assert!(actions.is_empty());
    assert_eq!(ui.stats().duplicate_count, 0);
    assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    ui.snapshot()
        .unwrap()
        .accessibility_nodes()
        .into_iter()
        .filter_map(|node| node.name)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn skill_actions_keep_the_original_name_and_do_not_submit() {
    let mut ui = Ui::headless().unwrap();
    let mut state = state(Tab::Skills);
    let name = String::from("review");
    assert_eq!(
        click_named(&mut ui, &mut state, "Details"),
        [UserAction::Capability(Action::Select(Some(name.clone())))]
    );
    panel(&mut state).selected = Some(name.clone());
    for (label, action) in [
        ("Preview", Action::Preview(name.clone())),
        ("Insert into prompt", Action::Insert(name.clone())),
        (
            "Disable skill",
            Action::ToggleSkill {
                name,
                enabled: false,
            },
        ),
        ("Back", Action::Select(None)),
        ("MCP servers", Action::Open(Tab::Mcp)),
        ("Refresh", Action::Refresh),
    ] {
        assert_eq!(
            click_named(&mut ui, &mut state, label),
            [UserAction::Capability(action)],
            "{label}"
        );
    }
}

#[test]
fn skill_search_preview_and_availability_at_high_text_scale() {
    let mut ui = Ui::headless().unwrap();
    let mut state = state(Tab::Skills);
    for query in ["QUality", "  review ", "REPO", "FUNCTIONAL"] {
        panel(&mut state).query.set(query);
        assert!(compact(&mut ui, &mut state).contains("Details"));
    }
    panel(&mut state).query.set("not found");
    assert!(compact(&mut ui, &mut state).contains("No matches"));
    panel(&mut state).selected = Some("review".into());
    panel(&mut state).preview = Some(SkillPreview {
        name: "review".into(),
        body: "# Instructions\nTest code.\0".into(),
        truncated: true,
    });
    let labels = compact(&mut ui, &mut state);
    for label in [
        "Enabled · repo · 1.2.3",
        "Quality · rust",
        "Focus on functional correctness.",
        "Insert into prompt",
        "Preview truncated",
        "# Instructions",
        "Test code.�",
    ] {
        assert!(labels.contains(label), "{label}: {labels}");
    }
    panel(&mut state).read_only = true;
    let labels = compact(&mut ui, &mut state);
    assert!(labels.contains("Insert into prompt"));
    assert!(!labels.contains("Disable skill"));
    assert!(!labels.contains("# Instructions"));
    panel(&mut state).read_only = false;
    panel(&mut state).skills[0].allow_implicit_invocation = false;
    assert!(!compact(&mut ui, &mut state).contains("Insert into prompt"));
    panel(&mut state).skills[0].enabled = false;
    assert!(!compact(&mut ui, &mut state).contains("Enable skill"));
    panel(&mut state).skills[0].session_disabled = true;
    assert!(compact(&mut ui, &mut state).contains("Enable skill"));
    panel(&mut state).skills[0].quarantined = true;
    let labels = compact(&mut ui, &mut state);
    assert!(labels.contains("Quarantined"));
    for hidden in [
        "Insert into prompt",
        "Enable skill",
        "Preview",
        "# Instructions",
    ] {
        assert!(!labels.contains(hidden), "{hidden}");
    }
}

#[test]
fn mcp_failure_categories_guide_trust_review_at_high_text_scale() {
    let mut ui = Ui::headless().unwrap();
    let mut state = state(Tab::Mcp);
    panel(&mut state).servers.clear();
    for (name, status) in [
        ("pending", State::Connecting),
        ("offline", State::Failed(Failure::Unavailable)),
        ("slow", State::Failed(Failure::Timeout)),
        ("review", State::Failed(Failure::TrustRequired)),
    ] {
        panel(&mut state).servers.push(McpServerInfo {
            name: name.into(),
            state: status,
            tool_names: vec![],
        });
    }
    let names = compact(&mut ui, &mut state);
    for label in ["Connecting", "Failed", "Timed out", "Review trust"] {
        assert!(names.contains(label), "{label}");
    }
    panel(&mut state).selected = Some("review".into());
    assert!(compact(&mut ui, &mut state).contains("Workspace Trust"));
}

#[test]
fn mcp_search_and_actions_use_the_connector_and_exact_tool_name() {
    let mut ui = Ui::headless().unwrap();
    let mut state = state(Tab::Mcp);
    let server = "design.studio".to_owned();
    for query in [" CAPTURE ", "screenshot", "Studio"] {
        panel(&mut state).query.set(query);
        assert!(compact(&mut ui, &mut state).contains("Connected · 1 tool"));
    }
    assert_eq!(
        click_named(&mut ui, &mut state, "Reconnect"),
        [UserAction::Capability(Action::Reconnect(server.clone()))]
    );
    panel(&mut state).selected = Some(server.clone());
    let mut other = panel(&mut state).tools[0].clone();
    other.source = "builtin".into();
    other.description = "must not appear".into();
    panel(&mut state).tools.push(other);
    let labels = compact(&mut ui, &mut state);
    assert!(labels.contains("Take a screenshot"));
    assert!(!labels.contains("must not appear"));
    assert_eq!(
        click_named(&mut ui, &mut state, "Disable tool"),
        [UserAction::Capability(Action::ToggleTool {
            name: "mcp__design_studio__capture".into(),
            enabled: false,
        })]
    );
    assert_eq!(
        click_named(&mut ui, &mut state, "Disable server"),
        [UserAction::Capability(Action::ToggleServer {
            name: server.clone(),
            enabled: false
        })]
    );
    panel(&mut state).read_only = true;
    let labels = compact(&mut ui, &mut state);
    for hidden in ["Reconnect", "Disable tool", "Disable server"] {
        assert!(!labels.contains(hidden), "{hidden}");
    }
    panel(&mut state).read_only = false;
    let info = &mut panel(&mut state).servers[0];
    info.state = State::Disabled;
    info.tool_names.clear();
    let labels = compact(&mut ui, &mut state);
    assert!(labels.contains("Disabled · 0 tools"));
    assert!(!labels.contains("Reconnect"));
    assert_eq!(
        click_named(&mut ui, &mut state, "Enable server"),
        [UserAction::Capability(Action::ToggleServer {
            name: server,
            enabled: true
        })]
    );
}

#[test]
fn typing_filters_search_then_continues_the_draft_after_insertion() {
    let mut ui = Ui::headless().unwrap();
    let mut state = state(Tab::Skills);
    state.composer_buf.set("保留");
    state.focus_draft = true;
    let type_text = |ui: &mut Ui, state: &mut AppState, text: &str| {
        let mut input = Input::new((1118., 740.), 1. / 60.);
        input.set_text(text);
        let actions = ui.frame(&input, |f| crate::ui::build(state, f, &input));
        assert!(actions.is_empty(), "{actions:?}");
        let snapshot = ui.snapshot().unwrap();
        ui.activate(&snapshot).unwrap();
    };
    type_text(&mut ui, &mut state, "");
    type_text(&mut ui, &mut state, "review");
    assert_eq!(panel(&mut state).query.as_str(), "review");
    assert_eq!(state.composer_buf.as_str(), "保留");
    for label in ["Details", "Insert into prompt"] {
        let actions = click_named(&mut ui, &mut state, label);
        assert_eq!(actions.len(), 1);
        for action in actions {
            assert!(crate::state::reducer::apply_action(&mut state, action).is_empty());
        }
    }
    assert!(state.session.capabilities.is_none());
    type_text(&mut ui, &mut state, "");
    type_text(&mut ui, &mut state, "please");
    assert_eq!(state.composer_buf.as_str(), "保留 @skill:review please");
}
