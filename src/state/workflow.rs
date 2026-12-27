//! Owner-only workflow reviews. Drafts belong to one wait and one pinned revision.
use super::{ActiveBackendKind, AppState, BackendCmd};
use nuo_protocol::{
    plugin::{
        bundle::BundleManifest,
        inputs::Values,
        management::{Change, ChangeReview, WorkflowChange},
        runtime::WorkflowState,
        setup::{SetupReview, WorkflowSetup},
    },
    workflow::{HumanWait, Timestamp},
};
use optics_app::ui::{TextBuf, patterns::ToastLevel};
use std::collections::BTreeMap;

fn setup_manifest<'a>(state: &'a AppState, request: &WorkflowSetup) -> Option<&'a BundleManifest> {
    if state.active_kind() != Some(ActiveBackendKind::LocalDaemon)
        || state.session.thread_id.as_ref() != Some(&request.session)
        || state.setup_digest.as_ref() != Some(&request.digest)
    {
        return None;
    }
    state
        .revisions
        .iter()
        .find(|r| r.digest == request.digest && r.manifest.setup_trigger().is_some())
        .map(|r| &r.manifest)
}

pub(crate) fn setup(
    state: &mut AppState,
    request: WorkflowSetup,
    now: Timestamp,
) -> Vec<BackendCmd> {
    if state.server_plugins_loading
        || state.pending_setup.is_some()
        || setup_manifest(state, &request).is_none()
    {
        return vec![];
    }
    if request.confirm.is_some()
        && !state.setup_review.as_ref().is_some_and(|review| {
            let mut expected = review.request.clone();
            expected.confirm.clone_from(&review.confirm);
            request == expected && review.can_apply_at(now)
        })
    {
        return vec![];
    }
    state.setup_review = None;
    state.pending_setup = Some(request.clone());
    state.server_plugins_loading = true;
    vec![BackendCmd::SetupWorkflow(request)]
}

pub(crate) fn setup_reviewed(
    state: &mut AppState,
    review: Box<SetupReview>,
    now: Timestamp,
) -> Vec<BackendCmd> {
    // An unsolicited preview or a late response to a lost apply must never
    // re-arm the confirmation control or consume a different operation.
    let Some(request) = state.pending_setup.take() else {
        return vec![];
    };
    state.server_plugins_loading = false;
    if !review.matches_reply_at(&request, now)
        || !setup_manifest(state, &request).is_some_and(|manifest| {
            manifest.setup_trigger() == Some(review.trigger.as_str())
                && review
                    .execution
                    .is_none_or(|e| e == manifest.orchestration.execution())
        })
    {
        state.toast(
            "Setup changed or expired. Preview the plan again.",
            ToastLevel::Warning,
        );
        return vec![];
    }
    if review.applied {
        state.setup_values.clear();
        state.setup_digest = None;
        state.toast(
            format!(
                "Created {}. Check readiness before running.",
                request.schedule
            ),
            ToastLevel::Success,
        );
        vec![BackendCmd::RefreshPlugins]
    } else {
        state.setup_review = Some(review);
        vec![]
    }
}

pub(crate) struct FormDraft {
    schedule: String,
    digest: String,
    wait: HumanWait,
    pub fields: BTreeMap<String, TextBuf>,
}

impl FormDraft {
    fn new(review: &ChangeReview, now: Timestamp) -> Option<Self> {
        let wait = review.wait.as_ref()?;
        if !wait.is_form() || !wait.is_open(now) || review.runtime.state != WorkflowState::Waiting {
            return None;
        }
        Some(Self {
            schedule: review.request.schedule.clone(),
            digest: review.digest.clone(),
            wait: wait.clone(),
            // Leave room beyond the 512-byte protocol ceiling. Oversized
            // input must fail validation instead of becoming a valid prefix.
            fields: wait
                .fields
                .iter()
                .map(|field| (field.key().into(), TextBuf::new(1024, "")))
                .collect(),
        })
    }

    pub fn belongs_to(&self, review: &ChangeReview) -> bool {
        self.schedule == review.request.schedule
            && self.digest == review.digest
            && review.wait.as_ref() == Some(&self.wait)
            && review.runtime.state == WorkflowState::Waiting
    }

