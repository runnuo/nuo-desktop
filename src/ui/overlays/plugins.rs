//! Local rendering preferences and server package inventory.
//! Desktop manifests and daemon packages have distinct loaders and install paths.
use super::{dialog, field_style};
use crate::platform::plugins::{DesktopPluginChange, EXTENSION_HOST};
use crate::state::discover::DiscoverAction;
use crate::state::{ActiveBackendKind, AppState, PluginSummary, PluginTab, UserAction};
use crate::ui::extension::{card, detail, heading, matches_extension, revision_heading, section};
use crate::ui::layout::{metric, text};
use crate::ui::{flex_spacer, theme};
use nuo_protocol::{PluginAdmission, PluginKind};
use optics_app::ui::patterns::DialogSize;
use optics_app::ui::{Color, FontFamily, Frame, Input, Style};
use optics_app::window::{FileDialog, FileFilter};

enum InstallKind {
    Display,
    Renderer,
    Server,
}

fn choose_install_source(state: &mut AppState, actions: &mut Vec<UserAction>, kind: InstallKind) {
    let dialog = FileDialog::new();
    let picker = match kind {
        InstallKind::Display => dialog
            .title("Install display plugin")
            .filter(FileFilter::pattern("*.json")),
        InstallKind::Renderer => dialog
            .title("Install desktop renderer")
            .filter(FileFilter::pattern("*.json")),
        InstallKind::Server => dialog
            .title("Select server plugin directory")
            .directory_only(true),
    };
    if let Some(source) = crate::ui::dialogs::local_path(picker.pick_path(), &mut state.toasts) {
        actions.push(match kind {
            InstallKind::Display => {
                UserAction::UpdateDesktopPlugins(DesktopPluginChange::InstallDisplay(source))
            }
            InstallKind::Renderer => {
                UserAction::UpdateDesktopPlugins(DesktopPluginChange::InstallRenderer(source))
            }
            InstallKind::Server => UserAction::InstallPlugin { source },
        });
    }
}

fn desktop(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let icons = state.icons;
    let busy = state.desktop_plugins_loading;
    let installed = state.desktop_plugins.active.len() + state.desktop_plugins.disabled.len();
    if let Some(error) = &state.desktop_plugin_error {
        f.text(error)
            .size(text::SMALL)
            .color(p.danger)
            .wrap(true)
            .show();
    }
    section(f, |f| {
        f.row().items_center().gap(8.).show(|f| {
            heading(f, &format!("Desktop plugins ({installed})"));
            if f.action("Install display…")
                .id("install_display")
                .icon(icons.plus)
                .subtle()
                .style(Style::new().with_fg(p.accent))
                .height(32.)
                .disabled(busy)
                .show()
                .clicked
            {
                choose_install_source(state, actions, InstallKind::Display);
            }
        });
        let local = &state.desktop_plugins;
        card(f, |f| {
            if local.active.is_empty() {
                detail(
                    f,
                    "Using built-in layouts. Choose a JSON file to install a display plugin.",
                );
            }
            for (entries, status, color) in [
                (&local.active, "Active", p.success),
                (&local.disabled, "Disabled", p.muted),
            ] {
                for id in entries {
                    f.row().items_center().gap(8.).show(|f| {
                        f.push_style(Style::new().with_fg(p.icon_muted));
                        f.icon(icons.layers, 16.);
                        f.pop_style();
                        f.text(id)
                            .size(text::UI)
                            .weight(560.)
                            .color(p.text)
                            .flex(1.)
                            .ellipsis()
                            .show();
                        f.text(status).size(text::SMALL).color(color).show();
                    });
                }
            }
            f.row().gap(12.).padding_xy(0., 4.).show(|f| {
                for (title, value) in [
                    ("Result tabs", format!("{:?}", local.tabs())),
                    ("Diff", format!("{:?}", local.diff())),
                    ("List actions", format!("{:?}", local.list_intent())),
                ] {
                    f.column().flex(1.).gap(3.).show(|f| {
                        f.text(title)
                            .size(text::SMALL)
                            .color(p.faint)
                            .ellipsis()
                            .show();
                        f.text(&value)
                            .size(text::UI)
                            .weight(550.)
                            .color(p.text)
                            .ellipsis()
                            .show();
                    });
                }
            });
        });
        for message in &local.diagnostics {
            f.text(message)
                .size(text::SMALL)
                .color(p.danger)
                .wrap(true)
                .show();
        }
        let dir = crate::platform::paths::get().config_dir.join("plugins");
        let path = dir.to_string_lossy();
        f.row().items_center().gap(6.).show(|f| {
            if f.icon_action("copy_plugins_path", icons.copy)
                .style(Style::new().with_fg(p.muted))
                .size(26., 26.)
                .tooltip("Copy display plugin folder")
                .show()
                .clicked
            {
                actions.push(UserAction::CopyText(path.to_string()));
            }
            f.text(&path)
                .family(FontFamily::Mono)
                .size(text::SMALL)
                .color(p.muted)
                .flex(1.)
                .ellipsis()
                .show();
            if f.action(if busy {
                "Reloading…"
            } else {
                "Reload desktop"
            })
            .id("reload_desktop_plugins")
            .icon(icons.refresh)
            .subtle()
            .height(30.)
            .disabled(busy)
            .show()
            .clicked
            {
                actions.push(UserAction::UpdateDesktopPlugins(
                    DesktopPluginChange::Reload,
                ));
            }
        });
    });
    section(f, |f| {
        f.row().items_center().gap(8.).show(|f| {
            heading(f, "Tool renderers");
            if f.action("Install renderer…")
                .id("install_renderer")
                .icon(icons.plus)
                .subtle()
                .style(Style::new().with_fg(p.accent))
                .height(32.)
                .disabled(busy)
                .show()
                .clicked
            {
                choose_install_source(state, actions, InstallKind::Renderer);
            }
        });
        let registry = &state.desktop_plugins.extensions;
        let rows = registry.describe(
            EXTENSION_HOST,
            state
                .session
                .tool_display
                .values()
                .filter_map(|s| s.ui.as_ref()),
        );
        if rows.is_empty() {
            detail(
                f,
                "No renderers installed. Choose a JSON manifest to display links as cards.",
            );
            return;
        }
        detail(
            f,
            "Install recommended renderers manually from a JSON manifest.",
        );
        for row in rows {
            let color = if registry.diagnostics.contains(&row) {
                p.danger
            } else {
                p.text
            };
            f.text(&row)
                .size(text::SMALL)
                .color(color)
                .wrap(true)
                .show();
        }
    });
}

