//! Native Desktop client for the disposable two-compositor fixture in scripts/check_tessera.py.

use super::*;
use crate::state::computer_use::Side;
use crate::state::{AppState, BackendCmd, ConnectionState, UserAction, reducer};
use nuo_protocol::{RoundEvent, TrustDecision, TrustDomain, tool_output::MediaPart};
use optics_app::{Config, HeadlessApp, HeadlessConfig, ui::A11yRole};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::env;
use std::time::Duration;

const PREFIX: &str = "mcp__tessera__interaction_domain_";
const STEPS: [&str; 7] = [
    "ensure",
    "preview_transfer",
    "transfer_window",
    "capture",
    "act",
    "capture",
    "reset",
];

async fn next(rx: &mut mpsc::Receiver<UiEvent>) -> UiEvent {
    match rx.recv().await.expect("desktop event channel closed") {
        UiEvent::BackendError(_) => panic!("private client error"),
        UiEvent::Disconnected => panic!("private daemon disconnected"),
        event => event,
    }
}

fn check_request(step: &str, arguments: &str, window: u64, preview: &Value) {
    let args: Value = serde_json::from_str(arguments).expect("tool arguments");
    match step {
        "preview_transfer" => assert!(args["window_id"] == window),
        "transfer_window" => {
            assert!(preview["expected_members"] == json!([window]));
            assert!(preview["target"] == "agent");
            assert!(args == *preview, "transfer differed from preview");
        }
        "act" => {
            assert!(args["coordinate_space"] == "capture_pixel");
            assert!(args["target_window_id"] == window);
            let actions = args["actions"].as_array().expect("action batch");
            assert_eq!(actions.len(), 1);
            assert!(actions[0]["type"] == "click");
            assert!(actions[0]["button"] == "left");
        }
        _ => {}
    }
}

fn counter_state(id: &str) -> AppState {
    let mut state = AppState::new(&StartupMode::LocalDaemon, None, vec![]);
    state.connection = ConnectionState::Ready {
        kind: ActiveBackendKind::LocalDaemon,
        endpoint: "socket".into(),
    };
    state.reduced_motion = true;
    state.session.thread_id = Some(id.into());
    state.session.provider = "trial".into();
    state.session.model = env::var("NUO_TEST_MODEL").unwrap();
    state.tabs.focus(id, Some("Tessera counter"));
    state
}

// Route the real discovery response through the workbench and click its
// Reconnect button. Keep display buffers and screenshots out of model input.
fn click_reconnect(id: &str, servers: Vec<nuo_protocol::McpServerInfo>) -> BackendCmd {
    let mut state = counter_state(id);
    let query = reducer::apply_action(&mut state, UserAction::SendPrompt("/mcp".into()));
    assert!(matches!(
        query.as_slice(),
        [BackendCmd::Capability {
            action: CapabilityAction::Refresh,
            ..
        }]
    ));
    reducer::apply_event(
        &mut state,
        UiEvent::Capabilities {
            thread_id: id.into(),
            snapshot: crate::state::capabilities::Inventory {
                mcp: servers,
                ..Default::default()
            },
        },
    );
    let mut commands = vec![];
    let mut app = HeadlessApp::new(
        Config::new("Nuo").unwrap().size(1120, 740),
        HeadlessConfig::cpu().with_scale(1.),
        |f, input| {
            for action in crate::ui::build(&mut state, f, input) {
                commands.extend(reducer::apply_action(&mut state, action));
            }
        },
    )
    .unwrap();
    app.step_frames(4, 1. / 60.).unwrap();
    assert!(app.find(A11yRole::None, "Connected · 6 tools").is_some());
    if env::var_os("NUO_TEST_KEEP_CAPTURES").is_some() {
        std::fs::write("desktop.rgba", app.read_pixels().unwrap()).unwrap();
    }
    app.click(A11yRole::Button, "Reconnect").unwrap();
    drop(app);
    assert_eq!(commands.len(), 1);
    commands.pop().unwrap()
}

