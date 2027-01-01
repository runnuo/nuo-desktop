# Local Verification (`nuo-desktop`)

Use the smallest test that reproduces the behavior. Keep implementation checks beside the code under `#[cfg(test)]`. Use one `tests/integration/main.rs` entry per package for public API interactions. Put real process scenarios under `tests/e2e/main.rs` in packages that ship binaries. Keep helpers local until multiple suites actually share them.

The desktop binary keeps its private storage integration tests in [platform/store.rs](../../../src/platform/store.rs) under the `integration` module. The [E2E suite](../../../tests/e2e/main.rs) starts the real binary with a temporary sandbox and verifies single-instance refusal before graphics initialization. The [Wire test](../../../README.md#wire-integration-test) exercises the backend against a private daemon. These checks do not drive a graphical desktop.

## Local checks

Install `cargo-nextest` and run from this repository. The [profiles](../../../.config/nextest.toml) isolate each test in a separate process, bound its runtime and disable retries. A test must pass alone, without relying on another test's initialization. Use disposable storage and private endpoints. Keep user credentials and live services out of automated runs.

```sh
cargo nextest run --locked --workspace --profile unit
cargo nextest run --locked --workspace --profile integration
cargo nextest run --locked --workspace --profile e2e
```

Build external prerequisites before starting a suite. Test functions must not invoke Cargo. Document the command for every gated test and keep its invocation in the owning workflow.

## Tessera computer use

Run `python3 -B scripts/check_tessera.py` for the isolated Linux counter.
The [Tessera guide](tessera.md) covers prerequisites, collecting screenshots,
the optional paid model trial and an interactive nested session.

## Marketplace

Start Desktop in a disposable profile with `cargo run --locked -- --standalone --sandbox-dir "$(mktemp -d)"`. Use the [catalog guide](catalog.md) to prepare an offline bundle or test a real installation. These navigation checks need no provider key.

1. Type an unsent draft on Home. Choose **Browse packages** beside the workspace picker. Verify that the catalog opens in the main workspace and the sidebar stays usable.
2. Choose **Providers**, press Ctrl+F and search for `commandcode-goat`. Press Enter to open the single result. Press Esc to return to the filtered list without approving anything.
3. Use the back arrow and check the unsent draft. Reopen **Marketplace** from the sidebar and verify the category and query. Press Esc to clear the query and again to return to Home.
4. Hide the sidebar with Ctrl+B. Open Marketplace from the title bar, return to Home and reopen with Ctrl+Shift+X. Choose **Manage** and verify that Esc closes the plugin manager and reveals the catalog.
5. From an existing thread with an unsent message, open Marketplace and press Ctrl+W. Verify that the same thread and draft remain active.

When checking a WebSocket connection, verify that catalog browsing works and installation is unavailable. For a local installation, finish the current turn and use the matching private host or a Client connection over native IPC.

## Provider connections

With the prerequisites in the [catalog guide](catalog.md#verify-the-new-user-experience), run the isolated two-account test. It uses a private server, disposable profile, loopback model endpoint and synthetic credentials.

```sh
cargo test --locked --bin nuo-desktop -- backend::discover::tests::private_native_picker_authenticates_selects_and_chats --exact --ignored
```

Verify that correcting one key, adding a second connection and renaming it preserve the first default. The test selects a model on the second connection, deletes the first and verifies the route with a streamed response after a restart. To check the native entry point without credentials, install a provider and open **Connections**. Choose the provider, type a name and press Esc. Reopen the form and confirm it contains no saved key or account.

## Skills and MCP

Build the matching Wire 54 server and run from Desktop.

```sh
python3 -B ../nuo-server-local/scripts/check_wire.py --capabilities --peer python3 -B scripts/check_wire.py
```

The fixture creates a synthetic user skill and an untrusted MCP command in a disposable instance. The
native client reads the private preview, toggles the skill, and verifies
both eligibility and completion. Enabling or reconnecting the MCP server still requires trust. The WebSocket client verifies preview
denial. In a live thread, use `/skills` and `/mcp` to check filtering and
details at 150% text scale. Open the book from a nonempty draft and insert
a mention. Confirm the original text remains unsent. For a real connector
see the [Tessera guide](tessera.md).

## Workflows and server plugin actions

With a saved draft, open **Connections** and click **Workflows** before the
account list finishes loading. Check that the [Workflows page](../screenshots/workflows.png)
replaces Connections, the sidebar highlights Workflows and no plugin dialog
opens. Search for a schedule, press Esc to clear the query and press Ctrl+W
to return to the draft. On an empty local server, **Browse workflows**
opens the marketplace with its Workflows filter selected. **Configure**
on an installed workflow should return to the workspace without running it.

After building the server and Review package, run from the Desktop checkout.

```sh
python3 ../nuo-server-local/scripts/check_wire.py --workflow ../nuo-ext-review \
  --peer python3 scripts/check_wire.py
```

The fixture creates a temporary instance, mounts a disabled workflow,
and checks that only owner IPC receives the runtime snapshot.
To supply an existing fixture, use a private daemon with a paused schedule exposing only `status` through
`remote_actions`. Its package must also declare a local `report` action.
Set NUO_HOME to the test instance and DAEMON_URL and DAEMON_TOKEN to its
authenticated WebSocket endpoint and credential. Set NUO_TEST_EXTENSION_PLAN
to the schedule ID to include action checks in the live transport test.

```sh
cargo test --locked desktop_live_ipc_then_authenticated_websocket -- --ignored
```

The test opens native IPC, a discovered WebSocket fallback and an explicit WebSocket connection. It checks both status
views and verifies that the remote peer cannot fetch inventory or invoke
the unshared report.

## Command palette

The CPU test runs in the unit suite. To exercise both CPU and Vulkan rendering on a machine with a Vulkan device, run

```sh
cargo test --locked --bin nuo-desktop ui::preview::commands -- --include-ignored --test-threads=1
```

At 1120 × 740 logical pixels and 2× scale, the test opens [Commands](../screenshots/commands.png), searches, presses Escape and reopens with a clean query. It clicks the background over Marketplace to check that the click only dismisses the palette. It then selects **Open plugins** by mouse and by pressing Enter.

For a native check, launch `cargo run --locked -- --standalone --sandbox-dir "$(mktemp -d)"` in a Wayland session. Try the sidebar, the composer button and Ctrl+K. If the window exits unexpectedly, save the first-frame dimensions and the Optics error with the last UI frame details.

## Visual previews

Run `./scripts/preview.sh` with ImageMagick 7 installed to refresh the native screenshots in `docs/dev/screenshots`. Pass an output directory as the first argument for a separate comparison. The [fixture](../../../src/ui/preview.rs) uses Optics CPU rendering at 2× scale, the local review example and synthetic session data. It needs no compositor, API key or server. Fonts can vary across machines.

Review the run mode selector, Socket and WebSocket setup, the dark workspace with an agent selected, the light first launch, an empty thread, the workspace picker, deletion confirmation, the conversation with recent tools, the 760 × 520 view at 125% text size, the Desktop plugin panel and the vector gallery. With a prepared catalog, also check the Marketplace page and provider setup.

The [hover preview](../screenshots/hover.png) places the pointer 60% across the Marketplace row and waits for the hint. The native capture omits the system cursor.

The preview test clicks the thread filter and editor in both themes. It compares pixels along the right edge to catch background or focus changes away from the caret and checks that the workspace menu opens inside the viewport.

## Linked development checkout

Keep machine-specific paths in `.cargo/config.toml` in the linked
worktree. The shared `.cargo/local.toml.example` is a setup template.
When upgrading, preserve any edits to the old template in the ignored
copy before pulling. Check `git check-ignore -v .cargo/config.toml`
and review `git diff --cached -- .cargo Cargo.lock` before promoting changes
to `main`.
