//! Pure conversation transcript and streaming session projection (`[INV-DESK-03]`).

use super::computer_use::{self, ComputerUse};
use std::collections::HashMap;

use nuo_protocol::{
    CommandCatalog, CommandRecord, Message, PermissionRequest, ProviderPickerSnapshot,
    QueuedMessage, Role, RoundEvent, ShellStream, StdinRequest, ThreadSnapshot, TodoItem,
    ToolOutput, ToolStream, UserQuestionRequest,
};
use nuo_ui_view::{ToolDisplaySpec, UiNode, UiTerminalLine, UiView};

/// Lightweight Markdown block representation for streaming-safe rendering in
/// `optics-ui`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading {
        level: i32,
        text: String,
    },
    Paragraph(String),
    Bullet(String),
    Ordered {
        number: usize,
        text: String,
    },
    Task {
        checked: bool,
        text: String,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    BlockQuote(String),
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}

/// Parse a Markdown string into renderable blocks (handles unclosed fenced code
/// blocks gracefully while tokens are still streaming).
pub fn parse_markdown_blocks(input: &str) -> Vec<MarkdownBlock> {
    let lines: Vec<&str> = input.lines().collect();
    let mut blocks = Vec::new();
    let mut para_lines: Vec<&str> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut quote_lines: Vec<&str> = Vec::new();

    let flush_para = |para: &mut Vec<&str>, out: &mut Vec<MarkdownBlock>| {
        if !para.is_empty() {
            out.push(MarkdownBlock::Paragraph(para.join("\n")));
            para.clear();
        }
    };
    let flush_quote = |quote: &mut Vec<&str>, out: &mut Vec<MarkdownBlock>| {
        if !quote.is_empty() {
            out.push(MarkdownBlock::BlockQuote(quote.join("\n")));
            quote.clear();
        }
    };

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed
            .strip_prefix("```")
            .or_else(|| trimmed.strip_prefix("~~~"))
        {
            flush_para(&mut para_lines, &mut blocks);
            flush_quote(&mut quote_lines, &mut blocks);
            if in_code {
                blocks.push(MarkdownBlock::CodeBlock {
                    lang: std::mem::take(&mut code_lang),
                    code: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code = false;
            } else {
                code_lang = rest.trim().to_string();
                in_code = true;
            }
            i += 1;
            continue;
        }

        if in_code {
            code_lines.push(line);
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut para_lines, &mut blocks);
            flush_quote(&mut quote_lines, &mut blocks);
            i += 1;
            continue;
        }

        if let Some(content) = trimmed.strip_prefix('>') {
            flush_para(&mut para_lines, &mut blocks);
            quote_lines.push(content.strip_prefix(' ').unwrap_or(content));
            i += 1;
            continue;
        }
        flush_quote(&mut quote_lines, &mut blocks);

        if let Some((level, text)) = parse_heading(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MarkdownBlock::Heading {
                level,
                text: text.to_string(),
            });
            i += 1;
            continue;
        }

        if is_rule(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MarkdownBlock::Rule);
            i += 1;
            continue;
        }

        // GFM-style table: header row + separator row.
        if trimmed.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]) {
            flush_para(&mut para_lines, &mut blocks);
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row = lines[i].trim();
                if row.is_empty() || !row.contains('|') {
                    break;
                }
                rows.push(split_table_row(row));
                i += 1;
            }
            blocks.push(MarkdownBlock::Table { headers, rows });
            continue;
        }

        if let Some((checked, text)) = parse_task_item(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MarkdownBlock::Task {
                checked,
                text: text.to_string(),
            });
            i += 1;
            continue;
        }

        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MarkdownBlock::Bullet(item.trim().to_string()));
            i += 1;
            continue;
        }

        if let Some((number, text)) = parse_ordered_item(trimmed) {
            flush_para(&mut para_lines, &mut blocks);
            blocks.push(MarkdownBlock::Ordered {
                number,
                text: text.to_string(),
            });
            i += 1;
            continue;
        }

        para_lines.push(line);
        i += 1;
    }

    if in_code {
        blocks.push(MarkdownBlock::CodeBlock {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    } else {
        flush_quote(&mut quote_lines, &mut blocks);
        flush_para(&mut para_lines, &mut blocks);
    }

    blocks
}

fn parse_heading(trimmed: &str) -> Option<(i32, &str)> {
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed.get(hashes..)?;
    if !rest.starts_with(' ') && !rest.is_empty() {
        return None;
    }
    Some((hashes as i32, rest.trim()))
}

fn is_rule(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

fn parse_task_item(trimmed: &str) -> Option<(bool, &str)> {
    let rest = trimmed
        .strip_prefix("- [")
        .or_else(|| trimmed.strip_prefix("* ["))
        .or_else(|| trimmed.strip_prefix("+ ["))?;
    let mut chars = rest.chars();
    let mark = chars.next()?;
    let after = chars.next()?;
    if after != ']' {
        return None;
    }
    let body = rest.get(2..)?;
    let text = body.strip_prefix(' ').unwrap_or(body);
    match mark {
        ' ' => Some((false, text.trim())),
        'x' | 'X' => Some((true, text.trim())),
        _ => None,
    }
}

fn parse_ordered_item(trimmed: &str) -> Option<(usize, &str)> {
    let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let after_digits = trimmed.get(digits..)?;
    let sep = after_digits.chars().next()?;
    if sep != '.' && sep != ')' {
        return None;
    }
    let text = after_digits.get(1..)?;
    if !text.starts_with(' ') && !text.is_empty() {
        return None;
    }
    let number = trimmed.get(..digits)?.parse().ok()?;
    Some((number, text.trim()))
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_row(trimmed);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let c = cell.trim();
            let c = c.strip_prefix(':').unwrap_or(c);
            let c = c.strip_suffix(':').unwrap_or(c);
            !c.is_empty() && c.chars().all(|ch| ch == '-')
        })
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('|').unwrap_or(trimmed);
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

/// Speaker role for a rendered chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    System,
}

impl ChatRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "You",
            Self::Assistant => "Nuo",
            Self::System => "System",
        }
    }
}

/// Execution state of one tool invocation card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCardStatus {
    Running,
    Done,
    Failed,
    Denied,
    Cancelled,
}

impl ToolCardStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Denied => "denied",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Validate bounds before recursion, including the contents of inactive tabs.
pub fn supported_view(view: &UiView) -> bool {
    fn supported(node: &UiNode) -> bool {
        match node {
            UiNode::Unknown => false,
            UiNode::Stack { children, .. } | UiNode::Section { children, .. } => {
                children.iter().all(supported)
            }
            UiNode::Tabs { tabs, .. } => tabs.iter().all(|tab| supported(&tab.content)),
            _ => true,
        }
    }
    view.version == nuo_ui_view::UI_VIEW_SCHEMA_VERSION && view.is_valid() && supported(&view.root)
}

/// Normalize external views before any card header, disclosure or widget
/// uses their metadata. Keep only fallback text and failure on degradation.
fn project_view(view: &UiView) -> UiView {
    if supported_view(view) {
        return view.clone();
    }
    let fallback = nuo_ui_view::bounded_fallback(view, nuo_ui_view::UI_VIEW_DEGRADED_BYTES);
    UiView::new(UiNode::text("fallback", fallback), fallback).with_failed(view.failed)
}

