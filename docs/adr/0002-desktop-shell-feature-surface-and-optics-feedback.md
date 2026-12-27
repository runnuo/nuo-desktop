---
id: ADR-0002
title: "Desktop shell feature surface, pre-fold event seam, and optics feedback"
status: accepted
date: 2026-12-19
scope: [nuo-desktop, optics]
superseded_by: null
negative_knowledge: true
---

# 0002. Desktop shell feature surface, pre-fold event seam, and optics feedback

- Status: Accepted
- Date: 2026-12-19
- Amends: [ADR-0001](0001-desktop-dual-mode-host-and-optics-architecture.md)

---

## Context and Problem Statement

ADR-0001 established the pure state machine, Wire-only boundary, and zero-polling
Tokio bridge, but the workbench only exposed a single header, one static
transcript pane, and inline panels. OpenCode Desktop's core workbench model
provides tabs, a project/session sidebar, an inspector, a command palette,
settings, a searchable model picker, todos, a follow-up queue, and toasts. The
desktop also needed global shortcuts to win against focused text fields and
persisted accessibility/layout preferences without reaching around `optics`.

## Architectural Decisions

1. **Monolithic local mode is the default (`Local` / `--embedded`)**:
   `LocalOrchestrator` runs `nuo-agent` + `nuo-model-wire` + `nuo-authorization`
   directly in-process over `DesktopThreadStore` (`$XDG_DATA_HOME/nuo-desktop/threads/`),
   with zero `nuo-runtime` / `nuo-persistence` dependency; `--daemon` and
   `--connect` remain desktop-owned Wire connections. This amends ADR-0001's
   `Auto`/`EmbeddedRuntime` description to match the shipped implementation.
2. **Shell state is pure and split from rendering**:
   `state::settings` holds `ThemeMode`, accent, layout, and tab selectors;
   `state::mod` holds `TabBarState`, palette/find state, settings, local
   follow-up queue, and persisted config snapshots; `reducer` folds every
   `UiEvent` / `UserAction` without IO. Views under `ui/` use the builders in
   `optics_app::ui` and native dialogs from `optics_app::window`.
3. **Pre-fold global shortcuts via `AppBuilder::on_event`**:
   `platform::shortcuts` classifies key edges from the optics event seam and
   drops claimed chords before the UI fold. The main loop drains the queued
   commands into ordinary reducer actions before building the frame.
4. **Optics feedback (responsibility-based)**:
   - `optics-app`: added windowed `AppBuilder::on_event` symmetric with the
     headless builder and the C `optics_app_opts.on_event` seam (ADR-0107).
   - `optics-window`: added safe read-only event accessors
     (`event::key_press`, `is_close`, `resize`) so Rust hosts avoid `unsafe`
     against the event union.
   - `optics-ui`: added `Frame::set_text_scale`, `Frame::set_reduced_motion`,
     and `Frame::set_caret_blink` so an `optics-app` build loop can apply
     persisted host accessibility preferences per frame.
   - `optics-ui`: added reusable modal `patterns::dialog` (`Dialog`,
     `DialogChrome`, `DialogSize` presets) built from the existing banded
     `place` primitives, replacing duplicated scrim/centered-surface shell code
     in the desktop overlays.
   - Markdown parsing/rendering, app-specific vector icons, command tables, and
     persistence remain in `nuo-desktop`; they are not generic UI-layer
     responsibilities (optics ADR-0174).

## Discarded Alternatives (Negative Knowledge)

- **Polling `optics_window` input or filtering shortcuts inside the build
  callback (rejected)**: by build time a focused text field has already consumed
  the key and modifiers are global per frame; the pre-fold `on_event` seam is
  the single ownership-correct place to claim a global chord.
- **Rendering Markdown or icons in `optics-ui` (rejected)**: document syntax
  parsers and brand/icon packs belong to the application layer; optics owns
  layout, primitives, and generic patterns (`Palette`, `TabStrip`, `ToastQueue`,
  `split_handle`).
- **Persisting layout only on window close (rejected)**: reducer-emitted
  `BackendCmd::SaveConfig` persists immediately on setting/layout changes, and
  `on_stop` writes the final snapshot as a backstop.
