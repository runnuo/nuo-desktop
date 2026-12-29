//! Native interaction tests and opt-in screenshots on an isolated display.
use super::*;
use crate::state::{
    ActiveBackendKind, ChatMessage, ChatRole, ConnectionState, ThreadItem, settings::ThemeMode,
};
use optics_app::ui::{A11yRole, Rect};
use optics_app::window::event;
use optics_app::{Config, HeadlessApp, HeadlessConfig};
use std::cell::Cell;
use std::path::Path;

#[test]
#[ignore = "writes preview frames to NUO_PREVIEW_DIR"]
fn capture_workbench() {
    let out = std::env::var_os("NUO_PREVIEW_DIR").unwrap();
    let out = Path::new(&out);
    let _guard =
        crate::platform::paths::TestDesktopPathsGuard::install(Path::new("/home/demo/.nuo"));
    let mut pages = vec![
        "welcome",
        "workspace",
        "targets",
        "group",
        "agent-compact",
        "targets-compact",
        "provider",
        "opening",
        "new-session",
        "commands",
        "delete-session",
        "run-mode",
        "socket",
        "websocket",
        "session",
        "transcript",
        "question",
        "compact",
        "plugins",
        "workflows",
        "icons",
    ];
    // The regular workbench preview also works in a source-only checkout.
    let catalog = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/discover/catalog.json")
        .is_file()
        .then(|| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(crate::backend::catalog::load(false))
                .unwrap()
        });
    if let Some(catalog) = &catalog {
        pages.extend(["marketplace", "providers", "skills"]);
        if catalog
            .entries
            .iter()
            .any(|entry| entry.kind == crate::backend::catalog::CatalogKind::Bundle)
        {
            pages.push("bundles");
        }
        if catalog.entries.iter().any(|e| e.id == "commandcode-goat") {
            pages.extend([
                "package-review",
                "installed-providers",
                "add-connection",
                "connection-group",
                "connections",
                "connection-picker",
            ]);
        }
    }
    for name in pages {
        let mut state = AppState::new(&crate::state::StartupMode::Local, None, vec![]);
        state.theme_mode = if matches!(name, "welcome" | "compact" | "session") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        };
        state.workspace_path = "/projects/atlas".into();
        if matches!(
            name,
            "workspace" | "targets" | "group" | "agent-compact" | "targets-compact"
        ) {
            state.connection = ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "ipc".into(),
            };
            state.managed = true;
            let route = (
                "Studio".to_string(),
                "deepseek/deepseek-v4-flash-fast".to_string(),
            );
            state
                .plugin_model_names
                .insert(route.clone(), "DeepSeek V4 Flash Fast".into());
            state.plugin_model = Some(route);
            for (id, label, description) in [
                (
                    "developer",
                    "Software Developer",
                    "Software engineering, debugging, code review & repository workflows",
                ),
                (
                    "review",
                    "Reviewer",
                    "Reviews code and checks for regressions",
                ),
                (
                    "operator",
                    "Operator",
                    "Maintains systems and infrastructure",
                ),
            ] {
                state.server_plugins.push(crate::state::PluginSummary {
                    kind: nuo_protocol::PluginKind::Agent,
                    id: id.into(),
                    name: label.into(),
                    admission: nuo_protocol::PluginAdmission::Trusted,
                    version: None,
                    runtime: "data".into(),
                    description: Some(description.into()),
                    keywords: vec![],
                });
            }
            state
                .choices
                .select(crate::state::conversation::Target::Agent(
                    "developer".into(),
                ));
        }
        if matches!(name, "targets" | "group" | "targets-compact") {
            let mut group = nuo_protocol::RoomConfig::new(vec![
                nuo_protocol::RoomMember::new("developer", "Software Developer"),
                nuo_protocol::RoomMember::new("operator", "Operator"),
                nuo_protocol::RoomMember::new("review", "Reviewer"),
            ])
            .unwrap();
            group.name = Some("Engineering team".into());
            state.choices.groups.push(group);
            if name == "group" {
                state
                    .choices
                    .select(crate::state::conversation::Target::Group(
                        "Engineering team".into(),
                    ));
                state.theme_mode = ThemeMode::Light;
            } else {
                state.target_picker = Some(Default::default());
            }
        }
        if matches!(name, "run-mode" | "socket" | "websocket") {
            use crate::state::ConnectionPage;
            state.show_connection_panel = true;
            state.connection_panel.page = match name {
                "socket" => ConnectionPage::Socket,
                "websocket" => ConnectionPage::WebSocket,
                _ => ConnectionPage::Modes,
            };
            if name == "socket" {
                state.theme_mode = ThemeMode::Light;
            }
            if name == "websocket" {
                state.remote_url_buf.set("wss://nuo.example.org");
                state.profiles.push(crate::platform::config::RemoteProfile {
                    name: "Studio".into(),
                    url: "wss://nuo.example.org".into(),
                    token: None,
                });
            }
        }
        state.palette.open = name == "commands";
        if name == "provider" {
            state.show_model_picker = true;
        }
        if matches!(name, "new-session" | "opening") {
            use nuo_model_wire::adapters::openai::chat_completions::OpenAiChatCompletionsProvider;
            let provider: std::sync::Arc<dyn nuo_protocol::Provider> = std::sync::Arc::new(
                OpenAiChatCompletionsProvider::new("offline".into(), "gpt-5.4".into()),
            );
            state.local_picker = Some(crate::backend::local::build_provider_picker(&provider));
            state.focus_draft = true;
            if name == "opening" {
                state.home_draft.set("Help me design a project outline");
                crate::state::reducer::apply_action(&mut state, UserAction::SubmitDraft);
            }
        }
        if matches!(
            name,
            "marketplace"
                | "providers"
                | "skills"
                | "bundles"
                | "package-review"
                | "installed-providers"
                | "add-connection"
                | "connection-group"
                | "connections"
                | "connection-picker"
        ) {
            discover_page(&mut state, name, catalog.as_ref().unwrap());
        } else if name == "workflows" {
            use crate::state::{discover::DiscoverAction, reducer};
            state.connection = ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "ipc".into(),
            };
            state.managed = true;
            reducer::apply_action(&mut state, UserAction::Discover(DiscoverAction::Workflows));
            assert!(!state.modal_open());
        } else if !matches!(name, "welcome" | "provider") {
            for (index, (project, title)) in [
                ("atlas", "Review search changes"),
                ("atlas", "Map the indexing pipeline"),
                ("atlas", "Improve keyboard navigation"),
                ("atlas", "Document query syntax"),
                ("studio", "Plan a new workspace"),
                ("studio", "Refactor theme tokens"),
            ]
            .iter()
            .enumerate()
            {
                state.threads.push(ThreadItem {
                    id: index.to_string(),
                    title: title.to_string(),
                    workspace: format!("/projects/{project}"),
                    status: "Idle".into(),
                    message_count: index + 2,
                    updated_at: 100 - index as u64,
                });
            }
            state.pinned_threads.push("1".into());
        }
        if matches!(
            name,
            "new-session" | "session" | "delete-session" | "workspace"
        ) {
            state.thread_folders.push(crate::state::ThreadFolder {
                id: "planning".into(),
                name: "Planning".into(),
                threads: vec!["2".into(), "4".into()],
            });
        }
        if name == "delete-session" {
            state.pending_delete = Some("0".into());
        }
        if name == "question" {
            use crate::state::PendingQuestion;
            use nuo_protocol::{UserQuestion, UserQuestionOption, UserQuestionRequest};
            state.session.thread_id = Some("0".into());
            state.tabs.focus("0", Some("Review search changes"));
            state.session.pending_question = Some(PendingQuestion::new(
                "0".into(),
                UserQuestionRequest {
                    id: "scope".into(),
                    origin: None,
                    questions: [
                        "Search results",
                        "Index updates",
                        "Keyboard navigation",
                        "Performance",
                    ]
                    .map(|topic| UserQuestion {
                        header: Some(topic.into()),
                        question: format!("How should the review cover {}?", topic.to_lowercase()),
                        multi_select: false,
                        options: [
                            (
                                "Run targeted tests",
                                "Check existing behavior with a small set of examples.",
                            ),
                            (
                                "Review implementation",
                                "Read the related code and flag risks in the changes.",
                            ),
                            ("Do both", "Include evidence from the tests in the review."),
                            ("Skip this area", "Leave it out of the current review."),
                        ]
                        .map(|(label, description)| UserQuestionOption {
                            label: label.into(),
                            description: Some(description.into()),
                        })
                        .into(),
                    })
                    .into(),
                },
            ));
        }
        if name == "transcript" {
            state.connection = ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "ipc".into(),
            };
            state.managed = true;
            state.session.agent_id = Some("developer".into());
            state.session.agent_name = Some("Software Developer".into());
            state.session.model = "DeepSeek V4 Flash Fast".into();
            state.session.thread_id = Some("0".into());
            state.tabs.focus("0", Some("Review search changes"));
            for (role, text) in [
                (ChatRole::User, "帮我看一下项目结构，搜索功能从哪里开始读？"),
                (
                    ChatRole::Assistant,
                    "搜索功能的入口在 `src/search.rs`，可以按下面的顺序阅读。\n\n1. **索引构建**\n   - `index.rs` 负责收集工作区文件。\n   - `tokenizer.rs` 将中英文内容拆成关键词。\n2. **查询与展示**\n   - `query.rs` 负责匹配和排序。\n   - `results.rs` 根据文件的 `id` 保留当前选择。\n\n建议先跑一次 `cargo test search`，再看查询结果如何更新。",
                ),
            ] {
                state.session.messages.push(ChatMessage {
                    role,
                    text: text.into(),
                    reasoning: None,
                    reasoning_expanded: false,
                    tool_cards: vec![],
                    speaker_id: None,
                    speaker_name: None,
                });
            }
            state.session.unattended = true;
            state.session.push_command(nuo_protocol::CommandRecord::new("yolo", "").with_result(
                nuo_protocol::CommandResult::Ack {
                    title: "Auto-approve mode ON".into(),
                    detail: Some(vec!["Tool permissions and confirmable commands are auto-approved without prompts".into(),
                    "Not persisted to allowlist; hard deny rules remain enforced".into()]),
                },
            ));
            state
                .session
                .push_user_message("先检查一下测试覆盖情况。".into());
            state.session.is_streaming = false;
        }
        if matches!(name, "session" | "compact") {
            state.session.model = "Claude Sonnet".into();
            state.session.thread_id = Some("0".into());
            state.tabs.focus("0", Some("Review search changes"));
            state.tabs.focus("2", Some("Improve keyboard navigation"));
            state.tabs.active = 0;
            state.inspector_open = true;
            for (role, text) in [
                (
                    ChatRole::User,
                    "How can we make the project search feel faster?",
                ),
                (
                    ChatRole::Assistant,
                    "The search currently scans every document on each keystroke. Start by keeping a small index in memory.\n\n## Two changes to try\n- Build the index when a workspace opens.\n- Cancel stale queries when the user keeps typing.\n\nKeep the selected result stable by tracking its `id` instead of its row number.",
                ),
            ] {
                state.session.messages.push(ChatMessage {
                    role,
                    text: text.into(),
                    reasoning: None,
                    reasoning_expanded: false,
                    tool_cards: vec![],
                    speaker_id: None,
                    speaker_name: None,
                });
            }
            if name == "session" {
                state.session.messages[1]
                    .tool_cards
                    .push(crate::state::ToolCard {
                        id: "read".into(),
                        name: "read_file".into(),
                        arguments: r#"{"path":"src/search.rs"}"#.into(),
                        output: "src/search.rs".into(),
                        status: crate::state::ToolCardStatus::Done,
                        duration_ms: Some(18),
                        ui_view: None,
                    });
            }
            for (idx, label) in [
                "Profile the search loop",
                "Cache the project index",
                "Test keyboard navigation",
            ]
            .iter()
            .enumerate()
            {
                state.session.todos.push(nuo_protocol::TodoItem {
                    id: nuo_protocol::TodoId(idx as u64),
                    content: label.to_string(),
                    status: match idx {
                        0 => nuo_protocol::TodoStatus::Completed,
                        1 => nuo_protocol::TodoStatus::InProgress,
                        _ => nuo_protocol::TodoStatus::Pending,
                    },
                    created_at: 0,
                    updated_at: 0,
                });
            }
        }
        if name == "plugins" {
            state.desktop_plugins = crate::platform::plugins::DesktopPlugins::load_from(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/plugins")
                    .as_path(),
            );
            state.show_plugins_drawer = true;
        }
        let (w, h) = if matches!(name, "compact" | "agent-compact" | "targets-compact") {
            state.text_scale = 1.25;
            (760, 520)
        } else {
            (1280, 800)
        };
        let hover_only = Cell::new(false);
        let skip_buttons = Cell::new(false);
        let mut app = HeadlessApp::builder(
            Config::new("Nuo").unwrap().size(w, h),
            HeadlessConfig::cpu().with_scale(2.),
        )
        .on_event(|event| {
            if hover_only.get() && event::primary_press(event).is_some() {
                skip_buttons.set(true);
            }
            !skip_buttons.get()
        })
        .start(|f, input| {
            if name == "icons" {
                gallery(&mut state, f);
            } else {
                build(&mut state, f, input);
            }
        })
        .unwrap();
        app.step_frames(4, 1. / 60.).unwrap();
        let (width, height) = app.pixel_size();
        std::fs::write(
            out.join(format!("{name}-{width}x{height}.rgba")),
            app.read_pixels().unwrap(),
        )
        .unwrap();
        if matches!(name, "workspace" | "new-session" | "session") {
            let draft = if name != "session" {
                "home_draft"
            } else {
                "composer_input"
            };
            assert_quiet_input(&mut app, A11yRole::TextField, "search_threads");
            assert_quiet_input(&mut app, A11yRole::TextArea, draft);
        }
        if matches!(name, "workspace" | "new-session") {
            let (role, label, prefix) = if name == "workspace" {
                (
                    A11yRole::None,
                    "Chat with Software Developer",
                    "recipient-hover",
                )
            } else {
                (A11yRole::Button, "Marketplace", "hover")
            };
            let row = app.find(role, label).unwrap().bounds;
            // click_at emits move, down, up. Only pass the move to the UI.
            hover_only.set(true);
            app.click_at(row.x + row.w * 0.6, row.y + row.h * 0.5)
                .unwrap();
            hover_only.set(false);
            skip_buttons.set(false);
            app.step_frames(15, 1. / 30.).unwrap();
            std::fs::write(
                out.join(format!("{prefix}-{width}x{height}.rgba")),
                app.read_pixels().unwrap(),
            )
            .unwrap();
        }
        if name == "session" {
            app.click(A11yRole::None, "Change workspace").unwrap();
            app.step_frames(3, 1. / 60.).unwrap();
            let item = app.find(A11yRole::None, "/projects/studio").unwrap();
            assert!(item.bounds.y > 0. && item.bounds.y + item.bounds.h < h as f32);
            std::fs::write(
                out.join(format!("switch-workspace-{width}x{height}.rgba")),
                app.read_pixels().unwrap(),
            )
            .unwrap();
        }
    }
}

