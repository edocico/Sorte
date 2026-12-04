//! Look-ahead event scheduling on Kira's audio clock with latency compensation and ratchet hysteresis.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use kira::clock::{ClockHandle, ClockId, ClockSpeed, ClockTime};
use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::track::{TrackBuilder, TrackHandle};
use kira::{AudioManager, AudioManagerSettings, Decibels, Easing, PlaybackRate, StartTime, Tween};
use sorte_core::{SoundChoice, Sounds};
use sorte_pickers::{EventKind, TimedEvent};

use crate::AudioError;
use crate::backend::{AudioAnchor, TelemetryBackendSettings, TelemetryCpalBackend};
use crate::synth::{synth_arrive_sound, synth_ratchet_sound, synth_start_sound, synth_tick_sound};

const INTERNAL_BUFFER_FRAMES: usize = 64;
const MIN_LOOKAHEAD_S: f64 = 0.200;
const OFFSET_WINDOW_S: f64 = 2.0;
const DRIFT_THRESHOLD_S: f64 = 0.003;
const RATCHET_ENTER_DT_S: f64 = 0.040; // 25 ticks/s
const RATCHET_EXIT_DT_S: f64 = 0.048;

/// Computes the recommended pre-roll lead (seconds) between drawing start and wheel motion `t=0`.
pub fn recommended_preroll_s(cb_period_s: f64, eff_latency_s: f64, d_ui_s: f64) -> f64 {
    (2.0 * cb_period_s + eff_latency_s + d_ui_s).max(0.060)
}

/// Converts a wall-clock target time (relative to engine origin) into Kira clock ticks (ms).
pub fn target_clock_ms(ev_wall_s: f64, min_offset_s: f64, eff_latency_s: f64, chunk_ms: f64) -> f64 {
    (ev_wall_s - min_offset_s - eff_latency_s) * 1000.0 + 0.5 * chunk_ms
}

/// Updates ratchet hysteresis state (`true` above 25 ticks/s, releasing smoothly below ~20.8 ticks/s).
pub fn update_ratchet_hysteresis(currently_active: bool, next_dt_s: Option<f64>) -> bool {
    match next_dt_s {
        None => false,
        Some(dt) if !currently_active => dt < RATCHET_ENTER_DT_S,
        Some(dt) => dt <= RATCHET_EXIT_DT_S,
    }
}

/// Maps a linear volume multiplier (`0.0..=1.0`) to Kira [`Decibels`].
pub fn volume_to_decibels(volume: f32) -> Decibels {
    if !volume.is_finite() || volume <= 1e-4 {
        Decibels::SILENCE
    } else {
        let v = volume.clamp(1e-4, 1.0);
        Decibels(20.0 * v.log10())
    }
}

/// Live audio telemetry exposed for the debug overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioMetrics {
    /// Device sample rate in Hz (`0` when audio is unavailable/silent).
    pub sample_rate: u32,
    /// Device period buffer size in frames.
    pub buffer_frames: u32,
    /// Callback period in milliseconds.
    pub cb_period_ms: f64,
    /// Effective output latency + trim in milliseconds.
    pub l_cpal_ms: f64,
    /// Sliding-window clock/wall offset jitter in milliseconds.
    pub offset_jitter_ms: f64,
    /// Total scheduled sounds since engine creation.
    pub scheduled_ticks: u64,
    /// Sounds skipped because their target timestamp had already entered the live period.
    pub late_ticks: u64,
    /// Sounds dropped due to sub-track voice capacity saturation.
    pub limit_errors: u64,
    /// Hardware xruns observed by `cpal`.
    pub xruns: u64,
    /// Whether high-density ratchet playback is currently active.
    pub ratchet_active: bool,
    /// Whether the audio-to-wall clock anchor has locked onto live callbacks.
    pub synced: bool,
    /// `true` if a hardware output stream is active.
    pub available: bool,
}

struct QueuedSound {
    target_clock_ms: f64,
    handle: StaticSoundHandle,
}

/// Live Kira audio engine scheduled on its own audio-device clock.
pub struct AudioEngine {
    _manager: AudioManager<TelemetryCpalBackend>,
    track: TrackHandle,
    clock_id: ClockId,
    clock_slot: Arc<OnceLock<ClockHandle>>,
    anchor: Arc<AudioAnchor>,
    origin: Instant,

