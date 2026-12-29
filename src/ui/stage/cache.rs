//! Bounded LRU precomputation cache for pure-data `UiView` rendering ([ADR-0011]).
//!
//! Moves validation, Markdown block parsing, LCS line-diff computation, and
//! numbered-code formatting off the per-frame UI hot path.

use std::collections::HashMap;
use std::sync::Arc;

use nuo_ui_view::{UiCanvasOp, UiColor, UiNode, UiView};

use crate::state::session_view::{MarkdownBlock, parse_markdown_blocks, supported_view};

const MAX_SUPPORT_ENTRIES: usize = 256;
const MAX_MARKDOWN_ENTRIES: usize = 256;
const MAX_DIFF_ENTRIES: usize = 128;
const MAX_CODE_ENTRIES: usize = 128;

/// Line diff classification shared with `view_renderer/diff.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffKind {
    Context,
    Remove,
    Add,
}

/// Zero-copy line reference into either `old` (Context/Remove) or `new` (Add).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiffSpan {
    pub(crate) kind: DiffKind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl DiffSpan {
    pub(crate) fn text<'a>(self, old: &'a str, new: &'a str) -> &'a str {
        let src = match self.kind {
            DiffKind::Context | DiffKind::Remove => old,
            DiffKind::Add => new,
        };
        src.get(self.start..self.end).unwrap_or("")
    }
}

/// Deterministic 128-bit double-seeded FNV-1a hasher (fast, dependency-free).
pub(crate) struct Hash128 {
    lo: u64,
    hi: u64,
}

impl Hash128 {
    pub(crate) fn new() -> Self {
        Self {
            lo: 0xcbf2_9ce4_8422_2325,
            hi: 0x8422_2325_cbf2_9ce4,
        }
    }

    #[inline]
    pub(crate) fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.lo ^= u64::from(b);
            self.lo = self.lo.wrapping_mul(0x0000_0100_0000_01b3);
            self.hi ^= u64::from(b).wrapping_add(0x9e);
            self.hi = self.hi.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Domain-separate variable-length fields.
        self.write_u8(0xff);
    }

    #[inline]
    pub(crate) fn write_u8(&mut self, v: u8) {
        self.lo ^= u64::from(v);
        self.lo = self.lo.wrapping_mul(0x0000_0100_0000_01b3);
        self.hi ^= u64::from(v) ^ 0x5a;
        self.hi = self.hi.wrapping_mul(0x0000_0100_0000_01b3);
    }

    #[inline]
    pub(crate) fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn write_f32(&mut self, v: f32) {
        let bits = if v == 0.0 { 0 } else { v.to_bits() };
        self.write_u32(bits);
    }

    #[inline]
    pub(crate) fn write_str(&mut self, s: &str) {
        self.write_u64(s.len() as u64);
        self.write_bytes(s.as_bytes());
    }

    #[inline]
    pub(crate) fn finish(self) -> u128 {
        (u128::from(self.hi) << 64) | u128::from(self.lo)
    }
}

pub(crate) fn hash_str(s: &str) -> u128 {
    let mut h = Hash128::new();
    h.write_str(s);
    h.finish()
}

pub(crate) fn hash_color(h: &mut Hash128, c: UiColor) {
    match c {
        UiColor::Tone { tone, alpha } => {
            h.write_u8(1);
            h.write_u8(tone as u8);
            h.write_u8(alpha);
        }
        UiColor::Surface { role, alpha } => {
            h.write_u8(2);
            h.write_u8(role as u8);
            h.write_u8(alpha);
        }
        UiColor::Rgba { r, g, b, a } => {
            h.write_u8(3);
            h.write_bytes(&[r, g, b, a]);
        }
    }
}

