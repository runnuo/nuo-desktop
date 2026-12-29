//! Universal, tool-agnostic [`UiView`] renderer for `optics-ui` ([ADR-0021]).
//!
//! Translates any pure-data [`UiView`] emitted by a Tool Plugin into compact
//! OpenCode-aligned native `optics-ui` widgets with zero tool-name hardcoding,
//! zero WebViews, stateful sections/trees/tabs, semantic colors, and full
//! `optics_app::ui::Ui::headless()` testability.

mod diff;

use std::time::Instant;

use nuo_ui_view::{
    ShellStream, ShellTermination, StackDirection, UiCanvasOp, UiIntent, UiKeyValue, UiListItem,
    UiNode, UiTone, UiTreeNode, UiView,
};
use optics_app::ui::{Color, FontFamily, Frame, Style};

use crate::platform::plugins::{DesktopPlugins, ListIntent, Tabs};
use crate::state::UserAction;
use crate::state::session_view::UiViewState;
use crate::ui::layout::{metric, text};
use crate::ui::markdown::render_markdown_cached;
use crate::ui::stage::cache::Hash128;
use crate::ui::stage::canvas::{CanvasPalette, fit_stage_size, render_labels};
use crate::ui::stage::telemetry::FrameTelemetry;
use crate::ui::stage::{CanvasStageState, TextureState, ViewStage};
use crate::ui::theme::{self, Palette};

fn badge_tone(tone: UiTone) -> u32 {
    match tone {
        UiTone::Default | UiTone::Muted => 0,
        UiTone::Accent => 1,
        UiTone::Success => 2,
        UiTone::Warning => 4,
        UiTone::Danger => 5,
    }
}

fn tone_color(p: &Palette, tone: UiTone) -> Color {
    match tone {
        UiTone::Default => p.text,
        UiTone::Muted => p.muted,
        UiTone::Accent => p.accent,
        UiTone::Success => p.success,
        UiTone::Warning => p.warning,
        UiTone::Danger => p.danger,
    }
}

fn state_key(scope: &str, node_id: &str) -> String {
    format!("{scope}::{node_id}")
}

/// Per-session widget state, per-process presentation choices, and the isolated
/// rendering stage have separate lifetimes.
#[derive(Clone, Copy)]
pub struct ViewContext<'a> {
    pub text_scale: f32,
    pub state: &'a UiViewState,
    pub plugins: &'a DesktopPlugins,
    pub(crate) stage: &'a ViewStage,
}

fn memo_version(view_hash: u128, ctx: ViewContext<'_>, width: f32) -> u64 {
    let mut h = Hash128::new();
    h.write_bytes(&view_hash.to_le_bytes());
    h.write_u64(ctx.state.revision());
    h.write_u64(ctx.stage.asset_generation());
    h.write_u8(ctx.plugins.tabs() as u8);
    h.write_u8(ctx.plugins.diff() as u8);
    h.write_u8(ctx.plugins.list_intent() as u8);
    h.write_u64(ctx.plugins.extensions.active().len() as u64);
    for contract in ctx.plugins.extensions.active() {
        h.write_str(contract);
    }
    h.write_u32(width.round().max(1.0) as u32);
    let full = h.finish();
    (full as u64) ^ ((full >> 64) as u64)
}

pub fn render(
    f: &mut Frame<'_>,
    scope: &str,
    view: &UiView,
    ctx: ViewContext<'_>,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    f.push_id("ui_view");
    f.push_id(scope);
    if let Some(reason) = ctx.stage.tripped_reason(scope) {
        render_isolated_fallback(f, scope, view, &reason, width, actions);
        f.pop_id();
        f.pop_id();
        return;
    }

    let view_hash = ctx.stage.view_hash(view);
    let meta = ctx.stage.view_meta(view_hash, view);
    if !meta.supported {
        let fallback = nuo_ui_view::bounded_fallback(view, nuo_ui_view::UI_VIEW_DEGRADED_BYTES);
        let color = theme::palette(f).text;
        f.text(fallback)
            .max_width(width)
            .size(text::SMALL)
            .color(color)
            .wrap(true)
            .show();
        f.pop_id();
        f.pop_id();
        return;
    }

    let before = FrameTelemetry::sample(f);
    let start = Instant::now();
    let version = memo_version(view_hash, ctx, width);

    let mut render_body = |f: &mut Frame<'_>| {
        if view
            .link_list_contract()
            .is_some_and(|contract| ctx.plugins.extensions.active().contains(contract))
            && let UiNode::List {
                id,
                items,
                caption,
                truncated,
            } = &view.root
        {
            f.push_id(id);
            render_list(
                f,
                items,
                caption.as_deref(),
                *truncated,
                ctx.plugins.list_intent(),
                true,
                actions,
            );
            f.pop_id();
        } else {
            render_node(f, scope, &view.root, ctx, width, actions);
        }
    };

    // Optics memo capture currently checks `optics_gfx_{image,display_list}_retain(...) != OPTICS_GFX_OK`
    // against pointer-returning functions (`libs/ui/src/core/memo.c`), flagging `OPTICS_UI_OVERFLOW_MEMORY`
    // on subtrees containing `Image` or `DisplayList` draw commands. Memoize pure widget subtrees directly;
    // media/canvas views rely on `Frame::viewport` revision damage, `optics_ui_image` O(1) quads, and `PreparedCache`.
    if meta.has_external_media {
        render_body(f);
    } else {
        f.memo("ui_view_body", version, render_body);
    }

    let after = FrameTelemetry::sample(f);
    ctx.stage
        .record_scope_metrics(scope, before, after, start.elapsed());
    f.pop_id();
    f.pop_id();
}

