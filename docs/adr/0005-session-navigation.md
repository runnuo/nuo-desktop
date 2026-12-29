---
id: ADR-0005
title: "Thread navigation and responsive layout"
status: accepted
date: 2026-12-20
scope: [nuo-desktop]
---

# Thread navigation and responsive layout

## Product choices

| Reference | Decision | Trade-off |
| --- | --- | --- |
| OpenCode Desktop, local checkout under `packages/desktop/apps/desktop/src/shell/view/sidebar` | Keep pinned threads separate and group the rest in user-created folders. Show matching rows while filtering. | A transient filter leaves the user's collapsed groups intact. Hover previews and animated docking would add input states without solving a navigation gap. |
| [Codex app](https://openai.com/index/introducing-the-codex-app/) | Use the sidebar for thread navigation. Show the active workspace under the editor and isolate drafts by session. | The first Send establishes a target before dispatching the prompt. Embedded activation interrupts the previous local session. |
| [Antigravity Manager](https://antigravity.google/blog/introducing-google-antigravity/) and [Google's task review example](https://codelabs.developers.google.com/autonomous-ai-developer-pipelines-antigravity?hl=en) | Keep a short task preview beside the composer and route full task review to the inspector. | Tasks, queues and tool output come from the session. A global inbox or patch approval surface would require reliable cross-session events and artifact identities. |

## Drafts and history

- **New thread** focuses one in-memory draft. Repeated clicks or Ctrl+N preserve its text and create no backend records. Home lets Standalone users configure a provider before opening a thread.
- Only an explicit first send schedules the initial prompt. A local request ID matches the subscription acknowledgement. Standalone sends once after the first matching snapshot if the draft is unchanged. Wire also waits for the subsequent `Ready` transition. [Group conversations](0008-conversation-targets.md) additionally require confirmed room membership. A failed creation or preparation leaves the Home draft available. Wire subscription messages carry neither the ID nor the draft.
- The sidebar and command palette hide empty records. A first send supplies the provisional title until the backend publishes history. The desktop stores folder IDs, names and thread membership in `desktop.json`. Dragging and menu moves use the same reducer action. Removing a folder preserves all conversations. Moving a thread leaves its workspace, tools and permissions intact.
- [WorkBuddy’s task bar](https://www.codebuddy.cn/docs/workbuddy/From-Beginner-to-Expert-Guide/Function-Description/Task-Bar) and [Antigravity artifacts](https://antigravity.google/docs/artifacts/) informed the split between entering a task and inspecting progress. The inspector reuses the transcript’s renderer for the five most recent calls. It shares expansion state, plugin decisions and fallback handling.
- The [artwork library](../../assets/README.md) contains Nuo’s own vectors. The screenshots use synthetic data.

## Modes and connection details

The title bar shows **Standalone** for embedded sessions and **Client** for either Wire transport. Connection state uses a status dot. The [mode selector](../dev/screenshots/run-mode.png) opens under the title bar and sizes itself to the current page. A filled selection, spacing and typography separate the two choices. The [Socket page](../dev/screenshots/socket.png) needs no address. Only the [WebSocket page](../dev/screenshots/websocket.png) displays the server address and password field. Profile naming and saved servers have their own pages.

Choosing a transport changes only the form. An explicit connection action switches the backend, with a confirmation step if a task, queue or draft is present. The connected transport determines the available plugin and workspace operations. The title bar stays in Client mode when discovery falls back to WebSocket.

## Workspace selection

The sidebar and Ctrl+K provide thread navigation. The application retains keyboard history in the existing `open_tabs` configuration field. Session details live in the inspector. Ctrl+F opens the find bar on demand.

The workspace selector lives below both editors. Home sets the next project's default. Inside a conversation, choosing a different folder opens a new session because the server binds a project at creation. A matching subscription acknowledgement copies the unsent text from the original session. The previous conversation, its draft and the Home draft remain separate. A running turn, queued work or an outstanding request disables this switch.

The local agent restores the saved root on activation. Remote connections use the server's project list and manual path entry. A fresh remote connection starts without a path. The local folder preference stays on the desktop.

## Ownership

- The reducer owns draft transfers, session selection, deletion requests and persisted preferences. The editor holds the current draft. A map holds inactive drafts until deletion, disconnect, backend change or exit. Drafts never enter the configuration file.
- A thread list supplies metadata. Only selection and subscription establish the session target. The embedded backend checks the addressed ID before accepting a prompt. A failed dispatch uses the existing unsent-input event.
- The bridge acknowledges a successful delete. An authoritative removal event clears the draft, pins and navigation history for that ID. A rejected delete leaves the session available.
- The layout computes visible widths from the viewport and preferred widths. Keep 440 logical pixels for the center. When the rails compete, the most recently opened rail wins. Resizing the viewport leaves stored widths unchanged.
- Optics measures line breaks before flex layout. Markdown receives a width budget from the containing view. Deduct the space for bubble padding, markers and code frames before measuring text. Give flexible space its own node to keep adjacent hit targets compact.

## Workspace pages

Extensions, Connections and Workflows share one main area. Derive the heading, active sidebar row and search target from the same page. Switching pages retires pending reads from the previous page and keeps the current thread and draft. Escape clears the current search before returning to the editor. Ctrl+W leaves the page without closing the thread.

The [plugin manager](0006-desktop-plugins.md) handles Desktop and Server packages. Keeping workflows in that dialog would leave the previous page selected and block the sidebar during schedule management. The [Workflows page](../dev/screenshots/workflows.png) owns plan setup, history and shared actions. Opening it does not change permissions or trigger a run. The marketplace can link an installed workflow to the page by package ID. Composite extensions still require member activation in Server.

## Verification

Run the checks in [local verification](../dev/guides/local-verification.md) and the [private Wire fixture](../../README.md#wire-integration-test). Use a disposable sandbox for visual checks. The following captures use synthetic history.

[Workspace](../dev/screenshots/workspace.png) · [New thread](../dev/screenshots/new-session.png) · [Conversation](../dev/screenshots/session.png) · [Light theme at 125%](../dev/screenshots/compact.png)

1. Launch with saved session history and verify the selected transcript appears before interacting with the app.
2. Type in two sessions, close and reopen one, then verify each draft. Cancel a deletion with Escape.
3. At 760 × 520, switch between rails with Ctrl+B and Ctrl+Alt+B. Enlarge the viewport and verify both widths return.
4. With multiple sessions open, check for a single sidebar entry per conversation and search by title and project in Ctrl+K.
5. Click **New thread** repeatedly with an unsent draft. Send once, file the new row in a folder, and reopen the app. Remove the folder and confirm the thread is still available.
6. [Switch workspaces](../dev/screenshots/switch-workspace.png) with a draft. Verify the new session has an editable copy and the original remains in the old project. Try [deletion](../dev/screenshots/delete-session.png) with a long title and enlarged text.
