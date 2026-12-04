//! GPU stage rendering `sorte_pickers::Frame` via Vello 0.12 + rotational motion blur on `wgpu`.

use std::collections::{HashMap, VecDeque};
use std::fmt;

use kurbo::Affine;
use peniko::{Color, Fill};
use sorte_pickers::{Cmd, DisplayList, Frame};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

use crate::StageError;
use crate::blur::{SpinBlurParams, SpinBlurPass};

const RETIRE_FRAMES: u64 = 4;
const PICTURE_CACHE_LIMIT: usize = 32;

/// Tuning options for [`VelloStage`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageConfig {
    /// Whether rotational motion blur should run when requested by a `Frame`.
    pub allow_blur: bool,
    /// Maximum radial blur samples per pixel.
    pub blur_max_taps: u32,
    /// Target arc-length step in physical pixels between blur taps.
    pub blur_step_px: f32,
    /// Enable interleaved gradient noise jitter across blur samples.
    pub blur_jitter: bool,
}

impl Default for StageConfig {
    fn default() -> Self {
        Self { allow_blur: true, blur_max_taps: 64, blur_step_px: 1.0, blur_jitter: true }
    }
}

/// Output of a rendered frame from [`VelloStage::render_frame`].
#[derive(Clone, Debug)]
pub struct RenderOutput {
    /// Finished RGBA8 `wgpu::Texture` transitioned into `TextureUses::RESOURCE` for Slint import.
    pub texture: wgpu::Texture,
    /// Whether the rotational motion-blur pass ran on this frame.
    pub blur_active: bool,
}

/// Vello GPU renderer producing ping-ponged `Rgba8Unorm` textures safe for Slint 1.19 `#15033`.
pub struct VelloStage {
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: StageConfig,
    renderer: Renderer,
    blur_pass: SpinBlurPass,
    scene: Scene,
    overlay_scene: Scene,

    picture_cache: HashMap<u64, Scene>,
    picture_order: VecDeque<u64>,

    size: (u32, u32),
    tex_a: Option<wgpu::Texture>,
    view_a: Option<wgpu::TextureView>,
    tex_c: Option<wgpu::Texture>,
    view_c: Option<wgpu::TextureView>,
    tex_b: Option<[wgpu::Texture; 2]>,
    view_b: Option<[wgpu::TextureView; 2]>,
    spin_blur_bg: Option<wgpu::BindGroup>,
    active_slot: usize,

    frame_index: u64,
    retired: VecDeque<(u64, wgpu::Texture)>,
}

