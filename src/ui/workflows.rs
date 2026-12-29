//! Workflow setup, lifecycle management, history inspection, and
//! permission-filtered export views for the Workflows page.

use super::layout::text;
use super::overlays::field_style;
use super::theme;
use crate::state::{AppState, UserAction, workflow::FormDraft};
use nuo_protocol::plugin::{
    bundle::Revision,
    history::{ExportFormat, HistoryOperation, HistoryQuery},
    inputs::{POLICY_FIELDS, Values, fields},
    management::{Change, ChangeReview, WorkflowChange},
    runtime::WorkflowState,
    setup::{SetupReview, WorkflowSetup},
};
use nuo_protocol::workflow::{FormField, Timestamp};
use optics_app::ui::{Frame, Style, TextBuf};
use optics_app::window::FileDialog;
use std::collections::BTreeMap;

#[cfg(test)]
mod conformance;
mod page;

pub(super) use page::build;

fn section_title(f: &mut Frame<'_>, title: &str) {
    let p = theme::palette(f);
    f.text(title)
        .size(text::H3)
        .weight(590.)
        .color(p.text)
        .wrap(true)
        .show();
}

fn form_field(f: &mut Frame<'_>, id: &str, label: &str, hint: &str, buf: &mut TextBuf) {
    let p = theme::palette(f);
    f.column().items_stretch().gap(5.).show(|f| {
        f.text(label)
            .size(text::SMALL)
            .weight(530.)
            .color(p.muted)
            .wrap(true)
            .show();
        f.field(id, buf)
            .placeholder(hint)
            .height(34.)
            .style(field_style(&p))
            .show();
    });
}

fn workflow_inputs(
    f: &mut Frame<'_>,
    revision: &Revision,
    buffers: &mut BTreeMap<String, TextBuf>,
    editing: bool,
) -> Values {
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
            TextBuf::new(if key == "plan.prompt" { 32768 } else { 4096 }, default)
        });
        if key == POLICY_FIELDS[0].0 {
            f.spacer(4.);
            section_title(f, "Run limits and notifications");
        }
        form_field(
            f,
            &format!("workflow-{editing}-{}-{key}", revision.digest),
            &label,
            if key.starts_with("plan.") {
                "Use preset"
            } else {
                "Required"
            },
            buf,
        );
        let value = buf.as_str();
        if value.as_ref() != default {
            changes.insert(key, value.to_string());
        }
    }
    changes
}

fn workflow_view(schedule: String) -> UserAction {
    UserAction::ManageWorkflow(WorkflowChange {
        schedule,
        operation: Change::View,
        values: Default::default(),
        confirm: None,
    })
}

