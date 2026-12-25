# Nuo Desktop

Native GPU-accelerated desktop workbench for **Nuo**, built on [`nuo-lib`](../nuo-lib) and [`optics`](../../optics).

[Local verification](docs/dev/guides/local-verification.md)

[Icon set](docs/dev/screenshots/icons.png) · [First launch](docs/dev/screenshots/welcome.png) · [Workspace](docs/dev/screenshots/workspace.png) · [Empty session](docs/dev/screenshots/new-session.png) · [Conversation](docs/dev/screenshots/session.png) · [Compact layout](docs/dev/screenshots/compact.png)

## Agents

Use the agent selector or `/agent NAME` to select the definition for the
next session. Existing threads retain their own agent state. The previous
`/role` command remains available as an alias.

## Server plugin actions

Open **Server plugins** while connected to a daemon. Refresh to discover
the actions available on each schedule. The local daemon allows package
installation. Remote connections expose only explicitly shared actions.
A run button requests work and can incur model charges. In-process
sessions have no daemon action catalog.

On the local daemon, open a saved thread and choose **Set up workflow**
on an installed preset with a manual trigger. Enter a fresh plan ID and an
optional objective. The workflow declares its editable fields. Change the
record count to add or remove rows. Fill every new row. For Scout, review
the topic, publisher and public HTTPS URL of each source. The approved pages
follow the edited URLs. Blank server policy controls retain preset values.
Manual cooldown limits trigger frequency without scheduling automatic runs.
Preview the plan, limits and server-wide agent grants.
Resolve missing prerequisites and preview again. Confirm to create the
manual plan. Refresh the catalog and check live permissions before choosing
**New run**. Creating the plan sends no model requests.

Choose **Manage** on a configured plan or enter its ID under **View history**.
Review the last ten reports and usage. Pause before editing or archiving.
For an unused manual plan, enter an automatic interval and a lifetime spending
cap to switch to periodic runs. Review the diff, confirm the edit and review
resume separately. Work may start immediately on resume. Archive preserves
existing history for lookup by ID. Agent grants stay in effect.

A local workflow marked **check prerequisites** includes guidance for
the parent session, default model route, agent grants and tool dependencies.
Open a saved parent thread and refresh for live tool availability.
The panel never starts a session or changes permissions on refresh.

Local schedules show recent task results, cost, pending signals and
failure delays. Refresh after requesting a run. Desktop hides the run
button until refresh and while a signal is pending. A fresh click creates
a separate request. Remote connections receive no runtime snapshot.

## Working with sessions

Click the workspace row to choose a folder and start a session, or resume a recent one. Starter prompts fill an empty editor for review. Ctrl+K searches commands and session titles by project. A dot marks inactive tabs with drafts. Drafts stay in memory when you close and reopen a tab. Disconnecting, switching backends or exiting clears them.

Use Ctrl+B and Ctrl+Alt+B to switch panels on a narrow screen. Widen the window to restore both panels. See [ADR-0005](docs/adr/0005-session-navigation.md) for design decisions and verification.

## Interface

The [32 vector icons](src/ui/icons.rs) share a 24-unit grid and inherit control colors. The title bar picks up navigation actions when the sidebar is hidden. With one tab, use the close icon in the session header or Ctrl+W. With multiple tabs, close and reorder them in the title bar. Theme cycling sits beside Settings in the sidebar footer.

## Desktop plugins

Settings → Plugins shows optional tool recommendations for this Desktop installation. Run `nuo-desktop extension install /path/to/web-desktop.json` to select native link cards for compatible Web search results. Use `nuo-desktop extension list` to inspect bindings and `nuo-desktop extension uninstall web-desktop` to remove the example. Restart Desktop after changes. For an isolated installation, put `--sandbox-dir DIR` before `extension`.

Desktop plugins select native widgets and local interaction behavior for any tool producing a compatible view. Settings → Plugins shows active Desktop IDs and errors separately from the server inventory. The Server plugins dialog manages tools, roles and providers on the connected backend.

Install the [review example](examples/plugins/review.json) on Linux from this checkout and restart Desktop.

```sh
install -Dm600 examples/plugins/review.json "${XDG_CONFIG_HOME:-$HOME/.config}/nuo-desktop/plugins/review.json"
```

Each JSON object requires `"schema_version": 1`, `"host": "desktop"`, and an `id` matching the filename stem and `[a-z][a-z0-9-]{0,63}`. Set `"enabled": false` or remove the file to disable it on next startup. With `--sandbox-dir DIR`, use `DIR/config/plugins/<id>.json`. No project search occurs.

