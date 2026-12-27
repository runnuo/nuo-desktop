//! MCP connections belong to the selected daemon session.
use super::dialog;
use crate::state::session_view::McpPanel;
use crate::state::{AppState, UserAction};
use crate::ui::{layout::text, theme};
use nuo_protocol::McpServerInfo;
use optics_app::ui::patterns::DialogSize;
use optics_app::ui::{Align, Frame, Input};

pub(super) fn modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let out = dialog(
        f,
        input,
        "mcp_modal",
        "MCP servers",
        DialogSize::new(520., 408.),
        state,
        |f, state| {
            let Some(panel) = &state.session.mcp_panel else {
                return;
            };
            let p = theme::palette(f);
            let busy = !state.is_idle() || state.session.activity.is_some();
            f.scroll_area("mcp_scroll").flex(1.).show(|f| {
                f.column().cross(Align::Stretch).gap(12.).show(|f| {
                    let message = match panel {
                        McpPanel::Loading => "Loading servers…".into(),
                        McpPanel::Reconnecting(name) => format!("Reconnecting {name}…"),
                        McpPanel::Unavailable => "Could not load server status. Try refreshing.".into(),
                        McpPanel::Ready(servers) => {
                            for server in servers {
                                server_row(f, server, busy, actions);
                                if server.connected && !server.tool_names.is_empty() {
                                    let prefix = format!("mcp__{}__", server.name);
                                    let names = server.tool_names.iter()
                                        .map(|name| name.strip_prefix(&prefix).unwrap_or(name))
                                        .collect::<Vec<_>>().join(" · ");
                                    f.text(&names).size(text::SMALL).color(p.muted).wrap(true).show();
                                }
                            }
                            if servers.is_empty() {
                                "No MCP servers in this thread.".into()
                            } else {
                                "Refresh checks the current connection. Reconnect starts a new connection and reloads tools.".into()
                            }
                        }
                    };
                    f.text(&message).size(text::UI).color(p.text).wrap(true).show();
                    f.text("Review user assets in the Nuo CLI under Alt+K → Workspace Trust. Reconnecting preserves trust decisions.")
                        .size(text::SMALL).color(p.muted).wrap(true).show();
                });
            });
            f.row().align(Align::End).show(|f| {
                if f.action("Refresh")
                    .icon(state.icons.refresh)
                    .disabled(busy || panel.pending())
                    .show()
                    .clicked
                {
                    actions.push(UserAction::McpServers { reconnect: None });
                }
            });
        },
    );
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::CloseTopOverlay);
    }
}

fn server_row(
    f: &mut Frame<'_>,
    server: &McpServerInfo,
    busy: bool,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let (status, color) = if server.disabled {
        ("Disabled", p.muted)
    } else if server.connected {
        ("Connected", p.success)
    } else if let Some(reason) = &server.failure {
        // Diagnostics can contain private URLs or command arguments. Only
        // display known categories and leave arbitrary server text out.
        match reason.as_str() {
            "connection timed out" => ("Timed out", p.danger),
            text if text.ends_with("is quarantined or changed. Review its trust settings.") => {
                ("Review trust", p.warning)
            }
            _ => ("Failed", p.danger),
        }
    } else {
        ("Connecting", p.warning)
    };
    f.push_id(&server.name);
    f.row()
        .items_center()
        .gap(8.)
        .padding(12.)
        .bg(p.bg_base)
        .corner_radii(12.)
        .show(|f| {
            f.column().flex(1.).gap(4.).cross(Align::Stretch).show(|f| {
                f.text(&server.name)
                    .size(text::UI)
                    .weight(590.)
                    .ellipsis()
                    .show();
                let count = server.tool_names.len();
                let noun = if count == 1 { "tool" } else { "tools" };
                f.text(&format!("{status} · {count} {noun}"))
                    .size(text::SMALL)
                    .color(color)
                    .wrap(true)
                    .show();
            });
            if !server.disabled
                && (server.connected || server.failure.is_some())
                && f.action("Reconnect").subtle().disabled(busy).show().clicked
            {
                actions.push(UserAction::McpServers {
                    reconnect: Some(server.name.clone()),
                });
            }
        });
    f.pop_id();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ActiveBackendKind, ConnectionState};
    use crate::ui::tests::click_named;
    use optics_app::ui::Ui;

    #[test]
    fn mcp_failure_rows_keep_private_diagnostics_out_of_the_ui() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::default();
        let mut servers = vec![];
        for (name, failure) in [
            ("pending", None),
            ("private", Some("private connection details")),
            ("slow", Some("connection timed out")),
            (
                "review",
                Some("MCP server 'review' is quarantined or changed. Review its trust settings."),
            ),
        ] {
            servers.push(McpServerInfo {
                name: name.into(),
                connected: false,
                disabled: false,
                failure: failure.map(str::to_string),
                tool_names: vec![],
            });
        }
        state.session.mcp_panel = Some(McpPanel::Ready(servers));
        let input = Input::new((760., 520.), 1. / 60.);
        ui.frame(&input, |f| {
            f.set_text_scale(1.5);
            state.icons.ensure(f);
            modal(&mut state, f, &input, &mut vec![]);
        });
        let names = ui
            .snapshot()
            .unwrap()
            .accessibility_nodes()
            .into_iter()
            .filter_map(|node| node.name)
            .collect::<Vec<_>>()
            .join("\n");
        for label in ["Connecting", "Failed", "Timed out", "Review trust"] {
            assert!(names.contains(label), "{label}");
        }
        assert!(!names.contains("private connection details"));
        assert_eq!(ui.stats().duplicate_count, 0);
        assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    }

    #[test]
    fn mcp_status_and_explicit_reconnect_render_headlessly() {
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::LocalDaemon,
                endpoint: "socket".into(),
            },
            ..Default::default()
        };
        state.session.thread_id = Some("test".into());
        state.session.mcp_panel = Some(McpPanel::Ready(vec![
            McpServerInfo {
                name: "tessera".into(),
                connected: true,
                disabled: false,
                failure: None,
                tool_names: vec!["capture".into(), "act".into()],
            },
            McpServerInfo {
                name: "disabled".into(),
                connected: false,
                disabled: true,
                failure: None,
                tool_names: vec![],
            },
        ]));
        let mut ui = Ui::headless().unwrap();
        assert_eq!(
            click_named(&mut ui, &mut state, "Reconnect"),
            [UserAction::McpServers {
                reconnect: Some("tessera".into())
            }]
        );
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        for label in [
            "MCP servers",
            "tessera",
            "Connected · 2 tools",
            "Disabled · 0 tools",
        ] {
            assert!(
                nodes.iter().any(|n| n.name.as_deref() == Some(label)),
                "{label}"
            );
        }
        assert_eq!(ui.stats().duplicate_count, 0);
        assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
    }
}
