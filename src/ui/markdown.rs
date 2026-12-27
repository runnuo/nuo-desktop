//! Markdown rendering over `optics-ui` primitives with OpenCode-aligned spacing,
//! typography, and syntax colors.

use optics_app::ui::{Align, BorderEdges, Color, FontFamily, Frame, TextSpan};

use crate::state::UserAction;
use crate::state::session_view::{MarkdownBlock, parse_markdown_blocks};
use crate::ui::layout::metric;
use crate::ui::layout::text as scale;
use crate::ui::theme::{self, Palette};

#[derive(Debug, Clone, Copy, Default)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
    muted: bool,
}

fn parse_inline(input: &str) -> Vec<(String, InlineStyle)> {
    let mut out = Vec::new();
    parse_inline_into(input, InlineStyle::default(), &mut out);
    if out.is_empty() && !input.is_empty() {
        out.push((input.to_string(), InlineStyle::default()));
    }
    out
}

fn parse_inline_into(input: &str, base: InlineStyle, out: &mut Vec<(String, InlineStyle)>) {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut plain = String::new();
    let flush_plain = |plain: &mut String, out: &mut Vec<(String, InlineStyle)>| {
        if !plain.is_empty() {
            out.push((std::mem::take(plain), base));
        }
    };

    while i < bytes.len() {
        let rest = &input[i..];
        if rest.starts_with('`')
            && let Some(end) = rest[1..].find('`')
        {
            flush_plain(&mut plain, out);
            let mut style = base;
            style.code = true;
            out.push((rest[1..1 + end].to_string(), style));
            i += end + 2;
            continue;
        }
        if rest.starts_with("**")
            && let Some(end) = rest[2..].find("**")
        {
            flush_plain(&mut plain, out);
            let mut style = base;
            style.bold = true;
            parse_inline_into(&rest[2..2 + end], style, out);
            i += end + 4;
            continue;
        }
        if (rest.starts_with('*') || rest.starts_with('_'))
            && let Some(marker) = rest.chars().next()
        {
            let body = &rest[marker.len_utf8()..];
            if let Some(end) = body.find(marker)
                && end > 0
            {
                flush_plain(&mut plain, out);
                let mut style = base;
                style.italic = true;
                parse_inline_into(&body[..end], style, out);
                i += marker.len_utf8() + end + marker.len_utf8();
                continue;
            }
        }
        if rest.starts_with("~~")
            && let Some(end) = rest[2..].find("~~")
        {
            flush_plain(&mut plain, out);
            let mut style = base;
            style.muted = true;
            parse_inline_into(&rest[2..2 + end], style, out);
            i += end + 4;
            continue;
        }
        if rest.starts_with('[')
            && let Some(close) = rest.find("](")
            && let Some(paren) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            flush_plain(&mut plain, out);
            let mut style = base;
            style.link = true;
            parse_inline_into(label, style, out);
            i += close + 2 + paren + 1;
            continue;
        }
        let ch = rest.chars().next().unwrap_or_default();
        if ch == '\\' && rest.len() > 1 {
            let mut chars = rest.chars();
            let _ = chars.next();
            if let Some(escaped) = chars.next() {
                plain.push(escaped);
                i += 1 + escaped.len_utf8();
                continue;
            }
        }
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush_plain(&mut plain, out);
}

fn render_inline_with(f: &mut Frame<'_>, text: &str, max_width: f32, color: Color, size: f32) {
    let tokens = parse_inline(text);
    if tokens.is_empty() {
        return;
    }
    let p = theme::palette(f);
    let owned: Vec<String> = tokens.iter().map(|(t, _)| t.clone()).collect();
    let styles: Vec<InlineStyle> = tokens.iter().map(|(_, s)| *s).collect();
    let mut spans = Vec::with_capacity(owned.len());
    for (text, style) in owned.iter().zip(styles.iter()) {
        let mut span = TextSpan::new(text);
        if style.bold {
            span = span.weight(600.0);
        }
        if style.italic {
            span = span.italic();
        }
        if style.code {
            span = span.mono().background(p.inline_code_bg).color(p.text);
        }
        if style.link {
            span = span.underline().color(p.accent);
        }
        if style.muted {
            span = span.color(p.muted);
        }
        spans.push(span);
    }
    // Optics computes line breaks at label construction, before flex layout.
    f.rich_text(&spans)
        .max_width(max_width.max(1.0))
        .wrap(true)
        .size(size)
        .color(color)
        .show();
}

