//! Spin choreography, closed-form easing & peg ticks, clapper spring and `replan_stop`.

use std::f64::consts::{PI, TAU};

use sorte_anim::Seconds;
use sorte_anim::easing::{ease_out_pow, ease_out_pow_derivative, ease_out_pow_inverse};
use sorte_anim::spring::{Spring, SpringState};
use sorte_core::{EntryId, Outcome};
use sorte_pickers::{Choreography, CosmeticRng, EventKind, Frame, Shown, SpinRequest, TimedEvent};

use crate::layout::{PreparedScene, pointer_local_angle, render_wheel, slice_at_local};

const MIN_EXPONENT: f64 = 2.5;
const MAX_EXPONENT: f64 = 6.0;
const PREF_EXPONENT: f64 = 4.0;
const REPLAN_EXPONENT: f64 = 3.5;

const MIN_OMEGA: f64 = 0.5;
const MAX_OMEGA: f64 = 40.0 * TAU;
const BLUR_MIN_OMEGA: f64 = 2.5;
const REDUCED_MOTION_DURATION: Seconds = 0.35;
const REPLAN_TARGET_DURATION: Seconds = 1.0;

const CLAPPER_OMEGA: f64 = 48.0;
const CLAPPER_DAMPING: f64 = 0.65;
const CLAPPER_WINDOW: Seconds = 0.45;
const MAX_CLAPPER_DEFLECTION: f64 = 0.45;

/// Default speed curve from `CLAUDE.md`: `ω₀ = 2π·10^((L−1)/9)` rad/s for level `1..=10`.
pub(crate) fn table_omega(speed_level: i64) -> f64 {
    let clamped = speed_level.clamp(1, 10) as f64;
    TAU * 10.0_f64.powf((clamped - 1.0) / 9.0)
}

