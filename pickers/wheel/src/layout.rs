//! Wheel geometry, slice layout, static scene recording and idle/spin rendering.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use kurbo::{Affine, Arc as KurboArc, BezPath, Circle, Point, Shape, Stroke, Vec2};
use peniko::Color;
use sorte_core::EntryId;
use sorte_pickers::{Assets, DisplayList, Frame, ListView, Picture, TextStyle, Viewport};

/// Minimum font height (px) below which slice labels are omitted to keep narrow slices legible.
pub(crate) const MIN_LABEL_FONT_PX: f64 = 9.0;

/// Maximum number of slices for which radial divider strokes are drawn before strokes crowd slices.
const MAX_DIVIDER_SLICES: usize = 200;

/// Accessible, high-chroma default palette cycling cleanly for entries without custom colors.
const PALETTE: [Color; 10] = [
    Color::from_rgba8(230, 81, 60, 255),  // vermilion
    Color::from_rgba8(245, 166, 35, 255), // amber
    Color::from_rgba8(52, 168, 83, 255),  // emerald
    Color::from_rgba8(0, 150, 167, 255),  // teal
    Color::from_rgba8(47, 118, 224, 255), // cobalt
    Color::from_rgba8(136, 78, 206, 255), // violet
    Color::from_rgba8(219, 68, 132, 255), // magenta
    Color::from_rgba8(240, 113, 44, 255), // tangerine
    Color::from_rgba8(66, 184, 131, 255), // mint
    Color::from_rgba8(64, 148, 232, 255), // cerulean
];

const RIM_COLOR: Color = Color::from_rgba8(238, 241, 246, 255);
const HUB_OUTER_COLOR: Color = Color::from_rgba8(28, 32, 42, 255);
const HUB_INNER_COLOR: Color = Color::from_rgba8(242, 245, 250, 255);
const POINTER_FILL: Color = Color::from_rgba8(255, 214, 70, 255);
const POINTER_STROKE: Color = Color::from_rgba8(24, 26, 32, 255);
const DIVIDER_COLOR: Color = Color::from_rgba8(15, 18, 24, 90);
/// Label ink on light fills. Against any opaque fill, its contrast and [`LIGHT_INK`]'s multiply to
/// 21, so the higher of the two is at least sqrt(21) ≈ 4.58:1, above WCAG AA's 4.5:1 for text.
const DARK_INK: Color = Color::BLACK;
/// Label ink on dark fills.
const LIGHT_INK: Color = Color::WHITE;
/// What a translucent entry colour is flattened over: slices are drawn opaque, so the ink is chosen
/// against what is on screen, whatever the page.
const TRANSLUCENT_BASE: Color = Color::WHITE;

/// Normalized hub radius relative to the wheel radius; kept in sync between hit-testing and drawing.
pub(crate) const HUB_RATIO: f64 = 0.115;

/// Center and outer radius of the wheel in a given frame/pointer viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WheelGeometry {
    pub center: Point,
    pub radius: f64,
}

impl WheelGeometry {
    pub fn from_viewport(viewport: Viewport) -> Self {
        let size = viewport.size();
        let min_dim = size.width.min(size.height).max(1.0);
        let margin = (min_dim * 0.06).clamp(6.0, min_dim * 0.25);
        let radius = (min_dim * 0.5 - margin).max(8.0);
        let center = Point::new(size.width * 0.5, size.height * 0.5);
        Self { center, radius }
    }
}

/// One angular wedge on the unrotated wheel covering `[start, end)` inside `[0, TAU)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SliceArc {
    pub id: EntryId,
    pub start: f64,
    pub end: f64,
}

impl SliceArc {
    pub fn span(self) -> f64 {
        self.end - self.start
    }
}

/// Precomputed geometry and static artwork shared across idle frames and active choreographies.
#[derive(Clone, Debug)]
pub(crate) struct PreparedScene {
    pub slices: Arc<[SliceArc]>,
    pub wheel_picture: Arc<Picture>,
    pub prep_radius: f64,
    pub overlays: OverlayPaths,
}

/// Unit-radius overlay vector paths reused via `Arc` without allocating per frame.
#[derive(Clone, Debug)]
pub(crate) struct OverlayPaths {
    pub rim_annulus: Arc<BezPath>,
    pub hub_outer: Arc<BezPath>,
    pub hub_inner: Arc<BezPath>,
    pub pointer: Arc<BezPath>,
    pub pointer_stroke: Arc<Stroke>,
}