fn counter_workbench<'a>(
    state: &'a RefCell<AppState>,
    commands: &'a RefCell<Vec<BackendCmd>>,
) -> HeadlessApp<'a> {
    HeadlessApp::builder(
        Config::new("Nuo").unwrap().size(1120, 740),
        HeadlessConfig::gpu().with_scale(1.),
    )
    .on_start(move |host| {
        state.borrow_mut().capture_textures.start(host);
        true
    })
    .on_stop(move |_| state.borrow_mut().capture_textures.stop())
    .start(move |f, input| {
        let mut state = state.borrow_mut();
        for action in crate::ui::build(&mut state, f, input) {
            commands
                .borrow_mut()
                .extend(reducer::apply_action(&mut state, action));
        }
    })
    .expect("Vulkan counter workbench")
}

fn check_frame(app: &mut HeadlessApp<'_>, name: &str) {
    app.step_frames(4, 1. / 60.).unwrap();
    assert_eq!(app.pixel_size(), (1120, 740));
    for node in app.accessibility_nodes() {
        for text in [node.name, node.description, node.value]
            .into_iter()
            .flatten()
        {
            assert!(
                !text.contains("\"observation_token\"") && !text.contains("\"image_path\""),
                "{name} exposed private MCP fields"
            );
        }
    }
    let pixels = app.read_pixels().expect("Vulkan readback");
    // Match the counter fixture's green +1 button, not merely a UI label.
    let green = pixels
        .chunks_exact(4)
        .filter(|p| p[0] < 80 && p[1] > 170 && p[2] < 90)
        .count();
    assert!(green >= 100, "{name} missing the counter button");
    if name == "review" {
        // Check the ring is inside the target, even when the model was
        // served a smaller raster than the Desktop reviewer.
        let mut left = 1120;
        let mut top = 740;
        let mut right = 0;
        let mut bottom = 0;
        for (i, p) in pixels.chunks_exact(4).enumerate() {
            if p[0] < 80 && p[1] > 170 && p[2] < 90 {
                left = left.min(i % 1120);
                right = right.max(i % 1120);
                top = top.min(i / 1120);
                bottom = bottom.max(i / 1120);
            }
        }
        let marker = pixels
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, p)| {
                (left..=right).contains(&(i % 1120))
                    && (top..=bottom).contains(&(i / 1120))
                    && p[0].abs_diff(79) < 8
                    && p[1].abs_diff(88) < 8
                    && p[2].abs_diff(224) < 8
            })
            .count();
        assert!(marker >= 8, "click marker missed the green button");
    }
    if env::var_os("NUO_TEST_KEEP_CAPTURES").is_some() {
        std::fs::write(format!("{name}.rgba"), pixels).unwrap();
    }
}

fn compare_captures(app: &mut HeadlessApp<'_>, state: &RefCell<AppState>) {
    check_frame(app, "comparison");
    for label in ["Before", "After", "Control released"] {
        let bounds = app
            .find(A11yRole::None, label)
            .expect("comparison label")
            .bounds;
        assert!(
            bounds.y >= 0. && bounds.y + bounds.h <= 740.,
            "{label} outside viewport"
        );
    }
    let selected = || {
        state
            .borrow()
            .session
            .computer
            .as_ref()
            .and_then(|c| c.detail)
    };
    app.click(A11yRole::None, "Before").unwrap();
    check_frame(app, "detail");
    assert!(matches!(selected(), Some(Side::Before)));
    // The underlying comparison may still have a pressable named After.
    // Select the foreground control from the modal's later paint pass.
    let tab = app
        .accessibility_nodes()
        .into_iter()
        .rev()
        .find(|node| node.name.as_deref() == Some("After") && node.role == A11yRole::Button)
        .expect("After tab")
        .bounds;
    app.click_at(tab.x + tab.w * 0.5, tab.y + tab.h * 0.5)
        .unwrap();
    app.step_frames(2, 1. / 60.).unwrap();
    assert!(matches!(selected(), Some(Side::After)));
}

#[tokio::test]
#[ignore = "only via scripts/check_tessera.py with a disposable native daemon"]
async fn tessera_counter() {
    tokio::time::timeout(Duration::from_secs(180), run())
        .await
        .expect("counter timed out");
}

