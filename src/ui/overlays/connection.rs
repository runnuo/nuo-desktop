//! Mode chooser and transport setup. Browsing these pages never reconnects.
use super::{field_style, modal_scrim};
use crate::state::{
    ActiveBackendKind, AppState, ConnectionChange as Change, ConnectionPage as Page,
    ConnectionState, RunMode, UserAction,
};
use crate::ui::hints::Hint;
use crate::ui::{
    flex_spacer,
    layout::{TITLEBAR_H, text},
    theme::{self, Palette},
};
use optics_app::ui::{
    Align, Band, Color, Frame, Input, LayoutOpts, MouseButton, PlaceOpts, Rect, Style,
};

pub(super) fn show(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let (w, h) = input.display_size();
    let scale = state.text_scale.max(1.);
    let width = (352. * scale).min(w - 24.);
    let rect = Rect {
        x: w - width - 16.,
        y: TITLEBAR_H + 2.,
        w: width,
        h: 0.,
    };
    let viewport = Rect { x: 0., y: 0., w, h };
    f.push_id("connection");
    // Keep the workbench visible, but don't let a dismissal activate it.
    f.place("cover", &modal_scrim(viewport, Color::TRANSPARENT), |_| {});
    let panel = PlaceOpts {
        band: Band::Modal,
        interactive: true,
        layout: LayoutOpts {
            width,
            padding: 14.0.into(),
            gap: 12.,
            bg: p.dialog_fill,
            corner_radii: 18.0.into(),
            shadow: p.overlay_shadow,
            cross: Align::Stretch,
            ..Default::default()
        },
        ..PlaceOpts::exact(rect)
    };
    if input.mouse_pressed(MouseButton::Left)
        && let Some(bounds) = f.node_bounds("mode_panel")
    {
        let (x, y) = input.cursor();
        if x < bounds.x || x > bounds.x + bounds.w || y < bounds.y || y > bounds.y + bounds.h {
            actions.push(UserAction::CloseTopOverlay);
        }
    }
    f.place("mode_panel", &panel, |f| {
        let page = state.connection_panel.page;
        let pending = state.connection_panel.pending;
        let title = if pending.is_some() {
            "Leave this thread?"
        } else {
            match page {
                Page::Modes => "Run mode",
                Page::Socket | Page::WebSocket => "Client",
                Page::Profiles => "Saved servers",
                Page::SaveProfile => "Save server",
            }
        };
        let back = match page {
            Page::SaveProfile | Page::Profiles => Page::WebSocket,
            _ => Page::Modes,
        };
        f.row().items_center().gap(4.).show(|f| {
            if page != Page::Modes && pending.is_none() {
                if f.icon_action("back", state.icons.chevron_left).subtle()
                    .size(28., 28.).show().hint(&state.hints, "Back").clicked {
                    navigate(state, back);
                }
            } else { f.spacer(6.); }
            f.text(title).size(15.).weight(640.).color(p.text).flex(1.).show();
            if f.icon_action("dismiss", state.icons.close).subtle()
                .size(28., 28.).show().hint(&state.hints, "Close").clicked {
                actions.push(UserAction::CloseTopOverlay);
            }
        });
        let content = width - 28.;
        if let ConnectionState::Connecting { label } = &state.connection {
            detail(f, &p, label, content);
        } else if let Some(change) = pending {
            detail(f, &p, "Leaving clears unsent drafts and the local queue. A running standalone task will stop.", content);
            f.row().align(Align::End).gap(8.).show(|f| {
                if f.action("Cancel").subtle().height(34.).show().clicked {
                    state.connection_panel.pending = None;
                }
                if f.action("Leave").primary().height(34.).show().clicked {
                    dispatch(state, actions, change);
                }
            });
        } else {
            match page {
                Page::Modes => modes(state, f, &p, actions),
                Page::Socket | Page::WebSocket => client(state, f, &p, content, actions),
                Page::SaveProfile => save_profile(state, f, &p, content, actions),
                Page::Profiles => profiles(state, f, &p, h - rect.y - 108., actions),
            }
            if let Some(issue) = &state.connection_panel.issue {
                f.text(issue).size(text::SMALL).color(p.danger).max_width(content).wrap(true).show();
            }
        }
    });
    f.pop_id();
}