pub(super) fn settings(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    desktop(state, f, actions);
    if state.active_kind() != Some(ActiveBackendKind::LocalDaemon) {
        unavailable(state, f, actions);
        return;
    }
    f.row().items_center().gap(8.).show(|f| {
        heading(
            f,
            &format!("Server plugins ({})", state.server_plugins.len()),
        );
        if f.action("Manage…")
            .id("settings_manage_plugins")
            .icon(state.icons.right)
            .subtle()
            .height(metric::ROW)
            .show()
            .clicked
        {
            actions.push(UserAction::OpenPluginTab(PluginTab::Server));
        }
    });
    plugin_rows(state, "", f, actions);
}

pub(super) fn modal(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let out = dialog(
        f,
        input,
        "plugins_modal",
        "Plugins",
        DialogSize::new(760., 540.),
        state,
        |f, state| {
            let p = theme::palette(f);
            let tab = state.plugin_tab;
            let kind = state.active_kind();
            let can_manage_server = kind == Some(ActiveBackendKind::LocalDaemon);
            f.row().items_center().gap(4.).show(|f| {
                for (item, icon, label) in [
                    (PluginTab::Desktop, icons.layers, "Desktop"),
                    (PluginTab::Server, icons.plug, "Server"),
                ] {
                    let selected = item == tab;
                    let style = Style::new()
                        .with_padding(12.)
                        .with_corner_radius(9.)
                        .with_fg(if selected { p.text } else { p.muted })
                        .with_bg(if selected {
                            p.layer2
                        } else {
                            Color::TRANSPARENT
                        })
                        .with_bg_hover(if selected { p.layer2 } else { p.hover })
                        .with_bg_pressed(if selected { p.layer2 } else { p.pressed });
                    if f.action(label)
                        .icon(icon)
                        .style(style)
                        .active(selected)
                        .height(34.)
                        .show()
                        .clicked
                        && !selected
                    {
                        actions.push(UserAction::OpenPluginTab(item));
                    }
                }
                flex_spacer(f);
                let connection = match kind {
                    Some(ActiveBackendKind::LocalDaemon) if state.managed => "Local plugins",
                    Some(active) => active.label(),
                    None => "Offline",
                };
                f.text(connection).size(text::SMALL).color(p.muted).show();
                f.spacer(6.);
                if f.action("Browse marketplace")
                    .icon(icons.extensions)
                    .primary()
                    .height(34.)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Discover(DiscoverAction::Resume));
                }
            });
            let id = match tab {
                PluginTab::Desktop => "desktop_plugins_scroll",
                PluginTab::Server => "plugins_scroll",
            };
            if tab == PluginTab::Server && can_manage_server {
                toolbar(state, f, actions);
            }
            f.scroll_area(id).flex(1.).show(|f| {
                f.column()
                    .items_stretch()
                    .gap(14.)
                    .padding_xy(2., 6.)
                    .show(|f| match tab {
                        PluginTab::Desktop => desktop(state, f, actions),
                        PluginTab::Server if can_manage_server => {
                            let query = state.plugin_search_buf.as_str().trim().to_lowercase();
                            server(state, &query, f, actions);
                        }
                        PluginTab::Server => unavailable(state, f, actions),
                    });
            });
        },
    );
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::TogglePluginsDrawer);
    }
}

