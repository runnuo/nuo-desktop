//! Local workflow setup, lifecycle management, history inspection, and
//! permission-filtered export views rendered inside the Server plugins modal.

use super::layout::text;
use super::theme;
use crate::state::{AppState, UserAction};
use nuo_protocol::plugin::{
    bundle::Revision,
    history::{ExportFormat, HistoryOperation, HistoryQuery},
    inputs::{POLICY_FIELDS, Values, fields},
    management::{Change, WorkflowChange},
    runtime::WorkflowState,
    setup::WorkflowSetup,
};
use optics_ui::Frame;
use std::collections::BTreeMap;

pub(super) fn workflow_inputs(
    f: &mut Frame<'_>,
    revision: &Revision,
    buffers: &mut BTreeMap<String, optics_ui::TextBuf>,
    editing: bool,
) -> Values {
    let p = theme::palette(f);
    let mut current = revision.input_defaults.clone();
    current.extend(
        buffers
            .iter()
            .map(|(k, b)| (k.clone(), b.as_str().to_string())),
    );
    let mut changes = Values::new();
    let plugin_fields = fields(&revision.manifest.inputs, &current);
    for (key, label) in plugin_fields
        .into_iter()
        .chain(
            [
                ("plan.prompt", "Objective"),
                (
                    "plan.every_secs",
                    "Automatic interval in seconds (60–31536000, requires spending cap)",
                ),
            ]
            .into_iter()
            .filter(|_| editing)
            .map(|(k, l)| (k.into(), l.into())),
        )
        .chain(POLICY_FIELDS.map(|(k, l)| (k.to_owned(), l.to_owned())))
    {
        let default = revision
            .input_defaults
            .get(&key)
            .map(String::as_str)
            .unwrap_or_default();
        let buf = buffers.entry(key.clone()).or_insert_with(|| {
            optics_ui::TextBuf::new(if key == "plan.prompt" { 32768 } else { 4096 }, default)
        });
        f.text(&label)
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
        f.field(
            &format!("workflow-{editing}-{}-{key}", revision.digest),
            buf,
        )
        .placeholder(if key.starts_with("plan.") {
            "Use preset"
        } else {
            "Required"
        })
        .height(28.0)
        .show();
        let value = buf.as_str();
        if value.as_ref() != default {
            changes.insert(key, value.to_string());
        }
    }
    changes
}

pub(super) fn workflow_view(schedule: String) -> UserAction {
    UserAction::ManageWorkflow(WorkflowChange {
        schedule,
        operation: Change::View,
        values: Default::default(),
        confirm: None,
    })
}

pub(super) fn workflow_setup(
    f: &mut Frame<'_>,
    state: &mut AppState,
    revision: &Revision,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let open = state.setup_digest.as_ref() == Some(&revision.digest);
    if f.action(if open {
        "Cancel setup"
    } else {
        "Set up workflow"
    })
    .id(&format!("setup-{}", revision.digest))
    .subtle()
    .height(26.0)
    .show()
    .clicked
    {
        state.setup_digest = (!open).then(|| revision.digest.clone());
        state.setup_review = None;
        state.setup_values.clear();
        state.setup_id.set("");
        state.setup_prompt.set("");
    }
    if state.setup_digest.as_ref() != Some(&revision.digest) {
        return;
    }
    let Some(session) = state.session.thread_id.clone() else {
        f.text("Open a saved user thread to set up this workflow.")
            .size(text::SMALL)
            .color(p.muted)
            .show();
        return;
    };
    f.text(&format!("Parent thread · {session}"))
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
    f.field("setup_id", &mut state.setup_id)
        .placeholder("New plan ID")
        .height(28.0)
        .show();
    f.field("setup_prompt", &mut state.setup_prompt)
        .placeholder("Objective (leave blank to use preset)")
        .height(28.0)
        .show();
    let input = state.setup_prompt.as_str();
    let prompt = input.trim();
    let mut request = WorkflowSetup {
        values: workflow_inputs(f, revision, &mut state.setup_values, false),
        digest: revision.digest.clone(),
        schedule: state.setup_id.as_str().trim().into(),
        session,
        prompt: (!prompt.is_empty()).then(|| prompt.to_owned()),
        confirm: None,
    };
    if !state.server_plugins_loading
        && !request.schedule.is_empty()
        && f.action("Preview permissions and plan")
            .height(26.0)
            .show()
            .clicked
    {
        actions.push(UserAction::SetupWorkflow(request.clone()));
    }
    if let Some(review) = state.setup_review.as_ref().filter(|r| r.request == request) {
        for line in review.lines() {
            f.text(&line)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
        }
        if review.confirm.is_some()
            && !state.server_plugins_loading
            && f.action("Accept server grants and create manual plan")
                .height(28.0)
                .show()
                .clicked
        {
            request.confirm.clone_from(&review.confirm);
            actions.push(UserAction::SetupWorkflow(request));
        }
    }
}