impl OverlayPaths {
    pub fn new() -> Self {
        let rim_annulus = Arc::new(annulus_path(1.028, 0.992));
        let hub_outer = Arc::new(Circle::new(Point::ORIGIN, HUB_RATIO).to_path(0.002));
        let hub_inner = Arc::new(Circle::new(Point::ORIGIN, HUB_RATIO * 0.58).to_path(0.002));
        // Pointer tip points left (-x) into the wheel rim; pivot sits at local (0, 0).
        let mut pointer = BezPath::new();
        pointer.move_to((-0.115, 0.0));
        pointer.line_to((0.032, -0.048));
        pointer.line_to((0.055, -0.020));
        pointer.line_to((0.055, 0.020));
        pointer.line_to((0.032, 0.048));
        pointer.close_path();

        Self {
            rim_annulus,
            hub_outer,
            hub_inner,
            pointer: Arc::new(pointer),
            pointer_stroke: Arc::new(Stroke::new(0.012)),
        }
    }
}

impl Default for PreparedScene {
    fn default() -> Self {
        Self {
            slices: Arc::from([]),
            wheel_picture: Picture::new(DisplayList::default()),
            prep_radius: 1.0,
            overlays: OverlayPaths::new(),
        }
    }
}

/// Builds the static wheel scene from `list`, `viewport` and `assets`.
pub(crate) fn build_scene(
    list: &ListView,
    viewport: Viewport,
    assets: &mut Assets,
    overlays: OverlayPaths,
) -> PreparedScene {
    let entries = list.entries();
    let total_weight = list.total_weight().max(1) as f64;
    let prep_radius = WheelGeometry::from_viewport(viewport).radius;

    let mut slices = Vec::with_capacity(entries.len());
    let mut wheel_list = DisplayList::default();
    let mut start = 0.0_f64;

    for (i, entry) in entries.iter().enumerate() {
        let end = if i + 1 == entries.len() { TAU } else { start + TAU * (f64::from(entry.weight) / total_weight) };
        let span = (end - start).max(0.0);
        slices.push(SliceArc { id: entry.id, start, end });

        let fill_color = slice_color(entry.color, i, entries.len());
        let wedge = wedge_path(prep_radius, start, span);
        wheel_list.fill(wedge, Affine::IDENTITY, fill_color);

        draw_radial_label(&entry.text, start, end, prep_radius, fill_color, assets, &mut wheel_list);
        start = end;
    }

    if entries.len() <= MAX_DIVIDER_SLICES && entries.len() >= 2 {
        let stroke = Arc::new(Stroke::new((prep_radius * 0.0045).clamp(0.6, 1.8)));
        for slice in &slices {
            let mut ray = BezPath::new();
            ray.move_to((0.0, 0.0));
            ray.line_to((prep_radius * slice.start.cos(), prep_radius * slice.start.sin()));
            wheel_list.stroke(ray, Affine::IDENTITY, stroke.clone(), DIVIDER_COLOR);
        }
    }

    PreparedScene { slices: Arc::from(slices), wheel_picture: Picture::new(wheel_list), prep_radius, overlays }
}

/// Draws the wheel at wheel rotation `theta` (radians) and pointer deflection `deflection` (radians).
/// When `blur_omega` is `Some(omega)`, requests radial motion blur on the frame.
pub(crate) fn render_wheel(
    scene: &PreparedScene,
    frame: &mut Frame,
    theta: f64,
    deflection: f64,
    blur_omega: Option<f64>,
) {
    let geom = WheelGeometry::from_viewport(frame.viewport());
    let scale = if scene.prep_radius > 0.0 { geom.radius / scene.prep_radius } else { 1.0 };

    if !scene.slices.is_empty() {
        let moving_xf = Affine::translate(geom.center.to_vec2()) * Affine::rotate(theta) * Affine::scale(scale);
        frame.moving.picture(&scene.wheel_picture, moving_xf);

        if let Some(omega) = blur_omega {
            frame.request_motion_blur(geom.center, geom.radius, omega);
        }
    }

    let unit_xf = Affine::translate(geom.center.to_vec2()) * Affine::scale(geom.radius);
    frame.top.fill(scene.overlays.rim_annulus.clone(), unit_xf, RIM_COLOR);
    frame.top.fill(scene.overlays.hub_outer.clone(), unit_xf, HUB_OUTER_COLOR);
    frame.top.fill(scene.overlays.hub_inner.clone(), unit_xf, HUB_INNER_COLOR);

    let pointer_xf = Affine::translate((geom.center.x + geom.radius * 1.025, geom.center.y))
        * Affine::rotate(deflection)
        * Affine::scale(geom.radius);
    frame.top.fill(scene.overlays.pointer.clone(), pointer_xf, POINTER_FILL);
    frame.top.stroke(scene.overlays.pointer.clone(), pointer_xf, scene.overlays.pointer_stroke.clone(), POINTER_STROKE);
}