fn navigate(state: &mut AppState, page: Page) {
    state.connection_panel.page = page;
    state.connection_panel.issue = None;
}

fn detail(f: &mut Frame<'_>, p: &Palette, message: &str, width: f32) {
    f.text(message)
        .size(text::UI)
        .color(p.muted)
        .wrap(true)
        .max_width(width)
        .show();
}

fn modes(state: &mut AppState, f: &mut Frame<'_>, p: &Palette, actions: &mut Vec<UserAction>) {
    let active = state.active_kind().map(|kind| {
        if state.managed {
            RunMode::Managed
        } else {
            kind.mode()
        }
    });
    let icons = state.icons;
    let client_hint = match &state.connection {
        _ if state.managed => "Connect to a Nuo server",
        ConnectionState::Ready {
            kind: ActiveBackendKind::Remote,
            endpoint,
        } => endpoint,
        ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            ..
        } => "Connected via socket",
        _ => "Connect to a Nuo server",
    };
    let mut selected = None;
    f.column().gap(4.).cross(Align::Stretch).show(|f| {
        for (mode, icon, hint) in [
            (
                RunMode::Standalone,
                icons.standalone,
                "Run Nuo on this device",
            ),
            (
                RunMode::Managed,
                icons.layers,
                "Private local runtime and plugin history",
            ),
            (RunMode::Client, icons.client, client_hint),
        ] {
            let current = active == Some(mode);
            let (button, ()) = f
                .row()
                .id_label(mode.label(), mode.label())
                .items_center()
                .gap(12.)
                .padding_xy(12., 11.)
                .corner_radii(12.)
                .bg(if current {
                    p.selection
                } else {
                    Color::TRANSPARENT
                })
                .style(
                    Style::new()
                        .with_bg_hover(p.layer2)
                        .with_bg_pressed(p.layer3),
                )
                .show(|f| {
                    f.icon(icon, 34.);
                    f.column().flex(1.).cross(Align::Stretch).gap(3.).show(|f| {
                        f.text(mode.label())
                            .size(14.)
                            .weight(600.)
                            .color(p.text)
                            .show();
                        f.text(hint)
                            .size(text::SMALL)
                            .color(p.muted)
                            .ellipsis()
                            .show();
                    });
                    f.push_style(Style::new().with_fg(if current { p.accent } else { p.faint }));
                    f.icon(if current { icons.check } else { icons.right }, 17.);
                    f.pop_style();
                });
            if button.clicked {
                selected = Some(mode);
            }
        }
    });
    if active.is_some() {
        f.row().align(Align::End).show(|f| {
            if f.action("Disconnect")
                .id("disconnect")
                .subtle()
                .height(30.)
                .show()
                .clicked
            {
                request(state, actions, Change::Disconnect);
            }
        });
    }
    match selected {
        Some(RunMode::Standalone | RunMode::Managed) if active == selected => {
            actions.push(UserAction::CloseTopOverlay)
        }
        Some(RunMode::Standalone) => request(state, actions, Change::Standalone),
        Some(RunMode::Managed) => request(state, actions, Change::Managed),
        Some(RunMode::Client) => {
            let page = if state.active_kind() == Some(ActiveBackendKind::Remote)
                || (active.is_none() && !state.remote_url_buf.as_str().is_empty())
            {
                Page::WebSocket
            } else {
                Page::Socket
            };
            navigate(state, page);
        }
        None => {}
    }
}