/// Look up declarative [`ToolDisplaySpec`] for a tool name (handling optional
/// `namespace:tool` prefixes).
pub fn resolve_tool_display<'a>(
    map: &'a std::collections::BTreeMap<String, ToolDisplaySpec>,
    name: &str,
) -> Option<&'a ToolDisplaySpec> {
    if let Some(spec) = map.get(name) {
        return Some(spec);
    }
    name.split_once(':').and_then(|(_, base)| map.get(base))
}

/// Format a collapsed tool card title from declarative [`ToolDisplaySpec`]
/// metadata, call arguments, and optional result `UiView::summary`.
pub fn format_tool_header(
    tool_display: &std::collections::BTreeMap<String, ToolDisplaySpec>,
    workspace_root: Option<&std::path::Path>,
    card: &ToolCard,
) -> String {
    if let Some(title) = computer_use::label(&card.name) {
        return title.into();
    }
    let base = if let Some(spec) = resolve_tool_display(tool_display, &card.name) {
        let parsed = serde_json::from_str::<serde_json::Value>(&card.arguments).ok();
        let obj = parsed.as_ref().and_then(serde_json::Value::as_object);
        spec.format_summary(
            &card.name,
            |key| {
                obj.and_then(|m| m.get(key)).and_then(|v| match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    serde_json::Value::Bool(b) => Some(b.to_string()),
                    _ => None,
                })
            },
            workspace_root,
        )
    } else {
        nuo_ui_view::prettify_tool_name(&card.name)
    };

    match card.ui_view.as_ref().and_then(|v| v.summary.as_deref()) {
        Some(summary) if !summary.is_empty() && summary != base => {
            format!("{base} · {summary}")
        }
        _ => base,
    }
}

/// Collapsible card representing a tool call and its output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCard {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub status: ToolCardStatus,
    pub duration_ms: Option<u64>,
    pub output: String,
    /// Optional declarative [`UiView`] emitted by the Tool Plugin ([ADR-0021]).
    /// When `None`, the UI renders its universal fallback template.
    pub ui_view: Option<UiView>,
}

/// One settled message in the conversation stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub text: String,
    pub reasoning: Option<String>,
    pub reasoning_expanded: bool,
    pub tool_cards: Vec<ToolCard>,
    /// Multi-agent room speaker attribution (ADR-0050). `None` for single-agent threads.
    pub speaker_id: Option<String>,
    pub speaker_name: Option<String>,
}

/// Active human-in-the-loop permission confirmation prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPermission {
    pub thread_id: String,
    pub request: PermissionRequest,
}

/// Active `ask_user` interactive prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingQuestion {
    pub thread_id: String,
    pub request: UserQuestionRequest,
    /// Selected option labels per question index.
    pub selected: Vec<Vec<String>>,
}

impl PendingQuestion {
    pub fn new(thread_id: String, request: UserQuestionRequest) -> Self {
        let selected = vec![Vec::new(); request.questions.len()];
        Self {
            thread_id,
            request,
            selected,
        }
    }
}

/// Active interactive command stdin prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingStdin {
    pub thread_id: String,
    pub request: StdinRequest,
}

/// Selectable provider/model option projected from [`ProviderPickerSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub provider: String,
    pub provider_name: String,
    pub model: String,
    pub display_name: String,
    pub key_ready: bool,
    pub favorite: bool,
    pub last_used_ms: Option<u64>,
    pub effort: Option<String>,
    pub thinking: Option<bool>,
    pub effort_levels: Vec<String>,
    pub protocol: String,
    pub base_url: String,
    pub builtin: bool,
    pub context_window: usize,
}

impl ModelOption {
    pub fn from_picker(snap: &ProviderPickerSnapshot) -> Vec<Self> {
        let mut out = Vec::new();
        for row in &snap.rows {
            if row.models.is_empty() {
                if !row.model.is_empty() {
                    out.push(Self {
                        provider: row.id.clone(),
                        provider_name: row.name.clone(),
                        model: row.model.clone(),
                        display_name: row.model.clone(),
                        key_ready: row.key_ready,
                        favorite: false,
                        last_used_ms: row.last_used_ms,
                        effort: None,
                        thinking: None,
                        effort_levels: Vec::new(),
                        protocol: row.protocol.clone(),
                        base_url: row.base_url.clone(),
                        builtin: row.builtin,
                        context_window: 0,
                    });
                }
            } else {
                for model in &row.models {
                    let info = row.model_info.iter().find(|m| &m.model == model);
                    out.push(Self {
                        provider: row.id.clone(),
                        provider_name: row.name.clone(),
                        model: model.clone(),
                        display_name: info
                            .and_then(|m| m.name.clone())
                            .unwrap_or_else(|| model.clone()),
                        key_ready: row.key_ready,
                        favorite: info.is_some_and(|m| m.favorite),
                        last_used_ms: info.and_then(|m| m.last_used_ms).or(row.last_used_ms),
                        effort: info.and_then(|m| m.effort.clone()),
                        thinking: info.and_then(|m| m.thinking),
                        effort_levels: info.map(|m| m.effort_levels.clone()).unwrap_or_default(),
                        protocol: info
                            .map(|m| m.protocol.clone())
                            .filter(|p| !p.is_empty())
                            .unwrap_or_else(|| row.protocol.clone()),
                        base_url: row.base_url.clone(),
                        builtin: row.builtin,
                        context_window: info.map(|m| m.context_window).unwrap_or(0),
                    });
                }
            }
        }
        out
    }

    pub fn display_label(&self) -> String {
        format!("{}/{}", self.provider_name, self.display_name)
    }
}

/// Sidebar summary row for a thread (resident or dormant).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadItem {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub status: String,
    pub message_count: usize,
    pub updated_at: u64,
}

/// Ephemeral client-side UI state for declarative [`UiView`] nodes ([ADR-0021]).
///
/// Keyed by `<tool_card_id>::<node_id>` so each tool card's collapsible sections,
/// trees, and tabs remain independent and survive live view refreshes without
/// polluting backend domain state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiViewState {
    /// Overrides for collapsible `Section` / `Tree` open state (`true` = open).
    pub open_overrides: HashMap<String, bool>,
    /// Selected tab index per `Tabs` node key.
    pub active_tabs: HashMap<String, usize>,
    /// Explicit local choices survive a tool preview, completion and replay.
    card_overrides: HashMap<String, bool>,
}

impl UiViewState {
    pub fn card_expanded(
        &self,
        card: &ToolCard,
        display: &std::collections::BTreeMap<String, ToolDisplaySpec>,
    ) -> bool {
        if let Some(&expanded) = self.card_overrides.get(&card.id) {
            return expanded;
        }
        match card.status {
            ToolCardStatus::Failed | ToolCardStatus::Denied => return true,
            ToolCardStatus::Cancelled => return false,
            ToolCardStatus::Running | ToolCardStatus::Done => {}
        }
        // A progress view may arrive before the final result. Only the final
        // view replaces the descriptor hint, including an explicit false.
        if let Some(view) = &card.ui_view
            && (card.status == ToolCardStatus::Done || view.default_expanded)
        {
            return view.default_expanded;
        }
        resolve_tool_display(display, &card.name)
            .is_some_and(|spec| spec.has_inline_body && spec.default_expanded)
    }

    pub fn set_card_expanded(&mut self, call_id: String, expanded: bool) {
        self.card_overrides.insert(call_id, expanded);
    }

