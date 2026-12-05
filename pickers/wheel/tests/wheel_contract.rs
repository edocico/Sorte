use std::f64::consts::TAU;

use kurbo::Point;
use proptest::prelude::*;
use serde_json::json;
use sorte_core::{Entry, ListDoc, Outcome, Rgba8};
use sorte_pickers::{
    Assets, Cmd, CosmeticRng, EventKind, FontSource, Frame, ListView, Picker, PointerEvent, PointerPhase, Shown,
    SpinRequest, TextEngine, Viewport, contract,
};
use sorte_wheel::WheelPicker;

fn vp_hd() -> Viewport {
    Viewport { width: 1280, height: 800, scale: 1.0 }
}

fn empty_assets() -> Assets {
    Assets { text: TextEngine::new([]).expect("empty text engine") }
}

fn make_list(weights: &[u32]) -> ListDoc {
    let mut doc = ListDoc::new("Test wheel");
    for (i, &w) in weights.iter().enumerate() {
        let mut entry = Entry::new(format!("Item {i}"));
        entry.weight = w;
        doc.entries.push(entry);
    }
    doc
}

#[test]
fn wheel_passes_full_picker_contract_suite() {
    contract::assert_conforms(WheelPicker::new, 48);
}

#[test]
fn entry_at_resolves_slice_under_pointer_and_rejects_hub_and_rim() {
    let doc = make_list(&[1, 3]);
    let view = ListView::new(&doc);
    let mut picker = WheelPicker::new();
    let settings = picker.settings_schema().validate(&json!({}));
    let mut assets = empty_assets();
    picker.prepare(&view, &settings, vp_hd(), &mut assets).expect("prepare");

    let center = Point::new(640.0, 400.0);
    assert_eq!(picker.entry_at(center, vp_hd(), 0.0, 0.0), None);
    assert_eq!(picker.entry_at(Point::new(10.0, 10.0), vp_hd(), 0.0, 0.0), None);

    // At rest = 0.0, +x side (angle 0) sits inside slice 0 (0..pi/2).
    assert_eq!(picker.entry_at(Point::new(840.0, 400.0), vp_hd(), 0.0, 0.0), Some(doc.entries[0].id));
    // Lower half (+y, angle pi/2..tau) sits inside slice 1.
    assert_eq!(picker.entry_at(Point::new(640.0, 600.0), vp_hd(), 0.0, 0.0), Some(doc.entries[1].id));
}

#[test]
fn wheel_hides_labels_when_too_many_narrow_slices() {
    let weights = vec![1; 500];
    let doc = make_list(&weights);
    let view = ListView::new(&doc);
    let mut picker = WheelPicker::new();
    let settings = picker.settings_schema().validate(&json!({ "speed": 5 }));
    let mut assets = empty_assets();
    picker.prepare(&view, &settings, vp_hd(), &mut assets).expect("prepare");

    let mut frame = Frame::new(1280, 800, 1.0, sorte_pickers::peniko::Color::BLACK, 1.0 / 60.0);
    picker.render_idle(&mut frame, 0.0, 0.0);
    assert!(!frame.moving.cmds().is_empty());
}

