use serde_json::json;
use sorte_anim::clock::Mode;
use sorte_core::{Entry, ListDoc};
use sorte_pickers::{Assets, FontSource, Frame, ListView, Picker, TextEngine, Viewport, peniko::Color};
use sorte_stage::{CpuStage, DebugStats, draw_debug_overlay};
use sorte_wheel::WheelPicker;

const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans[wght].ttf");
const NOTO_MONO: &[u8] = include_bytes!("../../../assets/fonts/NotoSansMono[wght].ttf");

#[test]
fn cpu_stage_renders_wheel_and_debug_overlay_without_skipped_glyphs() {
    let text = TextEngine::new([FontSource::Embedded(NOTO_SANS), FontSource::Embedded(NOTO_MONO)])
        .expect("load embedded test fonts");
    let mut assets = Assets { text };

    let mut doc = ListDoc::new("Stage smoke");
    for label in ["Pizza", "Sushi", "Pasta", "Ramen", "Tacos", "Curry"] {
        doc.entries.push(Entry::new(label));
    }
    let view = ListView::new(&doc);
    let viewport = Viewport { width: 640, height: 480, scale: 1.0 };

    let mut wheel = WheelPicker::new();
    let settings = wheel.settings_schema().validate(&json!({}));
    wheel.prepare(&view, &settings, viewport, &mut assets).expect("prepare wheel");

    let bg = Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF);
    let mut frame = Frame::new(640, 480, 1.0, bg, 1.0 / 60.0);
    wheel.render_idle(&mut frame, 0.35, 0.0);

    draw_debug_overlay(
        &mut frame,
        &mut assets.text,
        &DebugStats {
            backend: "vello-cpu",
            period_ms: 16.67,
            clock_mode: Mode::Locked,
            dropped_frames: 0,
            blur_active: false,
            audio_synced: false,
            audio_latency_ms: 0.0,
            audio_xruns: 0,
            audio_late_ticks: 0,
            audio_limit_errors: 0,
            audio_preroll_ms: 60.0,
        },
    );

    let mut cpu = CpuStage::new(640, 480, 0);
    let mut buf = vec![0_u8; 640 * 480 * 4];
    let stats = cpu.render_into_rgba8(&frame, &mut buf);

    assert_eq!(stats.skipped_glyph_runs, 0);
    assert!(buf.as_chunks::<4>().0.iter().any(|&px| px != [0x1E, 0x1F, 0x24, 0xFF]));
}