    pub fn is_open(&self, key: &str, default_open: bool) -> bool {
        self.open_overrides
            .get(key)
            .copied()
            .unwrap_or(default_open)
    }

    pub fn toggle_open(&mut self, key: String, default_open: bool) {
        let next = !self.is_open(&key, default_open);
        self.open_overrides.insert(key, next);
    }

    pub fn active_tab(&self, key: &str, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        self.active_tabs.get(key).copied().unwrap_or(0).min(len - 1)
    }

    pub fn select_tab(&mut self, key: String, index: usize) {
        self.active_tabs.insert(key, index);
    }
}

/// Only the selected thread owns an MCP dialog. Closing it drops its snapshot.
#[derive(Debug, Clone)]
pub enum McpPanel {
    Loading,
    Reconnecting(String),
    Ready(Vec<nuo_protocol::McpServerInfo>),
    Unavailable,
}

impl McpPanel {
    pub fn pending(&self) -> bool {
        matches!(self, Self::Loading | Self::Reconnecting(_))
    }
}

/// Active conversation view state for the currently subscribed thread.
#[derive(Debug, Clone, Default)]
pub struct SessionView {
    pub thread_id: Option<String>,
    pub(super) blank_target: Option<super::SessionTarget>,
    /// Only an explicit Send on the new thread page can schedule this handoff.
    pub(crate) first_prompt: Option<String>,
    pub(super) snapshot_received: bool,
    pub(crate) computer: Option<ComputerUse>,
    pub mcp_panel: Option<McpPanel>,
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub thinking: Option<bool>,
    pub round_counter: u64,
    pub available_models: Vec<ModelOption>,
    pub provider_picker: Option<ProviderPickerSnapshot>,
    pub context_tokens: Option<usize>,
    pub todos: Vec<TodoItem>,
    pub commands: Vec<CommandRecord>,
    pub command_catalog: CommandCatalog,
    pub tool_display: std::collections::BTreeMap<String, ToolDisplaySpec>,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub room: Option<nuo_protocol::RoomConfig>,
    pub active_speaker: Option<(String, String)>,
    pub workspace_root: Option<std::path::PathBuf>,
    pub queue: Vec<QueuedMessage>,
    pub queue_paused: bool,
    pub unattended: bool,
    pub confinement: Option<bool>,
    pub messages: Vec<ChatMessage>,
    pub streaming_text: String,
    pub streaming_reasoning: String,
    pub streaming_reasoning_expanded: bool,
    pub streaming_tools: Vec<ToolCard>,
    pub ui_view_state: UiViewState,
    pub is_streaming: bool,
    pub activity: Option<String>,
    pub pending_permission: Option<PendingPermission>,
    pub pending_question: Option<PendingQuestion>,
    pub pending_stdin: Option<PendingStdin>,
    /// One-shot handoff from `RoundEvent::UnsentInput` back into the composer.
    pub restore_prompt: Option<String>,
    /// One-shot toast raised by an in-round notice, consumed by the reducer.
    pub toast_notice: Option<(String, bool)>,
}

impl SessionView {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn transcript_empty(&self) -> bool {
        self.messages.is_empty()
            && self.streaming_text.is_empty()
            && self.streaming_reasoning.is_empty()
            && self.streaming_tools.is_empty()
            && self.commands.is_empty()
            && !self.is_streaming
    }

    /// Human-readable display label for the active agent, preferring `agent_name`
    /// and falling back to `agent_id` on older servers.
    #[must_use]
    pub fn active_agent_label(&self) -> Option<&str> {
        self.agent_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.agent_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    }

    /// Header identity label: shows the multi-agent Room label when in a room,
    /// otherwise falls back to [`Self::active_agent_label`].
    #[must_use]
    pub fn header_identity_label(&self) -> Option<String> {
        if let Some(room) = &self.room {
            return Some(room.header_label());
        }
        self.active_agent_label().map(str::to_string)
    }

