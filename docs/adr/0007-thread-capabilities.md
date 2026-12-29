---
id: ADR-0007
title: "Skills and MCP in the active thread"
status: draft
date: 2026-12-29
scope: [nuo-desktop]
---

# 0007. Skills and MCP in the active thread

Proposed on 2026-12-29. Implemented locally, pending maintainer review.

## Context

The composer exposes a short list of eligible mentions. The initial MCP
dialog showed names and status but discarded the tool descriptions and
enablement flags that arrived in the same response. Neither view gave a
reader enough space to inspect instructions or tool requirements.

## Decision

Provide one searchable dialog with Skills and MCP servers tabs. Enter from
the composer, the command palette or a local slash command. List and detail
views share a single snapshot. Keep the selected name stable through refresh,
drop selections that disappeared and preserve the draft. Inserting a mention
appends to the draft without sending. Refuse a lossy name or an insertion
that would truncate the draft.

Keep this state in the live session. Desktop uses its accepted Wire route
and thread ID and ignores responses after the panel closes. A private
preview also requires the current selection and a matching request ID.
Display instructions as plain text. Drop the body when navigating away,
refreshing or switching threads. The server owns discovery, authorization,
source reads, connector processes and the effective tool list.

Local plugins and native Socket clients can request changes when idle.
WebSocket clients, including fallback connections, can browse and insert
mentions. Desktop blocks preview and management on those connections.
Standalone has no server registry. The Wire contract retains existing
MCP support for other clients. Only the new skill controls require the
local owner transport at the server boundary.

## Alternatives and trade-offs

A larger completion popup would still hide blocked skills and provide no
place for MCP tool details. A global extension browser would conflate
installed packages with the selected agent's actual permissions. Separate
tabs in one thread dialog preserve the distinction and need one read.
Explicit refresh avoids polling and background connections. The view can
age while open, so mutations wait for the authoritative post-change view.
A search or refresh never changes trust. Review a quarantined asset through
the existing trust manager.

## Verification

Headless tests cover search, status, actions, privacy, narrow layouts and
large text. Reducer tests cover stale replies, duplicate operations and
draft preservation. The live Wire check exercises the same typed messages
over a disposable local server and an authenticated WebSocket.
