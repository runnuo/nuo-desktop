//! Exercise live preview, confirmation and acknowledgement without a GPU.
use crate::state::{
    ActiveBackendKind, AppState, BackendCmd, ConnectionState, StartupMode, UiEvent, UserAction,
    reducer::{apply_action, apply_event},
};
use nuo_protocol::plugin::setup::SetupReview;
use serde_json::{Value, json};
use std::path::PathBuf;

fn suite(name: &str) -> Value {
    let file = std::env::var_os("NUO_CONFORMANCE_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../nuo-lib/crates/nuo-conformance/vectors")
        })
        .join(format!("{name}.json"));
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let suite: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(suite["version"], 1);
    assert_eq!(suite["suite"], name);
    assert!(!suite["cases"].as_array().unwrap().is_empty());
    suite
}

fn owner() -> AppState {
    AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "local".into(),
        },
        ..AppState::default()
    }
}

fn labels(draw: impl FnOnce(&mut super::Frame<'_>, &mut Vec<UserAction>)) -> String {
    use optics_app::ui::{Input, Ui};
    let mut ui = Ui::headless().unwrap();
    let mut actions = Vec::new();
    ui.frame(&Input::new((720., 1600.), 1. / 60.), |f| {
        f.column().show(|f| draw(f, &mut actions));
    });
    assert!(actions.is_empty());
    ui.snapshot()
        .unwrap()
        .accessibility_nodes()
        .into_iter()
        .filter_map(|node| node.name)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "requires NUO_TEST_CLIENT_EVIDENCE from the installed review workflow"]
fn installed_setup_review_gates() {
    use crate::state::workflow::{setup, setup_reviewed};
    use nuo_protocol::plugin::readiness::{DelegationIssue, DependencyIssue};
    use nuo_protocol::workflow::Timestamp;

    let evidence = crate::ui::tests::installed_capture("setup.json");
    let receipt =
        |key: &str| serde_json::from_value::<Box<SetupReview>>(evidence[key].clone()).unwrap();
    let ready = receipt("ready");
    let applied = receipt("applied");
    assert_eq!(ready.request.schedule, "draft");
    assert_eq!(ready.request, applied.request);
    assert_eq!(ready.plan, applied.plan);
    assert_eq!(ready.execution.unwrap().abi, 4);
    assert!(applied.applied);
    let deadline = ready.confirm_expires_at.unwrap();
    let now = Timestamp::from_second(deadline.as_second() - 1).unwrap();
    let begin = |review: &SetupReview| {
        let mut state = owner();
        let request = review.request.clone();
        state.setup_digest = Some(request.digest.clone());
        state.session.thread_id = Some(request.session.clone());
        state
            .revisions
            .push(serde_json::from_value(evidence["revision"].clone()).unwrap());
        assert_eq!(state.revisions[0].manifest.id, "human-review");
        assert_eq!(
            setup(&mut state, request.clone(), now),
            [BackendCmd::SetupWorkflow(request)]
        );
        state
    };
    let show = |state: &AppState, at| {
        let preview = state.setup_review.as_ref().unwrap();
        labels(|f, actions| super::setup_review(f, preview, false, at, actions))
    };
    let control = "Accept server grants and create manual plan";
    let mut legacy = ready.clone();
    legacy.execution = None;
    legacy.confirm_expires_at = None;
    legacy.confirm = Some("c".repeat(64));
    for preview in [&ready, &legacy] {
        let mut state = begin(preview);
        assert!(setup_reviewed(&mut state, preview.clone(), now).is_empty());
        assert!(show(&state, now).contains(control));
        let mut apply = preview.request.clone();
        apply.confirm.clone_from(&preview.confirm);
        let mut changed = apply.clone();
        changed
            .values
            .insert("plan.human_wait_secs".into(), "1".into());
        assert!(setup(&mut state, changed, now).is_empty());
        if preview.confirm_expires_at.is_some() {
            assert!(!show(&state, deadline).contains(control));
            assert!(setup(&mut state, apply.clone(), deadline).is_empty());
        }
        assert_eq!(
            setup(&mut state, apply.clone(), now),
            [BackendCmd::SetupWorkflow(apply.clone())]
        );
        assert_eq!(
            setup_reviewed(&mut state, applied.clone(), now),
            [BackendCmd::RefreshPlugins]
        );
        assert!(setup_reviewed(&mut state, preview.clone(), now).is_empty());
        assert!(state.setup_review.is_none() && state.setup_digest.is_none());
        assert!(setup(&mut state, apply, now).is_empty());
    }
    let mut blocked = vec![(receipt("missing"), "Parent thread missing")];
    for (issue, hint) in [
        (DelegationIssue::Pending, "is changing"),
        (
            DelegationIssue::Missing {
                package: "reader".into(),
            },
            "Missing delegated tool grant",
        ),
    ] {
        let mut review = ready.clone();
        review.confirm = None;
        review.confirm_expires_at = None;
        review.readiness.issues.push(DependencyIssue::SessionTool {
            agent: "explore".into(),
            tool: "lookup".into(),
            delegation: Some(issue),
        });
        blocked.push((review, hint));
    }
    for (preview, hint) in blocked {
        let mut state = begin(&preview);
        assert!(setup_reviewed(&mut state, preview.clone(), now).is_empty());
        let text = show(&state, now);
        assert!(text.contains(hint) && !text.contains(control), "{text}");
        let mut stolen = preview.request.clone();
        stolen.confirm.clone_from(&ready.confirm);
        assert!(setup(&mut state, stolen, now).is_empty());
    }
    let mut state = begin(&ready);
    assert!(setup_reviewed(&mut state, applied, now).is_empty());
    assert!(state.setup_review.is_none() && state.setup_digest.is_some());
}

#[test]
#[ignore = "requires NUO_TEST_CLIENT_EVIDENCE from the installed review workflow"]
fn installed_answer_requires_current_owner_preview() {
    use crate::state::workflow::{manage, reviewed};
    use nuo_protocol::plugin::management::{Change, ChangeReview};
    let evidence = crate::ui::tests::installed_capture("answer.json");
    let receipt =
        |key: &str| serde_json::from_value::<Box<ChangeReview>>(evidence[key].clone()).unwrap();
    let status = receipt("status");
    let preview = receipt("preview");
    let applied = receipt("applied");
    let answer = preview.request.clone();
    let wait = status.wait.as_ref().unwrap();
    // Use the captured time window even if the producer ran minutes ago.
    let now = wait.issued_at;
    assert_eq!(answer.schedule, "draft");
    assert_eq!(answer.operation, Change::Answer);
    assert_eq!(answer.values["choice"], "Keep");
    assert_eq!(answer.values["wait"], wait.id);
    let mut confirm = answer.clone();
    confirm.confirm = Some(preview.confirm.clone().unwrap());
    let begin = || {
        let mut state = owner();
        assert_eq!(
            manage(&mut state, status.request.clone(), now),
            [BackendCmd::ManageWorkflow(status.request.clone())]
        );
        assert!(reviewed(&mut state, status.clone(), now).is_empty());
        assert!(manage(&mut state, confirm.clone(), now).is_empty());
        assert_eq!(
            manage(&mut state, answer.clone(), now),
            [BackendCmd::ManageWorkflow(answer.clone())]
        );
        state
    };
    let mut state = begin();
    assert!(reviewed(&mut state, preview.clone(), now).is_empty());
    let verified = state.workflow_review.as_ref().unwrap();
    let text = labels(|f, actions| super::pending_question(f, verified, None, false, now, actions));
    for fragment in [
        "Mock research report",
        &wait.id,
        "Send \"Keep\"",
        "Further work may incur charges.",
        "Confirm answer",
    ] {
        assert!(text.contains(fragment), "{text}");
    }
    assert!(manage(&mut state, confirm.clone(), wait.expires_at).is_empty());
    for (key, value) in [("wait", "old"), ("choice", "Discard")] {
        let mut changed = confirm.clone();
        changed.values.insert(key.into(), value.into());
        assert!(manage(&mut state, changed, now).is_empty());
    }
    assert_eq!(
        manage(&mut state, confirm.clone(), now),
        [BackendCmd::ManageWorkflow(confirm.clone())]
    );
    assert_eq!(
        reviewed(&mut state, applied.clone(), now),
        [BackendCmd::RefreshPlugins]
    );
    assert!(reviewed(&mut state, receipt("after"), now).is_empty());
    assert!(reviewed(&mut state, preview.clone(), now).is_empty());
    assert!(state.workflow_review.as_ref().unwrap().wait.is_none());
    assert!(manage(&mut state, confirm.clone(), now).is_empty());
    assert!(manage(&mut state, answer.clone(), now).is_empty());

    let mut other_wait = preview.clone();
    other_wait
        .request
        .values
        .insert("wait".into(), "old".into());
    let mut other_choice = preview.clone();
    other_choice
        .request
        .values
        .insert("choice".into(), "Discard".into());
    let mut other_revision = preview.clone();
    other_revision.digest = "c".repeat(64);
    for stale in [other_wait, other_choice, other_revision, applied] {
        let mut state = begin();
        assert!(reviewed(&mut state, stale, now).is_empty());
        assert!(reviewed(&mut state, preview.clone(), now).is_empty());
        assert!(state.workflow_review.is_none() && !state.server_plugins_loading);
        assert!(manage(&mut state, confirm.clone(), now).is_empty());
    }
}

#[test]
#[ignore = "requires nuo-lib conformance vectors"]
fn workflow_review_compatibility() {
    let suite = suite("review_compatibility");
    let cases = suite["cases"].as_array().unwrap();
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let review: SetupReview = serde_json::from_value(case["input"].clone()).unwrap();
        let expected = &case["expected"];
        let mut state = AppState::new(&StartupMode::LocalDaemon, None, Vec::new());
        state.connection = ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "local".into(),
        };
        let mut request = review.request.clone();
        state.setup_digest = Some(request.digest.clone());
        state.session.thread_id = Some(request.session.clone());
        state.revisions.push(serde_json::from_value(json!({
            "digest": request.digest,
            "manifest": {
                "schema_version":1, "id":"inventory", "name":"Inventory", "version":"1.0.0", "preset":true,
                "orchestration":{"abi":review.execution.map_or(2, |e| e.abi), "roles":["auditor"], "state_version":1},
                "actions":[{"id":review.trigger, "operation":"trigger", "title":"Start"}]
            }
        })).unwrap());
        // Establish that each case has a working setup route before checking its gate.
        assert_eq!(
            apply_action(&mut state, UserAction::SetupWorkflow(request.clone())),
            vec![BackendCmd::SetupWorkflow(request.clone())],
            "{id}"
        );
        let applied = review.applied;
        // A create acknowledgement belongs to an apply request. Reconstruct
        // the matching live preview before submitting it.
        if applied {
            let mut preview = review.clone();
            preview.applied = false;
            preview.confirm = Some("c".repeat(64));
            let mut submit = request.clone();
            submit.confirm.clone_from(&preview.confirm);
            assert!(
                apply_event(&mut state, UiEvent::WorkflowReviewed(Box::new(preview))).is_empty()
            );
            assert_eq!(
                apply_action(&mut state, UserAction::SetupWorkflow(submit.clone())),
                [BackendCmd::SetupWorkflow(submit)]
            );
        }
        let commands = apply_event(&mut state, UiEvent::WorkflowReviewed(Box::new(review)));
        assert!(!state.server_plugins_loading, "{id}");
        if applied {
            assert_eq!(commands, vec![BackendCmd::RefreshPlugins], "{id}");
            assert!(
                state.setup_digest.is_none() && state.setup_review.is_none(),
                "{id}"
            );
        } else {
            assert!(commands.is_empty(), "{id}");
            let preview = state.setup_review.as_ref().unwrap();
            assert_eq!(
                json!(preview.execution.map(|e| e.abi)),
                *expected.get("abi").unwrap(),
                "{id}"
            );
            let text = preview.lines().join("\n");
            for fragment in expected["lines"].as_array().unwrap() {
                assert!(text.contains(fragment.as_str().unwrap()), "{id}: {text}");
            }
        }
        request.confirm = Some("stale".into());
        assert!(
            apply_action(&mut state, UserAction::SetupWorkflow(request.clone())).is_empty(),
            "{id}"
        );
        if expected["can_apply"].as_bool().unwrap() {
            request.confirm = Some(case["input"]["confirm"].as_str().unwrap().to_owned());
            let mut changed = request.clone();
            changed.prompt = Some("change after review".into());
            assert!(
                apply_action(&mut state, UserAction::SetupWorkflow(changed)).is_empty(),
                "{id}"
            );
            assert_eq!(
                apply_action(&mut state, UserAction::SetupWorkflow(request.clone())),
                vec![BackendCmd::SetupWorkflow(request)],
                "{id}"
            );
            assert!(state.setup_review.is_none(), "{id}");
        } else {
            assert!(
                state
                    .setup_review
                    .as_ref()
                    .is_none_or(|review| review.confirm.is_none()),
                "{id}"
            );
        }
    }
}

