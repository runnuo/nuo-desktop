//! Immediate-mode `optics-ui` view layer (`[INV-DESK-03]`).
//!
//! The workbench can be exercised with `optics_app::ui::Ui::headless()` in CI.

pub(crate) mod capture_texture;
mod chat;
mod composer;
mod computer_use;
mod connections;
mod dialogs;
mod extension;
mod home;
pub mod icons;
mod identity;
mod inspector;
pub mod layout;
pub(crate) mod listing_images;
pub mod markdown;
mod marketplace;
mod overlays;
mod pages;
#[cfg(test)]
mod preview;
pub(crate) mod sidebar;
pub(crate) mod stage;
mod texture_device;
pub mod theme;
mod titlebar;
pub mod view_renderer;
mod workflows;
mod workspace;

use optics_app::Application;
use optics_app::ui::patterns::{SplitOpts, split_handle};
use optics_app::ui::{Align, Frame, Input, Insets, key};

use crate::state::{AppState, UserAction};
use crate::ui::layout::{INSPECTOR_MAX, INSPECTOR_MIN, LayoutMetrics, SIDEBAR_MAX, SIDEBAR_MIN};

fn project_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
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
    let captures = state.session.computer.as_ref();
    state.listing_images.sync(state.discover.artwork.as_deref());
    state.view_stage.poll();
    state.capture_textures.sync(
        captures.map(|c| &c.before.png),
        captures.and_then(|c| c.after.as_ref()).map(|c| &c.png),
    );
    frame.set_text_scale(state.text_scale);
    frame.set_reduced_motion(state.reduced_motion);

    let has_overlay = state.modal_open() || state.find.open;
    if (has_overlay
        || (state.discover.active() && !frame.has_open_overlay() && input.preedit().is_none()))
        && !state.palette.open
        && input.pressed_keys().any(|ev| ev.key == key::ESCAPE)
    {
        actions.push(UserAction::CloseTopOverlay);
        frame.consume_key(key::ESCAPE);
    }

    let metrics = LayoutMetrics::compute(state, input);
    state.rails_compete = state.sidebar_open
        && state.inspector_open
        && (metrics.sidebar_w == 0.0 || metrics.inspector_w == 0.0);
    workbench(state, frame, input, &mut actions, &metrics);
    actions
}