pub(crate) fn hash_canvas_ops(
    width: u32,
    height: u32,
    ops: &[UiCanvasOp],
    palette_fp: u64,
    target_w_px: u32,
    target_h_px: u32,
) -> u128 {
    let mut h = Hash128::new();
    h.write_u32(width);
    h.write_u32(height);
    h.write_u64(palette_fp);
    h.write_u32(target_w_px);
    h.write_u32(target_h_px);
    h.write_u64(ops.len() as u64);
    for op in ops {
        match op {
            UiCanvasOp::Rect {
                x,
                y,
                w,
                h: rh,
                radius,
                fill,
                stroke,
            } => {
                h.write_u8(1);
                h.write_f32(*x);
                h.write_f32(*y);
                h.write_f32(*w);
                h.write_f32(*rh);
                h.write_f32(radius.unwrap_or(-1.0));
                if let Some(c) = fill {
                    hash_color(&mut h, *c);
                }
                if let Some(s) = stroke {
                    hash_color(&mut h, s.color);
                    h.write_f32(s.width);
                }
            }
            UiCanvasOp::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => {
                h.write_u8(2);
                h.write_f32(*cx);
                h.write_f32(*cy);
                h.write_f32(*r);
                if let Some(c) = fill {
                    hash_color(&mut h, *c);
                }
                if let Some(s) = stroke {
                    hash_color(&mut h, s.color);
                    h.write_f32(s.width);
                }
            }
            UiCanvasOp::Line {
                x1,
                y1,
                x2,
                y2,
                stroke,
            } => {
                h.write_u8(3);
                h.write_f32(*x1);
                h.write_f32(*y1);
                h.write_f32(*x2);
                h.write_f32(*y2);
                hash_color(&mut h, stroke.color);
                h.write_f32(stroke.width);
            }
            UiCanvasOp::Polyline {
                points,
                closed,
                fill,
                stroke,
            } => {
                h.write_u8(4);
                h.write_u8(u8::from(*closed));
                h.write_u64(points.len() as u64);
                for pt in points {
                    h.write_f32(pt.x);
                    h.write_f32(pt.y);
                }
                if let Some(c) = fill {
                    hash_color(&mut h, *c);
                }
                if let Some(s) = stroke {
                    hash_color(&mut h, s.color);
                    h.write_f32(s.width);
                }
            }
            UiCanvasOp::Label {
                x,
                y,
                text,
                size,
                color,
                align,
                mono,
            } => {
                h.write_u8(5);
                h.write_f32(*x);
                h.write_f32(*y);
                h.write_str(text);
                h.write_f32(size.unwrap_or(-1.0));
                hash_color(&mut h, *color);
                h.write_u8(*align as u8);
                h.write_u8(u8::from(*mono));
            }
        }
    }
    h.finish()
}

