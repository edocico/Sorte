use std::f64::consts::TAU;
use std::path::PathBuf;

use serde_json::json;
use sorte_core::{Entry, ListDoc};
use sorte_pickers::{Assets, FontSource, Frame, ListView, Picker, TextEngine, Viewport, peniko::Color};
use sorte_stage::CpuStage;
use sorte_wheel::WheelPicker;

const EXPECTED_SLICES_RGB: [[u8; 3]; 6] =
    [[230, 81, 60], [245, 166, 35], [52, 168, 83], [0, 150, 167], [47, 118, 224], [136, 78, 206]];

fn pixel_at(buf: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let idx = (y * width + x) * 4;
    [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
}

#[test]
fn reference_six_color_wheel_is_deterministic_and_matches_expected_pixels() {
    let font_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/NotoSans[wght].ttf");
    let text = TextEngine::new([FontSource::File(font_path)]).expect("load NotoSans font");
    let mut assets = Assets { text };

    let mut doc = ListDoc::new("Reference 6");
    for name in ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta"] {
        doc.entries.push(Entry::new(name));
    }
    let view = ListView::new(&doc);
    let viewport = Viewport { width: 512, height: 512, scale: 1.0 };

    let mut wheel = WheelPicker::new();
    let settings = wheel.settings_schema().validate(&json!({}));
    wheel.prepare(&view, &settings, viewport, &mut assets).expect("prepare reference wheel");

    let bg = Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF);
    let mut frame = Frame::new(512, 512, 1.0, bg, 1.0 / 60.0);
    wheel.render_idle(&mut frame, 0.0, 0.0);

    let mut stage_a = CpuStage::new(512, 512, 0);
    let mut buf_a = vec![0_u8; 512 * 512 * 4];
    let stats_a = stage_a.render_into_rgba8(&frame, &mut buf_a);
    assert_eq!(stats_a.skipped_glyph_runs, 0);

    let mut stage_b = CpuStage::new(512, 512, 0);
    let mut buf_b = vec![0_u8; 512 * 512 * 4];
    let _ = stage_b.render_into_rgba8(&frame, &mut buf_b);
    assert_eq!(buf_a, buf_b, "reference image output must be byte-for-byte deterministic");

    assert_eq!(pixel_at(&buf_a, 512, 4, 4), [0x1E, 0x1F, 0x24, 0xFF]);

    let min_dim = 512.0_f64;
    let margin = (min_dim * 0.06).clamp(6.0, min_dim * 0.25);
    let radius = min_dim * 0.5 - margin;
    let sample_r = radius * 0.55;

    let mut sampled_slices = Vec::with_capacity(6);
    for (i, expected_rgb) in EXPECTED_SLICES_RGB.iter().enumerate() {
        // Sample at 25% of each slice wedge (away from boundaries and 50% radial label centerline).
        let theta = ((i as f64) + 0.25) * (TAU / 6.0);
        let px = (256.0 + sample_r * theta.cos()).round() as usize;
        let py = (256.0 + sample_r * theta.sin()).round() as usize;
        let actual = pixel_at(&buf_a, 512, px, py);
        assert_eq!(actual[3], 255);
        for c in 0..3 {
            let diff = actual[c].abs_diff(expected_rgb[c]);
            assert!(diff <= 1, "slice {i} at ({px}, {py}) channel {c}: got {} expected {}", actual[c], expected_rgb[c]);
        }
        sampled_slices.push([actual[0], actual[1], actual[2]]);
    }

    for i in 0..sampled_slices.len() {
        for j in (i + 1)..sampled_slices.len() {
            assert_ne!(sampled_slices[i], sampled_slices[j], "slices {i} and {j} collided in color");
        }
    }

    // Pointer interior sits near center.x + radius * (1.025 - 0.02), center.y.
    let pointer_x = (256.0 + radius * 1.005).round() as usize;
    let pointer_px = pixel_at(&buf_a, 512, pointer_x, 256);
    assert!(
        pointer_px[0] > 240 && pointer_px[1] > 200 && pointer_px[2] < 90,
        "pointer fill unexpected: {pointer_px:?}"
    );

    let mut stage_mt = CpuStage::new(512, 512, 2);
    let mut buf_mt = vec![0_u8; 512 * 512 * 4];
    let _ = stage_mt.render_into_rgba8(&frame, &mut buf_mt);
    let max_diff = buf_a.iter().zip(&buf_mt).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(max_diff <= 1, "multithreaded CPU render drifted by {max_diff}lsb");
}