fn workbench(
    state: &mut AppState,
    frame: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    metrics: &LayoutMetrics,
) {
    let root_p = theme::palette(frame);
    let mut recipient_anchor = None;

    frame
        .column()
        .width(metrics.window_w)
        .height(metrics.window_h)
        .items_stretch()
        .gap(0.0)
        .bg(root_p.bg_base)
        .show(|f| {
            titlebar::build(state, f, actions, metrics);

            f.push_id("workbench");
            f.row().flex(1.0).items_stretch().gap(0.0).show(|f| {
                if metrics.sidebar_w > 0.0 {
                    sidebar::build(state, f, actions, metrics.sidebar_w, input);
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
                    .items_stretch()
                    .bg(main_p.bg_base)
                    .show(|f| {
                        if let Some(page) = state.discover.page() {
                            return pages::build(page, state, f, actions, metrics);
                        }
                        f.row()
                            .flex(1.0)
                            .align(Align::Center)
                            .items_stretch()
                            .show(|f| {
                                f.column().width(metrics.dock_w).items_stretch().show(|f| {
                                    if state.session.thread_id.is_none() {
                                        recipient_anchor =
                                            home::build(state, f, input, actions, metrics);
                                        return;
                                    }
                                    chat::build(state, f, actions, metrics);
                                    f.column()
                                        .items_stretch()
                                        .gap(6.0)
                                        .padding(Insets::trbl(0.0, 0.0, 10.0, 0.0))
                                        .show(|f| {
                                            overlays::checkpoints(metrics, state, f, actions);
                                            composer::build(state, f, input, actions, metrics);
                                        });
                                    if state.session.transcript_empty() {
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
                    inspector::build(state, f, actions, metrics.inspector_w);
                }
            });
            f.pop_id();

            overlays::modals(state, f, input, actions, recipient_anchor);
            state.toasts.show(f);
        });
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
    use optics_app::ui::{Ui, key, mods};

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
    fn long_question_scrolls_without_moving_submit() {
        use optics_app::ui::MouseButton;
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::default();
        state.session.thread_id = Some("thread".into());
        state.session.pending_question = Some(PendingQuestion::new(
            "thread".into(),
            UserQuestionRequest {
                id: "request".into(),
                origin: None,
                questions: (0..4)
                    .map(|i| UserQuestion {
                        header: Some(format!("Section {i}")),
                        question: "Which schedule should be displayed?".into(),
                        multi_select: false,
                        options: (0..4)
                            .map(|j| UserQuestionOption {
                                label: format!("Option {i}-{j}"),
                                description: Some("Show the steps in chronological order".into()),
                            })
                            .collect(),
                    })
                    .collect(),
            },
        ));
        let mut render = |input: &Input| {
            let actions = ui.frame(input, |f| build(&mut state, f, input));
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
            let nodes = snapshot.accessibility_nodes();
            let bounds = |name: &str| {
                nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .map(|n| n.bounds)
            };
            (
                bounds("Submit").unwrap(),
                bounds("Option 3-3 — Show the steps in chronological order"),
                actions,
            )
        };
        let mut input = Input::new((520., 480.), 1. / 60.);
        let (submit, _, _) = render(&input);
        assert!(submit.y > 80. && submit.y + submit.h < 480., "{submit:?}");
        input
            .set_cursor(220., submit.y - 50.)
            .set_scroll_pixels(0., -2000.);
        render(&input);
        input.set_scroll_pixels(0., 0.);
        let (after, last, _) = render(&input);
        assert_eq!(after.y, submit.y);
        let last = last.unwrap();
        assert!(
            last.y > 48. && last.y + last.h <= submit.y,
            "{last:?} {submit:?}"
        );
        input
            .set_cursor(last.x + 20., last.y + last.h / 2.)
            .set_mouse_pressed(MouseButton::Left, true)
            .set_mouse_released(MouseButton::Left, true);
        assert!(
            matches!(render(&input).2.as_slice(), [UserAction::ToggleQuestionOption { question_idx: 3, option_label, .. }] if option_label == "Option 3-3")
        );
        input.set_cursor(submit.x + 10., submit.y + 10.);
        assert_eq!(render(&input).2, [UserAction::SubmitQuestion]);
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
    fn headless_rich_timeline_queue_and_todos_render_cleanly() {
        let mut ui = Ui::headless().expect("headless UI");
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        };
        state.threads = vec![
            ThreadItem {
                id: "t-1".into(),
                title: "Rich thread".into(),
                workspace: "/tmp/workspace".into(),
                status: "Running".into(),
                message_count: 4,
                updated_at: 20,
            },
            ThreadItem {
                id: "t-2".into(),
                title: "Second thread".into(),
                workspace: "/tmp/workspace".into(),
                status: "Idle".into(),
                message_count: 1,
                updated_at: 10,
            },
        ];
        state.pinned_threads = vec!["t-2".into()];
        state.tabs.focus("t-1", Some("Rich thread"));
        state.tabs.focus("t-2", Some("Second thread"));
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
            .push_command(nuo_protocol::CommandRecord::new("compact", "").with_result(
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
        state.connection = crate::state::ConnectionState::Ready {
            kind: crate::state::ActiveBackendKind::LocalDaemon,
            endpoint: "test".into(),
        };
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
                title: format!("Thread {i}"),
                workspace: "/tmp/workspace".into(),
                status: "Idle".into(),
                message_count: i,
                updated_at: i as u64,
            })
            .collect();
        state.tabs.focus("t-1", Some("Thread 1"));
        state.tabs.focus("t-2", Some("Thread 2"));
        state.tabs.focus("t-3", Some("Thread 3"));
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
                &format!("thread-{i}"),
                Some("Long thread title from a previous visit"),
            );
        }
        state.session.thread_id = Some("thread-15".into());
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

    pub(super) fn installed_capture(name: &str) -> serde_json::Value {
        let root =
            std::env::var_os("NUO_TEST_CLIENT_EVIDENCE").expect("installed workflow captures");
        let file = std::path::PathBuf::from(root).join(name);
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        serde_json::from_slice(&bytes).unwrap()
    }

    pub(super) fn click_named(ui: &mut Ui, state: &mut AppState, name: &str) -> Vec<UserAction> {
        use optics_app::ui::MouseButton;
        let input = Input::new((1118., 740.), 1. / 60.);
        ui.frame(&input, |f| build(state, f, &input));
        let snap = ui.snapshot().unwrap();
        let rect = snap
            .accessibility_nodes()
            .into_iter()
            .filter(|n| n.name.as_deref() == Some(name))
            .max_by(|a, b| a.bounds.w.total_cmp(&b.bounds.w))
            .expect("named control in rendered frame")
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
    fn navigation_stays_in_sidebar_and_workspace_sits_below_editor() {
        use crate::state::{ActiveBackendKind, ConnectionState};
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "local".into(),
        };
        state.tabs.focus("a", Some("Previous title"));
        state.tabs.focus("b", Some("Selected title"));
        for id in [None, Some("b")] {
            state.session.thread_id = id.map(str::to_owned);
            let input = Input::new((1118., 740.), 1. / 60.);
            ui.frame(&input, |f| build(&mut state, f, &input));
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            for removed in [
                "Previous title",
                "Selected title",
                "Explain",
                "Review",
                "Plan",
                "Recent threads",
                "New thread in",
            ] {
                assert!(
                    !nodes.iter().any(|n| n.name.as_deref() == Some(removed)),
                    "{removed}"
                );
            }
            let bounds = |name| {
                nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .unwrap()
                    .bounds
            };
            let editor = bounds(if id.is_some() {
                "composer_input"
            } else {
                "home_draft"
            });
            assert!(bounds("Change workspace").y > editor.y + editor.h);
        }
    }

    #[test]
    fn workspace_menu_uses_real_session_folder_and_keeps_local_and_server_pickers_separate() {
        use crate::state::{ActiveBackendKind, ConnectionState};
        for kind in [
            ActiveBackendKind::Local,
            ActiveBackendKind::LocalDaemon,
            ActiveBackendKind::Remote,
        ] {
            let mut ui = Ui::headless().unwrap();
            let mut state = AppState::new(&StartupMode::Local, None, vec![]);
            state.connection = ConnectionState::Ready {
                kind,
                endpoint: "test".into(),
            };
            state.workspace_path = "/base".into();
            for path in ["/project/one", "/project/two", "/project/two"] {
                state.threads.push(ThreadItem {
                    id: state.threads.len().to_string(),
                    title: "Notes".into(),
                    workspace: path.into(),
                    message_count: 0,
                    status: "Idle".into(),
                    updated_at: 1,
                });
            }
            assert!(click_named(&mut ui, &mut state, "Change workspace").is_empty());
            assert_eq!(
                click_named(&mut ui, &mut state, "/project/one"),
                [UserAction::SetWorkspace("/project/one".into())]
            );
            state.session.thread_id = Some("0".into());
            assert!(click_named(&mut ui, &mut state, "Change workspace").is_empty());
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let has = |name| nodes.iter().any(|n| n.name.as_deref() == Some(name));
            assert!(has("New thread in") && has("/project/one") && !has("/base"));
            assert_eq!(has("Choose folder…"), kind != ActiveBackendKind::Remote);
            assert_eq!(has("server_path"), kind == ActiveBackendKind::Remote);
            assert_eq!(
                click_named(&mut ui, &mut state, "/project/two"),
                [UserAction::SwitchWorkspace("/project/two".into())]
            );
        }
    }

    #[test]
    fn typing_a_server_path_and_confirming_never_submits_chat_text() {
        use crate::state::{ActiveBackendKind, ConnectionState};
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Remote,
            endpoint: "test".into(),
        };
        state.session.thread_id = Some("0".into());
        state.composer_buf.set("unfinished");
        assert!(click_named(&mut ui, &mut state, "Change workspace").is_empty());
        assert!(click_named(&mut ui, &mut state, "server_path").is_empty());
        let mut frame = |input: &Input| {
            let actions = ui.frame(input, |f| build(&mut state, f, input));
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
            actions
        };
        let input = || Input::new((1118., 740.), 1. / 60.);
        assert!(frame(input().set_text("/srv/工作目录")).is_empty());
        assert_eq!(
            frame(input().push_key(key::RETURN, true, false)),
            [UserAction::SwitchWorkspace("/srv/工作目录".into())]
        );
        assert_eq!(state.composer_buf.as_str(), "unfinished");
    }

    #[test]
    fn command_palette_stays_in_titlebar_with_or_without_sidebar() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.sidebar_width = layout::SIDEBAR_MIN;
        for expanded in [true, false] {
            state.sidebar_open = expanded;
            assert_eq!(
                click_named(&mut ui, &mut state, "Commands"),
                [UserAction::OpenPalette]
            );
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let mut buttons = nodes
                .iter()
                .filter(|n| n.name.as_deref() == Some("Commands"));
            let rect = buttons.next().unwrap().bounds;
            assert!(buttons.next().is_none());
            assert!(rect.y + rect.h <= layout::TITLEBAR_H);
            if expanded {
                assert!(rect.x + rect.w <= state.sidebar_width);
            }
            assert!(
                !nodes
                    .iter()
                    .any(|n| matches!(n.name.as_deref(), Some("Shortcuts" | "sidebar_theme")))
            );
        }
    }

    #[test]
    fn landing_routes_actions_by_connection_state() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        assert_eq!(
            click_named(&mut ui, &mut state, "Choose run mode"),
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
            click_named(&mut ui, &mut state, "New thread"),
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
    fn new_thread_is_stable_and_does_not_add_an_empty_history_row() {
        use crate::state::{ActiveBackendKind, ConnectionState, reducer};
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, Vec::new());
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "local".into(),
        };
        state.threads.push(ThreadItem {
            id: "old".into(),
            title: "Old empty thread".into(),
            workspace: "/projects/demo".into(),
            message_count: 0,
            status: "Idle".into(),
            updated_at: 1,
        });
        state.home_draft.set("my first message");
        let shortcut = crate::shortcut_action(&state, crate::GlobalShortcut::NewThread).unwrap();
        for _ in 0..3 {
            assert_eq!(
                click_named(&mut ui, &mut state, "New thread"),
                [UserAction::CreateThread]
            );
            assert!(reducer::apply_action(&mut state, shortcut.clone()).is_empty());
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            assert!(!nodes.iter().any(|n| matches!(
                n.name.as_deref(),
                Some("Old empty thread" | "demo" | "Thread ready")
            )));
        }
        assert_eq!(state.home_draft.as_str(), "my first message");
        assert!(state.opening_draft.is_none());
        assert!(
            !reducer::palette_commands(&state)
                .iter()
                .any(|c| matches!(c, crate::ShellCommand::OpenThread { .. }))
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Connect provider"),
            [UserAction::OpenModelPicker]
        );
        assert!(reducer::apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        assert!(state.show_model_picker);
        assert_eq!(state.home_draft.as_str(), "my first message");
        assert!(click_named(&mut ui, &mut state, "Use provider").is_empty());
        state.local_provider.key.set("offline-key");
        assert!(click_named(&mut ui, &mut state, "Anthropic").is_empty());
        assert!(state.local_provider.key.as_str().is_empty());
        state.local_provider.key.set("offline-key");
        assert_eq!(
            click_named(&mut ui, &mut state, "Use provider"),
            [UserAction::ConfigureLocalProvider]
        );
        assert!(
            !format!("{:?}", ui.snapshot().unwrap().accessibility_nodes()).contains("offline-key")
        );
        assert!(
            !serde_json::to_string(&state.config_snapshot())
                .unwrap()
                .contains("offline-key")
        );
        reducer::apply_action(&mut state, UserAction::CloseTopOverlay);
        assert!(state.local_provider.key.as_str().is_empty());
        assert_eq!(state.home_draft.as_str(), "my first message");
    }

    #[test]
    fn home_enter_submits_once_after_composition_and_keeps_draft_until_ack() {
        use crate::state::{ActiveBackendKind, BackendCmd, ConnectionState, UiEvent, reducer};
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "local".into(),
        };
        assert!(click_named(&mut ui, &mut state, "home_draft").is_empty());
        let mut frame = |input: &Input| {
            let actions = ui.frame(input, |f| build(&mut state, f, input));
            let snap = ui.snapshot().unwrap();
            ui.activate(&snap).unwrap();
            actions
        };
        let input = || Input::new((1118., 740.), 1. / 60.);
        assert!(frame(&input()).is_empty());
        assert!(frame(input().set_text("搜索")).is_empty());
        assert!(
            frame(
                input()
                    .set_preedit("测", 3, 0, 0)
                    .push_key(key::RETURN, true, false)
            )
            .is_empty()
        );
        assert_eq!(
            frame(input().push_key(key::RETURN, true, false)),
            [UserAction::SubmitDraft]
        );
        let draft = state.home_draft.as_str().into_owned();
        assert!(draft.contains("搜索"), "{draft:?}");
        assert!(
            !serde_json::to_string(&state.config_snapshot())
                .unwrap()
                .contains("搜索")
        );
        let cmds = reducer::apply_action(&mut state, UserAction::SubmitDraft);
        let [
            BackendCmd::CreateThread {
                draft_id: Some(id), ..
            },
        ] = cmds.as_slice()
        else {
            unreachable!()
        };
        assert!(reducer::apply_action(&mut state, UserAction::SubmitDraft).is_empty());
        let ack = reducer::apply_event(
            &mut state,
            UiEvent::ThreadSubscribed {
                thread_id: "fresh".into(),
                draft_id: Some(*id),
            },
        );
        assert!(matches!(ack.as_slice(), [BackendCmd::SaveConfig(_)]));
        assert_eq!(state.composer_buf.as_str(), draft);
        assert!(state.home_draft.as_str().is_empty());
    }

    #[test]
    fn workflows_replace_connections_in_the_workspace_without_a_plugin_dialog() {
        use crate::state::{
            ActiveBackendKind, ConnectionState,
            discover::{DiscoverAction, DiscoverPage},
            reducer,
        };
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::LocalDaemon, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        };
        state.home_draft.set("Unsent draft");
        let click = |ui: &mut Ui, state: &mut AppState, name, action| {
            let actions = click_named(ui, state, name);
            assert_eq!(actions, [UserAction::Discover(action)]);
            reducer::apply_action(state, actions.into_iter().next().unwrap());
        };
        click(
            &mut ui,
            &mut state,
            "Connections",
            DiscoverAction::Connections,
        );
        assert_eq!(state.discover.page(), Some(DiscoverPage::Connections));
        click(&mut ui, &mut state, "Workflows", DiscoverAction::Workflows);
        assert_eq!(state.discover.page(), Some(DiscoverPage::Workflows));
        assert!(!state.modal_open() && !state.show_plugins_drawer);
        let input = Input::new((1118., 740.), 1. / 60.);
        ui.frame(&input, |f| build(&mut state, f, &input));
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let has = |label| nodes.iter().any(|node| node.name.as_deref() == Some(label));
        assert!(has("workflow_search") && has("View history"));
        assert!(!has("Plugins") && !has("Add connection"));
        click(
            &mut ui,
            &mut state,
            "Back to workspace",
            DiscoverAction::Close,
        );
        assert!(!state.discover.active());
        assert_eq!(state.home_draft.as_str(), "Unsent draft");
        click(&mut ui, &mut state, "Marketplace", DiscoverAction::Resume);
        assert_eq!(state.discover.page(), Some(DiscoverPage::Marketplace));
    }

    #[test]
    fn session_options_pin_without_changing_session_and_request_delete() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::default();
        state.threads.push(ThreadItem {
            id: "a".into(),
            title: "Notes".into(),
            workspace: "/project".into(),
            message_count: 1,
            status: "Idle".into(),
            updated_at: 1,
        });
        state.session.thread_id = Some("a".into());
        assert!(click_named(&mut ui, &mut state, "Options for Notes").is_empty());
        assert_eq!(
            click_named(&mut ui, &mut state, "Pin thread"),
            [UserAction::TogglePinThread("a".into())]
        );
        assert!(click_named(&mut ui, &mut state, "Options for Notes").is_empty());
        assert_eq!(
            click_named(&mut ui, &mut state, "Delete thread"),
            [UserAction::RequestDelete("a".into())]
        );
    }

    #[test]
    fn home_agent_picker_selects_a_trusted_agent_for_the_next_thread() {
        use crate::state::{ActiveBackendKind, BackendCmd, ConnectionState, reducer};
        let mut ui = Ui::headless().unwrap();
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
            id: "review".into(),
            name: "Reviewer".into(),
            runtime: "data".into(),
            admission: PluginAdmission::Trusted,
        });
        assert!(click_named(&mut ui, &mut state, "Chat with Nuo").is_empty());
        let choice = click_named(&mut ui, &mut state, "Reviewer");
        assert_eq!(
            choice,
            [UserAction::SelectTarget(
                crate::state::conversation::Target::Agent("review".into())
            )]
        );
        for action in choice {
            reducer::apply_action(&mut state, action);
        }
        state.home_draft.set("Review this workspace");
        let cmds = reducer::apply_action(&mut state, UserAction::SubmitDraft);
        assert!(
            matches!(cmds.as_slice(),[BackendCmd::CreateThread{role:Some(role),..}] if role=="review")
        );
    }

    #[test]
    fn group_picker_preserves_draft_and_speaking_order() {
        use crate::state::{ActiveBackendKind, ConnectionState, reducer};
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::new(&StartupMode::LocalDaemon, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        };
        state.server_plugins.push(PluginSummary {
            version: None,
            description: Some("Reviews changes".into()),
            keywords: vec![],
            kind: PluginKind::Agent,
            id: "review".into(),
            name: "Reviewer".into(),
            runtime: "data".into(),
            admission: PluginAdmission::Trusted,
        });
        state.home_draft.set("Check this design");
        for label in ["Chat with Nuo", "Create group", "Reviewer", "Developer"] {
            assert!(click_named(&mut ui, &mut state, label).is_empty());
        }
        state.target_picker.as_mut().unwrap().name.set("Team");
        let actions = click_named(&mut ui, &mut state, "Save and select");
        assert!(matches!(actions.as_slice(), [UserAction::SaveGroup(_)]));
        for action in actions {
            reducer::apply_action(&mut state, action);
        }
        assert_eq!(state.target_label(), "Team");
        assert_eq!(state.choices.groups[0].members[0].id, "review");
        assert!(state.opening_draft.is_none());
        assert!(click_named(&mut ui, &mut state, "Chat with Team").is_empty());
        state.target_picker.as_mut().unwrap().query.set("team");
        assert_eq!(
            click_named(&mut ui, &mut state, "Team"),
            [UserAction::SelectTarget(
                crate::state::conversation::Target::Group("Team".into())
            )]
        );
        assert_eq!(state.home_draft.as_str(), "Check this design");
    }

    #[test]
    fn home_keeps_full_target_and_connection_specific_model_labels() {
        use crate::state::{
            ActiveBackendKind, ConnectionState, UiEvent,
            conversation::Target,
            discover::{ConnectionInfo, ConnectionList},
            reducer,
        };
        let mut state = AppState::new(&StartupMode::Managed, None, vec![]);
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        };
        let model = demo_model();
        let route = (model.provider.clone(), model.model.clone());
        reducer::apply_event(
            &mut state,
            UiEvent::PluginConnections(ConnectionList {
                default_id: model.provider.clone(),
                rows: vec![ConnectionInfo {
                    name: model.provider.clone(),
                    model: model.model.clone(),
                    ready: true,
                    ..Default::default()
                }],
                options: vec![
                    model,
                    ModelOption {
                        provider: "other".into(),
                        display_name: "Other label".into(),
                        ..demo_model()
                    },
                ],
            }),
        );
        assert_eq!(state.plugin_model.as_ref(), Some(&route));
        state.choices.select(Target::Agent("developer".into()));
        state.server_plugins.push(PluginSummary {
            kind: PluginKind::Agent,
            id: "developer".into(),
            name: "Software Developer".into(),
            admission: PluginAdmission::Trusted,
            version: None,
            runtime: "data".into(),
            description: Some("Reviews code".into()),
            keywords: vec![],
        });
        let mut ui = Ui::headless().unwrap();
        for scale in [1., 1.5] {
            state.text_scale = scale;
            let input = Input::new((760., 520.), 1. / 60.);
            ui.frame(&input, |f| build(&mut state, f, &input));
            assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            for name in [
                "Software Developer",
                "Chat with Software Developer",
                "Claude Sonnet",
            ] {
                let bounds = nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(name))
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .bounds;
                assert!(bounds.x >= 0. && bounds.x + bounds.w <= 760., "{bounds:?}");
            }
        }
        state.server_plugins[0].name = "Long agent name ".repeat(5);
        state.target_picker = Some(Default::default());
        let input = Input::new((760., 520.), 1. / 60.);
        for _ in 0..3 {
            ui.frame(&input, |f| build(&mut state, f, &input));
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
        }
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        for label in [
            format!("Chat with {}", state.target_label()),
            "search".into(),
            "Create group".into(),
            "Discover agents".into(),
        ] {
            let rect = nodes
                .iter()
                .find(|n| n.name.as_deref() == Some(&label))
                .unwrap_or_else(|| panic!("missing {label}"))
                .bounds;
            assert!(
                rect.x >= 0. && rect.x + rect.w <= 760. && rect.y >= 0. && rect.y + rect.h <= 520.,
                "{label}: {rect:?}"
            );
        }
    }

    #[test]
    fn home_handles_scaled_text_and_long_project_paths() {
        let mut state = AppState::new(&StartupMode::Local, None, vec![]);
        state.workspace_path = "/projects/很长的工作目录".repeat(10).into();
        state.text_scale = 1.5;
        let mut ui = Ui::headless().unwrap();
        for kind in [
            None,
            Some(crate::state::ActiveBackendKind::Local),
            Some(crate::state::ActiveBackendKind::LocalDaemon),
        ] {
            state.managed = kind == Some(crate::state::ActiveBackendKind::LocalDaemon);
            if state.managed {
                state
                    .choices
                    .select(crate::state::conversation::Target::Agent(
                        "developer".into(),
                    ));
            }
            if let Some(kind) = kind {
                state.connection = crate::state::ConnectionState::Ready {
                    kind,
                    endpoint: "ipc".into(),
                };
            }
            let input = Input::new((760., 520.), 1. / 60.);
            ui.frame(&input, |f| build(&mut state, f, &input));
            assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
            let snapshot = ui.snapshot().unwrap();
            let nodes = snapshot.accessibility_nodes();
            assert!(!nodes.iter().any(|n| n.name.as_deref() == Some("Providers")));
            let button = nodes
                .iter()
                .find(|n| {
                    n.name.as_deref()
                        == Some(if kind.is_none() {
                            "Choose run mode"
                        } else {
                            "Connect provider"
                        })
                        && n.bounds.x > 240.
                })
                .unwrap();
            assert!(
                button.bounds.x + button.bounds.w <= 760.
                    && button.bounds.y + button.bounds.h <= 520.,
                "{:?}",
                button.bounds
            );
        }
    }

    #[test]
    fn nested_list_text_aligns_and_returns_to_the_paragraph_margin() {
        let mut ui = Ui::headless().unwrap();
        let input = Input::new((760., 520.), 1. / 60.);
        ui.frame(&input, |f| {
            f.set_text_scale(1.5);
            markdown::render_markdown(
                f,
                "1. Parent\n   - First\n   - Second\n\nAfter",
                320.,
                1.5,
                &mut Vec::new(),
            );
        });
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let bounds = |name: &str| {
            nodes
                .iter()
                .find(|n| n.name.as_deref() == Some(name))
                .unwrap()
                .bounds
        };
        let first = bounds("First");
        let second = bounds("Second");
        assert!(first.x > bounds("Parent").x);
        assert_eq!(first.x, second.x);
        assert!(bounds("After").x < bounds("Parent").x);
        assert!(bounds("After").y - second.y > second.y - first.y);
    }

    #[test]
    fn markdown_wraps_before_flex_clips_the_transcript() {
        let mut ui = Ui::headless().unwrap();
        let input = Input::new((760., 520.), 1. / 60.);
        let paragraph =
            "Keep a separate draft for every thread and restore it when switching back.";
        let mut height = |width| {
            ui.frame(&input, |f| {
                f.set_text_scale(1.25);
                markdown::render_markdown(f, paragraph, width, 1.25, &mut Vec::new());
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