fn client(
    state: &mut AppState,
    f: &mut Frame<'_>,
    p: &Palette,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    f.row()
        .gap(3.)
        .padding(3.)
        .bg(p.field_fill)
        .corner_radii(12.)
        .show(|f| {
            for (page, label, icon) in [
                (Page::Socket, "Socket", state.icons.plug),
                (Page::WebSocket, "WebSocket", state.icons.globe),
            ] {
                let selected = page == state.connection_panel.page;
                let ink = if selected { p.text } else { p.muted };
                let (tab, ()) = f
                    .row()
                    .id_label(label, label)
                    .flex(1.)
                    .height(34.)
                    .gap(7.)
                    .items_center()
                    .align(Align::Center)
                    .corner_radii(9.)
                    .bg(if selected {
                        if p.dark { p.layer2 } else { p.dialog_fill }
                    } else {
                        Color::TRANSPARENT
                    })
                    .style(
                        Style::new()
                            .with_bg_hover(p.hover)
                            .with_bg_pressed(p.pressed),
                    )
                    .show(|f| {
                        f.push_style(Style::new().with_fg(ink));
                        f.icon(icon, 16.);
                        f.pop_style();
                        f.text(label).color(ink).size(text::UI).weight(540.).show();
                    });
                if tab.clicked {
                    navigate(state, page);
                }
            }
        });
    if state.connection_panel.page == Page::Socket {
        let connected =
            !state.managed && state.active_kind() == Some(ActiveBackendKind::LocalDaemon);
        if let ConnectionState::Ready {
            kind: ActiveBackendKind::LocalDaemon,
            endpoint,
        } = &state.connection
            && connected
        {
            detail(f, p, endpoint, width);
        } else {
            detail(
                f,
                p,
                "Nuo will find or start the server on this device.",
                width,
            );
        }
        f.row().align(Align::End).show(|f| {
            if connected {
                if f.action("Disconnect").height(34.).show().clicked {
                    request(state, actions, Change::Disconnect);
                }
            } else if f.action("Connect").primary().height(34.).show().clicked {
                request(state, actions, Change::Socket);
            }
        });
        return;
    }

    f.column().cross(Align::Stretch).gap(7.).show(|f| {
        f.row().items_center().height(27.).show(|f| {
            f.text("Server address")
                .size(text::SMALL)
                .weight(550.)
                .color(p.muted)
                .show();
            flex_spacer(f);
            if !state.profiles.is_empty()
                && f.action("Saved")
                    .icon(state.icons.history)
                    .subtle()
                    .height(26.)
                    .show()
                    .clicked
            {
                navigate(state, Page::Profiles);
            }
        });
        let url = f
            .field("remote_url", &mut state.remote_url_buf)
            .placeholder("wss://server.example.com")
            .height(38.)
            .style(field_style(p))
            .show();
        // Editing the destination must not carry a saved credential to a
        // different server. Loading a profile sets both fields together.
        if url.changed {
            state.remote_token_buf.set("");
            state.remote_name_buf.set("");
        }
        if url.submitted {
            f.focus("remote_token");
        }
        f.spacer(2.);
        f.text("Access token")
            .size(text::SMALL)
            .weight(550.)
            .color(p.muted)
            .show();
        let token = f
            .field("remote_token", &mut state.remote_token_buf)
            .password(true)
            .placeholder("Bearer token or NUO_TOKEN")
            .height(38.)
            .style(field_style(p))
            .show();
        if url.changed || token.changed {
            state.connection_panel.issue = None;
        }
        if token.submitted {
            request(state, actions, Change::WebSocket);
        }
    });
    f.row().items_center().gap(6.).show(|f| {
        if f.action("Save profile").subtle().height(34.).show().clicked
            && validate_address(state, false)
        {
            navigate(state, Page::SaveProfile);
        }
        flex_spacer(f);
        if f.action("Connect").primary().height(34.).show().clicked {
            request(state, actions, Change::WebSocket);
        }
    });
}

fn credentials(state: &AppState) -> (String, Option<String>) {
    let url = state.remote_url_buf.as_str().trim().to_owned();
    let token = state.remote_token_buf.as_str().trim().to_owned();
    (url, (!token.is_empty()).then_some(token))
}