fn render_isolated_fallback(
    f: &mut Frame<'_>,
    scope: &str,
    view: &UiView,
    reason: &str,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let fallback = nuo_ui_view::bounded_fallback(view, nuo_ui_view::UI_VIEW_DEGRADED_BYTES);
    f.column()
        .items_stretch()
        .gap(6.0)
        .padding(10.0)
        .bg(p.layer1)
        .border(p.warning)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            f.row().items_center().gap(8.0).show(|f| {
                f.badge("Degraded", 4, false);
                f.text(reason)
                    .size(text::SMALL)
                    .color(p.warning)
                    .wrap(true)
                    .flex(1.0)
                    .show();
                if f.action("Report to AI")
                    .id("report_isolated_scope")
                    .subtle()
                    .height(22.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::ReportUiRenderIssue {
                        scope: scope.to_string(),
                        reason: reason.to_string(),
                    });
                }
                if f.action("Retry")
                    .id("retry_isolated_scope")
                    .subtle()
                    .height(22.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::RetryUiScope(scope.to_string()));
                }
            });
            if !fallback.is_empty() {
                f.text(fallback)
                    .max_width((width - 20.0).max(1.0))
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .show();
            }
        });
}

fn render_node(
    f: &mut Frame<'_>,
    scope: &str,
    node: &UiNode,
    ctx: ViewContext<'_>,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    match node {
        UiNode::Stack {
            id,
            direction,
            children,
        } => {
            f.push_id(id);
            match direction {
                StackDirection::Row => {
                    let count = children.len().max(1) as f32;
                    let width = ((width + 8.0) / count - 8.0).max(1.0);
                    f.row().gap(8.0).items_center().show(|f| {
                        for (idx, child) in children.iter().enumerate() {
                            f.push_id_int(idx as i64);
                            render_node(f, scope, child, ctx, width, actions);
                            f.pop_id();
                        }
                    });
                }
                StackDirection::Column => {
                    f.column().items_stretch().gap(6.0).show(|f| {
                        for (idx, child) in children.iter().enumerate() {
                            f.push_id_int(idx as i64);
                            render_node(f, scope, child, ctx, width, actions);
                            f.pop_id();
                        }
                    });
                }
            }
            f.pop_id();
        }
        UiNode::Section {
            id,
            title,
            subtitle,
            collapsible,
            default_open,
            children,
        } => {
            f.push_id(id);
            let key = state_key(scope, id);
            let is_open = if *collapsible {
                ctx.state.is_open(&key, *default_open)
            } else {
                true
            };
            f.column()
                .items_stretch()
                .gap(4.0)
                .padding_xy(2.0, 2.0)
                .show(|f| {
                    f.row().gap(8.0).items_center().show(|f| {
                        if *collapsible {
                            let marker = if is_open { "▾" } else { "▸" };
                            let label = format!("{marker} {title}");
                            let (resp, ()) = f
                                .row()
                                .id_label("section_toggle", &label)
                                .height(24.0)
                                .padding_xy(4.0, 0.0)
                                .gap(4.0)
                                .items_center()
                                .corner_radii(metric::RADIUS)
                                .style(
                                    Style::new()
                                        .with_bg_hover(p.hover)
                                        .with_bg_pressed(p.pressed),
                                )
                                .show(|f| {
                                    f.text(&label)
                                        .size(text::UI)
                                        .weight(530.0)
                                        .color(p.text)
                                        .show();
                                });
                            if resp.clicked {
                                actions.push(UserAction::ToggleUiNode {
                                    key: key.clone(),
                                    default_open: *default_open,
                                });
                            }
                        } else {
                            f.text(title)
                                .size(text::UI)
                                .weight(530.0)
                                .color(p.text)
                                .show();
                        }
                        if let Some(sub) = subtitle {
                            f.text(sub)
                                .size(text::SMALL)
                                .color(p.muted)
                                .wrap(true)
                                .flex(1.0)
                                .show();
                        }
                    });
                    if is_open {
                        for (idx, child) in children.iter().enumerate() {
                            f.push_id_int(idx as i64);
                            render_node(f, scope, child, ctx, width, actions);
                            f.pop_id();
                        }
                    }
                });
            f.pop_id();
        }
        UiNode::Tabs { id, tabs } => {
            f.push_id(id);
            let key = state_key(scope, id);
            f.column().items_stretch().gap(6.0).show(|f| {
                if ctx.plugins.tabs() == Tabs::Stacked {
                    for (idx, tab) in tabs.iter().enumerate() {
                        f.push_id_int(idx as i64);
                        f.text(&tab.title)
                            .size(text::UI)
                            .weight(530.0)
                            .color(p.text)
                            .wrap(true)
                            .show();
                        render_node(f, scope, &tab.content, ctx, width, actions);
                        f.pop_id();
                    }
                    return;
                }
                let active = ctx.state.active_tab(&key, tabs.len());
                f.row().gap(2.0).items_center().show(|f| {
                    for (idx, tab) in tabs.iter().enumerate() {
                        f.push_id(&tab.id);
                        f.push_id_int(idx as i64);
                        if f.item(&tab.title)
                            .id("tab_row")
                            .selected(idx == active)
                            .arrow()
                            .height(26.0)
                            .show()
                            .clicked
                            && idx != active
                        {
                            actions.push(UserAction::SelectUiTab {
                                key: key.clone(),
                                index: idx,
                            });
                        }
                        f.pop_id();
                        f.pop_id();
                    }
                });
                if let Some(tab) = tabs.get(active) {
                    f.row().height(1.0).bg(p.border_muted).show(|_| {});
                    f.push_id(&tab.id);
                    render_node(f, scope, &tab.content, ctx, width, actions);
                    f.pop_id();
                }
            });
            f.pop_id();
        }
        UiNode::Text {
            id,
            content,
            tone,
            mono,
        } => {
            f.push_id(id);
            let color = tone_color(&p, *tone);
            let mut lbl = f
                .text(content)
                .max_width(width)
                .size(text::UI)
                .color(color)
                .wrap(true);
            if *mono {
                lbl = lbl.family(FontFamily::Mono);
            }
            lbl.show();
            f.pop_id();
        }
        UiNode::Markdown { id, content } => {
            f.push_id(id);
            render_markdown_cached(f, content, width, ctx.text_scale, ctx.stage, actions);
            f.pop_id();
        }
        UiNode::Badge { id, label, tone } => {
            f.push_id(id);
            f.badge(label, badge_tone(*tone), *tone == UiTone::Muted);
            f.pop_id();
        }
        UiNode::KeyValue { id, items } => {
            f.push_id(id);
            render_key_values(f, &p, items);
            f.pop_id();
        }
        UiNode::Code {
            id,
            lang,
            content,
            start_line,
            truncated,
        } => {
            f.push_id(id);
            f.column()
                .items_stretch()
                .gap(4.0)
                .bg(p.code_bg)
                .border(p.border_muted)
                .border_width(1.0)
                .corner_radii(metric::RADIUS_LG)
                .padding(10.0)
                .show(|f| {
                    f.row().gap(8.0).items_center().show(|f| {
                        let tag = lang.as_deref().filter(|s| !s.is_empty()).unwrap_or("code");
                        f.text(tag)
                            .size(text::MICRO)
                            .family(FontFamily::Mono)
                            .color(p.faint)
                            .show();
                        if *truncated {
                            f.text("truncated")
                                .size(text::MICRO)
                                .color(p.warning)
                                .show();
                        }
                        super::flex_spacer(f);
                        if !content.is_empty()
                            && f.action("Copy")
                                .id("code_block_copy")
                                .subtle()
                                .height(22.0)
                                .show()
                                .clicked
                        {
                            actions.push(UserAction::CopyText(content.clone()));
                        }
                    });
                    let formatted = ctx.stage.numbered_code(content, *start_line);
                    f.text(&formatted)
                        .size(text::CODE)
                        .family(FontFamily::Mono)
                        .color(p.text)
                        .wrap(true)
                        .show();
                });
            f.pop_id();
        }
        UiNode::Diff { id, .. } => {
            f.push_id(id);
            diff::render(f, &p, node, ctx.plugins.diff(), width, ctx.stage);
            f.pop_id();
        }
        UiNode::Terminal {
            id,
            command,
            lines,
            exit,
            termination,
            truncated,
            note,
        } => {
            f.push_id(id);
            f.column()
                .items_stretch()
                .gap(4.0)
                .bg(p.code_bg)
                .border(p.border_muted)
                .border_width(1.0)
                .corner_radii(metric::RADIUS_LG)
                .padding(10.0)
                .show(|f| {
                    f.row().gap(8.0).items_center().show(|f| {
                        if let Some(code) = exit {
                            f.text(&format!("exit {code}"))
                                .size(text::MICRO)
                                .weight(530.0)
                                .color(if *code == 0 { p.success } else { p.danger })
                                .show();
                        }
                        if *truncated {
                            f.text("truncated")
                                .size(text::MICRO)
                                .color(p.warning)
                                .show();
                        }
                        if !command.is_empty() {
                            f.text(&format!("$ {command}"))
                                .size(text::SMALL)
                                .family(FontFamily::Mono)
                                .color(p.muted)
                                .wrap(true)
                                .flex(1.0)
                                .show();
                        }
                    });
                    for (idx, line) in lines.iter().enumerate() {
                        f.push_id_int(idx as i64);
                        f.text(&line.text)
                            .size(text::CODE)
                            .family(FontFamily::Mono)
                            .color(if line.stream == ShellStream::Err {
                                p.danger
                            } else {
                                p.text
                            })
                            .wrap(true)
                            .show();
                        f.pop_id();
                    }
                    if let Some(label) = termination_label(*termination) {
                        f.text(label)
                            .size(text::SMALL)
                            .color(p.warning)
                            .wrap(true)
                            .show();
                    }
                    if let Some(n) = note
                        && !n.is_empty()
                    {
                        f.text(n)
                            .size(text::SMALL)
                            .color(p.warning)
                            .wrap(true)
                            .show();
                    }
                });
            f.pop_id();
        }
        UiNode::Table {
            id,
            columns,
            rows,
            caption,
            truncated,
        } => {
            f.push_id(id);
            render_table(f, &p, columns, rows, caption.as_deref(), *truncated);
            f.pop_id();
        }
        UiNode::Tree {
            id,
            nodes,
            caption,
            truncated,
        } => {
            f.push_id(id);
            f.column().items_stretch().gap(3.0).show(|f| {
                if let Some(cap) = caption {
                    f.text(cap)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
                let mut ctx = TreeCtx {
                    p: &p,
                    scope,
                    tree_id: id,
                    view_state: ctx.state,
                    actions,
                };
                render_tree_nodes(f, &mut ctx, nodes, 0);
                if *truncated {
                    f.text("truncated")
                        .size(text::MICRO)
                        .color(p.warning)
                        .show();
                }
            });
            f.pop_id();
        }
        UiNode::List {
            id,
            items,
            caption,
            truncated,
        } => {
            f.push_id(id);
            render_list(
                f,
                items,
                caption.as_deref(),
                *truncated,
                ctx.plugins.list_intent(),
                false,
                actions,
            );
            f.pop_id();
        }
        UiNode::Image {
            id,
            mime,
            alt,
            bytes_len,
            data,
        } => {
            f.push_id(id);
            render_image(
                f,
                &p,
                scope,
                mime,
                alt.as_deref(),
                *bytes_len,
                data.as_deref(),
                width,
                ctx.stage,
            );
            f.pop_id();
        }
        UiNode::Progress {
            id,
            message,
            current,
            total,
        } => {
            f.push_id(id);
            render_progress(f, &p, message, *current, *total);
            f.pop_id();
        }
        UiNode::Canvas {
            id,
            width: canvas_w,
            height: canvas_h,
            title,
            description,
            ops,
        } => {
            f.push_id(id);
            render_canvas(
                f,
                &p,
                scope,
                *canvas_w,
                *canvas_h,
                title.as_deref(),
                description.as_deref(),
                ops,
                width,
                ctx,
                actions,
            );
            f.pop_id();
        }
        UiNode::Unknown => {} // handled before node dispatch
    }
}