impl fmt::Debug for VelloStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VelloStage")
            .field("size", &self.size)
            .field("frame_index", &self.frame_index)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl VelloStage {
    /// Creates a GPU stage on an initialized `wgpu::Device` and `wgpu::Queue`.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, config: StageConfig) -> Result<Self, StageError> {
        let renderer = Renderer::new(
            &device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )
        .map_err(|e| StageError::VelloInit(e.to_string()))?;

        let blur_pass = SpinBlurPass::new(&device);
        Ok(Self {
            device,
            queue,
            config,
            renderer,
            blur_pass,
            scene: Scene::new(),
            overlay_scene: Scene::new(),
            picture_cache: HashMap::new(),
            picture_order: VecDeque::new(),
            size: (0, 0),
            tex_a: None,
            view_a: None,
            tex_c: None,
            view_c: None,
            tex_b: None,
            view_b: None,
            spin_blur_bg: None,
            active_slot: 0,
            frame_index: 0,
            retired: VecDeque::new(),
        })
    }

    /// Renders `frame` and returns an alternating `wgpu::Texture` ready for Slint import.
    pub fn render_frame(&mut self, frame: &Frame) -> Result<RenderOutput, StageError> {
        let w = frame.width.max(1);
        let h = frame.height.max(1);

        self.ensure_textures(w, h);
        self.active_slot ^= 1;
        let slot = self.active_slot;

        let blur_params = if self.config.allow_blur
            && let Some(mb) = frame.motion_blur
        {
            let dtheta = frame.blur_angle() as f32;
            let arc_px = mb.radius * f64::from(dtheta.abs());
            if arc_px >= 0.5 {
                Some((
                    SpinBlurParams {
                        center: [mb.center.x as f32, mb.center.y as f32],
                        dtheta,
                        step_px: self.config.blur_step_px.max(0.25),
                        inv_size: [1.0 / (w as f32), 1.0 / (h as f32)],
                        r_max: (mb.radius as f32) + 2.0,
                        n_max: self.config.blur_max_taps.max(1) as f32,
                        overlay_premul: 0,
                        use_ign_jitter: u32::from(self.config.blur_jitter),
                        pad0: 0,
                        pad1: 0,
                    },
                    (),
                ))
            } else {
                None
            }
        } else {
            None
        };

        let blur_active = blur_params.is_some();

        if let Some((params, ())) = blur_params {
            self.scene.reset();
            encode_display_list(
                &mut self.scene,
                &frame.moving,
                &mut self.picture_cache,
                &mut self.picture_order,
                Affine::IDENTITY,
            );
            let view_a = self.view_a.as_ref().expect("tex_a view");
            self.renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    &self.scene,
                    view_a,
                    &RenderParams {
                        base_color: frame.background,
                        width: w,
                        height: h,
                        antialiasing_method: AaConfig::Area,
                    },
                )
                .map_err(|e| StageError::VelloRender(e.to_string()))?;

            self.overlay_scene.reset();
            encode_display_list(
                &mut self.overlay_scene,
                &frame.top,
                &mut self.picture_cache,
                &mut self.picture_order,
                Affine::IDENTITY,
            );
            let view_c = self.view_c.as_ref().expect("tex_c view");
            self.renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    &self.overlay_scene,
                    view_c,
                    &RenderParams {
                        base_color: Color::TRANSPARENT,
                        width: w,
                        height: h,
                        antialiasing_method: AaConfig::Area,
                    },
                )
                .map_err(|e| StageError::VelloRender(e.to_string()))?;

            let mut encoder =
                self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("sorte-stage-blur") });
            let bg = self.spin_blur_bg.as_ref().expect("spin_blur_bg");
            let dst_view = &self.view_b.as_ref().expect("tex_b views")[slot];
            self.blur_pass.encode(&self.queue, &mut encoder, bg, dst_view, params);

            let tex_b = &self.tex_b.as_ref().expect("tex_b")[slot];
            encoder.transition_resources(
                std::iter::empty(),
                std::iter::once(wgpu::TextureTransition {
                    texture: tex_b,
                    selector: None,
                    state: wgpu::TextureUses::RESOURCE,
                }),
            );
            self.queue.submit(Some(encoder.finish()));
        } else {
            self.scene.reset();
            encode_display_list(
                &mut self.scene,
                &frame.moving,
                &mut self.picture_cache,
                &mut self.picture_order,
                Affine::IDENTITY,
            );
            encode_display_list(
                &mut self.scene,
                &frame.top,
                &mut self.picture_cache,
                &mut self.picture_order,
                Affine::IDENTITY,
            );
            let dst_view = &self.view_b.as_ref().expect("tex_b views")[slot];
            self.renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    &self.scene,
                    dst_view,
                    &RenderParams {
                        base_color: frame.background,
                        width: w,
                        height: h,
                        antialiasing_method: AaConfig::Area,
                    },
                )
                .map_err(|e| StageError::VelloRender(e.to_string()))?;

            let tex_b = &self.tex_b.as_ref().expect("tex_b")[slot];
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("sorte-stage-transition") });
            encoder.transition_resources(
                std::iter::empty(),
                std::iter::once(wgpu::TextureTransition {
                    texture: tex_b,
                    selector: None,
                    state: wgpu::TextureUses::RESOURCE,
                }),
            );
            self.queue.submit(Some(encoder.finish()));
        }

        self.frame_index = self.frame_index.wrapping_add(1);
        while let Some(&(retire_at, _)) = self.retired.front() {
            if self.frame_index >= retire_at {
                self.retired.pop_front();
            } else {
                break;
            }
        }

        let texture = self.tex_b.as_ref().expect("tex_b")[slot].clone();
        Ok(RenderOutput { texture, blur_active })
    }

    fn ensure_textures(&mut self, w: u32, h: u32) {
        if self.size == (w, h) && self.tex_b.is_some() {
            return;
        }
        let retire_at = self.frame_index.saturating_add(RETIRE_FRAMES);
        if let Some(old_a) = self.tex_a.take() {
            self.retired.push_back((retire_at, old_a));
        }
        if let Some(old_c) = self.tex_c.take() {
            self.retired.push_back((retire_at, old_c));
        }
        if let Some([old_b0, old_b1]) = self.tex_b.take() {
            self.retired.push_back((retire_at, old_b0));
            self.retired.push_back((retire_at, old_b1));
        }

        let extent = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let tex_a = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sorte-stage-tex-a"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
        });
        let view_a = tex_a.create_view(&wgpu::TextureViewDescriptor::default());
        let view_a_srgb = tex_a.create_view(&wgpu::TextureViewDescriptor {
            label: Some("sorte-stage-tex-a-srgb"),
            format: Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
            ..Default::default()
        });

        let tex_c = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sorte-stage-tex-c"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let view_c = tex_c.create_view(&wgpu::TextureViewDescriptor::default());

        let make_tex_b = |label| {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };
        let (tex_b0, view_b0) = make_tex_b("sorte-stage-tex-b-0");
        let (tex_b1, view_b1) = make_tex_b("sorte-stage-tex-b-1");

        let spin_blur_bg = self.blur_pass.create_bind_group(&self.device, &view_a_srgb, &view_c);

        self.tex_a = Some(tex_a);
        self.view_a = Some(view_a);
        self.tex_c = Some(tex_c);
        self.view_c = Some(view_c);
        self.tex_b = Some([tex_b0, tex_b1]);
        self.view_b = Some([view_b0, view_b1]);
        self.spin_blur_bg = Some(spin_blur_bg);
        self.size = (w, h);
    }
}