#[derive(Clone, Copy, Debug)]
struct TickSample {
    t: Seconds,
    strength: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct WheelChoreography {
    scene: PreparedScene,
    target_id: EntryId,
    theta_start: f64,
    signed_delta: f64,
    duration: Seconds,
    exponent: f64,
    reduce_motion: bool,
    clapper_spring: Spring,
    initial_clapper: SpringState,
    ticks: Vec<TickSample>,
    events: Vec<TimedEvent>,
}

impl WheelChoreography {
    pub(crate) fn plan(
        scene: PreparedScene,
        outcome: &Outcome,
        request: &SpinRequest,
        speed_level: i64,
        rng: &mut CosmeticRng,
    ) -> Self {
        let target_slice =
            scene.slices.iter().find(|s| s.id == outcome.selected).copied().unwrap_or_else(|| scene.slices[0]);

        let u = rng.uniform(0.15, 0.85);
        let mut landing_local = target_slice.start + target_slice.span() * u;
        if slice_at_local(&scene.slices, landing_local) != Some(target_slice.id) {
            landing_local = target_slice.start + target_slice.span() * 0.5;
        }
        let theta_mod = (-landing_local).rem_euclid(TAU);
        let theta_start = request.start();
        let reduce_motion = request.reduce_motion();

        let (signed_delta, duration, exponent) = if reduce_motion {
            let duration = REDUCED_MOTION_DURATION.min(request.duration());
            let d_pos = (theta_mod - theta_start.rem_euclid(TAU)).rem_euclid(TAU);
            let signed_delta = if d_pos <= PI { d_pos } else { -(TAU - d_pos) };
            (signed_delta, duration, PREF_EXPONENT)
        } else {
            let duration = request.duration();
            let (direction, omega_desired) = match request.fling() {
                Some(fling) if fling.abs() >= MIN_OMEGA => (fling.signum(), fling.abs()),
                Some(fling) if fling != 0.0 => (fling.signum(), table_omega(speed_level)),
                _ => (1.0, table_omega(speed_level)),
            };
            let omega_mag = omega_desired.clamp(MIN_OMEGA, MAX_OMEGA);

            let base_delta = if direction >= 0.0 {
                (theta_mod - theta_start.rem_euclid(TAU)).rem_euclid(TAU)
            } else {
                (theta_start.rem_euclid(TAU) - theta_mod).rem_euclid(TAU)
            };
            let base_delta = if base_delta < 1e-6 { base_delta + TAU } else { base_delta };

            let (dist, exp) = solve_distance_and_exponent(base_delta, omega_mag, duration);
            (direction * dist, duration, exp)
        };

        // Guard against extreme `theta_start` values (~1e12) losing mantissa precision near slice borders.
        let mut signed_delta = signed_delta;
        if slice_at_local(&scene.slices, pointer_local_angle(theta_start + signed_delta)) != Some(target_slice.id) {
            let mid_local = target_slice.start + target_slice.span() * 0.5;
            let mid_mod = (-mid_local).rem_euclid(TAU);
            let d = (mid_mod - theta_start.rem_euclid(TAU)).rem_euclid(TAU);
            signed_delta = if d == 0.0 { TAU } else { d };
        }

        Self::build(
            scene,
            target_slice.id,
            theta_start,
            signed_delta,
            duration,
            exponent,
            reduce_motion,
            SpringState::default(),
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        scene: PreparedScene,
        target_id: EntryId,
        theta_start: f64,
        signed_delta: f64,
        duration: Seconds,
        exponent: f64,
        reduce_motion: bool,
        initial_clapper: SpringState,
        include_start: bool,
    ) -> Self {
        let ticks = collect_ticks(&scene, theta_start, signed_delta, duration, exponent);
        let mut events = Vec::with_capacity(ticks.len() + 2);
        if include_start {
            events.push(TimedEvent { t: 0.0, kind: EventKind::Start });
        }
        for tick in &ticks {
            events.push(TimedEvent { t: tick.t, kind: EventKind::Tick { strength: tick.strength } });
        }
        events.push(TimedEvent { t: duration, kind: EventKind::Arrive });

        Self {
            scene,
            target_id,
            theta_start,
            signed_delta,
            duration,
            exponent,
            reduce_motion,
            clapper_spring: Spring::new(CLAPPER_OMEGA, CLAPPER_DAMPING).expect("valid clapper spring parameters"),
            initial_clapper,
            ticks,
            events,
        }
    }

    fn theta_end(&self) -> f64 {
        self.theta_start + self.signed_delta
    }

    fn theta_at(&self, t: Seconds) -> f64 {
        if t <= 0.0 {
            return self.theta_start;
        }
        if t >= self.duration {
            return self.theta_end();
        }
        let x = (t / self.duration).clamp(0.0, 1.0);
        self.theta_start + self.signed_delta * ease_out_pow(x, self.exponent)
    }

    fn omega_at(&self, t: Seconds) -> f64 {
        if t < 0.0 || t >= self.duration || self.duration <= 0.0 || self.signed_delta == 0.0 {
            return 0.0;
        }
        let x = (t / self.duration).clamp(0.0, 1.0);
        (self.signed_delta / self.duration) * ease_out_pow_derivative(x, self.exponent)
    }

    fn raw_clapper_at(&self, t: Seconds) -> SpringState {
        let t = t.clamp(0.0, self.duration);
        let mut total = if self.initial_clapper.position == 0.0 && self.initial_clapper.velocity == 0.0 {
            SpringState::default()
        } else {
            self.clapper_spring.state_at(self.initial_clapper, t)
        };

        let kick_sign = if self.signed_delta == 0.0 { 0.0 } else { -self.signed_delta.signum() };
        if kick_sign != 0.0 {
            let win_start = (t - CLAPPER_WINDOW).max(0.0);
            let lo = self.ticks.partition_point(|tick| tick.t <= win_start);
            let hi = self.ticks.partition_point(|tick| tick.t <= t);
            for tick in &self.ticks[lo..hi] {
                let dt = t - tick.t;
                let v_kick = kick_sign * (7.0 + 14.0 * f64::from(tick.strength));
                let contrib = self.clapper_spring.state_at(SpringState { position: 0.0, velocity: v_kick }, dt);
                total.position += contrib.position;
                total.velocity += contrib.velocity;
            }
        }
        total
    }

    fn deflection_at(&self, t: Seconds) -> f64 {
        let t = t.clamp(0.0, self.duration);
        if t >= self.duration {
            return 0.0;
        }
        let raw = self.raw_clapper_at(t).position.clamp(-MAX_CLAPPER_DEFLECTION, MAX_CLAPPER_DEFLECTION);
        raw * settle_envelope(t, self.duration)
    }
}

impl Choreography for WheelChoreography {
    fn duration(&self) -> Seconds {
        self.duration
    }

