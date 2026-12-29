//! Markdown rendering over `optics-ui` primitives backed by [`magimark`].

use magimark::{Projection, SpanKind, SyntaxToken, TokenKind, highlight, inline_substitutions};
use optics_app::ui::{BorderEdges, Color, FontFamily, Frame, TextSpan};

use crate::state::UserAction;
use crate::state::session_view::{ListMarker, MarkdownBlock};
use crate::ui::layout::metric;
use crate::ui::layout::text as scale;
use crate::ui::theme::{self, Palette};

fn render_inline_with(
    f: &mut Frame<'_>,
    text: &str,
    max_width: f32,
    color: Color,
    size: f32,
    base_weight: Option<f32>,
) {
    if text.is_empty() {
        return;
    }
    let proj = Projection::preview(text);
    let runs = proj.styled_runs(0, proj.text.len());
    if runs.is_empty() {
        return;
    }
    let p = theme::palette(f);
    let mut spans = Vec::with_capacity(runs.len());
    let mut start = 0usize;
    for run in runs {
        let Some(slice) = proj.text.get(start..run.end) else {
            break;
        };
        start = run.end;
        if slice.is_empty() {
            continue;
        }
        let mut span = TextSpan::new(slice);
        if let Some(weight) = base_weight {
            span = span.weight(weight);
        }
        if !run.is_delimiter {
            if run.kinds.contains(&SpanKind::Bold) {
                span = span.weight(600.0);
            }
            if run.kinds.contains(&SpanKind::Italic) || run.kinds.contains(&SpanKind::Math) {
                span = span.italic();
            }
            if run.kinds.contains(&SpanKind::Code) {
                span = span.mono().color(p.inline_code);
            } else if run.kinds.contains(&SpanKind::Math) {
                span = span.color(p.inline_code);
            } else if run.kinds.contains(&SpanKind::Link) {
                span = span.underline().color(p.accent);
            } else if run.kinds.contains(&SpanKind::Image) {
                span = span.color(p.accent);
            } else if run.kinds.contains(&SpanKind::Highlight) {
                span = span.weight(530.0).color(p.warning);
            } else if run.kinds.contains(&SpanKind::Strike) {
                span = span.color(p.muted);
            }
        }
        spans.push(span);
    }
    if spans.is_empty() {
        return;
    }
    // Optics computes line breaks at label construction, before flex layout.
    f.rich_text(&spans)
        .max_width(max_width.max(1.0))
        .wrap(true)
        .size(size)
        .color(color)
        .show();
}

/// Render a Markdown document into `f`, reusing cached parsed blocks from `stage`.
pub(crate) fn render_markdown_cached(
    f: &mut Frame<'_>,
    text: &str,
    width: f32,
    text_scale: f32,
    stage: &crate::ui::stage::ViewStage,
    actions: &mut Vec<UserAction>,
) {
    let blocks = stage.markdown_blocks(text);
    render_markdown_blocks(f, &blocks, width, text_scale, actions);
}

/// Render a Markdown document into `f` (uncached helper for unit tests).
#[cfg(test)]
pub fn render_markdown(
    f: &mut Frame<'_>,
    text: &str,
    width: f32,
    text_scale: f32,
    actions: &mut Vec<UserAction>,
) {
    let blocks = crate::state::session_view::parse_markdown_blocks(text);
    render_markdown_blocks(f, &blocks, width, text_scale, actions);
}