/// Render a Markdown document into `f`.
pub fn render_markdown(f: &mut Frame<'_>, text: &str, width: f32, actions: &mut Vec<UserAction>) {
    let p = theme::palette(f);
    let blocks = parse_markdown_blocks(text);
    f.push_id("md");
    f.column().cross(Align::Stretch).gap(8.0).show(|f| {
        for (idx, block) in blocks.into_iter().enumerate() {
            f.push_id_int(idx as i64);
            match block {
                MarkdownBlock::Heading { level, text } => {
                    let (size, weight, color) = match level {
                        1 => (scale::H1, 600.0, p.text),
                        2 => (scale::H2, 600.0, p.text),
                        3 => (scale::H3, 600.0, p.text),
                        _ => (scale::PROSE, 530.0, p.muted),
                    };
                    f.text(&text)
                        .size(size)
                        .max_width(width)
                        .weight(weight)
                        .color(color)
                        .wrap(true)
                        .show();
                }
                MarkdownBlock::Paragraph(p_text) => {
                    render_inline_with(f, &p_text, width, p.text, scale::PROSE);
                }
                MarkdownBlock::Bullet(item) => {
                    f.row().gap(8.0).cross(Align::Start).show(|f| {
                        f.text("•").size(scale::PROSE).color(p.faint).show();
                        render_inline_with(f, &item, width - 24.0, p.text, scale::PROSE);
                    });
                }
                MarkdownBlock::Ordered { number, text } => {
                    f.row().gap(6.0).cross(Align::Start).show(|f| {
                        f.text(&format!("{number}."))
                            .size(scale::PROSE)
                            .color(p.faint)
                            .show();
                        render_inline_with(f, &text, width - 48.0, p.text, scale::PROSE);
                    });
                }
                MarkdownBlock::Task { checked, text } => {
                    f.row().gap(6.0).cross(Align::Start).show(|f| {
                        if checked {
                            f.text("[x]")
                                .family(FontFamily::Mono)
                                .size(scale::SMALL)
                                .color(p.success)
                                .show();
                        } else {
                            f.text("[ ]")
                                .family(FontFamily::Mono)
                                .size(scale::SMALL)
                                .color(p.faint)
                                .show();
                        }
                        render_inline_with(f, &text, width - 48.0, p.text, scale::PROSE);
                    });
                }
                MarkdownBlock::BlockQuote(quote) => {
                    f.column()
                        .cross(Align::Stretch)
                        .padding(optics_app::ui::Insets::trbl(2.0, 0.0, 2.0, 12.0))
                        .border(p.border)
                        .border_width(2.0)
                        .border_edges(BorderEdges::LEFT)
                        .show(|f| {
                            render_inline_with(f, &quote, width - 16.0, p.muted, scale::PROSE);
                        });
                }
                MarkdownBlock::CodeBlock { lang, code } => {
                    render_code_block(f, &p, &lang, &code, width, actions);
                }
                MarkdownBlock::Table { headers, rows } => {
                    render_table(f, &p, &headers, &rows, width);
                }
                MarkdownBlock::Rule => {
                    f.row().height(1.0).bg(p.border_muted).show(|_| {});
                }
            }
            f.pop_id();
        }
    });
    f.pop_id();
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
        .cross(Align::Stretch)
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
                        f.text(header)
                            .max_width(cell_width)
                            .size(scale::SMALL)
                            .weight(530.0)
                            .color(p.muted)
                            .wrap(true)
                            .show();
                        f.pop_id();
                    }
                }
                for (r_idx, row) in rows.iter().enumerate() {
                    f.push_id_int(((r_idx + 1) * 1024 + 1) as i64);
                    for c_idx in 0..cols as usize {
                        f.push_id_int(c_idx as i64);
                        let cell = row.get(c_idx).map(String::as_str).unwrap_or("");
                        f.text(cell)
                            .max_width(cell_width)
                            .size(scale::UI)
                            .color(p.text)
                            .wrap(true)
                            .show();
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
        .cross(Align::Stretch)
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
            let lines: Vec<&str> = normalized.split('\n').collect();
            let limit = 500usize;
            for (idx, line) in lines.iter().take(limit).enumerate() {
                f.push_id_int(idx as i64);
                render_code_line(f, p, line, width - 22.0);
                f.pop_id();
            }
            if lines.len() > limit {
                f.text(&format!("… {} more lines", lines.len() - limit))
                    .size(scale::SMALL)
                    .color(p.faint)
                    .show();
            }
        });
}