fn render_key_values(f: &mut Frame<'_>, p: &Palette, items: &[UiKeyValue]) {
    f.column().items_stretch().gap(4.0).show(|f| {
        for (idx, item) in items.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.row().items_start().gap(40.0).show(|f| {
                f.text(&item.key)
                    .size(text::SMALL)
                    .color(p.faint)
                    .width(96.0)
                    .show();
                let color = tone_color(p, item.tone);
                let mut lbl = f
                    .text(&item.value)
                    .size(text::SMALL)
                    .color(color)
                    .wrap(true);
                if item.mono {
                    lbl = lbl.family(FontFamily::Mono);
                }
                lbl.show();
            });
            f.pop_id();
        }
    });
}

fn render_table(
    f: &mut Frame<'_>,
    p: &Palette,
    columns: &[String],
    rows: &[Vec<String>],
    caption: Option<&str>,
    truncated: bool,
) {
    f.column()
        .items_stretch()
        .gap(4.0)
        .padding(8.0)
        .bg(p.layer1)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            if let Some(cap) = caption {
                f.text(cap)
                    .size(text::SMALL)
                    .color(p.muted)
                    .wrap(true)
                    .show();
            }
            let col_count = columns
                .len()
                .max(rows.iter().map(Vec::len).max().unwrap_or(0));
            if col_count > 0 {
                f.grid(col_count as u32).gap(12.0).row_gap(5.0).show(|f| {
                    if !columns.is_empty() {
                        for c_idx in 0..col_count {
                            f.push_id_int(c_idx as i64);
                            let header = columns.get(c_idx).map(String::as_str).unwrap_or("");
                            f.text(header)
                                .size(text::SMALL)
                                .weight(530.0)
                                .color(p.muted)
                                .wrap(true)
                                .show();
                            f.pop_id();
                        }
                    }
                    for (r_idx, row) in rows.iter().enumerate() {
                        f.push_id_int(((r_idx + 1) * 1024) as i64);
                        for c_idx in 0..col_count {
                            f.push_id_int(c_idx as i64);
                            let cell = row.get(c_idx).map(String::as_str).unwrap_or("");
                            f.text(cell)
                                .size(text::SMALL)
                                .color(p.text)
                                .wrap(true)
                                .show();
                            f.pop_id();
                        }
                        f.pop_id();
                    }
                });
            }
            if truncated {
                f.text("truncated")
                    .size(text::MICRO)
                    .color(p.warning)
                    .show();
            }
        });
}

