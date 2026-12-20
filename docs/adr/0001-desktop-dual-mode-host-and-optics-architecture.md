---
id: ADR-0001
title: "Dual-mode desktop host over nuo-lib Wire API and optics native UI stack"
status: accepted
date: 2026-12-08
scope: [nuo-desktop, nuo-lib, optics]
superseded_by: null
negative_knowledge: true
---

# 0001. Dual-mode desktop host over `nuo-lib` Wire API and `optics` native UI stack

> Current workspace and dependency decisions are in [ADR-0004](0004-desktop-composition.md).

- Status: Accepted
- Date: 2026-12-08

---

## Context and Problem Statement

`nuo-desktop` must serve both out-of-the-box single-machine users (double-click to run without installing `nuo-server` or systemd/launchd units) and multi-client developers (reusing an existing local `nuo-server` daemon or connecting to a remote `ws://`/`wss://` host), while maintaining 100% identical runtime, plugin, context, and security semantics with `nuo-server` and `nuo-cli`.

## Architectural Decisions

1. **Strict Wire-only UI boundary (`[INV-DESK-01]`)**:
   UI state and actions communicate solely via `nuo-client` against a `ServerInfo` / remote URL target. The UI never calls `nuo-agent` or `nuo-persistence` directly.
2. **Connect-first + Embedded-fallback (`Auto` default)**:
   - `Auto`: probe for a live local daemon via `nuo_client::discover`; if absent, acquire `server.lock` and start `nuo_runtime::api::EmbeddedRuntime`, publishing a `DiscoveryLease` so `nuo-cli` can attach to the running desktop instance without deadlocking on `server.lock`. If another server won the lock race, fall back to attaching to it.
   - `Embedded`: always start `EmbeddedRuntime`. An optional startup-only `--sandbox-dir <path>` overrides `NUO_HOME` before `nuo_host::paths::DEFAULT` (`OnceLock`) initializes, isolating the embedded runtime without touching global `server.lock` or `server.json`.
   - `Remote`: connect directly to a `ws://` or `wss://` endpoint with optional Bearer token.
3. **Zero-polling Tokio <-> `optics` bridge**:
   `optics_app::Application` owns the main thread; Tokio runs on a background multi-thread runtime. Background tasks send `UiEvent` values through an `mpsc` channel and immediately wake the main loop via `optics_window::post_to_main_thread`.
4. **Pure state machine + headless UI testing (`[INV-DESK-03]`)**:
   `AppState` and `reducer::reduce` are IO-free; `ui::build` operates on `&mut optics_ui::Frame` so CI verifies UI layout and interactions through `optics_ui::Ui::headless()` without a GPU.
5. **Graceful shutdown via `AppBuilder::on_stop`**:
   `optics-app` Rust bindings do not yet expose `OPTICS_WINDOW_EVENT_CLOSE` interception (`on_event: None`), so M0/M1 performs deterministic drain and `DiscoveryLease::release()` inside `on_stop` before exit.

## Discarded Alternatives (Negative Knowledge)

- **Sharing `nuo-cli`'s `nuo-view` crate (rejected)**: `nuo-view` is cell-grid TUI rendering; sharing it with GPU immediate-mode UI (`optics-ui`) would create leaky abstractions. Shared code lives in `nuo-protocol` and `nuo-client`.
- **250ms idle timer polling for Wire events (rejected)**: `optics_window::post_to_main_thread` already exists as a thread-safe wakeup primitive, giving 0% idle CPU and sub-millisecond responsiveness without polling or modifying `optics`.
- **Holding `server.lock` in embedded mode without publishing discovery (rejected)**: Blocks `nuo-cli` from both attaching to the desktop runtime and starting a standalone `nuo-server`, causing a self-inflicted CLI deadlock.
