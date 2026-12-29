# Nuo Desktop

Native GPU-accelerated desktop workbench for **Nuo**, built on [`nuo-lib`](https://github.com/runnuo/nuo-lib) and [`optics`](https://github.com/ming2k/optics).

[Local verification](docs/dev/guides/local-verification.md) · [Vendored Magimark](vendor/magimark/README.md)

[Artwork](assets/README.md) · [Icons](docs/dev/screenshots/icons.png) · [Commands](docs/dev/screenshots/commands.png) · [Marketplace](docs/dev/screenshots/marketplace.png) · [Connections](docs/dev/screenshots/connections.png) · [Manage plugins](docs/dev/screenshots/plugins.png) · [First launch](docs/dev/screenshots/welcome.png) · [Workspace](docs/dev/screenshots/workspace.png) · [New thread](docs/dev/screenshots/new-session.png) · [Switch workspace](docs/dev/screenshots/switch-workspace.png) · [Delete thread](docs/dev/screenshots/delete-session.png) · [Conversation](docs/dev/screenshots/session.png) · [Compact layout](docs/dev/screenshots/compact.png)

## Run mode

Open the mode selector in the upper right. [Standalone](docs/dev/screenshots/run-mode.png) runs the built-in agent. **Local plugins** runs a private Nuo server for this Desktop profile. **Client** connects to an independently managed server. Opening the selector or editing connection details leaves the current thread active.

| Mode | Startup | Behavior |
| --- | --- | --- |
| Standalone | First launch or `--standalone` | Runs the agent in this process and keeps threads in the desktop store |
| Local plugins | Install a catalog package or pick **Local plugins** | Uses a separate local store. Desktop starts and stops its own plugin runtime and remembers the mode for the next launch |
| Client | `--client` | [Socket](docs/dev/screenshots/socket.png) discovers or starts the server and prefers native IPC |
| Client | `--client --connect <url>` | [WebSocket](docs/dev/screenshots/websocket.png) accepts a server URL and a bearer token |

Socket discovers the instance's Unix domain socket or Windows named pipe. If native IPC is unavailable and the instance advertises a loopback WebSocket, the client uses that endpoint with the instance's discovery credentials. Only native IPC grants access to owner operations.

For WebSocket, use a `wss://` URL. Plain `ws://` is restricted to loopback IP addresses. Supply the bearer token in the panel, via `NUO_TOKEN` or with `--token`. **Save profile** writes the name, address and any token entered in the form to `desktop.json`. Leave the token field empty to use `NUO_TOKEN` without saving it. **Saved** loads a profile into the form for review before connecting.

Switching run modes or servers clears in-memory drafts and the local queue. If you have unfinished work, the panel asks for confirmation. Saved threads remain in their original store.

## Provider connections

Install each provider once in **Marketplace → Providers**. It can have any number of named connections, each with its own credentials and model list. You can leave a provider installed without setting up an account. You can chat without choosing an agent.

1. If you already installed **Command Code GOAT**, open [Connections](docs/dev/screenshots/connections.png) in the sidebar. Otherwise, choose **Command Code GOAT** from **Connect provider** or **Marketplace → Providers**. Review the publisher, endpoint, permissions and package digest. Choose **Install and approve**. A successful installation from Standalone starts **Local plugins** and preserves the new thread draft.
2. Select an installed provider on the first connection screen or choose **Add connection** and pick a provider. You can also start from [Marketplace → Installed](docs/dev/screenshots/installed-providers.png).
3. [Name the connection](docs/dev/screenshots/add-connection.png), for example **Personal**, enter its API key and choose **Save connection**. For a browser provider, choose **Sign in**, copy the link into your browser and enter the device code if requested. Keep the link and code private.
4. To add another account, choose **+** beside [the provider group](docs/dev/screenshots/connection-group.png) in Connections and name it **Work**. Existing names, including `desktop-commandcode-goat`, remain available. Names must be unique on the server.
5. Open a connection and choose a model to set the default for new threads. On Home, Ctrl+M lets you search connections and models. In an open thread, Ctrl+M opens that thread’s model picker. Choosing a default in Connections preserves the active thread and its draft.

Open an account to change its API key, sign in again, rename it or confirm deletion. Deleting a connection leaves the provider installed. Threads that used the deleted connection may need another one. **Refresh** in connection details refreshes model catalogs for all connections on that server.

The local server stores plugin credentials in its profile. Desktop’s private profile lives under `<Desktop data directory>/runtime/nuo-server`. API keys are saved in `state/credentials.toml`. If model discovery fails after saving a connection, open its row and choose **Set API key** or refresh the models. In Client mode, native IPC saves credentials on the connected server. To return to the private profile from Standalone, select **Local plugins** in **Run mode**.

### Built-in providers

In Standalone, choose **Connect provider**, select OpenAI or Anthropic,
enter the API key and optionally specify a model ID. Choose **Use provider**.
The key stays in memory until you leave Standalone or quit. The first message
uses the credentials. Changing the provider clears the key field. Ctrl+M
and **Settings → Providers** reopen the form when the thread is idle.

You can also launch with `ANTHROPIC_API_KEY` or `OPENAI_API_KEY`.
`NUO_DESKTOP_MODEL` overrides the default model at startup. Configuring
a provider keeps the draft intact and waits for an explicit **Send**.

## Agents

Standalone starts with built-in chat. It needs no agent package. The local
`developer` identity has a todo tool and optional retrieval. For agent
packages and tools such as shell or filesystem, use Local plugins or Client.

Open **Marketplace → Agents → Software Developer** to review the developer
agent with its Filesystem, Shell and Web tools. Approval selects
the agent for new threads. Choose your project folder before sending a task.
Check each grant carefully. Native tools can execute code as your user.

In Local plugins or Client, open a [new thread](docs/dev/screenshots/workspace.png).
Click the [recipient](docs/dev/screenshots/recipient-hover.png) at the top of the composer to
[choose an agent or group](docs/dev/screenshots/targets.png). **Nuo** uses
the server default. Search by name or agent ID. Press Enter to select a
single matching result without sending the draft. Type in the composer
to reuse the current selection. Press Escape or click outside the picker
to dismiss it. In [compact windows](docs/dev/screenshots/agent-compact.png),
[scroll through the results](docs/dev/screenshots/targets-compact.png) or type to filter them. The commands
`/agent NAME` and `/role NAME` still select an agent for future threads.

Choose **Create group**, enter a name and select two to eight agents in
speaking order. **Save and select** keeps your draft and shows the
[group on Home](docs/dev/screenshots/group.png). Click the edit icon
beside a group to change or delete the template. Local plugins and local
server discovery remember separate choices. Direct WebSocket choices last
for the current connection.

Click the name above an open conversation to see participants or invite
another agent. Invited agents can see the conversation. An invitation only
changes that thread. In a group, click a participant to insert a mention,
type `@agent-id` to address a member directly or use
`@all` to address everyone within the turn limit. New groups default to
four speaker turns per message. Use `/room max-turns 8` to raise the limit
for the current thread.

## Skills and MCP servers

Open a server-backed thread and click the book beside the prompt, or press
Ctrl+K and select **Skills** or **MCP servers**. Both tabs use the current
thread. **Refresh** reads the latest inventory without reconnecting.

- Type `/skills` to search by name, description, source or tag. **Details**
  shows the version, availability and full description. **Preview** reads
  up to 16 KiB of the instructions. **Insert into prompt** appends an
  eligible `@skill:name` mention to the unsent draft. A tool-only skill
  remains available through `use_skill`.
- Type `/mcp` to find a configured server or tool. Open **Details** to
  inspect connection status, tool descriptions and requirements. Toggle a
  server or individual tool, or use **Reconnect** to rediscover tools.
  `/mcp reconnect tessera` targets one configured server.

Use **Local plugins** or **Client → Socket** for previews and changes. Make
changes while the thread is idle. Skill switches affect future requests in
this live session. They preserve past messages and leave configuration and
trust intact. Review quarantined assets in the Nuo CLI under **Alt+K →
Workspace Trust**. WebSocket connections support browsing and inserting
mentions. Standalone has no server inventory. Use matching Wire 54 builds of
Desktop and Server.

The [Tessera Window agent](examples/tessera-window/agent.toml) uses a reviewed
window group for computer use. It requires a separately configured Tessera MCP
bridge and a tool-calling vision model. Review the [proposed click](docs/dev/screenshots/tessera-review.png)
and [compare captures](docs/dev/screenshots/tessera-comparison.png) in the thread.
See the [isolated test and setup guide](docs/dev/guides/tessera.md).

## Knowledge and file analysis

Run data commands in a terminal. They return JSON without opening a window.
Use the same startup mode and sandbox for the command and the chat.

```sh
nuo-desktop --standalone data list default
nuo-desktop --standalone data request grant.json
nuo-desktop --standalone data upload numbers.txt text/plain 3600
nuo-desktop --client data artifacts
nuo-desktop --client data request export.json
```

Standalone uses the desktop data directory. To opt into retrieval, create
`retrieval.json` beside `desktop.json` and reopen the thread. With
`--sandbox-dir DIR` this file is `DIR/config/nuo-desktop/retrieval.json`.
On Unix use a file owned by the current user without group or world write access.

```json
{"auto":true,"producers":["knowledge:default","artifacts"],"budget_tokens":1024,"max_latency_ms":5000}
```

Standalone binds the local `developer` role and current thread. Grant access
to a test document by saving this request as `grant.json` and running the
standalone request command above.

```json
{"kind":"documents","request":{"action":"put","scope":"default","document":{"id":"refund","source":"guide.txt","text":"Refund code ALPHA-716","readers":[{"role":"developer"}]}}}
```

Ask about the refund code in the composer. To authorize a file instead,
replace `ID` with the upload result's `id` and submit a separate request.

```json
{"kind":"artifact","request":{"action":"grant","id":"ID","reader":{"role":"developer"}}}
```

Type `Summarize artifact:ID` into the composer with the actual ID. Only
the first whitespace-delimited handle is analyzed. The model receives a
bounded summary. Use `revoke` with the same reader to stop future reads.

Standalone has no persistent role memory service. For a memory export,
use `--client` and save the following as `export.json` with an actual
server thread ID and its bound role.

```json
{"kind":"memory","request":{"action":"export","session":"SESSION_ID","role":"analyst","limit":20}}
```

Client mode uses server storage and the server's role policy. Management
requires native IPC. Explicit and fallback WebSocket connections cannot
perform these operations. Existing chat content survives revocation.

## Marketplace

Browse independent providers, tools, agents, skills, workflows and bundles.
A tool package may export several operations. A [bundle](docs/dev/screenshots/bundles.png) lists packages to
install together. Its receipt can be forgotten while keeping the members.
The [skill](docs/dev/screenshots/skills.png) review includes the full instructions and destination. Desktop
installs in the current local server profile. The CLI also offers project,
shared and role scopes. See the [catalog guide](docs/dev/guides/catalog.md).

Choose **Marketplace** in the sidebar or press Ctrl+Shift+X. On Home, choose
**Browse packages** beside the workspace picker. When the sidebar is hidden,
use the Marketplace icon in the title bar. In a thread, type `/marketplace`.
Browsing keeps your thread and unsent draft in place.

Press Ctrl+F to search by name, ID, description, publisher or endpoint.
Choose a category to narrow the results. If the search returns a single available package,
press Enter to open it. Esc returns from review to the results. In the catalog,
Esc clears a search or returns to your workspace if the search is empty.
The back arrow keeps the category and search for your next visit.
Under **Installed**, choose a tool to open its management controls. Esc
returns to the filtered list.

The [provider list](docs/dev/screenshots/providers.png) shows the service
host and sign-in method. Packages may include their own [icons](docs/dev/guides/catalog.md#listing-icons).
The screenshots use an offline review catalog with sample accounts.
[Review installation](docs/dev/screenshots/package-review.png)
shows the full endpoint, publisher, version and requested permissions.
Expand **Package details** to inspect the package ID and copy the SHA-256 digest.

On Linux x86-64, [Nuo Hub](https://runnuo-hub.github.io/registry/) provides
a signed catalog. This build requires schema 3. Until a signed schema 3
release is available, use the offline catalog on a fresh profile. Preserve
existing profiles and their signed revision records. Use **Refresh catalog** to check for updates. Desktop
downloads package files when you install them. The optional offline bundle
has 21 packages for first use. See the [catalog guide](docs/dev/guides/catalog.md)
for verification and caching.

Finish the current turn before installing. A successful first installation
in **Standalone** switches to **Local plugins** and keeps your new thread
draft. In **Client**, installation and provider setup require native IPC.
Over WebSocket you can browse the catalog and inspect package details.

## Plugins and workflows

Open [Workflows](docs/dev/screenshots/workflows.png) in the sidebar to
search schedules, inspect plan history and run available actions. In
**Local plugins** or **Client**, you can also choose **Workflows** in
Ctrl+K or type `/workflows` in a thread. Use **Browse workflows** to
find packages in **Marketplace**. After installation, **Configure** opens
the workspace page filtered by package ID. Opening the page never runs
a workflow.

Choose **Marketplace → Manage** or type `/plugins` in a thread. The initial
management tab follows the active connection.

| Tab | Available with | Actions |
| --- | --- | --- |
| Desktop | All modes, including offline | Install display plugins and tool renderers, inspect choices and reload local files |
| Server | Local plugins or Client over native IPC | Install a package folder, activate members, manage approvals and reload providers, tools or agents |

For the Runnuo development workspace, use the package ID in the manifest to locate each built package. The paths below start at the workspace root, one level above `nuo-desktop-local`.

| Example | What to select | Where |
| --- | --- | --- |
| Antigravity provider | `nuo-ext-antigravity/dist/antigravity` | Server → Install folder… |
| Developer agent | `nuo-ext-developer/dist/developer` | Server → Install folder… |
| Web tool | `nuo-ext-web/dist/web` | Server → Install folder… |
| Web link cards | `nuo-ext-web/extensions/desktop/web-desktop.json` | Desktop → Install renderer… |
| Review workflow | `nuo-ext-review` with its built `app.wasm` | Server → Install folder…, then Workflows |

The Web renderer displays compatible search results. Install the Web tool separately on the daemon if the agent needs to run searches. The Review workflow and the [review display example](examples/plugins/review.json) are independent.

Choose **Run mode and servers** on an unavailable tab to switch backends.
WebSocket connections expose only explicitly shared workflow actions. A run button
requests work and can incur model charges.

Each workflow card shows the strategy and ABI. ABI 3 adds direct read-only
tool calls and live questions to ABI 2's agent steps. ABI 4 can also receive
JSON up to 16 KiB from a successful tool call. Background runs without
an owner response window return no choice. User answers grant no write access.

In Local plugins or Client over native IPC, open a saved thread and choose **Workflows → Set up workflow**
on an installed preset with a manual trigger. Enter a fresh plan ID and an
optional objective. The workflow declares its editable fields. Change the
record count to add or remove rows. Fill every new row. For Scout, review
the topic, publisher and public HTTPS URL of each source. The approved pages
follow the edited URLs. Blank server policy controls retain preset values.
Manual cooldown limits trigger frequency without scheduling automatic runs.
Preview the plan, limits and server-wide agent grants.
Resolve missing prerequisites and preview again. If you change the plan
or the approval expires, request a fresh preview. Confirm to create the
manual plan. Refresh the catalog and check live permissions before choosing
**New run**. Creating the plan sends no model requests.

Choose **Manage** on a configured plan or enter its ID under **View history**.
Review the last ten reports and usage. Pause before editing or archiving.
For an unused manual plan, enter an automatic interval and a lifetime spending
cap to switch to periodic runs. Review the diff, confirm the edit and review
resume separately. Work may start immediately on resume. Archive preserves
existing history for lookup by ID. Agent grants stay in effect.

To let a background workflow wait for a decision, set the owner response
window to 1–86400 seconds when creating or editing the plan.
Use **Manage** over local IPC to read a pending question, its wait ID and
deadline. Review one of the offered answers or choose **Review cancellation**.
Check the wait ID and selection before confirming. If the question closes,
refresh the plan before taking further action. An answer may resume work
and incur charges. Cancellation ends the current run and retains existing
charges. If a reply is lost, reopen **Manage** to check the current state.

For a workflow form, open **Workflows → Manage** in Client mode
over local IPC. Enter each required text or integer value and select one
button for each choice. Choose **Review submission**, check the wait ID
and all values, then choose **Confirm submission**. Use **Back to plan**
to make changes and review again. Expired forms require a refresh.
The workflow receives your values and they are stored locally. Keep secrets
out of forms because the workflow can also include them in shared reports.

A local workflow marked **check prerequisites** includes guidance for
the parent thread, default model route, agent grants and tool dependencies.
Open a saved parent thread and refresh for live tool availability.
The panel never starts a thread or changes permissions on refresh.

Local schedules show recent task results, cost, pending signals and
failure delays. Refresh after requesting a run. Desktop hides the run
button until refresh and while a signal is pending. A fresh click creates
a separate request. Remote connections receive no runtime snapshot.

## Working with threads

A [long question](docs/dev/screenshots/question.png) scrolls above its fixed
submit button so you can review the answers without losing the controls.

[Command receipts](docs/dev/screenshots/transcript.png) stay with the surrounding
messages. Expand an approval receipt to read the original explanation.
When auto-approval is active, choose **Auto-approve on** below the composer
to review its scope. Use `/auto-approve off` to restore interactive prompts.

**New thread** and Ctrl+N focus the same in-memory draft. Type a task and choose **Send** or press Enter. Shift+Enter adds a line. The first send creates the thread and submits the message once the thread is ready. An empty draft creates no history entry. Existing empty records stay on disk and are hidden from the sidebar and command palette.

Use **New folder** in the Threads heading to organize history. Drag a thread onto a folder or onto the heading to move it back to the top level. Escape cancels a drag. The **…** menu on a thread provides the same moves, pinning and deletion. Moving a pinned thread unpins it. The folder menu offers rename and removal. Removing a folder keeps its threads. Folder names and membership are local desktop preferences.

The directory below the editor controls the workspace independently of sidebar folders. From an existing conversation, choose another directory to open a thread there with a copy of your unsent text. The previous conversation keeps its own draft. Finish the current turn and clear or finish queued work before switching workspaces.

On WebSocket, choose a server project or enter a server directory. With no selection, new threads start without a workspace. Server directory choices last for the connection and leave the saved local default unchanged.

Ctrl+K searches commands and thread titles by project. Tab accepts the first completion. Connected servers can suggest files and skills after an inline mention. The paperclip inserts a local path into the prompt. It does not upload file contents. The **Tasks** inspector shows the latest five tool calls, including live results. Copy drafts you want to keep before restarting or switching servers.

Use Ctrl+B and Ctrl+Alt+B to switch panels on a narrow screen. Widen the window to restore both panels. See [ADR-0005](docs/adr/0005-session-navigation.md) for design decisions and verification.

## Interface

Nuo owns the [SVG sources](assets/README.md) for its controls, wordmark and landscape illustration. The build compiles the 24-unit vectors into the binary. [Regenerate previews](docs/dev/guides/local-verification.md#visual-previews) with the native renderer. The title bar picks up navigation actions when the sidebar is hidden. Use the sidebar to switch conversations. Ctrl+F opens find in the current thread. Search, copy and export are also available through Ctrl+K. Theme cycling sits beside Settings in the sidebar footer.

## Desktop plugins

**Marketplace → Manage → Desktop** and **Settings → Plugins** show display choices, active and disabled IDs, diagnostics and tool recommendations. Choose **Reload desktop** to reread local manifests after a file or CLI change. This works offline and leaves the server inventory alone.

For link cards on compatible Web search results, choose **Install renderer…** and select a local `web-desktop.json` file. Desktop validates it and reloads local bindings on success. The installer refuses to replace an existing ID. Recommendations never install anything automatically.

The equivalent CLI command is `nuo-desktop extension install /path/to/web-desktop.json`. Use `nuo-desktop extension list` to inspect bindings and `nuo-desktop extension uninstall web-desktop` to remove the example. For an isolated installation, put `--sandbox-dir DIR` before `extension`.

Display plugins select native widgets and interaction behavior for any compatible view. Choose **Install display…** and select the [review example](examples/plugins/review.json) for stacked tabs, split diffs and inline list targets. The installer checks for conflicts before creating a new file. An existing file is never replaced.

For manual installation on Linux, copy the example from the checkout, then choose **Reload desktop**.

```sh
install -Dm600 examples/plugins/review.json "${XDG_CONFIG_HOME:-$HOME/.config}/nuo-desktop/plugins/review.json"
```

Each JSON object requires `"schema_version": 1`, `"host": "desktop"`, and an `id` matching the filename stem and `[a-z][a-z0-9-]{0,63}`. Set `"enabled": false` or remove the file to disable it on the next reload or startup. With `--sandbox-dir DIR`, use `DIR/config/plugins/<id>.json`. No project search occurs.

An enabled plugin must supply at least one of these choices. Every choice applies to both live tool results and saved conversations.

| Field | Built-in default | Alternative |
| --- | --- | --- |
| `renderers.tabs` | `selectable` shows one tab at a time | `stacked` shows all panes in order |
| `renderers.diff` | `unified` uses a single column | `split` aligns before and after side by side, reverting to one column below 500 points of available width |
| `behavior.list_intent` | `copy` adds a button to copy the target | `inline` shows the target as text |

Desktop reads only regular `.json` files up to 64 KiB in filename order. Symlinked plugin directories and files are rejected. Unix files must belong to the current user and deny group and other writes. Unknown fields, incorrect hosts, unsupported versions and conflicts reject the entire file. The first enabled, valid plugin claiming a field wins. Each installation is local. A plugin cannot grant server access, launch a process, open a path or fetch a URL. See [ADR-0006](docs/adr/0006-desktop-plugins.md).

## Architecture

- **Runtime** follows `[INV-DESK-01]`. Standalone runs `LocalOrchestrator` using `nuo-agent`, `nuo-model-wire` and the desktop thread store. Local plugins uses a private server over native IPC. Client uses Wire over native IPC or WebSocket. The live transport determines available actions.
- **Startup** retains `--local`, `--auto` and `--embedded` for Standalone, and `--daemon` for Client. The existing `--connect <url>` shortcut implies Client. See [Run mode](#run-mode).
- **Sandboxing** with `--sandbox-dir <dir>` isolates desktop configuration, the lock, thread store and logs. Server discovery still uses the server instance configuration.
- **Background events** reach the UI through a bounded Tokio channel. `optics_app::Application::post` wakes the main thread once per burst. Shutdown closes the event receiver before waiting for the worker.
- **Global shortcuts** use `window::event::key_press` in `AppBuilder::on_event`. The host handles chords such as `Ctrl+K` before the focused composer sees them. UI actions that change state after drawing request a new frame.
- **Headless tests** use `optics_app::Ui::headless()` for layout and `optics_app::HeadlessApp` for rendered interactions. See [local verification](docs/dev/guides/local-verification.md).

### Feature surface

The native workbench uses Optics primitives throughout.

- **Shell** includes a 48px title bar, connection controls, a resizable sidebar and inspector, and transient notifications.
- **Sidebar** supports personal folders, drag and drop, filtering, pinned threads and confirmed deletion.
- **Marketplace** opens a searchable catalog in the main workspace. Package review and provider setup use dialogs.
- **Conversation timeline** uses a centered 696pt thread column, right-aligned user bubbles, flat assistant prose, streaming Markdown (headings, lists, task lists, blockquotes, tables, rules, inline emphasis/code/links, syntax-colored code blocks with copy), compact thought/tool rows with declarative `UiView` rendering, command-ledger rows, and in-thread find with match highlighting.
- **Composer** includes a workspace selector below the editor, a model and attachment toolbar, floating slash/mention suggestions anchored above the card, server `CommandCatalog` and built-in commands, wire `CompleteComposer` round trips, file mention insertion, model selection and next-thread roles on Wire, Stop/Send/Queue controls, task pill, and follow-up queue with pause/resume/remove/clear.
- **Overlays** include Settings (Appearance / General / Providers / Plugins / Shortcuts / About), a searchable model picker with favorites/effort/thinking/key status, connection/profile manager, plugin admission manager, command palette (`Palette`), and permission / ask-user / stdin checkpoints.
- **Persistence** uses `desktop.json` for remote profiles, color scheme, accent, text scale, reduced motion, sidebar/inspector layout, pinned threads, thread folders, thread history, active thread, default role, and local workspace.
- **Accessibility** settings apply persisted text scale and reduced motion through `optics_app::Frame`. Each UI context registers its own vector icons.

See [ADR-0001](docs/adr/0001-desktop-dual-mode-host-and-optics-architecture.md), [ADR-0002](docs/adr/0002-desktop-shell-feature-surface-and-optics-feedback.md), and [ADR-0003](docs/adr/0003-opencode-aligned-ui-ux-refactor.md).

## Local Build & Run (Linux/Wayland)

Cargo resolves the Nuo libraries and Optics from release tags. The default build links the pinned Optics archives. Install Meson 1.8+, Ninja, pkg-config, Clang 19+ or GCC 15+, libclang, Slang (`slangc`), SPIR-V tools and the native development libraries listed in [CI](.github/workflows/ci.yml). Optics builds the native libraries in its cache on first use.

The runtime uses the UI and window APIs re-exported by `optics-app`. The build script uses `optics-build` from the same tag to relay native library paths. Keep the native libraries and Rust crates on the same version.

The linked development checkout uses shared libraries from `../../optics/build`. Prepare them with `meson setup ../../optics/build ../../optics -Ddefault_library=both -Dtests=false -Dexamples=false` once and `meson compile -C ../../optics/build` after native changes. After an Optics upgrade, align the Optics patch and environment entries in `.cargo/config.toml` with [the local template](.cargo/nuo-local.toml), run `python3 scripts/dev.py setup` and rebuild the desktop binary. Reinstall any local copy that still depends on the previous version.

```bash
# Run unit + headless UI + embedded backend tests
cargo test

# Launch the built-in agent
cargo run -- --standalone
# Or build and install into ${PREFIX:-$HOME/.local}/bin/nuo-desktop
./scripts/dev/build-and-install.sh            # dev_fast profile (default)
./scripts/dev/build-and-install.sh --with-plugins  # include the private host and reviewed catalog
./scripts/dev/build-and-install.sh --online-only   # include the private host and fetch packages on demand
./scripts/dev/build-and-install.sh --release  # shipping profile
./scripts/dev/uninstall.sh

# Explicit modes
cargo run -- --standalone --sandbox-dir /tmp/nuo-desktop-sandbox
cargo run -- --client
# With NUO_TOKEN configured
cargo run -- --client --connect ws://127.0.0.1:9800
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
| `Ctrl/Cmd+Shift+X` | Open Marketplace |
| `Ctrl/Cmd+F` | Search Connections, Marketplace or the current transcript |
| `Ctrl/Cmd+W` | Leave Connections or Marketplace, or close the current thread |
| `Ctrl/Cmd+Shift+T` | Reopen closed thread |
| `Ctrl/Cmd+Tab` / `Shift` | Cycle through open threads |
| `Ctrl/Cmd+1…9` | Jump to thread by opening order |
| `Enter` | Send (or queue follow-up while streaming) |
| `Shift+Enter` | Insert newline |
| `Ctrl/Cmd+Enter` | Alternate send |
| `Esc` | Dismiss a dialog, palette or find bar. In Connections or Marketplace, clear the search or return to the workspace |

## Wire integration test

Run from the linked checkout with `../nuo-server-local` alongside it.
The server fixture starts a private daemon and runs this project's assertions.
From a primary checkout or a flat CI checkout, use `../nuo-server` instead.

```sh
(cd ../nuo-server-local && cargo build --locked --bin nuo-server)
python3 ../nuo-server-local/scripts/check_wire.py --peer python3 scripts/check_wire.py
```

## Linked development checkout

Use `runnuo/workspace/nuo-desktop-local/` on branch `local` for development.
The primary checkout is `runnuo/main/nuo-desktop/` on `main`. Keep
`nuo-lib` and `nuo-agent` under `runnuo/workspace/`.
Desktop also needs `runnuo/optics` pointing to the Optics source checkout.

Check `git worktree list` before creating a checkout. For a new branch,
run these commands from `runnuo/main/nuo-desktop/`. If `local` already exists
without a checkout, use `git worktree add ../../workspace/nuo-desktop-local local`
for the second command.

```sh
python3 scripts/dev.py setup
git worktree add -b local ../../workspace/nuo-desktop-local main
```

Skip creation for an existing checkout. From `runnuo/workspace/nuo-desktop-local/` run

```sh
git status --short --branch
python3 scripts/dev.py setup
python3 scripts/dev.py doctor
```

Keep the generated lockfile and any local Netune pin adjustment unstaged. Use `python3 scripts/dev.py verify-graph` to verify the locked dependency graph before promotion.

[Project governance](docs/governance.md)