fn workflow_setup(
    f: &mut Frame<'_>,
    state: &mut AppState,
    index: usize,
    actions: &mut Vec<UserAction>,
) {
    let revision = &state.revisions[index];
    let p = theme::palette(f);
    let open = state.setup_digest.as_ref() == Some(&revision.digest);
    f.row().show(|f| {
        if f.action(if open {
            "Cancel setup"
        } else {
            "Set up workflow"
        })
        .id(&format!("setup-{}", revision.digest))
        .height(32.)
        .style(Style::new().with_fg(if open { p.muted } else { p.text }))
        .show()
        .clicked
        {
            state.setup_digest = (!open).then(|| revision.digest.clone());
            state.setup_review = None;
            state.setup_values.clear();
            state.setup_id.set("");
            state.setup_prompt.set("");
        }
    });
    if state.setup_digest.as_ref() != Some(&revision.digest) {
        return;
    }
    let Some(session) = state.session.thread_id.clone() else {
        f.text("Open a saved thread to set up this workflow.")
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
    form_field(
        f,
        "setup_id",
        "Plan ID",
        "Enter a new ID",
        &mut state.setup_id,
    );
    form_field(
        f,
        "setup_prompt",
        "Objective",
        "Use preset",
        &mut state.setup_prompt,
    );
    let input = state.setup_prompt.as_str();
    let prompt = input.trim();
    let request = WorkflowSetup {
        values: workflow_inputs(f, revision, &mut state.setup_values, false),
        digest: revision.digest.clone(),
        schedule: state.setup_id.as_str().trim().into(),
        session,
        prompt: (!prompt.is_empty()).then(|| prompt.to_owned()),
        confirm: None,
    };
    if f.action("Preview permissions and plan")
        .disabled(state.server_plugins_loading || request.schedule.is_empty())
        .height(34.)
        .show()
        .clicked
    {
        actions.push(UserAction::SetupWorkflow(request.clone()));
    }
    if let Some(review) = state.setup_review.as_ref().filter(|r| r.request == request) {
        setup_review(
            f,
            review,
            state.server_plugins_loading,
            Timestamp::now(),
            actions,
        );
    }
}

fn setup_review(
    f: &mut Frame<'_>,
    review: &SetupReview,
    loading: bool,
    now: Timestamp,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    section_title(f, "Plan and permissions");
    for line in review.lines() {
        f.text(&line)
            .size(text::SMALL)
            .color(p.text)
            .wrap(true)
            .show();
    }
    if review.confirm.is_none() {
        return;
    }
    if !review.can_apply_at(now) {
        f.text("Approval expired or changed. Preview the plan again.")
            .size(text::SMALL)
            .color(p.warning)
            .wrap(true)
            .show();
    } else if !loading
        && f.action("Accept server grants and create manual plan")
            .height(34.)
            .primary()
            .show()
            .clicked
    {
        let mut request = review.request.clone();
        request.confirm.clone_from(&review.confirm);
        actions.push(UserAction::SetupWorkflow(request));
    }
}

fn confirm_change(
    f: &mut Frame<'_>,
    review: &ChangeReview,
    token: &str,
    loading: bool,
    actions: &mut Vec<UserAction>,
) {
    let title = match review.request.operation {
        Change::Answer => "Confirm answer".into(),
        Change::SubmitForm => "Confirm submission".into(),
        Change::CancelWait => "Confirm cancellation".into(),
        operation => format!("Confirm {operation:?} · {}", review.request.schedule),
    };
    if f.action(&title)
        .primary()
        .disabled(loading)
        .height(34.)
        .show()
        .clicked
    {
        let mut request = review.request.clone();
        request.confirm = Some(token.into());
        actions.push(UserAction::ManageWorkflow(request));
    }
    if f.action("Back to plan").subtle().height(30.).show().clicked {
        actions.push(workflow_view(review.request.schedule.clone()));
    }
}

fn pending_question(
    f: &mut Frame<'_>,
    review: &ChangeReview,
    draft: Option<&mut FormDraft>,
    loading: bool,
    now: Timestamp,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let Some(wait) = review.wait.as_ref().filter(|wait| wait.validate().is_ok()) else {
        f.text("Invalid pending question").color(p.warning).show();
        return;
    };
    section_title(f, &format!("Owner response · {}", review.request.schedule));
    if let Some(header) = &wait.header {
        f.text(header)
            .size(text::SMALL)
            .color(p.text)
            .wrap(true)
            .show();
    }
    f.text(&wait.prompt).color(p.text).wrap(true).show();
    f.text(&format!("Wait {} · expires {}", wait.id, wait.expires_at))
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
    if review.runtime.state != WorkflowState::Waiting || !wait.is_open(now) {
        f.text(if wait.is_form() {
            "This form is closed. Reopen the plan to check its status."
        } else {
            "This question is closed. Reopen the plan to check its status."
        })
        .color(p.warning)
        .wrap(true)
        .show();
        return;
    }
    if wait.is_form()
        && draft.as_ref().is_none_or(|draft| {
            !draft.belongs_to(review)
                || (review.request.operation == Change::SubmitForm
                    && draft.values() != review.request.values)
        })
    {
        f.text("Form changed. Reopen the plan to review it.")
            .color(p.warning)
            .wrap(true)
            .show();
        return;
    }
    if review.request.operation != Change::View {
        if let (Some(notice), Some(token)) = (review.wait_notice(), &review.confirm) {
            if let Some(description) = wait
                .options
                .iter()
                .find(|option| review.request.values.get("choice") == Some(&option.label))
                .and_then(|option| option.description.as_ref())
            {
                f.text(description)
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .show();
            }
            f.text(&notice)
                .size(text::SMALL)
                .color(p.warning)
                .wrap(true)
                .show();
            if review.request.operation == Change::SubmitForm {
                f.text("These fields go to the workflow and are stored locally.")
                    .size(text::SMALL)
                    .color(p.warning)
                    .wrap(true)
                    .show();
            }
            confirm_change(f, review, token, loading, actions);
        } else {
            f.text("Question changed. Reopen the plan to check its status.")
                .color(p.warning)
                .wrap(true)
                .show();
        }
        return;
    }
    let mut preview = |operation, values| {
        actions.push(UserAction::ManageWorkflow(WorkflowChange {
            schedule: review.request.schedule.clone(),
            operation,
            values,
            confirm: None,
        }))
    };
    let submit = if wait.is_form()
        && let Some(draft) = draft
    {
        if loading {
            f.text("Waiting for server review…").color(p.muted).show();
            return;
        }
        for field in &wait.fields {
            let key = field.key();
            let Some(buf) = draft.fields.get_mut(key) else {
                return;
            };
            let id = format!("form-{}-{key}", wait.id);
            match field {
                FormField::Choice { options, .. } => {
                    f.text(field.label())
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                    f.wrap().gap(6.).row_gap(4.).show(|f| {
                        for (index, option) in options.iter().enumerate() {
                            if f.action(option)
                                .id(&format!("{id}-{index}"))
                                .tooltip(option)
                                .active(buf.as_str().as_ref() == option)
                                .height(32.)
                                .show()
                                .clicked
                            {
                                buf.set(option);
                            }
                        }
                    });
                }
                _ => {
                    f.row().items_center().gap(8.).show(|f| {
                        f.text(&field.description())
                            .size(text::SMALL)
                            .color(p.muted)
                            .wrap(true)
                            .flex(1.)
                            .show();
                        f.field(&id, buf)
                            .placeholder("Required")
                            .style(field_style(&p))
                            .height(34.)
                            .flex(2.)
                            .show();
                    });
                }
            }
            let value = buf.as_str();
            if !value.is_empty() && !field.accepts(&value) {
                let hint = match field {
                    FormField::Text { .. } => {
                        "Check length, leading or trailing spaces and special characters."
                    }
                    FormField::Integer { .. } => {
                        "Enter a whole number in range without leading zeros."
                    }
                    FormField::Choice { .. } => "Select one of the options.",
                };
                f.text(hint)
                    .color(p.warning)
                    .size(text::SMALL)
                    .wrap(true)
                    .show();
            }
        }
        Some(draft.values())
    } else {
        None
    };
    for (index, option) in wait.options.iter().enumerate() {
        f.row().items_center().gap(8.).show(|f| {
            let label = match &option.description {
                Some(description) => format!("{} · {description}", option.label),
                None => option.label.clone(),
            };
            f.text(&label)
                .color(p.text)
                .size(text::SMALL)
                .wrap(true)
                .flex(1.)
                .show();
            if f.action(&format!("Review answer {}", index + 1))
                .id(&format!("wait-{}-{index}", wait.id))
                .disabled(loading)
                .height(32.)
                .show()
                .clicked
            {
                preview(
                    Change::Answer,
                    Values::from([
                        ("wait".into(), wait.id.clone()),
                        ("choice".into(), option.label.clone()),
                    ]),
                );
            }
        });
    }
    f.wrap().gap(8.).row_gap(6.).show(|f| {
        if let Some(values) = submit
            && f.action("Review submission")
                .id(&format!("review-form-{}", wait.id))
                .disabled(wait.form_values(&values).is_err())
                .height(34.)
                .primary()
                .show()
                .clicked
        {
            preview(Change::SubmitForm, values);
        }
        if f.action("Review cancellation")
            .id(&format!("cancel-{}", wait.id))
            .disabled(loading)
            .height(32.)
            .show()
            .clicked
        {
            preview(
                Change::CancelWait,
                Values::from([("wait".into(), wait.id.clone())]),
            );
        }
    });
}

fn workflow_management(
    f: &mut Frame<'_>,
    state: &mut AppState,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.row().gap(8.).items_center().show(|f| {
        let submitted = f
            .field("workflow_lookup", &mut state.workflow_id)
            .placeholder(if width / state.text_scale.max(1.) < 390. {
                "Plan ID"
            } else {
                "Plan ID, including archived plans"
            })
            .leading(state.icons.history, 15.)
            .height(34.)
            .style(field_style(&p).with_bg(p.layer1))
            .flex(1.)
            .show()
            .submitted;
        let id = state.workflow_id.as_str();
        let enabled = !id.trim().is_empty() && !state.server_plugins_loading && !state.modal_open();
        let clicked = f
            .action("View history")
            .disabled(!enabled)
            .height(34.)
            .show()
            .clicked;
        if enabled && (submitted || clicked) {
            actions.push(workflow_view(id.trim().into()));
        }
    });
    let Some(mut review) = state.workflow_review.clone() else {
        return;
    };
    let (_, close) = f.row().items_center().gap(8.).show(|f| {
        f.text("Workflow history")
            .size(text::H3)
            .weight(590.)
            .color(p.text)
            .flex(1.)
            .show();
        f.action("Close workflow")
            .subtle()
            .style(Style::new().with_fg(p.muted))
            .height(30.)
            .show()
            .clicked
    });
    if close {
        state.workflow_review = None;
        state.workflow_form = None;
        state.workflow_history = None;
        state.workflow_export_verified_only = false;
        state.workflow_values.clear();
        return;
    }
    // Render the pending question before long reports and configuration.
    // Only consume it in this frame's copy to avoid repeating it in details.
    if review.request.operation.is_wait()
        || (review.wait.is_some() && review.request.operation == Change::View)
    {
        f.column().items_stretch().gap(6.).show(|f| {
            pending_question(
                f,
                &review,
                state.workflow_form.as_mut(),
                state.server_plugins_loading,
                Timestamp::now(),
                actions,
            );
        });
        if review.request.operation != Change::View {
            return;
        }
        review.wait = None;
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
        for line in review.details() {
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
                    text_scale: state.text_scale,
                    state: &state.session.ui_view_state,
                    plugins: &state.desktop_plugins,
                    stage: &state.view_stage,
                },
                width,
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
            f.wrap().gap(6.).row_gap(4.).items_center().show(|f| {
                if f.action("Load full history")
                    .id("workflow_load_history")
                    .subtle()
                    .height(30.)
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
                    .active(state.workflow_export_verified_only)
                    .height(30.)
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
                    .height(30.)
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
                    .height(30.)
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
                if f.action("Save export…")
                    .id("workflow_save_export")
                    .height(30.)
                    .show()
                    .clicked
                {
                    let ext = match export.format {
                        ExportFormat::Markdown => "md",
                        ExportFormat::Json => "json",
                    };
                    let name = format!("{}-evidence.{ext}", review.request.schedule);
                    let dialog = FileDialog::new().title("Save Workflow Evidence Export");
                    if let Some(path) = super::dialogs::local_path(
                        dialog.pick_save_path(Some(&name)),
                        &mut state.toasts,
                    ) {
                        actions.push(UserAction::ExportTranscriptTo {
                            path,
                            content: export.content.clone(),
                        });
                    }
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
            .size(text::UI)
            .weight(570.)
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
                        text_scale: state.text_scale,
                        state: &state.session.ui_view_state,
                        plugins: &state.desktop_plugins,
                        stage: &state.view_stage,
                    },
                    width,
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
            section_title(f, "Current configuration");
            for line in review.current.lines() {
                f.text(line)
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .show();
            }
        }
        if let Some(proposed) = &review.proposed {
            section_title(f, "Proposed configuration");
            f.text(proposed)
                .size(text::SMALL)
                .color(p.text)
                .wrap(true)
                .show();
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
        confirm_change(f, &review, token, state.server_plugins_loading, actions);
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
                section_title(f, "Edit paused plan");
                let values = workflow_inputs(f, &revision, &mut state.workflow_values, true);
                if !values.is_empty() && f.action("Review edits").height(32.).show().clicked {
                    preview(Change::Edit, values);
                }
            }
            f.wrap().gap(8.).row_gap(4.).show(|f| {
                for (op, label) in [
                    (Change::Resume, "Review resume"),
                    (Change::Archive, "Review archive"),
                ] {
                    if f.action(label).height(32.).show().clicked {
                        preview(op, Default::default());
                    }
                }
            });
        }
        _ => {
            if f.action("Review pause").height(32.).show().clicked {
                preview(Change::Pause, Default::default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        ActiveBackendKind, BackendCmd, ConnectionState, UiEvent,
        discover::DiscoverStep,
        reducer::{apply_action, apply_event},
    };
    use nuo_protocol::workflow::{Choice, HumanWait};
    use optics_app::ui::{Input, Ui};

    fn waiting_plan() -> AppState {
        let now = Timestamp::now();
        let wait = HumanWait::new(
            "Which source?".into(),
            None,
            ["A", "B"]
                .map(|label| Choice {
                    label: label.into(),
                    description: None,
                })
                .into(),
            now,
            Timestamp::from_second(now.as_second() + 600).unwrap(),
        )
        .unwrap();
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "test".into(),
            },
            workflow_review: Some(
                serde_json::from_value(serde_json::json!({
                    "request":{"schedule":"audit","operation":"view"},
                    "wait":wait,"digest":"b".repeat(64),"current":"","defaults":{},
                    "history":[],"notices":[],"applied":false,
                    "runtime":{"state":"waiting","attempts":1,
                        "usage":{"tasks":0,"requests":0,"tokens":0,"cost_nano_usd":0,
                                 "incomplete":false,"recent_tasks":[]}}
                }))
                .unwrap(),
            ),
            ..AppState::default()
        };
        state.discover.step = DiscoverStep::Workflows;
        state
    }

    fn form_plan() -> AppState {
        let mut state = waiting_plan();
        let mut view = state.workflow_review.take().unwrap();
        let now = Timestamp::now();
        view.digest = "b".repeat(64);
        view.wait = Some(
            HumanWait::new_form(
                "Enter dispatch details".into(),
                Some("Dispatch request".into()),
                vec![
                    FormField::Text {
                        key: "team".into(),
                        label: "Team".into(),
                        max_bytes: 12,
                    },
                    FormField::Integer {
                        key: "units".into(),
                        label: "Units".into(),
                        min: 1,
                        max: 100,
                    },
                    FormField::Choice {
                        key: "priority".into(),
                        label: "Priority".into(),
                        options: vec!["Normal".into(), "Urgent".into()],
                    },
                ],
                now,
                Timestamp::from_second(now.as_second() + 600).unwrap(),
            )
            .unwrap(),
        );
        apply_event(&mut state, UiEvent::ChangeReviewed(view));
        state
    }

    #[test]
    fn pending_form_renders_fields_and_confirms_exact_values() {
        use crate::ui::tests::click_named;
        let mut ui = Ui::headless().unwrap();
        let mut state = form_plan();
        let mut preview = state.workflow_review.clone().unwrap();
        let wait = preview.wait.as_ref().unwrap();
        let input = Input::new((1118., 740.), 1. / 60.);
        ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
        let labels = |ui: &mut Ui| {
            ui.snapshot()
                .unwrap()
                .accessibility_nodes()
                .into_iter()
                .filter_map(|n| n.name)
                .collect::<Vec<_>>()
                .join("\n")
        };
        let fields = labels(&mut ui);
        for text in [
            "Team (up to 12 bytes)",
            "Units (1–100)",
            "Priority",
            "Normal",
            "Urgent",
        ] {
            assert!(fields.contains(text), "{fields}");
        }
        assert!(click_named(&mut ui, &mut state, "Review submission").is_empty());
        let buffers = &mut state.workflow_form.as_mut().unwrap().fields;
        buffers.get_mut("team").unwrap().set("Orchid");
        buffers.get_mut("units").unwrap().set("3");
        assert!(click_named(&mut ui, &mut state, "Urgent").is_empty());
        let requested = WorkflowChange {
            operation: Change::SubmitForm,
            schedule: "audit".into(),
            values: Values::from([
                ("wait".into(), wait.id.clone()),
                ("field.team".into(), "Orchid".into()),
                ("field.units".into(), "3".into()),
                ("field.priority".into(), "Urgent".into()),
            ]),
            confirm: None,
        };
        assert_eq!(
            state.workflow_form.as_ref().unwrap().values(),
            requested.values
        );
        let actions = click_named(&mut ui, &mut state, "Review submission");
        assert_eq!(actions, [UserAction::ManageWorkflow(requested.clone())]);
        assert_eq!(
            apply_action(&mut state, actions[0].clone()),
            [BackendCmd::ManageWorkflow(requested.clone())]
        );
        preview.request = requested.clone();
        preview.confirm = Some("a".repeat(64));
        apply_event(&mut state, UiEvent::ChangeReviewed(preview.clone()));
        ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
        let notice = labels(&mut ui);
        for text in [
            r#"team="Orchid""#,
            r#"units="3""#,
            r#"priority="Urgent""#,
            "Further work may incur charges.",
            "These fields go to the workflow and are stored locally.",
        ] {
            assert!(
                notice.find(text).unwrap() < notice.find("Confirm submission").unwrap(),
                "{notice}"
            );
        }
        let confirmed = WorkflowChange {
            confirm: preview.confirm.take(),
            ..requested
        };
        let actions = click_named(&mut ui, &mut state, "Confirm submission");
        assert_eq!(actions, [UserAction::ManageWorkflow(confirmed.clone())]);
        assert_eq!(
            apply_action(&mut state, actions[0].clone()),
            [BackendCmd::ManageWorkflow(confirmed)]
        );
        assert!(state.workflow_form.is_none() && state.workflow_review.is_none());
        preview.applied = true;
        preview.wait = None;
        assert_eq!(
            apply_event(&mut state, UiEvent::ChangeReviewed(preview.clone())),
            [BackendCmd::RefreshPlugins]
        );
        assert!(apply_event(&mut state, UiEvent::ChangeReviewed(preview)).is_empty());
    }

    #[test]
    fn form_submission_rejects_stale_inputs_and_expired_confirmation() {
        use crate::state::workflow::manage;
        let mut state = form_plan();
        let mut preview = state.workflow_review.clone().unwrap();
        let expiry = preview.wait.as_ref().unwrap().expires_at;
        let draft = state.workflow_form.as_mut().unwrap();
        for (key, value) in [("team", "Orchid"), ("units", "3"), ("priority", "Normal")] {
            draft.fields.get_mut(key).unwrap().set(value);
        }
        preview.request.operation = Change::SubmitForm;
        preview.request.values = draft.values();
        preview.confirm = Some("a".repeat(64));
        let request = preview.request.clone();
        let owner = state.connection.clone();
        for kind in [ActiveBackendKind::Remote, ActiveBackendKind::Local] {
            state.connection = ConnectionState::Ready {
                kind,
                endpoint: "other".into(),
            };
            assert!(manage(&mut state, request.clone(), Timestamp::now()).is_empty());
        }
        state.connection = owner;
        let mut changed = request.clone();
        changed.values.insert("field.units".into(), "4".into());
        assert!(manage(&mut state, changed.clone(), Timestamp::now()).is_empty());
        assert!(manage(&mut state, request.clone(), expiry).is_empty());
        assert_eq!(
            manage(&mut state, request.clone(), Timestamp::now()).len(),
            1
        );
        apply_event(&mut state, UiEvent::ChangeReviewed(preview.clone()));
        let confirmed = WorkflowChange {
            confirm: preview.confirm.clone(),
            ..request.clone()
        };
        changed.confirm = confirmed.confirm.clone();
        assert!(manage(&mut state, changed, Timestamp::now()).is_empty());
        assert!(manage(&mut state, confirmed.clone(), expiry).is_empty());
        let mut forged = confirmed.clone();
        forged.confirm = Some("c".repeat(64));
        assert!(manage(&mut state, forged, Timestamp::now()).is_empty());
        state
            .workflow_form
            .as_mut()
            .unwrap()
            .fields
            .get_mut("units")
            .unwrap()
            .set("4");
        assert!(manage(&mut state, confirmed.clone(), Timestamp::now()).is_empty());

        // A new wait on the same plan can reuse keys but never earlier values or tokens.
        let mut next = form_plan().workflow_review.unwrap();
        next.wait.as_mut().unwrap().id = uuid::Uuid::new_v4().to_string();
        apply_event(&mut state, UiEvent::ChangeReviewed(next));
        assert!(
            state
                .workflow_form
                .as_ref()
                .unwrap()
                .fields
                .values()
                .all(|v| v.as_str().is_empty())
        );
        assert!(manage(&mut state, request, Timestamp::now()).is_empty());
        assert!(apply_event(&mut state, UiEvent::ChangeReviewed(preview)).is_empty());
        assert!(manage(&mut state, confirmed, Timestamp::now()).is_empty());
        assert_eq!(
            state.workflow_review.unwrap().request.operation,
            Change::View
        );
    }

    #[test]
    fn waiting_replies_require_owner_preview_and_exact_confirmation() {
        for operation in [Change::Answer, Change::CancelWait] {
            let mut state = waiting_plan();
            let mut review = state.workflow_review.clone().unwrap();
            let mut request = review.request.clone();
            request.operation = operation;
            request
                .values
                .insert("wait".into(), review.wait.as_ref().unwrap().id.clone());
            if operation == Change::Answer {
                request.values.insert("choice".into(), "A".into());
            }
            let submit = |state: &mut AppState, change: &WorkflowChange| {
                apply_action(state, UserAction::ManageWorkflow(change.clone()))
            };
            for kind in [ActiveBackendKind::Remote, ActiveBackendKind::Local] {
                let mut denied = waiting_plan();
                denied.workflow_review = Some(review.clone());
                denied.connection = ConnectionState::Ready {
                    kind,
                    endpoint: "other".into(),
                };
                assert!(submit(&mut denied, &request).is_empty());
            }
            for (key, value) in [("wait", "stale"), ("choice", "unknown"), ("extra", "value")] {
                let mut other = request.clone();
                other.values.insert(key.into(), value.into());
                assert!(submit(&mut state, &other).is_empty());
            }
            let mut confirmed = request.clone();
            confirmed.confirm = Some("a".repeat(64));
            assert!(submit(&mut state, &confirmed).is_empty());
            assert_eq!(
                submit(&mut state, &request),
                [BackendCmd::ManageWorkflow(request.clone())]
            );
            review.request = request;
            review.confirm = confirmed.confirm.clone();
            assert!(apply_event(&mut state, UiEvent::ChangeReviewed(review.clone())).is_empty());
            let mut forged = confirmed.clone();
            forged.confirm = Some("forged".into());
            assert!(submit(&mut state, &forged).is_empty());
            let mut replaced = confirmed.clone();
            replaced.values.insert("choice".into(), "B".into());
            assert!(submit(&mut state, &replaced).is_empty());
            assert_eq!(
                submit(&mut state, &confirmed),
                [BackendCmd::ManageWorkflow(confirmed.clone())]
            );
            assert!(state.workflow_review.is_none());
            review.confirm = None;
            review.applied = true;
            review.wait = None;
            assert_eq!(
                apply_event(&mut state, UiEvent::ChangeReviewed(review)),
                [BackendCmd::RefreshPlugins]
            );
            assert!(submit(&mut state, &confirmed).is_empty());
        }
    }

    #[test]
    fn a_closed_question_cannot_start_an_answer_or_cancellation() {
        let mut state = waiting_plan();
        let mut review = state.workflow_review.take().unwrap();
        let wait = review.wait.as_mut().unwrap();
        wait.issued_at = "2020-01-01T00:00:00Z".parse().unwrap();
        wait.expires_at = "2020-01-01T00:01:00Z".parse().unwrap();
        let mut request = review.request.clone();
        request.values.insert("wait".into(), wait.id.clone());
        state.workflow_review = Some(review);
        for op in [Change::CancelWait, Change::Answer] {
            request.operation = op;
            if op == Change::Answer {
                request.values.insert("choice".into(), "A".into());
            }
            assert!(
                apply_action(&mut state, UserAction::ManageWorkflow(request.clone())).is_empty()
            );
        }
        let mut ui = Ui::headless().unwrap();
        let input = Input::new((760., 520.), 1. / 60.);
        let actions = ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
        assert!(actions.is_empty());
        let labels: Vec<_> = ui
            .snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .filter_map(|node| node.name)
            .collect();
        assert!(
            labels
                .iter()
                .any(|label| label.contains("question is closed"))
        );
        assert!(
            !labels
                .iter()
                .any(|label| label.starts_with("Review answer") || label == "Review cancellation")
        );
    }

    #[test]
    fn stale_wait_reviews_cannot_reopen_a_confirmation() {
        let mut state = waiting_plan();
        let mut preview = state.workflow_review.clone().unwrap();
        preview.request.operation = Change::Answer;
        preview.request.values = Values::from([
            ("wait".into(), preview.wait.as_ref().unwrap().id.clone()),
            ("choice".into(), "A".into()),
        ]);
        preview.confirm = Some("a".repeat(64));
        let request = preview.request.clone();
        assert_eq!(
            apply_action(&mut state, UserAction::ManageWorkflow(request.clone())),
            [BackendCmd::ManageWorkflow(request)]
        );
        let mut changed = preview.clone();
        changed.request.values.insert("choice".into(), "B".into());
        assert!(apply_event(&mut state, UiEvent::ChangeReviewed(changed)).is_empty());
        assert!(!state.server_plugins_loading);
        assert!(state.workflow_review.is_none());
        assert!(state.pending_wait_change.is_none());
        assert!(apply_event(&mut state, UiEvent::ChangeReviewed(preview.clone())).is_empty());
        assert!(state.workflow_review.is_none());
        let mut confirm = preview.request.clone();
        confirm.confirm = preview.confirm.clone();
        assert!(apply_action(&mut state, UserAction::ManageWorkflow(confirm)).is_empty());
    }

    #[test]
    fn waiting_question_and_risk_render_before_confirmation() {
        use crate::ui::tests::click_named;
        for (button, action, title, risk) in [
            (
                "Review answer 2",
                Change::Answer,
                "Confirm answer",
                "Further work may incur charges.",
            ),
            (
                "Review cancellation",
                Change::CancelWait,
                "Confirm cancellation",
                "Existing charges remain.",
            ),
        ] {
            let mut ui = Ui::headless().unwrap();
            let mut state = waiting_plan();
            let mut review = state.workflow_review.clone().unwrap();
            let wait_id = review.wait.as_ref().unwrap().id.clone();
            let actions = click_named(&mut ui, &mut state, button);
            let [UserAction::ManageWorkflow(request)] = actions.as_slice() else {
                panic!("expected a review action from {button}, got {actions:?}")
            };
            assert_eq!(request.operation, action);
            assert_eq!(request.values["wait"], wait_id);
            assert_eq!(
                request.values.get("choice").map(String::as_str),
                (action == Change::Answer).then_some("B")
            );
            assert!(request.confirm.is_none());
            assert_eq!(
                apply_action(&mut state, actions[0].clone()),
                [BackendCmd::ManageWorkflow(request.clone())]
            );
            review.request = request.clone();
            review.confirm = Some("a".repeat(64));
            apply_event(&mut state, UiEvent::ChangeReviewed(review));
            let input = Input::new((760., 520.), 1. / 60.);
            let idle = ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
            assert!(idle.is_empty());
            let nodes = ui.snapshot().unwrap().accessibility_nodes();
            let labels = nodes
                .iter()
                .filter_map(|n| n.name.as_deref())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                labels.contains("Which source?") && labels.contains(&wait_id),
                "{labels}"
            );
            assert!(labels.contains(risk) && labels.contains(title), "{labels}");
            assert!(labels.find(risk).unwrap() < labels.find(title).unwrap());
            if action == Change::Answer {
                assert!(labels.contains("Send \"B\""));
            }
            assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
            let mut expected = request.clone();
            expected.confirm = Some("a".repeat(64));
            assert_eq!(
                click_named(&mut ui, &mut state, title),
                [UserAction::ManageWorkflow(expected)]
            );
        }
    }

    #[test]
    fn retained_history_keeps_configuration_visible_before_confirmation() {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "test".into(),
            },
            workflow_review: Some(serde_json::from_value(serde_json::json!({
                "request": { "schedule": "audit", "operation": "edit" },
                "digest": "revision", "current": "Max runs 1", "proposed": "Max runs 3",
                "defaults": {}, "history": [], "notices": [], "applied": false, "confirm": "change",
                "retention": { "hot_limit": 10, "archive_limit": 10, "hot_count": 0, "archived_count": 0 },
                "runtime": {
                    "state": "paused", "attempts": 0,
                    "usage": { "tasks": 0, "requests": 0, "tokens": 0, "cost_nano_usd": 0,
                               "incomplete": false, "recent_tasks": [] }
                }
            })).unwrap()),
            ..AppState::default()
        };
        state.discover.step = DiscoverStep::Workflows;
        let input = Input::new((760., 520.), 1. / 60.);
        let mut ui = Ui::headless().unwrap();
        let actions = ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
        assert!(actions.is_empty());
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        let index = |label: &str| {
            nodes
                .iter()
                .position(|node| node.name.as_deref() == Some(label))
                .unwrap()
        };
        assert!(index("Max runs 1") < index("Max runs 3"));
        assert!(index("Max runs 3") < index("Confirm Edit · audit"));
        assert!(
            !nodes
                .iter()
                .any(|node| node.name.as_deref() == Some("Load full history"))
        );
        assert!(ui.stats().overflow.is_empty());
    }
}
