//! Native diff layouts share one line comparison and summary.
use nuo_ui_view::{PatchOp, UiNode};
use optics_app::ui::{Align, Color, FontFamily, Frame};

use crate::platform::plugins::Diff;
use crate::ui::layout::{metric, text};
use crate::ui::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Context,
    Remove,
    Add,
}

pub(super) fn render(f: &mut Frame<'_>, p: &Palette, node: &UiNode, layout: Diff, width: f32) {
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
            if layout == Diff::Split && width >= 500.0 {
                render_split(f, p, &diff_lines, width);
            } else {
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
fn split_rows<'a>(lines: &[(DiffKind, &'a str)]) -> Vec<SplitRow<'a>> {
    let mut rows = Vec::with_capacity(lines.len());
    let (mut left, mut right) = (0, 0);
    for &(kind, line) in lines {
        match kind {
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

fn render_split(f: &mut Frame<'_>, p: &Palette, lines: &[(DiffKind, &str)], width: f32) {
    let cell_width = (width - 4.0) * 0.5;
    for (idx, row) in split_rows(lines).into_iter().enumerate() {
        f.push_id_int(idx as i64);
        f.row().gap(2.0).cross(Align::Stretch).show(|f| {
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

    #[test]
    fn split_rows_align_changes_with_unequal_hunk_sizes() {
        let lines = compute_line_diff("a\nb\nc\nd", "x\nc\ny\nz");
        let rows = split_rows(&lines);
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
