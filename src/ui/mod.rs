//! Immediate-mode `optics-ui` view layer (`[INV-DESK-03]`).
//!
//! The workbench can be exercised with `optics_ui::Ui::headless()` in CI.

mod chat;
mod composer;
pub mod icons;
mod inspector;
pub mod layout;
pub mod markdown;
mod overlays;
mod sidebar;
pub mod theme;
mod titlebar;
pub mod view_renderer;
mod workflows;

use optics_app::Application;
use optics_ui::patterns::{SplitOpts, split_handle};
use optics_ui::{Align, Frame, Input, Insets, key};

use crate::state::{AppState, UserAction};
use crate::ui::layout::{INSPECTOR_MAX, INSPECTOR_MIN, LayoutMetrics, SIDEBAR_MAX, SIDEBAR_MIN};

fn project_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

fn choose_workspace(actions: &mut Vec<UserAction>) {
    if let Some(uri) = optics_window::pick_folder(Some("Select Nuo Workspace"))
        && let Some(path) = optics_window::file_uri_to_path(&uri)
    {
        actions.push(UserAction::SetWorkspace(path));
    }
}

// Frame::flex applies to the next node. Give the space its own node so
// neighboring controls retain their intrinsic sizes and hit targets.
fn flex_spacer(f: &mut Frame<'_>) {
    f.row().flex(1.0).show(|_| {});
}

