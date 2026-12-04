//! The wheel picker: slices proportional to weights, radial labels, and the spin
//! choreography that lands on the outcome (design doc, § Spin della ruota).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod layout;
mod spin;

use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

use kurbo::Point;
use sorte_anim::Seconds;
use sorte_core::{EntryId, Outcome};
use sorte_pickers::{
    Assets, BoolField, Choreography, CosmeticRng, Frame, Gesture, IntField, ListView, LocalizedStr, OutcomeKind,
    Picker, PickerError, PickerMeta, PickerSettings, PointerEvent, PointerPhase, SettingsSchema, SpinRequest, Viewport,
};

use self::layout::{OverlayPaths, PreparedScene, WheelGeometry, build_scene, entry_at_point, render_wheel};
use self::spin::WheelChoreography;

/// Setting key for initial spin speed level (`1..=10`).
pub const SPEED_SETTING: IntField =
    IntField { key: "speed", label: LocalizedStr::new("Velocità", "Speed"), min: 1, max: 10, default: 5 };

/// Setting key for gentle idle rotation while waiting between draws.
pub const IDLE_SPIN_SETTING: BoolField =
    BoolField { key: "idle_spin", label: LocalizedStr::new("Rotazione a riposo", "Idle spin"), default: false };

const IDLE_OMEGA: f64 = 0.25;
const FLING_MIN_OMEGA: f64 = 1.5;
const FLING_MAX_OMEGA: f64 = 40.0 * TAU;
const DRAG_MIN_RADIUS_PX: f64 = 4.0;
const VELOCITY_WINDOW: Seconds = 0.10;

#[derive(Clone, Debug)]
struct DragSample {
    t: Seconds,
    delta: f64,
}

#[derive(Clone, Debug)]
struct DragState {
    last_angle: f64,
    samples: VecDeque<DragSample>,
}

/// The classic prize-wheel picker.
#[derive(Debug)]
pub struct WheelPicker {
    meta: PickerMeta,
    scene: PreparedScene,
    overlays: OverlayPaths,
    speed_level: i64,
    idle_spin: bool,
    drag: Option<DragState>,
}

impl WheelPicker {
    /// Creates a wheel picker in its default unprepared state.
    pub fn new() -> Self {
        let overlays = OverlayPaths::new();
        let scene = PreparedScene { overlays: overlays.clone(), ..Default::default() };
        Self {
            meta: PickerMeta {
                id: "wheel",
                name: LocalizedStr::new("Ruota", "Wheel"),
                outcome: OutcomeKind::Single,
                entries: 2..=1000,
                supports_images: false,
            },
            scene,
            overlays,
            speed_level: SPEED_SETTING.default,
            idle_spin: IDLE_SPIN_SETTING.default,
            drag: None,
        }
    }
}

impl Default for WheelPicker {
    fn default() -> Self {
        Self::new()
    }
}

impl Picker for WheelPicker {
    fn meta(&self) -> &PickerMeta {
        &self.meta
    }

    fn settings_schema(&self) -> SettingsSchema {
        SettingsSchema::new(vec![SPEED_SETTING.into(), IDLE_SPIN_SETTING.into()])
    }

    fn prepare(
        &mut self,
        list: &ListView,
        settings: &PickerSettings,
        viewport: Viewport,
        assets: &mut Assets,
    ) -> Result<(), PickerError> {
        self.meta.accepts(list.len())?;
        self.speed_level = settings.int(&SPEED_SETTING);
        self.idle_spin = settings.bool(&IDLE_SPIN_SETTING);
        self.scene = build_scene(list, viewport, assets, self.overlays.clone());
        Ok(())
    }

    fn render_idle(&self, frame: &mut Frame, rest: f64, t: Seconds) {
        let theta = self.idle_rest(rest, t);
        render_wheel(&self.scene, frame, theta, 0.0, None);
    }

    fn idle_animates(&self) -> bool {
        self.idle_spin && !self.scene.slices.is_empty()
    }

