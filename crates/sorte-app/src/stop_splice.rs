//! Splice between an active draw choreography and its manual-stop replan one lead ahead.

use sorte_anim::Seconds;
use sorte_pickers::{Choreography, EventKind, Frame, Shown, TimedEvent};

/// Runs the original choreography up to `at`, then switches seamlessly to `replan`.
pub(crate) struct StopSplice {
    draw: Box<dyn Choreography>,
    at: Seconds,
    replan: Box<dyn Choreography>,
    events: Vec<TimedEvent>,
    keep: usize,
}

impl StopSplice {
    /// Plans a manual stop splice starting at `at` seconds into `draw`.
    /// Returns `Err(draw)` if `draw` declines to replan at `at`.
    pub(crate) fn try_new(draw: Box<dyn Choreography>, at: Seconds) -> Result<Self, Box<dyn Choreography>> {
        let Some(replan) = draw.replan_stop(at) else {
            return Err(draw);
        };
        let draw_events = draw.events();
        let mut keep = draw_events.partition_point(|e| e.t < at);
        if keep == 0 && draw_events.first().is_some_and(|e| matches!(e.kind, EventKind::Start)) {
            keep = 1;
        }
        let replan_events = replan.events();
        let mut events = Vec::with_capacity(keep + replan_events.len());
        events.extend_from_slice(&draw_events[..keep]);
        events.extend(replan_events.iter().map(|ev| TimedEvent { t: at + ev.t, kind: ev.kind }));
        Ok(Self { draw, at, replan, events, keep })
    }

    /// Time offset along the choreography where control switches to the replan.
    pub(crate) fn at(&self) -> Seconds {
        self.at
    }

    /// Number of leading events preserved from `draw` before the replanned tail begins.
    pub(crate) fn keep(&self) -> usize {
        self.keep
    }
}

impl Choreography for StopSplice {
    fn duration(&self) -> Seconds {
        self.at + self.replan.duration()
    }

    fn render(&self, frame: &mut Frame, t: Seconds) {
        if t < self.at {
            self.draw.render(frame, t);
        } else {
            self.replan.render(frame, t - self.at);
        }
    }

    fn events(&self) -> &[TimedEvent] {
        &self.events
    }

    fn rest(&self) -> f64 {
        self.replan.rest()
    }

    fn shown(&self) -> Shown {
        self.replan.shown()
    }

    fn replan_stop(&self, at: Seconds) -> Option<Box<dyn Choreography>> {
        if at < self.at { None } else { self.replan.replan_stop(at - self.at) }
    }
}

#[cfg(test)]
mod tests {
    use sorte_core::EntryId;
    use sorte_pickers::kurbo::Point;
    use sorte_pickers::peniko::Color;

    use super::*;

    struct Probe {
        tag: f64,
        duration: Seconds,
        events: Vec<TimedEvent>,
        shown: EntryId,
        allow_replan: bool,
    }

    impl Choreography for Probe {
        fn duration(&self) -> Seconds {
            self.duration
        }

        fn render(&self, frame: &mut Frame, t: Seconds) {
            frame.request_motion_blur(Point::ZERO, 1.0, self.tag + t.min(self.duration));
        }

        fn events(&self) -> &[TimedEvent] {
            &self.events
        }

        fn rest(&self) -> f64 {
            self.tag + self.duration
        }

        fn shown(&self) -> Shown {
            Shown::Single(self.shown)
        }

        fn replan_stop(&self, at: Seconds) -> Option<Box<dyn Choreography>> {
            if !self.allow_replan || at >= self.duration {
                return None;
            }
            Some(Box::new(Self {
                tag: 100.0,
                duration: 0.6,
                events: vec![
                    TimedEvent { t: 0.05, kind: EventKind::Tick { strength: 0.5 } },
                    TimedEvent { t: 0.6, kind: EventKind::Arrive },
                ],
                shown: self.shown,
                allow_replan: true,
            }))
        }
    }

    fn draw_probe() -> Box<dyn Choreography> {
        Box::new(Probe {
            tag: 0.0,
            duration: 2.0,
            events: vec![
                TimedEvent { t: 0.0, kind: EventKind::Start },
                TimedEvent { t: 0.1, kind: EventKind::Tick { strength: 0.5 } },
                TimedEvent { t: 0.3, kind: EventKind::Tick { strength: 0.5 } },
                TimedEvent { t: 0.5, kind: EventKind::Tick { strength: 0.5 } },
                TimedEvent { t: 2.0, kind: EventKind::Arrive },
            ],
            shown: EntryId::random(),
            allow_replan: true,
        })
    }

    fn test_frame() -> Frame {
        Frame::new(100, 100, 1.0, Color::BLACK, 1.0 / 60.0)
    }

    #[test]
    fn a_splice_draws_the_draw_before_the_switch_and_the_replan_after() {
        let Ok(splice) = StopSplice::try_new(draw_probe(), 0.4) else {
            panic!("expected splice");
        };
        assert!((splice.duration() - 1.0).abs() < 1e-9);
        assert!((splice.at() - 0.4).abs() < 1e-9);

        let mut f1 = test_frame();
        splice.render(&mut f1, 0.399);
        assert!((f1.motion_blur.unwrap().omega - 0.399).abs() < 1e-9);

        let mut f2 = test_frame();
        splice.render(&mut f2, 0.4);
        assert!((f2.motion_blur.unwrap().omega - 100.0).abs() < 1e-9);

        let mut f3 = test_frame();
        splice.render(&mut f3, 0.7);
        assert!((f3.motion_blur.unwrap().omega - 100.3).abs() < 1e-9);

        assert!((splice.rest() - 100.6).abs() < 1e-9);
    }

    #[test]
    fn a_splice_keeps_the_draws_events_before_the_switch_then_the_replan_shifted() {
        let Ok(splice) = StopSplice::try_new(draw_probe(), 0.4) else {
            panic!("expected splice");
        };
        assert_eq!(splice.keep(), 3);
        let events = splice.events();
        assert_eq!(events.len(), 5);
        assert_eq!(events[0].kind, EventKind::Start);
        assert!((events[0].t - 0.0).abs() < 1e-9);
        assert!((events[1].t - 0.1).abs() < 1e-9);
        assert!((events[2].t - 0.3).abs() < 1e-9);
        assert!((events[3].t - 0.45).abs() < 1e-9);
        assert_eq!(events[4].kind, EventKind::Arrive);
        assert!((events[4].t - 1.0).abs() < 1e-9);

        assert!(splice.replan_stop(0.3).is_none());
        assert!(splice.replan_stop(0.6).is_some());

        let Ok(at_zero) = StopSplice::try_new(draw_probe(), 0.0) else {
            panic!("expected zero splice");
        };
        assert_eq!(at_zero.keep(), 1);
        assert_eq!(at_zero.events()[0].kind, EventKind::Start);
        assert!((at_zero.events()[1].t - 0.05).abs() < 1e-9);
        assert!(matches!(at_zero.events()[1].kind, EventKind::Tick { .. }));

        let Err(returned) = StopSplice::try_new(draw_probe(), 2.5) else {
            panic!("expected Err for switch past duration");
        };
        assert!((returned.duration() - 2.0).abs() < 1e-9);
    }
}
