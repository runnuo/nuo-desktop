//! The target directory is part of the conversation, so switching projects
//! opens a fresh session. Home only changes the default for its pending draft.
use super::{
    layout::{LayoutMetrics, text},
    project_name, theme,
};
use crate::state::{ActiveBackendKind, AppState, UserAction};
use optics_app::ui::{Align, Frame, LayoutOpts, PlaceOpts, Response, Style};

pub(super) fn picker(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    m: &LayoutMetrics,
    reserved: f32,
) {
    const MENU: &str = "workspace_menu";
    let p = theme::palette(f);
    let icons = state.icons;
    let current = state.session_workspace();
    let in_session = state.session.thread_id.is_some();
    let enabled = state.is_idle();
    let label = if current.is_empty() {
        "Select workspace"
    } else {
        project_name(&current)
    };
    let mode = match (state.session.unattended, state.session.confinement) {
        (true, Some(false)) => "Auto-approve · Unconfined",
        (true, _) => "Auto-approve on",
        (false, Some(false)) => "Unconfined",
        _ => "",
    };
    let mode_width = if mode.is_empty() {
        0.
    } else {
        f.measure_text(mode, text::SMALL * state.text_scale).width + 42.
    };
    let width = (f.measure_text(label, text::SMALL * state.text_scale).width + 70.).min(
        (m.dock_w * 0.72)
            .min(m.dock_w - reserved - mode_width)
            .max(70.),
    );
    let (trigger, status) = f.row().items_center().show_flat(|f| {
        let (button, ()) = f
            .row()
            .id_label("choose_workspace", "Change workspace")
            .disabled(!enabled)
            .items_center()
            .height(28.)
            .width(width)
            .padding_xy(12., 0.)
            .gap(7.)
            .corner_radii(8.)
            .style(
                Style::new()
                    .with_bg_hover(p.hover)
                    .with_bg_pressed(p.pressed),
            )
            .show(|f| {
                f.push_style(Style::new().with_fg(p.icon_muted));
                f.icon(icons.folder, 15.);
                f.text(label)
                    .size(text::SMALL)
                    .color(p.muted)
                    .flex(1.)
                    .ellipsis()
                    .show();
                if enabled {
                    f.icon(icons.down, 12.);
                }
                f.pop_style();
            });
        let status = if mode.is_empty() {
            None
        } else {
            super::flex_spacer(f);
            Some(
                f.row()
                    .id_label("execution_mode", mode)
                    .items_center()
                    .gap(5.)
                    .padding_xy(7., 0.)
                    .height(28.)
                    .corner_radii(7.)
                    .style(
                        Style::new()
                            .with_bg_hover(p.hover)
                            .with_bg_pressed(p.pressed),
                    )
                    .show(|f| {
                        f.text(mode)
                            .size(text::SMALL)
                            .color(p.warning)
                            .ellipsis()
                            .max_width((m.dock_w - width - reserved - 36.).max(1.))
                            .show();
                        f.icon(icons.up, 12.);
                    })
                    .0,
            )
        };
        (button, status)
    });
    execution_details(state, f, m, status);
    if !enabled || state.modal_open() {
        if f.place_is_open(MENU) {
            f.place_close(MENU);
        }
        return;
    }
    if trigger.clicked {
        f.place_toggle(MENU);
        state.server_workspace_buf.set("");
    }
    if !f.place_is_open(MENU) {
        return;
    }

    let remote = state.active_kind() == Some(ActiveBackendKind::Remote);
    let mut paths = Vec::new();
    if !current.is_empty() {
        paths.push(current.as_str());
    }
    for thread in &state.threads {
        let path = thread.workspace.as_str();
        if !path.trim().is_empty() && !paths.contains(&path) {
            paths.push(path);
            if paths.len() == 6 {
                break;
            }
        }
    }
    let mut opts = PlaceOpts::anchored(trigger.rect);
    opts.layout = LayoutOpts {
        width: 342_f32.min(m.dock_w),
        padding: 8.0.into(),
        gap: 2.,
        bg: p.dialog_fill,
        corner_radii: 14.0.into(),
        shadow: p.overlay_shadow,
        cross: Align::Stretch,
        ..Default::default()
    };
    let mut next = None;
    f.place(MENU, &opts, |f| {
        f.row().padding_xy(9., 6.).show(|f| {
            f.text(if in_session {
                "New thread in"
            } else {
                "Workspace"
            })
            .size(text::SMALL)
            .weight(570.)
            .color(p.faint)
            .show();
        });
        for path in paths {
            let clipped =
                f.measure_text(path, text::UI * state.text_scale).width > opts.layout.width - 57.;
            let id = format!("workspace_{path}");
            let row = f.row().id_label(&id, path);
            let row = if clipped { row.tooltip(path) } else { row };
            let (row, ()) = row
                .items_center()
                .height(32.)
                .padding_xy(9., 0.)
                .gap(8.)
                .corner_radii(7.)
                .style(
                    Style::new()
                        .with_bg_hover(p.hover)
                        .with_bg_pressed(p.pressed),
                )
                .show(|f| {
                    f.push_style(Style::new().with_fg(if path == current {
                        p.accent
                    } else {
                        p.muted
                    }));
                    f.icon(
                        if path == current {
                            icons.check
                        } else {
                            icons.folder
                        },
                        15.,
                    );
                    f.text(path)
                        .size(text::UI)
                        .color(p.text)
                        .flex(1.)
                        .ellipsis()
                        .show();
                    f.pop_style();
                });
            if row.clicked {
                next = Some(path.to_owned());
            }
        }
        f.spacer(6.);
        if remote {
            f.row().items_center().gap(4.).show(|f| {
                let field = f
                    .field("server_path", &mut state.server_workspace_buf)
                    .placeholder("Server folder path")
                    .height(32.)
                    .style(super::overlays::field_style(&p))
                    .flex(1.)
                    .show();
                let path = state.server_workspace_buf.as_str();
                let apply = f
                    .icon_action("apply_path", icons.arrow_right)
                    .size(32., 32.)
                    .disabled(path.trim().is_empty())
                    .tooltip("Use server folder")
                    .show();
                if (field.submitted || apply.clicked) && !path.trim().is_empty() {
                    next = Some(path.trim().to_owned());
                }
            });
        } else if f
            .action("Choose folder…")
            .id("browse_workspace")
            .icon(icons.plus)
            .subtle()
            .height(32.)
            .show()
            .clicked
        {
            f.place_close(MENU);
            next = super::dialogs::choose_workspace(&mut state.toasts);
        }
    });
    if let Some(path) = next {
        f.place_close(MENU);
        if path != current {
            actions.push(if in_session {
                UserAction::SwitchWorkspace(path)
            } else {
                UserAction::SetWorkspace(path)
            });
        }
    }
}