    fn apply_harness(&mut self, harness: &nuo_protocol::HarnessSnapshot) {
        self.round_counter = harness.round_counter;
        self.unattended = harness.unattended;
        self.confinement = Some(harness.confined);
        if let Some(role) = &harness.role {
            let changed = self.agent_id.as_deref() != Some(role.as_str());
            self.agent_id = Some(role.clone());
            if let Some(name) = harness
                .agent_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                self.agent_name = Some(name.to_string());
            } else if changed {
                self.agent_name = None;
            }
        } else if let Some(name) = harness
            .agent_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.agent_name = Some(name.to_string());
        }
        if let Some(ws) = harness.workspace.as_deref() {
            self.workspace_root = Some(std::path::PathBuf::from(ws));
        } else if self.agent_id.is_some() {
            self.workspace_root = None;
        }
        self.room = harness.room.clone();
        if self.room.is_none() {
            self.active_speaker = None;
        }
    }

    /// Replace the active transcript from an authoritative [`ThreadSnapshot`],
    /// preserving historical assistant tool calls paired with their `Role::Tool`
    /// results.
    pub fn apply_snapshot(&mut self, snap: &ThreadSnapshot) {
        self.snapshot_received = true;
        self.computer = None;
        if self.thread_id.as_deref() != Some(&snap.thread_id) {
            self.ui_view_state = UiViewState::default();
        }
        self.thread_id = Some(snap.thread_id.clone());
        self.provider = snap.provider.clone();
        self.model = snap.model.clone();
        self.effort = snap.effort.clone();
        self.thinking = snap.thinking;
        self.round_counter = snap.round_counter;
        self.context_tokens = snap.context_tokens.as_ref().map(|c| c.tokens);
        self.provider_picker = snap.provider_picker.clone();
        if let Some(picker) = &snap.provider_picker {
            self.available_models = ModelOption::from_picker(picker);
        }
        self.todos = snap.todos.clone();
        self.commands = snap.commands.clone();
        self.command_catalog = snap.command_catalog.clone().unwrap_or_default();
        self.tool_display = snap.tool_display.clone();
        self.agent_id = None;
        self.agent_name = None;
        self.room = None;
        self.active_speaker = None;
        self.workspace_root = None;
        self.unattended = false;
        self.confinement = None;
        if let Some(harness) = &snap.harness_state {
            self.apply_harness(harness);
        }
        self.queue.clear();
        self.queue_paused = false;
        self.activity = snap.activity.clone();
        self.messages = project_messages(&snap.messages);
        self.streaming_text.clear();
        self.streaming_reasoning.clear();
        self.streaming_tools.clear();
        self.is_streaming = false;
        self.pending_permission = None;
        self.pending_question = None;
        self.pending_stdin = None;
        self.restore_prompt = None;
    }

    /// Append an optimistic user prompt message when the user submits.
    pub fn push_user_message(&mut self, text: String) {
        self.computer = None;
        self.messages.push(ChatMessage {
            role: ChatRole::User,
            text,
            reasoning: None,
            reasoning_expanded: false,
            tool_cards: Vec::new(),
            speaker_id: None,
            speaker_name: None,
        });
        self.is_streaming = true;
        self.activity = Some("Waiting for model...".to_string());
    }

    /// Apply a live [`RoundEvent`] for the active thread.
    pub fn apply_round_event(&mut self, thread_id: &str, event: &RoundEvent) {
        ComputerUse::observe(&mut self.computer, event);
        match event {
            RoundEvent::SpeakerStarted {
                agent_id,
                agent_name,
            } => {
                self.flush_pending_stream();
                self.active_speaker = Some((agent_id.clone(), agent_name.clone()));
                self.is_streaming = true;
                self.activity = Some(format!("{agent_name} speaking…"));
            }
            RoundEvent::TurnStarted | RoundEvent::StreamStart => {
                self.is_streaming = true;
            }
            RoundEvent::Activity(text) => {
                self.activity = Some(text.clone());
            }
            RoundEvent::Notice(notice) => {
                let mut text = notice.title.clone();
                if let Some(body) = &notice.body
                    && !body.trim().is_empty()
                {
                    text.push_str(" — ");
                    text.push_str(body);
                }
                let fault = notice.severity.is_fault();
                self.toast_notice = Some((text.clone(), fault));
                if !matches!(notice.kind, nuo_protocol::NoticeKind::CommandAck) {
                    self.messages.push(ChatMessage {
                        role: ChatRole::System,
                        text,
                        reasoning: None,
                        reasoning_expanded: false,
                        tool_cards: Vec::new(),
                        speaker_id: None,
                        speaker_name: None,
                    });
                }
            }
            RoundEvent::ContextTokens(snap) => {
                self.context_tokens = Some(snap.tokens);
            }
            RoundEvent::TodosUpdated(list) => {
                self.todos = list.items.clone();
            }
            RoundEvent::QueueUpdated { items, paused } => {
                self.queue = items.clone();
                self.queue_paused = *paused;
            }
            RoundEvent::FollowUpStarted(msg) | RoundEvent::SteerAdmitted(msg) => {
                if let Some(existing) = self.queue.iter().position(|q| q.id == msg.id) {
                    self.queue.remove(existing);
                }
                let text = msg.display_text.clone().unwrap_or_else(|| msg.text.clone());
                let already = matches!(
                    self.messages.last(),
                    Some(ChatMessage { role: ChatRole::User, text: t, .. }) if *t == text
                );
                if !already && !text.trim().is_empty() {
                    self.messages.push(ChatMessage {
                        role: ChatRole::User,
                        text,
                        reasoning: None,
                        reasoning_expanded: false,
                        tool_cards: Vec::new(),
                        speaker_id: None,
                        speaker_name: None,
                    });
                }
                self.is_streaming = true;
            }
            RoundEvent::UnattendedChanged(enabled) => {
                self.unattended = *enabled;
            }
            RoundEvent::ConfinementChanged(enabled) => {
                self.confinement = Some(*enabled);
            }
            RoundEvent::HarnessState(harness) => {
                self.apply_harness(harness);
            }
            RoundEvent::RetryScheduled {
                attempt,
                max_attempts,
                message,
                ..
            } => {
                self.activity = Some(format!("Retrying ({attempt}/{max_attempts})… {message}"));
            }
            RoundEvent::CommandResult {
                name,
                args,
                result,
                effect,
            } => {
                let _ = effect;
                let record =
                    CommandRecord::new(name.clone(), args.clone()).with_result(result.clone());
                self.commands.push(record);
            }
            RoundEvent::StreamDelta(delta) => {
                self.is_streaming = true;
                self.streaming_text.push_str(delta);
            }
            RoundEvent::StreamReasoningDelta(delta) => {
                self.is_streaming = true;
                self.streaming_reasoning.push_str(delta);
            }
            RoundEvent::StreamReasoningEnd(full) if !full.is_empty() => {
                self.streaming_reasoning = full.clone();
            }
            RoundEvent::StreamEnd(full) => {
                let text = if full.is_empty() {
                    std::mem::take(&mut self.streaming_text)
                } else {
                    self.streaming_text.clear();
                    full.clone()
                };
                self.commit_streaming_assistant(text);
            }
            RoundEvent::StreamDiscard => {
                self.streaming_text.clear();
                self.streaming_reasoning.clear();
            }
            RoundEvent::Text(text) if !text.is_empty() => {
                self.commit_streaming_assistant(text.clone());
            }
            RoundEvent::ToolCallStarted { id, name } => {
                self.is_streaming = true;
                if !self.streaming_tools.iter().any(|c| c.id == *id) {
                    self.streaming_tools.push(ToolCard {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: String::new(),
                        status: ToolCardStatus::Running,
                        duration_ms: None,
                        output: String::new(),
                        ui_view: None,
                    });
                }
            }
            RoundEvent::ToolInputProgress { id, arguments, .. } => {
                if let Some(args) = arguments
                    && let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id)
                    && !computer_use::private(&card.name)
                {
                    card.arguments = args.clone();
                }
            }
            RoundEvent::ToolCall {
                id,
                name,
                arguments,
            } => {
                self.is_streaming = true;
                let arguments = if computer_use::private(name) {
                    String::new()
                } else {
                    arguments.clone()
                };
                if let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id) {
                    card.arguments = arguments;
                } else {
                    self.streaming_tools.push(ToolCard {
                        id: id.clone(),
                        name: name.clone(),
                        arguments,
                        status: ToolCardStatus::Running,
                        duration_ms: None,
                        output: String::new(),
                        ui_view: None,
                    });
                }
            }
            RoundEvent::ToolCallsRetracted { ids } => {
                self.streaming_tools.retain(|c| !ids.contains(&c.id));
            }
            RoundEvent::ToolPreview { id, name, preview } => {
                let preview_view = preview.as_patch().to_ui_view();
                if let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id) {
                    card.ui_view = preview_view;
                } else {
                    self.streaming_tools.push(ToolCard {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: String::new(),
                        status: ToolCardStatus::Running,
                        duration_ms: None,
                        output: String::new(),
                        ui_view: preview_view,
                    });
                }
            }
            RoundEvent::ToolStream { id, stream } => {
                if let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id) {
                    match stream {
                        ToolStream::Stdout(chunk) => {
                            card.output.push_str(chunk);
                            append_live_terminal_chunk(card, ShellStream::Out, chunk);
                        }
                        ToolStream::Stderr(chunk) => {
                            card.output.push_str(chunk);
                            append_live_terminal_chunk(card, ShellStream::Err, chunk);
                        }
                        ToolStream::Progress(progress) => {
                            let rendered = progress.render();
                            if !rendered.is_empty() {
                                if !card.output.is_empty() && !card.output.ends_with('\n') {
                                    card.output.push('\n');
                                }
                                card.output.push_str(&rendered);
                                card.ui_view = Some(
                                    UiView::new(
                                        UiNode::progress(
                                            "progress",
                                            &progress.message,
                                            progress.current,
                                            progress.total,
                                        ),
                                        rendered.clone(),
                                    )
                                    .with_summary(rendered),
                                );
                            }
                        }
                    }
                }
            }
            RoundEvent::ToolResult {
                id,
                name,
                output,
                structured,
                duration_ms,
            } => {
                let unconfirmed = computer_use::operation(name) == Some("act")
                    && structured
                        .structured_value()
                        .is_none_or(|data| data["disposition"] != "dispatched");
                let status = match structured {
                    ToolOutput::PermissionDenied { .. } => ToolCardStatus::Denied,
                    other if other.is_error() || unconfirmed => ToolCardStatus::Failed,
                    _ => ToolCardStatus::Done,
                };
                let output = if computer_use::private(name) {
                    match (computer_use::operation(name), status) {
                        (_, ToolCardStatus::Denied) => "Permission denied.".into(),
                        (Some("act"), ToolCardStatus::Done) => {
                            "Input dispatched. Check the next capture for the effect.".into()
                        }
                        (Some("act"), _) => {
                            "Delivery not confirmed. Check the window before retrying.".into()
                        }
                        (_, ToolCardStatus::Done) => {
                            "Capture received. Images stay out of transcript exports.".into()
                        }
                        _ => "Capture failed.".into(),
                    }
                } else {
                    output.clone()
                };
                let ui_view = match structured {
                    _ if computer_use::private(name) => None,
                    ToolOutput::View { view, failed, .. } => {
                        Some(project_view(view).with_failed(*failed))
                    }
                    _ => structured.to_ui_view(),
                };
                if let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id) {
                    card.status = status;
                    card.duration_ms = Some(*duration_ms);
                    card.output = output;
                    card.ui_view = ui_view;
                } else {
                    self.streaming_tools.push(ToolCard {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: String::new(),
                        status,
                        duration_ms: Some(*duration_ms),
                        output,
                        ui_view,
                    });
                }
            }
            RoundEvent::ToolCancelled { id, .. } => {
                if let Some(card) = self.streaming_tools.iter_mut().find(|c| c.id == *id) {
                    card.status = ToolCardStatus::Cancelled;
                }
            }
            RoundEvent::PermissionRequest(req) => {
                self.pending_permission = Some(PendingPermission {
                    thread_id: thread_id.to_string(),
                    request: req.clone(),
                });
            }
            RoundEvent::UserQuestionRequest(req) => {
                self.pending_question =
                    Some(PendingQuestion::new(thread_id.to_string(), req.clone()));
            }
            RoundEvent::StdinRequest(req) => {
                self.pending_stdin = Some(PendingStdin {
                    thread_id: thread_id.to_string(),
                    request: req.clone(),
                });
            }
            RoundEvent::UnsentInput { prompt, .. } => {
                self.restore_prompt = Some(prompt.clone());
                if let Some(last) = self.messages.last()
                    && last.role == ChatRole::User
                    && last.text == *prompt
                {
                    self.messages.pop();
                }
                self.is_streaming = false;
                self.activity = None;
            }
            RoundEvent::Compacted {
                archived_messages,
                window_tokens_before,
                window_tokens_after,
                summary,
                ..
            } => {
                let mut text = format!(
                    "Context compacted: {archived_messages} messages archived ({window_tokens_before} → {window_tokens_after} tokens)"
                );
                if let Some(summary) = summary
                    && !summary.trim().is_empty()
                {
                    text.push_str(" — ");
                    text.push_str(summary);
                }
                self.messages.push(ChatMessage {
                    role: ChatRole::System,
                    text,
                    reasoning: None,
                    reasoning_expanded: false,
                    tool_cards: Vec::new(),
                    speaker_id: None,
                    speaker_name: None,
                });
            }
            RoundEvent::RoundInterrupted(interrupt) => {
                self.flush_pending_stream();
                self.active_speaker = None;
                self.is_streaming = false;
                self.activity = None;
                self.pending_permission = None;
                self.pending_question = None;
                self.pending_stdin = None;
                self.messages.push(ChatMessage {
                    role: ChatRole::System,
                    text: format!("Stopped: {}", interrupt.label()),
                    reasoning: None,
                    reasoning_expanded: false,
                    tool_cards: Vec::new(),
                    speaker_id: None,
                    speaker_name: None,
                });
            }
            RoundEvent::RoundCompleted(summary) => {
                self.flush_pending_stream();
                self.active_speaker = None;
                self.is_streaming = false;
                self.activity = None;
                self.round_counter = self.round_counter.max(summary.round);
                self.pending_permission = None;
                self.pending_question = None;
                self.pending_stdin = None;
            }
            RoundEvent::Error(err) => {
                self.pending_permission = None;
                self.flush_pending_stream();
                self.active_speaker = None;
                self.messages.push(ChatMessage {
                    role: ChatRole::System,
                    text: format!("Error: {err}"),
                    reasoning: None,
                    reasoning_expanded: false,
                    tool_cards: Vec::new(),
                    speaker_id: None,
                    speaker_name: None,
                });
                self.is_streaming = false;
                self.activity = None;
            }
            _ => {}
        }
    }

    fn commit_streaming_assistant(&mut self, text: String) {
        let reasoning = if self.streaming_reasoning.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.streaming_reasoning))
        };
        let tool_cards = std::mem::take(&mut self.streaming_tools);
        if text.is_empty() && reasoning.is_none() && tool_cards.is_empty() {
            return;
        }
        let (speaker_id, speaker_name) = match &self.active_speaker {
            Some((id, name)) => (Some(id.clone()), Some(name.clone())),
            None => (None, None),
        };
        self.messages.push(ChatMessage {
            role: ChatRole::Assistant,
            text,
            reasoning,
            reasoning_expanded: false,
            tool_cards,
            speaker_id,
            speaker_name,
        });
    }

    fn flush_pending_stream(&mut self) {
        let text = std::mem::take(&mut self.streaming_text);
        self.commit_streaming_assistant(text);
    }
}

