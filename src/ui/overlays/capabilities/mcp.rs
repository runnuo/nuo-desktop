use super::*;
use nuo_protocol::{McpConnectionFailure as Failure, McpServerInfo, McpServerState as State};

pub(super) fn show(f: &mut Frame<'_>, view: &View<'_>, actions: &mut Vec<UserAction>) {
    let servers = &view.panel.servers;
    if let Some(name) = &view.panel.selected {
        if let Some(server) = servers.iter().find(|s| s.name == *name) {
            detail(f, view, actions, server);
        } else {
            hint(f, "This server is no longer configured.");
        }
        return;
    }
    let mut any = false;
    for server in servers.iter().filter(|s| {
        view.matches(&s.name)
            || s.tool_names.iter().any(|name| view.matches(name))
            || view
                .panel
                .server_tools(s)
                .any(|t| view.matches(&t.description))
    }) {
        any = true;
        card(f, &server.name, |f| {
            f.row().items_center().gap(8.).show(|f| {
                f.column().flex(1.).items_stretch().gap(4.).show(|f| {
                    heading(f, server);
                });
                details(f, actions, &server.name);
                reconnect(f, view, actions, server);
            });
        });
    }
    if !any {
        view.empty(
            f,
            servers.is_empty(),
            "No MCP servers are configured for this thread.",
        );
    }
}

fn heading(f: &mut Frame<'_>, server: &McpServerInfo) {
    let p = theme::palette(f);
    let (status, color) = match server.state {
        State::Disabled => ("Disabled", p.muted),
        State::Connected => ("Connected", p.success),
        State::Connecting => ("Connecting", p.warning),
        State::Failed(Failure::TrustRequired) => ("Review trust", p.warning),
        State::Failed(Failure::Timeout) => ("Timed out", p.danger),
        State::Failed(Failure::Unavailable) => ("Failed", p.danger),
    };
    title(f, &server.name);
    let count = server.tool_names.len();
    let noun = if count == 1 { "tool" } else { "tools" };
    f.text(&format!("{status} · {count} {noun}"))
        .size(text::SMALL)
        .color(color)
        .wrap(true)
        .show();
}

fn reconnect(
    f: &mut Frame<'_>,
    view: &View<'_>,
    actions: &mut Vec<UserAction>,
    server: &McpServerInfo,
) {
    if !view.panel.read_only
        && matches!(server.state, State::Connected | State::Failed(_))
        && f.action("Reconnect")
            .subtle()
            .disabled(view.busy)
            .show()
            .clicked
    {
        actions.push(UserAction::Capability(Action::Reconnect(
            server.name.clone(),
        )));
    }
}

fn detail(
    f: &mut Frame<'_>,
    view: &View<'_>,
    actions: &mut Vec<UserAction>,
    server: &McpServerInfo,
) {
    heading(f, server);
    if !view.panel.read_only {
        f.wrap().items_center().gap(8.).row_gap(6.).show(|f| {
            if f.action(if server.state == State::Disabled {
                "Enable server"
            } else {
                "Disable server"
            })
            .disabled(view.busy)
            .show()
            .clicked
            {
                actions.push(UserAction::Capability(Action::ToggleServer {
                    name: server.name.clone(),
                    enabled: server.state == State::Disabled,
                }));
            }
            reconnect(f, view, actions, server);
        });
    }
    if server.state == State::Failed(Failure::TrustRequired) {
        hint(
            f,
            "Review MCP access in the Nuo CLI under Alt+K → Workspace Trust. Reconnecting preserves trust decisions.",
        );
    } else if !view.panel.read_only && server.state != State::Disabled {
        hint(
            f,
            "Refresh checks status. Reconnect starts a new connection and reloads tools.",
        );
    }
    if server.state != State::Connected {
        return;
    }
    let mut any = false;
    for tool in view.panel.server_tools(server).filter(|t| {
        view.matches(&server.name) || view.matches(&t.name) || view.matches(&t.description)
    }) {
        any = true;
        card(f, &tool.name, |f| {
            f.row().items_center().gap(8.).show(|f| {
                f.column().flex(1.).items_stretch().gap(4.).show(|f| {
                    title(f, &tool.name);
                    let mut info = if tool.enabled { "Enabled" } else { "Disabled" }.to_owned();
                    if let Some(risk) = &tool.risk {
                        info.push_str(" · ");
                        info.push_str(&risk.replace('_', " "));
                    }
                    if tool.requires_user {
                        info.push_str(" · Requires user input");
                    }
                    if tool.requires_vision {
                        info.push_str(" · Requires vision");
                    }
                    hint(f, &info);
                });
                if !view.panel.read_only
                    && f.action(if tool.enabled {
                        "Disable tool"
                    } else {
                        "Enable tool"
                    })
                    .disabled(view.busy)
                    .subtle()
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Capability(Action::ToggleTool {
                        name: tool.name.clone(),
                        enabled: !tool.enabled,
                    }));
                }
            });
            if !tool.description.is_empty() {
                hint(f, &tool.description);
            }
        });
    }
    if !any {
        view.empty(
            f,
            server.tool_names.is_empty(),
            "No tools from this server are available in this thread.",
        );
    }
}