// Render the bundled package metadata. Simulate server replies locally so
// taking screenshots never installs packages, saves keys or contacts a provider.
fn discover_page(state: &mut AppState, name: &str, catalog: &crate::backend::catalog::Catalog) {
    use crate::state::discover::{
        ConnectionInfo, ConnectionList, DiscoverAction as Action, DiscoverFilter, DiscoverStep,
        Installed, Outcome, Reply,
    };
    use crate::state::{BackendCmd, UiEvent, reducer};
    fn reply(state: &mut AppState, commands: Vec<BackendCmd>, result: Outcome) -> Vec<BackendCmd> {
        let id = commands
            .into_iter()
            .find_map(|cmd| match cmd {
                BackendCmd::Discover(request) => Some(request.id),
                _ => None,
            })
            .unwrap();
        reducer::apply_event(
            state,
            UiEvent::Discover(Box::new(Reply {
                id,
                result: Ok(result),
            })),
        )
    }

    let open = match name {
        "marketplace" => Action::Open(DiscoverFilter::All),
        "providers" => Action::Open(DiscoverFilter::Providers),
        "skills" => Action::Open(DiscoverFilter::Skills),
        "bundles" => Action::Open(DiscoverFilter::Bundles),
        _ => Action::Goat,
    };
    let browsing = matches!(open, Action::Open(_));
    let browse = reducer::apply_action(state, UserAction::Discover(open));
    reply(state, browse, Outcome::Browse(catalog.clone(), Vec::new()));
    if browsing {
        assert_eq!(state.discover.step, DiscoverStep::Browse);
        return;
    }
    assert_eq!(state.discover.step, DiscoverStep::Review);
    if name == "package-review" {
        return;
    }
    let install = reducer::apply_action(state, UserAction::Discover(Action::ConfirmReview));
    state.managed = true;
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::LocalDaemon,
        endpoint: "ipc".into(),
    };
    let entry = catalog
        .entries
        .iter()
        .find(|e| e.id == "commandcode-goat")
        .unwrap();
    let commands = reply(
        state,
        install,
        Outcome::Installed(vec![Installed::trusted(entry)]),
    );
    assert!(matches!(commands.as_slice(), [BackendCmd::RefreshPlugins]));
    assert_eq!(state.discover.step, DiscoverStep::Browse);
    if name == "installed-providers" {
        reducer::apply_action(
            state,
            UserAction::Discover(Action::Filter(DiscoverFilter::Installed)),
        );
        return;
    }
    if name == "add-connection" {
        let inspect = reducer::apply_action(
            state,
            UserAction::Discover(Action::Review(entry.id.clone())),
        );
        reply(
            state,
            inspect,
            Outcome::Connections(ConnectionList::default()),
        );
        return;
    }
    state.toasts = optics_app::ui::patterns::ToastQueue::new();
    state.server_plugins.push(crate::state::PluginSummary {
        kind: nuo_protocol::PluginKind::Provider,
        id: entry.id.clone(),
        name: entry.name.clone(),
        admission: nuo_protocol::PluginAdmission::Trusted,
        version: Some(entry.version.clone()),
        runtime: "data".into(),
        description: None,
        keywords: vec![],
    });
    let action = if name == "connection-picker" {
        Action::PickModel
    } else {
        Action::Connections
    };
    let inspect = reducer::apply_action(state, UserAction::Discover(action));
    let connection = |name: &str, model: &str| ConnectionInfo {
        name: name.into(),
        provider: entry.id.clone(),
        ready: true,
        model: model.into(),
        models: vec!["example/fast".into(), "example/reasoning".into()],
        ..Default::default()
    };
    reply(
        state,
        inspect,
        Outcome::Connections(ConnectionList {
            rows: vec![
                connection("Personal", "example/fast"),
                connection("Work", "example/reasoning"),
            ],
            default_id: "Personal".into(),
            ..Default::default()
        }),
    );
    if name == "connection-group" {
        reducer::apply_action(
            state,
            UserAction::Discover(Action::Account("Personal".into())),
        );
    }
    assert!(!state.discover.busy);
}