struct TreeCtx<'a> {
    p: &'a Palette,
    scope: &'a str,
    tree_id: &'a str,
    view_state: &'a UiViewState,
    actions: &'a mut Vec<UserAction>,
}

fn render_tree_nodes(f: &mut Frame<'_>, ctx: &mut TreeCtx<'_>, nodes: &[UiTreeNode], depth: usize) {
    let indent = "  ".repeat(depth);
    for (idx, node) in nodes.iter().enumerate() {
        f.push_id(&node.id);
        f.push_id_int(idx as i64);
        let key = state_key(ctx.scope, &format!("{}::{}", ctx.tree_id, node.id));
        if node.children.is_empty() {
            let line = match &node.detail {
                Some(d) if !d.is_empty() => format!("{indent}• {} — {d}", node.label),
                _ => format!("{indent}• {}", node.label),
            };
            f.text(&line)
                .size(text::SMALL)
                .color(tone_color(ctx.p, node.tone))
                .wrap(true)
                .show();
        } else {
            let is_open = ctx.view_state.is_open(&key, true);
            let marker = if is_open { "▾" } else { "▸" };
            let label = match &node.detail {
                Some(d) if !d.is_empty() => format!("{indent}{marker} {} — {d}", node.label),
                _ => format!("{indent}{marker} {}", node.label),
            };
            let (resp, ()) = f
                .row()
                .id_label("tree_toggle", &label)
                .height(24.0)
                .padding_xy(4.0, 0.0)
                .items_center()
                .corner_radii(metric::RADIUS)
                .style(
                    Style::new()
                        .with_bg_hover(ctx.p.hover)
                        .with_bg_pressed(ctx.p.pressed),
                )
                .show(|f| {
                    f.text(&label)
                        .size(text::SMALL)
                        .color(tone_color(ctx.p, node.tone))
                        .show();
                });
            if resp.clicked {
                ctx.actions.push(UserAction::ToggleUiNode {
                    key: key.clone(),
                    default_open: true,
                });
            }
            if is_open {
                render_tree_nodes(f, ctx, &node.children, depth + 1);
            }
        }
        f.pop_id();
        f.pop_id();
    }
}

fn termination_label(termination: ShellTermination) -> Option<&'static str> {
    match termination {
        ShellTermination::Exited => None,
        ShellTermination::IdleBlocked => Some("terminated — idle timeout"),
        ShellTermination::InteractiveBlocked => Some("not started — command asks for input"),
        ShellTermination::InputUnanswered => Some("terminated — input prompt unanswered"),
        ShellTermination::Detached => Some("moved to background — still running"),
        ShellTermination::Timeout => Some("terminated — timed out"),
        ShellTermination::Cancelled => Some("terminated — cancelled"),
        ShellTermination::StreamGuard => Some("terminated — output limit reached"),
    }
}