/// Incrementally maintain a live `UiNode::Terminal` view while stdout/stderr
/// chunks stream in before `ToolResult` settles.
fn append_live_terminal_chunk(card: &mut ToolCard, stream: ShellStream, chunk: &str) {
    let command = serde_json::from_str::<serde_json::Value>(&card.arguments)
        .ok()
        .and_then(|v| {
            v.get("command")
                .and_then(|c| c.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let view = card.ui_view.get_or_insert_with(|| {
        UiView::new(
            UiNode::Terminal {
                id: "live_terminal".into(),
                command,
                lines: Vec::new(),
                exit: None,
                termination: Default::default(),
                truncated: false,
                note: None,
            },
            String::new(),
        )
    });
    view.fallback.push_str(chunk);
    if let UiNode::Terminal { lines, .. } = &mut view.root {
        for line in chunk.lines() {
            lines.push(UiTerminalLine {
                stream,
                text: line.to_string(),
            });
        }
        view.summary = Some(format!("streaming · {} lines", lines.len()));
    }
}

/// Project durable protocol [`Message`] rows into UI [`ChatMessage`]s, pairing
/// `Role::Tool` results back onto their originating assistant `ToolCard`s.
fn project_messages(messages: &[Message]) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = Vec::new();
    for msg in messages {
        if msg.hidden {
            continue;
        }
        if msg.role == Role::Tool {
            let output = msg
                .display_content
                .as_deref()
                .unwrap_or(&msg.content)
                .to_string();
            if let Some(call_id) = msg.tool_call_id.as_deref() {
                let mut attached = false;
                for prev in out.iter_mut().rev() {
                    if let Some(card) = prev.tool_cards.iter_mut().find(|c| c.id == call_id) {
                        if computer_use::private(&card.name) {
                            card.output = "Private tool details omitted.".into();
                            attached = true;
                            break;
                        }
                        card.output = output.clone();
                        card.ui_view = msg.ui_view.as_ref().map(project_view);
                        let is_failed = card.ui_view.as_ref().is_some_and(|v| v.failed);
                        card.status = if is_failed {
                            ToolCardStatus::Failed
                        } else {
                            ToolCardStatus::Done
                        };
                        attached = true;
                        break;
                    }
                }
                if !attached && (!output.is_empty() || msg.ui_view.is_some()) {
                    let bounded = msg.ui_view.as_ref().map(project_view);
                    let is_failed = bounded.as_ref().is_some_and(|v| v.failed);
                    out.push(ChatMessage {
                        role: ChatRole::System,
                        text: String::new(),
                        reasoning: None,
                        reasoning_expanded: false,
                        tool_cards: vec![ToolCard {
                            id: call_id.to_string(),
                            name: "tool".to_string(),
                            arguments: String::new(),
                            status: if is_failed {
                                ToolCardStatus::Failed
                            } else {
                                ToolCardStatus::Done
                            },
                            duration_ms: None,
                            output,
                            ui_view: bounded,
                        }],
                        speaker_id: None,
                        speaker_name: None,
                    });
                }
            }
            continue;
        }

        let role = match msg.role {
            Role::User => ChatRole::User,
            Role::Assistant => ChatRole::Assistant,
            Role::System => ChatRole::System,
            Role::Tool => continue,
        };
        let text = msg
            .display_content
            .as_deref()
            .unwrap_or(&msg.content)
            .to_string();
        let tool_cards: Vec<ToolCard> = msg
            .tool_calls
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|call| ToolCard {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: if computer_use::private(&call.name) {
                    String::new()
                } else {
                    call.arguments.clone()
                },
                status: ToolCardStatus::Done,
                duration_ms: None,
                output: String::new(),
                ui_view: None,
            })
            .collect();

        if text.is_empty() && msg.reasoning_content.is_none() && tool_cards.is_empty() {
            continue;
        }
        out.push(ChatMessage {
            role,
            text,
            reasoning: msg.reasoning_content.clone(),
            reasoning_expanded: false,
            tool_cards,
            speaker_id: msg.speaker_id.clone(),
            speaker_name: msg.speaker_name.clone(),
        });
    }
    out
}

/// Extract a plain-text transcript for copy/export.
pub fn transcript_markdown(thread_title: &str, session: &SessionView) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {thread_title}\n\n"));
    for message in &session.messages {
        let heading = if message.role == ChatRole::Assistant
            && let Some(speaker) = message
                .speaker_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            speaker
        } else {
            message.role.label()
        };
        out.push_str(&format!("## {heading}\n\n"));
        if let Some(reasoning) = &message.reasoning {
            out.push_str("<details>\n<summary>Reasoning</summary>\n\n");
            out.push_str(reasoning);
            out.push_str("\n\n</details>\n\n");
        }
        for card in &message.tool_cards {
            out.push_str(&format!(
                "### Tool: {} ({})\n\n```\n{}\n```\n\n",
                card.name,
                card.status.label(),
                card.output
            ));
        }
        if !message.text.is_empty() {
            out.push_str(&message.text);
            out.push_str("\n\n");
        }
    }
    if !session.streaming_text.is_empty() {
        out.push_str("## Nuo\n\n");
        out.push_str(&session.streaming_text);
        out.push('\n');
    }
    out
}