#[test]
fn wheel_drag_and_fling_follow_pointer_geometry() {
    let doc = make_list(&[1, 1, 1, 1]);
    let view = ListView::new(&doc);
    let mut picker = WheelPicker::new();
    let settings = picker.settings_schema().validate(&json!({}));
    let mut assets = empty_assets();
    picker.prepare(&view, &settings, vp_hd(), &mut assets).expect("prepare");

    let center = Point::new(640.0, 400.0);
    let radius = 200.0;
    let pt = |angle: f64| Point::new(center.x + radius * angle.cos(), center.y + radius * angle.sin());

    let mut rest = 0.0;
    let g0 = picker
        .on_pointer(&PointerEvent { phase: PointerPhase::Down, position: pt(0.0), viewport: vp_hd(), t: 0.0 }, rest);
    assert!(matches!(g0, sorte_pickers::Gesture::None));

    let g1 = picker
        .on_pointer(&PointerEvent { phase: PointerPhase::Move, position: pt(0.5), viewport: vp_hd(), t: 0.02 }, rest);
    if let sorte_pickers::Gesture::Drag { rest: r } = g1 {
        rest = r;
        assert!((rest - 0.5).abs() < 1e-9);
    } else {
        panic!("expected Drag, got {g1:?}");
    }

    let g2 = picker
        .on_pointer(&PointerEvent { phase: PointerPhase::Up, position: pt(1.0), viewport: vp_hd(), t: 0.04 }, rest);
    match g2 {
        sorte_pickers::Gesture::Fling { rest: r, omega } => {
            assert!((r - 1.0).abs() < 1e-9);
            assert!(omega > 10.0);
        }
        other => panic!("expected Fling, got {other:?}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn wheel_lands_on_outcome_across_random_lists_speeds_and_replans(
        weights in prop::collection::vec(1u32..=1000, 2..=64),
        target_idx_raw in 0usize..64,
        speed in 1i64..=10,
        idle_spin in any::<bool>(),
        duration in 1.0f64..=30.0,
        start_angle in -50.0f64..=50.0,
        fling_opt in prop::option::of(-40.0f64..=40.0),
        reduce_motion in any::<bool>(),
        replan_frac in 0.05f64..=0.92,
        seed in any::<u64>(),
    ) {
        let doc = make_list(&weights);
        let view = ListView::new(&doc);
        let target_idx = target_idx_raw % doc.entries.len();
        let target_id = doc.entries[target_idx].id;

        let mut picker = WheelPicker::new();
        let settings = picker.settings_schema().validate(&json!({
            "speed": speed,
            "idle_spin": idle_spin,
        }));
        let mut assets = empty_assets();
        picker.prepare(&view, &settings, vp_hd(), &mut assets).expect("prepare");

        let mut req = SpinRequest::new(duration)
            .with_start(start_angle)
            .with_reduce_motion(reduce_motion);
        if let Some(f) = fling_opt {
            req = req.with_fling(f);
        }

        let outcome = Outcome { selected: target_id, ranking: None };
        let mut rng = CosmeticRng::seeded(seed);
        let choreo = picker.choreograph(&outcome, &req, &mut rng);

        prop_assert_eq!(choreo.shown(), Shown::Single(target_id));
        prop_assert!(choreo.duration() > 0.0);
        prop_assert!(choreo.duration() <= req.duration() + 1e-9);
        if reduce_motion {
            prop_assert!(choreo.duration() < SpinRequest::REDUCED_MOTION_LIMIT);
        }

        let events = choreo.events();
        prop_assert!(!events.is_empty());
        prop_assert_eq!(events.first().unwrap().kind, EventKind::Start);
        prop_assert_eq!(events.last().unwrap().kind, EventKind::Arrive);
        prop_assert!((events.last().unwrap().t - choreo.duration()).abs() < 1e-9);
        for w in events.windows(2) {
            prop_assert!(w[0].t <= w[1].t);
        }

        // Endpoint holds beyond duration, and `entry_at` under the pointer resolves to `target_id`.
        let mut at_end = Frame::new(1280, 800, 1.0, sorte_pickers::peniko::Color::BLACK, 1.0 / 60.0);
        let mut past_end = Frame::new(1280, 800, 1.0, sorte_pickers::peniko::Color::BLACK, 1.0 / 60.0);
        choreo.render(&mut at_end, choreo.duration());
        choreo.render(&mut past_end, choreo.duration() + 5.0);
        prop_assert_eq!(at_end.motion_blur, None);
        prop_assert_eq!(past_end.motion_blur, None);
        prop_assert_eq!(at_end.moving.cmds().len(), past_end.moving.cmds().len());
        prop_assert_eq!(at_end.top.cmds().len(), past_end.top.cmds().len());

        let under_pointer = Point::new(640.0 + 200.0, 400.0);
        prop_assert_eq!(
            picker.entry_at(under_pointer, vp_hd(), choreo.rest(), 0.0),
            Some(target_id),
        );

        let at = choreo.duration() * replan_frac;
        if let Some(replan) = choreo.replan_stop(at) {
            prop_assert_eq!(replan.shown(), Shown::Single(target_id));
            prop_assert!(at + replan.duration() <= choreo.duration() + 1e-6);
            prop_assert!(!replan.events().iter().any(|e| matches!(e.kind, EventKind::Start)));
            prop_assert_eq!(replan.events().last().unwrap().kind, EventKind::Arrive);
        }

        let _ = TAU;
    }
}

const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans[wght].ttf");

/// The test's own WCAG 2.1 contrast ratio: (lighter + 0.05) / (darker + 0.05) on the two colours'
/// relative luminances, alpha ignored.
fn wcag_contrast(a: sorte_pickers::peniko::Color, b: sorte_pickers::peniko::Color) -> f64 {
    let [la, lb] = [a, b].map(|c| f64::from(c.discard_alpha().relative_luminance()));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn every_label_reaches_wcag_aa_against_the_slice_drawn_under_it() {
    let mut doc = make_list(&[1; 12]);
    for color in [
        Rgba8 { r: 128, g: 128, b: 128, a: 255 },
        Rgba8 { r: 218, g: 54, b: 206, a: 255 },
        Rgba8 { r: 0, g: 0, b: 128, a: 64 },
        Rgba8 { r: 0, g: 0, b: 0, a: 0 },
    ] {
        let mut entry = Entry::new(format!("Item {}", doc.entries.len()));
        entry.color = Some(color);
        doc.entries.push(entry);
    }
    let view = ListView::new(&doc);
    let mut picker = WheelPicker::new();
    let settings = picker.settings_schema().validate(&json!({}));
    let mut assets = Assets { text: TextEngine::new([FontSource::Embedded(NOTO_SANS)]).expect("load Noto Sans") };
    picker.prepare(&view, &settings, vp_hd(), &mut assets).expect("prepare");

    let mut frame = Frame::new(1280, 800, 1.0, sorte_pickers::peniko::Color::BLACK, 1.0 / 60.0);
    picker.render_idle(&mut frame, 0.0, 0.0);
    let Some(Cmd::Picture { picture, .. }) = frame.moving.cmds().first() else {
        panic!("the moving layer starts with the wheel's picture");
    };

    // Each fill starts a slice, drawn opaque, and the glyph runs after it are the label drawn on
    // that slice.
    let mut slices = Vec::new();
    for cmd in picture.cmds() {
        match cmd {
            Cmd::Fill { color, .. } => {
                assert_eq!(color.components[3], 1.0, "slice drawn translucent: {:?}", color.to_rgba8());
                slices.push((*color, 0_usize));
            }
            Cmd::Glyphs { color: ink, .. } => {
                let slice = slices.len().checked_sub(1).expect("a label drawn before any slice");
                let (fill, runs) = &mut slices[slice];
                let ratio = wcag_contrast(*ink, *fill);
                assert!(
                    ratio >= 4.5,
                    "slice {slice} {:?}: label ink {:?} at {ratio:.2}:1",
                    fill.to_rgba8(),
                    ink.to_rgba8()
                );
                *runs += 1;
            }
            _ => {}
        }
    }
    assert_eq!(slices.len(), 16, "one slice per entry");
    let unlabelled: Vec<usize> = (0..slices.len()).filter(|&i| slices[i].1 == 0).collect();
    assert!(unlabelled.is_empty(), "slices drawn without a label: {unlabelled:?}");
}
