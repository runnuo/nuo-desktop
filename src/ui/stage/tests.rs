//! Comprehensive tests for `ViewStage`: hardened PNG decoding, dual-track
//! Optics Canvas rendering (Fast Vector `Frame::viewport` vs Isolated CPU
//! `Canvas::new_cpu`), precomputed caching + `Frame::memo`, and per-scope
//! circuit breaker fault isolation + retry recovery ([ADR-0011]).

use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use nuo_ui_view::{
    PatchOp, UiCanvas, UiCanvasOp, UiColor, UiNode, UiPoint, UiStroke, UiSurfaceRole, UiTone,
    UiView,
};
use optics_app::ui::{Input, MouseButton, Overflow, Ui};

use super::canvas::{
    CPU_RASTER_TIME_BUDGET, CanvasPalette, CanvasTrack, VECTOR_TRACK_MAX_OPS, classify_canvas,
    encode_display_list, rasterize_cpu,
};
use super::image::{IMAGE_MAX_EDGE, decode_png_base64, png_dimensions};
use super::telemetry::{
    CONSECUTIVE_SLOW_FRAMES_TO_TRIP, FrameTelemetry, PER_SCOPE_ARENA_BUDGET, PER_SCOPE_BUILD_BUDGET,
};
use super::{CanvasStageState, ViewStage};
use crate::platform::plugins::DesktopPlugins;
use crate::state::UserAction;
use crate::state::session_view::UiViewState;
use crate::ui::theme::Palette;
use crate::ui::view_renderer::{self, ViewContext};

