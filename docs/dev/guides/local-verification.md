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

## Server plugin actions

After building the server and Review package, run from the Desktop checkout.

```sh
python3 ../nuo-server/scripts/check_wire.py --workflow ../extensions/nuo-ext-review \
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

The test opens local IPC and WebSocket connections, checks both status
views and verifies that the remote peer cannot fetch inventory or invoke
the unshared report.