fn assert_quiet_input(app: &mut HeadlessApp<'_>, role: A11yRole, label: &str) {
    let (width, height) = app.pixel_size();
    let before = app.read_pixels().unwrap();
    let field = app.click(role, label).unwrap().bounds;
    // The right edge includes the border and the fill, clear of the blinking caret.
    let edge = Rect {
        x: field.x + field.w * 0.9,
        w: field.w * 0.1,
        ..field
    };
    let after = app.read_pixels().unwrap();
    assert_eq!(
        HeadlessApp::diff_rect(&before, &after, width, height, edge, app.scale()),
        0,
        "Moving the pointer into {label} and clicking changed the field surface"
    );
}

fn gallery(state: &mut AppState, f: &mut Frame<'_>) {
    state.icons.ensure(f);
    theme::apply(f, ThemeMode::Dark, true, state.accent);
    let p = theme::palette(f);
    let icons = state.icons.entries();
    f.column()
        .flex(1.)
        .bg(p.bg_base)
        .items_center()
        .align(Align::Center)
        .gap(16.)
        .show(|f| {
            f.row().width(1140.).items_center().gap(12.).show(|f| {
                f.push_style(optics_app::ui::Style::new().with_fg(p.accent));
                f.icon(state.icons.brand, 32.);
                f.pop_style();
                f.text("Nuo Desktop").size(24.).weight(630.).show();
                flex_spacer(f);
                f.text(&format!("{} vectors   /   24 × 24", icons.len()))
                    .size(15.)
                    .color(p.muted)
                    .show();
            });
            for row in icons.chunks(8) {
                f.row().gap(12.).width(1140.).show(|f| {
                    for (name, id) in row {
                        f.column()
                            .width(132.)
                            .height(92.)
                            .items_center()
                            .align(Align::Center)
                            .gap(12.)
                            .corner_radii(14.)
                            .bg(p.layer1)
                            .show(|f| {
                                f.icon(*id, 29.);
                                f.text(name).size(13.).color(p.muted).show();
                            });
                    }
                });
            }
        });
}