fn render_markdown_blocks(
    f: &mut Frame<'_>,
    blocks: &[MarkdownBlock],
    width: f32,
    text_scale: f32,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    f.push_id("md");
    f.column().items_stretch().show(|f| {
        let mut previous_item = false;
        for (idx, block) in blocks.iter().enumerate() {
            f.push_id_int(idx as i64);
            let item = matches!(block, MarkdownBlock::ListItem { .. });
            if idx > 0 {
                let gap = if previous_item && item { 4. } else { 12. };
                f.row().height(gap).show(|_| {});
            }
            previous_item = item;
            match block {
                MarkdownBlock::Heading { level, text } => {
                    let (size, weight, color) = match level {
                        1 => (scale::H1, 600.0, p.text),
                        2 => (scale::H2, 600.0, p.text),
                        3 => (scale::H3, 600.0, p.text),
                        _ => (scale::PROSE, 530.0, p.muted),
                    };
                    render_inline_with(f, text, width, color, size, Some(weight));
                }
                MarkdownBlock::Paragraph(p_text) => {
                    render_inline_with(f, p_text, width, p.text, scale::PROSE, None);
                }
                MarkdownBlock::ListItem {
                    marker,
                    indent,
                    text,
                } => {
                    let (label, color) = match marker {
                        ListMarker::Bullet => ("•".into(), p.faint),
                        ListMarker::Ordered(number) => (format!("{number}."), p.muted),
                        ListMarker::Task(true) => ("☑".into(), p.success),
                        ListMarker::Task(false) => ("☐".into(), p.muted),
                    };
                    let inset = (*indent as f32 * 7.).min(width * 0.2);
                    let gutter = f
                        .measure_text(&label, scale::PROSE * text_scale)
                        .width
                        .ceil()
                        .max(14.);
                    f.row()
                        .gap(6.)
                        .items_start()
                        .padding(optics_app::ui::Insets::trbl(0., 0., 0., inset))
                        .show(|f| {
                            f.column().width(gutter).show(|f| {
                                f.text(&label).size(scale::PROSE).color(color).show();
                            });
                            render_inline_with(
                                f,
                                text,
                                width - inset - gutter - 6.,
                                p.text,
                                scale::PROSE,
                                None,
                            );
                        });
                }
                MarkdownBlock::BlockQuote(quote) => {
                    f.column()
                        .items_stretch()
                        .padding(optics_app::ui::Insets::trbl(2.0, 0.0, 2.0, 12.0))
                        .border(p.border)
                        .border_width(2.0)
                        .border_edges(BorderEdges::LEFT)
                        .show(|f| {
                            render_inline_with(f, quote, width - 16.0, p.muted, scale::PROSE, None);
                        });
                }
                MarkdownBlock::CodeBlock { lang, code } => {
                    render_code_block(f, &p, lang, code, width, actions);
                }
                MarkdownBlock::MathBlock(latex) => {
                    render_math_block(f, &p, latex, width);
                }
                MarkdownBlock::Table { headers, rows, .. } => {
                    render_table(f, &p, headers, rows, width);
                }
                MarkdownBlock::Divider => {
                    f.row().height(1.0).bg(p.border_muted).show(|_| {});
                }
            }
            f.pop_id();
        }
    });
    f.pop_id();
}

fn render_math_block(f: &mut Frame<'_>, p: &Palette, latex: &str, width: f32) {
    let display = substitute_math_unicode(latex);
    f.column()
        .items_stretch()
        .padding(optics_app::ui::Insets::trbl(8.0, 12.0, 8.0, 12.0))
        .bg(p.code_bg)
        .border(p.accent)
        .border_width(2.0)
        .border_edges(BorderEdges::LEFT)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            f.text(&display)
                .family(FontFamily::Mono)
                .size(scale::CODE)
                .max_width((width - 26.0).max(1.0))
                .color(p.text)
                .wrap(true)
                .show();
        });
}

fn substitute_math_unicode(latex: &str) -> String {
    let subs = inline_substitutions(latex);
    if subs.is_empty() {
        return latex.to_owned();
    }
    let mut out = String::with_capacity(latex.len());
    let mut cursor = 0usize;
    for sub in subs {
        if sub.range.start >= cursor
            && let Some(before) = latex.get(cursor..sub.range.start)
        {
            out.push_str(before);
            out.push_str(&sub.display);
            cursor = sub.range.end;
        }
    }
    if let Some(tail) = latex.get(cursor..) {
        out.push_str(tail);
    }
    out
}

fn render_table(
    f: &mut Frame<'_>,
    p: &Palette,
    headers: &[String],
    rows: &[Vec<String>],
    width: f32,
) {
    let cols = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1) as u32;
    let cell_width = ((width - 18.0 - 12.0 * (cols - 1) as f32) / cols as f32).max(1.0);
    f.column()
        .items_stretch()
        .padding(8.0)
        .bg(p.layer1)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .show(|f| {
            f.grid(cols).gap(12.0).row_gap(6.0).show(|f| {
                if !headers.is_empty() {
                    for (i, header) in headers.iter().enumerate() {
                        f.push_id_int(i as i64);
                        render_inline_with(
                            f,
                            header,
                            cell_width,
                            p.muted,
                            scale::SMALL,
                            Some(530.0),
                        );
                        f.pop_id();
                    }
                }
                for (r_idx, row) in rows.iter().enumerate() {
                    f.push_id_int(((r_idx + 1) * 1024 + 1) as i64);
                    for c_idx in 0..cols as usize {
                        f.push_id_int(c_idx as i64);
                        let cell = row.get(c_idx).map(String::as_str).unwrap_or("");
                        if cell.is_empty() {
                            f.text(" ").size(scale::UI).color(p.text).show();
                        } else {
                            render_inline_with(f, cell, cell_width, p.text, scale::UI, None);
                        }
                        f.pop_id();
                    }
                    f.pop_id();
                }
            });
        });
}