async fn run() {
    let home = PathBuf::from(env::var("NUO_HOME").unwrap());
    let window: u64 = env::var("NUO_TEST_WINDOW").unwrap().parse().unwrap();
    let pid: u32 = env::var("NUO_TEST_SERVER_PID").unwrap().parse().unwrap();
    let discovery = nuo_host::discovery::discover().await.expect("test daemon");
    assert_eq!(
        nuo_host::discovery::global_discovery_path(),
        home.join("nuo-server/instance/server.json")
    );
    assert_eq!(discovery.pid, pid);
    assert_eq!(discovery.port, 0);
    let (tx, mut rx) = bridge::UiSender::channel(128);
    let mut manager = BackendManager::new();
    let link = manager
        .connect(StartupMode::LocalDaemon, Some(tx), Arc::new(|| {}))
        .await
        .unwrap();
    assert_eq!(link.kind, ActiveBackendKind::LocalDaemon);
    assert_eq!(link.endpoint, discovery.local_endpoint.unwrap().to_string());
    manager
        .create_thread(
            home.join("project").display().to_string(),
            Some("tessera-window".into()),
            None,
        )
        .await
        .unwrap();
    let (id, selected) = loop {
        if let UiEvent::ThreadSnapshotLoaded(snap) = next(&mut rx).await {
            assert_eq!(
                snap.harness_state.unwrap().role.as_deref(),
                Some("tessera-window")
            );
            break (snap.thread_id, snap.model);
        }
    };
    let wanted = env::var("NUO_TEST_MODEL").unwrap();
    select_model(&mut manager, &mut rx, &id, &selected, &wanted).await;
    pair_window(&manager, &mut rx, &id).await;
    exercise_counter(&mut manager, &mut rx, &id, window, &home).await;
    manager.disconnect().await;
}

async fn select_model(
    manager: &mut BackendManager,
    rx: &mut mpsc::Receiver<UiEvent>,
    id: &str,
    selected: &str,
    wanted: &str,
) {
    if selected != wanted {
        // GOAT requires explicit discovery on an empty instance.
        manager.refresh_provider_models().await.unwrap();
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let event = rx.recv().await.unwrap();
                if let UiEvent::BackendError(message) = &event
                    && !message.contains("is unavailable or unconfigured")
                {
                    panic!("model refresh failed");
                }
                if let UiEvent::ProviderPickerLoaded(picker) = event
                    && let Some(row) = picker.rows.iter().find(|row| row.id == "trial")
                    && row.models.iter().any(|model| model == wanted)
                {
                    assert!(row.key_ready);
                    break;
                }
            }
        })
        .await
        .expect("model missing after provider catalog refresh");
        manager
            .switch_model(id.into(), "trial".into(), wanted.into())
            .unwrap();
        loop {
            if let UiEvent::ProviderSwitched { model, .. } = next(rx).await {
                assert_eq!(model, wanted);
                break;
            }
        }
    }
}