    fn render(&self, frame: &mut Frame, t: Seconds) {
        let clamped_t = t.clamp(0.0, self.duration);
        let theta = self.theta_at(clamped_t);
        let omega = self.omega_at(clamped_t);
        let deflection = self.deflection_at(clamped_t);
        let blur = if !self.reduce_motion && clamped_t < self.duration && omega.abs() >= BLUR_MIN_OMEGA {
            Some(omega)
        } else {
            None
        };
        render_wheel(&self.scene, frame, theta, deflection, blur);
    }

    fn events(&self) -> &[TimedEvent] {
        &self.events
    }

    fn rest(&self) -> f64 {
        self.theta_end()
    }

    fn shown(&self) -> Shown {
        let local = pointer_local_angle(self.rest());
        let id = slice_at_local(&self.scene.slices, local).unwrap_or(self.target_id);
        Shown::Single(id)
    }

    fn replan_stop(&self, at: Seconds) -> Option<Box<dyn Choreography>> {
        let at = at.max(0.0);
        if at >= self.duration - 1e-6 {
            return None;
        }
        let rem_orig = self.duration - at;
        let theta_at = self.theta_at(at);
        let omega_at = self.omega_at(at);
        let rem_delta_orig = self.theta_end() - theta_at;
        let rem_dist_orig = rem_delta_orig.abs();

        let (signed_delta_stop, duration_stop, exp_stop) = if rem_dist_orig <= 1e-12 || omega_at.abs() <= 1e-9 {
            (rem_delta_orig, rem_orig.clamp(1e-4, 0.08).min(rem_orig), self.exponent)
        } else {
            let direction = self.signed_delta.signum();
            let base_rem = rem_dist_orig.rem_euclid(TAU);
            let base_rem = if base_rem < 1e-7 && rem_dist_orig >= TAU { base_rem + TAU } else { base_rem };
            let k_orig = ((rem_dist_orig - base_rem).max(0.0) / TAU).round() as u64;
            let target_t = rem_orig.min(REPLAN_TARGET_DURATION);
            let omega_mag = omega_at.abs();

            let mut best: Option<(f64, Seconds, f64, f64)> = None;
            for k in 0..=k_orig {
                let dist_k = base_rem + (k as f64) * TAU;
                if dist_k <= 1e-12 {
                    continue;
                }
                let t_min = MIN_EXPONENT * dist_k / omega_mag;
                let t_max = MAX_EXPONENT * dist_k / omega_mag;
                if t_min <= rem_orig && t_max > 0.0 {
                    let cand_t = (REPLAN_EXPONENT * dist_k / omega_mag).clamp(t_min, t_max.min(rem_orig));
                    let cand_exp = (omega_mag * cand_t / dist_k).clamp(MIN_EXPONENT, MAX_EXPONENT);
                    let score = (cand_t - target_t).abs();
                    if best.as_ref().is_none_or(|b| score < b.3) {
                        best = Some((dist_k, cand_t, cand_exp, score));
                    }
                }
            }

            if let Some((dist_chosen, duration_chosen, exp_chosen, _)) = best {
                let candidate_end = theta_at + direction * dist_chosen;
                if slice_at_local(&self.scene.slices, pointer_local_angle(candidate_end)) == Some(self.target_id) {
                    (direction * dist_chosen, duration_chosen.min(rem_orig), exp_chosen)
                } else {
                    (rem_delta_orig, rem_orig, self.exponent)
                }
            } else {
                (rem_delta_orig, rem_orig, self.exponent)
            }
        };

        let env_at = settle_envelope(at, self.duration);
        let raw_clapper = self.raw_clapper_at(at);
        let initial_clapper = SpringState { position: self.deflection_at(at), velocity: raw_clapper.velocity * env_at };

        Some(Box::new(Self::build(
            self.scene.clone(),
            self.target_id,
            theta_at,
            signed_delta_stop,
            duration_stop,
            exp_stop,
            self.reduce_motion,
            initial_clapper,
            false,
        )))
    }
}

fn solve_distance_and_exponent(base_delta: f64, omega_mag: f64, duration: Seconds) -> (f64, f64) {
    let ideal_dist = omega_mag * duration / PREF_EXPONENT;
    let dist_min = omega_mag * duration / MAX_EXPONENT;
    let dist_max = omega_mag * duration / MIN_EXPONENT;

    let k_lo = ((dist_min - base_delta).max(0.0) / TAU).ceil() as u64;
    let k_hi_raw = (dist_max - base_delta) / TAU;
    let chosen_k = if k_hi_raw >= 0.0 && k_lo <= k_hi_raw.floor() as u64 {
        let k_hi = k_hi_raw.floor() as u64;
        let k_approx = ((ideal_dist - base_delta) / TAU).max(0.0);
        let k_a = (k_approx.floor() as u64).clamp(k_lo, k_hi);
        let k_b = (k_approx.ceil() as u64).clamp(k_lo, k_hi);
        let d_a = base_delta + (k_a as f64) * TAU;
        let d_b = base_delta + (k_b as f64) * TAU;
        if (d_a - ideal_dist).abs() <= (d_b - ideal_dist).abs() { k_a } else { k_b }
    } else {
        // No integer K puts n inside [2.5, 6]: nudge to nearest feasible integer K.
        let k_approx = ((ideal_dist - base_delta) / TAU).max(0.0);
        let k_a = k_approx.floor() as u64;
        let k_b = k_approx.ceil() as u64;
        let gap = |k: u64| {
            let d = base_delta + (k as f64) * TAU;
            if d < dist_min {
                dist_min - d
            } else if d > dist_max {
                d - dist_max
            } else {
                0.0
            }
        };
        if gap(k_a) <= gap(k_b) { k_a } else { k_b }
    };

    let dist = base_delta + (chosen_k as f64) * TAU;
    let exponent = (omega_mag * duration / dist).clamp(MIN_EXPONENT, MAX_EXPONENT);
    (dist, exponent)
}

fn collect_ticks(
    scene: &PreparedScene,
    theta_start: f64,
    signed_delta: f64,
    duration: Seconds,
    exponent: f64,
) -> Vec<TickSample> {
    if signed_delta.abs() <= 1e-9 || duration <= 0.0 || scene.slices.len() < 2 {
        return Vec::new();
    }
    let theta_end = theta_start + signed_delta;
    let lo = theta_start.min(theta_end);
    let hi = theta_start.max(theta_end);
    let m_start = (lo / TAU).floor() as i64;
    let m_end = (hi / TAU).ceil() as i64 + 1;

    let mut ticks = Vec::new();
    for m in m_start..=m_end {
        let base = (m as f64) * TAU;
        for slice in scene.slices.iter() {
            let theta_hit = base - slice.start;
            if theta_hit <= lo + 1e-9 || theta_hit >= hi - 1e-9 {
                continue;
            }
            let y = (theta_hit - theta_start) / signed_delta;
            if y <= 1e-12 || y >= 1.0 - 1e-12 {
                continue;
            }
            let x = ease_out_pow_inverse(y, exponent);
            let t = x * duration;
            if t <= 1e-7 || t >= duration - 1e-7 {
                continue;
            }
            let omega_hit = (signed_delta.abs() / duration) * ease_out_pow_derivative(x, exponent);
            let strength = (omega_hit / 32.0).sqrt().clamp(0.15, 1.0) as f32;
            ticks.push(TickSample { t, strength });
        }
    }

    ticks.sort_by(|a, b| a.t.total_cmp(&b.t));
    // Collapse simultaneous boundary hits into a single tick so event timestamps stay distinct/ordered.
    let mut deduped: Vec<TickSample> = Vec::with_capacity(ticks.len());
    for tick in ticks {
        if let Some(last) = deduped.last_mut()
            && (tick.t - last.t).abs() <= 1e-9
        {
            last.strength = last.strength.max(tick.strength);
            continue;
        }
        deduped.push(tick);
    }
    deduped
}

fn settle_envelope(t: Seconds, duration: Seconds) -> f64 {
    if duration <= 0.0 || t >= duration {
        return 0.0;
    }
    let fade = (duration * 0.15).min(0.12);
    if t <= duration - fade {
        return 1.0;
    }
    let u = ((t - (duration - fade)) / fade).clamp(0.0, 1.0);
    1.0 - u * u * (3.0 - 2.0 * u)
}
