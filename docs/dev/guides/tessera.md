# Verify computer use through Tessera MCP

Keep the installed compositor running. The first check below uses two
disposable Tessera processes. For interactive work, keep a separate nested
instance open and reconnect the bridge between changes.

Desktop runs in **Client → Socket** mode. The daemon owns the model, the
agent, user-asset trust and the MCP subprocess. Desktop uses the existing
thread and permission messages over native Wire. Tessera owns the window
group, input seat, observations and action receipts. This path uses regular
MCP tools. The Wire computer-use form service and Standalone mode are
separate features.

## Review a click in Desktop

The [permission card](../screenshots/tessera-review.png) shows the window
ID, original capture dimensions, mouse button and pixel coordinates. Select
**Enlarge** to check the target. **Allow once** approves that request and
**Deny** rejects it. Desktop only offers one-time decisions for Tessera
interaction domain requests. Existing grants and unattended mode can still
skip a prompt.

The marker requires a single click in `capture_pixel` coordinates for the
same observation and window. Other input batches use the argument view.
Desktop reads the inline PNG from `mcp__tessera__interaction_domain_capture`.
It never opens a path in the MCP result. A missing or unsupported image can
leave the preview unavailable. Inspect the actual window before approving.

The [comparison](../screenshots/tessera-comparison.png) pairs the source
capture with the next observation after a matching dispatch receipt. Open
either image and switch between **Before** and **After**. The marker belongs
to the source frame. A second capture can show an unchanged application.
Desktop keeps only the latest pair in memory. Dismiss it with the close
button. Starting another prompt, switching threads or reconnecting Tessera
clears the preview. Reopening history does not restore it.

**Stop turn** interrupts the agent. To reclaim a mirrored window, open
Overview with Super+O in the target Tessera session and drag its mirror to
**Physical desktop**. When the agent requests a reset, **Release control**
approves returning transferred groups and terminating apps launched in
the domain. **Control released** appears only after a `revoked` response.
The panel has no independent pause or revoke channel.

## Repeat the counter test

Run from the linked Linux Desktop checkout with the Runnuo sibling layout,
a built shared Optics tree, matching local Cargo locks, Vulkan, D-Bus,
Python 3.11+ and Pillow. The test expects the external peer fixture in
`../../../tessera-desktop/workspace/tessera-local/tests/e2e/mcp_scopes.rs`. Pass
`--tessera /path/to/tessera-local` to select another checkout. Cargo builds
the required debug binaries and test executables incrementally.

```sh
python3 -B scripts/check_tessera.py
```

The default [model](../../../scripts/tessera_model.py) is a loopback Chat
Completions server. It finds the green button in the actual model image.
It maps the center back to the original capture dimensions on each axis.
For example, a 1920 × 1080 capture reached the model as 1568 × 882 in
local testing. Supplying the smaller image coordinates unchanged can hit
the wrong target. No provider credential is needed.

To retain the Desktop panels, both directed captures and the counters, give
a new directory. Without this option the runner removes the private instance
and its evidence on exit.

```sh
python3 -B scripts/check_tessera.py --evidence "target/tessera/offline-$(date +%s)"
```

For a **billable** run, stage the reviewed Command Code GOAT package in
`../nuo-ext-commandcode-goat/dist/commandcode-goat`. Use a vision
model with tool calling available on the account. The provider's catalog can
include models outside the plan. The daemon refreshes the empty catalog before
selecting a route. Only the disposable test desktop, its tool results and test
conversation should reach the provider. Treat the provider as an external
recipient of the screenshots, window metadata and short-lived tokens.

```bash
(
  read -rsp 'Command Code API key ' COMMANDCODE_API_KEY
  export COMMANDCODE_API_KEY
  python3 -B scripts/check_tessera.py --live deepseek/deepseek-v4-flash-vision-exp \
    --evidence "target/tessera/live-$(date +%s)"
)
```

The [runner](../../../scripts/check_tessera.py) clears the provider variable
before builds, starts a private native-only daemon and passes the credential
only to that daemon. Its MCP command uses `/usr/bin/env -i` and pins the inner
socket, data directory, runtime directory and window ID. A fresh test home
contains only the reviewed fixture assets. The ignored [Desktop test](../../../src/backend/computer_use.rs)
checks the daemon PID, endpoint, agent and initial disconnected state before
granting user-asset trust in that home. It clicks **Reconnect** through a CPU
Optics workbench using the live tool list. A Vulkan headless workbench
renders the actual turn, checks the click marker against the green button,
clicks **Allow once** and **Release control**, and opens both comparison
views. The headless parent supplies
approval input to the inner compositor. Never aim this fixture at an existing
session.

A pass requires all seven calls in order, with one click and no retries.

| Step | Evidence |
| --- | --- |
| Ensure, preview, transfer | The preview contains just the test window. The approved transfer matches it and commits. |
| Capture | The Wire result has a PNG and the window reports count 0. |
| Act | The action targets the selected window in capture pixels. The receipt confirms one dispatched action. |
| Capture again | A second PNG arrives and the window reports count 1. |
| Reset | The domain is revoked. The Wayland client records exactly one left press and release on the button, no keyboard events, scrolls or drags. |

A receipt alone does not prove the application changed. The test asks for
a specific sequence. Passing it provides evidence for that operation, without
measuring open-ended planning or arbitrary applications.

## Keep a visible inner desktop running