#[test]
fn approval_history_and_current_mode_are_independent() {
    use crate::state::reducer;
    use nuo_protocol::{CommandRecord, CommandResult, RoundEvent};
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        },
        ..Default::default()
    };
    state.session.thread_id = Some("thread".into());
    state.session.push_command(
        CommandRecord::new("yolo", "").with_result(CommandResult::Ack {
            title: "Auto-approve mode ON".into(),
            detail: Some(vec!["Hard deny rules remain enforced".into()]),
        }),
    );
    state.session.push_user_message("After the command".into());
    state.session.unattended = true;
    let state = std::cell::RefCell::new(state);
    let mut app = HeadlessApp::new(
        Config::new("Nuo").unwrap().size(960, 680),
        HeadlessConfig::cpu(),
        |f, input| {
            let mut state = state.borrow_mut();
            for action in build(&mut state, f, input) {
                assert!(reducer::apply_action(&mut state, action).is_empty());
            }
        },
    )
    .unwrap();
    app.step_frames(3, 1. / 60.).unwrap();
    let receipt = app.find(A11yRole::None, "Show approval details").unwrap();
    let prompt = app.find(A11yRole::None, "After the command").unwrap();
    assert!(receipt.bounds.y < prompt.bounds.y);
    app.click(A11yRole::None, "Show approval details").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(
        app.find(A11yRole::None, "Hard deny rules remain enforced")
            .is_some()
    );
    app.click(A11yRole::None, "Auto-approve on").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(
        app.find(A11yRole::None, "Use /auto-approve off to restore prompts.")
            .is_some()
    );
    state
        .borrow_mut()
        .session
        .apply_round_event("thread", &RoundEvent::UnattendedChanged(false));
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(app.find(A11yRole::None, "Auto-approve on").is_none());
    assert!(
        app.find(A11yRole::None, "Hard deny rules remain enforced")
            .is_some()
    );
}

