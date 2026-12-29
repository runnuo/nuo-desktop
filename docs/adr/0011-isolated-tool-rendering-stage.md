---
id: ADR-0011
title: "Isolated tool rendering stage over Optics (ViewStage)"
status: accepted
date: 2026-12-29
scope: [nuo-desktop]
---

# 0011. Isolated tool rendering stage over Optics (`ViewStage`)

- Status: Accepted
- Date: 2026-12-29
- Builds on: [ADR-0001](0001-desktop-dual-mode-host-and-optics-architecture.md), [ADR-0006](0006-desktop-plugins.md), `nuo-lib` ADR-0021, ADR-0028, ADR-0030, ADR-0039

---

## Context and Problem Statement

Desktop renders untrusted pure-data `UiView` trees produced by external Tool Plugins inside a single native `optics-app` window loop. As tools emit richer outputs — large diffs, Markdown reports, embedded PNG images (`UiNode::Image`), and custom 2D vector scenes (`UiNode::Canvas`, ADR-0039) — the previous direct rendering model exhibited four structural weaknesses:

1. **Per-frame recomputation on the UI thread**: every expanded tool card re-ran `supported_view`, `parse_markdown_blocks`, `compute_line_diff`, and line-number formatting on every frame without memoization.
2. **Unrendered `UiNode::Image` payloads**: `view_renderer` displayed only a metadata pill, even though Desktop already had hardened PNG decoding and GPU texture uploading for computer-use captures.
3. **No custom graphics stage**: `UiNode::Canvas` had no rendering pipeline and needed strict protection against GPU stalls, driver TDR (`VK_ERROR_DEVICE_LOST`), and unbounded memory growth.
4. **No per-card fault isolation**: a single heavy or pathological view that exhausted `optics_ui`'s per-frame arena or exceeded frame budgets could degrade the entire workbench rather than isolating only the offending card.

## Architectural Decisions

Desktop owns a dedicated **`ViewStage`** subsystem (`src/ui/stage/`) that prepares, caches, schedules, budgets, and isolates every untrusted tool presentation before it touches `optics-ui` or the main GPU pass.

### 1. Precomputed `PreparedView` cache and `Frame::memo` subtree caching

- Validation (`supported_view`), Markdown block parsing, line-diff computation, and code line numbering execute **once per content hash** inside a bounded LRU cache (`PreparedViewCache`), never redundantly on every frame.
- Settled tool view subtrees are wrapped in **`optics_ui::Frame::memo(id, version, ...)`**, replaying retained draw commands with zero steady-state allocations when view content, theme, width bucket, and interactive view state are unchanged.

### 2. Dual-track Optics graphics stage for `UiNode::Canvas`

`UiNode::Canvas` vector operations are encoded through one shared safe translator using `optics_gfx::Encoder::with_budget` and routed across two isolated tracks based on workload complexity:

| Track | Condition | Preparation | Presentation | Isolation property |
| --- | --- | --- | --- | --- |
| **Fast Vector Track** | `ops <= 128` and `points <= 512` (no `save_layer`, tight encoder budget: `64 KiB` / `512` commands) | Encoded off the UI thread into an immutable `optics_gfx::DisplayList` | `Frame::viewport` with stable `revision`, automatic rect clipping, HiDPI vector precision, and localized regional damage | Guaranteed tiny draw count, zero `save_layer`, bounded encoder memory |
| **Isolated CPU Raster Track** | Heavy canvases (`ops > 128` or `points > 512`) | Encoded and software-rasterized off-thread via `optics_gfx::Canvas::new_cpu` into capped physical dimensions (`<= 1024 px` per edge, `<= 1,048,576 px`), under a strict wall-clock render budget (`100 ms`), producing premultiplied RGBA8 directly | Uploaded under per-frame upload caps into a VRAM-budgeted LRU texture pool (`<= 32 MiB`) and painted as one `optics_ui_image` quad (`O(1)` GPU cost) | Heavy untrusted geometry **never** executes on Desktop's main GPU render pass or `VkQueue` |

