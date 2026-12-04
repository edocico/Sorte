//! Wheel geometry, slice layout, static scene recording and idle/spin rendering.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use kurbo::{Affine, Arc as KurboArc, BezPath, Circle, PathEl, Point, Shape, Stroke, Vec2};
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
const DARK_INK: Color = Color::from_rgba8(18, 20, 26, 255);
const LIGHT_INK: Color = Color::from_rgba8(252, 253, 255, 255);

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
        return color;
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

/// High-contrast WCAG ink choice (dark ink vs light ink) for an sRGB background color.
fn contrast_ink(bg: Color) -> Color {
    let [r, g, b, _] = bg.components;
    let lum = 0.2126 * srgb_to_linear(f64::from(r))
        + 0.7152 * srgb_to_linear(f64::from(g))
        + 0.0722 * srgb_to_linear(f64::from(b));
    // Threshold (sqrt(1.05 * 0.05) - 0.05 ≈ 0.179) maximizes min contrast ratio cleanly.
    if lum > 0.22 { DARK_INK } else { LIGHT_INK }
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn wedge_path(radius: f64, start: f64, span: f64) -> BezPath {
    if span >= TAU - 1e-9 {
        return Circle::new(Point::ORIGIN, radius).to_path(0.05);
    }
    let mut path = BezPath::new();
    let arc = KurboArc::new(Point::ORIGIN, Vec2::new(radius, radius), start, span, 0.0);
    path.move_to(Point::ORIGIN);
    let mut first = true;
    for el in arc.append_iter(0.05) {
        if first {
            if let PathEl::MoveTo(pt) = el {
                path.line_to(pt);
            }
            first = false;
        } else {
            path.push(el);
        }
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
