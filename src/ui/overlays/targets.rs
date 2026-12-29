//! A target is selected on Home. Live threads expose participants instead.
use super::{dialog, field_style, modal_scrim};
use crate::state::{
    AppState, UserAction,
    conversation::{Picker, Target},
    discover::{DiscoverAction, DiscoverFilter},
};
use crate::ui::{flex_spacer, layout::text, theme};
use nuo_protocol::{RoomConfig, room::MAX_ROOM_MEMBERS};
use optics_app::ui::{
    Align, Band, Color, Frame, Input, LayoutOpts, PlaceOpts, Rect, Style, patterns::DialogSize,
};

pub(super) fn show(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    anchor: Option<Rect>,
) {
    let Some(mut picker) = state.target_picker.take() else {
        return;
    };
    let live = state.session.thread_id.is_some();
    if !live && picker.members.is_none() {
        if let Some(anchor) = anchor {
            popup(state, f, input, actions, &mut picker, anchor);
            state.target_picker = Some(picker);
        }
        return;
    }
    let title = if live {
        "Participants"
    } else if picker.editing.is_some() {
        "Edit group"
    } else {
        "Create group"
    };
    let out = dialog(
        f,
        input,
        "targets",
        title,
        DialogSize::new(540., 550.),
        state,
        |f, state| {
            let p = theme::palette(f);
            if std::mem::take(&mut picker.focus_input) {
                f.focus(if picker.members.is_some() {
                    "name"
                } else {
                    "search"
                });
            }
            if picker.members.is_some() {
                f.field("name", &mut picker.name)
                    .placeholder("Group name")
                    .height(36.)
                    .style(field_style(&p))
                    .show();
            }
            f.field("search", &mut picker.query)
                .placeholder("Search agents by name or ID…")
                .height(36.)
                .style(field_style(&p))
                .show();
            let query = picker.query.as_str().trim().to_lowercase();
            f.scroll_area("choices").flex(1.).show(|f| {
                f.column().items_stretch().gap(4.).show(|f| {
                    if live {
                        if let Some(room) = &state.session.room {
                            note(f, "Choose a member to insert a mention.");
                            for member in &room.members {
                                if f.action(&format!("{}   @{}", member.display_label(), member.id))
                                    .subtle()
                                    .height(32.)
                                    .show()
                                    .clicked
                                {
                                    actions.push(UserAction::MentionMember(member.id.clone()));
                                }
                            }
                        } else if let Some(id) = &state.session.agent_id {
                            note(
                                f,
                                &format!(
                                    "{}   @{id}",
                                    state.session.active_agent_label().unwrap_or(id)
                                ),
                            );
                            if let Some(desc) = state.agents().iter().find(|a| a.member.id == *id) {
                                note(f, &desc.description);
                            }
                        }
                        note(
                            f,
                            "Invited agents can see this conversation. Choose one to invite.",
                        );
                    }
                    let mut agents = state.agents();
                    if let Some(members) = &picker.members {
                        for member in members {
                            if !agents.iter().any(|a| a.member.id == member.id) {
                                agents.push(crate::state::conversation::Agent {
                                    member: member.clone(),
                                    description: "Unavailable".into(),
                                    available: false,
                                });
                            }
                        }
                    }
                    for agent in agents {
                        let m = agent.member;
                        if live
                            && state.session.room.as_ref().map_or_else(
                                || state.session.agent_id.as_ref() == Some(&m.id),
                                |room| room.members.iter().any(|member| member.id == m.id),
                            )
                        {
                            continue;
                        }
                        if !format!("{} {}", m.name, m.id)
                            .to_lowercase()
                            .contains(&query)
                        {
                            continue;
                        }
                        let index = picker
                            .members
                            .as_ref()
                            .and_then(|ms| ms.iter().position(|v| v.id == m.id));
                        let disabled = if live {
                            !agent.available || !state.can_invite(&m.id)
                        } else {
                            index.is_none()
                                && (!agent.available
                                    || picker
                                        .members
                                        .as_ref()
                                        .is_some_and(|ms| ms.len() >= MAX_ROOM_MEMBERS))
                        };
                        let label = if live {
                            format!("Invite {}", m.name)
                        } else {
                            m.name.clone()
                        };
                        let detail = format!(
                            "@{}   {}",
                            m.id,
                            if agent.available {
                                &agent.description
                            } else {
                                "Unavailable"
                            }
                        );
                        f.push_id(&m.id);
                        if row(
                            f,
                            state,
                            &label,
                            &detail,
                            &Target::Agent(m.id.clone()),
                            index.is_some(),
                            disabled,
                        ) {
                            if let Some(ms) = &mut picker.members {
                                if let Some(i) = index {
                                    ms.remove(i);
                                } else {
                                    ms.push(m);
                                }
                            } else {
                                actions.push(UserAction::Invite(m.id));
                            }
                        }
                        f.pop_id();
                    }
                });
            });
            if live {
                if f.action("New conversation")
                    .icon(state.icons.compose)
                    .subtle()
                    .show()
                    .clicked
                {
                    actions.push(UserAction::ShowHome);
                }
            } else if let Some(members) = &picker.members {
                let mut room = RoomConfig::new(members.clone()).ok();
                if let Some(r) = &mut room {
                    r.name = Some(picker.name.as_str().trim().to_string());
                }
                let error = room.as_ref().and_then(|r| state.validate_group(r).err());
                let order = members
                    .iter()
                    .map(|m| m.id.as_str())
                    .collect::<Vec<_>>()
                    .join(" → ");
                note(
                    f,
                    error.as_deref().unwrap_or(&format!(
                        "{} / {MAX_ROOM_MEMBERS} members · Select in speaking order   {order}",
                        members.len()
                    )),
                );
                f.row().items_center().gap(6.).show(|f| {
                    if let Some(old) = &picker.editing
                        && f.action(if picker.confirm_delete {
                            "Confirm delete"
                        } else {
                            "Delete group"
                        })
                        .subtle()
                        .show()
                        .clicked
                    {
                        if picker.confirm_delete {
                            actions.push(UserAction::DeleteGroup(old.clone()));
                        } else {
                            picker.confirm_delete = true;
                        }
                    }
                    flex_spacer(f);
                    if f.action("Back").subtle().show().clicked {
                        picker = Picker::default();
                    }
                    if f.action("Save and select")
                        .disabled(room.is_none() || error.is_some())
                        .show()
                        .clicked
                        && let Some(r) = room
                    {
                        actions.push(UserAction::SaveGroup(r));
                    }
                });
            }
        },
    );
    state.target_picker = Some(picker);
    if matches!(out, Some((true, _))) {
        actions.push(UserAction::CloseTopOverlay);
    }
}