    start_sound: StaticSoundData,
    tick_sound: StaticSoundData,
    ratchet_sound: StaticSoundData,
    arrive_sound: StaticSoundData,

    offset_window: VecDeque<(Instant, f64)>,
    min_offset_s: Option<f64>,
    offset_jitter_ms: f64,
    last_epoch: u64,
    last_cb_clock_ms: f64,
    consecutive_high: u32,
    l_cpal_s: f64,
    buffer_frames: u32,
    sample_rate: u32,
    trim_ms: f64,

    queued: VecDeque<QueuedSound>,
    ratchet_handle: Option<StaticSoundHandle>,
    ratchet_active: bool,
    scheduled_ticks: u64,
    late_ticks: u64,
    limit_errors: u64,
    next_event_cursor: usize,
    start_played: bool,
}

impl fmt::Debug for AudioEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioEngine")
            .field("sample_rate", &self.sample_rate)
            .field("buffer_frames", &self.buffer_frames)
            .field("synced", &self.min_offset_s.is_some())
            .field("scheduled_ticks", &self.scheduled_ticks)
            .finish_non_exhaustive()
    }
}

impl AudioEngine {
    /// Opens the default output audio stream and initializes synthesized wheel sounds.
    pub fn new(trim_ms: f64, master_volume: f32) -> Result<Self, AudioError> {
        let origin = Instant::now();
        let anchor = Arc::new(AudioAnchor::new(origin));
        let clock_slot = Arc::new(OnceLock::new());

        let settings = AudioManagerSettings {
            capacities: Default::default(),
            main_track_builder: kira::track::MainTrackBuilder::default(),
            internal_buffer_size: INTERNAL_BUFFER_FRAMES,
            backend_settings: TelemetryBackendSettings {
                anchor: Arc::clone(&anchor),
                clock_slot: Arc::clone(&clock_slot),
            },
        };

        let mut manager =
            AudioManager::<TelemetryCpalBackend>::new(settings).map_err(|e| AudioError::Init(e.to_string()))?;
        let mut track = manager
            .add_sub_track(TrackBuilder::new().sound_capacity(256))
            .map_err(|e| AudioError::Init(format!("{e:?}")))?;
        track.set_volume(volume_to_decibels(master_volume), Tween::default());

        let mut clock =
            manager.add_clock(ClockSpeed::TicksPerSecond(1000.0)).map_err(|e| AudioError::Init(format!("{e:?}")))?;
        clock.start();
        let clock_id = clock.id();
        let _ = clock_slot.set(clock);

        let sample_rate = anchor.sample_rate();
        let buffer_frames = anchor.buffer_frames();

        Ok(Self {
            _manager: manager,
            track,
            clock_id,
            clock_slot,
            anchor,
            origin,
            start_sound: synth_start_sound(sample_rate),
            tick_sound: synth_tick_sound(sample_rate),
            ratchet_sound: synth_ratchet_sound(sample_rate),
            arrive_sound: synth_arrive_sound(sample_rate),
            offset_window: VecDeque::with_capacity(256),
            min_offset_s: None,
            offset_jitter_ms: 0.0,
            last_epoch: 0,
            last_cb_clock_ms: 0.0,
            consecutive_high: 0,
            l_cpal_s: 0.0,
            buffer_frames,
            sample_rate,
            trim_ms: trim_ms.clamp(-100.0, 100.0),
            queued: VecDeque::with_capacity(64),
            ratchet_handle: None,
            ratchet_active: false,
            scheduled_ticks: 0,
            late_ticks: 0,
            limit_errors: 0,
            next_event_cursor: 0,
            start_played: false,
        })
    }

    /// Updates the master sub-track gain smoothly.
    pub fn set_master_volume(&mut self, volume: f32) {
        self.track.set_volume(
            volume_to_decibels(volume),
            Tween { duration: Duration::from_millis(20), ..Default::default() },
        );
    }

    /// Updates manual user latency trim in milliseconds (`-100..=100`).
    pub fn set_trim_ms(&mut self, trim_ms: f64) {
        if trim_ms.is_finite() {
            self.trim_ms = trim_ms.clamp(-100.0, 100.0);
        }
    }

