---
id: ADR-0003
title: "OpenCode-aligned desktop design tokens, layout metrics, and compact shell refactor"
status: accepted
date: 2026-12-19
scope: [nuo-desktop, optics]
superseded_by: null
negative_knowledge: true
---

# 0003. OpenCode-aligned desktop design tokens, layout metrics, and compact shell refactor

- Status: Accepted
- Date: 2026-12-19
- Amends: [ADR-0002](0002-desktop-shell-feature-surface-and-optics-feedback.md)

---

## Context and Problem Statement

The first shell iteration was functional but visually distant from OpenCode
Desktop: oversized cards around every message and tool call, a bottom status
bar, full-width timeline text, stacked labels in the sidebar, a heavy titlebar
header, and ad-hoc colors/sizes per view. OpenCode's UI is built on a compact
token system, a 40px chrome row, `bg-deep` navigation rail, a centered
696pt/720pt session column, right-aligned user bubbles, flat assistant prose,
compact 28px rows, and a unified composer card with anchored suggestions.

## Architectural Decisions

1. **Single design-token module (`ui/theme.rs`)**:
   `Palette` mirrors OpenCode's v2 palette (light/dark `bg-deep`/`bg-base`/
   `layer-1..3`, text/muted/faint, icon, hairline borders, overlay washes,
   accent + semantic states, composer/dialog fills, code fills, shadows) and
   maps it onto `optics_app::ui::Theme` so built-in widgets, scrollbars, dialogs,
   palette, tabs, and toasts share one visual language. Views use `Palette`
   directly only for explicit surface hierarchy.
2. **Shared layout metrics (`ui/layout.rs`)**:
   `LayoutMetrics` derives a centered session column (`content_w` capped at
   696pt) and composer dock (`dock_w` capped at 720pt, 12pt side overhang) from
   the window, sidebar, and inspector sizes; `narrow` uses OpenCode's 768px
   breakpoint. Type scale is centralized (`13/12/11/14/17/15/14/13`), control
   heights are 28px rows, 40px composer toolbar, 44px header/rails.
3. **Shell layout**:
   Titlebar is 40px `bg-deep` with sidebar toggle, mark, navigation, compact
   tabs, model chip, connection status, inspector toggle, and settings.
   Sidebar is a 240px default (180–360) `bg-deep` rail with full-width 28px
   nav/action rows, compact filter, pinned + project-grouped 28px session rows,
   hover-revealed pin/delete actions, and a compact footer. No global status bar.
4. **Session page**:
   Center the [transcript](../dev/screenshots/transcript.png) at `content_w`.
   Place copy actions beside right-aligned user bubbles and in assistant
   headers. Keep the selected model in the composer because the current
   session selection cannot establish which model produced an older reply.
   Use tinted monospace for inline code and preserve list indentation.
   Keep [command receipts](0010-command-timeline.md) in chronological order.
   Approval receipts expand to show the original details. The composer
   shows the current execution mode. Reasoning and tool calls use
   compact trigger rows with inset details. Streaming shows a restrained
   `Working` row.
5. **Composer dock**:
   A single rounded 10px card on `composer_fill` with a borderless multiline
   editor and an inside 40px toolbar (attach, model chip, role cycle, Stop +
   Queue/Send icon buttons). Slash/mention suggestions are rendered in a
   `Band::Popup` placed above the composer using the previous frame's anchor,
   so opening the popup never reflows the transcript. `Enter` sends/queues,
   `Shift+Enter` inserts a newline, `Ctrl/Cmd+Enter` is the alternate send.
   The dock owns the viewport budget of a pending question. Bound the
   scrollable body to 45% of the available window height and keep the
   heading and submit row outside it. Short requests use their intrinsic
   height. The [interaction test](../../src/ui/mod.rs) scrolls to the last
   option, selects it and checks that submission stays in place.
   Optics owns composition geometry for all text fields. Use the same
   shaped layout for caret, IME anchor and underlines as specified in
   [Optics ADR-0234](https://github.com/ming2k/optics/blob/v0.0.137/docs/adr/0234-composed-text-geometry.md).
   A per-field offset would depend on the font, script, wrap and selection.
6. **Dialogs and panels**:
   Settings uses a two-column layout (156px category nav + scroll content),
   model picker/connections/plugins use compact rows and inline metadata, and
   dialogs use `optics_app::ui::patterns::DialogSize` with themed surfaces.
   The command palette and dialogs share a scrim in the modal band to
   intercept clicks outside their panels. Inspector mirrors OpenCode's compact side
   panel (44px header, 24px tabs, hairline_left border, `bg-deep`).

## Discarded Alternatives (Negative Knowledge)

- **Keeping per-view hard-coded colors/sizes (rejected)**: they drifted from
  the optics theme and each other; one token module guarantees light/dark,
  accent, dialog, and status consistency.
- **Suggestions inside the composer card flow (rejected)**: it resized the
  composer and shrank the transcript on every keystroke; a banded popup
  anchored to the measured composer rect keeps layout stable.
- **A persistent status bar (rejected)**: OpenCode keeps status in chrome,
  toasts, and inline metadata; a bottom bar steals vertical space from the
  session column.