fn validate_address(state: &mut AppState, connect: bool) -> bool {
    let (url, token) = credentials(state);
    // Use the same address rules as the transport before leaving an active
    // conversation. A profile may omit a credential and supply it at dial time.
    let has_token =
        token.is_some() || std::env::var("NUO_TOKEN").is_ok_and(|t| !t.trim().is_empty());
    let issue =
        if nuo_host::websocket::RemoteServer::parse(&url, Some("validation".into())).is_err() {
            Some("Enter a valid wss:// address. ws:// requires a loopback IP.")
        } else if connect && !has_token {
            Some("Enter a bearer token or set NUO_TOKEN.")
        } else {
            None
        };
    state.connection_panel.issue = issue.map(str::to_owned);
    issue.is_none()
}

fn save_profile(
    state: &mut AppState,
    f: &mut Frame<'_>,
    p: &Palette,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    let (url, token) = credentials(state);
    f.text(&url)
        .size(text::UI)
        .color(p.muted)
        .max_width(width)
        .ellipsis()
        .show();
    let field = f
        .field("remote_name", &mut state.remote_name_buf)
        .placeholder("Profile name")
        .height(38.)
        .style(field_style(p))
        .show();
    if token.is_some() {
        detail(
            f,
            p,
            "The token will be saved with this profile in desktop.json.",
            width,
        );
    }
    let name = state.remote_name_buf.as_str().trim().to_owned();
    let exists = state.profiles.iter().any(|server| server.name == name);
    f.row().align(Align::End).show(|f| {
        if (f
            .action(if exists { "Update profile" } else { "Save" })
            .disabled(name.is_empty())
            .height(34.)
            .primary()
            .show()
            .clicked
            || field.submitted)
            && !name.is_empty()
        {
            actions.push(UserAction::SaveRemoteProfile { name, url, token });
            navigate(state, Page::WebSocket);
        }
    });
}

fn profiles(
    state: &mut AppState,
    f: &mut Frame<'_>,
    p: &Palette,
    available: f32,
    actions: &mut Vec<UserAction>,
) {
    let row_h = 56. * state.text_scale.max(1.);
    let height = (state.profiles.len() as f32 * row_h).min(available.min(300.));
    f.scroll_area("server_list").height(height).show(|f| {
        f.column().cross(Align::Stretch).show(|f| {
            for (i, server) in state.profiles.iter().enumerate() {
                f.push_id_int(i as i64);
                f.row().items_center().gap(6.).height(row_h).show(|f| {
                    let (item, ()) = f
                        .column()
                        .id_label("load_profile", &server.name)
                        .flex(1.)
                        .gap(3.)
                        .padding(8.)
                        .corner_radii(9.)
                        .cross(Align::Stretch)
                        .style(Style::new().with_bg_hover(p.hover))
                        .show(|f| {
                            f.text(&server.name)
                                .size(text::UI)
                                .weight(580.)
                                .color(p.text)
                                .ellipsis()
                                .show();
                            f.text(&server.url)
                                .size(text::SMALL)
                                .color(p.muted)
                                .ellipsis()
                                .show();
                        });
                    if item.clicked {
                        state.remote_url_buf.set(&server.url);
                        state
                            .remote_token_buf
                            .set(server.token.as_deref().unwrap_or(""));
                        state.remote_name_buf.set(&server.name);
                        state.connection_panel.page = Page::WebSocket;
                    }
                    if f.icon_action("delete_profile", state.icons.trash)
                        .size(30., 30.)
                        .subtle()
                        .show()
                        .hint(&state.hints, "Delete profile")
                        .clicked
                    {
                        actions.push(UserAction::DeleteRemoteProfile(server.name.clone()));
                        if state.profiles.len() == 1 {
                            state.connection_panel.page = Page::WebSocket;
                        }
                    }
                });
                f.pop_id();
            }
        });
    });
}

