//! Universal, tool-agnostic [`UiView`] renderer for `optics-ui` ([ADR-0021]).
//!
//! Translates any pure-data [`UiView`] emitted by a Tool Plugin into compact
//! OpenCode-aligned native `optics-ui` widgets with zero tool-name hardcoding,
//! zero WebViews, stateful sections/trees/tabs, semantic colors, and full
//! `optics_ui::Ui::headless()` testability.

use nuo_protocol::{
    PatchOp, ShellStream, StackDirection, UiKeyValue, UiListItem, UiNode, UiTone, UiTreeNode,
    UiView,
};
use optics_ui::{Align, Color, FontFamily, Frame, Style};

use crate::state::UserAction;
use crate::state::session_view::UiViewState;
use crate::ui::layout::{metric, text};
use crate::ui::markdown::render_markdown;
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

/// Render a declarative [`UiView`] into `f`, reading ephemeral open/tab state
/// from `view_state` under `scope` (typically the owning tool card's call id).
pub fn render(
    f: &mut Frame<'_>,
    scope: &str,
    view: &UiView,
    view_state: &UiViewState,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    f.push_id("ui_view");
    render_node(
        f,
        scope,
        &view.root,
        &view.fallback,
        view_state,
        width,
        actions,
    );
    f.pop_id();
}

