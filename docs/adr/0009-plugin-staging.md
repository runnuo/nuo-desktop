---
id: ADR-0009
title: "Storage for plugin installation and native tool execution"
status: draft
date: 2026-12-29
scope: [nuo-desktop, nuo-server]
---

# 0009. Storage for plugin installation and native tool execution

## Context

Desktop prepares every changed package in a scenario before submitting the
first installation. The Software Developer scenario in catalog revision 3
needs about 41 MiB for this step. A thread also needs private executable
copies of the installed tools. When the system temporary volume fills up,
the first failure can occur during review or later during tool startup.
The managed server starts with a clean environment, so a Desktop-only
change to TMPDIR cannot address both failures.

## Decision

Each process allocates fresh, owner-private directories in its resolved
application cache. The cache root must be a real directory. Ancestors can
include the managed server's short socket alias. Resolve that alias before
checking containment of canonical executable paths.

| Owner | Data | Lifetime |
| --- | --- | --- |
| Desktop catalog | Verified files for a reviewed operation | Until the package is handed off and the operation releases it, including error paths |
| Server plugin host | A verified copy of an admitted native tool | Until the last owner of the executable releases it |

Keep the signed registry state, installed packages and trust database in
their existing locations. Never load an earlier temporary copy by name.
Preserve the digest and admission checks on both sides. Keep publication
staging beside its destination so the final rename stays on one filesystem.

Desktop reports the package ID, cache directory and filesystem error. Add a
recovery hint for exhausted storage, quota, permissions or a read-only
volume. Server logs identify the tool, cache and reason for a failed copy.

## Consequences

The cache must accommodate the whole pending batch on Desktop and all live
tool copies on the server. Native execution also requires an executable
filesystem. Do not clear the server cache while tools are running. An
abnormal process exit may leave unused directories. Normal release removes
each private directory. The short Unix socket alias for long profiles can
still use a small temporary directory.

Changing a global temporary directory affects unrelated work. Falling back
to another volume hides configuration problems. Installing each dependency
as soon as it downloads risks partial installation on a later verification
failure. Retain batch verification and use the actual write result instead
of a free-space estimate that can become stale.