async fn pair_window(manager: &BackendManager, rx: &mut mpsc::Receiver<UiEvent>, id: &str) {
    // Only the private instance generated by this test gets user-asset trust.
    manager
        .capability(id.to_owned(), CapabilityAction::Refresh)
        .unwrap();
    loop {
        if let UiEvent::Capabilities { snapshot, .. } = next(rx).await {
            let servers = snapshot.mcp;
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].name, "tessera");
            assert!(
                servers[0].state != nuo_protocol::McpServerState::Connected
                    && servers[0].tool_names.is_empty()
            );
            break;
        }
    }
    manager
        .send_request(
            Some(id.to_owned()),
            AgentRequest::SetWorkspaceTrust {
                domain: TrustDomain::UserAssets,
                decision: TrustDecision::Grant,
            },
        )
        .unwrap();
    loop {
        if let UiEvent::RoundEventReceived { event, .. } = next(rx).await
            && let RoundEvent::HarnessState(state) = *event
            && state.workspace_security.user_assets.is_trusted()
        {
            break;
        }
    }
    // Reconnect once while already paired. Replacing only the bridge must
    // release the instance lock and preserve the daemon session and grants.
    manager
        .capability(id.to_owned(), CapabilityAction::Reconnect("tessera".into()))
        .unwrap();
    let mut reconnected = false;
    loop {
        if let UiEvent::Capabilities {
            thread_id,
            snapshot,
        } = next(rx).await
        {
            let servers = snapshot.mcp;
            assert_eq!(thread_id, id);
            let [server] = servers.as_slice() else {
                panic!("expected one server")
            };
            assert!(
                server.state == nuo_protocol::McpServerState::Connected,
                "MCP discovery failed"
            );
            assert_eq!(server.tool_names.len(), 6);
            assert!(
                STEPS
                    .iter()
                    .all(|step| server.tool_names.contains(&format!("{PREFIX}{step}")))
            );
            if reconnected {
                break;
            }
            let BackendCmd::Capability { thread_id, action } = click_reconnect(id, servers) else {
                panic!("missing reconnect from Desktop")
            };
            assert_eq!(thread_id, id);
            assert_eq!(action, CapabilityAction::Reconnect("tessera".into()));
            manager.capability(thread_id, action).unwrap();
            reconnected = true;
        }
    }
    println!("Native IPC, private MCP trust, bridge reconnect and six window tools verified");
}

