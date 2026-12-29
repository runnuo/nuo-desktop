//! Workflow navigation and the inventory of installed plans and shared actions.
use super::{workflow_management, workflow_setup, workflow_view};
use crate::state::{
    ActiveBackendKind, AppState, UserAction,
    discover::{DiscoverAction as Action, DiscoverFilter as Filter},
};
use crate::ui::{
    extension::{card, detail, matches_extension, revision_heading},
    layout::{metric, text},
    marketplace::glyph,
    pages, theme, view_renderer,
};
use nuo_protocol::plugin::bundle::{Binding, Operation};
use optics_app::ui::{Frame, Insets, Style};

pub(in crate::ui) fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    width: f32,
) {
    let owner = match state.active_kind() {
        Some(ActiveBackendKind::LocalDaemon) => true,
        Some(ActiveBackendKind::Remote) => false,
        _ => {
            detail(
                f,
                "Choose Local plugins or connect to a server to use workflows.",
            );
            if f.action("Run mode").height(35.).show().clicked {
                actions.push(UserAction::ToggleConnectionPanel);
            }
            return;
        }
    };
    pages::search(state, f, actions, width / state.text_scale.max(1.) < 390.);
    f.scroll_area("plans").flex(1.).show(|f| {
        f.column()
            .items_stretch()
            .gap(14.)
            .padding(Insets::trbl(4., 6., 16., 0.))
            .show(|f| list(state, f, actions, owner, width - 6.));
    });
}

fn list(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    owner: bool,
    width: f32,
) {
    let p = theme::palette(f);
    if owner {
        workflow_management(f, state, width, actions);
    } else if !state.revisions.is_empty() {
        detail(f, "WebSocket only exposes shared workflow actions.");
    }
    if let Some(view) = &state.extension_result {
        view_renderer::render(
            f,
            "plugin-result",
            view,
            view_renderer::ViewContext {
                text_scale: state.text_scale,
                state: &state.session.ui_view_state,
                plugins: &state.desktop_plugins,
                stage: &state.view_stage,
            },
            width,
            actions,
        );
    }
    let query = state.discover.workflow_query.as_str().trim().to_lowercase();
    let mut found = false;
    for index in 0..state.revisions.len() {
        let revision = &state.revisions[index];
        let m = &revision.manifest;
        if !query.is_empty()
            && !matches_extension(
                &query,
                &m.id,
                &m.name,
                m.description.as_deref(),
                &m.metadata.keywords,
            )
            && !state.bindings.iter().any(|b| {
                b.revision.digest == revision.digest && b.schedule.to_lowercase().contains(&query)
            })
        {
            continue;
        }
        found = true;
        f.column()
            .items_stretch()
            .gap(12.)
            .padding(16.)
            .bg(p.layer1)
            .corner_radii(metric::RADIUS_LG)
            .show(|f| {
                let revision = &state.revisions[index];
                let m = &revision.manifest;
                f.push_id(&revision.digest);
                revision_heading(f, &m.name, &m.version, &revision.digest);
                if let Some(description) = &m.description {
                    detail(f, description);
                }
                card(f, |f| {
                    detail(f, &m.orchestration.execution().lines().join("\n"))
                });
                if owner && m.setup_trigger().is_some() {
                    workflow_setup(f, state, index, actions);
                }
                for binding in state
                    .bindings
                    .iter()
                    .filter(|b| b.revision.digest == state.revisions[index].digest)
                {
                    plan(f, binding, owner, state.server_plugins_loading, actions);
                }
                f.pop_id();
            });
    }
    if !found {
        let loading = state.server_plugins_loading;
        let message = if loading {
            "Loading workflows…"
        } else if !query.is_empty() {
            "No workflows match this search."
        } else if owner {
            "No workflows installed"
        } else {
            "The server has no shared workflow actions."
        };
        f.column()
            .items_center()
            .gap(14.)
            .padding_xy(0., 26.)
            .show(|f| {
                glyph(f, state.icons.branch, 28., p.icon_muted);
                f.text(message)
                    .size(text::H3)
                    .color(p.muted)
                    .wrap(true)
                    .show();
                if owner
                    && !loading
                    && query.is_empty()
                    && f.action("Browse workflows")
                        .icon(state.icons.extensions)
                        .height(35.)
                        .primary()
                        .show()
                        .clicked
                {
                    actions.push(UserAction::Discover(Action::Open(Filter::Workflows)));
                }
            });
    }
}

