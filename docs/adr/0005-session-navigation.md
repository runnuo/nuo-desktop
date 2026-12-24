---
id: ADR-0005
title: "Session navigation and responsive layout"
status: accepted
date: 2026-12-20
scope: [nuo-desktop]
---

# Session navigation and responsive layout

## Product choices

| Reference | Decision | Trade-off |
| --- | --- | --- |
| OpenCode Desktop, local checkout under `packages/desktop/apps/desktop/src/shell/view/sidebar` | Keep pinned sessions separate and collapse groups by workspace path. Show matching rows while filtering. | A transient filter leaves the user's collapsed groups intact. Hover previews and animated docking would add input states without solving a navigation gap. |
| [Codex app](https://openai.com/index/introducing-the-codex-app/) | Keep project context visible when switching tasks. Isolate drafts by session and keep the active tab visible. | An explicit session creation step establishes a target before editing. Multiple tabs do not imply parallel execution. Embedded activation interrupts the previous local session. |
| [Antigravity Manager](https://antigravity.google/blog/introducing-google-antigravity/) and [Google's task review example](https://codelabs.developers.google.com/autonomous-ai-developer-pipelines-antigravity?hl=en) | Keep a short task preview beside the composer and route full task review to the inspector. | Tasks, queues and tool output come from the session. A global inbox or patch approval surface would require reliable cross-session events and artifact identities. |

## Ownership

- The reducer owns draft transfers, session selection, deletion requests and persisted preferences. The editor holds the current draft. A map holds inactive drafts until deletion, disconnect, backend change or exit. Drafts never enter the configuration file.
- A thread list supplies metadata. Only selection and subscription establish the session target. The embedded backend checks the addressed ID before accepting a prompt. A failed dispatch uses the existing unsent-input event.
- The bridge acknowledges a successful delete. An authoritative removal event clears the draft, pins and tab history for that ID. A rejected delete leaves the session available.
- The layout computes visible widths from the viewport and preferred widths. Keep 440 logical pixels for the center. When the rails compete, the most recently opened rail wins. Resizing the viewport leaves stored widths unchanged.
- Optics measures line breaks before flex layout. Markdown receives a width budget from the containing view. Deduct the space for bubble padding, markers and code frames before measuring text. Give flexible space its own node to keep adjacent hit targets compact.

## Verification

Run the checks in [local verification](../dev/guides/local-verification.md) and the [private Wire fixture](../../README.md#wire-integration-test). Use a disposable sandbox for visual checks. The following captures use synthetic history.

[Workspace](../dev/screenshots/workspace.png) · [Empty session](../dev/screenshots/new-session.png) · [Conversation](../dev/screenshots/session.png) · [Light theme at 125%](../dev/screenshots/compact.png)

1. Launch with saved tabs and verify the selected transcript appears before interacting with the app.
2. Type in two sessions, close and reopen one, then verify each draft. Cancel a deletion with Escape.
3. At 760 × 520, switch between rails with Ctrl+B and Ctrl+Alt+B. Enlarge the viewport and verify both widths return.
4. With enough tabs to overflow, check that the selected tab, connection, settings and inspector remain reachable. Search by title and project in Ctrl+K.
