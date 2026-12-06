use serde_json::json;
use sorte_anim::clock::Mode;
use sorte_core::{Entry, ListDoc};
use sorte_pickers::kurbo::Point;
use sorte_pickers::peniko::Color;
use sorte_pickers::{Assets, FontSource, Frame, ListView, Picker, TextEngine, Viewport};
use sorte_stage::{GpuConfig, StageConfig, VelloStage, draw_debug_overlay, init_gpu};
use sorte_wheel::WheelPicker;

const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans[wght].ttf");
const NOTO_MONO: &[u8] = include_bytes!("../../../assets/fonts/NotoSansMono[wght].ttf");

#[test]
fn vello_stage_renders_sharp_blurred_and_resized_frames_without_validation_errors() {
    let gpu = match init_gpu(&GpuConfig { allow_cpu_adapter: true }) {
        Ok(ctx) => ctx,
        Err(err) => {
            eprintln!("skipping vello_stage_test (no wgpu adapter in environment: {err})");
            return;
        }
    };

    let mut stage =
        VelloStage::new(gpu.device.clone(), gpu.queue.clone(), StageConfig::default()).expect("VelloStage::new");

    let text = TextEngine::new([FontSource::Embedded(NOTO_SANS), FontSource::Embedded(NOTO_MONO)])
        .expect("load embedded test fonts");
    let mut assets = Assets { text };

    let mut doc = ListDoc::new("GPU stage smoke");
    for label in ["Pizza", "Sushi", "Pasta", "Ramen", "Tacos", "Curry"] {
        doc.entries.push(Entry::new(label));
    }
    let view = ListView::new(&doc);
    let vp_small = Viewport { width: 640, height: 480, scale: 1.0 };

    let mut wheel = WheelPicker::new();
    let settings = wheel.settings_schema().validate(&json!({}));
    wheel.prepare(&view, &settings, vp_small, &mut assets).expect("prepare wheel");

    let bg = Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF);

    // 1. Sharp idle frame
    let mut sharp = Frame::new(640, 480, 1.0, bg, 1.0 / 60.0);
    wheel.render_idle(&mut sharp, 0.25, 0.0);
    let out_sharp = stage.render_frame(&sharp).expect("render sharp frame");
    assert!(!out_sharp.blur_active);

    // 2. Motion-blurred spinning frame + debug overlay
    let mut blurred = Frame::new(640, 480, 1.0, bg, 1.0 / 60.0);
    wheel.render_idle(&mut blurred, 1.10, 0.0);
    blurred.request_motion_blur(Point::new(320.0, 240.0), 210.0, 40.0);
    draw_debug_overlay(
        &mut blurred,
        &mut assets.text,
        &sorte_stage::DebugStats {
            backend: "vello-gpu",
            period_ms: 16.67,
            clock_mode: Mode::Locked,
            dropped_frames: 0,
            blur_active: true,
            audio_synced: false,
            audio_latency_ms: 0.0,
            audio_xruns: 0,
            audio_late_ticks: 0,
            audio_limit_errors: 0,
            audio_preroll_ms: 60.0,
        },
    );
    let out_blur = stage.render_frame(&blurred).expect("render blurred frame");
    assert!(out_blur.blur_active);

    // 3. Resize to 800x600 and render twice (checks alternating tex_b slots and retirement)
    let vp_large = Viewport { width: 800, height: 600, scale: 1.0 };
    wheel.prepare(&view, &settings, vp_large, &mut assets).expect("reprepare resized wheel");
    for step in 0..4 {
        let mut f = Frame::new(800, 600, 1.0, bg, 1.0 / 60.0);
        wheel.render_idle(&mut f, 0.2 * f64::from(step), 0.0);
        let out = stage.render_frame(&f).expect("render resized frame");
        assert!(!out.blur_active);
    }

    gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).expect("device poll");
}

#[test]
fn gpu_context_dropped_from_later_thread_local_does_not_panic_on_exit() {
    use std::cell::RefCell;

    std::thread::spawn(|| {
        let gpu = match init_gpu(&GpuConfig { allow_cpu_adapter: true }) {
            Ok(ctx) => ctx,
            Err(err) => {
                eprintln!("skipping TLS teardown test (no wgpu adapter in environment: {err})");
                return;
            }
        };

        let mut stage =
            VelloStage::new(gpu.device.clone(), gpu.queue.clone(), StageConfig::default()).expect("VelloStage::new");
        let frame = Frame::new(128, 128, 1.0, Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF), 1.0 / 60.0);
        let _out = stage.render_frame(&frame).expect("render_frame");

        // Reproduces Slint `GLOBAL_CONTEXT`: a thread-local initialized *after* `init_gpu`
        // that holds the `wgpu::Device` / `GpuContext` / `VelloStage` until thread exit.
        thread_local! {
            static LATER_CONTEXT: RefCell<Option<(sorte_stage::GpuContext, VelloStage)>> =
                const { RefCell::new(None) };
        }
        LATER_CONTEXT.with(|slot| {
            *slot.borrow_mut() = Some((gpu, stage));
        });
    })
    .join()
    .expect("spawned thread exited without TLS drop panic");
}