    /// Consumes the latest callback snapshot and updates clock-vs-wall drift bounds.
    pub fn poll_sync(&mut self, now: Instant) {
        self.prune_finished();

        let Some(snap) = self.anchor.read_snapshot() else {
            return;
        };
        if snap.buffer_frames > 0 {
            self.buffer_frames = snap.buffer_frames;
        }
        if snap.sample_rate > 0 {
            self.sample_rate = snap.sample_rate;
        }
        if snap.latency_ns > 0 {
            self.l_cpal_s = (snap.latency_ns as f64) * 1e-9;
        }
        if snap.epoch != self.last_epoch {
            self.last_epoch = snap.epoch;
            self.offset_window.clear();
            self.min_offset_s = None;
            self.consecutive_high = 0;
        }

        let clock_ms = snap.clock_ms();
        let cb_wall_s = snap.cb_wall.saturating_duration_since(self.origin).as_secs_f64();
        let sample_offset_s = cb_wall_s - clock_ms * 1e-3;
        self.last_cb_clock_ms = clock_ms;

        if let Some(cur_min) = self.min_offset_s {
            if sample_offset_s - cur_min > DRIFT_THRESHOLD_S {
                self.consecutive_high += 1;
                if self.consecutive_high >= 5 {
                    self.offset_window.clear();
                    self.consecutive_high = 0;
                }
            } else {
                self.consecutive_high = 0;
            }
        }

        let win_dur = Duration::from_secs_f64(OFFSET_WINDOW_S);
        while let Some(&(ts, _)) = self.offset_window.front() {
            if now.saturating_duration_since(ts) > win_dur {
                self.offset_window.pop_front();
            } else {
                break;
            }
        }
        self.offset_window.push_back((snap.cb_wall, sample_offset_s));

        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for &(_, v) in &self.offset_window {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        if min_v.is_finite() {
            self.min_offset_s = Some(min_v);
            self.offset_jitter_ms = (max_v - min_v) * 1000.0;
        }
    }

    fn prune_finished(&mut self) {
        while let Some(front) = self.queued.front() {
            if front.handle.state() == PlaybackState::Stopped {
                self.queued.pop_front();
            } else {
                break;
            }
        }
        if let Some(ref rh) = self.ratchet_handle
            && rh.state() == PlaybackState::Stopped
        {
            self.ratchet_handle = None;
        }
    }

    /// Hardware callback period in seconds.
    pub fn callback_period_s(&self) -> f64 {
        f64::from(self.buffer_frames.max(64)) / f64::from(self.sample_rate.max(8000))
    }

    /// Estimated hardware latency plus manual trim in seconds.
    pub fn effective_latency_s(&self) -> f64 {
        (self.l_cpal_s + self.trim_ms * 1e-3).max(0.0)
    }

    fn chunk_ms(&self) -> f64 {
        (INTERNAL_BUFFER_FRAMES as f64 / f64::from(self.sample_rate.max(8000))) * 1000.0
    }

    fn current_clock_ms(&self) -> f64 {
        self.clock_slot.get().map_or(self.last_cb_clock_ms, |c| {
            let t = c.time();
            (t.ticks as f64) + t.fraction
        })
    }

    /// Clears future scheduled sounds and prepares event cursor for a new choreography.
    pub fn begin_spin(&mut self) {
        self.cancel_all_future();
        self.next_event_cursor = 0;
        self.start_played = false;
        self.ratchet_active = false;
    }

    /// Cancels all queued future sounds beyond the current callback period.
    pub fn cancel_all_future(&mut self) {
        let cutoff_ms = self.current_clock_ms() + self.callback_period_s() * 1000.0;
        let zero_tween = Tween { duration: Duration::ZERO, ..Default::default() };
        for item in &mut self.queued {
            if item.target_clock_ms > cutoff_ms {
                item.handle.stop(zero_tween);
            }
        }
        if let Some(mut rh) = self.ratchet_handle.take() {
            rh.stop(Tween { duration: Duration::from_millis(20), ..Default::default() });
        }
        self.ratchet_active = false;
    }

    /// Cancels old future events and re-schedules from `new_events` anchored at `w0_wall`.
    pub fn on_manual_stop(&mut self, new_events: &[TimedEvent], sounds: &Sounds, now: Instant, w0_wall: Instant) {
        self.cancel_all_future();
        self.next_event_cursor = 0;
        self.schedule_spin_events(w0_wall, now, new_events, sounds, 0.0);
    }

    /// Looks ahead from `now` and schedules upcoming events on Kira's audio clock.
    pub fn schedule_spin_events(
        &mut self,
        w0_wall: Instant,
        now: Instant,
        events: &[TimedEvent],
        sounds: &Sounds,
        current_omega: f64,
    ) {
        let Some(offset_s) = self.min_offset_s else {
            return;
        };
        let eff_lat_s = self.effective_latency_s();
        let cb_period_s = self.callback_period_s();
        let lookahead_s = (eff_lat_s + 3.0 * cb_period_s).max(MIN_LOOKAHEAD_S);
        let now_s = now.saturating_duration_since(self.origin).as_secs_f64();
        let horizon_wall_s = now_s + lookahead_s;
        let w0_s = w0_wall.saturating_duration_since(self.origin).as_secs_f64();
        let late_cutoff_ms = self.current_clock_ms() + cb_period_s * 1000.0;
        let chunk_ms = self.chunk_ms();

        while self.next_event_cursor < events.len() {
            let idx = self.next_event_cursor;
            let ev = events[idx];
            let ev_wall_s = w0_s + ev.t;
            if ev_wall_s > horizon_wall_s {
                break;
            }
            self.next_event_cursor += 1;

            let c_ms = target_clock_ms(ev_wall_s, offset_s, eff_lat_s, chunk_ms);
            if c_ms <= late_cutoff_ms {
                self.late_ticks += 1;
                continue;
            }
            let c_time = ClockTime::from_ticks_f64(self.clock_id, c_ms.max(0.0));

            match ev.kind {
                EventKind::Start => {
                    self.start_played = true;
                    if !matches!(sounds.start, SoundChoice::Off) {
                        let snd = self.start_sound.clone().start_time(StartTime::ClockTime(c_time));
                        match self.track.play(snd) {
                            Ok(handle) => self.queued.push_back(QueuedSound { target_clock_ms: c_ms, handle }),
                            Err(_) => self.limit_errors += 1,
                        }
                    }
                }
                EventKind::Tick { strength } => {
                    if matches!(sounds.ticks, SoundChoice::Off) {
                        continue;
                    }
                    let local_dt = next_tick_dt_s(events, idx);
                    let use_ratchet = update_ratchet_hysteresis(self.ratchet_active, local_dt);

                    if use_ratchet && !self.ratchet_active {
                        self.ratchet_active = true;
                        let start_tween = Tween {
                            start_time: StartTime::ClockTime(c_time),
                            duration: Duration::from_millis(20),
                            easing: Easing::Linear,
                        };
                        let snd = self
                            .ratchet_sound
                            .clone()
                            .start_time(StartTime::ClockTime(c_time))
                            .fade_in_tween(start_tween);
                        match self.track.play(snd) {
                            Ok(h) => self.ratchet_handle = Some(h),
                            Err(_) => self.limit_errors += 1,
                        }
                    } else if !use_ratchet && self.ratchet_active {
                        self.ratchet_active = false;
                        if let Some(mut rh) = self.ratchet_handle.take() {
                            rh.stop(Tween {
                                start_time: StartTime::ClockTime(c_time),
                                duration: Duration::from_millis(30),
                                easing: Easing::Linear,
                            });
                        }
                    }

                    if !self.ratchet_active {
                        let db = Decibels(-6.0 * (1.0 - strength.clamp(0.0, 1.0)));
                        let snd = self.tick_sound.clone().volume(db).start_time(StartTime::ClockTime(c_time));
                        match self.track.play(snd) {
                            Ok(handle) => {
                                self.scheduled_ticks += 1;
                                self.queued.push_back(QueuedSound { target_clock_ms: c_ms, handle });
                            }
                            Err(_) => self.limit_errors += 1,
                        }
                    }
                }
                EventKind::Arrive => {
                    if let Some(mut rh) = self.ratchet_handle.take() {
                        rh.stop(Tween {
                            start_time: StartTime::ClockTime(c_time),
                            duration: Duration::from_millis(30),
                            easing: Easing::Linear,
                        });
                        self.ratchet_active = false;
                    }
                    if !matches!(sounds.end, SoundChoice::Off) {
                        let snd = self.arrive_sound.clone().start_time(StartTime::ClockTime(c_time));
                        match self.track.play(snd) {
                            Ok(handle) => {
                                self.scheduled_ticks += 1;
                                self.queued.push_back(QueuedSound { target_clock_ms: c_ms, handle });
                            }
                            Err(_) => self.limit_errors += 1,
                        }
                    }
                }
            }
        }

        if let Some(ref mut rh) = self.ratchet_handle {
            let rate = (0.7 + current_omega.abs() * 0.015).clamp(0.65, 1.8);
            let vol_db = (-18.0 + (current_omega.abs() as f32) * 0.25).clamp(-22.0, -5.0);
            let tw = Tween { duration: Duration::from_millis(20), ..Default::default() };
            rh.set_playback_rate(PlaybackRate(rate), tw);
            rh.set_volume(Decibels(vol_db), tw);
        }
    }

    /// Returns a snapshot of audio telemetry for debug overlays.
    pub fn metrics(&self) -> AudioMetrics {
        AudioMetrics {
            sample_rate: self.sample_rate,
            buffer_frames: self.buffer_frames,
            cb_period_ms: self.callback_period_s() * 1000.0,
            l_cpal_ms: self.effective_latency_s() * 1000.0,
            offset_jitter_ms: self.offset_jitter_ms,
            scheduled_ticks: self.scheduled_ticks,
            late_ticks: self.late_ticks,
            limit_errors: self.limit_errors,
            xruns: self.anchor.xrun_count(),
            ratchet_active: self.ratchet_active,
            synced: self.min_offset_s.is_some(),
            available: true,
        }
    }
}

/// Optional wrapper around [`AudioEngine`] that degrades silently when no output device exists.
#[derive(Debug)]
pub struct AudioController {
    engine: Option<AudioEngine>,
}

impl AudioController {
    /// Initializes hardware audio if available, falling back cleanly to silent mode on failure.
    pub fn new_best_effort(trim_ms: f64, master_volume: f32) -> (Self, Option<AudioError>) {
        match AudioEngine::new(trim_ms, master_volume) {
            Ok(engine) => (Self { engine: Some(engine) }, None),
            Err(err) => (Self { engine: None }, Some(err)),
        }
    }