    pub fn values(&self) -> Values {
        let mut values = Values::from([("wait".into(), self.wait.id.clone())]);
        values.extend(
            self.fields
                .iter()
                .map(|(key, value)| (format!("field.{key}"), value.as_str().to_string())),
        );
        values
    }
}

pub(crate) struct PendingWait {
    request: WorkflowChange,
    digest: String,
}

fn matches_display(
    state: &AppState,
    review: &ChangeReview,
    request: &WorkflowChange,
    now: Timestamp,
) -> bool {
    if review.applied
        || review.runtime.state != WorkflowState::Waiting
        || !review.matches_wait(request)
        || !review.wait.as_ref().is_some_and(|wait| wait.is_open(now))
    {
        return false;
    }
    if let Some(wait) = &review.wait
        && wait.is_form()
    {
        return state.workflow_form.as_ref().is_some_and(|draft| {
            draft.belongs_to(review)
                && (request.operation == Change::CancelWait || request.values == draft.values())
        });
    }
    true
}

pub(crate) fn manage(
    state: &mut AppState,
    request: WorkflowChange,
    now: Timestamp,
) -> Vec<BackendCmd> {
    if state.server_plugins_loading
        || state.pending_wait_change.is_some()
        || state.active_kind() != Some(ActiveBackendKind::LocalDaemon)
    {
        return vec![];
    }
    if request.confirm.is_some()
        && !state.workflow_review.as_ref().is_some_and(|review| {
            let mut expected = review.request.clone();
            expected.confirm.clone_from(&review.confirm);
            request == expected
        })
    {
        return vec![];
    }
    if request.operation.is_wait() {
        let Some(review) = state.workflow_review.as_ref() else {
            return vec![];
        };
        if !matches_display(state, review, &request, now)
            || (request.confirm.is_none() && review.request.operation != Change::View)
            || (request.confirm.is_some() && !review.matches_wait_reply_at(&review.request, now))
        {
            return vec![];
        }
        state.pending_wait_change = Some(PendingWait {
            request: request.clone(),
            digest: review.digest.clone(),
        });
    }
    // A confirmed request can take effect even if its receipt is lost.
    if request.confirm.is_some() {
        state.workflow_review = None;
        state.workflow_form = None;
    }
    state.server_plugins_loading = true;
    vec![BackendCmd::ManageWorkflow(request)]
}

pub(crate) fn reviewed(
    state: &mut AppState,
    review: Box<ChangeReview>,
    now: Timestamp,
) -> Vec<BackendCmd> {
    if state.active_kind() != Some(ActiveBackendKind::LocalDaemon) {
        return vec![];
    }
    if review.request.operation.is_wait() || state.pending_wait_change.is_some() {
        let Some(pending) = state.pending_wait_change.take() else {
            return vec![];
        };
        if review.digest != pending.digest
            || !review.matches_wait_reply_at(&pending.request, now)
            || (!review.applied
                && state.workflow_review.as_ref().is_none_or(|previous| {
                    previous.wait != review.wait
                        || !matches_display(state, previous, &pending.request, now)
                }))
        {
            state.server_plugins_loading = false;
            state.workflow_review = None;
            state.workflow_form = None;
            state.toast(
                "Question changed. Reopen the plan to check its status.",
                ToastLevel::Warning,
            );
            return vec![];
        }
    }
    state.server_plugins_loading = false;
    state.workflow_values.clear();
    state.workflow_review = None;
    state.workflow_history = None;
    state.workflow_export_verified_only = false;
    if review.applied {
        state.workflow_form = None;
        state.toast(
            format!(
                "{:?} applied to {}",
                review.request.operation, review.request.schedule
            ),
            ToastLevel::Success,
        );
        vec![BackendCmd::RefreshPlugins]
    } else {
        // Back to the same plan preserves edits. A new wait starts empty.
        if state
            .workflow_form
            .as_ref()
            .is_none_or(|draft| !draft.belongs_to(&review))
        {
            state.workflow_form = FormDraft::new(&review, now);
        }
        state.workflow_review = Some(review);
        vec![]
    }
}