fn intent_payload(intent: &UiIntent) -> (&'static str, std::borrow::Cow<'_, str>) {
    match intent {
        UiIntent::OpenUrl { url } => ("Copy URL", url.as_str().into()),
        UiIntent::OpenFile { path, line: None } => ("Copy path", path.as_str().into()),
        UiIntent::OpenFile {
            path,
            line: Some(line),
        } => ("Copy path", format!("{path}:{line}").into()),
        UiIntent::Copy { text } => ("Copy", text.as_str().into()),
    }
}

fn render_list(
    f: &mut Frame<'_>,
    items: &[UiListItem],
    caption: Option<&str>,
    truncated: bool,
    list_intent: ListIntent,
    cards: bool,
    actions: &mut Vec<UserAction>,
) {
    let p = &theme::palette(f);
    f.column().items_stretch().gap(4.0).show(|f| {
        if let Some(cap) = caption {
            f.text(cap)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
        }
        for (idx, item) in items.iter().enumerate() {
            f.push_id_int(idx as i64);
            let row = f.column().items_stretch();
            let row = if cards {
                row.gap(6.0)
                    .padding(10.0)
                    .bg(p.layer1)
                    .border(p.border_muted)
                    .border_width(1.0)
                    .corner_radii(metric::RADIUS_LG)
            } else {
                row.gap(1.0)
            };
            row.show(|f| {
                f.row().items_start().gap(6.0).show(|f| {
                    let rank;
                    let prefix = match item.checked {
                        None if cards => {
                            rank = format!("#{}", idx + 1);
                            &rank
                        }
                        Some(true) => "[x]",
                        Some(false) => "[ ]",
                        None => "•",
                    };
                    f.text(prefix)
                        .size(text::SMALL)
                        .family(FontFamily::Mono)
                        .color(if item.checked == Some(true) {
                            p.success
                        } else {
                            p.faint
                        })
                        .show();
                    if let Some(badge) = &item.badge {
                        f.badge(badge, badge_tone(item.tone), true);
                    }
                    f.text(&item.label)
                        .size(text::UI)
                        .color(tone_color(p, item.tone))
                        .wrap(true)
                        .flex(1.0)
                        .show();
                    if list_intent == ListIntent::Copy
                        && let Some(intent) = &item.intent
                    {
                        let (btn_label, payload) = intent_payload(intent);
                        if f.action(btn_label)
                            .id("list_item_intent")
                            .subtle()
                            .height(20.0)
                            .show()
                            .clicked
                        {
                            actions.push(UserAction::CopyText(payload.into_owned()));
                        }
                    }
                });
                if list_intent == ListIntent::Inline
                    && let Some(intent) = &item.intent
                {
                    let (_, target) = intent_payload(intent);
                    let target = target.as_ref();
                    if item.label != target && item.detail.as_deref() != Some(target) {
                        f.text(target)
                            .size(text::SMALL)
                            .color(p.muted)
                            .wrap(true)
                            .show();
                    }
                }
                if let Some(detail) = &item.detail {
                    f.text(detail)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
            });
            f.pop_id();
        }
        if truncated {
            f.text("truncated")
                .size(text::MICRO)
                .color(p.warning)
                .show();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_image(
    f: &mut Frame<'_>,
    p: &Palette,
    scope: &str,
    mime: &str,
    alt: Option<&str>,
    bytes_len: Option<usize>,
    data: Option<&str>,
    width: f32,
    stage: &ViewStage,
) {
    let inner_w = (width - 20.0).max(1.0);
    f.column()
        .items_stretch()
        .gap(6.0)
        .padding_xy(10.0, 8.0)
        .bg(p.code_bg)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            let mut status_note: Option<&str> = None;
            if let Some(encoded) = data.filter(|s| !s.is_empty()) {
                match stage.paint_embedded_image(f, scope, mime, encoded, inner_w, 360.0) {
                    TextureState::Ready => {}
                    TextureState::Pending => status_note = Some("decoding image…"),
                    TextureState::Failed(reason) => status_note = Some(reason),
                    TextureState::Unsupported => {}
                }
            }
            f.row().items_center().gap(8.0).show(|f| {
                f.badge(mime, 1, false);
                if let Some(bytes) = bytes_len {
                    f.text(&format!("{bytes} B"))
                        .size(text::MICRO)
                        .family(FontFamily::Mono)
                        .color(p.faint)
                        .show();
                }
                if let Some(note) = status_note {
                    f.text(note).size(text::MICRO).color(p.muted).show();
                }
                if let Some(alt) = alt
                    && !alt.is_empty()
                {
                    f.text(alt)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .flex(1.0)
                        .show();
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_canvas(
    f: &mut Frame<'_>,
    p: &Palette,
    scope: &str,
    canvas_w: u32,
    canvas_h: u32,
    title: Option<&str>,
    description: Option<&str>,
    ops: &[UiCanvasOp],
    width: f32,
    ctx: ViewContext<'_>,
    actions: &mut Vec<UserAction>,
) {
    let inner_w = (width - 20.0).max(1.0);
    let (stage_w, stage_h) = fit_stage_size(canvas_w, canvas_h, inner_w);
    let palette = CanvasPalette::from_palette(p);
    let prepared = ctx.stage.prepare_canvas(
        scope,
        canvas_w,
        canvas_h,
        ops,
        palette,
        stage_w,
        stage_h,
        f.scale(),
    );

    f.column()
        .items_stretch()
        .gap(6.0)
        .padding(10.0)
        .bg(p.layer1)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            if title.is_some() || description.is_some() {
                f.row().items_center().gap(8.0).show(|f| {
                    if let Some(t) = title
                        && !t.is_empty()
                    {
                        f.text(t)
                            .size(text::UI)
                            .weight(530.0)
                            .color(p.text)
                            .wrap(true)
                            .flex(1.0)
                            .show();
                    }
                    f.text(&format!("{canvas_w}×{canvas_h}"))
                        .size(text::MICRO)
                        .family(FontFamily::Mono)
                        .color(p.faint)
                        .show();
                });
                if let Some(desc) = description
                    && !desc.is_empty()
                {
                    f.text(desc)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
            }

            f.stack()
                .width(stage_w)
                .height(stage_h)
                .corner_radii(metric::RADIUS)
                .bg(p.bg_base)
                .border(p.border_muted)
                .border_width(1.0)
                .show(|f| {
                    match &prepared {
                        CanvasStageState::Vector { list, revision } => {
                            f.viewport("canvas_viewport", Some(list), *revision)
                                .size(stage_w, stage_h)
                                .corner_radii(metric::RADIUS)
                                .show();
                        }
                        CanvasStageState::RasterReady { key } => {
                            let _ = ctx.stage.paint_raster_texture(
                                f,
                                *key,
                                stage_w,
                                stage_h,
                                metric::RADIUS,
                            );
                        }
                        CanvasStageState::Pending => {
                            f.centered(stage_w, stage_h, |f| {
                                f.text("Preparing canvas…")
                                    .size(text::SMALL)
                                    .color(p.faint)
                                    .show();
                            });
                        }
                        CanvasStageState::Failed(reason) => {
                            f.centered(stage_w, stage_h, |f| {
                                f.column().items_center().gap(6.0).show(|f| {
                                    f.text(reason)
                                        .size(text::SMALL)
                                        .color(p.warning)
                                        .max_width((stage_w - 16.0).max(1.0))
                                        .wrap(true)
                                        .show();
                                    if f.action("Report to AI")
                                        .id("report_canvas_failure")
                                        .subtle()
                                        .height(22.0)
                                        .show()
                                        .clicked
                                    {
                                        actions.push(UserAction::ReportUiRenderIssue {
                                            scope: scope.to_string(),
                                            reason: (*reason).to_string(),
                                        });
                                    }
                                });
                            });
                        }
                    }
                    if !matches!(prepared, CanvasStageState::Failed(_)) {
                        render_labels(
                            f,
                            (stage_w, stage_h),
                            (canvas_w, canvas_h),
                            ops,
                            palette,
                            ctx.text_scale,
                        );
                    }
                });
        });
}

fn render_progress(
    f: &mut Frame<'_>,
    p: &Palette,
    message: &str,
    current: Option<u64>,
    total: Option<u64>,
) {
    f.row()
        .items_center()
        .gap(8.0)
        .padding_xy(10.0, 6.0)
        .bg(p.layer1)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            if let (Some(cur), Some(tot)) = (current, total)
                && tot > 0
            {
                let pct = (cur.saturating_mul(100) / tot).min(100);
                f.badge(&format!("{pct}%"), 1, false);
                f.text(&format!("{cur}/{tot}"))
                    .size(text::MICRO)
                    .family(FontFamily::Mono)
                    .color(p.faint)
                    .show();
            }
            if !message.is_empty() {
                f.text(message)
                    .size(text::SMALL)
                    .color(p.text)
                    .wrap(true)
                    .flex(1.0)
                    .show();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_ui_view::{PatchOp, UI_VIEW_SCHEMA_VERSION, UiTab, UiTerminalLine};
    use optics_app::ui::{Input, Ui};

    #[test]
    fn headless_renders_all_ui_view_primitives() {
        let mut ui = Ui::headless().expect("headless optics ui");
        let input = Input::default();
        let mut view_state = UiViewState::default();
        view_state.select_tab("call-1::tabs".into(), 1);
        view_state.toggle_open("call-1::sec".into(), true);

        let view = UiView::new(
            UiNode::column(
                "root",
                vec![
                    UiNode::row(
                        "badges",
                        vec![
                            UiNode::badge("b1", "OK", UiTone::Success),
                            UiNode::text("t1", "Summary text"),
                        ],
                    ),
                    UiNode::Section {
                        id: "sec".into(),
                        title: "Details".into(),
                        subtitle: Some("collapsible".into()),
                        collapsible: true,
                        default_open: true,
                        children: vec![UiNode::text("inner", "hidden when collapsed")],
                    },
                    UiNode::key_value("kv", vec![UiKeyValue::new("Target", "src/main.rs").mono()]),
                    UiNode::code("code", Some("rust".into()), "fn main() {}", Some(1)),
                    UiNode::Diff {
                        id: "diff".into(),
                        path: "src/lib.rs".into(),
                        op: PatchOp::Edit,
                        old: "let a = 1;\nlet b = 2;\nlet c = 3;\n".into(),
                        new: "let a = 1;\nlet b = 20;\nlet c = 3;\nlet d = 4;\n".into(),
                        start_line: 10,
                        warnings: vec!["trailing space".into()],
                    },
                    UiNode::Terminal {
                        id: "term".into(),
                        command: "cargo test".into(),
                        lines: vec![
                            UiTerminalLine {
                                stream: ShellStream::Out,
                                text: "test ok".into(),
                            },
                            UiTerminalLine {
                                stream: ShellStream::Err,
                                text: "warning".into(),
                            },
                        ],
                        exit: Some(0),
                        termination: Default::default(),
                        truncated: false,
                        note: None,
                    },
                    UiNode::table(
                        "tbl",
                        vec!["Col A".into(), "Col B".into()],
                        vec![vec!["1".into(), "2".into()]],
                    ),
                    UiNode::Tree {
                        id: "tree".into(),
                        nodes: vec![
                            UiTreeNode::new("n1", "src")
                                .with_children(vec![UiTreeNode::new("n2", "main.rs")]),
                        ],
                        caption: Some("Files".into()),
                        truncated: false,
                    },
                    UiNode::list(
                        "list",
                        vec![
                            UiListItem::new("First")
                                .with_badge("tag")
                                .with_checked(true)
                                .with_detail("details"),
                        ],
                    ),
                    UiNode::Tabs {
                        id: "tabs".into(),
                        tabs: vec![
                            UiTab {
                                id: "tab1".into(),
                                title: "Overview".into(),
                                content: UiNode::markdown("md", "# Title\n- item"),
                            },
                            UiTab {
                                id: "tab2".into(),
                                title: "Raw".into(),
                                content: UiNode::text("raw", "second tab body"),
                            },
                        ],
                    },
                ],
            ),
            "fallback text",
        );

        let stage = ViewStage::default();
        let mut actions = Vec::new();
        ui.frame(&input, |f| {
            render(
                f,
                "call-1",
                &view,
                ViewContext {
                    text_scale: 1.0,
                    state: &view_state,
                    plugins: &DesktopPlugins::default(),
                    stage: &stage,
                },
                640.0,
                &mut actions,
            );
        });
        assert!(actions.is_empty());
    }

    #[test]
    fn conformance_fixtures_render_headlessly() {
        let mut ui = Ui::headless().expect("headless optics ui");
        let input = Input::default();
        let view_state = UiViewState::default();
        let stage = ViewStage::default();
        for raw in nuo_ui_view::CONFORMANCE_FIXTURES {
            let view: UiView = serde_json::from_str(raw).expect("fixture parses");
            assert!(view.is_valid(), "conformance fixture must satisfy limits");
            let mut actions = Vec::new();
            ui.frame(&input, |f| {
                render(
                    f,
                    "fixture",
                    &view,
                    ViewContext {
                        text_scale: 1.0,
                        state: &view_state,
                        plugins: &DesktopPlugins::default(),
                        stage: &stage,
                    },
                    640.0,
                    &mut actions,
                );
            });
            assert!(actions.is_empty());
        }
        // Let background canvas encoding settle and verify zero overflow on second frame.
        stage.flush_for_test();
        for raw in nuo_ui_view::CONFORMANCE_FIXTURES {
            let view: UiView = serde_json::from_str(raw).expect("fixture parses");
            let mut actions = Vec::new();
            ui.frame(&input, |f| {
                render(
                    f,
                    "fixture",
                    &view,
                    ViewContext {
                        text_scale: 1.0,
                        state: &view_state,
                        plugins: &DesktopPlugins::default(),
                        stage: &stage,
                    },
                    640.0,
                    &mut actions,
                );
            });
            assert!(actions.is_empty());
            assert!(ui.stats().overflow.is_empty());
            assert_eq!(ui.stats().duplicate_count, 0);
        }
    }

    fn render_snapshot(
        view: &UiView,
        plugins: &DesktopPlugins,
        width: f32,
    ) -> Vec<optics_app::ui::A11yNode> {
        let mut ui = Ui::headless().unwrap();
        let mut actions = Vec::new();
        let state = UiViewState::default();
        let stage = ViewStage::default();
        ui.frame(&Input::new((width, 900.0), 1.0 / 60.0), |f| {
            render(
                f,
                "call",
                view,
                ViewContext {
                    text_scale: 1.0,
                    state: &state,
                    plugins,
                    stage: &stage,
                },
                width,
                &mut actions,
            );
        });
        assert!(actions.is_empty());
        assert!(ui.stats().overflow.is_empty());
        assert_eq!(ui.stats().duplicate_count, 0);
        ui.snapshot().unwrap().accessibility_nodes()
    }

    #[test]
    #[ignore = "requires NUO_TEST_CLIENT_EVIDENCE from the installed review workflow"]
    fn installed_report_is_readable_without_actions() {
        let capture = crate::ui::tests::installed_capture("view.json");
        let mut view: UiView = serde_json::from_value(capture).unwrap();
        assert!(view.is_valid());
        assert_eq!(view.fallback, "Draft retained");
        let names = |view: &UiView, width| {
            render_snapshot(view, &DesktopPlugins::default(), width)
                .into_iter()
                .filter_map(|node| node.name)
                .collect::<Vec<_>>()
        };
        for width in [330., 700.] {
            assert_eq!(names(&view, width), ["Draft retained"]);
        }
        // The real report has identical text and fallback. Distinguish the
        // two paths before simulating an unsupported schema or node.
        view.fallback = "Plain review".into();
        assert_eq!(names(&view, 330.), ["Draft retained"]);
        view.version = UI_VIEW_SCHEMA_VERSION + 1;
        assert_eq!(names(&view, 330.), ["Plain review"]);
        view.version = UI_VIEW_SCHEMA_VERSION;
        view.root = UiNode::Unknown;
        assert_eq!(names(&view, 700.), ["Plain review"]);
    }

    #[test]
    fn an_unknown_child_or_schema_falls_back_once_without_actions() {
        let mut future = UiView::new(
            UiNode::text("known", "cannot assume same semantics"),
            "plain",
        );
        future.version = UI_VIEW_SCHEMA_VERSION + 1;
        let mixed = UiView::new(
            UiNode::column(
                "root",
                vec![
                    UiNode::text("known", "do not render"),
                    UiNode::Unknown,
                    UiNode::Unknown,
                ],
            ),
            "plain",
        );
        for view in [future, mixed] {
            let names: Vec<_> = render_snapshot(&view, &DesktopPlugins::default(), 700.0)
                .into_iter()
                .filter_map(|node| node.name)
                .collect();
            assert_eq!(names, ["plain"]);
        }
    }

    #[test]
    fn link_cards_require_the_exact_contract() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("links.json"),r#"{"schema_version":1,"host":"desktop","host_api":1,"id":"links","version":1,"contract":"web.search@1","renderer":"link_cards"}"#).unwrap();
        let mut plugins = DesktopPlugins::default();
        plugins.extensions = nuo_host::extensions::Registry::load(
            root.path(),
            crate::platform::plugins::EXTENSION_HOST,
        );
        let mut view: UiView = serde_json::from_str(nuo_ui_view::LINK_LIST_FIXTURE).unwrap();
        for (version, cards) in [("web.search@1", true), ("web.search@2", false)] {
            view.contract = Some(version.into());
            let nodes = render_snapshot(&view, &plugins, 340.);
            assert_eq!(nodes.iter().any(|n| n.name.as_deref() == Some("#1")), cards);
            assert!(nodes.iter().any(|n| n.name.as_deref() == Some("Example")));
        }
    }

    #[test]
    fn desktop_plugin_changes_nested_widgets_without_altering_view_data() {
        let root = tempfile::tempdir().unwrap();
        let _guard = crate::platform::paths::TestDesktopPathsGuard::install(root.path());
        let dir = crate::platform::paths::get().config_dir.join("plugins");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("review.json"),
            include_str!("../../examples/plugins/review.json"),
        )
        .unwrap();
        let review = DesktopPlugins::load();
        let fallback = DesktopPlugins::default();
        let view = UiView::new(
            UiNode::column(
                "root",
                vec![
                    UiNode::Tabs {
                        id: "tabs".into(),
                        tabs: vec![
                            UiTab {
                                id: "one".into(),
                                title: "One".into(),
                                content: UiNode::text("foo", "First"),
                            },
                            UiTab {
                                id: "two".into(),
                                title: "Two".into(),
                                content: UiNode::text("bar", "Second"),
                            },
                        ],
                    },
                    UiNode::list(
                        "list",
                        vec![UiListItem::new("File").with_intent(UiIntent::OpenFile {
                            path: "src/lib.rs".into(),
                            line: Some(9),
                        })],
                    ),
                    UiNode::Diff {
                        id: "diff".into(),
                        path: "a.rs".into(),
                        op: PatchOp::Edit,
                        old: "before".into(),
                        new: "after".into(),
                        start_line: 1,
                        warnings: vec![],
                    },
                ],
            ),
            "plain",
        );
        for (plugins, width, stacked, split) in [
            (&fallback, 700., false, false),
            (&review, 700., true, true),
            (&review, 340., true, false),
        ] {
            let nodes = render_snapshot(&view, plugins, width);
            let find = |name: &str| nodes.iter().find(|n| n.name.as_deref() == Some(name));
            assert!(find("First").is_some());
            assert_eq!(find("Second").is_some(), stacked);
            assert_eq!(find("Copy path").is_none(), stacked);
            assert_eq!(find("src/lib.rs:9").is_some(), stacked);
            let left = find("- before").unwrap().bounds;
            let right = find("+ after").unwrap().bounds;
            assert_eq!(left.y == right.y && left.x < right.x, split);
        }
    }

    #[test]
    fn workflow_structured_report_renders_conclusions_evidence_and_diagnostics() {
        use nuo_protocol::plugin::report::{
            Conclusion, EvidenceRecord, EvidenceStatus, ReceiptStatus, ReportDiagnostic,
            WORKFLOW_REPORT_VERSION, WorkflowReport,
        };
        use nuo_protocol::plugin::runtime::WorkflowOutcome;

        let report = WorkflowReport {
            version: WORKFLOW_REPORT_VERSION,
            cycle: 2,
            deferred: false,
            review_required: false,
            milestone: Some("version".into()),
            summary: Some("Two independent publishers confirmed 1.85.0.".into()),
            conclusions: vec![Conclusion {
                key: "version".into(),
                value: Some("1.85.0".into()),
                status: EvidenceStatus::Verified,
                changed: true,
                evidence_cycle: 2,
                reason: None,
                evidence: vec![
                    EvidenceRecord {
                        source: "docs".into(),
                        publisher: Some("one".into()),
                        url: "https://one.example/release".into(),
                        quote: Some("1.85.0".into()),
                        quote_verified: true,
                        receipt_status: ReceiptStatus::Confirmed,
                        receipt_digest: Some("a".repeat(64)),
                        observed_at: 1_700_000_100,
                        reason: None,
                        owner_only: false,
                    },
                    EvidenceRecord {
                        source: "index".into(),
                        publisher: Some("two".into()),
                        url: "https://two.example/index".into(),
                        quote: Some("1.85.0".into()),
                        quote_verified: true,
                        receipt_status: ReceiptStatus::Confirmed,
                        receipt_digest: Some("b".repeat(64)),
                        observed_at: 1_700_000_101,
                        reason: None,
                        owner_only: false,
                    },
                ],
                owner_only: false,
            }],
            diagnostics: vec![ReportDiagnostic {
                status: EvidenceStatus::Truncated,
                reason: "truncated".into(),
                key: None,
                source: Some("extra".into()),
                publisher: Some("three".into()),
                url: Some("https://three.example/long".into()),
                receipt_status: Some(ReceiptStatus::Truncated),
                observed_at: Some(1_700_000_102),
                owner_only: false,
            }],
        };
        let view = report.to_ui_view(
            "survey",
            serde_json::from_value(serde_json::json!("2023-11-14T22:15:20Z")).ok(),
            Some(WorkflowOutcome::Succeeded),
        );
        let nodes = render_snapshot(&view, &DesktopPlugins::default(), 560.0);
        let text_nodes: Vec<&str> = nodes.iter().filter_map(|n| n.name.as_deref()).collect();
        for expected in [
            "verified",
            "version = 1.85.0",
            "docs (one)",
            "index (two)",
            "truncated",
        ] {
            assert!(
                text_nodes.iter().any(|t| t.contains(expected)),
                "Desktop UI missing {expected} in {text_nodes:?}"
            );
            assert!(
                view.fallback.contains(expected),
                "CLI fallback missing {expected} in:\n{}",
                view.fallback
            );
        }
    }
}