#[test]
fn target_search_takes_focus_and_enter_only_selects() {
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        },
        ..Default::default()
    };
    state.home_draft.set("Keep this draft");
    let mut app = HeadlessApp::new(
        Config::new("Nuo").unwrap().size(920, 640),
        HeadlessConfig::cpu(),
        |f, input| {
            for action in build(&mut state, f, input) {
                crate::state::reducer::apply_action(&mut state, action);
            }
        },
    )
    .unwrap();
    app.step_frames(3, 1. / 60.).unwrap();
    app.click(A11yRole::None, "Chat with Nuo").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    let trigger = app.find(A11yRole::None, "Chat with Nuo").unwrap().bounds;
    assert!(trigger.w < 160. && trigger.h <= 36., "{trigger:?}");
    let search = app.find(A11yRole::TextField, "search").unwrap().bounds;
    assert!((search.x - trigger.x).abs() < 20., "{search:?} {trigger:?}");
    assert!(search.y >= trigger.y + trigger.h);
    app.click(A11yRole::None, "Send").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(app.find(A11yRole::TextField, "search").is_none());
    app.click(A11yRole::None, "Chat with Nuo").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    app.press_key(key::ESCAPE, 0).unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(app.find(A11yRole::TextField, "search").is_none());
    app.click(A11yRole::None, "Chat with Nuo").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    app.type_text("developer").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    app.press_key(key::RETURN, 0).unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    drop(app);
    assert!(state.target_picker.is_none());
    assert_eq!(state.target_label(), "Developer");
    assert_eq!(state.home_draft.as_str(), "Keep this draft");
    assert!(state.opening_draft.is_none());
}