/// Hash a `UiView` iteratively within a bounded budget for cache & memo keying.
pub(crate) fn hash_ui_view(view: &UiView) -> u128 {
    let mut h = Hash128::new();
    h.write_u32(view.version);
    if let Some(c) = &view.contract {
        h.write_str(c);
    }
    if let Some(s) = &view.summary {
        h.write_str(s);
    }
    h.write_u8(u8::from(view.default_expanded));
    h.write_u8(u8::from(view.failed));
    h.write_str(&view.fallback);

    let mut stack: Vec<(&UiNode, usize)> = vec![(&view.root, 1)];
    let mut budget = nuo_ui_view::UI_VIEW_MAX_NODES + 4;
    while let Some((node, depth)) = stack.pop() {
        if depth > nuo_ui_view::UI_VIEW_MAX_DEPTH + 1 || budget == 0 {
            h.write_u8(0xfe);
            break;
        }
        budget -= 1;
        match node {
            UiNode::Stack {
                id,
                direction,
                children,
            } => {
                h.write_u8(1);
                h.write_str(id);
                h.write_u8(*direction as u8);
                h.write_u64(children.len() as u64);
                for child in children.iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
            UiNode::Section {
                id,
                title,
                subtitle,
                collapsible,
                default_open,
                children,
            } => {
                h.write_u8(2);
                h.write_str(id);
                h.write_str(title);
                if let Some(sub) = subtitle {
                    h.write_str(sub);
                }
                h.write_u8(u8::from(*collapsible));
                h.write_u8(u8::from(*default_open));
                h.write_u64(children.len() as u64);
                for child in children.iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
            UiNode::Tabs { id, tabs } => {
                h.write_u8(3);
                h.write_str(id);
                h.write_u64(tabs.len() as u64);
                for tab in tabs.iter().rev() {
                    h.write_str(&tab.id);
                    h.write_str(&tab.title);
                    stack.push((&tab.content, depth + 1));
                }
            }
            UiNode::Text {
                id,
                content,
                tone,
                mono,
            } => {
                h.write_u8(4);
                h.write_str(id);
                h.write_str(content);
                h.write_u8(*tone as u8);
                h.write_u8(u8::from(*mono));
            }
            UiNode::Markdown { id, content } => {
                h.write_u8(5);
                h.write_str(id);
                h.write_str(content);
            }
            UiNode::Badge { id, label, tone } => {
                h.write_u8(6);
                h.write_str(id);
                h.write_str(label);
                h.write_u8(*tone as u8);
            }
            UiNode::KeyValue { id, items } => {
                h.write_u8(7);
                h.write_str(id);
                h.write_u64(items.len() as u64);
                for item in items.iter().take(nuo_ui_view::UI_VIEW_MAX_ITEMS + 1) {
                    h.write_str(&item.key);
                    h.write_str(&item.value);
                    h.write_u8(item.tone as u8);
                    h.write_u8(u8::from(item.mono));
                }
            }
            UiNode::Code {
                id,
                lang,
                content,
                start_line,
                truncated,
            } => {
                h.write_u8(8);
                h.write_str(id);
                if let Some(l) = lang {
                    h.write_str(l);
                }
                h.write_str(content);
                h.write_u64(start_line.unwrap_or(0) as u64);
                h.write_u8(u8::from(*truncated));
            }
            UiNode::Diff {
                id,
                path,
                old,
                new,
                start_line,
                warnings,
                ..
            } => {
                h.write_u8(9);
                h.write_str(id);
                h.write_str(path);
                h.write_str(old);
                h.write_str(new);
                h.write_u64(*start_line as u64);
                h.write_u64(warnings.len() as u64);
                for w in warnings.iter().take(nuo_ui_view::UI_VIEW_MAX_ITEMS + 1) {
                    h.write_str(w);
                }
            }
            UiNode::Terminal {
                id,
                command,
                lines,
                exit,
                truncated,
                note,
                ..
            } => {
                h.write_u8(10);
                h.write_str(id);
                h.write_str(command);
                h.write_u64(lines.len() as u64);
                for line in lines.iter().take(nuo_ui_view::UI_VIEW_MAX_ITEMS + 1) {
                    h.write_u8(line.stream as u8);
                    h.write_str(&line.text);
                }
                h.write_u64(exit.unwrap_or(0) as u64);
                h.write_u8(u8::from(*truncated));
                if let Some(n) = note {
                    h.write_str(n);
                }
            }
            UiNode::Table {
                id,
                columns,
                rows,
                caption,
                truncated,
            } => {
                h.write_u8(11);
                h.write_str(id);
                h.write_u64(columns.len() as u64);
                for c in columns
                    .iter()
                    .take(nuo_ui_view::UI_VIEW_MAX_TABLE_COLUMNS + 1)
                {
                    h.write_str(c);
                }
                h.write_u64(rows.len() as u64);
                let mut cell_budget = nuo_ui_view::UI_VIEW_MAX_ITEMS + 1;
                'rows: for r in rows {
                    h.write_u64(r.len() as u64);
                    for cell in r {
                        if cell_budget == 0 {
                            break 'rows;
                        }
                        cell_budget -= 1;
                        h.write_str(cell);
                    }
                }
                if let Some(cap) = caption {
                    h.write_str(cap);
                }
                h.write_u8(u8::from(*truncated));
            }
            UiNode::Tree {
                id,
                nodes,
                caption,
                truncated,
            } => {
                h.write_u8(12);
                h.write_str(id);
                let mut pending: Vec<&nuo_ui_view::UiTreeNode> = nodes.iter().rev().collect();
                let mut tree_budget = nuo_ui_view::UI_VIEW_MAX_ITEMS + 1;
                while let Some(tn) = pending.pop() {
                    if tree_budget == 0 {
                        break;
                    }
                    tree_budget -= 1;
                    h.write_str(&tn.id);
                    h.write_str(&tn.label);
                    if let Some(d) = &tn.detail {
                        h.write_str(d);
                    }
                    for ch in tn.children.iter().rev() {
                        pending.push(ch);
                    }
                }
                if let Some(cap) = caption {
                    h.write_str(cap);
                }
                h.write_u8(u8::from(*truncated));
            }
            UiNode::List {
                id,
                items,
                caption,
                truncated,
            } => {
                h.write_u8(13);
                h.write_str(id);
                h.write_u64(items.len() as u64);
                for item in items.iter().take(nuo_ui_view::UI_VIEW_MAX_ITEMS + 1) {
                    h.write_str(&item.label);
                    if let Some(d) = &item.detail {
                        h.write_str(d);
                    }
                    if let Some(b) = &item.badge {
                        h.write_str(b);
                    }
                    h.write_u8(item.tone as u8);
                }
                if let Some(cap) = caption {
                    h.write_str(cap);
                }
                h.write_u8(u8::from(*truncated));
            }
            UiNode::Image {
                id,
                mime,
                alt,
                bytes_len,
                data,
            } => {
                h.write_u8(14);
                h.write_str(id);
                h.write_str(mime);
                if let Some(a) = alt {
                    h.write_str(a);
                }
                h.write_u64(bytes_len.unwrap_or(0) as u64);
                if let Some(d) = data {
                    h.write_str(d);
                }
            }
            UiNode::Progress {
                id,
                message,
                current,
                total,
            } => {
                h.write_u8(15);
                h.write_str(id);
                h.write_str(message);
                h.write_u64(current.unwrap_or(0));
                h.write_u64(total.unwrap_or(0));
            }
            UiNode::Canvas {
                id,
                width,
                height,
                title,
                description,
                ops,
            } => {
                h.write_u8(16);
                h.write_str(id);
                if let Some(t) = title {
                    h.write_str(t);
                }
                if let Some(d) = description {
                    h.write_str(d);
                }
                let ch = hash_canvas_ops(*width, *height, ops, 0, *width, *height);
                h.write_bytes(&ch.to_le_bytes());
            }
            UiNode::Unknown => {
                h.write_u8(255);
            }
        }
    }
    h.finish()
}

/// Simple bounded LRU-ish map using monotonic access ticks (small fixed capacities).
pub(crate) struct BoundedMap<V> {
    entries: HashMap<u128, (u64, V)>,
    tick: u64,
    cap: usize,
}

impl<V> BoundedMap<V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
            cap: cap.max(1),
        }
    }

    pub(crate) fn get(&mut self, key: u128) -> Option<&V> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.0 = tick;
        Some(&entry.1)
    }

    pub(crate) fn insert(&mut self, key: u128, value: V) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if self.entries.len() >= self.cap
            && !self.entries.contains_key(&key)
            && let Some(&evict) = self
                .entries
                .iter()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(k, _)| k)
        {
            self.entries.remove(&evict);
        }
        self.entries.insert(key, (tick, value));
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Precomputed structural summary for one `UiView` revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewMeta {
    pub(crate) supported: bool,
    pub(crate) has_external_media: bool,
}

