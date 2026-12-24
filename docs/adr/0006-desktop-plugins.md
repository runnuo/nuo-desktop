---
id: ADR-0006
title: "Desktop presentation plugins"
status: accepted
date: 2026-12-24
scope: [nuo-desktop]
---

# 0006. Desktop presentation plugins

## Decision

Desktop owns a small, typed registry for local presentation choices. Each manifest selects native implementations by semantic node or intent. The registry is read once after sandbox selection and lives in `AppState`, separate from the list of server plugins. Session changes, server reloads and backend reconnects leave the registry intact. The registry never enters a thread, a Wire message or `desktop.json`.

The same `ViewContext` supplies selections and per-session widget state to live and restored messages, across all backends. Desktop validates view limits and schema version before dispatch. An unknown child, unsupported version or excessive view falls back to a single bounded plain-text projection. Only the failure flag accompanies this fallback. The original summary and expansion hint are discarded before the card is built. A manual card toggle wins over automatic disclosure. Failed and denied calls open by default. For successful calls a completed view replaces the earlier expansion hint from the descriptor. Removing a manifest restores the built-in behavior on next startup. A client without the manifest can still inspect the same history.

## Alternatives and trade-offs

- A renderer for every tool name would require client changes for each new producer. The built-in Diff renderer works for every source of `UiNode::Diff`. This also covers nested nodes in a composite view.
- Server-selected widget code or a dynamic Rust ABI would tie plugin execution to the UI toolkit and grant new local privileges. Version 1 supports only the explicit choices in the [manifest contract](../../README.md#desktop-plugins). A new native renderer requires a Desktop release.
- Re-reading manifests per frame would permit changes mid-interaction and add file I/O to the UI loop. Loading at startup keeps input behavior stable. Diagnostics and active IDs appear together under Settings → Plugins. The server management dialog and all install, approval and reload requests there remain scoped to the connected backend.

## Verification

`cargo test --locked` covers scoped discovery, permission and size limits, invalid packages, deterministic conflicts, nested tabs, list intents, split and narrow diffs, fallback and replay paths. The headless tests compare accessibility nodes and measured positions for the same view with different plugins.
