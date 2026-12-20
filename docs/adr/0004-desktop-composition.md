---
id: ADR-0004
title: "Embedded authority and remote sessions"
status: accepted
date: 2026-12-20
scope: [nuo-desktop]
---

# 0004. Embedded authority and remote sessions

Compose Agent and Provider locally without linking daemon runtime or persistence. Embedded chat explicitly restricts tools to the safe, targetless built-in todo operation. Remote sessions use Wire and cannot expand the server’s authority.

Exercise IPC, switching connections and authenticated WebSocket in the Desktop test suite against an isolated daemon. The terminal client is unnecessary. This updates the execution and connection model in ADR-0001.

Run `python3 scripts/check_architecture.py` from this workspace to check its dependencies.