fn popup(
    state: &AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
    picker: &mut Picker,
    anchor: Rect,
) {
    if anchor.w <= 0. || anchor.h <= 0. {
        return;
    }
    let (w, h) = input.display_size();
    let p = theme::palette(f);
    // Eat outside clicks so dismissing the picker cannot send the draft.
    let scrim = modal_scrim(Rect { x: 0., y: 0., w, h }, Color::TRANSPARENT);
    let dismiss = f
        .place("target_scrim", &scrim, |f| {
            f.row()
                .id_label("dismiss_targets", "Dismiss recipient picker")
                .width(w)
                .height(h)
                .style(
                    Style::new()
                        .with_bg_hover(Color::TRANSPARENT)
                        .with_bg_pressed(Color::TRANSPARENT),
                )
                .show(|_| {})
                .0
                .clicked
        })
        .unwrap_or(false);
    if dismiss {
        actions.push(UserAction::CloseTopOverlay);
    }
    // Size against the unfiltered inventory so typing never moves the search field.
    let choices = &state.choices;
    let agents = state.agents();
    let count = 1 + agents.len() + choices.groups.len();
    let sections =
        1 + usize::from(!choices.groups.is_empty()) + usize::from(!choices.recent.is_empty());
    let content = count as f32 * row_height(state) + sections as f32 * 20. * state.text_scale;
    let space = (h - anchor.y - anchor.h).max(anchor.y);
    let opts = PlaceOpts {
        band: Band::Modal,
        transient: false,
        layout: LayoutOpts {
            width: (420. * state.text_scale)
                .min((w - anchor.x - 16.).max(360.))
                .min(w - 24.),
            height: (112. + content)
                .min(460. * state.text_scale)
                .min(space - 18.)
                .max(210.),
            padding: 10.0.into(),
            gap: 6.,
            cross: Align::Stretch,
            bg: p.dialog_fill,
            border: p.border,
            border_width: 1.,
            corner_radii: 14.0.into(),
            shadow: p.overlay_shadow,
            ..Default::default()
        },
        ..PlaceOpts::anchored(anchor)
    };
    f.place("target_choices", &opts, |f| {
        if std::mem::take(&mut picker.focus_input) {
            f.focus("search");
        }
        let search = f
            .field("search", &mut picker.query)
            .placeholder("Search agents and groups…")
            .height(36.)
            .style(field_style(&p))
            .show();
        let query = picker.query.as_str().trim().to_lowercase();
        f.scroll_area("choices").flex(1.).show(|f| {
            f.column().items_stretch().show(|f| {
                browse(
                    f,
                    state,
                    picker,
                    &agents,
                    &query,
                    search.submitted && input.preedit().is_none(),
                    actions,
                );
            });
        });
        f.row().height(1.).bg(p.border).show(|_| {});
        f.row().items_center().gap(6.).show(|f| {
            if f.action("Create group")
                .subtle()
                .icon(state.icons.plus)
                .show()
                .clicked
            {
                picker.members = Some(vec![]);
                picker.query.set("");
                picker.focus_input = true;
            }
            flex_spacer(f);
            if state.active_kind() == Some(crate::state::ActiveBackendKind::LocalDaemon)
                && f.action("Discover agents")
                    .subtle()
                    .icon(state.icons.extensions)
                    .show()
                    .clicked
            {
                actions.push(UserAction::CloseTopOverlay);
                actions.push(UserAction::Discover(DiscoverAction::Open(
                    DiscoverFilter::Agents,
                )));
            }
        });
    });
}