    fn idle_rest(&self, rest: f64, t: Seconds) -> f64 {
        if self.idle_animates() && t.is_finite() && t > 0.0 { rest + IDLE_OMEGA * t } else { rest }
    }

    fn on_pointer(&mut self, event: &PointerEvent, rest: f64) -> Gesture {
        let geom = WheelGeometry::from_viewport(event.viewport);
        let dx = event.position.x - geom.center.x;
        let dy = event.position.y - geom.center.y;
        let dist = dx.hypot(dy);
        let angle = if dist.is_finite() && dist >= DRAG_MIN_RADIUS_PX { Some(dy.atan2(dx)) } else { None };

        match event.phase {
            PointerPhase::Down => {
                if dist.is_finite()
                    && dist >= DRAG_MIN_RADIUS_PX
                    && dist <= geom.radius * 1.15
                    && let Some(a) = angle
                {
                    let mut samples = VecDeque::with_capacity(8);
                    samples.push_back(DragSample { t: event.t, delta: 0.0 });
                    self.drag = Some(DragState { last_angle: a, samples });
                } else {
                    self.drag = None;
                }
                Gesture::None
            }
            PointerPhase::Move => {
                let Some(drag) = &mut self.drag else {
                    return Gesture::None;
                };
                let Some(a) = angle else {
                    return Gesture::None;
                };
                let delta = shortest_angle_diff(drag.last_angle, a);
                drag.last_angle = a;
                push_sample(&mut drag.samples, event.t, delta);
                let new_rest = rest + delta;
                if new_rest.is_finite() && delta != 0.0 { Gesture::Drag { rest: new_rest } } else { Gesture::None }
            }
            PointerPhase::Up => {
                let Some(mut drag) = self.drag.take() else {
                    return Gesture::None;
                };
                let delta = match angle {
                    Some(a) => {
                        let d = shortest_angle_diff(drag.last_angle, a);
                        push_sample(&mut drag.samples, event.t, d);
                        d
                    }
                    None => 0.0,
                };
                let new_rest = if (rest + delta).is_finite() { rest + delta } else { rest };
                if let Some(omega) = estimate_omega(&drag.samples, event.t)
                    && omega.abs() >= FLING_MIN_OMEGA
                {
                    return Gesture::Fling { rest: new_rest, omega: omega.clamp(-FLING_MAX_OMEGA, FLING_MAX_OMEGA) };
                }
                if delta != 0.0 && new_rest != rest { Gesture::Drag { rest: new_rest } } else { Gesture::None }
            }
            PointerPhase::Cancel => {
                self.drag = None;
                Gesture::None
            }
        }
    }

    fn entry_at(&self, position: Point, viewport: Viewport, rest: f64, t: Seconds) -> Option<EntryId> {
        let theta = self.idle_rest(rest, t);
        entry_at_point(&self.scene.slices, position, viewport, theta)
    }

    fn choreograph(&self, outcome: &Outcome, request: &SpinRequest, rng: &mut CosmeticRng) -> Box<dyn Choreography> {
        Box::new(WheelChoreography::plan(self.scene.clone(), outcome, request, self.speed_level, rng))
    }
}

fn shortest_angle_diff(from: f64, to: f64) -> f64 {
    let mut d = (to - from).rem_euclid(TAU);
    if d > PI {
        d -= TAU;
    }
    d
}

fn push_sample(samples: &mut VecDeque<DragSample>, t: Seconds, delta: f64) {
    if !t.is_finite() || !delta.is_finite() {
        return;
    }
    samples.push_back(DragSample { t, delta });
    while let Some(front) = samples.front() {
        if t - front.t > VELOCITY_WINDOW && samples.len() > 2 {
            samples.pop_front();
        } else {
            break;
        }
    }
}

fn estimate_omega(samples: &VecDeque<DragSample>, now: Seconds) -> Option<f64> {
    let first = samples.front()?;
    let dt = now - first.t;
    if !dt.is_finite() || dt <= 1e-4 {
        return None;
    }
    let total_delta: f64 = samples.iter().map(|s| s.delta).sum();
    let omega = total_delta / dt;
    omega.is_finite().then_some(omega)
}