From Desktop, start a preview session in terminal A. Keep the inner desktop
open while editing the model instructions, client or bridge.

```sh
cd ../../../tessera-desktop/workspace/tessera-local
TESSERA_PREVIEW=echo ./scripts/run-nested-session.sh --profile dev --instance nuo
```

In terminal B use the same checkout and profile. Check that the printed
socket matches terminal A. Launch a disposable application inside the nested
desktop and identify its window. Do not select a window from the host list.

```sh
cd ../../../tessera-desktop/workspace/tessera-local
bin=$(./scripts/run-nested-session.sh --profile dev --instance nuo --print-bin-dir)
ipc=$(./scripts/run-nested-session.sh --profile dev --instance nuo --print-ipc)
printf '%s\n' "$bin" "$ipc"
test -S "$ipc" && "$bin/tessera" --socket "$ipc" window --json
```

For an additional Optics target, compile the small counter in the sibling
checkout and launch it with the **inner** display name printed by A. Verify
the name differs from the current host display before running the last line.

```sh
cd ../optics
work=$(mktemp -d)
export PKG_CONFIG_PATH="$PWD/build/meson-uninstalled"
clang -std=c23 examples/getting_started/hello_app.c -o "$work/hello_app" \
  $(pkg-config --cflags --libs optics-app) \
  -Wl,-rpath,"$PWD/build/libs/app:$PWD/build/libs/window:$PWD/build/libs/ui:$PWD/build/libs/text:$PWD/build/libs/gfx"
test -n "$INNER_DISPLAY" && test "$INNER_DISPLAY" != "$WAYLAND_DISPLAY" && \
  env -u WAYLAND_SOCKET WAYLAND_DISPLAY="$INNER_DISPLAY" "$work/hello_app"
```

Use a separate development `NUO_HOME` for Server, CLI and Desktop. Configure
a tool-calling vision model there. In its `nuo-server/config/agent.toml`,
substitute the absolute paths from above, the reviewed window ID and a unique
installation ID. Use a private directory owned by the user for the bridge
runtime and data. TOML does not expand shell variables.

```toml
[mcp.tessera]
command = [
  "/usr/bin/env", "-i",
  "XDG_RUNTIME_DIR=/absolute/private/run",
  "TESSERA_MCP_SOCKET=/absolute/nested/tessera.sock",
  "TESSERA_MCP_DATA_DIR=/absolute/private/data",
  "TESSERA_MCP_MODE=window:42",
  "TESSERA_MCP_INSTANCE_ID=replace-with-a-unique-id",
  "TESSERA_MCP_LABEL=Nuo development",
  "/absolute/bin/tessera-mcp", "serve"
]
read_only = false
enable_resources = false
defer_tools = false
allow_tools = [
  "interaction_domain_ensure", "interaction_domain_preview_transfer",
  "interaction_domain_transfer_window", "interaction_domain_capture",
  "interaction_domain_act", "interaction_domain_reset"
]
```

1. Pair first by running the exact command array above in a shell with
   `check` in place of `serve`. Review the pairing dialog inside the nested
   desktop. This avoids racing the daemon's eight-second discovery timeout.
   Wait for the check to exit and release its connector lock.
2. Start the development daemon with `nuo-server run --zero-tcp`. From
   Desktop, run `nuo-server plugin install examples/tessera-window` against
   that instance. The [agent](../../../examples/tessera-window/agent.toml)
   selects six tools and has no shell, filesystem or general desktop tools.
3. Review **User assets** in the Nuo CLI for this instance and workspace.
   Trust covers all user-level executable assets, including other configured
   servers. Use a clean instance. Stop the CLI test session and restart only
   the development daemon if that session still owns the connector lock.
4. Run `cargo run --locked -- --client --sandbox-dir "$NUO_HOME/desktop"`.
   Select `tessera-window` before creating a session. On an idle thread use
   `/mcp` to check the six tools. Ask it to click **Click me** once in the
   selected window, verify the count and explicitly reset the domain. Review
   the group and each action. Runtime grants also appear inside Tessera.

One connector identity has one process lock. Keep one active test thread.
Use a fresh observation after reconnecting or after a refusal. Tokens are
connection-bound, short-lived and single-use. Stop on ambiguous delivery and
inspect the application before authorizing any further input. Canceling a
model turn does not revoke a Tessera domain or undo an already delivered click.

## What to restart

| Change | Shortest check |
| --- | --- |
| Desktop layout and dialogs | Run `cargo test --locked --bin nuo-desktop mcp_` with no compositor. Restart only Desktop for manual testing. |
| Agent instructions or role capabilities | Install the updated agent, reload roles and open a fresh thread. Release the previous connector first. |
| Bridge implementation | From Tessera run `cargo build --locked -p tessera-mcp`, then `/mcp reconnect tessera` on the idle thread. This reloads the executable at the configured path. |
| MCP command, socket or window ID | Review the updated configuration and trust, then reload Server configuration or restart the development daemon. Reconnect uses the in-memory declaration. |
| Tessera configuration | Edit the nested session's printed config. Hot-reloadable settings apply to the running instance. |
| Tessera Rust code or a loaded native library | Rebuild the relevant component, including `meson compile -C ../../optics/build` from Desktop for native Optics changes. Restart the affected process and relaunch inner clients if the inner compositor changed. Recheck window IDs. |
| KMS, direct scanout or physical seat handoff | Use Tessera's separate hardware verification procedure. These properties are outside the nested check. |