/// Looks up the slice containing `local_angle` (in unrotated wheel coordinates).
pub(crate) fn slice_at_local(slices: &[SliceArc], local_angle: f64) -> Option<EntryId> {
    if slices.is_empty() {
        return None;
    }
    let a = local_angle.rem_euclid(TAU);
    let idx = slices.partition_point(|s| s.start <= a).saturating_sub(1).min(slices.len() - 1);
    Some(slices[idx].id)
}

/// Unrotated wheel angle sitting directly under the fixed pointer at screen angle `0` for rotation `theta`.
pub(crate) fn pointer_local_angle(theta: f64) -> f64 {
    (-theta).rem_euclid(TAU)
}

/// Returns the entry visually under `position` when the wheel is at rotation `theta`, or `None`
/// outside the wheel rim or inside the center hub.
pub(crate) fn entry_at_point(slices: &[SliceArc], position: Point, viewport: Viewport, theta: f64) -> Option<EntryId> {
    if slices.is_empty() {
        return None;
    }
    let geom = WheelGeometry::from_viewport(viewport);
    let dx = position.x - geom.center.x;
    let dy = position.y - geom.center.y;
    let dist = dx.hypot(dy);
    let inner = geom.radius * HUB_RATIO;
    if !dist.is_finite() || dist <= inner || dist > geom.radius {
        return None;
    }
    let screen_angle = dy.atan2(dx).rem_euclid(TAU);
    let local_angle = (screen_angle - theta).rem_euclid(TAU);
    slice_at_local(slices, local_angle)
}

fn slice_color(explicit: Option<Color>, index: usize, count: usize) -> Color {
    if let Some(color) = explicit {
        return flatten_over(color, TRANSLUCENT_BASE);
    }
    let len = PALETTE.len();
    let mut slot = index % len;
    // Avoid giving the last slice the exact same default palette color as slice 0 at the seam.
    if index + 1 == count && count > 2 && slot == 0 {
        slot = len / 2;
    }
    PALETTE[slot]
}

fn draw_radial_label(
    text: &str,
    start: f64,
    end: f64,
    radius: f64,
    bg: Color,
    assets: &mut Assets,
    out: &mut DisplayList,
) {
    let span = end - start;
    if span <= 0.0 || radius < 40.0 || text.is_empty() {
        return;
    }
    let mid = 0.5 * (start + end);
    let chord_mid = if span >= PI { radius * 0.55 } else { 2.0 * (radius * 0.56) * (span * 0.5).sin() };
    let font_size = (radius * 0.082).clamp(MIN_LABEL_FONT_PX, 26.0).min(chord_mid * 0.55);
    if font_size < MIN_LABEL_FONT_PX {
        return;
    }

    let inner_r = radius * 0.24;
    let outer_r = radius * 0.90;
    let max_width = (outer_r - inner_r).max(0.0) as f32;
    let Some(line) = assets.text.line_fitting(text, font_size as f32, TextStyle::Label, max_width) else {
        return;
    };

    let ink = contrast_ink(bg);
    let x_start = (radius * 0.58 - f64::from(line.width) * 0.5).clamp(inner_r, outer_r - f64::from(line.width));
    let baseline_y = f64::from(line.ascent - line.descent) * 0.5;
    let label_xf = Affine::rotate(mid) * Affine::translate((x_start, baseline_y));

    for run in &line.runs {
        out.glyphs(run, label_xf, ink);
    }
}

/// The label ink with the higher WCAG contrast against the opaque bg; a tie goes to light ink.
fn contrast_ink(bg: Color) -> Color {
    if contrast_ratio(bg, DARK_INK) > contrast_ratio(bg, LIGHT_INK) { DARK_INK } else { LIGHT_INK }
}