#[test]
fn commands_open_and_select_a_result() {
    exercise_commands(HeadlessConfig::cpu());
}

#[test]
#[ignore = "requires a Vulkan device"]
fn commands_open_and_select_a_result_on_gpu() {
    exercise_commands(HeadlessConfig::gpu());
}

fn exercise_commands(config: HeadlessConfig) {
    let mut state = AppState {
        theme_mode: ThemeMode::Dark,
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::Local,
            endpoint: "in-process".into(),
        },
        ..Default::default()
    };
    state.reduced_motion = true;
    state.threads = (0..4)
        .map(|i| ThreadItem {
            id: i.to_string(),
            title: "New thread".into(),
            workspace: "/projects/nuo-desktop".into(),
            status: "Idle".into(),
            message_count: 0,
            updated_at: 100 - i,
        })
        .collect();
    state.session.thread_id = Some("0".into());
    let mut app = HeadlessApp::new(
        Config::new("Nuo").unwrap().size(1120, 740),
        config.with_scale(2.),
        |f, input| {
            for action in build(&mut state, f, input) {
                crate::state::reducer::apply_action(&mut state, action);
            }
        },
    )
    .unwrap();
    app.step_frames(3, 1. / 60.).unwrap();
    app.click(A11yRole::Button, "Commands").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    let palette_open =
        |app: &HeadlessApp<'_>| app.find(A11yRole::Dialog, "Command palette").is_some();
    assert!(palette_open(&app));
    app.type_text("no matching command").unwrap();
    app.step(1. / 60.).unwrap();
    assert!(app.find(A11yRole::None, "No matching commands").is_some());
    app.press_key(key::ESCAPE, 0).unwrap();
    assert!(!palette_open(&app));
    app.click(A11yRole::Button, "Commands").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(palette_open(&app));
    assert!(app.find(A11yRole::Button, "Open plugins").is_some());
    // The scrim must receive the click, not the Marketplace button behind it.
    app.click(A11yRole::Button, "Marketplace").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(!palette_open(&app));
    assert!(app.find(A11yRole::None, "Desktop").is_none());
    for use_keyboard in [false, true] {
        app.click(A11yRole::Button, "Commands").unwrap();
        app.step_frames(2, 1. / 60.).unwrap();
        app.type_text("plugins").unwrap();
        app.step_frames(3, 1. / 60.).unwrap();
        if use_keyboard {
            app.press_key(key::RETURN, 0).unwrap();
        } else {
            app.click(A11yRole::Button, "Open plugins").unwrap();
        }
        app.step_frames(3, 1. / 60.).unwrap();
        assert!(!palette_open(&app));
        assert!(app.find(A11yRole::None, "Desktop").is_some());
        app.press_key(key::ESCAPE, 0).unwrap();
        app.step_frames(2, 1. / 60.).unwrap();
        assert!(app.find(A11yRole::None, "Desktop").is_none());
    }
    app.click(A11yRole::Button, "Commands").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    app.type_text("marketplace").unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(app.find(A11yRole::Button, "Browse marketplace").is_some());
    app.press_key(key::RETURN, 0).unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(!palette_open(&app));
    assert!(app.find(A11yRole::Button, "Manage").is_some());
}