fn render_node(
    f: &mut Frame<'_>,
    scope: &str,
    node: &UiNode,
    fallback: &str,
    view_state: &UiViewState,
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
                            render_node(f, scope, child, fallback, view_state, width, actions);
                            f.pop_id();
                        }
                    });
                }
                StackDirection::Column => {
                    f.column().cross(Align::Stretch).gap(6.0).show(|f| {
                        for (idx, child) in children.iter().enumerate() {
                            f.push_id_int(idx as i64);
                            render_node(f, scope, child, fallback, view_state, width, actions);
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
                view_state.is_open(&key, *default_open)
            } else {
                true
            };
            f.column()
                .cross(Align::Stretch)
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
                            render_node(f, scope, child, fallback, view_state, width, actions);
                            f.pop_id();
                        }
                    }
                });
            f.pop_id();
        }
        UiNode::Tabs { id, tabs } => {
            f.push_id(id);
            let key = state_key(scope, id);
            let active = view_state.active_tab(&key, tabs.len());
            f.column().cross(Align::Stretch).gap(6.0).show(|f| {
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
                    render_node(f, scope, &tab.content, fallback, view_state, width, actions);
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
            render_markdown(f, content, width, actions);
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
                .cross(Align::Stretch)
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
                    let formatted = format_numbered_lines(content, *start_line);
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
            render_diff(f, &p, node);
            f.pop_id();
        }
        UiNode::Terminal {
            id,
            command,
            lines,
            exit,
            truncated,
            note,
        } => {
            f.push_id(id);
            f.column()
                .cross(Align::Stretch)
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
            f.column().cross(Align::Stretch).gap(3.0).show(|f| {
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
                    view_state,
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
            render_list(f, &p, items, caption.as_deref(), *truncated);
            f.pop_id();
        }
        UiNode::Unknown => {
            f.push_id("unknown_fallback");
            f.column().cross(Align::Stretch).gap(4.0).show(|f| {
                f.text("Unsupported view node")
                    .size(text::SMALL)
                    .color(p.warning)
                    .show();
                if !fallback.is_empty() {
                    f.text(fallback)
                        .family(FontFamily::Mono)
                        .size(text::SMALL)
                        .color(p.muted)
                        .wrap(true)
                        .show();
                }
            });
            f.pop_id();
        }
    }
}

fn render_key_values(f: &mut Frame<'_>, p: &Palette, items: &[UiKeyValue]) {
    f.column().cross(Align::Stretch).gap(4.0).show(|f| {
        for (idx, item) in items.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.row().cross(Align::Start).gap(40.0).show(|f| {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Context,
    Remove,
    Add,
}

fn render_diff(f: &mut Frame<'_>, p: &Palette, node: &UiNode) {
    let UiNode::Diff {
        path,
        op,
        old,
        new,
        start_line,
        warnings,
        ..
    } = node
    else {
        return;
    };
    let start_line = *start_line;
    let (op_label, op_color) = match op {
        PatchOp::Create => ("A", p.success),
        PatchOp::Edit => ("M", p.accent),
        PatchOp::Delete => ("D", p.danger),
    };
    let diff_lines = compute_line_diff(old, new);
    let added = diff_lines
        .iter()
        .filter(|(kind, _)| *kind == DiffKind::Add)
        .count();
    let removed = diff_lines
        .iter()
        .filter(|(kind, _)| *kind == DiffKind::Remove)
        .count();
    f.column()
        .cross(Align::Stretch)
        .bg(p.code_bg)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            f.row()
                .items_center()
                .gap(8.0)
                .padding_xy(10.0, 6.0)
                .show(|f| {
                    f.text(op_label)
                        .size(text::MICRO)
                        .weight(530.0)
                        .family(FontFamily::Mono)
                        .color(op_color)
                        .show();
                    let loc = if start_line > 0 {
                        format!("{path}:{start_line}")
                    } else {
                        path.to_string()
                    };
                    f.text(&loc)
                        .size(text::SMALL)
                        .family(FontFamily::Mono)
                        .color(p.muted)
                        .ellipsis()
                        .flex(1.0)
                        .show();
                    f.text(&format!("+{added}"))
                        .size(text::MICRO)
                        .family(FontFamily::Mono)
                        .color(p.success)
                        .show();
                    f.text(&format!("-{removed}"))
                        .size(text::MICRO)
                        .family(FontFamily::Mono)
                        .color(p.danger)
                        .show();
                });
            f.row().height(1.0).bg(p.border_muted).show(|_| {});
            for (idx, (kind, line)) in diff_lines.iter().enumerate() {
                f.push_id_int(idx as i64);
                let (prefix, fg, bg) = match kind {
                    DiffKind::Context => ("  ", p.muted, Color::TRANSPARENT),
                    DiffKind::Remove => ("- ", p.danger, p.danger.with_alpha(24)),
                    DiffKind::Add => ("+ ", p.success, p.success.with_alpha(24)),
                };
                f.row()
                    .cross(Align::Stretch)
                    .bg(bg)
                    .padding_xy(10.0, 1.0)
                    .show(|f| {
                        f.text(&format!("{prefix}{line}"))
                            .size(text::CODE)
                            .family(FontFamily::Mono)
                            .color(fg)
                            .wrap(true)
                            .show();
                    });
                f.pop_id();
            }
            for (idx, w) in warnings.iter().enumerate() {
                f.push_id_int(idx as i64);
                f.row().padding_xy(10.0, 4.0).show(|f| {
                    f.text(&format!("warning: {w}"))
                        .size(text::SMALL)
                        .color(p.warning)
                        .wrap(true)
                        .show();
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
        .cross(Align::Stretch)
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

fn render_list(
    f: &mut Frame<'_>,
    p: &Palette,
    items: &[UiListItem],
    caption: Option<&str>,
    truncated: bool,
) {
    f.column().cross(Align::Stretch).gap(4.0).show(|f| {
        if let Some(cap) = caption {
            f.text(cap)
                .size(text::SMALL)
                .color(p.muted)
                .wrap(true)
                .show();
        }
        for (idx, item) in items.iter().enumerate() {
            f.push_id_int(idx as i64);
            f.column().cross(Align::Stretch).gap(1.0).show(|f| {
                f.row().cross(Align::Start).gap(6.0).show(|f| {
                    let prefix = match item.checked {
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
                });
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

fn format_numbered_lines(content: &str, start_line: Option<usize>) -> String {
    let Some(base) = start_line else {
        return content.to_string();
    };
    let start = base.max(1);
    content
        .lines()
        .enumerate()
        .map(|(i, line)| format!("{:>4} │ {line}", start + i))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Exact LCS line diff (bounded for huge files so UI frames stay O(1) ms).
fn compute_line_diff<'a>(old: &'a str, new: &'a str) -> Vec<(DiffKind, &'a str)> {
    if old.is_empty() && !new.is_empty() {
        return new.lines().map(|l| (DiffKind::Add, l)).collect();
    }
    if new.is_empty() && !old.is_empty() {
        return old.lines().map(|l| (DiffKind::Remove, l)).collect();
    }
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let m = a.len();
    let n = b.len();

    if m.saturating_mul(n) > 160_000 {
        let mut prefix = 0;
        while prefix < m && prefix < n && a[prefix] == b[prefix] {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < (m - prefix)
            && suffix < (n - prefix)
            && a[m - 1 - suffix] == b[n - 1 - suffix]
        {
            suffix += 1;
        }
        let mut out = Vec::new();
        for line in &a[prefix.saturating_sub(2)..prefix] {
            out.push((DiffKind::Context, *line));
        }
        for line in &a[prefix..m - suffix] {
            out.push((DiffKind::Remove, *line));
        }
        for line in &b[prefix..n - suffix] {
            out.push((DiffKind::Add, *line));
        }
        for line in &a[m - suffix..(m - suffix + 2).min(m)] {
            out.push((DiffKind::Context, *line));
        }
        return out;
    }

    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::with_capacity(m + n);
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if a[i] == b[j] {
            out.push((DiffKind::Context, a[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push((DiffKind::Remove, a[i]));
            i += 1;
        } else {
            out.push((DiffKind::Add, b[j]));
            j += 1;
        }
    }
    while i < m {
        out.push((DiffKind::Remove, a[i]));
        i += 1;
    }
    while j < n {
        out.push((DiffKind::Add, b[j]));
        j += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::{UiTab, UiTerminalLine};
    use optics_ui::{Input, Ui};

    #[test]
    fn headless_renders_all_ui_view_primitives_and_unknown_fallback() {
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
                    UiNode::Unknown,
                ],
            ),
            "fallback text",
        );

        let mut actions = Vec::new();
        ui.frame(&input, |f| {
            render(f, "call-1", &view, &view_state, 640.0, &mut actions);
        });
        assert!(actions.is_empty());
    }

    #[test]
    fn lcs_diff_separates_multiple_hunks_cleanly() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nc\nd\nE\n";
        let diff = compute_line_diff(old, new);
        assert_eq!(
            diff,
            vec![
                (DiffKind::Context, "a"),
                (DiffKind::Remove, "b"),
                (DiffKind::Add, "B"),
                (DiffKind::Context, "c"),
                (DiffKind::Context, "d"),
                (DiffKind::Remove, "e"),
                (DiffKind::Add, "E"),
            ]
        );
    }
}
