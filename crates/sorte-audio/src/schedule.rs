//! The look-ahead planner: which of a choreography's events enter the horizon on a pass, which of them are already late,
//! and the cues that play the rest on Kira's clock. It is plain arithmetic on a [`ClockMap`], so it runs without an
//! audio device. Wall times are seconds from `AudioEngine`'s origin; clock times are Kira ticks, one per millisecond.

use sorte_core::{SoundChoice, Sounds};
use sorte_pickers::{EventKind, TimedEvent};

use crate::{target_clock_ms, update_ratchet_hysteresis};

/// The shortest look-ahead horizon, in seconds.
pub(crate) const MIN_LOOKAHEAD_S: f64 = 0.200;

/// How wall time maps onto Kira's clock during one pass, as the engine measures it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClockMap {
    /// Wall time minus Kira's clock time, in seconds: the smallest value over the recent callbacks.
    pub offset_s: f64,
    /// The output latency plus the user's trim, in seconds.
    pub latency_s: f64,
    /// The device's callback period, in seconds.
    pub cb_period_s: f64,
    /// Kira's internal processing chunk, in milliseconds.
    pub chunk_ms: f64,
    /// Kira's clock now, in ticks.
    pub clock_ms: f64,
}

impl ClockMap {
    /// The clock time the rendered audio may already reach, one callback past the clock: a sound starting at or
    /// before it is late.
    pub fn late_cutoff_ms(&self) -> f64 {
        self.clock_ms + self.cb_period_s * 1000.0
    }

    /// How far past now a pass plans, in seconds: the latency plus three callbacks, at least [`MIN_LOOKAHEAD_S`].
    pub fn lookahead_s(&self) -> f64 {
        (self.latency_s + 3.0 * self.cb_period_s).max(MIN_LOOKAHEAD_S)
    }

    /// The clock time at which a sound has to start to be heard at wall time `wall_s`.
    pub fn target_ms(&self, wall_s: f64) -> f64 {
        target_clock_ms(wall_s, self.offset_s, self.latency_s, self.chunk_ms)
    }

    /// The target of `wall_s` while it is still past the late cutoff, `None` once it is late.
    pub fn slot_ms(&self, wall_s: f64) -> Option<f64> {
        let at_ms = self.target_ms(wall_s);
        (at_ms > self.late_cutoff_ms()).then_some(at_ms)
    }
}

/// One sound change the engine applies on Kira's clock, at `at_ms`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cue {
    /// Play the start sound.
    Start { at_ms: f64 },
    /// Play one tick, `gain_db` from its strength.
    Tick { at_ms: f64, gain_db: f32 },
    /// Start the ratchet loop, which stands in for ticks too dense to play one by one.
    RatchetOn { at_ms: f64 },
    /// Stop the ratchet loop.
    RatchetOff { at_ms: f64 },
    /// Play the arrival sound.
    Arrive { at_ms: f64 },
}

/// The planner's state across passes over one choreography's events: the next event to plan, and whether the
/// ratchet stands in for the ticks.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lookahead {
    next: usize,
    ratchet: bool,
}

impl Lookahead {
    /// Plans, in order, the events not planned yet whose wall time `w0_s + t` falls within the horizon of `now_s`, and
    /// appends their cues to `cues`. Each event is planned once. Returns how many of them this pass skipped as late.
    pub fn plan(
        &mut self,
        map: &ClockMap,
        w0_s: f64,
        now_s: f64,
        events: &[TimedEvent],
        sounds: &Sounds,
        cues: &mut Vec<Cue>,
    ) -> u64 {
        let horizon_wall_s = now_s + map.lookahead_s();
        let mut late = 0;
        while self.next < events.len() {
            let idx = self.next;
            let ev = events[idx];
            let ev_wall_s = w0_s + ev.t;
            if ev_wall_s > horizon_wall_s {
                break;
            }
            self.next += 1;

            // A late event never reaches the ratchet hysteresis, so the Arrive stops a ratchet whose last ticks
            // came late.
            let Some(at_ms) = map.slot_ms(ev_wall_s) else {
                late += 1;
                continue;
            };
            match ev.kind {
                EventKind::Start => {
                    if !matches!(sounds.start, SoundChoice::Off) {
                        cues.push(Cue::Start { at_ms });
                    }
                }
                EventKind::Tick { strength } => {
                    if matches!(sounds.ticks, SoundChoice::Off) {
                        continue;
                    }
                    let use_ratchet = update_ratchet_hysteresis(self.ratchet, next_tick_dt_s(events, idx));
                    if use_ratchet && !self.ratchet {
                        self.ratchet = true;
                        cues.push(Cue::RatchetOn { at_ms });
                    } else if !use_ratchet && self.ratchet {
                        self.ratchet = false;
                        cues.push(Cue::RatchetOff { at_ms });
                    }
                    if !self.ratchet {
                        cues.push(Cue::Tick { at_ms, gain_db: -6.0 * (1.0 - strength.clamp(0.0, 1.0)) });
                    }
                }
                EventKind::Arrive => {
                    if self.ratchet {
                        self.ratchet = false;
                        cues.push(Cue::RatchetOff { at_ms });
                    }
                    if !matches!(sounds.end, SoundChoice::Off) {
                        cues.push(Cue::Arrive { at_ms });
                    }
                }
            }
        }
        late
    }