pub(super) fn workflow_management(
    f: &mut Frame<'_>,
    state: &mut AppState,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.row().gap(6.0).items_center().show(|f| {
        f.field("workflow_lookup", &mut state.workflow_id)
            .placeholder("Plan ID including archived plans")
            .height(28.0)
            .show();
        if f.action("View history").height(26.0).show().clicked {
            let id = state.workflow_id.as_str();
            if !id.trim().is_empty() {
                actions.push(workflow_view(id.trim().into()));
            }
        }
    });
    let Some(review) = state.workflow_review.clone() else {
        return;
    };
    if f.action("Close workflow")
        .subtle()
        .height(24.0)
        .show()
        .clicked
    {
        state.workflow_review = None;
        state.workflow_history = None;
        state.workflow_export_verified_only = false;
        state.workflow_values.clear();
        return;
    }
    if review.history.iter().any(|run| run.structured.is_some())
        || review.latest_diff.is_some()
        || review.retention.is_some()
    {
        f.text(&format!(
            "{} · {}",
            review.request.schedule,
            review.runtime.summary()
        ))
        .size(text::SMALL)
        .color(p.text)
        .wrap(true)
        .show();
        for line in review.runtime.details() {
            f.text(&line)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
        }
        if let Some(retention) = &review.retention {
            f.text(&retention.summary())
                .size(text::SMALL)
                .color(if retention.corrupt_archived_count > 0 {
                    p.warning
                } else {
                    p.muted
                })
                .wrap(true)
                .show();
        }
        if let Some(diff) = &review.latest_diff {
            let diff_view = diff.to_ui_view(&review.request.schedule);
            super::view_renderer::render(
                f,
                &format!(
                    "workflow-diff-{}-{}-{}",
                    review.request.schedule, diff.from_cycle, diff.to_cycle
                ),
                &diff_view,
                super::view_renderer::ViewContext {
                    state: &state.session.ui_view_state,
                    plugins: &state.desktop_plugins,
                },
                560.0,
                actions,
            );
        }
        let loaded_range = state
            .workflow_history
            .as_ref()
            .filter(|h| h.schedule == review.request.schedule && h.runs.len() > 1)
            .and_then(|h| {
                let min = h.runs.iter().map(|r| r.attempt).min()?;
                let max = h.runs.iter().map(|r| r.attempt).max()?;
                Some((min, max, h.runs.len()))
            });
        if review.confirm.is_none() {
            f.row().gap(6.0).items_center().show(|f| {
                if f.action("Load full history")
                    .id("workflow_load_history")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Search {
                            key: None,
                            status: None,
                            from_cycle: None,
                            to_cycle: None,
                            limit: Some(50),
                        },
                    }));
                }
                let verified_label = if state.workflow_export_verified_only {
                    "Verified only: on"
                } else {
                    "Verified only: off"
                };
                if f.action(verified_label)
                    .id("workflow_export_verified_only")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    state.workflow_export_verified_only = !state.workflow_export_verified_only;
                }
                let (md_label, json_label, from_cycle, to_cycle) = match loaded_range {
                    Some((lo, hi, n)) => (
                        format!("Export loaded ({n}) MD"),
                        format!("Export loaded ({n}) JSON"),
                        Some(lo),
                        Some(hi),
                    ),
                    None => (
                        "Export latest MD".into(),
                        "Export latest JSON".into(),
                        None,
                        None,
                    ),
                };
                if f.action(&md_label)
                    .id("workflow_export_md")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Export {
                            format: ExportFormat::Markdown,
                            cycle: None,
                            from_cycle,
                            to_cycle,
                            verified_only: state.workflow_export_verified_only,
                        },
                    }));
                }
                if f.action(&json_label)
                    .id("workflow_export_json")
                    .subtle()
                    .height(24.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::QueryWorkflowHistory(HistoryQuery {
                        schedule: review.request.schedule.clone(),
                        operation: HistoryOperation::Export {
                            format: ExportFormat::Json,
                            cycle: None,
                            from_cycle,
                            to_cycle,
                            verified_only: state.workflow_export_verified_only,
                        },
                    }));
                }
            });
        }
        if let Some(hist) = state
            .workflow_history
            .as_ref()
            .filter(|h| h.schedule == review.request.schedule)
            .cloned()
        {
            if let Some(export) = &hist.export {
                let suffix = if export.truncated {
                    " · truncated"
                } else {
                    ""
                };
                f.text(&format!(
                    "Filtered export ready ({:?}) · {} cycles{suffix} · redacted: {}",
                    export.format,
                    export.cycles.len(),
                    export.redacted.join(", ")
                ))
                .size(text::SMALL)
                .color(p.accent)
                .wrap(true)
                .show();
                let ext = match export.format {
                    ExportFormat::Markdown => "md",
                    ExportFormat::Json => "json",
                };
                if f.action("Save export…")
                    .id("workflow_save_export")
                    .height(26.0)
                    .show()
                    .clicked
                    && let Ok(path) = optics_window::pick_save_path(
                        Some("Save Workflow Evidence Export"),
                        Some(&format!("{}-evidence.{ext}", review.request.schedule)),
                    )
                {
                    actions.push(UserAction::ExportTranscriptTo {
                        path,
                        content: export.content.clone(),
                    });
                }
            }
            if hist.runs.len() > review.history.len() {
                f.text(&format!(
                    "Loaded {} retained runs (including {} archived)",
                    hist.runs.len(),
                    hist.retention.archived_count
                ))
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
            }
        }
        let runs_to_show = state
            .workflow_history
            .as_ref()
            .filter(|h| h.schedule == review.request.schedule && !h.runs.is_empty())
            .map(|h| h.runs.clone())
            .unwrap_or_else(|| review.history.clone());
        for run in &runs_to_show {
            f.text(&format!(
                "Run {} · {} · {:?} · {} changes",
                run.attempt,
                run.finished,
                run.outcome,
                run.changes.unwrap_or_default()
            ))
            .size(text::SMALL)
            .color(p.text)
            .wrap(true)
            .show();
            if let Some(structured) = &run.structured {
                let view = structured.to_ui_view(
                    &review.request.schedule,
                    Some(run.finished),
                    Some(run.outcome),
                );
                super::view_renderer::render(
                    f,
                    &format!(
                        "workflow-history-{}-{}",
                        review.request.schedule, run.attempt
                    ),
                    &view,
                    super::view_renderer::ViewContext {
                        state: &state.session.ui_view_state,
                        plugins: &state.desktop_plugins,
                    },
                    560.0,
                    actions,
                );
            } else if let Some(detail) = &run.report {
                for line in detail.lines() {
                    f.text(&format!("Report | {}", line.replace(char::is_control, " ")))
                        .size(text::SMALL)
                        .color(p.text)
                        .wrap(true)
                        .show();
                }
            }
            if run.truncated {
                f.text("Report truncated")
                    .size(text::SMALL)
                    .color(p.warning)
                    .show();
            }
        }
        for notice in &review.notices {
            f.text(notice)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
        }
        if !review.current.is_empty() {
            f.text("Current configuration")
                .size(text::SMALL)
                .color(p.muted)
                .show();
            for line in review.current.lines() {
                f.text(line)
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .show();
            }
        }
    } else {
        for line in review.lines() {
            f.text(&line)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
        }
    }
    if let Some(token) = &review.confirm {
        if f.action(&format!(
            "Confirm {:?} · {}",
            review.request.operation, review.request.schedule
        ))
        .height(28.0)
        .show()
        .clicked
        {
            let mut request = review.request.clone();
            request.confirm = Some(token.clone());
            actions.push(UserAction::ManageWorkflow(request));
        }
        if f.action("Back to plan")
            .subtle()
            .height(26.0)
            .show()
            .clicked
        {
            actions.push(workflow_view(review.request.schedule.clone()));
        }
        return;
    }
    let mut preview = |operation, values| {
        let mut change = review.request.clone();
        change.operation = operation;
        change.values = values;
        actions.push(UserAction::ManageWorkflow(change));
    };
    match review.runtime.state {
        WorkflowState::Archived => {}
        WorkflowState::Paused => {
            if let Some(mut revision) = state
                .revisions
                .iter()
                .find(|r| r.digest == review.digest)
                .cloned()
            {
                revision.input_defaults.clone_from(&review.defaults);
                let values = workflow_inputs(f, &revision, &mut state.workflow_values, true);
                if !values.is_empty() && f.action("Review edits").height(26.0).show().clicked {
                    preview(Change::Edit, values);
                }
            }
            for (op, label) in [
                (Change::Resume, "Review resume"),
                (Change::Archive, "Review archive"),
            ] {
                if f.action(label).height(26.0).show().clicked {
                    preview(op, Default::default());
                }
            }
        }
        _ => {
            if f.action("Review pause").height(26.0).show().clicked {
                preview(Change::Pause, Default::default());
            }
        }
    }
}