/// WCAG 2.1 contrast ratio of two colours' sRGB components, 1..=21; alpha ignored.
fn contrast_ratio(a: Color, b: Color) -> f64 {
    let [la, lb] = [a, b].map(|c| f64::from(c.discard_alpha().relative_luminance()));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fill` composited source-over onto the opaque `base` in gamma-encoded sRGB, as the renderers
/// blend, returned with alpha 1.0; an opaque `fill` comes back bit-identical.
fn flatten_over(fill: Color, base: Color) -> Color {
    let [r, g, b, a] = fill.components;
    let [kr, kg, kb, _] = base.components;
    let over = |c: f32, k: f32| c * a + k * (1.0 - a);
    Color::new([over(r, kr), over(g, kg), over(b, kb), 1.0])
}

fn wedge_path(radius: f64, start: f64, span: f64) -> BezPath {
    if span >= TAU - 1e-9 {
        return Circle::new(Point::ORIGIN, radius).to_path(0.05);
    }
    let mut path = BezPath::new();
    let arc = KurboArc::new(Point::ORIGIN, Vec2::new(radius, radius), start, span, 0.0);
    path.move_to(Point::ORIGIN);
    path.line_to(Point::new(radius * start.cos(), radius * start.sin()));
    for el in arc.append_iter(0.05) {
        path.push(el);
    }
    path.close_path();
    path
}

fn annulus_path(outer_r: f64, inner_r: f64) -> BezPath {
    let mut path = Circle::new(Point::ORIGIN, outer_r).to_path(0.002);
    let inner = Circle::new(Point::ORIGIN, inner_r).to_path(0.002).reverse_subpaths();
    for el in inner.elements() {
        path.push(*el);
    }
    path
}

#[cfg(test)]
mod tests {
    use peniko::color::Rgba8;
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn contrast_ratio_matches_wcag_reference_values() {
        assert!((contrast_ratio(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-4);
        assert!((contrast_ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 1e-4);
        // WebAIM's published values: #767676 is the lightest grey that passes AA on white.
        let on_white = |grey: u8| contrast_ratio(Color::from_rgb8(grey, grey, grey), Color::WHITE);
        assert!((on_white(0x76) - 4.54).abs() < 0.005, "#767676 on white: {:.4}:1", on_white(0x76));
        assert!((on_white(0x77) - 4.48).abs() < 0.005, "#777777 on white: {:.4}:1", on_white(0x77));
    }

    #[test]
    fn every_default_palette_colour_gets_a_label_ink_of_at_least_4_5_to_1() {
        for (i, &fill) in PALETTE.iter().enumerate() {
            let ratio = contrast_ratio(contrast_ink(fill), fill);
            assert!(ratio >= 4.5, "palette[{i}] {:?}: {ratio:.2}:1", fill.to_rgba8());
        }
    }

    #[test]
    fn colours_the_old_threshold_failed_get_a_readable_ink() {
        // Under the old rule (off-black or off-white ink, switched at a luminance of 0.22) a mid
        // grey got 3.88:1, and this magenta 3.82:1, the lowest over all of sRGB.
        for fill in [Color::from_rgb8(128, 128, 128), Color::from_rgb8(218, 54, 206)] {
            let ratio = contrast_ratio(contrast_ink(fill), fill);
            assert!(ratio >= 4.5, "{:?}: {ratio:.2}:1", fill.to_rgba8());
        }
    }

    proptest! {
        #[test]
        fn the_label_ink_is_black_or_white_whichever_contrasts_more(rgb in any::<[u8; 3]>()) {
            let [r, g, b] = rgb;
            let fill = Color::from_rgb8(r, g, b);
            let ink = contrast_ink(fill);
            prop_assert!(ink == Color::BLACK || ink == Color::WHITE, "ink {:?} on {:?}", ink.to_rgba8(), rgb);
            let other = if ink == Color::BLACK { Color::WHITE } else { Color::BLACK };
            let ratio = contrast_ratio(ink, fill);
            prop_assert!(ratio >= 4.5, "{:?} on {:?}: {ratio:.2}:1", ink.to_rgba8(), rgb);
            prop_assert!(ratio >= contrast_ratio(other, fill), "the other ink contrasts more on {:?}", rgb);
        }
    }

    #[test]
    fn translucent_entry_colours_are_flattened_over_white_and_inked_against_the_result() {
        let navy = slice_color(Some(Color::from_rgba8(0, 0, 128, 64)), 0, 3);
        assert_eq!(navy.to_rgba8(), Rgba8 { r: 191, g: 191, b: 223, a: 255 });
        // Black reaches 11.7:1 on the flattened navy. The raw navy would have taken white, which
        // reaches 1.8:1 on what is drawn.
        assert_eq!(contrast_ink(navy), Color::BLACK, "ink on {:?}", navy.to_rgba8());
        let clear = slice_color(Some(Color::from_rgba8(0, 0, 0, 0)), 0, 3);
        assert_eq!(clear.to_rgba8(), Rgba8 { r: 255, g: 255, b: 255, a: 255 });
        let cobalt = Color::from_rgb8(47, 118, 224);
        assert_eq!(slice_color(Some(cobalt), 0, 3), cobalt, "an opaque entry colour is drawn as it is");
    }
}
