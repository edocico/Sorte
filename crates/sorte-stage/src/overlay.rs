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
    /// Spin events skipped because Kira would have got them too late (AudioMetrics::late_ticks).
    pub audio_late_ticks: u64,
    /// Sounds refused because the sub-track's 256 voices were busy (AudioMetrics::limit_errors).
    pub audio_limit_errors: u64,
    /// Pre-roll a key or button spin would use now, in ms.
    pub audio_preroll_ms: f64,
}

fn debug_overlay_lines(stats: &DebugStats, width: u32, height: u32) -> [String; 2] {
    let fps = if stats.period_ms > 0.0 { 1000.0 / stats.period_ms } else { 0.0 };
    let mode_str = match stats.clock_mode {
        Mode::Warmup => "warmup",
        Mode::Locked => "locked",
        Mode::Free => "free",
        Mode::Stall => "stall",
    };
    let line_1 = format!(
        "{} | {}x{} @ {:.1} Hz ({:.2} ms) | clock: {} | drop: {}",
        stats.backend, width, height, fps, stats.period_ms, mode_str, stats.dropped_frames
    );
    let line_2 = format!(
        "blur: {} | audio: {} ({:.1} ms, xrun: {}, late: {}, limit: {}) | pre-roll: {:.0} ms",
        if stats.blur_active { "on" } else { "off" },
        if stats.audio_synced { "sync" } else { "idle" },
        stats.audio_latency_ms,
        stats.audio_xruns,
        stats.audio_late_ticks,
        stats.audio_limit_errors,
        stats.audio_preroll_ms,
    );
    [line_1, line_2]
}

/// Paints a compact telemetry panel into the top-left corner of `frame.top`.
pub fn draw_debug_overlay(frame: &mut Frame, text: &mut TextEngine, stats: &DebugStats) {
    let [line_1, line_2] = debug_overlay_lines(stats, frame.width, frame.height);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_lines_show_late_events_and_voice_limit_errors() {
        let stats = DebugStats {
            backend: "vello-cpu",
            period_ms: 16.67,
            clock_mode: Mode::Locked,
            dropped_frames: 0,
            blur_active: false,
            audio_synced: true,
            audio_latency_ms: 31.9,
            audio_xruns: 1,
            audio_late_ticks: 3,
            audio_limit_errors: 2,
            audio_preroll_ms: 65.3,
        };
        let lines = debug_overlay_lines(&stats, 640, 480);
        assert_eq!(lines[0], "vello-cpu | 640x480 @ 60.0 Hz (16.67 ms) | clock: locked | drop: 0");
        assert_eq!(lines[1], "blur: off | audio: sync (31.9 ms, xrun: 1, late: 3, limit: 2) | pre-roll: 65 ms");
    }
}
