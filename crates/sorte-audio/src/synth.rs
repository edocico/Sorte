//! Synthesized sound effects generated in memory at the audio device's sample rate.

use std::f32::consts::TAU;

use kira::sound::Region;
use kira::sound::static_sound::{StaticSoundData, StaticSoundSettings};

/// Short rising whoosh played when a draw starts spinning.
pub fn synth_start_sound(sample_rate: u32) -> StaticSoundData {
    let sr = sample_rate.max(8000);
    let dur = 0.042_f32;
    let len = (sr as f32 * dur).round() as usize;
    let frames = (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let freq = 320.0 + (980.0 - 320.0) * (t / dur);
            let attack = (t / 0.004).min(1.0);
            let decay = (-t * 65.0).exp();
            let v = (TAU * freq * t).sin() * attack * decay * 0.28;
            kira::Frame::from_mono(v.clamp(-0.95, 0.95))
        })
        .collect();
    StaticSoundData { sample_rate: sr, frames, settings: StaticSoundSettings::new(), slice: None }
}

/// Crisp woody peg click played each time a wheel slice edge passes the pointer.
pub fn synth_tick_sound(sample_rate: u32) -> StaticSoundData {
    let sr = sample_rate.max(8000);
    let len = (sr as f32 * 0.018).round() as usize;
    let frames = (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let env = (-t * 240.0).exp();
            let tone = (TAU * 1450.0 * t).sin() + 0.45 * (TAU * 3300.0 * t).sin();
            let v = (tone * env * 0.36).clamp(-0.95, 0.95);
            kira::Frame::from_mono(v)
        })
        .collect();
    StaticSoundData { sample_rate: sr, frames, settings: StaticSoundSettings::new(), slice: None }
}

/// Looped mechanical ratchet used when ticks exceed 25/s so dense ticks stay smooth.
pub fn synth_ratchet_sound(sample_rate: u32) -> StaticSoundData {
    let sr = sample_rate.max(8000);
    let len = (sr as f32 * 0.120).round() as usize;
    let base_hz = 25.0_f32;
    let frames = (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let phase = (t * base_hz).fract();
            let pulse = (-phase * 18.0).exp() * (TAU * 1250.0 * t).sin();
            let body = 0.25 * (TAU * 450.0 * t).sin();
            let v = ((pulse + body) * 0.35).clamp(-0.95, 0.95);
            kira::Frame::from_mono(v)
        })
        .collect();
    StaticSoundData {
        sample_rate: sr,
        frames,
        settings: StaticSoundSettings::new().loop_region(Region::from(0.0..)),
        slice: None,
    }
}

/// Warm two-note major-fifth chime played when the wheel settles on the winner.
pub fn synth_arrive_sound(sample_rate: u32) -> StaticSoundData {
    let sr = sample_rate.max(8000);
    let len = (sr as f32 * 0.320).round() as usize;
    let frames = (0..len)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let env = (t / 0.006).min(1.0) * (-t * 10.5).exp();
            let root = (TAU * 523.25 * t).sin() + 0.35 * (TAU * 1046.5 * t).sin();
            let fifth_onset = ((t - 0.055) / 0.006).clamp(0.0, 1.0);
            let fifth = fifth_onset * ((TAU * 783.99 * t).sin() + 0.25 * (TAU * 1567.98 * t).sin());
            let v = ((0.55 * root + 0.45 * fifth) * env * 0.34).clamp(-0.95, 0.95);
            kira::Frame::from_mono(v)
        })
        .collect();
    StaticSoundData { sample_rate: sr, frames, settings: StaticSoundSettings::new(), slice: None }
}
