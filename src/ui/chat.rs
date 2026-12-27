//! Session page: centered OpenCode-style timeline (right-aligned
//! user bubbles, flat assistant prose, compact tool/reasoning rows), find bar.

use optics_app::ui::{Align, Color, FontFamily, Frame, Insets, Style};

use crate::state::session_view::{
    ChatMessage, ChatRole, ToolCard, ToolCardStatus, format_tool_header, message_matches,
};
use crate::state::{AppState, UserAction};
use crate::ui::hints::Hint;
use crate::ui::layout::{DOCK_SIDE, LayoutMetrics, metric, text};
use crate::ui::markdown;
use crate::ui::theme::{self, Palette};
use crate::ui::view_renderer::{self, ViewContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchMark {
    None,
    Match,
    Current,
}

pub fn build(
    state: &mut AppState,
    f: &mut Frame<'_>,
    actions: &mut Vec<UserAction>,
    metrics: &LayoutMetrics,
) {
    let p = theme::palette(f);
    let icons = state.icons;
    let content_w = metrics.content_w;

    let model_label = if state.session.model.is_empty()
        || state.session.model == nuo_protocol::unavailable::NO_PROVIDER_ID
    {
        String::new()
    } else if state.session.provider.is_empty() {
        state.session.model.clone()
    } else {
        format!("{}/{}", state.session.provider, state.session.model)
    };

    f.push_id("chat");
    f.column()
        .cross(Align::Stretch)
        .flex(1.0)
        .gap(0.0)
        .show(|f| {
            // Find bar
            if state.find.open {
                f.push_id("find_bar");
                f.column().padding_xy(DOCK_SIDE, 0.0).show(|f| {
                    f.row()
                        .height(34.0)
                        .items_center()
                        .gap(6.0)
                        .padding_xy(6.0, 0.0)
                        .bg(p.layer1)
                        .corner_radii(metric::RADIUS_LG)
                        .show(|f| {
                            f.field("find_input", &mut state.find.query)
                                .placeholder("Find in thread…")
                                .height(28.0)
                                .style(
                                    Style::new()
                                        .with_bg(Color::TRANSPARENT)
                                        .with_border(Color::TRANSPARENT),
                                )
                                .flex(1.0)
                                .show();
                            let query = state.find.query.as_str().trim().to_lowercase();
                            let total = if query.is_empty() {
                                0
                            } else {
                                state
                                    .session
                                    .messages
                                    .iter()
                                    .filter(|m| message_matches(m, &query))
                                    .count()
                            };
                            let current = if total == 0 {
                                0
                            } else {
                                state.find.current.min(total - 1) + 1
                            };
                            f.text(&format!("{current}/{total}"))
                                .size(text::SMALL)
                                .color(p.faint)
                                .show();
                            if f.icon_action("find_prev", icons.up)
                                .subtle()
                                .size(24.0, 24.0)
                                .show()
                                .hint(&state.hints, "Previous match")
                                .clicked
                            {
                                actions.push(UserAction::PrevFindMatch);
                            }
                            if f.icon_action("find_next", icons.down)
                                .subtle()
                                .size(24.0, 24.0)
                                .show()
                                .hint(&state.hints, "Next match")
                                .clicked
                            {
                                actions.push(UserAction::NextFindMatch);
                            }
                            if f.icon_action("find_close", icons.close)
                                .subtle()
                                .size(24.0, 24.0)
                                .show()
                                .hint(&state.hints, "Close find")
                                .clicked
                            {
                                actions.push(UserAction::CloseFind);
                            }
                        });
                });
                f.pop_id();
            }

            f.spacer(2.0);

            if state.session.transcript_empty() {
                super::home::heading(f, state, metrics);
                return;
            }

            // Transcript
            let query = if state.find.open {
                state.find.query.as_str().trim().to_lowercase()
            } else {
                String::new()
            };
            let mut marks: Vec<MatchMark> = vec![MatchMark::None; state.session.messages.len()];
            if !query.is_empty() {
                let mut ordinal = 0usize;
                for (idx, msg) in state.session.messages.iter().enumerate() {
                    if message_matches(msg, &query) {
                        marks[idx] = if ordinal == state.find.current {
                            MatchMark::Current
                        } else {
                            MatchMark::Match
                        };
                        ordinal += 1;
                    }
                }
            }

            f.scroll_area("chat_messages_scroll")
                .flex(1.0)
                .anchor(optics_app::ui::ScrollAnchor::End)
                .show(|f| {
                    f.row()
                        .width(metrics.dock_w)
                        .align(Align::Center)
                        .cross(Align::Start)
                        .show(|f| {
                            f.column()
                                .width(content_w)
                                .cross(Align::Stretch)
                                .gap(14.0)
                                .padding(Insets::trbl(6.0, 0.0, 12.0, 0.0))
                                .show(|f| {
                                    for (idx, msg) in state.session.messages.iter().enumerate() {
                                        f.push_id_int(idx as i64);
                                        render_message(
                                            f,
                                            &p,
                                            idx,
                                            msg,
                                            state,
                                            marks.get(idx).copied().unwrap_or(MatchMark::None),
                                            &model_label,
                                            content_w,
                                            actions,
                                        );
                                        f.pop_id();
                                    }

                                    if !state.session.commands.is_empty() {
                                        render_commands(f, &p, &state.session.commands, content_w);
                                    }

                                    if state.session.is_streaming
                                        || !state.session.streaming_text.is_empty()
                                        || !state.session.streaming_reasoning.is_empty()
                                        || !state.session.streaming_tools.is_empty()
                                    {
                                        f.push_id("streaming_turn");
                                        f.column().cross(Align::Stretch).gap(8.0).show(|f| {
                                            if let Some((sid, sname)) =
                                                state.session.active_speaker.as_ref()
                                            {
                                                render_speaker_badge(f, &p, sid, sname);
                                            } else {
                                                assistant_header(f, &p, icons);
                                            }
                                            if !state.session.streaming_reasoning.is_empty() {
                                                render_reasoning_block(
                                                    f,
                                                    content_w,
                                                    None,
                                                    &state.session.streaming_reasoning,
                                                    state.session.streaming_reasoning_expanded,
                                                    icons,
                                                    actions,
                                                );
                                            }
                                            if !state.session.streaming_tools.is_empty() {
                                                render_tool_rows(
                                                    f,
                                                    content_w,
                                                    &state.session.streaming_tools,
                                                    &state.session.tool_display,
                                                    state.session.workspace_root.as_deref(),
                                                    ViewContext {
                                                        state: &state.session.ui_view_state,
                                                        plugins: &state.desktop_plugins,
                                                    },
                                                    icons,
                                                    actions,
                                                );
                                            }
                                            if !state.session.streaming_text.is_empty() {
                                                markdown::render_markdown(
                                                    f,
                                                    &state.session.streaming_text,
                                                    content_w,
                                                    actions,
                                                );
                                            }
                                            if state.session.is_streaming
                                                && state.session.pending_permission.is_none()
                                            {
                                                render_working(
                                                    f,
                                                    &p,
                                                    state.session.activity.as_deref(),
                                                );
                                            }
                                        });
                                        f.pop_id();
                                    }
                                    super::computer_use::timeline(f, state, content_w, actions);
                                });
                        });
                });
        });
    f.pop_id();
}

fn speaker_tint(p: &Palette, key: &str) -> Color {
    let hash = key.bytes().fold(0u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    match hash % 3 {
        0 => p.accent,
        1 => p.success,
        _ => p.warning,
    }
}

fn assistant_header(f: &mut Frame<'_>, p: &Palette, icons: super::icons::IconSet) {
    f.row().items_center().gap(7.).height(26.).show(|f| {
        f.push_style(Style::new().with_fg(p.accent));
        f.icon(icons.brand, 18.);
        f.pop_style();
        f.text("Nuo")
            .size(text::UI)
            .weight(630.)
            .color(p.text)
            .show();
    });
}

fn render_speaker_badge(f: &mut Frame<'_>, p: &Palette, speaker_id: &str, speaker_name: &str) {
    let tint = speaker_tint(p, speaker_id);
    f.row().items_center().gap(6.0).show(|f| {
        f.text("◆").size(text::MICRO).color(tint).show();
        f.text(speaker_name)
            .size(text::SMALL)
            .weight(600.0)
            .color(tint)
            .show();
        if !speaker_id.trim().is_empty() && !speaker_id.eq_ignore_ascii_case(speaker_name) {
            f.text(&format!("@{speaker_id}"))
                .size(text::MICRO)
                .color(p.faint)
                .show();
        }
    });
}

fn render_working(f: &mut Frame<'_>, p: &Palette, activity: Option<&str>) {
    f.row().items_center().gap(8.0).show(|f| {
        f.text("●").size(7.0).color(p.accent).show();
        let label = activity
            .filter(|a| !a.trim().is_empty())
            .unwrap_or("Working");
        f.text(label).size(text::SMALL).color(p.muted).show();
    });
}

#[allow(clippy::too_many_arguments)]
fn render_message(
    f: &mut Frame<'_>,
    p: &Palette,
    msg_idx: usize,
    msg: &ChatMessage,
    state: &AppState,
    mark: MatchMark,
    model_label: &str,
    content_w: f32,
    actions: &mut Vec<UserAction>,
) {
    let icons = state.icons;
    let tool_display = &state.session.tool_display;
    let workspace_root = state.session.workspace_root.as_deref();
    let view_ctx = ViewContext {
        state: &state.session.ui_view_state,
        plugins: &state.desktop_plugins,
    };
    let wrapper_bg = match mark {
        MatchMark::None => Color::TRANSPARENT,
        MatchMark::Match => p.selection.with_alpha(28),
        MatchMark::Current => p.selection,
    };
    let has_wrapper = mark != MatchMark::None;
    let content_w = content_w - if has_wrapper { 12.0 } else { 0.0 };
    let max_bubble = (content_w * 0.82).min(520.0);
    f.column()
        .cross(Align::Stretch)
        .gap(4.0)
        .bg(wrapper_bg)
        .corner_radii(metric::RADIUS_LG)
        .padding(if has_wrapper { 6.0 } else { 0.0 })
        .show(|f| match msg.role {
            ChatRole::User => {
                if !msg.text.is_empty() {
                    f.row().align(Align::End).show(|f| {
                        f.column()
                            .max_width(max_bubble)
                            .bg(p.layer2)
                            .corner_radii([16., 16., 5., 16.])
                            .padding_xy(14., 11.)
                            .show(|f| {
                                markdown::render_markdown(f, &msg.text, max_bubble - 28., actions);
                            });
                    });
                }
                if let Some(reasoning) = &msg.reasoning {
                    render_reasoning_block(
                        f,
                        content_w,
                        Some(msg_idx),
                        reasoning,
                        msg.reasoning_expanded,
                        icons,
                        actions,
                    );
                }
                if !msg.tool_cards.is_empty() {
                    render_tool_rows(
                        f,
                        content_w,
                        &msg.tool_cards,
                        tool_display,
                        workspace_root,
                        view_ctx,
                        icons,
                        actions,
                    );
                }
                if !msg.text.is_empty() {
                    f.row().items_center().gap(4.0).show(|f| {
                        super::flex_spacer(f);
                        if f.icon_action("user_copy", icons.copy)
                            .subtle()
                            .size(22.0, 22.0)
                            .show()
                            .hint(&state.hints, "Copy message")
                            .clicked
                        {
                            actions.push(UserAction::CopyText(msg.text.clone()));
                        }
                    });
                }
            }
            ChatRole::Assistant => {
                if let Some(speaker_name) = msg
                    .speaker_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let speaker_id = msg.speaker_id.as_deref().unwrap_or(speaker_name);
                    render_speaker_badge(f, p, speaker_id, speaker_name);
                } else {
                    assistant_header(f, p, icons);
                }
                if let Some(reasoning) = &msg.reasoning {
                    render_reasoning_block(
                        f,
                        content_w,
                        Some(msg_idx),
                        reasoning,
                        msg.reasoning_expanded,
                        icons,
                        actions,
                    );
                }
                if !msg.tool_cards.is_empty() {
                    render_tool_rows(
                        f,
                        content_w,
                        &msg.tool_cards,
                        tool_display,
                        workspace_root,
                        view_ctx,
                        icons,
                        actions,
                    );
                }
                if !msg.text.is_empty() {
                    markdown::render_markdown(f, &msg.text, content_w, actions);
                }
                if !msg.text.is_empty() || !msg.tool_cards.is_empty() {
                    f.row().items_center().gap(6.0).show(|f| {
                        if !model_label.is_empty() {
                            f.text(model_label)
                                .size(text::MICRO)
                                .color(p.faint)
                                .max_width(content_w - 44.)
                                .ellipsis()
                                .show();
                        }
                        super::flex_spacer(f);
                        if !msg.text.is_empty()
                            && f.icon_action("assistant_copy", icons.copy)
                                .subtle()
                                .size(22.0, 22.0)
                                .show()
                                .hint(&state.hints, "Copy reply")
                                .clicked
                        {
                            actions.push(UserAction::CopyText(msg.text.clone()));
                        }
                    });
                }
            }
            ChatRole::System => {
                f.row().gap(8.0).cross(Align::Start).show(|f| {
                    f.column()
                        .width(2.0)
                        .height(16.0)
                        .bg(p.border)
                        .corner_radii(1.0)
                        .show(|_| {});
                    if !msg.text.is_empty() {
                        f.text(&msg.text)
                            .max_width(content_w - 20.0)
                            .size(text::SMALL)
                            .color(p.muted)
                            .wrap(true)
                            .flex(1.0)
                            .show();
                    }
                });
                if !msg.tool_cards.is_empty() {
                    render_tool_rows(
                        f,
                        content_w,
                        &msg.tool_cards,
                        tool_display,
                        workspace_root,
                        view_ctx,
                        icons,
                        actions,
                    );
                }
            }
        });
}

fn render_reasoning_block(
    f: &mut Frame<'_>,
    content_w: f32,
    msg_idx: Option<usize>,
    reasoning: &str,
    expanded: bool,
    icons: crate::ui::icons::IconSet,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.push_id("reasoning");
    let label = if expanded { "Hide thought" } else { "Thought" };
    let (resp, ()) = f
        .row()
        .id_label("reasoning_toggle", label)
        .height(24.0)
        .padding_xy(4.0, 0.0)
        .gap(6.0)
        .items_center()
        .corner_radii(metric::RADIUS)
        .style(
            Style::new()
                .with_bg_hover(p.hover)
                .with_bg_pressed(p.pressed),
        )
        .show(|f| {
            f.push_style(Style::new().with_fg(p.faint));
            f.icon(if expanded { icons.up } else { icons.down }, 14.0);
            f.pop_style();
            f.text(label).size(text::SMALL).color(p.faint).show();
        });
    if resp.clicked {
        actions.push(UserAction::ToggleReasoning { msg_idx });
    }
    if expanded {
        f.column()
            .cross(Align::Stretch)
            .padding(Insets::trbl(2.0, 0.0, 4.0, 10.0))
            .border(p.border_muted)
            .border_width(2.0)
            .border_edges(optics_app::ui::BorderEdges::LEFT)
            .show(|f| {
                f.text(reasoning)
                    .max_width(content_w - 14.0)
                    .wrap(true)
                    .size(text::UI)
                    .color(p.muted)
                    .show();
            });
    }
    f.pop_id();
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_tool_rows(
    f: &mut Frame<'_>,
    content_w: f32,
    cards: &[ToolCard],
    tool_display: &std::collections::BTreeMap<String, nuo_ui_view::ToolDisplaySpec>,
    workspace_root: Option<&std::path::Path>,
    view_ctx: ViewContext<'_>,
    icons: crate::ui::icons::IconSet,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.push_id("tools");
    f.column().cross(Align::Stretch).gap(1.0).show(|f| {
        for (idx, card) in cards.iter().enumerate() {
            f.push_id_int(idx as i64);
            let duration = card
                .duration_ms
                .map(|ms| format!("{ms}ms"))
                .unwrap_or_default();
            let title = format_tool_header(tool_display, workspace_root, card);
            let expanded = view_ctx.state.card_expanded(card, tool_display);
            let a11y = format!("{title} ({})", card.status.label());
            let (resp, ()) = f
                .row()
                .id_label("tool_row", &a11y)
                .height(metric::ROW)
                .padding_xy(6.0, 0.0)
                .gap(8.0)
                .items_center()
                .corner_radii(metric::RADIUS)
                .style(
                    Style::new()
                        .with_bg_hover(p.hover)
                        .with_bg_pressed(p.pressed),
                )
                .show(|f| {
                    match card.status {
                        ToolCardStatus::Running => {
                            f.text("●").size(7.0).color(p.accent).show();
                        }
                        ToolCardStatus::Done => {
                            f.push_style(Style::new().with_fg(p.success));
                            f.icon(icons.check, 14.0);
                            f.pop_style();
                        }
                        ToolCardStatus::Failed | ToolCardStatus::Denied => {
                            f.push_style(Style::new().with_fg(p.danger));
                            f.icon(icons.close, 13.0);
                            f.pop_style();
                        }
                        ToolCardStatus::Cancelled => {
                            f.text("–").size(text::SMALL).color(p.faint).show();
                        }
                    }
                    f.text(&title)
                        .size(text::UI)
                        .weight(530.0)
                        .color(p.text)
                        .ellipsis()
                        .flex(1.0)
                        .show();
                    if !duration.is_empty() {
                        f.text(&duration).size(text::MICRO).color(p.faint).show();
                    }
                    f.push_style(Style::new().with_fg(p.faint));
                    f.icon(if expanded { icons.down } else { icons.right }, 14.0);
                    f.pop_style();
                });
            if resp.clicked {
                actions.push(UserAction::SetToolCardExpanded {
                    tool_id: card.id.clone(),
                    expanded: !expanded,
                });
            }
            if expanded {
                f.column()
                    .cross(Align::Stretch)
                    .padding(Insets::trbl(2.0, 0.0, 6.0, 20.0))
                    .show(|f| {
                        if let Some(view) = &card.ui_view {
                            view_renderer::render(
                                f,
                                &card.id,
                                view,
                                view_ctx,
                                content_w - 20.0,
                                actions,
                            );
                        } else if !card.arguments.is_empty() || !card.output.is_empty() {
                            f.column()
                                .cross(Align::Stretch)
                                .gap(4.0)
                                .padding(8.0)
                                .bg(p.code_bg)
                                .corner_radii(metric::RADIUS_LG)
                                .show(|f| {
                                    if !card.arguments.is_empty() {
                                        f.text(&card.arguments)
                                            .max_width(content_w - 40.0)
                                            .family(FontFamily::Mono)
                                            .size(text::SMALL)
                                            .color(p.muted)
                                            .wrap(true)
                                            .show();
                                    }
                                    if !card.output.is_empty() {
                                        f.text(&card.output)
                                            .max_width(content_w - 40.0)
                                            .family(FontFamily::Mono)
                                            .size(text::SMALL)
                                            .color(p.text)
                                            .wrap(true)
                                            .show();
                                    }
                                });
                        }
                    });
            }
            f.pop_id();
        }
    });
    f.pop_id();
}

fn render_commands(
    f: &mut Frame<'_>,
    p: &Palette,
    commands: &[nuo_protocol::CommandRecord],
    content_w: f32,
) {
    f.push_id("command_rows");
    f.column().cross(Align::Stretch).gap(4.0).show(|f| {
        for (idx, record) in commands.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.row().cross(Align::Start).gap(6.0).show(|f| {
                f.text(&format!("/{}", record.name))
                    .family(FontFamily::Mono)
                    .size(text::SMALL)
                    .color(p.muted)
                    .show();
                if !record.args.trim().is_empty() {
                    f.text(record.args.trim())
                        .family(FontFamily::Mono)
                        .size(text::SMALL)
                        .color(p.faint)
                        .show();
                }
            });
            let summary = crate::state::reducer::command_result_summary(record);
            if !summary.trim().is_empty() {
                f.text(&summary)
                    .max_width(content_w)
                    .wrap(true)
                    .size(text::UI)
                    .color(p.muted)
                    .show();
            }
            f.pop_id();
        }
    });
    f.pop_id();
}