fn workflows_link(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    if f.action("View workflows")
        .icon(state.icons.branch)
        .height(30.)
        .show()
        .clicked
    {
        actions.push(UserAction::Discover(DiscoverAction::Workflows));
    }
}

fn unavailable(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let icons = state.icons;
    card(f, |f| {
        let websocket = state.active_kind() == Some(ActiveBackendKind::Remote);
        f.row().items_center().show(|f| {
            heading(
                f,
                if websocket {
                    "Server management requires Socket"
                } else {
                    "Connect to a server"
                },
            );
        });
        detail(
            f,
            if websocket {
                "WebSocket only exposes shared workflow actions. Connect through Socket to install packages and manage approvals."
            } else {
                "In Client mode, use Socket to manage plugins and workflows or WebSocket to run shared actions."
            },
        );
        f.wrap().items_center().gap(8.).row_gap(8.).show(|f| {
            if websocket {
                workflows_link(state, f, actions);
            }
            if f.action("Run mode and servers")
                .icon(icons.plug)
                .height(30.)
                .show()
                .clicked
            {
                actions.push(UserAction::ToggleConnectionPanel);
            }
        });
    });
}

fn toolbar(state: &mut AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let icons = state.icons;
    let busy = state.server_plugins_loading;
    f.row().items_center().gap(8.).show(|f| {
        f.field("plugin_search", &mut state.plugin_search_buf)
            .leading(icons.search, 15.)
            .placeholder("Search packages, tools and agents…")
            .height(34.)
            .style(field_style(&p))
            .flex(1.)
            .show();
        if f.action(if busy { "Loading…" } else { "Refresh" })
            .id("plugins_refresh_actions")
            .subtle()
            .icon(icons.refresh)
            .height(30.)
            .disabled(busy)
            .show()
            .clicked
        {
            actions.push(UserAction::RefreshPlugins);
        }
        if f.action("Install folder…")
            .id("plugins_install")
            .style(Style::new().with_fg(p.accent))
            .subtle()
            .icon(icons.folder)
            .height(30.)
            .disabled(busy)
            .show()
            .clicked
        {
            choose_install_source(state, actions, InstallKind::Server);
        }
    });
    f.row().items_center().gap(4.).show(|f| {
        for (label, kind) in [
            ("Reload providers", PluginKind::Provider),
            ("Reload tools", PluginKind::Tool),
            ("Reload agents", PluginKind::Agent),
        ] {
            if f.action(label)
                .subtle()
                .height(metric::ROW)
                .disabled(busy)
                .show()
                .clicked
            {
                actions.push(UserAction::ReloadPlugins(kind));
            }
        }
    });
}

fn admission_label(admission: PluginAdmission) -> &'static str {
    match admission {
        PluginAdmission::Trusted => "Trusted",
        PluginAdmission::NotRequired => "No approval required",
        PluginAdmission::Pending => "Pending approval",
        PluginAdmission::DigestChanged => "Package changed",
        PluginAdmission::Expired => "Approval expired",
        PluginAdmission::Revoked => "Approval revoked",
        PluginAdmission::Invalid => "Invalid package",
    }
}

