//! A two-frame projection of live Tessera events. Never load a path supplied
//! by the tool, or infer input delivery from a model message or a later image.
use std::sync::Arc;

use nuo_protocol::{RoundEvent, ToolOutput, tool_output::MediaPart};
use serde::Deserialize;
use serde_json::Value;

const PREFIX: &str = "mcp__tessera__interaction_domain_";

pub(crate) fn operation(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)
}

pub(crate) fn label(name: &str) -> Option<&'static str> {
    Some(match operation(name)? {
        "ensure" => "Prepare Tessera workspace",
        "preview_transfer" => "Check the window group",
        "transfer_window" => "Transfer the window group",
        "capture" => "Capture screen",
        "act" => "Send input",
        "reset" => "Release control",
        _ => return None,
    })
}

// The raw capture contains a bearer token and local paths. It must not
// flow into transcript search, copy, export or the generic media renderer.
pub(crate) fn private(name: &str) -> bool {
    matches!(operation(name), Some("capture" | "act"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Before,
    After,
}

#[derive(Clone)]
pub(crate) struct Capture {
    pub png: Arc<str>,
    pub width: u32,
    pub height: u32,
    pub window: u64,
    domain: u64,
    lifetime: u64,
    action: u64,
    token: Option<String>,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl Capture {
    fn read(output: &ToolOutput) -> Option<Self> {
        let ToolOutput::Media {
            parts,
            structured: Some(data),
            failed: false,
        } = output
        else {
            return None;
        };
        let mut images = parts.iter().filter_map(|part| match part {
            MediaPart::Image { mime, data } if mime == "image/png" => Some(data),
            _ => None,
        });
        let png = images.next()?;
        let (width, height) = crate::ui::capture_texture::dimensions(png)?;
        // This agent operates on a reviewed, single-window group.
        let [window] = data["windows"].as_array()?.as_slice() else {
            return None;
        };
        if images.next().is_some() || data["width"] != width || data["height"] != height {
            return None;
        }
        let token = data["observation_token"].as_str()?;
        if !(1..=256).contains(&token.len()) {
            return None;
        }
        Some(Self {
            png: Arc::from(png.as_str()),
            width,
            height,
            window: window["id"].as_u64()?,
            domain: data["interaction_domain_id"].as_u64()?,
            lifetime: data["compositor_lifetime"].as_str()?.parse().ok()?,
            action: data["action_id"].as_u64()?,
            token: Some(token.to_owned()),
        })
    }

    fn follows(&self, old: &Self) -> bool {
        self.window == old.window
            && self.lifetime == old.lifetime
            && self.domain == old.domain
            && self.action > old.action
    }

    fn confirms(&self, data: &Value) -> bool {
        let r = &data["receipt"];
        data["disposition"] == "dispatched"
            && data["target_window_id"] == self.window
            && data["interaction_domain_id"] == self.domain
            && r["target_window"] == self.window
            && r["interaction_domain"] == self.domain
            && r["compositor_lifetime"]
                .as_str()
                .and_then(|s| s.parse().ok())
                == Some(self.lifetime)
            && r["action_id"] == self.action
            && r["actions_applied"] == 1
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SingleInput {
    target_window_id: u64,
    observation_token: String,
    coordinate_space: String,
    actions: [Click; 1],
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Click {
    #[serde(rename = "type")]
    kind: String,
    pub x: u32,
    pub y: u32,
    pub button: String,
}

impl Click {
    fn parse(capture: &Capture, args: &str) -> Option<Self> {
        if args.len() > 4096 {
            return None;
        }
        let input: SingleInput = serde_json::from_str(args).ok()?;
        let [click] = input.actions;
        (Some(&input.observation_token) == capture.token.as_ref()
            && input.target_window_id == capture.window
            && input.coordinate_space == "capture_pixel"
            && click.kind == "click"
            && matches!(
                click.button.as_str(),
                "left" | "right" | "middle" | "side" | "extra"
            )
            && click.x < capture.width
            && click.y < capture.height)
            .then_some(click)
    }

    pub fn label(&self) -> String {
        let button = match self.button.as_str() {
            "left" => "Left",
            "right" => "Right",
            "middle" => "Middle",
            "side" => "Side",
            _ => "Extra",
        };
        format!("{button} click at ({}, {})", self.x, self.y)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InputState {
    Captured,
    Proposed(String, Click),
    Sent(Click),
    Denied,
    Unconfirmed,
}

#[derive(Debug, Clone)]
pub(crate) struct ComputerUse {
    pub before: Capture,
    pub after: Option<Capture>,
    pub input: InputState,
    pub released: bool,
    pub detail: Option<Side>,
}

impl ComputerUse {
    pub fn review(&self, arguments: &str) -> Option<&Click> {
        let InputState::Proposed(_, click) = &self.input else {
            return None;
        };
        (Click::parse(&self.before, arguments).as_ref() == Some(click)).then_some(click)
    }

    pub fn marker(&self) -> Option<&Click> {
        match &self.input {
            InputState::Proposed(_, click) | InputState::Sent(click) => Some(click),
            _ => None,
        }
    }

    fn propose(&mut self, id: &str, arguments: &str) {
        if let Some(next) = self.after.take() {
            self.before = next;
        }
        self.detail = None;
        self.input = match Click::parse(&self.before, arguments) {
            Some(click) if !self.released => InputState::Proposed(id.to_owned(), click),
            _ => InputState::Unconfirmed,
        };
    }

    pub(super) fn finish(&mut self) {
        self.before.token = None;
        if let Some(after) = &mut self.after {
            after.token = None;
        }
        if matches!(self.input, InputState::Proposed(..)) {
            self.input = InputState::Unconfirmed;
        }
    }

    pub(super) fn observe(slot: &mut Option<Self>, event: &RoundEvent) {
        match event {
            RoundEvent::ToolResult {
                name, structured, ..
            } if operation(name) == Some("capture") => {
                let Some(capture) = Capture::read(structured) else {
                    *slot = None;
                    return;
                };
                if let Some(prior) = slot
                    && !prior.released
                    && prior.after.is_none()
                    && matches!(prior.input, InputState::Sent(_))
                    && capture.follows(&prior.before)
                {
                    prior.after = Some(capture);
                } else {
                    *slot = Some(Self {
                        before: capture,
                        after: None,
                        input: InputState::Captured,
                        released: false,
                        detail: None,
                    });
                }
            }
            RoundEvent::ToolCall {
                name,
                id,
                arguments,
            } if operation(name) == Some("act") => {
                if let Some(view) = slot {
                    view.propose(id, arguments);
                }
            }
            RoundEvent::PermissionRequest(req) if operation(&req.tool) == Some("act") => {
                if let Some(view) = slot
                    && (req.elevation || view.review(&req.arguments).is_none())
                {
                    view.detail = None;
                    view.finish();
                }
            }
            RoundEvent::ToolResult {
                id,
                name,
                structured,
                ..
            } => {
                let Some(view) = slot else { return };
                let data = structured.structured_value().unwrap_or(&Value::Null);
                match operation(name) {
                    Some("act") => {
                        view.before.token = None;
                        view.input = match &view.input {
                            _ if matches!(structured, ToolOutput::PermissionDenied { .. })
                                || data["disposition"] == "refused" =>
                            {
                                InputState::Denied
                            }
                            InputState::Proposed(call, click)
                                if call == id
                                    && !structured.is_error()
                                    && view.before.confirms(data) =>
                            {
                                InputState::Sent(click.clone())
                            }
                            _ => InputState::Unconfirmed,
                        };
                    }
                    Some("reset") => {
                        view.finish();
                        view.released = !structured.is_error() && data["status"] == "revoked";
                    }
                    Some("ensure" | "transfer_window") => *slot = None,
                    _ => {}
                }
            }
            RoundEvent::ToolCancelled { id, .. } => {
                if let Some(view) = slot
                    && matches!(&view.input, InputState::Proposed(call, _) if call == id)
                {
                    view.finish();
                }
            }
            RoundEvent::ToolCallsRetracted { ids } => {
                if let Some(view) = slot
                    && matches!(&view.input, InputState::Proposed(call, _) if ids.contains(call))
                {
                    view.input = InputState::Captured;
                }
            }
            RoundEvent::RoundInterrupted(_)
            | RoundEvent::Error(_)
            | RoundEvent::RoundCompleted(_) => {
                if let Some(view) = slot {
                    view.finish();
                }
            }
            RoundEvent::FollowUpStarted(_) => *slot = None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        AppState, UiEvent, UserAction,
        reducer::{apply_action, apply_event},
        session_view::transcript_markdown,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
    use nuo_protocol::{PermissionDecision, PermissionRequest};
    use serde_json::json;

    fn result(step: &str, data: Value) -> RoundEvent {
        let structured = if step == "capture" {
            let mut bytes = vec![];
            PngEncoder::new(&mut bytes)
                .write_image(&[0; 16 * 9 * 4], 16, 9, ExtendedColorType::Rgba8)
                .unwrap();
            ToolOutput::Media {
                parts: vec![MediaPart::image("image/png", STANDARD.encode(bytes))],
                structured: Some(data),
                failed: false,
            }
        } else {
            ToolOutput::Structured {
                content: String::new(),
                value: data,
                failed: false,
            }
        };
        RoundEvent::ToolResult {
            name: format!("{PREFIX}{step}"),
            id: step.into(),
            structured,
            output: "private token and path".into(),
            duration_ms: 1,
        }
    }

    fn capture(window: u64, action: u64) -> RoundEvent {
        result(
            "capture",
            json!({
                "windows":[{"id":window}], "interaction_domain_id":2, "compositor_lifetime":"22",
                "width":16, "height":9, "action_id":action, "observation_token":"private-token"
            }),
        )
    }

    fn arguments() -> Value {
        json!({"target_window_id":3,"observation_token":"private-token", "coordinate_space":"capture_pixel",
            "actions":[{"type":"click","button":"left","x":8,"y":4}]})
    }

    fn click() -> RoundEvent {
        RoundEvent::ToolCall {
            name: format!("{PREFIX}act"),
            id: "act".into(),
            arguments: arguments().to_string(),
        }
    }

    fn receipt(action: u64) -> Value {
        json!({
            "disposition":"dispatched", "interaction_domain_id":2, "target_window_id":3,
            "receipt":{"interaction_domain":2,"target_window":3,"compositor_lifetime":"22",
                "action_id":action,"actions_applied":1}
        })
    }

    fn reviewing() -> AppState {
        let mut state = AppState::default();
        state.session.thread_id = Some("current".into());
        let permission = RoundEvent::PermissionRequest(PermissionRequest {
            id: "p".into(),
            tool: format!("{PREFIX}act"),
            arguments: arguments().to_string(),
            label: String::new(),
            description: String::new(),
            origin: None,
            scope: "Tessera".into(),
            elevation: false,
            one_off: false,
            suggested_scope: None,
            hazard: Default::default(),
            submission: None,
            preview: None,
        });
        for event in [capture(3, 9), click(), permission] {
            state.session.apply_round_event("current", &event);
        }
        state
    }

    #[test]
    fn click_preview_requires_the_same_observation_and_exactly_one_bounded_click() {
        let state = reviewing();
        let view = state.session.computer.as_ref().unwrap();
        assert_eq!(view.review(&arguments().to_string()).unwrap().x, 8);
        for (field, value) in [
            ("coordinate_space", json!("window_local")),
            ("target_window_id", json!(99)),
            ("observation_token", json!("another")),
            ("extra", json!(true)),
            (
                "actions",
                json!([arguments()["actions"][0],{"type":"key_press","code":2}]),
            ),
        ] {
            let mut args = arguments();
            args[field] = value;
            assert!(view.review(&args.to_string()).is_none());
        }
        for x in [-1, 16, 17] {
            let mut args = arguments();
            args["actions"][0]["x"] = json!(x);
            assert!(Click::parse(&view.before, &args.to_string()).is_none());
        }
    }

    #[test]
    fn only_matching_dispatch_can_pair_and_only_revocation_can_release() {
        let mut slot = None;
        for data in [
            receipt(2),
            json!({"disposition":"uncertain"}),
            json!({"disposition":"refused"}),
        ] {
            for event in [capture(3, 9), click(), result("act", data)] {
                ComputerUse::observe(&mut slot, &event);
            }
            assert!(slot.as_ref().unwrap().marker().is_none());
            ComputerUse::observe(&mut slot, &capture(3, 10));
            assert!(slot.as_ref().unwrap().after.is_none());
        }
        for (window, action, pair) in [(4, 10, false), (3, 9, false), (3, 10, true)] {
            for event in [
                capture(3, 9),
                click(),
                result("act", receipt(9)),
                capture(window, action),
            ] {
                ComputerUse::observe(&mut slot, &event);
            }
            assert_eq!(slot.as_ref().unwrap().after.is_some(), pair);
        }
        ComputerUse::observe(
            &mut slot,
            &result("reset", json!({"status":"not_initialized"})),
        );
        assert!(!slot.as_ref().unwrap().released);
        ComputerUse::observe(&mut slot, &result("reset", json!({"status":"revoked"})));
        assert!(slot.as_ref().unwrap().released);
    }

    #[test]
    fn stale_permissions_and_transcript_exports_cannot_reuse_live_observations() {
        let mut state = reviewing();
        let answer = UserAction::ResolvePermission {
            thread_id: "current".into(),
            request_id: "p".into(),
            decision: PermissionDecision::Once,
        };
        apply_event(
            &mut state,
            UiEvent::PermissionsCleared {
                thread_id: "other".into(),
            },
        );
        assert!(state.session.pending_permission.is_some());
        apply_event(
            &mut state,
            UiEvent::PermissionsCleared {
                thread_id: "current".into(),
            },
        );
        assert!(apply_action(&mut state, answer).is_empty());
        assert!(state.session.computer.as_ref().unwrap().marker().is_none());
        state
            .session
            .apply_round_event("current", &RoundEvent::Error("stopped".into()));
        let text = transcript_markdown("Test", &state.session);
        assert!(text.contains("interaction_domain_capture"));
        assert!(!text.contains("private") && !text.contains("iVBOR"));
        assert!(!format!("{:?}", state.session).contains("private-token"));
        apply_action(&mut state, UserAction::DismissCaptures);
        assert!(state.session.computer.is_none());
    }

    #[test]
    fn review_keeps_decisions_visible_at_minimum_window_size() {
        use optics_app::ui::{Input, Ui};
        let mut state = reviewing();
        let mut ui = Ui::headless().unwrap();
        for scale in [1., 1.5] {
            state.text_scale = scale;
            let input = Input::new((760., 520.), 1. / 60.);
            ui.frame(&input, |f| crate::ui::build(&mut state, f, &input));
            let snap = ui.snapshot().unwrap();
            let nodes = snap.accessibility_nodes();
            for label in [
                "Allow once",
                "Deny",
                "Stop turn",
                "Enlarge",
                "Left click at (8, 4)",
            ] {
                let rect = nodes
                    .iter()
                    .find(|n| n.name.as_deref() == Some(label))
                    .unwrap()
                    .bounds;
                assert!(
                    rect.x >= 0.
                        && rect.y >= 0.
                        && rect.x + rect.w <= 760.
                        && rect.y + rect.h <= 520.,
                    "{label} {scale} {rect:?}"
                );
            }
            for label in ["Allow always", "Allow session", "private-token"] {
                assert!(
                    !nodes
                        .iter()
                        .any(|n| n.name.as_deref().is_some_and(|s| s.contains(label)))
                );
            }
            assert_eq!(ui.stats().duplicate_count, 0);
            assert!(
                ui.stats().overflow.is_empty(),
                "{scale} {:?}",
                ui.stats().overflow
            );
            ui.activate(&snap).unwrap();
        }
    }
}