    /// Creates a headless silent controller for tests without audio hardware.
    pub fn silent() -> Self {
        Self { engine: None }
    }

    /// Returns `true` if live audio output is active.
    pub fn is_available(&self) -> bool {
        self.engine.is_some()
    }

    /// Polls clock/wall anchor alignment.
    pub fn poll_sync(&mut self, now: Instant) {
        if let Some(engine) = &mut self.engine {
            engine.poll_sync(now);
        }
    }

    /// Updates master output volume (`0.0..=1.0`).
    pub fn set_master_volume(&mut self, volume: f32) {
        if let Some(engine) = &mut self.engine {
            engine.set_master_volume(volume);
        }
    }

    /// Updates manual user latency offset in milliseconds (`-100..=100`).
    pub fn set_trim_ms(&mut self, trim_ms: f64) {
        if let Some(engine) = &mut self.engine {
            engine.set_trim_ms(trim_ms);
        }
    }

    /// Resets future queued sounds for a fresh spin.
    pub fn begin_spin(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.begin_spin();
        }
    }

    /// Cancels future scheduled spin events and transitions smoothly onto `new_events`.
    pub fn on_manual_stop(&mut self, new_events: &[TimedEvent], sounds: &Sounds, now: Instant, w0_wall: Instant) {
        if let Some(engine) = &mut self.engine {
            engine.on_manual_stop(new_events, sounds, now, w0_wall);
        }
    }

    /// Schedules look-ahead events from the current choreography.
    pub fn schedule_spin_events(
        &mut self,
        w0_wall: Instant,
        now: Instant,
        events: &[TimedEvent],
        sounds: &Sounds,
        current_omega: f64,
    ) {
        if let Some(engine) = &mut self.engine {
            engine.schedule_spin_events(w0_wall, now, events, sounds, current_omega);
        }
    }

    /// Stops all remaining future scheduled events immediately.
    pub fn cancel_all_future(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.cancel_all_future();
        }
    }

    /// Returns live audio metrics, or silent defaults when audio is unavailable.
    pub fn metrics(&self) -> AudioMetrics {
        self.engine.as_ref().map_or_else(AudioMetrics::default, AudioEngine::metrics)
    }
}

fn next_tick_dt_s(events: &[TimedEvent], idx: usize) -> Option<f64> {
    let cur = events[idx];
    for ev in &events[idx + 1..] {
        if matches!(ev.kind, EventKind::Tick { .. }) {
            return Some((ev.t - cur.t).max(0.0));
        }
    }
    None
}