fn plugin_rows(state: &AppState, query: &str, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let plugins = &state.server_plugins;
    let filtered: Vec<&PluginSummary> = plugins
        .iter()
        .filter(|p| {
            matches_extension(query, &p.id, &p.name, p.description.as_deref(), &p.keywords)
                || p.runtime.to_lowercase().contains(query)
                || p.kind.heading().to_lowercase().contains(query)
                || p.admission.as_str().contains(query)
                || admission_label(p.admission).to_lowercase().contains(query)
        })
        .collect();
    if filtered.is_empty() {
        let message = if state.server_plugins_loading {
            "Loading server plugins…"
        } else if plugins.is_empty() {
            "No server plugins installed. Browse the marketplace or choose a package folder."
        } else {
            "No plugins match this search."
        };
        f.text(message)
            .size(text::SMALL)
            .color(p.muted)
            .wrap(true)
            .show();
        return;
    }
    for plugin in filtered {
        f.push_id(&format!("{}-{}", plugin.kind.heading(), plugin.id));
        card(f, |f| {
            f.row().items_center().gap(6.0).show(|f| {
                f.text(&plugin.name)
                    .size(text::H3)
                    .weight(590.0)
                    .color(p.text)
                    .ellipsis()
                    .flex(1.0)
                    .show();
                let tone = match plugin.admission {
                    PluginAdmission::Trusted => p.success,
                    PluginAdmission::NotRequired => p.faint,
                    PluginAdmission::Pending
                    | PluginAdmission::Expired
                    | PluginAdmission::DigestChanged => p.warning,
                    PluginAdmission::Revoked | PluginAdmission::Invalid => p.danger,
                };
                f.text(admission_label(plugin.admission))
                    .size(text::SMALL)
                    .color(tone)
                    .show();
            });
            if let Some(description) = &plugin.description {
                f.text(description)
                    .size(text::SMALL)
                    .color(p.muted)
                    .wrap(true)
                    .show();
            }
            let mut info = format!("{:?} · {} · {}", plugin.kind, plugin.id, plugin.runtime);
            if let Some(version) = &plugin.version {
                info.push_str(&format!(" · {version}"));
            }
            f.text(&info)
                .size(text::MICRO)
                .color(p.faint)
                .wrap(true)
                .show();
            f.row().gap(4.0).show(|f| {
                if matches!(
                    plugin.admission,
                    PluginAdmission::Pending
                        | PluginAdmission::DigestChanged
                        | PluginAdmission::Revoked
                        | PluginAdmission::Expired
                ) && f
                    .action("Approve")
                    .id("plugin_approve")
                    .primary()
                    .height(metric::ROW)
                    .disabled(state.server_plugins_loading)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::ApprovePlugin {
                        kind: plugin.kind,
                        id: plugin.id.clone(),
                    });
                }
                if plugin.admission == PluginAdmission::Trusted
                    && f.action("Revoke")
                        .id("plugin_revoke")
                        .subtle()
                        .height(metric::ROW)
                        .disabled(state.server_plugins_loading)
                        .show()
                        .clicked
                {
                    actions.push(UserAction::RevokePlugin {
                        kind: plugin.kind,
                        id: plugin.id.clone(),
                    });
                }
                if f.action("Uninstall")
                    .id("plugin_uninstall")
                    .subtle()
                    .style(Style::new().with_fg(p.danger))
                    .height(metric::ROW)
                    .disabled(state.server_plugins_loading)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::UninstallPlugin {
                        kind: plugin.kind,
                        id: plugin.id.clone(),
                    });
                }
            });
        });
        f.pop_id();
    }
}