An enabled plugin must supply at least one of these choices. Every choice applies to both live tool results and saved conversations.

| Field | Built-in default | Alternative |
| --- | --- | --- |
| `renderers.tabs` | `selectable` shows one tab at a time | `stacked` shows all panes in order |
| `renderers.diff` | `unified` uses a single column | `split` aligns before and after side by side, reverting to one column below 500 points of available width |
| `behavior.list_intent` | `copy` adds a button to copy the target | `inline` shows the target as text |

Desktop reads only regular `.json` files up to 64 KiB in filename order. Symlinked plugin directories and files are rejected. Unix files must belong to the current user and deny group and other writes. Unknown fields, incorrect hosts, unsupported versions and conflicts reject the entire file. The first enabled, valid plugin claiming a field wins. Each installation is local. A plugin cannot grant server access, launch a process, open a path or fetch a URL. See [ADR-0006](docs/adr/0006-desktop-plugins.md).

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

- **Shell**: 48px titlebar, draggable/closable/reopenable session tabs (`TabStrip`), collapsible resizable `bg-deep` sidebar and inspector (`split_handle`), system/toasts notifications.
- **Sidebar**: workspace picker, session filter, pinned sessions, collapsible project groups, status labels and confirmed deletion.
- **Conversation timeline**: centered 696pt session column, right-aligned user bubbles, flat assistant prose, streaming Markdown (headings, lists, task lists, blockquotes, tables, rules, inline emphasis/code/links, syntax-colored code blocks with copy), compact thought/tool rows with declarative `UiView` rendering, command-ledger rows, and in-session find with match highlighting.
- **Composer**: unified rounded editor card with inside toolbar, floating slash/mention suggestions anchored above the card, server `CommandCatalog` and built-in commands, wire `CompleteComposer` round trips, file mention insertion, model selection and next-session roles on Wire, Stop/Send/Queue controls, task pill, and follow-up queue with pause/resume/remove/clear.
- **Overlays**: modal Settings (Appearance / General / Providers / Plugins / Shortcuts / About), searchable model picker with favorites/effort/thinking/key status, connection/profile manager, plugin admission manager, command palette (`Palette`), and permission / ask-user / stdin checkpoints.
- **Persistence**: `desktop.json` stores remote profiles, color scheme, accent, text scale, reduced motion, sidebar/inspector layout, pinned threads, open tabs, active thread, default role, and workspace.
- **Accessibility**: persisted text scale and reduced-motion preferences applied through `optics_ui::Frame` each frame; custom vector icons registered per context.

See [ADR-0001](docs/adr/0001-desktop-dual-mode-host-and-optics-architecture.md), [ADR-0002](docs/adr/0002-desktop-shell-feature-surface-and-optics-feedback.md), and [ADR-0003](docs/adr/0003-opencode-aligned-ui-ux-refactor.md).

## Local Build & Run (Linux/Wayland)

Cargo resolves the Nuo libraries and Optics from release tags. The default build links the pinned Optics archives. Install Meson 1.8+, Ninja, pkg-config, Clang 19+ or GCC 15+, libclang, Slang (`slangc`), SPIR-V tools and the native development libraries listed in [CI](.github/workflows/ci.yml). Optics builds the native libraries in its cache on first use.

The linked development checkout uses shared libraries from `../../optics/build`. Prepare them with `meson setup ../../optics/build ../../optics -Ddefault_library=both -Dtests=false -Dexamples=false` once and `meson compile -C ../../optics/build` after native changes.

```bash
# Run unit + headless UI + embedded backend tests
cargo test

# Launch desktop app (Local in-process mode by default)
cargo run
# Or build and install into ${PREFIX:-$HOME/.local}/bin/nuo-desktop
./scripts/dev/build-and-install.sh            # dev_fast profile (default)
./scripts/dev/build-and-install.sh --release  # shipping profile
./scripts/dev/uninstall.sh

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

## Linked development checkout

Develop in `runnuo/nuo-desktop` on branch `local`. Keep `main` in
`runnuo-release/nuo-desktop`. For the first setup, start in `runnuo-release/nuo-desktop` with
the sibling dependencies checked out in `runnuo/`.

```sh
python3 scripts/dev.py setup
git worktree add -b local ../../runnuo/nuo-desktop main
```

Skip creation for an existing linked checkout. In `runnuo/nuo-desktop` run

```sh
git status --short --branch
python3 scripts/dev.py setup
python3 scripts/dev.py doctor
```

Keep the generated lockfile and any local Netune pin adjustment unstaged. Use `python3 scripts/dev.py verify-graph` to verify the locked dependency graph before promotion.

[Project governance](docs/governance.md)