fn contains_external_media(view: &UiView) -> bool {
    let mut stack: Vec<(&UiNode, usize)> = vec![(&view.root, 1)];
    let mut budget = nuo_ui_view::UI_VIEW_MAX_NODES;
    while let Some((node, depth)) = stack.pop() {
        if depth > nuo_ui_view::UI_VIEW_MAX_DEPTH || budget == 0 {
            break;
        }
        budget -= 1;
        match node {
            UiNode::Image { .. } | UiNode::Canvas { .. } => return true,
            UiNode::Stack { children, .. } | UiNode::Section { children, .. } => {
                for child in children {
                    stack.push((child, depth + 1));
                }
            }
            UiNode::Tabs { tabs, .. } => {
                for tab in tabs {
                    stack.push((&tab.content, depth + 1));
                }
            }
            _ => {}
        }
    }
    false
}

/// Precomputed validation, Markdown, diff, and code-numbering caches.
pub(crate) struct PreparedCache {
    meta: BoundedMap<ViewMeta>,
    markdown: BoundedMap<Arc<Vec<MarkdownBlock>>>,
    diffs: BoundedMap<Arc<Vec<DiffSpan>>>,
    code: BoundedMap<Arc<String>>,
    pub(crate) hits: u64,
    pub(crate) misses: u64,
}

