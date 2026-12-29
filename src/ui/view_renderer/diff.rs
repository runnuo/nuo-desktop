//! Native diff layouts backed by `ViewStage`'s precomputed zero-copy line diff cache.

use nuo_ui_view::{PatchOp, UiNode};
use optics_app::ui::{Color, FontFamily, Frame};

use crate::platform::plugins::Diff;
use crate::ui::layout::{metric, text};
use crate::ui::stage::ViewStage;
use crate::ui::stage::cache::{DiffKind, DiffSpan};
use crate::ui::theme::Palette;

pub(super) fn render(
    f: &mut Frame<'_>,
    p: &Palette,
    node: &UiNode,
    layout: Diff,
    width: f32,
    stage: &ViewStage,
) {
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
    let diff_spans = stage.diff_spans(old, new);
    let added = diff_spans
        .iter()
        .filter(|span| span.kind == DiffKind::Add)
        .count();
    let removed = diff_spans
        .iter()
        .filter(|span| span.kind == DiffKind::Remove)
        .count();
    f.column()
        .items_stretch()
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
            if layout == Diff::Split && width >= 500.0 {
                render_split(f, p, old, new, &diff_spans, width);
            } else {
                for (idx, span) in diff_spans.iter().enumerate() {
                    f.push_id_int(idx as i64);
                    let (prefix, fg, bg) = match span.kind {
                        DiffKind::Context => ("  ", p.muted, Color::TRANSPARENT),
                        DiffKind::Remove => ("- ", p.danger, p.danger.with_alpha(24)),
                        DiffKind::Add => ("+ ", p.success, p.success.with_alpha(24)),
                    };
                    let line = span.text(old, new);
                    f.row()
                        .items_stretch()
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

#[derive(Default, Debug, PartialEq, Eq)]
struct SplitRow<'a> {
    left: Option<&'a str>,
    right: Option<&'a str>,
    context: bool,
}

/// Keep context lines aligned even if a change replaces N lines with M.
/// Each column advances independently until the next unchanged line.
fn split_rows<'a>(old: &'a str, new: &'a str, spans: &[DiffSpan]) -> Vec<SplitRow<'a>> {
    let mut rows = Vec::with_capacity(spans.len());
    let (mut left, mut right) = (0, 0);
    for &span in spans {
        let line = span.text(old, new);
        match span.kind {
            DiffKind::Context => {
                rows.push(SplitRow {
                    left: Some(line),
                    right: Some(line),
                    context: true,
                });
                left = rows.len();
                right = rows.len();
            }
            DiffKind::Remove => {
                if left == rows.len() {
                    rows.push(SplitRow::default());
                }
                rows[left].left = Some(line);
                left += 1;
            }
            DiffKind::Add => {
                if right == rows.len() {
                    rows.push(SplitRow::default());
                }
                rows[right].right = Some(line);
                right += 1;
            }
        }
    }
    rows
}

fn render_split(
    f: &mut Frame<'_>,
    p: &Palette,
    old: &str,
    new: &str,
    spans: &[DiffSpan],
    width: f32,
) {
    let cell_width = (width - 4.0) * 0.5;
    for (idx, row) in split_rows(old, new, spans).into_iter().enumerate() {
        f.push_id_int(idx as i64);
        f.row().gap(2.0).items_stretch().show(|f| {
            for (side, line, marker, color) in [
                ("before", row.left, "-", p.danger),
                ("after", row.right, "+", p.success),
            ] {
                f.push_id(side);
                let changed = !row.context && line.is_some();
                f.column()
                    .width(cell_width)
                    .bg(if changed {
                        color.with_alpha(24)
                    } else {
                        Color::TRANSPARENT
                    })
                    .padding_xy(6.0, 1.0)
                    .show(|f| {
                        if let Some(line) = line {
                            let prefix = if changed { marker } else { " " };
                            f.text(&format!("{prefix} {line}"))
                                .max_width(cell_width - 12.0)
                                .size(text::CODE)
                                .family(FontFamily::Mono)
                                .color(if changed { color } else { p.muted })
                                .wrap(true)
                                .show();
                        }
                    });
                f.pop_id();
            }
        });
        f.pop_id();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::stage::cache::compute_diff_spans;

    #[test]
    fn split_rows_align_changes_with_unequal_hunk_sizes() {
        let old = "a\nb\nc\nd";
        let new = "x\nc\ny\nz";
        let spans = compute_diff_spans(old, new);
        let rows = split_rows(old, new, &spans);
        let pairs = rows
            .iter()
            .map(|r| (r.left, r.right, r.context))
            .collect::<Vec<_>>();
        assert_eq!(
            pairs,
            [
                (Some("a"), Some("x"), false),
                (Some("b"), None, false),
                (Some("c"), Some("c"), true),
                (Some("d"), Some("y"), false),
                (None, Some("z"), false),
            ]
        );
    }

    #[test]
    fn lcs_diff_separates_multiple_hunks_cleanly() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nc\nd\nE\n";
        let spans = compute_diff_spans(old, new);
        let diff: Vec<_> = spans
            .into_iter()
            .map(|s| (s.kind, s.text(old, new)))
            .collect();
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