fn request(state: &mut AppState, actions: &mut Vec<UserAction>, change: Change) {
    if change == Change::WebSocket && !validate_address(state, true) {
        return;
    }
    if !state.drafts.is_empty()
        || !state.composer_buf.as_str().is_empty()
        || !state.home_draft.as_str().is_empty()
        || state.session.is_streaming
        || !state.effective_queue().0.is_empty()
        || state.opening_draft.is_some()
    {
        state.connection_panel.pending = Some(change);
    } else {
        dispatch(state, actions, change);
    }
}

fn dispatch(state: &mut AppState, actions: &mut Vec<UserAction>, change: Change) {
    state.connection_panel.pending = None;
    actions.push(match change {
        Change::Standalone => UserAction::SwitchLocal,
        Change::Managed => UserAction::SwitchManaged,
        Change::Socket => UserAction::SwitchLocalDaemon,
        Change::WebSocket => {
            let (url, token) = credentials(state);
            UserAction::SwitchRemote { url, token }
        }
        Change::Disconnect => UserAction::Disconnect,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{BackendCmd, StartupMode, UiEvent, reducer};
    use crate::ui::{build, tests::click_named};
    use optics_app::ui::Ui;

    fn connected(kind: ActiveBackendKind) -> AppState {
        let mut state = AppState::default();
        reducer::apply_event(
            &mut state,
            UiEvent::Connected {
                kind,
                endpoint: "test".into(),
            },
        );
        state
    }

    #[test]
    fn only_two_modes_and_no_connection_changes_while_browsing() {
        for (kind, label) in [
            (ActiveBackendKind::Local, "Standalone"),
            (ActiveBackendKind::LocalDaemon, "Client"),
            (ActiveBackendKind::Remote, "Client"),
        ] {
            let mut state = connected(kind);
            let mut ui = Ui::headless().unwrap();
            let actions = click_named(&mut ui, &mut state, label);
            assert_eq!(actions, [UserAction::ToggleConnectionPanel]);
            reducer::apply_action(&mut state, actions[0].clone());
            assert!(click_named(&mut ui, &mut state, "Client").is_empty());
            assert_eq!(
                state.connection_panel.page,
                if kind == ActiveBackendKind::Remote {
                    Page::WebSocket
                } else {
                    Page::Socket
                }
            );
            assert!(click_named(&mut ui, &mut state, "Socket").is_empty());
            assert!(click_named(&mut ui, &mut state, "WebSocket").is_empty());
            assert_eq!(state.active_kind(), Some(kind));
            assert_eq!(
                click_named(&mut ui, &mut state, "Extensions"),
                [UserAction::CloseTopOverlay]
            );
        }
    }

    #[test]
    fn socket_and_authenticated_websocket_emit_distinct_connections() {
        let mut state = connected(ActiveBackendKind::Local);
        let mut ui = Ui::headless().unwrap();
        reducer::apply_action(&mut state, UserAction::ToggleConnectionPanel);
        assert!(click_named(&mut ui, &mut state, "Client").is_empty());
        assert_eq!(
            click_named(&mut ui, &mut state, "Connect"),
            [UserAction::SwitchLocalDaemon]
        );
        assert!(click_named(&mut ui, &mut state, "WebSocket").is_empty());
        state.remote_url_buf.set("ws://example.invalid");
        state.remote_token_buf.set("secret-test-token");
        assert!(click_named(&mut ui, &mut state, "Connect").is_empty());
        assert!(state.connection_panel.issue.is_some());
        assert_eq!(state.active_kind(), Some(ActiveBackendKind::Local));
        state.remote_url_buf.set("wss://nuo.example.org/lab");
        let actions = click_named(&mut ui, &mut state, "Connect");
        assert_eq!(actions.len(), 1);
        let commands = reducer::apply_action(&mut state, actions[0].clone());
        assert!(matches!(commands.as_slice(),
            [BackendCmd::Connect(StartupMode::Remote { url, token: Some(token) })]
            if url == "wss://nuo.example.org/lab" && token == "secret-test-token"));
        reducer::apply_event(
            &mut state,
            UiEvent::Connected {
                kind: ActiveBackendKind::Remote,
                endpoint: "wss://nuo.example.org/lab".into(),
            },
        );
        assert!(!state.show_connection_panel);
        assert_eq!(state.active_kind().unwrap().label(), "Client");
    }

    #[test]
    fn changing_modes_with_drafts_needs_an_explicit_choice() {
        let mut state = connected(ActiveBackendKind::Remote);
        let mut ui = Ui::headless().unwrap();
        state.show_connection_panel = true;
        state.home_draft.set("保留草稿");
        assert!(click_named(&mut ui, &mut state, "Standalone").is_empty());
        assert!(click_named(&mut ui, &mut state, "Cancel").is_empty());
        assert_eq!(state.home_draft.as_str(), "保留草稿");
        assert!(click_named(&mut ui, &mut state, "Standalone").is_empty());
        assert_eq!(
            click_named(&mut ui, &mut state, "Leave"),
            [UserAction::SwitchLocal]
        );
    }

    #[test]
    fn profiles_load_into_the_form_without_connecting_or_showing_secrets() {
        let mut state = connected(ActiveBackendKind::Local);
        let mut ui = Ui::headless().unwrap();
        state.show_connection_panel = true;
        state.connection_panel.page = Page::WebSocket;
        state.remote_url_buf.set("wss://nuo.example.org");
        state.remote_token_buf.set("private-key-for-test");
        assert!(click_named(&mut ui, &mut state, "Save profile").is_empty());
        state.remote_name_buf.set("Studio");
        let actions = click_named(&mut ui, &mut state, "Save");
        assert!(matches!(
            actions.as_slice(),
            [UserAction::SaveRemoteProfile { .. }]
        ));
        reducer::apply_action(&mut state, actions[0].clone());
        state.remote_url_buf.set("");
        state.remote_token_buf.set("");
        assert!(click_named(&mut ui, &mut state, "Saved").is_empty());
        assert!(click_named(&mut ui, &mut state, "Studio").is_empty());
        assert_eq!(state.connection_panel.page, Page::WebSocket);
        assert_eq!(state.remote_url_buf.as_str(), "wss://nuo.example.org");
        assert_eq!(state.remote_token_buf.as_str(), "private-key-for-test");
        let input = Input::new((1118., 740.), 1. / 60.);
        ui.frame(&input, |f| build(&mut state, f, &input));
        let nodes = ui.snapshot().unwrap().accessibility_nodes();
        assert!(!nodes.iter().any(|n| {
            n.name
                .as_deref()
                .is_some_and(|s| s.contains("private-key-for-test"))
        }));
    }

    #[test]
    fn panel_fits_compact_and_large_type() {
        let mut state = connected(ActiveBackendKind::Local);
        state.show_connection_panel = true;
        let mut ui = Ui::headless().unwrap();
        for (w, h, scale) in [(760., 520., 1.5), (1280., 800., 1.)] {
            state.text_scale = scale;
            let input = Input::new((w, h), 1. / 60.);
            for page in [
                Page::Modes,
                Page::Socket,
                Page::WebSocket,
                Page::SaveProfile,
            ] {
                state.connection_panel.page = page;
                ui.frame(&input, |f| build(&mut state, f, &input));
                assert!(ui.stats().overflow.is_empty(), "{:?}", ui.stats().overflow);
                assert_eq!(ui.stats().duplicate_count, 0);
                let nodes = ui.snapshot().unwrap().accessibility_nodes();
                let has = |s| nodes.iter().any(|n| n.name.as_deref() == Some(s));
                assert!(!has("Local") && !has("Remote") && !has("Local daemon"));
                assert_eq!(has("remote_url"), page == Page::WebSocket);
                assert_eq!(has("remote_name"), page == Page::SaveProfile);
                for n in nodes.iter().filter(|n| {
                    matches!(n.name.as_deref(), Some("Connect" | "Disconnect" | "Save"))
                }) {
                    assert!(
                        n.bounds.y + n.bounds.h < h && n.bounds.x + n.bounds.w < w,
                        "{:?}",
                        n.bounds
                    );
                }
            }
        }
    }
}