fn sample_png_bytes(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        raw.extend_from_slice(&rgba);
    }
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(&raw, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn dark_palette() -> CanvasPalette {
    CanvasPalette::from_palette(&Palette::for_mode(
        crate::state::settings::ThemeMode::Dark,
        true,
        crate::state::settings::AccentChoice::default(),
    ))
}

#[test]
fn png_decoder_prevalidates_headers_rejects_apng_and_premultiplies_alpha() {
    let mut png = sample_png_bytes(2, 2, [200, 100, 50, 128]);
    let encoded = STANDARD.encode(&png);
    assert_eq!(png_dimensions(&encoded), Some((2, 2)));
    let surface = decode_png_base64(&encoded).expect("valid static PNG decodes");
    assert_eq!((surface.width, surface.height), (2, 2));
    assert_eq!(&surface.pixels[..4], &[100, 50, 25, 128]);

    // Reject oversized IHDR dimensions before decoding pixels.
    let mut bad_dims = png.clone();
    let too_wide = IMAGE_MAX_EDGE + 1;
    bad_dims[16..20].copy_from_slice(&too_wide.to_be_bytes());
    assert_eq!(png_dimensions(&STANDARD.encode(&bad_dims)), None);
    assert!(decode_png_base64(&STANDARD.encode(&bad_dims)).is_err());

    // Reject animated PNG (acTL chunk right after IHDR).
    png.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x01\0\0\0\0\xb4\x2d\xe9\xa0");
    assert!(decode_png_base64(&STANDARD.encode(&png)).is_err());

    // Reject non-PNG bytes.
    assert!(decode_png_base64(&STANDARD.encode(b"not a png at all")).is_err());
}

#[test]
fn canvas_dual_track_routes_light_to_vector_viewport_and_heavy_to_cpu_raster() {
    let palette = dark_palette();
    let light_ops = vec![
        UiCanvasOp::rrect(
            0.0,
            0.0,
            240.0,
            120.0,
            8.0,
            Some(UiColor::surface(UiSurfaceRole::Panel)),
            None,
        ),
        UiCanvasOp::circle(60.0, 60.0, 24.0, Some(UiColor::tone(UiTone::Accent)), None),
        UiCanvasOp::line(
            10.0,
            100.0,
            230.0,
            100.0,
            UiStroke::new(UiColor::tone(UiTone::Success), 2.0),
        ),
        UiCanvasOp::label(16.0, 12.0, "Throughput", UiColor::default()),
    ];
    assert_eq!(classify_canvas(&light_ops), CanvasTrack::Vector);

    // Vector track encodes directly into a bounded immutable DisplayList.
    let dl = encode_display_list(240, 120, &light_ops, palette, 240.0, 120.0, false)
        .expect("light vector canvas encodes");
    assert!(dl.command_count() > 0);
    assert_eq!(dl.input_mask(), 0);

    // Heavy workload (> VECTOR_TRACK_MAX_OPS) routes to isolated off-thread CPU rasterization.
    let heavy_ops: Vec<UiCanvasOp> = (0..=(VECTOR_TRACK_MAX_OPS + 20))
        .map(|i| {
            let x = (i % 20) as f32 * 10.0 + 4.0;
            let y = (i / 20) as f32 * 10.0 + 4.0;
            UiCanvasOp::rect(x, y, 8.0, 8.0, Some(UiColor::rgb(90, 180, 240)), None)
        })
        .collect();
    assert_eq!(classify_canvas(&heavy_ops), CanvasTrack::CpuRaster);

    let raster = rasterize_cpu(
        240,
        120,
        &heavy_ops,
        palette,
        240,
        120,
        CPU_RASTER_TIME_BUDGET,
    )
    .expect("heavy canvas rasterizes on CPU");
    assert_eq!((raster.width, raster.height), (240, 120));
    assert_eq!(raster.pixels.len(), 240 * 120 * 4);
    assert!(
        raster.pixels.iter().any(|&b| b != 0),
        "CPU rasterized canvas must produce visible non-zero pixels"
    );

    // Zero time budget simulates an over-budget hostile render and fails cleanly.
    assert!(
        rasterize_cpu(240, 120, &heavy_ops, palette, 240, 120, Duration::ZERO).is_err(),
        "exceeding CPU raster budget must report an error for breaker isolation"
    );
}

#[test]
fn headless_canvas_stage_renders_both_tracks_and_exposes_accessible_labels() {
    let mut ui = Ui::headless().unwrap();
    let stage = ViewStage::default();
    let state = UiViewState::default();
    let plugins = DesktopPlugins::default();
    let input = Input::new((700.0, 900.0), 1.0 / 60.0);

    let mut light = UiCanvas::new(320, 140)
        .with_title("Vector Chart")
        .with_description("Latency trend");
    light
        .push(UiCanvasOp::rrect(
            0.0,
            0.0,
            320.0,
            140.0,
            6.0,
            Some(UiColor::surface(UiSurfaceRole::Panel)),
            None,
        ))
        .push(UiCanvasOp::polyline(
            vec![
                UiPoint::new(16.0, 110.0),
                UiPoint::new(160.0, 60.0),
                UiPoint::new(304.0, 32.0),
            ],
            UiStroke::new(UiColor::tone(UiTone::Accent), 2.0),
        ))
        .push(UiCanvasOp::label(
            16.0,
            12.0,
            "P99 32ms",
            UiColor::default(),
        ));

    let heavy_ops: Vec<UiCanvasOp> = (0..(VECTOR_TRACK_MAX_OPS + 16))
        .map(|i| {
            UiCanvasOp::rect(
                (i % 16) as f32 * 16.0,
                (i / 16) as f32 * 10.0,
                14.0,
                8.0,
                Some(UiColor::tone(UiTone::Success)),
                None,
            )
        })
        .chain(std::iter::once(UiCanvasOp::label(
            8.0,
            8.0,
            "Heatmap Ready",
            UiColor::default(),
        )))
        .collect();
    let heavy = UiCanvas::new(280, 120)
        .with_title("Heavy Heatmap")
        .with_ops(heavy_ops);

    let view = UiView::new(
        UiNode::column(
            "root",
            vec![
                UiNode::canvas("light", light),
                UiNode::canvas("heavy", heavy),
            ],
        ),
        "charts fallback",
    );

    // Frame 1: enqueues background jobs.
    let mut actions = Vec::new();
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "charts",
            &view,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    stage.flush_for_test();

    // Frame 2: both vector DisplayList and CPU-rasterized surface are ready.
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "charts",
            &view,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    assert!(actions.is_empty());
    assert!(ui.stats().overflow.is_empty());
    assert_eq!(ui.stats().duplicate_count, 0);
    assert!(
        stage.vram_bytes() > 0,
        "heavy canvas raster must be tracked in stage budget"
    );

    let names: Vec<String> = ui
        .snapshot()
        .unwrap()
        .accessibility_nodes()
        .into_iter()
        .filter_map(|n| n.name)
        .collect();
    for expected in ["Vector Chart", "P99 32ms", "Heavy Heatmap", "Heatmap Ready"] {
        assert!(
            names.iter().any(|n| n == expected),
            "expected accessible canvas label `{expected}` in {names:?}"
        );
    }
}

#[test]
fn prepared_cache_and_memo_eliminate_redundant_work_on_steady_frames() {
    let mut ui = Ui::headless().unwrap();
    let stage = ViewStage::default();
    let state = UiViewState::default();
    let plugins = DesktopPlugins::default();
    let input = Input::new((700.0, 900.0), 1.0 / 60.0);

    let view = UiView::new(
        UiNode::column(
            "root",
            vec![
                UiNode::markdown("md", "# Heading\n\nParagraph with **bold** and `code`."),
                UiNode::Diff {
                    id: "diff".into(),
                    path: "src/lib.rs".into(),
                    op: PatchOp::Edit,
                    old: "alpha\nbeta\ngamma\n".into(),
                    new: "alpha\nBETA\ngamma\ndelta\n".into(),
                    start_line: 1,
                    warnings: vec![],
                },
                UiNode::code("code", Some("rust".into()), "fn a() {}\nfn b() {}", Some(1)),
            ],
        ),
        "fallback",
    );

    let mut actions = Vec::new();
    // Frame 1 populates PreparedCache and Optics Frame::memo.
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "steady",
            &view,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    let (_, misses_after_first) = stage.cache_stats();
    assert!(
        misses_after_first >= 4,
        "first frame computes validation, md, diff, code"
    );

    // Frame 2 (steady state, cursor outside card): memo replays with zero new cache misses.
    let mut idle_input = Input::new((700.0, 900.0), 1.0 / 60.0);
    idle_input.set_cursor(699.0, 899.0);
    ui.frame(&idle_input, |f| {
        view_renderer::render(
            f,
            "steady",
            &view,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    let (hits_after_second, misses_after_second) = stage.cache_stats();
    assert_eq!(
        misses_after_second, misses_after_first,
        "steady frame must not recompute validation, markdown, diff, or code"
    );
    assert!(hits_after_second >= 1);
    assert!(ui.stats().overflow.is_empty());
}

#[test]
fn per_scope_circuit_breaker_isolates_faults_and_recovers_on_retry() {
    let stage = ViewStage::default();

    // 1. Overflow introduced during scope A trips only scope A.
    let before = FrameTelemetry {
        arena_used: 1024,
        overflow: Overflow::NONE,
    };
    let after_overflow = FrameTelemetry {
        arena_used: 2048,
        overflow: Overflow::ARENA,
    };
    assert!(stage.record_scope_metrics(
        "scope-a",
        before,
        after_overflow,
        Duration::from_millis(1)
    ));
    assert!(stage.tripped_reason("scope-a").is_some());
    assert!(stage.tripped_reason("scope-b").is_none());

    // 2. Arena budget overrun trips scope B.
    let after_big_arena = FrameTelemetry {
        arena_used: 1024 + PER_SCOPE_ARENA_BUDGET + 1,
        overflow: Overflow::NONE,
    };
    assert!(stage.record_scope_metrics(
        "scope-b",
        before,
        after_big_arena,
        Duration::from_millis(1)
    ));
    assert!(stage.tripped_reason("scope-b").is_some());

    // 3. Consecutive slow UI builds trip scope C on the Nth strike.
    let after_ok = FrameTelemetry {
        arena_used: 2048,
        overflow: Overflow::NONE,
    };
    for _ in 0..(CONSECUTIVE_SLOW_FRAMES_TO_TRIP - 1) {
        assert!(!stage.record_scope_metrics(
            "scope-c",
            before,
            after_ok,
            PER_SCOPE_BUILD_BUDGET + Duration::from_millis(5)
        ));
    }
    assert!(stage.record_scope_metrics(
        "scope-c",
        before,
        after_ok,
        PER_SCOPE_BUILD_BUDGET + Duration::from_millis(5)
    ));
    assert!(stage.tripped_reason("scope-c").is_some());

    // 4. Tripped scope renders degraded fallback + Retry button while sibling renders normally.
    let mut ui = Ui::headless().unwrap();
    let state = UiViewState::default();
    let plugins = DesktopPlugins::default();
    let view_a = UiView::new(UiNode::text("a", "Heavy payload A"), "Safe fallback A");
    let view_b = UiView::new(UiNode::text("b", "Healthy sibling"), "Fallback B");

    let input = Input::new((700.0, 600.0), 1.0 / 60.0);
    let mut actions = Vec::new();
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "scope-a",
            &view_a,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
        view_renderer::render(
            f,
            "healthy-sibling",
            &view_b,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    let snap = ui.snapshot().unwrap();
    let nodes = snap.accessibility_nodes();
    let names: Vec<&str> = nodes.iter().filter_map(|n| n.name.as_deref()).collect();
    assert!(names.contains(&"Safe fallback A"), "{names:?}");
    assert!(!names.contains(&"Heavy payload A"), "{names:?}");
    assert!(names.contains(&"Healthy sibling"), "{names:?}");
    assert!(names.contains(&"Report to AI"), "{names:?}");
    assert!(names.contains(&"Retry"), "{names:?}");

    // Clicking "Report to AI" emits UserAction::ReportUiRenderIssue and drafts feedback in composer.
    let report_rect = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some("Report to AI"))
        .unwrap()
        .bounds;
    ui.activate(&snap).unwrap();
    for down in [true, false] {
        let mut click = Input::new((700.0, 600.0), 1.0 / 60.0);
        click
            .set_cursor(
                report_rect.x + report_rect.w * 0.5,
                report_rect.y + report_rect.h * 0.5,
            )
            .set_mouse_down(MouseButton::Left, down)
            .set_mouse_pressed(MouseButton::Left, down)
            .set_mouse_released(MouseButton::Left, !down);
        ui.frame(&click, |f| {
            view_renderer::render(
                f,
                "scope-a",
                &view_a,
                ViewContext {
                    text_scale: 1.0,
                    state: &state,
                    plugins: &plugins,
                    stage: &stage,
                },
                640.0,
                &mut actions,
            );
        });
        let s = ui.snapshot().unwrap();
        ui.activate(&s).unwrap();
    }
    assert_eq!(
        actions,
        vec![UserAction::ReportUiRenderIssue {
            scope: "scope-a".into(),
            reason: "UI frame overflow (Overflow(1))".into(),
        }]
    );
    let mut app = crate::state::AppState::new(&crate::state::StartupMode::Local, None, Vec::new());
    let _ = crate::state::reducer::apply_action(&mut app, actions.remove(0));
    assert!(app.composer_buf.as_str().contains("UI frame overflow"));
    assert!(app.focus_draft);

    // Re-snapshot and click Retry to verify UserAction::RetryUiScope("scope-a").
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "scope-a",
            &view_a,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    let snap = ui.snapshot().unwrap();
    let nodes = snap.accessibility_nodes();
    let retry_rect = nodes
        .iter()
        .find(|n| n.name.as_deref() == Some("Retry"))
        .unwrap()
        .bounds;
    ui.activate(&snap).unwrap();
    for down in [true, false] {
        let mut click = Input::new((700.0, 600.0), 1.0 / 60.0);
        click
            .set_cursor(
                retry_rect.x + retry_rect.w * 0.5,
                retry_rect.y + retry_rect.h * 0.5,
            )
            .set_mouse_down(MouseButton::Left, down)
            .set_mouse_pressed(MouseButton::Left, down)
            .set_mouse_released(MouseButton::Left, !down);
        ui.frame(&click, |f| {
            view_renderer::render(
                f,
                "scope-a",
                &view_a,
                ViewContext {
                    text_scale: 1.0,
                    state: &state,
                    plugins: &plugins,
                    stage: &stage,
                },
                640.0,
                &mut actions,
            );
        });
        let s = ui.snapshot().unwrap();
        ui.activate(&s).unwrap();
    }
    assert_eq!(actions, vec![UserAction::RetryUiScope("scope-a".into())]);

    // Applying retry restores normal rendering for scope-a.
    stage.retry_scope("scope-a");
    assert!(stage.tripped_reason("scope-a").is_none());
    actions.clear();
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "scope-a",
            &view_a,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            640.0,
            &mut actions,
        );
    });
    let restored: Vec<String> = ui
        .snapshot()
        .unwrap()
        .accessibility_nodes()
        .into_iter()
        .filter_map(|n| n.name)
        .collect();
    assert!(
        restored.iter().any(|n| n == "Heavy payload A"),
        "{restored:?}"
    );
}

#[test]
fn embedded_image_decodes_off_thread_and_respects_stage_state() {
    let stage = ViewStage::default();
    let png_b64 = STANDARD.encode(sample_png_bytes(4, 4, [60, 120, 240, 255]));
    let view = UiView::new(
        UiNode::Image {
            id: "img".into(),
            mime: "image/png".into(),
            alt: Some("Diagnostic plot".into()),
            bytes_len: Some(64),
            data: Some(png_b64.clone()),
        },
        "plot fallback",
    );
    let mut ui = Ui::headless().unwrap();
    let state = UiViewState::default();
    let plugins = DesktopPlugins::default();
    let input = Input::new((640.0, 480.0), 1.0 / 60.0);
    let mut actions = Vec::new();
    ui.frame(&input, |f| {
        view_renderer::render(
            f,
            "img-scope",
            &view,
            ViewContext {
                text_scale: 1.0,
                state: &state,
                plugins: &plugins,
                stage: &stage,
            },
            600.0,
            &mut actions,
        );
    });
    stage.flush_for_test();
    assert!(
        stage.has_texture_entry(super::cache::hash_str(&png_b64)),
        "valid PNG payload must decode and enter stage cache"
    );
    assert_eq!(stage.vram_bytes(), 4 * 4 * 4);

    // Prepare canvas helper reports Vector for light canvas after flush.
    let palette = dark_palette();
    let light_ops = vec![UiCanvasOp::circle(
        10.0,
        10.0,
        5.0,
        Some(UiColor::tone(UiTone::Accent)),
        None,
    )];
    let _ = stage.prepare_canvas("v", 40, 40, &light_ops, palette, 40.0, 40.0, 1.0);
    stage.flush_for_test();
    assert!(matches!(
        stage.prepare_canvas("v", 40, 40, &light_ops, palette, 40.0, 40.0, 1.0),
        CanvasStageState::Vector { .. }
    ));
}