fn accepted_form(input: &Value) -> Option<String> {
    use crate::state::workflow::{manage, reviewed};
    use nuo_protocol::plugin::management::{Change, ChangeReview, WorkflowChange};

    let request: WorkflowChange = serde_json::from_value(input["request"].clone()).ok()?;
    let reply: Box<ChangeReview> = serde_json::from_value(input["review"].clone()).ok()?;
    let now = serde_json::from_value(input["now"].clone()).unwrap();
    let mut state = AppState {
        connection: ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint: "local".into(),
        },
        ..AppState::default()
    };
    let mut view = reply.clone();
    view.request = WorkflowChange {
        operation: Change::View,
        schedule: request.schedule.clone(),
        values: Default::default(),
        confirm: None,
    };
    view.confirm = None;
    view.applied = false;
    reviewed(&mut state, view, now);
    for (key, buffer) in &mut state.workflow_form.as_mut()?.fields {
        buffer.set(request.values.get(&format!("field.{key}"))?);
    }
    if manage(&mut state, request.clone(), now) != [BackendCmd::ManageWorkflow(request.clone())] {
        return None;
    }
    reviewed(&mut state, reply, now);
    let preview = state.workflow_review.as_ref()?;
    let text = format!(
        "{}\n{}",
        preview.details().join("\n"),
        preview.wait_notice()?
    );
    let confirmed = WorkflowChange {
        confirm: Some(preview.confirm.clone()?),
        ..request
    };
    (manage(&mut state, confirmed.clone(), now) == [BackendCmd::ManageWorkflow(confirmed)])
        .then_some(text)
}

#[test]
#[ignore = "requires nuo-lib conformance vectors"]
fn form_submission() {
    let suite = suite("form_submission");
    for case in suite["cases"].as_array().unwrap() {
        let id = &case["id"];
        let text = accepted_form(&case["input"]);
        assert_eq!(json!(text.is_some()), case["expected"]["accepted"], "{id}");
        if let Some(text) = text {
            for line in case["expected"]["lines"].as_array().unwrap() {
                assert!(text.contains(line.as_str().unwrap()), "{id} · {text}");
            }
        }
    }
}