fn plan(
    f: &mut Frame<'_>,
    binding: &Binding,
    owner: bool,
    loading: bool,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.wrap().gap(6.).row_gap(4.).items_center().show(|f| {
        f.text(&binding.schedule)
            .size(text::UI)
            .weight(560.)
            .color(p.text)
            .wrap(true)
            .show();
        if owner
            && f.action("Manage")
                .id(&format!("manage-{}", binding.schedule))
                .subtle()
                .height(metric::ROW)
                .disabled(loading)
                .show()
                .clicked
        {
            f.scroll_to("plans", 0., 0.);
            actions.push(workflow_view(binding.schedule.clone()));
        }
        for action in binding.available() {
            let trigger = action.operation == Operation::Trigger;
            if trigger
                && binding
                    .runtime
                    .as_ref()
                    .is_some_and(|r| r.signal_pending == Some(true))
            {
                continue;
            }
            let label = if trigger {
                format!("New run · {}", action.title)
            } else {
                action.title.clone()
            };
            if f.action(&label)
                .id(&format!("extension-{}-{}", binding.schedule, action.id))
                .subtle()
                .style(Style::new().with_fg(p.accent))
                .height(metric::ROW)
                .disabled(loading)
                .show()
                .clicked
            {
                f.scroll_to("plans", 0., 0.);
                actions.push(UserAction::InvokeExtension(binding.invocation(
                    action,
                    trigger.then(|| uuid::Uuid::new_v4().to_string()),
                )));
            }
        }
    });
    if let Some(runtime) = &binding.runtime {
        let attention = runtime
            .readiness
            .as_ref()
            .is_some_and(|r| r.needs_attention());
        f.text(&runtime.summary())
            .size(text::SMALL)
            .color(if attention { p.warning } else { p.muted })
            .wrap(true)
            .show();
        for line in runtime.details() {
            detail(f, &line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ConnectionState, discover::DiscoverStep};
    use crate::ui::tests::click_named;
    use optics_app::ui::{Input, Ui};

    fn page(kind: ActiveBackendKind) -> AppState {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind,
                endpoint: "test".into(),
            },
            ..AppState::default()
        };
        state.discover.step = DiscoverStep::Workflows;
        state.discover.focus_search = true;
        state
    }

    fn add_plan(state: &mut AppState) {
        let binding: Binding = serde_json::from_value(serde_json::json!({
            "schedule":"daily", "can_trigger":false,
            "revision":{
                "digest":"revision",
                "manifest":{
                    "schema_version":1, "id":"audit", "name":"Audit", "version":"1.0.0",
                    "preset":true, "orchestration":{"abi":4, "agents":["explore"], "state_version":1},
                    "actions":[
                        {"id":"read","title":"Check status","operation":"status"},
                        {"id":"run","title":"Run","operation":"trigger"}
                    ]
                }
            }
        })).unwrap();
        state.revisions.push(binding.revision.clone());
        state.bindings.push(binding);
    }

    fn labels(ui: &mut Ui, state: &mut AppState, input: &Input) -> Vec<String> {
        let actions = ui.frame(input, |f| crate::ui::build(state, f, input));
        assert!(actions.is_empty());
        assert_eq!(ui.stats().duplicate_count, 0);
        assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
        let snapshot = ui.snapshot().unwrap();
        ui.activate(&snapshot).unwrap();
        snapshot
            .accessibility_nodes()
            .into_iter()
            .filter_map(|n| n.name)
            .collect()
    }

    #[test]
    fn workflow_page_exposes_only_current_backend_actions_at_minimum_size() {
        let input = Input::new((760., 520.), 1. / 60.);
        for kind in [ActiveBackendKind::LocalDaemon, ActiveBackendKind::Remote] {
            let owner = kind == ActiveBackendKind::LocalDaemon;
            let mut state = page(kind);
            let mut ui = Ui::headless().unwrap();
            state.text_scale = 1.5;
            let empty = labels(&mut ui, &mut state, &input);
            assert_eq!(empty.iter().any(|label| label == "Browse workflows"), owner);
            add_plan(&mut state);
            let labels = labels(&mut ui, &mut state, &input);
            let has = |name| labels.iter().any(|label| label == name);
            assert!(
                has("Audit") && has("Check status") && has("Refresh workflows"),
                "{labels:?}"
            );
            assert!(!has("Plugins") && !has("Install folder…") && !has("New run · Run"));
            assert_eq!(has("Set up workflow"), owner);
            assert_eq!(has("Manage"), owner);
            assert_eq!(has("View history"), owner);
            let text = labels.join("\n");
            assert!(text.contains("JSON up to 16 KiB"), "{text}");
            assert!(text.contains("Background runs return no choice"));
            if owner {
                assert!(text.find("JSON up to 16 KiB") < text.find("Set up workflow"));
            }
        }
    }

    #[test]
    fn workflow_page_routes_empty_state_refresh_history_and_back() {
        let mut ui = Ui::headless().unwrap();
        let mut state = page(ActiveBackendKind::LocalDaemon);
        assert_eq!(
            click_named(&mut ui, &mut state, "Browse workflows"),
            [UserAction::Discover(Action::Open(Filter::Workflows))]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Refresh workflows"),
            [UserAction::RefreshPlugins]
        );
        assert!(click_named(&mut ui, &mut state, "View history").is_empty());
        state.workflow_id.set(" atlas-review ");
        assert_eq!(
            click_named(&mut ui, &mut state, "View history"),
            [workflow_view("atlas-review".into())]
        );
        assert_eq!(
            click_named(&mut ui, &mut state, "Back to workspace"),
            [UserAction::Discover(Action::Close)]
        );
    }

    #[test]
    fn workflow_search_matches_schedule_and_preserves_the_draft() {
        let mut ui = Ui::headless().unwrap();
        let mut state = page(ActiveBackendKind::Remote);
        state.home_draft.set("Unsent draft");
        add_plan(&mut state);
        let input = || Input::new((1118., 740.), 1. / 60.);
        labels(&mut ui, &mut state, &input());
        let result = labels(&mut ui, &mut state, input().set_text("DAIL"));
        assert!(result.iter().any(|label| label == "Check status"));
        let result = labels(&mut ui, &mut state, input().set_text("X"));
        assert!(
            result
                .iter()
                .any(|label| label == "No workflows match this search.")
        );
        assert!(!result.iter().any(|label| label == "Check status"));
        assert!(click_named(&mut ui, &mut state, "Clear search").is_empty());
        assert!(state.discover.workflow_query.as_str().is_empty());
        let b = &state.bindings[0];
        let invoke = b.invocation(&b.revision.manifest.actions[0], None);
        assert_eq!(
            click_named(&mut ui, &mut state, "Check status"),
            [UserAction::InvokeExtension(invoke)]
        );
        assert_eq!(state.home_draft.as_str(), "Unsent draft");
    }
}