fn render_code_block(
    f: &mut Frame<'_>,
    p: &Palette,
    lang: &str,
    code: &str,
    width: f32,
    actions: &mut Vec<UserAction>,
) {
    f.column()
        .items_stretch()
        .gap(6.0)
        .bg(p.code_bg)
        .border(p.border_muted)
        .border_width(1.0)
        .corner_radii(metric::RADIUS_LG)
        .padding(optics_app::ui::Insets::trbl(8.0, 10.0, 10.0, 10.0))
        .show(|f| {
            f.row().items_center().gap(8.0).show(|f| {
                let tag = if lang.is_empty() { "text" } else { lang };
                f.text(tag)
                    .size(scale::MICRO)
                    .family(FontFamily::Mono)
                    .color(p.faint)
                    .show();
                super::flex_spacer(f);
                if f.action("Copy")
                    .id("code_copy")
                    .subtle()
                    .height(22.0)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::CopyText(code.to_string()));
                }
            });
            let normalized = code.trim_end_matches('\n');
            if normalized.is_empty() {
                return;
            }
            // Highlight once across the full code body so multi-line comments
            // and language-specific rules stay intact across line breaks.
            let tokens = highlight(lang, normalized);
            let limit = 500usize;
            let mut total_lines = 0usize;
            let mut line_start = 0usize;
            let mut tok_idx = 0usize;
            for line in normalized.split('\n') {
                let line_end = line_start + line.len();
                if total_lines < limit {
                    f.push_id_int(total_lines as i64);
                    while tokens
                        .get(tok_idx)
                        .is_some_and(|t| t.range.end <= line_start)
                    {
                        tok_idx += 1;
                    }
                    render_code_line(
                        f,
                        p,
                        normalized,
                        line_start,
                        line_end,
                        &tokens[tok_idx..],
                        width - 22.0,
                    );
                    f.pop_id();
                }
                total_lines += 1;
                line_start = line_end + 1;
            }
            if total_lines > limit {
                f.text(&format!("… {} more lines", total_lines - limit))
                    .size(scale::SMALL)
                    .color(p.faint)
                    .show();
            }
        });
}

fn render_code_line(
    f: &mut Frame<'_>,
    p: &Palette,
    source: &str,
    line_start: usize,
    line_end: usize,
    tokens: &[SyntaxToken],
    width: f32,
) {
    if line_start == line_end {
        f.text(" ")
            .family(FontFamily::Mono)
            .size(scale::CODE)
            .show();
        return;
    }
    let mut spans = Vec::new();
    let mut cursor = line_start;
    for tok in tokens {
        if tok.range.start >= line_end {
            break;
        }
        let lo = tok.range.start.max(line_start);
        let hi = tok.range.end.min(line_end);
        if lo > cursor
            && let Some(plain) = source.get(cursor..lo)
        {
            spans.push(TextSpan::new(plain).family(FontFamily::Mono).color(p.text));
        }
        if hi > lo
            && let Some(piece) = source.get(lo..hi)
        {
            let (color, bold, italic) = syntax_style(p, tok.kind);
            let mut span = TextSpan::new(piece).family(FontFamily::Mono).color(color);
            if bold {
                span = span.weight(530.0);
            }
            if italic {
                span = span.italic();
            }
            spans.push(span);
            cursor = hi;
        }
    }
    if cursor < line_end
        && let Some(tail) = source.get(cursor..line_end)
    {
        spans.push(TextSpan::new(tail).family(FontFamily::Mono).color(p.text));
    }
    if spans.is_empty() {
        return;
    }
    f.rich_text(&spans)
        .max_width(width.max(1.0))
        .wrap(true)
        .size(scale::CODE)
        .color(p.text)
        .show();
}

fn syntax_style(p: &Palette, kind: TokenKind) -> (Color, bool, bool) {
    match kind {
        TokenKind::Keyword => (p.accent, true, false),
        TokenKind::Type => (p.inline_code, false, false),
        TokenKind::String => (p.success, false, false),
        TokenKind::Number => (p.warning, false, false),
        TokenKind::Comment => (p.muted, false, true),
        TokenKind::Macro => (p.accent, false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intraword_underscores_and_nested_emphasis_project_cleanly() {
        let proj = Projection::preview("check `nuo_desktop_local` and foo_bar_baz ***bold***");
        assert_eq!(proj.text, "check nuo_desktop_local and foo_bar_baz bold");
        let runs = proj.styled_runs(0, proj.text.len());
        let mut start = 0;
        let mut saw_snake = false;
        let mut saw_nested = false;
        for run in runs {
            if let Some(slice) = proj.text.get(start..run.end) {
                if slice.contains("foo_bar_baz") {
                    assert!(run.kinds.is_empty());
                    saw_snake = true;
                }
                if slice == "bold" {
                    assert!(run.kinds.contains(&SpanKind::Bold));
                    assert!(run.kinds.contains(&SpanKind::Italic));
                    saw_nested = true;
                }
            }
            start = run.end;
        }
        assert!(saw_snake && saw_nested);
    }

    #[test]
    fn math_unicode_substitution_formats_common_latex() {
        let rendered = substitute_math_unicode("\\alpha + \\beta = x^2");
        assert_eq!(rendered, "α + β = x²");
    }
}