- **Canvas labels (`UiCanvasOp::Label`)** are rendered as clipped native `optics-ui` text overlays layered inside the stage `Frame::stack()`. This provides native HarfBuzz/CJK shaping, automatic `text_scale`, theme typography, screen-reader accessibility, and full `Ui::headless()` testability without introducing `optics-text` as a direct Desktop dependency.

### 3. Unified hardened `UiNode::Image` pipeline

- Embedded `UiNode::Image` base64 PNG payloads are decoded off-thread on the same bounded `ViewStage` background worker using strict header-first validation (`MAX_ENCODED = 2 MiB`, `MAX_EDGE = 4096`, `MAX_PIXELS = 4_194_304`, `image::Limits`, APNG rejection, alpha premultiplication).
- Decoded textures share the VRAM-budgeted LRU texture pool (`32 MiB` ceiling, at most `32` live textures) and upload at most a small bounded batch per frame so bursts never stutter the UI thread.
- Unsupported MIME types, stripped historical payloads, decode failures, and headless/no-GPU contexts fall back cleanly to the compact metadata pill without errors.

### 4. Bounded background worker with visibility-driven scheduling

- One dedicated low-overhead worker thread consumes a bounded work queue (`MAX_PENDING_JOBS = 64`), deduplicating in-flight keys and waking the window loop via `optics_app::Application::post(Application::request_frame)` only when new results arrive.
- Collapsed tool cards never enqueue decode or raster jobs.
- On `on_stop`, `ViewStage::stop()` releases all GPU textures before window teardown, matching `CaptureTextures` and `ListingImages`.

### 5. Per-scope circuit breaker and mid-frame Optics overflow attribution

- Every rendered scope tracks runtime health:
  - Off-thread decode/encode/raster failures or wall-clock budget overruns (`> 100 ms`).
  - Mid-frame `optics_ui_get_stats` delta across the scope's render call: if a scope raises any new `optics_ui_overflow` bit or consumes excessive per-frame arena bytes (`> 192 KiB`) or sustained UI-thread build time, Desktop attributes the fault directly to that scope.
- When a scope trips the breaker, **only that scope** degrades to a bounded `UI_VIEW_DEGRADED_BYTES` plain-text fallback accompanied by a compact diagnostic notice, an explicit **Retry** action (`UserAction::RetryUiScope`), and an explicit user-initiated **Report to AI** action (`UserAction::ReportUiRenderIssue`) that drafts the local render failure into the composer without silently spending model tokens. The same **Report to AI** affordance is offered when an individual `UiNode::Canvas` fails off-thread preparation (`CanvasStageState::Failed`). All other cards and the workbench shell remain unaffected.

## Alternatives Considered

- **Direct main-thread GPU rendering for all canvases**: rejected; dense overlapping polygons or polylines on the primary `VkQueue` can stall frame pacing or trigger GPU driver resets.
- **Per-canvas child OS processes with `dma-buf` sharing**: rejected for v1; `dma-buf` is Linux/Vulkan-only and still shares the physical GPU driver. Off-thread CPU rasterization via `optics_gfx::Canvas::new_cpu` works identically on Linux, Windows, macOS, and headless CI with zero GPU DoS exposure.
- **Direct `optics-text` dependency in Desktop for canvas labels**: rejected; Desktop's architecture check deliberately restricts Optics runtime dependencies to `optics-app`. Clipped native `optics-ui` label overlays inside `Frame::stack()` preserve full accessibility and headless testing with zero extra dependencies.

## Verification

`cargo test` exercises:
- Complete `UiView` validation bounds, `UiNode::Canvas` vector and CPU-raster dual-track rendering, and safe PNG decoding in `Ui::headless()`.
- Cache hit / memo reuse without recomputation and zero `optics_ui_overflow` / zero duplicate IDs across all conformance fixtures.
- Per-scope circuit breaker tripping (budget overrun / failure / simulated arena overflow), explicit **Report to AI** composer drafting, and explicit Retry recovery without affecting sibling cards.
