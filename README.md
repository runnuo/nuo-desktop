# Nuo Desktop

Native GPU-accelerated desktop workbench for **Nuo**, built on [`nuo-lib`](../nuo-lib) and [`optics`](../../optics).

[Testing and local verification](docs/dev/testing.md)

[Workspace](docs/dev/screenshots/workspace.png) · [Empty session](docs/dev/screenshots/new-session.png) · [Conversation](docs/dev/screenshots/session.png) · [Compact layout](docs/dev/screenshots/compact.png)

## Working with sessions

Choose a workspace and start a session, or resume a recent one. Starter prompts fill an empty editor for review. Ctrl+K searches commands and session titles by project. A dot marks inactive tabs with drafts. Drafts stay in memory when you close and reopen a tab. Disconnecting, switching backends or exiting clears them.

Use Ctrl+B and Ctrl+Alt+B to switch panels on a narrow screen. Widen the window to restore both panels. See [ADR-0005](docs/adr/0005-session-navigation.md) for design decisions and verification.

## Architecture

- **UI only speaks Wire or the in-process runtime (`[INV-DESK-01]`)**: The UI state and actions are pure; background work runs either in the monolithic in-process `LocalOrchestrator` (using `nuo-agent`, `nuo-model-wire`, and `nuo-desktop`'s own atomic JSON thread store) or through `src/backend/wire.rs` against a local `nuo-server` daemon / remote `ws://` / `wss://` server.
- **Startup modes**:
  - `Local` (default, alias `--embedded`): in-process agent orchestration backed by `$XDG_DATA_HOME/nuo-desktop/threads/`; no external server required.
  - `--daemon`: connect as a pure Wire client to the live local `nuo-server`.
  - `--connect <url> [--token <token>]`: connect to a remote Wire server.
  - `--sandbox-dir <dir>`: isolate all desktop XDG paths (`desktop.json`, `desktop.lock`, thread store, logs).
- **Zero-polling async bridge**: Background Tokio tasks push `UiEvent`s over an unbounded channel and wake the `optics` main thread via `optics_window::post_to_main_thread`.
- **Pre-fold global shortcuts**: Window input is intercepted at `optics_app::AppBuilder::on_event` (optics ADR-0107) before ui folds keys into a focused composer, so chords like `Ctrl+K`, `Ctrl+N`, `Ctrl+W`, and `Ctrl+Tab` work anywhere.
- **Headless UI testing**: Pure `AppState` + `reducer` + `optics_ui::Ui::headless()` enable GPU-free layout and interaction tests in CI.

### Feature surface

Aligned with OpenCode Desktop's core workbench model, implemented entirely with `optics` primitives:

- **Shell**: compact 40px titlebar, draggable/closable/reopenable session tabs (`TabStrip`), collapsible resizable `bg-deep` sidebar and inspector (`split_handle`), system/toasts notifications.
- **Sidebar**: workspace picker, session filter, pinned sessions, collapsible project groups, status labels and confirmed deletion.
- **Conversation timeline**: centered 696pt session column, right-aligned user bubbles, flat assistant prose, streaming Markdown (headings, lists, task lists, blockquotes, tables, rules, inline emphasis/code/links, syntax-colored code blocks with copy), compact thought/tool rows with declarative `UiView` rendering, command-ledger rows, and in-session find with match highlighting.
- **Composer**: unified rounded editor card with inside toolbar, floating slash/mention suggestions anchored above the card, server `CommandCatalog` and built-in commands, wire `CompleteComposer` round trips, file mention insertion, model selection and next-session roles on Wire, Stop/Send/Queue controls, task pill, and follow-up queue with pause/resume/remove/clear.
- **Overlays**: modal Settings (Appearance / General / Providers / Plugins / Shortcuts / About), searchable model picker with favorites/effort/thinking/key status, connection/profile manager, plugin admission manager, command palette (`Palette`), and permission / ask-user / stdin checkpoints.
- **Persistence**: `desktop.json` stores remote profiles, color scheme, accent, text scale, reduced motion, sidebar/inspector layout, pinned threads, open tabs, active thread, default role, and workspace.
- **Accessibility**: persisted text scale and reduced-motion preferences applied through `optics_ui::Frame` each frame; custom vector icons registered per context.

See [ADR-0001](docs/adr/0001-desktop-dual-mode-host-and-optics-architecture.md), [ADR-0002](docs/adr/0002-desktop-shell-feature-surface-and-optics-feedback.md), and [ADR-0003](docs/adr/0003-opencode-aligned-ui-ux-refactor.md).

## Local Build & Run (Linux/Wayland)

Prerequisites:
- Sibling checkouts `../nuo-lib` and `../nuo-agent`
- Sibling checkout `../../optics` with Meson build compiled (`meson compile -C ../../optics/build`)

```bash
# Run unit + headless UI + embedded backend tests
cargo test

# Launch desktop app (Local in-process mode by default)
cargo run
# Or build the release binary through the local helper
./scripts/dev/build-run.sh

# Explicit modes
cargo run -- --embedded
cargo run -- --embedded --sandbox-dir /tmp/nuo-desktop-sandbox
cargo run -- --daemon
cargo run -- --connect ws://127.0.0.1:9800 --token <bearer-token>
```

## Keyboard shortcuts

| Chord | Action |
| :--- | :--- |
| `Ctrl/Cmd+K` | Command palette |
| `Ctrl/Cmd+N` | New thread |
| `Ctrl/Cmd+B` | Toggle sidebar |
| `Ctrl/Cmd+Alt+B` | Toggle inspector |
| `Ctrl/Cmd+,` | Settings |
| `Ctrl/Cmd+M` | Model picker |
| `Ctrl/Cmd+F` | Find in transcript |
| `Ctrl/Cmd+W` | Close current tab |
| `Ctrl/Cmd+Shift+T` | Reopen closed tab |
| `Ctrl/Cmd+Tab` / `Shift` | Switch tabs |
| `Ctrl/Cmd+1…9` | Jump to tab |
| `Enter` | Send (or queue follow-up while streaming) |
| `Shift+Enter` | Insert newline |
| `Ctrl/Cmd+Enter` | Alternate send |
| `Esc` | Close palette / modal / find bar |

## Wire integration test

Run from this checkout with the daemon sources and their build dependencies alongside it. The server fixture starts a private daemon and runs this project's assertions.

```sh
(cd ../nuo-server && cargo build --locked --bin nuo-server)
python3 ../nuo-server/scripts/check_wire.py --peer python3 scripts/check_wire.py
```