impl Default for PreparedCache {
    fn default() -> Self {
        Self {
            meta: BoundedMap::new(MAX_SUPPORT_ENTRIES),
            markdown: BoundedMap::new(MAX_MARKDOWN_ENTRIES),
            diffs: BoundedMap::new(MAX_DIFF_ENTRIES),
            code: BoundedMap::new(MAX_CODE_ENTRIES),
            hits: 0,
            misses: 0,
        }
    }
}

impl PreparedCache {
    pub(crate) fn view_meta(&mut self, view_hash: u128, view: &UiView) -> ViewMeta {
        if let Some(&meta) = self.meta.get(view_hash) {
            self.hits += 1;
            return meta;
        }
        self.misses += 1;
        let supported = supported_view(view);
        let meta = ViewMeta {
            supported,
            has_external_media: supported && contains_external_media(view),
        };
        self.meta.insert(view_hash, meta);
        meta
    }

    pub(crate) fn markdown_blocks(&mut self, text: &str) -> Arc<Vec<MarkdownBlock>> {
        let key = hash_str(text);
        if let Some(blocks) = self.markdown.get(key) {
            self.hits += 1;
            return Arc::clone(blocks);
        }
        self.misses += 1;
        let blocks = Arc::new(parse_markdown_blocks(text));
        self.markdown.insert(key, Arc::clone(&blocks));
        blocks
    }

    pub(crate) fn diff_spans(&mut self, old: &str, new: &str) -> Arc<Vec<DiffSpan>> {
        let mut h = Hash128::new();
        h.write_str(old);
        h.write_str(new);
        let key = h.finish();
        if let Some(spans) = self.diffs.get(key) {
            self.hits += 1;
            return Arc::clone(spans);
        }
        self.misses += 1;
        let spans = Arc::new(compute_diff_spans(old, new));
        self.diffs.insert(key, Arc::clone(&spans));
        spans
    }

