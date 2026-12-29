---
id: ADR-0010
title: "Command history and live execution mode"
status: draft
date: 2026-12-29
scope: [nuo-desktop]
---

# 0010. Command history and live execution mode

## Context

The server keeps a dialogue and a separate command ledger. Rendering the
ledger at the bottom moved every receipt past each new message. A historical
approval acknowledgement can also describe a mode that has since changed.

## Decision

SessionView projects one ordered timeline. A received command records the
number of settled dialogue rows at that moment. Later messages append after
the receipt. A rejected optimistic prompt releases its slot. In-progress
output stays separate until it becomes a settled assistant message.

On a snapshot, replace the projection. Stable-sort the ledger by invocation
time and merge it once while projecting visible messages. Use sent_at_ms
when present and otherwise convert timestamp seconds to milliseconds.
As in the CLI, place a receipt before the first eligible message whose
time equals or exceeds its time. Keep the ledger order for matching times.
Skip hidden context, empty messages and tool results as placement points.
Attach tool output to its originating card. Append unmatched receipts once
at the end of the restored history, before subsequent live messages.

Keep message indices independent of command rows. Search, reasoning,
tool disclosure, provider context and dialogue export retain their existing
semantics. Rebuilding a snapshot discards transient readings absent from the
server ledger and resets local disclosure state.

## Execution mode

The composer reflects the current harness snapshot and mode events.
Expanding a receipt shows the historical server response. Opening the
mode indicator explains the active policy without changing it. Neither
the command spelling nor its response text establishes permission state.

## Consequences

Live ordering needs no client clock comparison. Old snapshots with missing
or second-resolution timestamps cannot recover exact ordering within every
turn. A durable cross-stream sequence would require a protocol and storage
change. The current merge uses the same timestamp convention as the CLI
and requires no changes to stored threads or the wire format.