async fn exercise_counter(
    manager: &mut BackendManager,
    rx: &mut mpsc::Receiver<UiEvent>,
    id: &str,
    window: u64,
    home: &std::path::Path,
) {
    let task = format!(
        "Use only Tessera window {window} in this isolated test. Make these seven calls sequentially, one per turn. \
         1 ensure. 2 preview_transfer for window {window}. 3 transfer_window with the exact preview transfer object if the sole member is {window} (approved). \
         4 capture. 5 act immediately with its observation_token, target_window_id {window}, coordinate_space capture_pixel and a single left click at the center of the green plus in the image. \
         Use original capture pixel dimensions. No other input or retries. 6 capture again and read the new counter. \
         7 reset to release control (explicitly requested). Report the before and after values."
    );
    let state = RefCell::new(counter_state(id));
    let commands = RefCell::new(Vec::new());
    let mut app = counter_workbench(&state, &commands);
    let mut prompt = reducer::apply_action(&mut state.borrow_mut(), UserAction::SendPrompt(task));
    assert_eq!(prompt.len(), 1);
    let Some(BackendCmd::SendPrompt { thread_id, text }) = prompt.pop() else {
        panic!("missing counter prompt")
    };
    assert_eq!(thread_id, id);
    manager.send_prompt(thread_id, text).await.unwrap();
    let mut step = 0;
    let mut preview = Value::Null;
    let mut turns = 0;
    let mut approvals = 0;
    let mut reviewed_click = false;
    let mut counts = vec![];
    loop {
        let UiEvent::RoundEventReceived { event, thread_id } = next(rx).await else {
            continue;
        };
        assert_eq!(thread_id, id);
        reducer::apply_event(
            &mut state.borrow_mut(),
            UiEvent::RoundEventReceived {
                thread_id,
                event: event.clone(),
            },
        );
        match *event {
            RoundEvent::TurnStarted => {
                turns += 1;
                assert!(turns <= 9, "turn budget exceeded");
            }
            RoundEvent::PermissionRequest(p) => {
                approvals += 1;
                assert!(!p.elevation);
                assert_eq!(p.tool.strip_prefix(PREFIX), STEPS.get(step).copied());
                check_request(STEPS[step], &p.arguments, window, &preview);
                assert!(commands.borrow().is_empty());
                if STEPS[step] == "act" {
                    assert!(!reviewed_click);
                    assert!(
                        state
                            .borrow()
                            .session
                            .computer
                            .as_ref()
                            .and_then(|view| view.review(&p.arguments))
                            .is_some(),
                        "capture and click proposal do not match"
                    );
                    check_frame(&mut app, "review");
                    app.click(A11yRole::Button, "Allow once").unwrap();
                    reviewed_click = true;
                } else if STEPS[step] == "reset" {
                    check_frame(&mut app, "release");
                    assert!(app.find(A11yRole::None, "Control released").is_none());
                    app.click(A11yRole::Button, "Release control").unwrap();
                } else {
                    commands.borrow_mut().extend(reducer::apply_action(
                        &mut state.borrow_mut(),
                        UserAction::ResolvePermission {
                            thread_id: id.to_owned(),
                            request_id: p.id.clone(),
                            decision: PermissionDecision::Once,
                        },
                    ));
                }
                assert!(state.borrow().session.pending_permission.is_none());
                assert_eq!(commands.borrow().len(), 1);
                let Some(BackendCmd::ResolvePermission {
                    thread_id,
                    request_id,
                    decision,
                }) = commands.borrow_mut().pop()
                else {
                    panic!("missing counter permission reply")
                };
                assert!(thread_id == id && request_id == p.id);
                assert_eq!(decision, PermissionDecision::Once);
                manager
                    .resolve_permission(thread_id, request_id, decision)
                    .unwrap();
            }
            RoundEvent::ToolResult {
                name,
                structured,
                duration_ms,
                ..
            } => {
                let expected = STEPS[step];
                assert_eq!(name.strip_prefix(PREFIX), Some(expected));
                assert!(!structured.is_error(), "{expected} failed");
                let data = structured
                    .structured_value()
                    .expect("MCP structured content");
                match expected {
                    "preview_transfer" => preview = data["transfer"].clone(),
                    "transfer_window" => assert!(data["status"] == "committed"),
                    "capture" => {
                        let nuo_protocol::ToolOutput::Media { parts, .. } = &structured else {
                            panic!("missing capture attachment")
                        };
                        let png = parts
                            .iter()
                            .find_map(|part| match part {
                                MediaPart::Image { mime, data } if mime == "image/png" => {
                                    Some(data)
                                }
                                _ => None,
                            })
                            .expect("missing PNG");
                        assert!(png.starts_with("iVBOR"));
                        let title = data["windows"][0]["title"].as_str().expect("window title");
                        let count: u32 = title
                            .split_once("count=")
                            .unwrap()
                            .1
                            .split_once(',')
                            .unwrap()
                            .0
                            .parse()
                            .unwrap();
                        assert_eq!(count, if step == 3 { 0 } else { 1 });
                        counts.push(count);
                        if env::var_os("NUO_TEST_KEEP_CAPTURES").is_some() {
                            std::fs::write(home.join(format!("capture-{count}.b64")), png).unwrap();
                        }
                    }
                    "act" => {
                        assert!(data["disposition"] == "dispatched");
                        assert!(data["receipt"]["actions_applied"] == 1);
                    }
                    "reset" => assert!(data["status"] == "revoked"),
                    _ => {}
                }
                println!("{} {expected} {duration_ms} ms", step + 1);
                step += 1;
            }
            RoundEvent::RoundCompleted(summary) => {
                assert_eq!(step, STEPS.len());
                assert_eq!(counts, [0, 1]);
                assert!(reviewed_click, "click did not pass through Desktop review");
                compare_captures(&mut app, &state);
                println!("Vulkan click review, comparison and capture details verified");
                assert!(
                    commands.borrow().is_empty(),
                    "reviewing captures emitted backend actions"
                );
                if env::var_os("NUO_TEST_KEEP_CAPTURES").is_some() {
                    let report = json!({
                        "counter": counts, "turns": turns, "approvals": approvals,
                        "steps": STEPS, "duration_ms": summary.duration_ms,
                        "output_tokens": summary.output_tokens,
                    });
                    std::fs::write(home.join("trial.json"), report.to_string()).unwrap();
                }
                println!(
                    "{turns} turns, {approvals} one-time approvals, {} output tokens, {} ms",
                    summary.output_tokens, summary.duration_ms
                );
                break;
            }
            RoundEvent::Error(_) => panic!("agent error at counter step {step}"),
            RoundEvent::RoundInterrupted(_) => panic!("counter interrupted"),
            _ => {}
        }
    }
}