/// Read-only posture details remain available while an agent is working.
fn execution_details(
    state: &AppState,
    f: &mut Frame<'_>,
    m: &LayoutMetrics,
    status: Option<Response>,
) {
    let p = theme::palette(f);
    const DETAILS: &str = "execution_mode_details";
    if let Some(status) = status
        && !state.modal_open()
    {
        if status.clicked {
            f.place_toggle(DETAILS);
        }
        if f.place_is_open(DETAILS) {
            let mut opts = PlaceOpts::anchored(status.rect);
            opts.anchor_align = Align::End;
            let panel_width = m.dock_w.min(360.);
            opts.layout = LayoutOpts {
                width: panel_width,
                padding: 14.0.into(),
                gap: 8.,
                bg: p.dialog_fill,
                corner_radii: 12.0.into(),
                shadow: p.overlay_shadow,
                cross: Align::Stretch,
                ..Default::default()
            };
            f.place(DETAILS, &opts, |f| {
                let mut note = |message: &str| {
                    f.text(message).size(text::SMALL).color(p.text).max_width(panel_width - 28.).wrap(true).show();
                };
                if state.session.unattended {
                    note("Tool permissions and confirmable commands are approved without prompting. Hard deny rules still apply. These approvals do not update the allowlist.");
                    note("Use /auto-approve off to restore prompts.");
                }
                if state.session.confinement == Some(false) {
                    note("Workspace confinement is off. Tools may access files outside the workspace.");
                }
            });
        }
    } else if f.place_is_open(DETAILS) {
        f.place_close(DETAILS);
    }
}
