//! CPU fallback rasterizer (`vello_cpu 0.4.0`) replaying `sorte_pickers::Frame` into a
//! premultiplied RGBA8 buffer.

use std::fmt;
use std::time::Instant;

use kurbo::Affine;
use sorte_pickers::{Cmd, Frame};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::{
    Glyph, PixelFormat, PixmapMut, RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources, TargetInit,
};

/// Performance counters from one CPU rasterization pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuRenderStats {
    /// Time spent encoding commands into the `vello_cpu` scene (ms).
    pub record_ms: f64,
    /// Time spent flushing spans (ms).
    pub flush_ms: f64,
    /// Time spent rasterizing pixels (ms).
    pub render_ms: f64,
    /// Glyph runs rejected by `vello_cpu`.
    pub skipped_glyph_runs: usize,
}

/// CPU software stage using `vello_cpu` multithreaded rasterization.
pub struct CpuStage {
    ctx: RenderContext,
    resources: Resources,
    size: (u16, u16),
}

impl fmt::Debug for CpuStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CpuStage").field("size", &self.size).finish_non_exhaustive()
    }
}

impl CpuStage {
    /// Creates a new CPU rasterizer sized for `width` x `height` pixels with `num_threads` workers (`0` = single-threaded).
    pub fn new(width: u32, height: u32, num_threads: u16) -> Self {
        let w = width.clamp(1, u32::from(u16::MAX)) as u16;
        let h = height.clamp(1, u32::from(u16::MAX)) as u16;
        let settings = RenderSettings { num_threads, ..Default::default() };
        let ctx = RenderContext::new_with(w, h, settings);
        Self { ctx, resources: Resources::new(), size: (w, h) }
    }

    /// Replays `frame.moving` then `frame.top` into premultiplied RGBA8 `dst_rgba8` (`w * h * 4` bytes).
    pub fn render_into_rgba8(&mut self, frame: &Frame, dst_rgba8: &mut [u8]) -> CpuRenderStats {
        let w = frame.width.clamp(1, u32::from(u16::MAX)) as u16;
        let h = frame.height.clamp(1, u32::from(u16::MAX)) as u16;
        if self.size != (w, h) {
            self.ctx.reset_and_resize(w, h);
            self.size = (w, h);
        } else {
            self.ctx.reset();
        }

        let t_rec = Instant::now();
        let mut skipped = 0_usize;
        encode_cpu_cmds(&mut self.ctx, &mut self.resources, frame.moving.cmds(), Affine::IDENTITY, &mut skipped);
        encode_cpu_cmds(&mut self.ctx, &mut self.resources, frame.top.cmds(), Affine::IDENTITY, &mut skipped);
        let record_ms = t_rec.elapsed().as_secs_f64() * 1000.0;

        let t_flush = Instant::now();
        self.ctx.flush();
        let flush_ms = t_flush.elapsed().as_secs_f64() * 1000.0;

        let t_rend = Instant::now();
        let rgba = frame.background.to_rgba8();
        let bg = AlphaColor::<Srgb>::from_rgba8(rgba.r, rgba.g, rgba.b, rgba.a);
        let pixmap = PixmapMut::new(w, h, dst_rgba8).expect("dst_rgba8 length matches w * h * 4 bytes");
        self.ctx.render_with(
            pixmap,
            &mut self.resources,
            RasterizerSettings {
                render_mode: RenderMode::OptimizeSpeed,
                target_init: TargetInit::Clear(bg),
                pixel_format: PixelFormat::Rgba8,
                offset: (0, 0),
            },
        );
        let render_ms = t_rend.elapsed().as_secs_f64() * 1000.0;

        CpuRenderStats { record_ms, flush_ms, render_ms, skipped_glyph_runs: skipped }
    }
}

fn encode_cpu_cmds(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    cmds: &[Cmd],
    parent_xf: Affine,
    skipped: &mut usize,
) {
    for cmd in cmds {
        match cmd {
            Cmd::Fill { path, transform, color } => {
                ctx.set_transform(parent_xf * *transform);
                ctx.set_paint(*color);
                ctx.fill_path(path.as_ref());
            }
            Cmd::Stroke { path, transform, style, color } => {
                ctx.set_transform(parent_xf * *transform);
                ctx.set_stroke(style.as_ref().clone());
                ctx.set_paint(*color);
                ctx.stroke_path(path.as_ref());
            }
            Cmd::Glyphs { run, transform, color } => {
                ctx.set_transform(parent_xf * *transform);
                ctx.set_paint(*color);
                let mut builder = ctx.glyph_run(resources, &run.font).font_size(run.font_size).hint(false);
                if !run.normalized_coords.is_empty() {
                    builder = builder.normalized_coords(&run.normalized_coords);
                }
                if builder.fill_glyphs(run.glyphs.iter().map(|g| Glyph { id: g.id, x: g.x, y: g.y })).is_err() {
                    *skipped += 1;
                }
            }
            Cmd::Picture { picture, transform } => {
                encode_cpu_cmds(ctx, resources, picture.cmds(), parent_xf * *transform, skipped);
            }
        }
    }
}