fn note(f: &mut Frame<'_>, label: &str) {
    let p = theme::palette(f);
    f.text(label)
        .size(text::SMALL)
        .color(p.muted)
        .ellipsis()
        .show();
}

fn browse(
    f: &mut Frame<'_>,
    state: &AppState,
    picker: &mut Picker,
    agents: &[crate::state::conversation::Agent],
    query: &str,
    submit: bool,
    actions: &mut Vec<UserAction>,
) {
    let choices = &state.choices;
    let mut entries = vec![Target::Default];
    entries.extend(agents.iter().map(|a| Target::Agent(a.member.id.clone())));
    entries.extend(
        choices
            .groups
            .iter()
            .filter_map(|g| g.name.clone().map(Target::Group)),
    );
    if query.is_empty() {
        entries.sort_by_key(|t| {
            choices
                .recent
                .iter()
                .position(|x| x == t)
                .unwrap_or(usize::MAX)
        });
    }
    let mut section = "";
    let mut matches = 0;
    let mut candidate = None;
    for target in entries {
        let info = state.target_info(&target, agents);
        let detail = match &target {
            Target::Agent(id) if info.detail != format!("@{id}") => {
                format!("@{id}  ·  {}", info.detail)
            }
            Target::Group(name) if !info.unavailable => {
                let Some(group) = choices.group(name) else {
                    continue;
                };
                let labels = group
                    .members
                    .iter()
                    .map(|m| m.display_label())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{}  ·  {labels}", info.detail)
            }
            _ => info.detail,
        };
        if !format!("{} {detail}", info.label)
            .to_lowercase()
            .contains(query)
            && !matches!(&target, Target::Group(name) if choices.group(name).is_some_and(|g| g.members.iter().any(|m| m.id.to_lowercase().contains(query))))
        {
            continue;
        }
        matches += 1;
        if submit && !info.unavailable {
            candidate = Some(target.clone());
        }
        let group = matches!(target, Target::Group(_));
        let next = if query.is_empty() && choices.recent.contains(&target) {
            "Recent"
        } else if group {
            "Groups"
        } else {
            "Agents"
        };
        if next != section {
            section = next;
            note(f, next);
        }
        f.push_id(&format!("{target:?}"));
        f.row().items_center().gap(4.).show(|f| {
            f.column().flex(1.).items_stretch().show(|f| {
                if row(
                    f,
                    state,
                    &info.label,
                    &detail,
                    &target,
                    target == choices.selected,
                    info.unavailable,
                ) {
                    actions.push(UserAction::SelectTarget(target.clone()));
                }
            });
            if let Target::Group(name) = &target
                && f.icon_action("edit", state.icons.compose)
                    .subtle()
                    .size(32., 32.)
                    .tooltip(&format!("Edit {name}"))
                    .show()
                    .clicked
            {
                picker.editing = Some(name.clone());
                picker.name.set(name);
                picker.members = choices.group(name).map(|g| g.members.clone());
                picker.query.set("");
                picker.focus_input = true;
            }
        });
        f.pop_id();
    }
    if matches == 1
        && !query.is_empty()
        && let Some(target) = candidate
    {
        actions.push(UserAction::SelectTarget(target));
    }
    if section.is_empty() {
        note(f, "No matching agents or groups.");
    }
}

fn row_height(state: &AppState) -> f32 {
    8. + 34. * state.text_scale
}

fn row(
    f: &mut Frame<'_>,
    state: &AppState,
    label: &str,
    detail: &str,
    target: &Target,
    selected: bool,
    disabled: bool,
) -> bool {
    let p = theme::palette(f);
    f.row()
        .id_label("choice", label)
        .items_center()
        .height(row_height(state))
        .padding_xy(8., 0.)
        .gap(10.)
        .corner_radii(10.)
        .disabled(disabled)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            crate::ui::identity::avatar(
                f,
                state,
                target,
                label.strip_prefix("Invite ").unwrap_or(label),
                26.,
            );
            f.column().items_stretch().flex(1.).gap(1.).show(|f| {
                f.text(label)
                    .size(text::UI)
                    .weight(560.)
                    .color(if disabled { p.muted } else { p.text })
                    .ellipsis()
                    .show();
                note(f, detail);
            });
            if selected {
                f.icon(state.icons.check, 16.);
            }
        })
        .0
        .clicked
}