/// Helper used by tests and reducers to count find matches in a message.
pub fn message_matches(message: &ChatMessage, query: &str) -> bool {
    if query.is_empty() {
        return false;
    }
    let q = query.to_lowercase();
    message.text.to_lowercase().contains(&q)
        || message
            .reasoning
            .as_deref()
            .is_some_and(|r| r.to_lowercase().contains(&q))
        || message.tool_cards.iter().any(|c| {
            c.name.to_lowercase().contains(&q)
                || c.output.to_lowercase().contains(&q)
                || c.arguments.to_lowercase().contains(&q)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::{CommandEffect, CommandResult, ToolCall};
    use std::collections::BTreeMap;

    #[test]
    fn markdown_parser_handles_headings_bullets_and_code_blocks() {
        let src = "# Title\nHello world\n- item one\n```rust\nfn main() {}\n```\nTrailing";
        let blocks = parse_markdown_blocks(src);
        assert_eq!(
            blocks,
            vec![
                MarkdownBlock::Heading {
                    level: 1,
                    text: "Title".to_string()
                },
                MarkdownBlock::Paragraph("Hello world".to_string()),
                MarkdownBlock::Bullet("item one".to_string()),
                MarkdownBlock::CodeBlock {
                    lang: "rust".to_string(),
                    code: "fn main() {}".to_string()
                },
                MarkdownBlock::Paragraph("Trailing".to_string()),
            ]
        );
    }

    #[test]
    fn markdown_parser_handles_unclosed_streaming_fence() {
        let blocks = parse_markdown_blocks("```python\nprint(1)");
        assert_eq!(
            blocks,
            vec![MarkdownBlock::CodeBlock {
                lang: "python".to_string(),
                code: "print(1)".to_string(),
            }]
        );
    }

    #[test]
    fn markdown_parser_supports_tasks_tables_quotes_and_rules() {
        let blocks = parse_markdown_blocks(
            "2. second\n- [x] done\n- [ ] todo\n> quoted\n---\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        assert!(matches!(
            &blocks[0],
            MarkdownBlock::Ordered { number: 2, .. }
        ));
        assert!(matches!(
            &blocks[1],
            MarkdownBlock::Task { checked: true, .. }
        ));
        assert!(matches!(
            &blocks[2],
            MarkdownBlock::Task { checked: false, .. }
        ));
        assert!(matches!(&blocks[3], MarkdownBlock::BlockQuote(_)));
        assert_eq!(blocks[4], MarkdownBlock::Rule);
        assert_eq!(
            blocks[5],
            MarkdownBlock::Table {
                headers: vec!["A".into(), "B".into()],
                rows: vec![vec!["1".into(), "2".into()]],
            }
        );
    }

    #[test]
    fn session_view_streams_text_reasoning_and_tool_output() {
        let mut view = SessionView::default();
        view.apply_round_event("t1", &RoundEvent::StreamStart);
        view.apply_round_event("t1", &RoundEvent::StreamReasoningDelta("think".to_string()));
        view.apply_round_event("t1", &RoundEvent::StreamDelta("hi ".to_string()));
        view.apply_round_event("t1", &RoundEvent::StreamDelta("there".to_string()));
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolCall {
                id: "c1".to_string(),
                name: "exec".to_string(),
                arguments: "{\"cmd\":\"echo ok\"}".to_string(),
            },
        );
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolStream {
                id: "c1".to_string(),
                stream: ToolStream::Stdout("ok\n".to_string()),
            },
        );
        view.apply_round_event("t1", &RoundEvent::StreamEnd(String::new()));
        assert_eq!(view.messages.len(), 1);
        assert_eq!(view.messages[0].text, "hi there");
        assert_eq!(view.messages[0].reasoning.as_deref(), Some("think"));
        assert_eq!(view.messages[0].tool_cards.len(), 1);
        assert_eq!(view.messages[0].tool_cards[0].output, "ok\n");
    }

    #[test]
    fn session_view_tracks_todos_queue_commands_and_unsent_input() {
        let mut view = SessionView::default();
        let mut list = nuo_protocol::TodoList::default();
        list.items.push(TodoItem {
            id: nuo_protocol::TodoId(1),
            content: "Write tests".into(),
            status: nuo_protocol::TodoStatus::InProgress,
            created_at: 0,
            updated_at: 0,
        });
        view.apply_round_event("t1", &RoundEvent::TodosUpdated(list));
        assert_eq!(view.todos.len(), 1);

        let queued = QueuedMessage {
            id: "q1".into(),
            text: "follow up".into(),
            display_text: None,
            images: Vec::new(),
            sent_at_ms: None,
        };
        view.apply_round_event(
            "t1",
            &RoundEvent::QueueUpdated {
                items: vec![queued.clone()],
                paused: true,
            },
        );
        assert_eq!(view.queue.len(), 1);
        assert!(view.queue_paused);
        view.apply_round_event("t1", &RoundEvent::FollowUpStarted(queued));
        assert!(view.queue.is_empty());
        assert_eq!(view.messages.last().unwrap().text, "follow up");

        view.apply_round_event(
            "t1",
            &RoundEvent::CommandResult {
                name: "compact".into(),
                args: String::new(),
                result: CommandResult::Ack {
                    title: "Compacted".into(),
                    detail: None,
                },
                effect: CommandEffect::Mutation,
            },
        );
        assert_eq!(view.commands.len(), 1);

        view.push_user_message("draft".into());
        view.apply_round_event(
            "t1",
            &RoundEvent::UnsentInput {
                prompt: "draft".into(),
                images: Vec::new(),
            },
        );
        assert_eq!(view.restore_prompt.as_deref(), Some("draft"));
        assert_eq!(view.messages.len(), 1);
        assert_eq!(view.messages[0].text, "follow up");
    }

    #[test]
    fn project_messages_pairs_historical_tool_calls_with_tool_results() {
        let call = ToolCall::new("c42", "fs_read", "{\"path\":\"a.rs\"}");
        let mut assistant = Message::new(Role::Assistant, "Checking files");
        assistant.tool_calls = Some(vec![call.clone()]);
        let tool_res = Message::tool_result(&call, "fn a() {}");

        let projected = project_messages(&[assistant, tool_res]);
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].tool_cards.len(), 1);
        assert_eq!(projected[0].tool_cards[0].id, "c42");
        assert_eq!(projected[0].tool_cards[0].output, "fn a() {}");
        assert!(projected[0].tool_cards[0].ui_view.is_none());
    }

    #[test]
    fn project_messages_restores_persisted_ui_view_and_default_expanded() {
        let call = ToolCall::new("c99", "custom_plugin_tool", "{}");
        let mut assistant = Message::new(Role::Assistant, "Done");
        assistant.tool_calls = Some(vec![call.clone()]);
        let ui_view = UiView::new(UiNode::text("n", "rich output"), "plain")
            .with_summary("custom summary")
            .with_default_expanded(true);
        let tool_res = Message::tool_result(&call, "plain").with_ui_view(Some(ui_view.clone()));

        let projected = project_messages(&[assistant, tool_res]);
        let card = &projected[0].tool_cards[0];
        assert_eq!(card.ui_view, Some(ui_view));
        assert!(UiViewState::default().card_expanded(card, &BTreeMap::new()));
    }

    fn live_and_replayed_cards(view: UiView) -> [ToolCard; 2] {
        let call = ToolCall::new("call", "external", "{}");
        let mut assistant = Message::new(Role::Assistant, "Done");
        assistant.tool_calls = Some(vec![call.clone()]);
        let result = Message::tool_result(&call, "observation").with_ui_view(Some(view.clone()));
        let mut messages = project_messages(&[assistant, result]);
        let mut session = SessionView::default();
        session.apply_round_event(
            "t",
            &RoundEvent::ToolCall {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments,
            },
        );
        session.apply_round_event(
            "t",
            &RoundEvent::ToolResult {
                id: call.id,
                name: call.name,
                output: "observation".into(),
                structured: ToolOutput::View {
                    text: "observation".into(),
                    failed: view.failed,
                    view,
                },
                duration_ms: 1,
            },
        );
        [
            session.streaming_tools.remove(0),
            messages[0].tool_cards.remove(0),
        ]
    }

    #[test]
    fn completed_view_replaces_descriptor_disclosure_in_live_and_replayed_cards() {
        let display = BTreeMap::from([(
            "external".to_string(),
            ToolDisplaySpec {
                default_expanded: true,
                ..Default::default()
            },
        )]);
        let view = UiView::new(UiNode::text("body", "result"), "plain")
            .with_summary("ready")
            .with_default_expanded(false);
        for mut card in live_and_replayed_cards(view) {
            let mut state = UiViewState::default();
            assert!(!state.card_expanded(&card, &display));
            assert!(format_tool_header(&display, None, &card).ends_with(" · ready"));
            card.status = ToolCardStatus::Running;
            assert!(state.card_expanded(&card, &display));
            state.set_card_expanded(card.id.clone(), false);
            assert!(!state.card_expanded(&card, &display));
        }
    }

    #[test]
    fn unsupported_views_cannot_drive_headers_or_disclosure_in_live_and_replayed_cards() {
        let display = BTreeMap::from([(
            "external".to_string(),
            ToolDisplaySpec {
                default_expanded: true,
                verb: Some("Inspect".into()),
                ..Default::default()
            },
        )]);
        let mut future = UiView::new(UiNode::text("body", "unavailable"), "plain");
        future.version = nuo_ui_view::UI_VIEW_SCHEMA_VERSION + 1;
        let mixed = UiView::new(
            UiNode::column(
                "root",
                vec![UiNode::text("body", "unavailable"), UiNode::Unknown],
            ),
            "plain",
        );
        for view in [future, mixed] {
            for failed in [false, true] {
                let view = view
                    .clone()
                    .with_summary("discard me")
                    .with_default_expanded(true)
                    .with_failed(failed);
                for card in live_and_replayed_cards(view) {
                    let mut state = UiViewState::default();
                    assert_eq!(format_tool_header(&display, None, &card), "Inspect");
                    assert_eq!(
                        card.ui_view,
                        Some(
                            UiView::new(UiNode::text("fallback", "plain"), "plain")
                                .with_failed(failed)
                        )
                    );
                    assert_eq!(state.card_expanded(&card, &display), failed);
                    state.set_card_expanded(card.id.clone(), !failed);
                    assert_eq!(state.card_expanded(&card, &display), !failed);
                }
            }
        }
    }

    #[test]
    fn view_only_tool_result_survives_truncated_history_and_local_disclosure_wins() {
        let call = ToolCall::new("call", "third_party", "{}");
        let view = UiView::new(UiNode::text("body", "rich"), "plain").with_default_expanded(true);
        let result = Message::tool_result(&call, "").with_ui_view(Some(view.clone()));
        let projected = project_messages(&[result]);
        let card = &projected[0].tool_cards[0];
        assert_eq!(card.ui_view.as_ref(), Some(&view));
        let mut session = SessionView::default();
        assert!(
            session
                .ui_view_state
                .card_expanded(card, &session.tool_display)
        );
        session
            .ui_view_state
            .set_card_expanded(call.id.clone(), false);
        session.apply_round_event(
            "t",
            &RoundEvent::ToolResult {
                id: call.id,
                name: call.name,
                output: "plain".into(),
                structured: ToolOutput::View {
                    text: "plain".into(),
                    failed: false,
                    view,
                },
                duration_ms: 1,
            },
        );
        assert!(
            !session
                .ui_view_state
                .card_expanded(&session.streaming_tools[0], &session.tool_display)
        );
        assert!(
            !session
                .ui_view_state
                .card_expanded(card, &session.tool_display)
        );
        session.clear();
        assert!(
            session
                .ui_view_state
                .card_expanded(card, &session.tool_display)
        );
    }

    #[test]
    fn tool_display_spec_formats_relative_headers_and_progress_streams_to_ui_view() {
        let mut display = BTreeMap::new();
        display.insert(
            "read".to_string(),
            ToolDisplaySpec {
                category: Some("read".into()),
                verb: Some("Read".into()),
                summary_template: Some("Read {path}".into()),
                primary_arg: Some("path".into()),
                default_expanded: false,
                show_arguments: false,
                ..Default::default()
            },
        );
        let card = ToolCard {
            id: "c1".into(),
            name: "read".into(),
            arguments: r#"{"path":"/repo/src/main.rs"}"#.into(),
            status: ToolCardStatus::Running,
            duration_ms: None,
            output: String::new(),
            ui_view: None,
        };
        assert_eq!(
            format_tool_header(&display, Some(std::path::Path::new("/repo")), &card),
            "Read src/main.rs"
        );

        let mut view = SessionView::default();
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolCall {
                id: "p1".into(),
                name: "index".into(),
                arguments: "{}".into(),
            },
        );
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolStream {
                id: "p1".into(),
                stream: ToolStream::Progress(nuo_protocol::ToolProgress::new(
                    "Indexing",
                    Some(2),
                    Some(4),
                )),
            },
        );
        assert!(matches!(
            view.streaming_tools[0].ui_view.as_ref().map(|v| &v.root),
            Some(UiNode::Progress {
                current: Some(2),
                total: Some(4),
                ..
            })
        ));
    }

    #[test]
    fn session_view_classifies_failed_denied_and_live_terminal_stream() {
        let mut view = SessionView::default();
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolCall {
                id: "c1".into(),
                name: "exec".into(),
                arguments: r#"{"command":"ls"}"#.into(),
            },
        );
        view.apply_round_event(
            "t1",
            &RoundEvent::ToolStream {
                id: "c1".into(),
                stream: ToolStream::Stderr("oops\n".into()),
            },
        );
        assert!(matches!(
            view.streaming_tools[0].ui_view.as_ref().map(|v| &v.root),
            Some(UiNode::Terminal { .. })
        ));

        view.apply_round_event(
            "t1",
            &RoundEvent::ToolResult {
                id: "c1".into(),
                name: "exec".into(),
                output: "denied".into(),
                structured: ToolOutput::PermissionDenied {
                    tool: "exec".into(),
                },
                duration_ms: 5,
            },
        );
        assert_eq!(view.streaming_tools[0].status, ToolCardStatus::Denied);

        let mut ui_state = UiViewState::default();
        assert!(ui_state.is_open("c1::sec", true));
        ui_state.toggle_open("c1::sec".into(), true);
        assert!(!ui_state.is_open("c1::sec", true));
        ui_state.select_tab("c1::tabs".into(), 2);
        assert_eq!(ui_state.active_tab("c1::tabs", 3), 2);
        assert_eq!(ui_state.active_tab("c1::tabs", 2), 1);
    }

    #[test]
    fn harness_state_hydrates_agent_display_name_and_posture() {
        let mut view = SessionView::default();
        view.apply_round_event(
            "t1",
            &RoundEvent::HarnessState(nuo_protocol::HarnessSnapshot {
                loop_status: nuo_protocol::LoopStatus::Idle,
                round_counter: 1,
                unattended: true,
                confined: false,
                workspace_security: Default::default(),
                retry_pending: false,
                role: Some("nx-scout-7b80d0fa0688679ddd8281f8b45c21bd".into()),
                agent_name: Some("Article scout".into()),
                room: None,
                workspace: Some("/tmp/ws".into()),
            }),
        );
        assert_eq!(
            view.agent_id.as_deref(),
            Some("nx-scout-7b80d0fa0688679ddd8281f8b45c21bd")
        );
        assert_eq!(view.active_agent_label(), Some("Article scout"));
        assert!(view.unattended);
        assert_eq!(view.confinement, Some(false));
        assert_eq!(
            view.workspace_root.as_deref(),
            Some(std::path::Path::new("/tmp/ws"))
        );

        // Switching to a legacy server snapshot without agent_name clears stale display name.
        view.apply_round_event(
            "t1",
            &RoundEvent::HarnessState(nuo_protocol::HarnessSnapshot {
                loop_status: nuo_protocol::LoopStatus::Idle,
                round_counter: 2,
                unattended: false,
                confined: true,
                workspace_security: Default::default(),
                retry_pending: false,
                role: Some("philosophist".into()),
                agent_name: None,
                room: None,
                workspace: None,
            }),
        );
        assert_eq!(view.active_agent_label(), Some("philosophist"));
        assert!(!view.unattended);
        assert_eq!(view.confinement, Some(true));
        assert!(view.workspace_root.is_none());
    }

    #[test]
    fn room_harness_speaker_events_and_transcript_hydration() {
        let mut room = nuo_protocol::RoomConfig::new(vec![
            nuo_protocol::RoomMember::new("developer", "Developer"),
            nuo_protocol::RoomMember::new("auditor", "Release Auditor"),
        ])
        .unwrap();
        room.name = Some("Release Panel".into());

        let mut view = SessionView::default();
        view.apply_round_event(
            "t-room",
            &RoundEvent::HarnessState(nuo_protocol::HarnessSnapshot {
                loop_status: nuo_protocol::LoopStatus::Running,
                round_counter: 1,
                unattended: false,
                confined: true,
                workspace_security: Default::default(),
                retry_pending: false,
                role: Some("developer".into()),
                agent_name: Some("Developer".into()),
                room: Some(room.clone()),
                workspace: Some("/tmp/ws".into()),
            }),
        );
        assert_eq!(
            view.header_identity_label().as_deref(),
            Some("Release Panel (2)")
        );

        view.apply_round_event(
            "t-room",
            &RoundEvent::SpeakerStarted {
                agent_id: "developer".into(),
                agent_name: "Developer".into(),
            },
        );
        view.apply_round_event("t-room", &RoundEvent::StreamDelta("Patch ready.".into()));
        view.apply_round_event("t-room", &RoundEvent::StreamEnd("Patch ready.".into()));

        view.apply_round_event(
            "t-room",
            &RoundEvent::SpeakerStarted {
                agent_id: "auditor".into(),
                agent_name: "Release Auditor".into(),
            },
        );
        view.apply_round_event("t-room", &RoundEvent::StreamDelta("LGTM.".into()));
        view.apply_round_event("t-room", &RoundEvent::StreamEnd("LGTM.".into()));
        view.apply_round_event(
            "t-room",
            &RoundEvent::RoundCompleted(nuo_protocol::RoundSummary {
                round: 1,
                duration_ms: 100,
                paused_ms: 0,
                generation_ms: 100,
                output_tokens: 0,
                session_revision: 1,
            }),
        );

        assert_eq!(view.messages.len(), 2);
        assert_eq!(view.messages[0].speaker_id.as_deref(), Some("developer"));
        assert_eq!(view.messages[0].speaker_name.as_deref(), Some("Developer"));
        assert_eq!(view.messages[1].speaker_id.as_deref(), Some("auditor"));
        assert_eq!(
            view.messages[1].speaker_name.as_deref(),
            Some("Release Auditor")
        );
        assert!(view.active_speaker.is_none());

        // Hydrating from durable Message preserves speaker attribution.
        let hydrated = project_messages(&[
            Message::new(Role::User, "Ship?"),
            Message::new(Role::Assistant, "Ship it.").with_speaker("auditor", "Release Auditor"),
        ]);
        assert_eq!(hydrated.len(), 2);
        assert_eq!(hydrated[1].speaker_id.as_deref(), Some("auditor"));
        assert_eq!(hydrated[1].speaker_name.as_deref(), Some("Release Auditor"));
    }
}