/// Render one frame of the desktop workbench and return any triggered
/// [`UserAction`]s.
pub fn build(state: &mut AppState, frame: &mut Frame<'_>, input: &Input) -> Vec<UserAction> {
    let mut actions = Vec::new();
    if state.pending_export {
        state.pending_export = false;
        overlays::export_transcript_dialog(state, &mut actions);
    }

    theme::apply(
        frame,
        state.theme_mode,
        Application::prefers_dark(),
        state.accent,
    );
    state.icons.ensure(frame);
    frame.set_text_scale(state.text_scale);
    frame.set_reduced_motion(state.reduced_motion);

    let has_overlay = state.modal_open() || state.find.open;
    if has_overlay && !state.palette.open && input.pressed_keys().any(|ev| ev.key == key::ESCAPE) {
        actions.push(UserAction::CloseTopOverlay);
        frame.consume_key(key::ESCAPE);
    }

    let metrics = LayoutMetrics::compute(state, input);
    state.rails_compete = state.sidebar_open
        && state.inspector_open
        && (metrics.sidebar_w == 0.0 || metrics.inspector_w == 0.0);
    let root_p = theme::palette(frame);

    frame
        .column()
        .flex(1.0)
        .cross(Align::Stretch)
        .gap(0.0)
        .bg(root_p.bg_base)
        .show(|f| {
            titlebar::build(state, f, &mut actions, &metrics);

            f.push_id("workbench");
            f.row().flex(1.0).cross(Align::Stretch).gap(0.0).show(|f| {
                if metrics.sidebar_w > 0.0 {
                    sidebar::build(state, f, &mut actions, metrics.sidebar_w);
                    let mut width = metrics.sidebar_w;
                    let opts = SplitOpts {
                        stacked: false,
                        min_size: SIDEBAR_MIN,
                        max_size: SIDEBAR_MAX
                            .min(metrics.window_w - layout::MAIN_MIN - metrics.inspector_w),
                        ..SplitOpts::default()
                    };
                    if split_handle(f, "sidebar_split", &mut width, &opts) {
                        actions.push(UserAction::SetSidebarWidth(width));
                    }
                }

                // Centered session column (dock width) on the main surface
                let main_p = theme::palette(f);
                f.column()
                    .flex(1.0)
                    .cross(Align::Stretch)
                    .bg(main_p.bg_base)
                    .show(|f| {
                        f.row()
                            .flex(1.0)
                            .align(Align::Center)
                            .cross(Align::Stretch)
                            .show(|f| {
                                f.column()
                                    .width(metrics.dock_w)
                                    .cross(Align::Stretch)
                                    .show(|f| {
                                        if state.session.thread_id.is_none() {
                                            chat::welcome(state, f, &mut actions, &metrics);
                                            return;
                                        }
                                        chat::build(state, f, &mut actions, &metrics);
                                        f.column()
                                            .cross(Align::Stretch)
                                            .gap(6.0)
                                            .padding(Insets::trbl(0.0, 0.0, 16.0, 0.0))
                                            .show(|f| {
                                                overlays::checkpoints(
                                                    metrics.dock_w,
                                                    state,
                                                    f,
                                                    &mut actions,
                                                );
                                                composer::build(
                                                    state,
                                                    f,
                                                    input,
                                                    &mut actions,
                                                    &metrics,
                                                );
                                            });
                                        if chat::empty(state) && metrics.window_h >= 610.0 {
                                            flex_spacer(f);
                                        }
                                    });
                            });
                    });

                if metrics.inspector_w > 0.0 {
                    let mut width = metrics.window_w - metrics.inspector_w;
                    let opts = SplitOpts {
                        stacked: false,
                        min_size: (metrics.window_w - INSPECTOR_MAX)
                            .max(layout::MAIN_MIN + metrics.sidebar_w),
                        max_size: metrics.window_w - INSPECTOR_MIN,
                        ..SplitOpts::default()
                    };
                    if split_handle(f, "inspector_split", &mut width, &opts) {
                        actions.push(UserAction::SetInspectorWidth(metrics.window_w - width));
                    }
                    inspector::build(state, f, &mut actions, metrics.inspector_w);
                }
            });
            f.pop_id();

            overlays::modals(state, f, input, &mut actions);
            state.toasts.show(f);
        });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::session_view::{ModelOption, PendingStdin};
    use crate::state::{
        ChatMessage, ChatRole, PendingPermission, PendingQuestion, PluginSummary, StartupMode,
        ThreadItem, ToolCard, ToolCardStatus,
    };
    use nuo_protocol::{
        PermissionRequest, PluginAdmission, PluginKind, StdinRequest, UserQuestion,
        UserQuestionOption, UserQuestionRequest,
    };
    use optics_ui::{Ui, key, mods};

    fn demo_model() -> ModelOption {
        ModelOption {
            provider: "anthropic".to_string(),
            provider_name: "Anthropic".to_string(),
            model: "claude-sonnet".to_string(),
            display_name: "Claude Sonnet".to_string(),
            key_ready: true,
            favorite: false,
            last_used_ms: None,
            effort: Some("high".to_string()),
            thinking: Some(true),
            effort_levels: vec!["low".into(), "high".into()],
            protocol: "anthropic-messages".into(),
            base_url: String::new(),
            builtin: true,
            context_window: 200_000,
        }
    }

    #[test]
    fn headless_ui_renders_full_workbench_without_overflow_or_duplicate_ids() {
        let mut ui = Ui::headless().expect("optics headless UI initializes without GPU");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::Local,
            endpoint: "in-process".to_string(),
        };
        state.show_connection_panel = true;
        state.show_plugins_drawer = true;
        state.show_model_picker = true;
        state.inspector_open = true;
        state.server_plugins = vec![PluginSummary {
            version: Some("1.0.0".into()),
            description: Some("Example extension".into()),
            keywords: vec!["example".into()],
            kind: PluginKind::Agent,
            id: "developer".to_string(),
            name: "Developer".to_string(),
            runtime: "data".to_string(),
            admission: PluginAdmission::Trusted,
        }];
        state.threads = vec![ThreadItem {
            id: "t-1".to_string(),
            title: "Build Workbench".to_string(),
            workspace: "/data/projects/runnuo".to_string(),
            status: "Idle".to_string(),
            message_count: 2,
            updated_at: 100,
        }];
        state.session.thread_id = Some("t-1".to_string());
        state.session.provider = "anthropic".to_string();
        state.session.model = "claude-sonnet".to_string();
        state.session.context_tokens = Some(12_450);
        state.session.available_models = vec![demo_model()];
        state.session.messages = vec![
            ChatMessage {
                role: ChatRole::User,
                text: "Explain the architecture".to_string(),
                reasoning: None,
                reasoning_expanded: false,
                tool_cards: Vec::new(),
                speaker_id: None,
                speaker_name: None,
            },
            ChatMessage {
                role: ChatRole::Assistant,
                text: "# Overview\n- Wire-only UI\n```rust\nfn main() {}\n```".to_string(),
                reasoning: Some("Checking invariants...".to_string()),
                reasoning_expanded: true,
                tool_cards: vec![ToolCard {
                    id: "call-1".to_string(),
                    name: "fs_read".to_string(),
                    arguments: "{\"path\":\"Cargo.toml\"}".to_string(),
                    status: ToolCardStatus::Done,
                    duration_ms: Some(12),
                    output: "ok".to_string(),
                    ui_view: None,
                }],
                speaker_id: None,
                speaker_name: None,
            },
        ];
        state
            .session
            .ui_view_state
            .set_card_expanded("call-1".into(), true);
        state.session.pending_permission = Some(PendingPermission {
            thread_id: "t-1".to_string(),
            request: PermissionRequest {
                id: "perm-1".to_string(),
                tool: "exec".to_string(),
                label: "Run cargo test".to_string(),
                description: "Execute unit tests".to_string(),
                arguments: "cargo test".to_string(),
                scope: "cargo test".to_string(),
                suggested_scope: None,
                elevation: false,
                one_off: false,
                hazard: Default::default(),
                origin: None,
                preview: None,
                submission: None,
            },
        });
        state.session.pending_question = Some(PendingQuestion::new(
            "t-1".to_string(),
            UserQuestionRequest {
                id: "q-1".to_string(),
                questions: vec![UserQuestion {
                    header: Some("Mode".to_string()),
                    question: "Pick a target".to_string(),
                    options: vec![
                        UserQuestionOption {
                            label: "Embedded".to_string(),
                            description: Some("In-process".to_string()),
                        },
                        UserQuestionOption {
                            label: "Daemon".to_string(),
                            description: Some("Local server".to_string()),
                        },
                    ],
                    multi_select: false,
                }],
                origin: None,
            },
        ));
        state.session.pending_stdin = Some(PendingStdin {
            thread_id: "t-1".to_string(),
            request: StdinRequest {
                id: "stdin-1".to_string(),
                command: "ssh-add".to_string(),
                prompt: "Passphrase".to_string(),
                secret: true,
            },
        });

        let mut input = Input::new((1280.0, 800.0), 1.0 / 60.0);
        input.set_cursor(1270.0, 790.0);
        let actions = ui.frame(&input, |frame| build(&mut state, frame, &input));
        assert!(actions.is_empty());
        let stats = ui.stats();
        assert!(
            stats.overflow.is_empty(),
            "workbench layout must not overflow: {:?}",
            stats.overflow
        );
        assert_eq!(
            stats.duplicate_count, 0,
            "workbench layout must not have duplicate IDs"
        );

        let snapshot = ui.snapshot().expect("headless snapshot publishes cleanly");
        ui.activate(&snapshot)
            .expect("headless snapshot activates cleanly");
    }

    #[test]
    fn headless_ctrl_enter_emits_send_prompt_action() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.session.thread_id = Some("t-1".to_string());
        state.composer_buf.set("Hello from headless test");

        let mut input = Input::new((1280.0, 800.0), 1.0 / 60.0);
        input.set_mods(mods::CTRL);
        input.push_key(key::RETURN, true, false);

        let actions = ui.frame(&input, |frame| build(&mut state, frame, &input));
        assert_eq!(
            actions,
            vec![UserAction::SendPrompt(
                "Hello from headless test".to_string()
            )]
        );
    }

    #[test]
    fn headless_rich_timeline_tabs_queue_and_todos_render_cleanly() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        };
        state.threads = vec![
            ThreadItem {
                id: "t-1".into(),
                title: "Rich session".into(),
                workspace: "/tmp/workspace".into(),
                status: "Running".into(),
                message_count: 4,
                updated_at: 20,
            },
            ThreadItem {
                id: "t-2".into(),
                title: "Second session".into(),
                workspace: "/tmp/workspace".into(),
                status: "Idle".into(),
                message_count: 1,
                updated_at: 10,
            },
        ];
        state.pinned_threads = vec!["t-2".into()];
        state.tabs.focus("t-1", Some("Rich session"));
        state.tabs.focus("t-2", Some("Second session"));
        state.tabs.active = 0;
        state.session.thread_id = Some("t-1".into());
        state.session.provider = "anthropic".into();
        state.session.model = "claude-sonnet".into();
        state.session.available_models = vec![demo_model()];
        state.session.is_streaming = true;
        state.session.streaming_text = "Streaming **bold** and `code`".into();
        state.session.todos = vec![
            nuo_protocol::TodoItem {
                id: nuo_protocol::TodoId(1),
                content: "Wire the inspector".into(),
                status: nuo_protocol::TodoStatus::Completed,
                created_at: 0,
                updated_at: 0,
            },
            nuo_protocol::TodoItem {
                id: nuo_protocol::TodoId(2),
                content: "Polish markdown tables".into(),
                status: nuo_protocol::TodoStatus::InProgress,
                created_at: 0,
                updated_at: 0,
            },
        ];
        state.local_queue.push(nuo_protocol::QueuedMessage {
            id: "q-1".into(),
            text: "Follow up after this turn".into(),
            display_text: None,
            images: Vec::new(),
            sent_at_ms: None,
        });
        state
            .session
            .commands
            .push(nuo_protocol::CommandRecord::new("compact", "").with_result(
                nuo_protocol::CommandResult::Ack {
                    title: "Compacted".into(),
                    detail: Some(vec!["3 rounds archived".into()]),
                },
            ));
        state.session.messages = vec![
            ChatMessage {
                role: ChatRole::User,
                text: "Show me a table and code".into(),
                reasoning: None,
                reasoning_expanded: false,
                tool_cards: Vec::new(),
                speaker_id: None,
                speaker_name: None,
            },
            ChatMessage {
                role: ChatRole::Assistant,
                text: "## Result\n\n| Name | Value |\n|---|---|\n| alpha | 1 |\n| beta | 2 |\n\n```rust\nfn main() {\n    let x = 42;\n}\n```\n\n> quoted note\n\n- [x] done\n- [ ] todo\n\nInline **bold**, *italic*, `code`, [link](https://example.com).".into(),
                reasoning: Some("Planning the table".into()),
                reasoning_expanded: true,
                tool_cards: vec![ToolCard {
                    id: "call-2".into(),
                    name: "exec".into(),
                    arguments: "{\"command\":\"cargo test\"}".into(),
                    status: ToolCardStatus::Done,
                    duration_ms: Some(42),
                    output: "ok".into(),
                    ui_view: None,
                }],
                speaker_id: None,
                speaker_name: None,
            },
        ];
        state.inspector_open = true;
        state.inspector_tab = crate::state::settings::InspectorTab::Todos;
        state.palette.open = true;
        state.find.open = true;
        state.find.query.set("table");

        let input = Input::new((1280.0, 800.0), 1.0 / 60.0);
        let _ = ui.frame(&input, |frame| build(&mut state, frame, &input));
        let stats = ui.stats();
        assert!(stats.overflow.is_empty(), "overflow: {:?}", stats.overflow);
        assert_eq!(stats.duplicate_count, 0);
    }

    #[test]
    fn desktop_inventory_survives_disconnect_and_stays_out_of_server_actions_and_config() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::default();
        let before = serde_json::to_value(state.config_snapshot()).unwrap();
        state.desktop_plugins.active.push("review".into());
        let _ = crate::state::reducer::apply_event(
            &mut state,
            crate::state::UiEvent::PluginInventoryLoaded(vec![PluginSummary {
                version: Some("1.0.0".into()),
                description: Some("Example extension".into()),
                keywords: vec!["example".into()],
                kind: PluginKind::Agent,
                id: "review".into(),
                name: "Reviewer".into(),
                runtime: "data".into(),
                admission: PluginAdmission::Pending,
            }]),
        );
        let input = Input::new((1360., 860.), 1. / 60.);
        for connected in [true, false] {
            if !connected {
                let _ = crate::state::reducer::apply_event(
                    &mut state,
                    crate::state::UiEvent::Disconnected,
                );
            }
            state.settings_open = true;
            state.settings_tab = crate::state::settings::SettingsTab::Plugins;
            assert!(
                ui.frame(&input, |f| build(&mut state, f, &input))
                    .is_empty()
            );
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let has = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
            assert!(has("Desktop plugins (1)"));
            assert!(has("review"));
            assert_eq!(has("Server plugins (1)"), connected);
            assert_eq!(has("Approve"), connected);
            assert_eq!(
                serde_json::to_value(state.config_snapshot()).unwrap(),
                before
            );
        }
    }

    #[test]
    fn headless_settings_palette_and_inspector_render_cleanly() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.settings_open = true;
        state.palette.open = true;
        state.inspector_open = true;
        state.inspector_tab = crate::state::settings::InspectorTab::Thread;
        state.threads = vec![ThreadItem {
            id: "t-1".into(),
            title: "Workbench".into(),
            workspace: "/tmp/workspace".into(),
            status: "Idle".into(),
            message_count: 3,
            updated_at: 42,
        }];
        state.session.thread_id = Some("t-1".into());
        state.session.available_models = vec![demo_model()];
        state.server_plugins = vec![PluginSummary {
            version: Some("1.0.0".into()),
            description: Some("Example extension".into()),
            keywords: vec!["example".into()],
            kind: PluginKind::Agent,
            id: "developer".into(),
            name: "Developer".into(),
            runtime: "data".into(),
            admission: PluginAdmission::Pending,
        }];
        let input = Input::new((1360.0, 860.0), 1.0 / 60.0);
        let _ = ui.frame(&input, |frame| build(&mut state, frame, &input));
        let stats = ui.stats();
        assert!(stats.overflow.is_empty());
        assert_eq!(stats.duplicate_count, 0);
    }

    #[test]
    fn headless_slash_suggestions_float_above_composer_without_overflow() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        };
        state.session.thread_id = Some("t-1".into());
        state.composer_buf.set("/he");
        let input = Input::new((1280.0, 800.0), 1.0 / 60.0);
        // Frame 1 establishes the composer anchor.
        let _ = ui.frame(&input, |frame| build(&mut state, frame, &input));
        // Frame 2 renders the anchored suggestion popup.
        let actions = ui.frame(&input, |frame| build(&mut state, frame, &input));
        assert!(actions.is_empty());
        let stats = ui.stats();
        assert!(stats.overflow.is_empty(), "overflow: {:?}", stats.overflow);
        assert_eq!(stats.duplicate_count, 0);
        let snap = ui.snapshot().expect("snapshot");
        let nodes = snap.accessibility_nodes();
        let help = nodes
            .iter()
            .find(|n| n.name.as_deref() == Some("/help"))
            .expect("suggestion row /help rendered");
        let input_node = nodes
            .iter()
            .find(|n| n.name.as_deref() == Some("composer_input"))
            .expect("composer input rendered");
        assert!(
            help.bounds.y + help.bounds.h < input_node.bounds.y + 1.0,
            "popup should float above composer: popup={:?} input={:?}",
            help.bounds,
            input_node.bounds
        );
    }
    #[test]
    fn headless_narrow_window_renders_without_overflow() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.sidebar_width = 200.0;
        state.threads = (1..=4)
            .map(|i| ThreadItem {
                id: format!("t-{i}"),
                title: format!("Session {i}"),
                workspace: "/tmp/workspace".into(),
                status: "Idle".into(),
                message_count: i,
                updated_at: i as u64,
            })
            .collect();
        state.tabs.focus("t-1", Some("Session 1"));
        state.tabs.focus("t-2", Some("Session 2"));
        state.tabs.focus("t-3", Some("Session 3"));
        state.session.thread_id = Some("t-1".into());
        state.session.model = "claude-sonnet".into();
        state.session.messages = vec![ChatMessage {
            role: ChatRole::Assistant,
            text: "Narrow window content wraps cleanly.".into(),
            reasoning: None,
            reasoning_expanded: false,
            tool_cards: Vec::new(),
            speaker_id: None,
            speaker_name: None,
        }];
        let input = Input::new((760.0, 600.0), 1.0 / 60.0);
        let _ = ui.frame(&input, |frame| build(&mut state, frame, &input));
        let stats = ui.stats();
        assert!(stats.overflow.is_empty(), "overflow: {:?}", stats.overflow);
        assert_eq!(stats.duplicate_count, 0);
    }

    #[test]
    fn compact_rails_follow_last_toggle_and_restore_after_resize() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.sidebar_width = 360.;
        state.inspector_width = 420.;
        state.sidebar_open = true;
        state.inspector_open = true;
        state.text_scale = 1.5;
        for i in 0..16 {
            state.tabs.focus(
                &format!("session-{i}"),
                Some("Long session title for tab sizing"),
            );
        }
        state.session.thread_id = Some("session-15".into());
        for (w, toggle, expected) in [
            (760., None, (320., 0.)),
            (760., Some(UserAction::ToggleInspector), (0., 320.)),
            (760., Some(UserAction::ToggleSidebar), (320., 0.)),
            (1440., None, (360., 420.)),
        ] {
            if let Some(action) = toggle {
                crate::state::reducer::apply_action(&mut state, action);
            }
            let input = Input::new((w, 520.), 1. / 60.);
            let layout = LayoutMetrics::compute(&state, &input);
            assert_eq!((layout.sidebar_w, layout.inspector_w), expected);
            assert!(layout.main_w >= 440.);
            ui.frame(&input, |f| build(&mut state, f, &input));
            let stats = ui.stats();
            assert!(stats.overflow.is_empty(), "{:?}", stats.overflow);
            assert_eq!(stats.duplicate_count, 0);
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let connection = nodes
                .iter()
                .find(|n| n.name.as_deref() == Some("Offline"))
                .unwrap();
            assert!(
                connection.bounds.x + connection.bounds.w <= w - 60.,
                "{:?}",
                connection.bounds
            );
        }
    }

    #[test]
    fn landing_has_no_orphan_editor_and_modal_blocks_submit() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        let mut input = Input::new((760., 520.), 1. / 60.);
        ui.frame(&input, |f| build(&mut state, f, &input));
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        assert!(
            !nodes
                .iter()
                .any(|n| n.name.as_deref() == Some("composer_input"))
        );
        state.session.thread_id = Some("a".into());
        state.composer_buf.set("draft");
        state.pending_delete = Some("a".into());
        input
            .set_mods(mods::CTRL)
            .push_key(key::RETURN, true, false);
        assert!(
            ui.frame(&input, |f| build(&mut state, f, &input))
                .is_empty()
        );
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        assert!(nodes.iter().any(|n| n.name.as_deref() == Some("Delete")));
        let mut esc = Input::new((760., 520.), 1. / 60.);
        esc.push_key(key::ESCAPE, true, false);
        assert_eq!(
            ui.frame(&esc, |f| build(&mut state, f, &esc)),
            vec![UserAction::CloseTopOverlay]
        );
    }

    fn click_named(ui: &mut Ui, state: &mut AppState, name: &str) -> Vec<UserAction> {
        use optics_ui::MouseButton;
        let input = Input::new((1118., 740.), 1. / 60.);
        ui.frame(&input, |f| build(state, f, &input));
        let snap = ui.snapshot().unwrap();
        let rect = snap
            .accessibility_nodes()
            .into_iter()
            .filter(|n| n.name.as_deref() == Some(name))
            .max_by(|a, b| a.bounds.w.total_cmp(&b.bounds.w))
            .unwrap()
            .bounds;
        ui.activate(&snap).unwrap();
        let mut actions = Vec::new();
        for down in [true, false] {
            let mut input = Input::new((1118., 740.), 1. / 60.);
            input
                .set_cursor(rect.x + rect.w / 2., rect.y + rect.h / 2.)
                .set_mouse_down(MouseButton::Left, down)
                .set_mouse_pressed(MouseButton::Left, down)
                .set_mouse_released(MouseButton::Left, !down);
            actions.extend(ui.frame(&input, |f| build(state, f, &input)));
            let snap = ui.snapshot().unwrap();
            ui.activate(&snap).unwrap();
        }
        actions
    }

    #[test]
    fn starter_click_populates_an_editable_draft_without_submitting() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.session.thread_id = Some("a".into());
        assert!(click_named(&mut ui, &mut state, "Explore").is_empty());
        assert!(state.composer_buf.as_str().starts_with("Explain"));
    }

    #[test]
    fn landing_routes_actions_by_connection_state() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        assert_eq!(
            click_named(&mut ui, &mut state, "Connect to a backend"),
            [UserAction::ToggleConnectionPanel]
        );
        state.connection = crate::state::ConnectionState::Connecting {
            label: "Connecting".into(),
        };
        assert!(click_named(&mut ui, &mut state, "Connecting…").is_empty());
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        };
        assert_eq!(
            click_named(&mut ui, &mut state, "New session"),
            [UserAction::CreateThread]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Commands"),
            [UserAction::OpenPalette]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Settings"),
            [UserAction::OpenSettings]
        );
    }

    #[test]
    fn markdown_wraps_before_flex_clips_the_transcript() {
        let mut ui = Ui::headless().unwrap();
        let input = Input::new((760., 520.), 1. / 60.);
        let paragraph =
            "Keep a separate draft for every session and restore it when switching back.";
        let mut height = |width| {
            ui.frame(&input, |f| {
                f.set_text_scale(1.25);
                markdown::render_markdown(f, paragraph, width, &mut Vec::new());
            });
            ui.snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .find(|n| n.name.as_deref() == Some(paragraph))
                .expect("paragraph")
                .bounds
                .h
        };
        let narrow = height(280.);
        assert!(
            narrow > height(696.),
            "narrow content should wrap onto additional lines"
        );
    }
}
