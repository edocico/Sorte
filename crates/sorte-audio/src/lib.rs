//! Ticks and draw sounds scheduled ahead on Kira's audio clock with hardware callback telemetry.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod backend;
mod engine;
mod schedule;
mod synth;

pub use engine::{
    AudioController, AudioEngine, AudioMetrics, recommended_preroll_s, target_clock_ms, update_ratchet_hysteresis,
    volume_to_decibels,
};

/// Errors produced when opening or configuring the live audio output backend.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// Failed to initialize the Kira `cpal` audio backend, device stream, clock or sub-track.
    #[error("audio initialization failed: {0}")]
    Init(String),
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use kira::Decibels;
    use sorte_core::Sounds;
    use sorte_pickers::{EventKind, TimedEvent};

    use super::*;
    use crate::synth::{synth_arrive_sound, synth_ratchet_sound, synth_start_sound, synth_tick_sound};

    #[test]
    fn preroll_and_target_clock_formulas_stay_coherent() {
        assert!((recommended_preroll_s(0.01067, 0.032, 0.012) - 0.06534).abs() < 1e-6);
        assert_eq!(recommended_preroll_s(0.005, 0.010, 0.006), 0.060);

        let c_ms = target_clock_ms(1.500, 0.250, 0.035, 64.0 / 48.0);
        assert!((c_ms - (1215.0 + 2.0 / 3.0)).abs() < 1e-6);
    }

    #[test]
    fn silent_preroll_is_the_60_ms_floor() {
        assert_eq!(AudioController::silent().preroll_s(2.0 / 60.0), 0.060);
        assert_eq!(AudioController::silent().preroll_s(0.1), 0.1);
    }

    #[test]
    fn ratchet_hysteresis_prevents_chatter() {
        assert!(!update_ratchet_hysteresis(false, Some(0.045)));
        assert!(update_ratchet_hysteresis(false, Some(0.035)));
        assert!(update_ratchet_hysteresis(true, Some(0.045)));
        assert!(!update_ratchet_hysteresis(true, Some(0.055)));
        assert!(!update_ratchet_hysteresis(true, None));
    }

    #[test]
    fn volume_to_decibels_maps_silence_and_unity() {
        assert_eq!(volume_to_decibels(0.0), Decibels::SILENCE);
        assert_eq!(volume_to_decibels(f32::NAN), Decibels::SILENCE);
        assert!((volume_to_decibels(1.0).0 - 0.0).abs() < 1e-5);
        assert!((volume_to_decibels(0.5).0 - (-6.0206)).abs() < 1e-2);
    }

    #[test]
    fn synthesized_sounds_are_non_empty_and_clipped() {
        for snd in [
            synth_start_sound(48_000),
            synth_tick_sound(48_000),
            synth_ratchet_sound(48_000),
            synth_arrive_sound(48_000),
        ] {
            assert!(!snd.frames.is_empty());
            for frame in snd.frames.iter() {
                assert!(frame.left.abs() <= 1.0 && frame.right.abs() <= 1.0);
            }
        }
    }

    #[test]
    fn silent_controller_handles_full_lifecycle_without_device() {
        let mut ctrl = AudioController::silent();
        assert!(!ctrl.is_available());
        assert!(!ctrl.metrics().available);

        let now = Instant::now();
        let events = [
            TimedEvent { t: 0.0, kind: EventKind::Start },
            TimedEvent { t: 0.2, kind: EventKind::Tick { strength: 0.7 } },
            TimedEvent { t: 1.0, kind: EventKind::Arrive },
        ];
        ctrl.poll_sync(now);
        ctrl.set_master_volume(0.75);
        ctrl.set_trim_ms(12.0);
        ctrl.begin_spin();
        ctrl.schedule_spin_events(now, now, &events, &Sounds::default(), 10.0);
        ctrl.on_manual_stop(&events, 1, 0.1, &Sounds::default(), now, now);
        ctrl.cancel_all_future();
    }
}