fn encode_display_list(
    scene: &mut Scene,
    list: &DisplayList,
    cache: &mut HashMap<u64, Scene>,
    order: &mut VecDeque<u64>,
    parent_xf: Affine,
) {
    encode_cmds(scene, list.cmds(), cache, order, parent_xf);
}

fn encode_cmds(
    scene: &mut Scene,
    cmds: &[Cmd],
    cache: &mut HashMap<u64, Scene>,
    order: &mut VecDeque<u64>,
    parent_xf: Affine,
) {
    for cmd in cmds {
        match cmd {
            Cmd::Fill { path, transform, color } => {
                scene.fill(Fill::NonZero, parent_xf * *transform, *color, None, path.as_ref());
            }
            Cmd::Stroke { path, transform, style, color } => {
                scene.stroke(style.as_ref(), parent_xf * *transform, *color, None, path.as_ref());
            }
            Cmd::Glyphs { run, transform, color } => {
                scene
                    .draw_glyphs(&run.font)
                    .font_size(run.font_size)
                    .transform(parent_xf * *transform)
                    .normalized_coords(&run.normalized_coords)
                    .brush(*color)
                    .hint(false)
                    .draw(Fill::NonZero, run.glyphs.iter().map(|g| vello::Glyph { id: g.id, x: g.x, y: g.y }));
            }
            Cmd::Picture { picture, transform } => {
                let id = picture.id();
                if !cache.contains_key(&id) {
                    if cache.len() >= PICTURE_CACHE_LIMIT
                        && let Some(evicted) = order.pop_front()
                    {
                        cache.remove(&evicted);
                    }
                    let mut cached = Scene::new();
                    encode_uncached_cmds(&mut cached, picture.cmds());
                    cache.insert(id, cached);
                    order.push_back(id);
                }
                if let Some(cached) = cache.get(&id) {
                    scene.append(cached, Some(parent_xf * *transform));
                }
            }
        }
    }
}

fn encode_uncached_cmds(scene: &mut Scene, cmds: &[Cmd]) {
    for cmd in cmds {
        match cmd {
            Cmd::Fill { path, transform, color } => {
                scene.fill(Fill::NonZero, *transform, *color, None, path.as_ref());
            }
            Cmd::Stroke { path, transform, style, color } => {
                scene.stroke(style.as_ref(), *transform, *color, None, path.as_ref());
            }
            Cmd::Glyphs { run, transform, color } => {
                scene
                    .draw_glyphs(&run.font)
                    .font_size(run.font_size)
                    .transform(*transform)
                    .normalized_coords(&run.normalized_coords)
                    .brush(*color)
                    .hint(false)
                    .draw(Fill::NonZero, run.glyphs.iter().map(|g| vello::Glyph { id: g.id, x: g.x, y: g.y }));
            }
            Cmd::Picture { picture, transform } => {
                let mut inner = Scene::new();
                encode_uncached_cmds(&mut inner, picture.cmds());
                scene.append(&inner, Some(*transform));
            }
        }
    }
}