fn render_code_line(f: &mut Frame<'_>, p: &Palette, line: &str, width: f32) {
    if line.is_empty() {
        f.text(" ")
            .family(FontFamily::Mono)
            .size(scale::CODE)
            .show();
        return;
    }
    let tokens = highlight_line(line);
    let owned: Vec<String> = tokens.iter().map(|t| t.0.clone()).collect();
    let colors: Vec<(Color, bool)> = tokens.iter().map(|t| (resolve_role(p, t.1), t.2)).collect();
    let mut spans = Vec::with_capacity(owned.len());
    for (text, (color, bold)) in owned.iter().zip(colors.iter()) {
        let mut span = TextSpan::new(text).family(FontFamily::Mono).color(*color);
        if *bold {
            span = span.weight(530.0);
        }
        spans.push(span);
    }
    f.rich_text(&spans)
        .max_width(width)
        .wrap(true)
        .size(scale::CODE)
        .color(p.text)
        .show();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeRole {
    Fg,
    Muted,
    Accent,
    Success,
    Warning,
}

fn highlight_line(line: &str) -> Vec<(String, CodeRole, bool)> {
    let mut out: Vec<(String, CodeRole, bool)> = Vec::new();
    let trimmed = line.trim_start();
    if trimmed.starts_with("//")
        || trimmed.starts_with("# ")
        || (trimmed.starts_with('#') && !trimmed.starts_with("#["))
    {
        out.push((line.to_string(), CodeRole::Muted, false));
        return out;
    }
    if trimmed.starts_with("/*") || (trimmed.starts_with('*') && trimmed.ends_with("*/")) {
        out.push((line.to_string(), CodeRole::Muted, false));
        return out;
    }
    let mut word = String::new();
    let mut i = 0usize;
    let bytes = line.as_bytes();
    let flush = |word: &mut String, out: &mut Vec<(String, CodeRole, bool)>| {
        if word.is_empty() {
            return;
        }
        let color = if is_keyword(word) {
            CodeRole::Accent
        } else if word.chars().all(|c| c.is_ascii_digit() || c == '.') {
            CodeRole::Warning
        } else {
            CodeRole::Fg
        };
        let bold = is_keyword(word);
        out.push((std::mem::take(word), color, bold));
    };
    while i < bytes.len() {
        let rest = &line[i..];
        let ch = rest.chars().next().unwrap_or_default();
        if ch == '"' || ch == '\'' || ch == '`' {
            flush(&mut word, &mut out);
            let quote = ch;
            let mut end = 1usize;
            let mut escaped = false;
            for (offset, c) in rest.char_indices().skip(1) {
                if escaped {
                    escaped = false;
                    continue;
                }
                if c == '\\' {
                    escaped = true;
                } else if c == quote {
                    end = offset + c.len_utf8();
                    break;
                }
                end = offset + c.len_utf8();
            }
            let end = end.max(1);
            out.push((rest[..end].to_string(), CodeRole::Success, false));
            i += end;
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push((ch.to_string(), CodeRole::Fg, false));
        }
        i += ch.len_utf8();
    }
    flush(&mut word, &mut out);
    out
}

fn resolve_role(p: &Palette, role: CodeRole) -> Color {
    match role {
        CodeRole::Fg => p.text,
        CodeRole::Muted => p.muted,
        CodeRole::Accent => p.accent,
        CodeRole::Success => p.success,
        CodeRole::Warning => p.warning,
    }
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "mut"
            | "pub"
            | "use"
            | "mod"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "for"
            | "in"
            | "if"
            | "else"
            | "match"
            | "return"
            | "async"
            | "await"
            | "const"
            | "static"
            | "type"
            | "where"
            | "self"
            | "Self"
            | "true"
            | "false"
            | "def"
            | "class"
            | "import"
            | "from"
            | "function"
            | "var"
            | "package"
            | "func"
            | "go"
            | "select"
            | "interface"
    )
}