fn server(state: &AppState, query: &str, f: &mut Frame<'_>, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let plugins = &state.server_plugins;
    let mut show_staged_heading = true;
    for revision in &state.distributions {
        let m = &revision.metadata;
        let contract = &revision.contract;
        if !matches_extension(
            query,
            &m.id,
            &m.name,
            Some(&m.description),
            &m.details.keywords,
        ) && !contract.provides.groups().into_iter().any(|(group, ids)| {
            !ids.is_empty() && (group.contains(query) || ids.iter().any(|id| id.contains(query)))
        }) {
            continue;
        }
        if show_staged_heading {
            f.row().items_center().show(|f| {
                heading(
                    f,
                    &format!("Staged packages ({})", state.distributions.len()),
                );
            });
            show_staged_heading = false;
        }
        card(f, |f| {
            revision_heading(f, &m.name, &m.version, &revision.digest);
            if !m.description.is_empty() {
                detail(f, &m.description);
            }
            for (label, ids) in [
                ("Requires tools", &contract.dependencies.tools),
                ("Requires agents", &contract.dependencies.agents),
            ] {
                if !ids.is_empty() {
                    f.text(&format!("{label} · {}", ids.join(", ")))
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
            }
            for (group, ids) in contract.provides.groups() {
                for id in ids {
                    let key = format!("{group}/{id}");
                    if let Some(request) = contract.permissions.get(&key) {
                        f.text(&format!("{key} · {request}"))
                            .size(text::SMALL)
                            .color(p.muted)
                            .wrap(true)
                            .show();
                    }
                    for request in contract.delegation_details(&key) {
                        detail(f, &request);
                    }
                    let owner = nuo_protocol::extension_contract::MemberOrigin {
                        extension: m.id.clone(),
                        revision: revision.digest.clone(),
                        member: id.clone(),
                    };
                    let runtime = owner.runtime_id();
                    let active = if group == "workflows" {
                        state
                            .revisions
                            .iter()
                            .any(|r| r.manifest.origin.as_ref() == Some(&owner))
                    } else {
                        plugins.iter().any(|p| {
                            p.id == runtime && p.kind.heading().eq_ignore_ascii_case(group)
                        })
                    };
                    if active {
                        f.text(&format!("Installed · {key}"))
                            .size(text::SMALL)
                            .color(p.muted)
                            .show();
                        continue;
                    }
                    if f.action(&format!("Activate {key}"))
                        .id(&format!("activate-{}-{key}", revision.digest))
                        .subtle()
                        .style(Style::new().with_fg(p.accent))
                        .height(metric::ROW)
                        .disabled(state.server_plugins_loading)
                        .show()
                        .clicked
                    {
                        actions.push(UserAction::ActivateMember {
                            digest: revision.digest.clone(),
                            group: group.to_owned(),
                            id: id.clone(),
                        });
                    }
                }
            }
            if f.action("Remove staged copy (keep installed members)")
                .id(&format!("remove-{}", revision.digest))
                .subtle()
                .height(metric::ROW)
                .disabled(state.server_plugins_loading)
                .show()
                .clicked
            {
                actions.push(UserAction::RemoveDistribution(revision.digest.clone()));
            }
        });
    }
    f.row().items_center().gap(8.).show(|f| {
        heading(f, &format!("Server plugins ({})", plugins.len()));
        if !state.revisions.is_empty() {
            workflows_link(state, f, actions);
        }
    });
    plugin_rows(state, query, f, actions);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ConnectionState, reducer};
    use optics_app::ui::Ui;

    #[test]
    fn websocket_server_tab_links_to_the_workflows_page() {
        use crate::ui::tests::click_named;
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState {
            connection: ConnectionState::Ready {
                kind: ActiveBackendKind::Remote,
                endpoint: "test".into(),
            },
            ..AppState::default()
        };
        reducer::apply_action(&mut state, UserAction::OpenPluginTab(PluginTab::Server));
        let actions = click_named(&mut ui, &mut state, "View workflows");
        assert_eq!(actions, [UserAction::Discover(DiscoverAction::Workflows)]);
        for action in actions {
            reducer::apply_action(&mut state, action);
        }
        assert_eq!(
            state.discover.step,
            crate::state::discover::DiscoverStep::Workflows
        );
        assert!(!state.show_plugins_drawer);
        assert!(!state.modal_open());
    }

    #[test]
    fn plugin_tabs_expose_only_current_backend_actions_at_minimum_size() {
        let mut ui = Ui::headless().unwrap();
        let mut state = AppState::default();
        let input = Input::new((760., 520.), 1. / 60.);
        for kind in [
            ActiveBackendKind::Local,
            ActiveBackendKind::LocalDaemon,
            ActiveBackendKind::Remote,
        ] {
            state.connection = ConnectionState::Ready {
                kind,
                endpoint: "test".into(),
            };
            for tab in [PluginTab::Desktop, PluginTab::Server] {
                reducer::apply_action(&mut state, UserAction::OpenPluginTab(tab));
                let actions = ui.frame(&input, |f| {
                    f.set_text_scale(1.5);
                    theme::apply(f, state.theme_mode, true, state.accent);
                    state.icons.ensure(f);
                    let mut actions = vec![];
                    modal(&mut state, f, &input, &mut actions);
                    actions
                });
                assert!(actions.is_empty());
                let nodes = ui.snapshot().unwrap().accessibility_nodes();
                let has = |name| nodes.iter().any(|node| node.name.as_deref() == Some(name));
                assert!(has(kind.label()));
                assert_eq!(
                    has("View workflows"),
                    tab == PluginTab::Server && kind == ActiveBackendKind::Remote
                );
                assert_eq!(has("Install display…"), tab == PluginTab::Desktop);
                assert_eq!(has("Install renderer…"), tab == PluginTab::Desktop);
                assert_eq!(has("Reload desktop"), tab == PluginTab::Desktop);
                assert_eq!(
                    has("Install folder…"),
                    tab == PluginTab::Server && kind == ActiveBackendKind::LocalDaemon
                );
                assert!(!has("Workflows"));
                assert!(!has("View history"));
                assert_eq!(has("Refresh"), has("Install folder…"));
                assert_eq!(ui.stats().duplicate_count, 0);
                assert!(
                    ui.stats().overflow.is_empty(),
                    "{kind:?} {tab:?} {:?}",
                    ui.stats().overflow
                );
            }
        }
    }
}