    /// Moves the cursor back to `index`, never forward, and turns the ratchet off; `usize::MAX` keeps the cursor.
    pub fn rewind(&mut self, index: usize) {
        self.next = self.next.min(index);
        self.ratchet = false;
    }

    /// Whether the ratchet loop stands in for the ticks.
    pub fn ratchet(&self) -> bool {
        self.ratchet
    }
}

/// The time from event `idx` to the next tick, `None` when no tick follows.
fn next_tick_dt_s(events: &[TimedEvent], idx: usize) -> Option<f64> {
    let cur = events[idx];
    for ev in &events[idx + 1..] {
        if matches!(ev.kind, EventKind::Tick { .. }) {
            return Some((ev.t - cur.t).max(0.0));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use sorte_core::{SoundChoice, Sounds};
    use sorte_pickers::{EventKind, TimedEvent};

    use super::*;
    use crate::recommended_preroll_s;

    /// The M0 device (512 frames at 48 kHz, 32 ms of latency) just after a callback at wall 10.0 s that read clock
    /// 9000 ms.
    fn press_map() -> ClockMap {
        ClockMap {
            offset_s: 1.0,
            latency_s: 0.032,
            cb_period_s: 512.0 / 48_000.0,
            chunk_ms: 32.0 / 48.0,
            clock_ms: 9000.0,
        }
    }

    fn event(t: f64, kind: EventKind) -> TimedEvent {
        TimedEvent { t, kind }
    }

    fn tick(t: f64) -> TimedEvent {
        event(t, EventKind::Tick { strength: 0.7 })
    }

    /// Start; ticks every 30 ms from 0.10 to 0.40 s, then every 60 ms from 0.46 to 0.70 s; Arrive at 0.80 s.
    fn dense_then_sparse_ticks() -> Vec<TimedEvent> {
        let mut events = vec![event(0.0, EventKind::Start)];
        events.extend((0..=10).map(|k| tick(0.10 + 0.030 * f64::from(k))));
        events.extend((0..=4).map(|k| tick(0.46 + 0.060 * f64::from(k))));
        events.push(event(0.80, EventKind::Arrive));
        events
    }

    fn kind(cue: &Cue) -> &'static str {
        match cue {
            Cue::Start { .. } => "Start",
            Cue::Tick { .. } => "Tick",
            Cue::RatchetOn { .. } => "RatchetOn",
            Cue::RatchetOff { .. } => "RatchetOff",
            Cue::Arrive { .. } => "Arrive",
        }
    }

    fn at_ms(cue: &Cue) -> f64 {
        match *cue {
            Cue::Start { at_ms }
            | Cue::Tick { at_ms, .. }
            | Cue::RatchetOn { at_ms }
            | Cue::RatchetOff { at_ms }
            | Cue::Arrive { at_ms } => at_ms,
        }
    }

    #[test]
    fn start_is_late_when_anchored_at_the_press() {
        let map = press_map();
        let now_s = 10.004;
        let events = [event(0.0, EventKind::Start), tick(0.05), event(1.0, EventKind::Arrive)];
        let mut cues = Vec::new();

        let late = Lookahead::default().plan(&map, now_s, now_s, &events, &Sounds::default(), &mut cues);

        assert_eq!(late, 1);
        assert!(!cues.iter().any(|cue| matches!(cue, Cue::Start { .. })), "{cues:?}");
        // The Start would have to begin before the audio already rendered, which ends one callback after the clock.
        assert!((map.target_ms(now_s) - (8972.0 + 1.0 / 3.0)).abs() < 1e-6, "{}", map.target_ms(now_s));
        assert!((map.late_cutoff_ms() - (9010.0 + 2.0 / 3.0)).abs() < 1e-6, "{}", map.late_cutoff_ms());
        assert!(map.target_ms(now_s) < map.late_cutoff_ms());
    }

    #[test]
    fn start_is_scheduled_after_the_recommended_preroll() {
        let map = press_map();
        let now_s = 10.004;
        let w0_s = now_s + recommended_preroll_s(map.cb_period_s, map.latency_s, 0.012);
        assert!((w0_s - now_s - 0.065333).abs() < 1e-6, "pre-roll {}", w0_s - now_s);
        let events = [event(0.0, EventKind::Start), tick(0.05), event(1.0, EventKind::Arrive)];
        let mut cues = Vec::new();

        let late = Lookahead::default().plan(&map, w0_s, now_s, &events, &Sounds::default(), &mut cues);

        assert_eq!(late, 0);
        let Cue::Start { at_ms } = cues[0] else {
            panic!("the first cue is {:?}, not the Start", cues[0]);
        };
        assert!((at_ms - (9037.0 + 2.0 / 3.0)).abs() < 1e-6, "Start at {at_ms}");
        assert!(at_ms - map.late_cutoff_ms() > 26.0, "margin {}", at_ms - map.late_cutoff_ms());
    }

    #[test]
    fn the_recommended_preroll_clears_the_late_cutoff_at_any_callback_phase() {
        let devices = [(64, 48_000), (256, 48_000), (512, 48_000), (1024, 48_000), (2048, 48_000), (1024, 44_100)];
        for (frames, rate) in devices {
            let cb_period_s = f64::from(frames) / f64::from(rate);
            // Kira renders in 32-frame chunks.
            let chunk_ms = 32_000.0 / f64::from(rate);
            for latency_s in [0.0, 0.004, 0.032, 0.1, 0.2] {
                for phase in [0.0, 0.3, 0.99] {
                    for d_ui_s in [0.0, 2.0 / 240.0, 2.0 / 60.0] {
                        // The window's minimum offset sits at, or 0.5 ms below, the latest callback's.
                        for dip_s in [0.0, 0.0005] {
                            let map =
                                ClockMap { offset_s: 1.0 - dip_s, latency_s, cb_period_s, chunk_ms, clock_ms: 9000.0 };
                            let now_s = 10.0 + phase * cb_period_s;
                            let w0_s = now_s + recommended_preroll_s(cb_period_s, latency_s, d_ui_s);
                            assert!(
                                map.slot_ms(w0_s).is_some(),
                                "{frames} frames at {rate} Hz, latency {latency_s} s, phase {phase}, d_ui {d_ui_s} s, \
                                 dip {dip_s} s: target {} <= cutoff {}",
                                map.target_ms(w0_s),
                                map.late_cutoff_ms(),
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dense_ticks_hand_over_to_the_ratchet_and_arrive_stops_it() {
        let map = press_map();
        let w0_s = 10.069;
        let events = dense_then_sparse_ticks();
        let mut lookahead = Lookahead::default();
        let mut cues = Vec::new();

        let mut late = 0;
        for i in 0..60 {
            late += lookahead.plan(&map, w0_s, 10.004 + 0.016 * f64::from(i), &events, &Sounds::default(), &mut cues);
        }

        assert_eq!(late, 0);
        let kinds: Vec<_> = cues.iter().map(kind).collect();
        assert_eq!(
            kinds,
            ["Start", "RatchetOn", "RatchetOff", "Tick", "Tick", "Tick", "Tick", "Tick", "Tick", "Arrive"]
        );
        // events[1] is the 0.10 s tick, events[11] the 0.40 s one.
        assert_eq!(at_ms(&cues[1]), map.target_ms(w0_s + events[1].t));
        assert_eq!(at_ms(&cues[2]), map.target_ms(w0_s + events[11].t));
        assert_eq!(at_ms(&cues[3]), map.target_ms(w0_s + events[11].t));
        assert!(!lookahead.ratchet());
    }

    #[test]
    fn arrive_stops_a_ratchet_whose_last_ticks_came_late() {
        let w0_s = 10.069;
        let mut events = vec![event(0.0, EventKind::Start)];
        events.extend((0..=10).map(|k| tick(0.10 + 0.030 * f64::from(k))));
        events.push(event(0.50, EventKind::Arrive));
        let mut lookahead = Lookahead::default();
        let mut cues = Vec::new();

        assert_eq!(lookahead.plan(&press_map(), w0_s, 10.004, &events, &Sounds::default(), &mut cues), 0);
        assert_eq!(cues.iter().map(kind).collect::<Vec<_>>(), ["Start", "RatchetOn"]);
        assert!(lookahead.ratchet());

        // After a 450 ms stall the clock has run on: every tick left is late, so none of them can turn the ratchet
        // off, and the Arrive has to.
        let stalled = ClockMap { clock_ms: 9450.0, ..press_map() };
        let late = lookahead.plan(&stalled, w0_s, 10.454, &events, &Sounds::default(), &mut cues);

        assert_eq!(late, 9);
        let arrive_ms = stalled.target_ms(w0_s + 0.50);
        assert_eq!(cues[2..], [Cue::RatchetOff { at_ms: arrive_ms }, Cue::Arrive { at_ms: arrive_ms }]);
        assert!(!lookahead.ratchet());
    }

    #[test]
    fn muted_ticks_never_start_the_ratchet() {
        let map = press_map();
        let events = dense_then_sparse_ticks();
        let sounds = Sounds { ticks: SoundChoice::Off, ..Sounds::default() };
        let mut lookahead = Lookahead::default();
        let mut cues = Vec::new();

        let mut late = 0;
        for i in 0..60 {
            late += lookahead.plan(&map, 10.069, 10.004 + 0.016 * f64::from(i), &events, &sounds, &mut cues);
            assert!(!lookahead.ratchet(), "pass {i}");
        }

        assert_eq!(late, 0);
        assert_eq!(cues.iter().map(kind).collect::<Vec<_>>(), ["Start", "Arrive"]);
    }

    #[test]
    fn a_two_second_gap_plans_each_event_once() {
        let w0_s = 10.004 + 0.0653333;
        let mut events = vec![event(0.0, EventKind::Start)];
        events.extend((1..=119).map(|k| tick(0.05 * f64::from(k))));
        events.push(event(6.0, EventKind::Arrive));
        let mut lookahead = Lookahead::default();
        let mut cues = Vec::new();

        let mut late = 0;
        for i in 0..150 {
            // Two 2 s stalls, as after a sleep: one during the pre-roll, one mid-spin.
            let gap_s = match i {
                0..2 => 0.0,
                2..60 => 2.0,
                _ => 4.0,
            };
            let now_s = 10.004 + 0.016 * f64::from(i) + gap_s;
            let map = ClockMap { clock_ms: (now_s - 1.0) * 1000.0, ..press_map() };
            late += lookahead.plan(&map, w0_s, now_s, &events, &Sounds::default(), &mut cues);
        }

        assert!(late > 0);
        let played: Vec<f64> = cues
            .iter()
            .filter(|cue| matches!(cue, Cue::Start { .. } | Cue::Tick { .. } | Cue::Arrive { .. }))
            .map(at_ms)
            .collect();
        assert_eq!(late as usize + played.len(), events.len(), "{late} late, {} played", played.len());
        // Each event's slot is its own, so a repeated time would be an event queued twice.
        assert!(played.windows(2).all(|pair| pair[0] < pair[1]), "{played:?}");
    }

    #[test]
    fn replanned_events_one_lead_after_the_press_are_schedulable() {
        let map = press_map();
        let now_s = 10.004;
        let w0_s = now_s - 1.0;

        let mut draw = vec![event(0.0, EventKind::Start)];
        draw.extend((0..149).map(|k| tick(0.010 + 0.020 * f64::from(k))));
        draw.push(event(3.0, EventKind::Arrive));

        let mut lookahead = Lookahead::default();
        let _ = lookahead.plan(&map, w0_s, now_s, &draw, &Sounds::default(), &mut Vec::new());
        assert!(lookahead.next > 54);

        let lead = recommended_preroll_s(512.0 / 48_000.0, 0.032, 0.012);
        let at = 1.0 + lead;
        let keep = draw.partition_point(|e| e.t < at);
        assert_eq!(keep, 54);

        let mut spliced = draw[..keep].to_vec();
        spliced.extend((0..10).map(|k| tick(at + 0.004 + 0.050 * f64::from(k))));
        spliced.push(event(at + 0.6, EventKind::Arrive));

        lookahead.rewind(keep);
        let mut cues = Vec::new();
        let late = lookahead.plan(&map, w0_s, now_s, &spliced, &Sounds::default(), &mut cues);
        assert_eq!(late, 0);
        let tick_cues: Vec<f64> = cues.iter().filter(|c| matches!(c, Cue::Tick { .. })).map(at_ms).collect();
        assert_eq!(tick_cues.len(), 3);
        for cue_ms in tick_cues {
            assert!(cue_ms >= map.target_ms(w0_s + at));
            assert!(cue_ms > map.late_cutoff_ms());
        }

        // Switching right at the press (at = 1.0, keep = 51) drops the first replan tick as late.
        let mut press_spliced = draw[..51].to_vec();
        press_spliced.extend((0..10).map(|k| tick(1.0 + 0.004 + 0.050 * f64::from(k))));
        press_spliced.push(event(1.6, EventKind::Arrive));
        lookahead.rewind(51);
        let press_late = lookahead.plan(&map, w0_s, now_s, &press_spliced, &Sounds::default(), &mut Vec::new());
        assert_eq!(press_late, 1);
    }
}