    pub(crate) fn numbered_code(
        &mut self,
        content: &str,
        start_line: Option<usize>,
    ) -> Arc<String> {
        let mut h = Hash128::new();
        h.write_str(content);
        h.write_u64(start_line.map_or(u64::MAX, |n| n as u64));
        let key = h.finish();
        if let Some(formatted) = self.code.get(key) {
            self.hits += 1;
            return Arc::clone(formatted);
        }
        self.misses += 1;
        let formatted = match start_line {
            None => content.to_string(),
            Some(base) => {
                let start = base.max(1);
                content
                    .lines()
                    .enumerate()
                    .map(|(i, line)| format!("{:>4} │ {line}", start.saturating_add(i)))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };
        let arc = Arc::new(formatted);
        self.code.insert(key, Arc::clone(&arc));
        arc
    }

    pub(crate) fn clear(&mut self) {
        self.meta.clear();
        self.markdown.clear();
        self.diffs.clear();
        self.code.clear();
    }
}

fn line_ranges(src: &str) -> Vec<(usize, usize)> {
    let base = src.as_ptr() as usize;
    src.lines()
        .map(|line| {
            let start = line.as_ptr() as usize - base;
            (start, start + line.len())
        })
        .collect()
}

/// Exact LCS line diff producing zero-copy byte spans (bounded for huge files).
pub(crate) fn compute_diff_spans(old: &str, new: &str) -> Vec<DiffSpan> {
    let a_ranges = line_ranges(old);
    let b_ranges = line_ranges(new);
    if old.is_empty() && !new.is_empty() {
        return b_ranges
            .into_iter()
            .map(|(start, end)| DiffSpan {
                kind: DiffKind::Add,
                start,
                end,
            })
            .collect();
    }
    if new.is_empty() && !old.is_empty() {
        return a_ranges
            .into_iter()
            .map(|(start, end)| DiffSpan {
                kind: DiffKind::Remove,
                start,
                end,
            })
            .collect();
    }
    let m = a_ranges.len();
    let n = b_ranges.len();
    fn slice(src: &str, r: (usize, usize)) -> &str {
        src.get(r.0..r.1).unwrap_or("")
    }

    if m.saturating_mul(n) > 160_000 {
        let mut prefix = 0;
        while prefix < m
            && prefix < n
            && slice(old, a_ranges[prefix]) == slice(new, b_ranges[prefix])
        {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < (m - prefix)
            && suffix < (n - prefix)
            && slice(old, a_ranges[m - 1 - suffix]) == slice(new, b_ranges[n - 1 - suffix])
        {
            suffix += 1;
        }
        let mut out = Vec::new();
        for &(start, end) in &a_ranges[prefix.saturating_sub(2)..prefix] {
            out.push(DiffSpan {
                kind: DiffKind::Context,
                start,
                end,
            });
        }
        for &(start, end) in &a_ranges[prefix..m - suffix] {
            out.push(DiffSpan {
                kind: DiffKind::Remove,
                start,
                end,
            });
        }
        for &(start, end) in &b_ranges[prefix..n - suffix] {
            out.push(DiffSpan {
                kind: DiffKind::Add,
                start,
                end,
            });
        }
        for &(start, end) in &a_ranges[m - suffix..(m - suffix + 2).min(m)] {
            out.push(DiffSpan {
                kind: DiffKind::Context,
                start,
                end,
            });
        }
        return out;
    }

    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in (0..m).rev() {
        let ai = slice(old, a_ranges[i]);
        for j in (0..n).rev() {
            dp[i][j] = if ai == slice(new, b_ranges[j]) {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::with_capacity(m + n);
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if slice(old, a_ranges[i]) == slice(new, b_ranges[j]) {
            let (start, end) = a_ranges[i];
            out.push(DiffSpan {
                kind: DiffKind::Context,
                start,
                end,
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            let (start, end) = a_ranges[i];
            out.push(DiffSpan {
                kind: DiffKind::Remove,
                start,
                end,
            });
            i += 1;
        } else {
            let (start, end) = b_ranges[j];
            out.push(DiffSpan {
                kind: DiffKind::Add,
                start,
                end,
            });
            j += 1;
        }
    }
    while i < m {
        let (start, end) = a_ranges[i];
        out.push(DiffSpan {
            kind: DiffKind::Remove,
            start,
            end,
        });
        i += 1;
    }
    while j < n {
        let (start, end) = b_ranges[j];
        out.push(DiffSpan {
            kind: DiffKind::Add,
            start,
            end,
        });
        j += 1;
    }
    out
}