#[test]
#[ignore = "requires a Vulkan device"]
fn agent_artwork_on_gpu() {
    use crate::backend::catalog::artwork::{Artwork, EDGE};
    use crate::state::{PluginSummary, UiEvent, conversation::Target, reducer};
    let mut state = AppState {
        managed: true,
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "ipc".into(),
        },
        ..Default::default()
    };
    state.server_plugins.push(PluginSummary {
        kind: nuo_protocol::PluginKind::Agent,
        id: "review".into(),
        name: "Reviewer".into(),
        admission: nuo_protocol::PluginAdmission::Trusted,
        version: None,
        runtime: "data".into(),
        description: None,
        keywords: vec![],
    });
    state.choices.select(Target::Agent("review".into()));
    let tile = [255, 0, 255, 255].repeat((EDGE * EDGE) as usize);
    reducer::apply_event(
        &mut state,
        UiEvent::CachedArtwork(std::sync::Arc::new(Artwork {
            catalog_sha256: "fixture".into(),
            pixels: [("review".into(), tile)].into(),
        })),
    );
    state.discover.leave();
    let state = std::cell::RefCell::new(state);
    let mut app = HeadlessApp::builder(
        Config::new("Nuo").unwrap().size(960, 680),
        HeadlessConfig::gpu(),
    )
    .on_start(|mut host| {
        state.borrow_mut().listing_images.start(&mut host);
        true
    })
    .on_stop(|_| state.borrow_mut().listing_images.stop())
    .start(|f, input| {
        build(&mut state.borrow_mut(), f, input);
    })
    .unwrap();
    let count = |app: &HeadlessApp<'_>| {
        app.read_pixels()
            .unwrap()
            .chunks_exact(4)
            .filter(|px| px[0] > 240 && px[1] < 10 && px[2] > 240)
            .count()
    };
    app.step_frames(3, 1. / 60.).unwrap();
    // One 22px recipient tile, including its rounded corners.
    let pixels = count(&app);
    assert!((400..=22 * 22).contains(&pixels), "{pixels} icon pixels");
    state.borrow_mut().managed = false;
    app.step_frames(3, 1. / 60.).unwrap();
    assert_eq!(count(&app), 0);
}
