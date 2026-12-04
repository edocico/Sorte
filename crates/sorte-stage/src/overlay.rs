//! Translucent F12 debug HUD rendered cleanly on top of any `Frame` in `TextStyle::Mono`.

use kurbo::{Affine, Rect, RoundedRect, Shape};
use peniko::Color;
use sorte_anim::clock::Mode;
use sorte_pickers::{Frame, TextEngine, TextStyle};

const PILL_BG: Color = Color::from_rgba8(14, 17, 23, 205);
const PILL_TEXT: Color = Color::from_rgba8(226, 234, 244, 255);

/// Telemetry shown in the F12 debug overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugStats {
    /// Active stage backend label (`"vello-gpu"` or `"vello-cpu"`).
    pub backend: &'static str,
    /// Observed refresh period in milliseconds.
    pub period_ms: f64,
    /// Current `FrameClock` synchronization mode.
    pub clock_mode: Mode,
    /// Cumulative dropped refreshes counted by `FrameClock`.
    pub dropped_frames: u32,
    /// Whether rotational motion blur was requested/active on this frame.
    pub blur_active: bool,
    /// Whether the audio anchor is locked onto hardware callbacks.
    pub audio_synced: bool,
    /// Measured `cpal` effective latency in milliseconds.
    pub audio_latency_ms: f64,
    /// Total hardware audio xruns.
    pub audio_xruns: u64,
}

/// Paints a compact telemetry panel into the top-left corner of `frame.top`.
pub fn draw_debug_overlay(frame: &mut Frame, text: &mut TextEngine, stats: &DebugStats) {
    let fps = if stats.period_ms > 0.0 { 1000.0 / stats.period_ms } else { 0.0 };
    let mode_str = match stats.clock_mode {
        Mode::Warmup => "warmup",
        Mode::Locked => "locked",
        Mode::Free => "free",
        Mode::Stall => "stall",
    };
    let line_1 = format!(
        "{} | {}x{} @ {:.1} Hz ({:.2} ms) | clock: {} | drop: {}",
        stats.backend, frame.width, frame.height, fps, stats.period_ms, mode_str, stats.dropped_frames
    );
    let line_2 = format!(
        "blur: {} | audio: {} ({:.1} ms, xrun: {})",
        if stats.blur_active { "on" } else { "off" },
        if stats.audio_synced { "sync" } else { "idle" },
        stats.audio_latency_ms,
        stats.audio_xruns
    );

    let font_px = 13.0_f32;
    let shaped_1 = text.line(&line_1, font_px, TextStyle::Mono);
    let shaped_2 = text.line(&line_2, font_px, TextStyle::Mono);

    let max_w = f64::from(shaped_1.width.max(shaped_2.width));
    let line_h = 19.0_f64;
    let pad_x = 12.0_f64;
    let pad_y = 8.0_f64;
    let box_w = max_w + pad_x * 2.0;
    let box_h = line_h * 2.0 + pad_y * 2.0;

    let rect = RoundedRect::from_rect(Rect::new(12.0, 12.0, 12.0 + box_w, 12.0 + box_h), 8.0);
    frame.top.fill(rect.to_path(0.25), Affine::IDENTITY, PILL_BG);

    let base_y_1 = 12.0 + pad_y + f64::from(shaped_1.ascent).max(12.0);
    let base_y_2 = base_y_1 + line_h;
    for run in &shaped_1.runs {
        frame.top.glyphs(run, Affine::translate((12.0 + pad_x, base_y_1)), PILL_TEXT);
    }
    for run in &shaped_2.runs {
        frame.top.glyphs(run, Affine::translate((12.0 + pad_x, base_y_2)), PILL_TEXT);
    }
}
