---
id: ADR-0012
title: "Marketplace identities and installation review"
status: accepted
date: 2026-12-29
scope: [nuo-desktop]
---

# 0012. Marketplace identities and installation review

## Context

A hard-coded shortcut used to give some agents a second ID and description
in the catalog. Search could return two rows for one installable package.
A Desktop-only catalog also made the CLI and the GUI responsible for
independent implementations of verification and dependency selection.

## Decision

Use the package model in [shared ADR-0041](https://github.com/runnuo/nuo-lib/blob/v0.0.3/docs/adr/0041-marketplace-package-ownership.md).
Show one result per catalog entry using its actual runtime ID. Categories
filter those entries. Resolve a single agent with its declared tool packages.
A named collection is a bundle with a manifest and an explicit receipt.
Desktop presentation adapters remain a separate local binding mechanism
under [ADR-0006](0006-desktop-plugins.md).

Desktop owns browsing, selection and confirmation. The shared host client
verifies the index, resolves requirements, stages [private copies](0009-plugin-staging.md)
and binds review to the observed inventory. Only the server may select the
final paths and admit changes via owner IPC. Over WebSocket the catalog
remains readable and installation is unavailable. Credentials, schedules
and grants require their own decisions.

## Consequences

The review shows individual package permissions, digests and files. Skills
also expose their instructions and destination. A concurrent change requires
fresh review. Successfully admitted dependencies survive a later failure.
The bundle receipt is written last. Forgetting it preserves every member.

Signed revision floors survive client upgrades. Until a compatible index is
signed, a fresh profile can use a separately pinned offline catalog. An
existing profile with a signed floor must wait for a compatible signed index.
[Release checks](../dev/guides/catalog.md#check-the-public-release) exercise
installation, restart and the absence of automatically created accounts.
