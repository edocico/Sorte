//! Sorte desktop entry point: GPU/CPU stage initialization, Slint UI wiring, and render loop.
#![deny(unsafe_code)]
#![warn(missing_docs)]

mod controller;
mod fonts;
mod locale;
mod models;
mod notices;
mod registry;
mod stop_splice;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod ui_tests;
mod undo;

use std::cell::RefCell;
use std::env;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Context;
use chrono::Utc;
use kurbo::Point;
use slint::wgpu_30::WGPUConfiguration;
use slint::winit_030::WinitWindowAccessor;
#[cfg(not(target_os = "macos"))]
use slint::winit_030::{EventResult, winit::event::WindowEvent};
use slint::{
    BackendSelector, ComponentHandle, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode,
    VecModel,
};
#[cfg(target_os = "macos")]
use slint::{GraphicsAPI, RenderingState};
use sorte_audio::AudioController;
use sorte_core::{EntryId, ListId, ResultAction};
use sorte_pickers::{PointerEvent, PointerPhase, Viewport};
use sorte_stage::{CpuStage, GpuConfig, StageConfig, VelloStage, init_gpu};
use sorte_store::{IoChannel, Language, Store, ThemeMode};

use crate::controller::{AppController, ControllerInit, ListSeeds, PickerFieldKind, SpinBlock};
use crate::fonts::bundled_assets;
use crate::notices::{Notice, Reason, Warning};
use crate::registry::PickerRegistry;

mod slint_ui {
    #![allow(missing_docs, missing_debug_implementations, clippy::all)]
    slint::include_modules!();
}
use slint_ui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackendPreference {
    Auto,
    Cpu,
}

struct CliArgs {
    backend: BackendPreference,
    renderer: Option<String>,
    overlay: bool,
}

impl CliArgs {
    fn parse() -> Result<Self, String> {
        let mut backend = match env::var("SORTE_BACKEND").as_deref() {
            Ok("cpu") => BackendPreference::Cpu,
            _ => BackendPreference::Auto,
        };
        let mut renderer = None;
        let mut overlay = false;

        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-h" | "--help" => {
                    println!("Usage: sorte [--cpu] [--renderer skia|femtovg|software|skia-software] [--overlay]");
                    std::process::exit(0);
                }
                "--cpu" => backend = BackendPreference::Cpu,
                "--overlay" => overlay = true,
                "--renderer" => {
                    let val = args.next().ok_or_else(|| "--renderer requires a value".to_owned())?;
                    renderer = Some(match val.as_str() {
                        "skia" => "skia-wgpu".to_owned(),
                        "femtovg" => "femtovg-wgpu".to_owned(),
                        other => other.to_owned(),
                    });
                }
                other => return Err(format!("unknown option: {other}")),
            }
        }
        Ok(Self { backend, renderer, overlay })
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("sorte: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let cli = CliArgs::parse().map_err(anyhow::Error::msg)?;

    let use_gpu =
        cli.backend != BackendPreference::Cpu && !matches!(cli.renderer.as_deref(), Some("software" | "skia-software"));

    let mut gpu_active = false;
    let mut backend_badge = "vello-cpu";
    #[cfg(not(target_os = "macos"))]
    let stage_slot: Rc<RefCell<Option<VelloStage>>> = Rc::new(RefCell::new(None));

    if use_gpu {
        match init_gpu(&GpuConfig { allow_cpu_adapter: false }) {
            Ok(gpu) => {
                #[cfg(not(target_os = "macos"))]
                let vello_stage = match VelloStage::new(gpu.device.clone(), gpu.queue.clone(), StageConfig::default()) {
                    Ok(stage) => Some(stage),
                    Err(err) => {
                        eprintln!("VelloStage init failed ({err}); falling back to CPU renderer");
                        None
                    }
                };

                #[cfg(not(target_os = "macos"))]
                let can_try_gpu = vello_stage.is_some();
                #[cfg(target_os = "macos")]
                let can_try_gpu = true;

                if can_try_gpu {
                    let mut selector = BackendSelector::new().require_wgpu_30(WGPUConfiguration::Manual {
                        instance: gpu.instance,
                        adapter: gpu.adapter,
                        device: gpu.device,
                        queue: gpu.queue,
                    });
                    if let Some(ref name) = cli.renderer {
                        selector = selector.renderer_name(name.clone());
                    }
                    match selector.select() {
                        Ok(()) => {
                            gpu_active = true;
                            backend_badge = "vello-gpu";
                            #[cfg(not(target_os = "macos"))]
                            {
                                *stage_slot.borrow_mut() = vello_stage;
                            }
                        }
                        Err(err) => {
                            eprintln!("wgpu backend selection failed ({err}); falling back to CPU renderer");
                            select_cpu_backend(cli.renderer.as_deref())?;
                        }
                    }
                } else {
                    select_cpu_backend(cli.renderer.as_deref())?;
                }
            }
            Err(err) => {
                eprintln!("GPU unavailable ({err}); falling back to CPU renderer");
                select_cpu_backend(cli.renderer.as_deref())?;
            }
        }
    } else {
        select_cpu_backend(cli.renderer.as_deref())?;
    }

    let now_utc = Utc::now();
    let (store, dir_issue) = Store::open_or_default(now_utc).context("open Sorte store")?;
    let startup = store.load_at_startup(now_utc, dir_issue);
    let (audio, audio_err) =
        AudioController::new_best_effort(f64::from(startup.settings.audio_trim_ms), startup.settings.master_volume);
    if let Some(err) = audio_err {
        eprintln!("audio unavailable ({err}); continuing muted");
    }

    let os_lang = locale::os_language();
    let initial_lang = locale::resolve_language(startup.settings.language, os_lang);

    let assets = bundled_assets().context("load bundled fonts")?;
    let ui = MainWindow::new().context("create Slint MainWindow")?;
    let _ = slint::select_bundled_translation(initial_lang.bundle_name());
    let seeds = list_seeds(&ui);
    let wake_ui = ui.as_weak();
    let io = IoChannel::new(move || {
        let _ = wake_ui.upgrade_in_event_loop(|ui| ui.invoke_io_reports_ready());
    });
    let now = Instant::now();
    let mut ctrl = AppController::new(
        ControllerInit { store, startup, audio, assets, io, registry: PickerRegistry::default(), seeds },
        now,
    );
    ctrl.set_os_language(os_lang);
    if cli.overlay {
        ctrl.set_debug_overlay(true);
    }
    let ctrl = Rc::new(RefCell::new(ctrl));

    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    if let Some(ws) = ctrl.borrow().app_settings().window_size {
        ui.window().set_size(slint::PhysicalSize::new(ws.width, ws.height));
    }
    ui.set_backend_badge(backend_badge.into());
    sync_ui(&ui, &ctrl.borrow());
    // stage-bg-changed never reports the colour the window starts with.
    ctrl.borrow_mut().set_stage_bg(color_rgba(ui.get_stage_bg()));

    wire_callbacks(&ui, &ctrl, gpu_active);

    let _cpu_timer = if gpu_active {
        #[cfg(not(target_os = "macos"))]
        setup_winit_gpu_loop(&ui, &ctrl, &stage_slot);
        #[cfg(target_os = "macos")]
        setup_gpu_notifier(&ui, &ctrl)?;
        ui.window().request_redraw();
        None
    } else {
        Some(setup_cpu_timer(&ui, &ctrl))
    };

    ui.run().context("run Slint event loop")?;

    // Save remembered window size & flush pending autosaves cleanly before GPU/Slint teardown.
    let size = ui.window().size();
    ctrl.borrow_mut().set_window_size(size.width, size.height);
    if let Err(err) = ctrl.borrow().flush_storage() {
        eprintln!("warning: final flush failed: {err}");
    }
    ui.set_stage_image(slint::Image::default());
    #[cfg(not(target_os = "macos"))]
    {
        *stage_slot.borrow_mut() = None;
    }
    drop(ui);
    Ok(())
}

fn select_cpu_backend(explicit_renderer: Option<&str>) -> anyhow::Result<()> {
    let preferred = explicit_renderer.unwrap_or("skia-software");
    if BackendSelector::new().renderer_name(preferred.to_owned()).select().is_err() {
        BackendSelector::new()
            .renderer_name("software".to_owned())
            .select()
            .map_err(|e| anyhow::anyhow!("CPU renderer selection failed: {e}"))?;
    }
    Ok(())
}

/// On Linux and Windows, drive Vello from winit's `RedrawRequested` (never `set_rendering_notifier`,
/// which causes `femtovg-wgpu` to rebuild pipelines every frame).
#[cfg(not(target_os = "macos"))]
fn setup_winit_gpu_loop(
    ui: &MainWindow,
    ctrl: &Rc<RefCell<AppController>>,
    stage_slot: &Rc<RefCell<Option<VelloStage>>>,
) {
    let weak = ui.as_weak();
    let ctrl_cb = Rc::clone(ctrl);
    let stage_cb = Rc::clone(stage_slot);

    ui.window().on_winit_window_event(move |window, event| {
        if !matches!(event, WindowEvent::RedrawRequested) {
            return EventResult::Propagate;
        }
        let Some(win) = weak.upgrade() else {
            return EventResult::Propagate;
        };
        let mut stage_ref = stage_cb.borrow_mut();
        let Some(stage) = stage_ref.as_mut() else {
            return EventResult::Propagate;
        };

        let refresh_mhz =
            window.with_winit_window(|w| w.current_monitor().and_then(|mon| mon.refresh_rate_millihertz())).flatten();

        let mut c = ctrl_cb.borrow_mut();
        if let Some(mhz) = refresh_mhz {
            c.set_nominal_hz(f64::from(mhz) / 1000.0);
        }
        let w = win.get_scene_px_w().max(1) as u32;
        let h = win.get_scene_px_h().max(1) as u32;
        let scale = f64::from(window.scale_factor()).max(1.0);
        let vp = Viewport { width: w, height: h, scale };

        if c.needs_render(vp) {
            let (frame, arrived) = c.step_frame(Instant::now(), vp, "vello-gpu", true);
            let refresh = c.take_ui_refresh();
            match stage.render_frame(&frame) {
                Ok(out) => {
                    if let Ok(img) = slint::Image::try_from(out.texture) {
                        win.set_stage_image(img);
                    }
                    if arrived || refresh {
                        sync_ui(&win, &c);
                    }
                }
                Err(err) => eprintln!("GPU render failed: {err}"),
            }
        }
        if c.needs_animation() {
            // Slint swallows `window.request_redraw()` inside `RedrawRequested`: re-arm via winit.
            let _ = window.with_winit_window(|w| w.request_redraw());
        }
        EventResult::Propagate
    });
}

#[cfg(target_os = "macos")]
fn setup_gpu_notifier(ui: &MainWindow, ctrl: &Rc<RefCell<AppController>>) -> anyhow::Result<()> {
    let weak = ui.as_weak();
    let ctrl_cb = Rc::clone(ctrl);
    let mut stage: Option<VelloStage> = None;

    ui.window()
        .set_rendering_notifier(move |state, api| match state {
            RenderingState::RenderingSetup => {
                if let GraphicsAPI::WGPU30 { device, queue, .. } = api {
                    match VelloStage::new(device.clone(), queue.clone(), StageConfig::default()) {
                        Ok(s) => stage = Some(s),
                        Err(err) => eprintln!("VelloStage init failed: {err}"),
                    }
                }
            }
            RenderingState::BeforeRendering => {
                let (Some(win), Some(s)) = (weak.upgrade(), stage.as_mut()) else {
                    return;
                };
                let refresh_mhz = win
                    .window()
                    .with_winit_window(|w| w.current_monitor().and_then(|mon| mon.refresh_rate_millihertz()))
                    .flatten();

                let mut c = ctrl_cb.borrow_mut();
                if let Some(mhz) = refresh_mhz {
                    c.set_nominal_hz(f64::from(mhz) / 1000.0);
                }
                let w = win.get_scene_px_w().max(1) as u32;
                let h = win.get_scene_px_h().max(1) as u32;
                let scale = f64::from(win.window().scale_factor()).max(1.0);
                let vp = Viewport { width: w, height: h, scale };

                if !c.needs_render(vp) {
                    return;
                }
                let (frame, arrived) = c.step_frame(Instant::now(), vp, "vello-gpu", true);
                let refresh = c.take_ui_refresh();
                match s.render_frame(&frame) {
                    Ok(out) => {
                        if let Ok(img) = slint::Image::try_from(out.texture) {
                            win.set_stage_image(img);
                        }
                        if arrived || refresh {
                            sync_ui(&win, &c);
                        }
                    }
                    Err(err) => eprintln!("GPU render failed: {err}"),
                }
                if c.needs_animation() {
                    win.window().request_redraw();
                }
            }
            RenderingState::RenderingTeardown => {
                stage = None;
                if let Some(win) = weak.upgrade() {
                    win.set_stage_image(slint::Image::default());
                }
            }
            _ => {}
        })
        .map_err(|e| anyhow::anyhow!("set_rendering_notifier failed: {e:?}"))?;
    Ok(())
}

fn setup_cpu_timer(ui: &MainWindow, ctrl: &Rc<RefCell<AppController>>) -> Timer {
    let timer = Timer::default();
    let weak = ui.as_weak();
    let ctrl_cb = Rc::clone(ctrl);
    let cpu = RefCell::new(CpuStage::new(640, 480, 4));
    let bufs: RefCell<[Option<SharedPixelBuffer<Rgba8Pixel>>; 2]> = RefCell::new([None, None]);
    let slot = RefCell::new(0_usize);

    timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(win) = weak.upgrade() else {
            return;
        };
        let mut c = ctrl_cb.borrow_mut();
        let w = win.get_scene_px_w().max(1) as u32;
        let h = win.get_scene_px_h().max(1) as u32;
        let scale = f64::from(win.window().scale_factor()).max(1.0);
        let vp = Viewport { width: w, height: h, scale };

        if !c.needs_render(vp) {
            return;
        }
        let (frame, arrived) = c.step_frame(Instant::now(), vp, "vello-cpu", false);

        let mut next_slot = slot.borrow_mut();
        *next_slot ^= 1;
        let idx = *next_slot;

        let mut bufs_mut = bufs.borrow_mut();
        let buf = bufs_mut[idx].get_or_insert_with(|| SharedPixelBuffer::new(w, h));
        if buf.width() != w || buf.height() != h {
            *buf = SharedPixelBuffer::new(w, h);
        }
        cpu.borrow_mut().render_into_rgba8(&frame, buf.make_mut_bytes());
        win.set_stage_image(slint::Image::from_rgba8_premultiplied(buf.clone()));

        if arrived || c.take_ui_refresh() {
            sync_ui(&win, &c);
        }
    });
    timer
}

fn wire_callbacks(ui: &MainWindow, ctrl: &Rc<RefCell<AppController>>, gpu_active: bool) {
    let request_draw = move |win: &MainWindow| {
        if gpu_active {
            win.window().request_redraw();
        }
    };

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        // The OS switched scheme under System, or a theme was applied: every frame driver
        // (the winit hook, the macOS notifier, the CPU timer) repaints a dirty scene.
        ui.on_stage_bg_changed(move |color| {
            let Some(win) = weak.upgrade() else { return };
            if c.borrow_mut().set_stage_bg(color_rgba(color)) {
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_spin_or_stop(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            let now = Instant::now();
            let changed = if ctrl.is_spinning() { ctrl.stop_spin(now) } else { ctrl.start_spin(None, now) };
            if changed {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_undo(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.undo() {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_redo(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.redo() {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_toggle_debug_overlay(move || {
            let Some(win) = weak.upgrade() else { return };
            c.borrow_mut().toggle_debug_overlay();
            request_draw(&win);
        });
    }

    let origin = Instant::now();
    for (phase, bind) in [
        (PointerPhase::Down, MainWindow::on_stage_pointer_down as fn(&MainWindow, _)),
        (PointerPhase::Move, MainWindow::on_stage_pointer_move as fn(&MainWindow, _)),
        (PointerPhase::Up, MainWindow::on_stage_pointer_up as fn(&MainWindow, _)),
        (PointerPhase::Cancel, MainWindow::on_stage_pointer_cancel as fn(&MainWindow, _)),
    ] {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        bind(ui, move |px: f32, py: f32| {
            handle_stage_pointer(&weak, &c, phase, px, py, origin, gpu_active);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_commit_list_title(move |val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_title(val.into());
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_add_entries(move |val| {
            let Some(win) = weak.upgrade() else { return false };
            let mut ctrl = c.borrow_mut();
            let added = ctrl.add_entries_from_input(&val);
            sync_ui(&win, &ctrl);
            if added {
                request_draw(&win);
            }
            added
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_toggle_entry_enabled(move |id_str| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Ok(id) = id_str.parse::<EntryId>() {
                ctrl.toggle_entry_enabled(id);
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_entry_text(move |id_str, text| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Ok(id) = id_str.parse::<EntryId>() {
                ctrl.set_entry_text(id, text.into());
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_step_entry_weight(move |id_str, delta| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Ok(id) = id_str.parse::<EntryId>() {
                ctrl.step_entry_weight(id, delta);
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_move_entry(move |id_str, onto_str| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let (Ok(id), Ok(onto)) = (id_str.parse::<EntryId>(), onto_str.parse::<EntryId>()) {
                ctrl.move_entry(id, onto);
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_duplicate_entry(move |id_str| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Ok(id) = id_str.parse::<EntryId>() {
                ctrl.duplicate_entry(id);
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_remove_entry(move |id_str| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Ok(id) = id_str.parse::<EntryId>() {
                ctrl.remove_entry(id);
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_show_all_entries(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.show_all_entries() {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_reset_all_counts(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.reset_all_counts() {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_shuffle_entries(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.shuffle_entries() {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_select_picker(move |id| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.select_picker(id.as_str(), Instant::now()) {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_select_picker_index(move |idx| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if idx >= 0 && ctrl.select_picker_by_index(idx as usize, Instant::now()) {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let c = Rc::clone(ctrl);
        ui.on_preview_spin_duration(move |secs| {
            let mut ctrl = c.borrow_mut();
            if secs > 0 {
                ctrl.preview_spin_duration(secs as u32);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_spin_duration(move |secs| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if secs > 0 {
                ctrl.set_spin_duration(secs as u32);
            }
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_picker_bool(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_picker_bool(key.as_str(), val);
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_preview_picker_int(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.preview_picker_int(key.as_str(), i64::from(val)) {
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_picker_int(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_picker_int(key.as_str(), i64::from(val));
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_preview_picker_float(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.preview_picker_float(key.as_str(), f64::from(val)) {
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_picker_float(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_picker_float(key.as_str(), f64::from(val));
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_picker_choice(move |key, val| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if ctrl.set_picker_choice(key.as_str(), val.as_str()) {
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_sound_enabled(move |slot, enabled| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if slot >= 0 {
                ctrl.set_sound_enabled(slot as usize, enabled);
            }
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_clear_history(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.clear_history();
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_result_action(move |kind| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.apply_result_action(result_action_from_code(kind));
            win.set_result_focus_idx(0);
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_switch_list(move |id_str| {
            let Some(win) = weak.upgrade() else { return };
            if let Ok(id) = id_str.parse::<ListId>() {
                let mut ctrl = c.borrow_mut();
                if let Err(err) = ctrl.switch_list(id, Instant::now()) {
                    eprintln!("switch_list failed: {err}");
                }
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_create_list(move |title| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if let Err(err) = ctrl.create_new_list(title.into(), Instant::now()) {
                eprintln!("create_list failed: {err}");
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_duplicate_list(move || {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            let title = win.global::<SeedText>().invoke_copy_title(SharedString::from(ctrl.doc().title.as_str()));
            if let Err(err) = ctrl.duplicate_current_list(title.into(), Instant::now()) {
                eprintln!("duplicate_list failed: {err}");
            }
            sync_ui(&win, &ctrl);
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_delete_list(move |id_str| {
            let Some(win) = weak.upgrade() else { return };
            if let Ok(id) = id_str.parse::<ListId>() {
                let mut ctrl = c.borrow_mut();
                if let Err(err) = ctrl.delete_list(id, Instant::now()) {
                    eprintln!("delete_list failed: {err}");
                }
                sync_ui(&win, &ctrl);
                request_draw(&win);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_pref_theme(move |idx| {
            let Some(win) = weak.upgrade() else { return };
            let theme = match idx {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            let mut ctrl = c.borrow_mut();
            ctrl.set_pref_theme(theme);
            sync_ui(&win, &ctrl);
            // The new stage colour now: stage-bg-changed would bring it one frame late.
            ctrl.set_stage_bg(color_rgba(win.get_stage_bg()));
            request_draw(&win);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_pref_lang(move |idx| {
            let Some(win) = weak.upgrade() else { return };
            let lang = match idx {
                1 => Language::It,
                2 => Language::En,
                _ => Language::System,
            };
            let mut ctrl = c.borrow_mut();
            ctrl.set_pref_language(lang);
            sync_ui(&win, &ctrl);
            ctrl.set_list_seeds(list_seeds(&win));
        });
    }

    {
        let c = Rc::clone(ctrl);
        ui.on_preview_pref_volume(move |pct| {
            c.borrow_mut().preview_pref_volume((pct.clamp(0, 100) as f32) / 100.0);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_pref_volume(move |pct| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_pref_volume((pct.clamp(0, 100) as f32) / 100.0);
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_pref_reduce_motion(move |enabled| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_pref_reduce_motion(enabled);
            sync_ui(&win, &ctrl);
        });
    }

    {
        let c = Rc::clone(ctrl);
        ui.on_preview_pref_trim_ms(move |ms| {
            c.borrow_mut().preview_pref_trim_ms(ms);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_set_pref_trim_ms(move |ms| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            ctrl.set_pref_trim_ms(ms);
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_dismiss_notice(move |id| {
            let Some(win) = weak.upgrade() else { return };
            let mut ctrl = c.borrow_mut();
            if id > 0 {
                ctrl.dismiss_notice(id as u32);
            }
            sync_ui(&win, &ctrl);
        });
    }

    {
        let weak = ui.as_weak();
        let c = Rc::clone(ctrl);
        ui.on_io_reports_ready(move || {
            let Some(win) = weak.upgrade() else { return };
            match c.try_borrow_mut() {
                Ok(mut ctrl) => {
                    if ctrl.drain_io_reports() {
                        sync_ui(&win, &ctrl);
                    }
                }
                Err(_) => {
                    let retry = win.as_weak();
                    Timer::single_shot(Duration::from_millis(50), move || {
                        if let Some(win) = retry.upgrade() {
                            win.invoke_io_reports_ready();
                        }
                    });
                }
            }
        });
    }
}

fn handle_stage_pointer(
    weak: &slint::Weak<MainWindow>,
    ctrl: &Rc<RefCell<AppController>>,
    phase: PointerPhase,
    px: f32,
    py: f32,
    origin: Instant,
    gpu_active: bool,
) {
    let Some(win) = weak.upgrade() else { return };
    let w = win.get_scene_px_w().max(1) as u32;
    let h = win.get_scene_px_h().max(1) as u32;
    let scale = f64::from(win.window().scale_factor()).max(1.0);
    let now = Instant::now();
    let ev = PointerEvent {
        phase,
        position: Point::new(f64::from(px), f64::from(py)),
        viewport: Viewport { width: w, height: h, scale },
        t: now.saturating_duration_since(origin).as_secs_f64(),
    };
    let mut ctrl = ctrl.borrow_mut();
    ctrl.handle_pointer(ev, now);
    if ctrl.take_ui_refresh() {
        sync_ui(&win, &ctrl);
    } else {
        win.set_hover_label(SharedString::from(ctrl.hover_label().unwrap_or("")));
        win.set_is_spinning(ctrl.is_spinning());
    }
    if gpu_active && (ctrl.needs_animation() || ctrl.is_scene_dirty()) {
        win.window().request_redraw();
    }
}

fn list_seeds(ui: &MainWindow) -> ListSeeds {
    let seed = ui.global::<SeedText>();
    ListSeeds {
        starter_title: seed.get_starter_title().to_string(),
        starter_items: seed.get_starter_items().iter().map(|s| s.to_string()).collect(),
        new_list_title: seed.get_new_list_title().to_string(),
        new_list_items: seed.get_new_list_items().iter().map(|s| s.to_string()).collect(),
    }
}

fn sync_ui(ui: &MainWindow, ctrl: &AppController) {
    let prefs = ctrl.app_settings();
    // Every sync selects the bundle, rather than trusting Slint's startup choice, which reads
    // only the first OS locale. Selecting the language already shown changes nothing.
    let _ = slint::select_bundled_translation(ctrl.ui_language().bundle_name());
    // Slint resolves System against the OS scheme, and follows it live.
    ui.invoke_apply_appearance(theme_index(prefs.theme), prefs.reduce_motion);

    let doc = ctrl.doc();
    ui.set_list_title(SharedString::from(doc.title.as_str()));
    ui.set_can_spin(ctrl.can_spin());
    ui.set_is_spinning(ctrl.is_spinning());
    ui.set_can_undo(ctrl.can_undo());
    ui.set_can_redo(ctrl.can_redo());
    let mut notice_rows: Vec<NoticeRow> =
        if ctrl.is_spinning() { Vec::new() } else { spin_block_row(ctrl.spin_block()).into_iter().collect() };
    notice_rows.extend(ctrl.notices().iter().map(notice_row));
    if let Some(model) = models::sync_model(&ui.get_notices(), notice_rows, |a, b| a == b) {
        ui.set_notices(model);
    }
    ui.set_hover_label(SharedString::from(ctrl.hover_label().unwrap_or("")));

    ui.set_entry_count(count_i32(doc.entries.len()));
    ui.set_active_entry_count(count_i32(doc.visible_entries().count()));

    let entry_rows: Vec<EntryRow> = doc
        .entries
        .iter()
        .map(|e| EntryRow {
            id: SharedString::from(e.id.to_string()),
            text: SharedString::from(e.text.as_str()),
            weight: e.weight as i32,
            enabled: e.enabled,
            count: e.count as i32,
        })
        .collect();
    if let Some(model) = models::sync_model(&ui.get_entries(), entry_rows, |a, b| a == b) {
        ui.set_entries(model);
    }

    let history_rows: Vec<HistoryRow> = doc
        .history
        .iter()
        .rev()
        .map(|h| HistoryRow {
            text: SharedString::from(h.text.as_str()),
            time_label: SharedString::from(locale::history_time_label(h.at, &chrono::Local)),
            action: result_action_code(h.action),
        })
        .collect();
    if let Some(model) = models::sync_model(&ui.get_history(), history_rows, |a, b| a == b) {
        ui.set_history(model);
    }

    let picker_rows: Vec<PickerOption> = ctrl
        .picker_options()
        .into_iter()
        .map(|p| PickerOption {
            id: SharedString::from(p.id),
            name: SharedString::from(p.name),
            enabled: p.enabled,
            min_entries: count_i32(*p.entries.start()),
            max_entries: count_i32(*p.entries.end()),
            active: p.active,
        })
        .collect();
    if let Some(model) = models::sync_model(&ui.get_pickers(), picker_rows, |a, b| a == b) {
        ui.set_pickers(model);
    }

    let field_rows: Vec<SchemaFieldRow> = ctrl
        .picker_schema_fields()
        .into_iter()
        .map(|f| match f.kind {
            PickerFieldKind::Bool(val) => SchemaFieldRow {
                key: SharedString::from(f.key),
                label: SharedString::from(f.label),
                kind: 0,
                bool_val: val,
                num_val: 0.0,
                num_min: 0.0,
                num_max: 1.0,
                num_step: 1.0,
                choice_selected: SharedString::default(),
                choices: ModelRc::default(),
            },
            PickerFieldKind::Int { value, min, max } => SchemaFieldRow {
                key: SharedString::from(f.key),
                label: SharedString::from(f.label),
                kind: 1,
                bool_val: false,
                num_val: value as f32,
                num_min: min as f32,
                num_max: max as f32,
                num_step: 1.0,
                choice_selected: SharedString::default(),
                choices: ModelRc::default(),
            },
            PickerFieldKind::Float { value, min, max, step } => SchemaFieldRow {
                key: SharedString::from(f.key),
                label: SharedString::from(f.label),
                kind: 2,
                bool_val: false,
                num_val: value as f32,
                num_min: min as f32,
                num_max: max as f32,
                num_step: step as f32,
                choice_selected: SharedString::default(),
                choices: ModelRc::default(),
            },
            PickerFieldKind::Choice { selected, options } => {
                let choices: Vec<ChoiceOption> = options
                    .into_iter()
                    .map(|(key, label)| ChoiceOption { key: SharedString::from(key), label: SharedString::from(label) })
                    .collect();
                SchemaFieldRow {
                    key: SharedString::from(f.key),
                    label: SharedString::from(f.label),
                    kind: 3,
                    bool_val: false,
                    num_val: 0.0,
                    num_min: 0.0,
                    num_max: 1.0,
                    num_step: 1.0,
                    choice_selected: SharedString::from(selected),
                    choices: ModelRc::new(VecModel::from(choices)),
                }
            }
        })
        .collect();
    if let Some(model) = models::sync_model(&ui.get_picker_fields(), field_rows, same_field_row) {
        ui.set_picker_fields(model);
    }

    ui.set_spin_duration_secs(ctrl.shown_spin_duration() as f32);
    ui.set_sound_start(!matches!(doc.settings.sounds.start, sorte_core::SoundChoice::Off));
    ui.set_sound_ticks(!matches!(doc.settings.sounds.ticks, sorte_core::SoundChoice::Off));
    ui.set_sound_end(!matches!(doc.settings.sounds.end, sorte_core::SoundChoice::Off));

    if let Some(res) = ctrl.pending_result() {
        if !ui.get_result_open() {
            ui.set_result_focus_idx(0);
        }
        ui.set_result_winner(SharedString::from(res.winner_text.as_str()));
        ui.set_result_open(true);
    } else {
        ui.set_result_open(false);
    }

    let list_rows: Vec<ListRow> = ctrl
        .summaries()
        .iter()
        .map(|s| ListRow {
            id: SharedString::from(s.id.to_string()),
            title: SharedString::from(s.title.as_str()),
            count_label: SharedString::from(format!("{}", s.entry_count)),
            active: s.id == doc.id,
        })
        .collect();
    if let Some(model) = models::sync_model(&ui.get_lists(), list_rows, |a, b| a == b) {
        ui.set_lists(model);
    }

    ui.set_pref_theme(theme_index(prefs.theme));
    ui.set_pref_lang(match prefs.language {
        Language::System => 0,
        Language::It => 1,
        Language::En => 2,
    });
    ui.set_pref_volume_pct((prefs.master_volume * 100.0).round());
    ui.set_pref_reduce_motion(prefs.reduce_motion);
    ui.set_pref_trim_ms(prefs.audio_trim_ms as f32);
}

/// The index of `theme` in Preferences and in `apply-appearance`: System 0, Light 1, Dark 2.
fn theme_index(theme: ThemeMode) -> i32 {
    match theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    }
}

fn same_field_row(a: &SchemaFieldRow, b: &SchemaFieldRow) -> bool {
    a.key == b.key
        && a.label == b.label
        && a.kind == b.kind
        && a.bool_val == b.bool_val
        && a.num_val == b.num_val
        && a.num_min == b.num_min
        && a.num_max == b.num_max
        && a.num_step == b.num_step
        && a.choice_selected == b.choice_selected
        && a.choices.row_count() == b.choices.row_count()
        && (0..a.choices.row_count()).all(|i| a.choices.row_data(i) == b.choices.row_data(i))
}

/// A Slint colour as `[r, g, b, a]`.
fn color_rgba(c: slint::Color) -> [u8; 4] {
    [c.red(), c.green(), c.blue(), c.alpha()]
}

fn result_action_from_code(code: i32) -> ResultAction {
    match code {
        1 => ResultAction::HideChoice,
        2 => ResultAction::HideAllInstances,
        3 => ResultAction::AddCount,
        _ => ResultAction::Done,
    }
}

fn result_action_code(action: ResultAction) -> i32 {
    match action {
        ResultAction::Done => 0,
        ResultAction::HideChoice => 1,
        ResultAction::HideAllInstances => 2,
        ResultAction::AddCount => 3,
    }
}

fn count_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn io_reason(reason: Reason) -> IoReason {
    match reason {
        Reason::Other => IoReason::Other,
        Reason::PermissionDenied => IoReason::PermissionDenied,
        Reason::ReadOnly => IoReason::ReadOnly,
        Reason::DiskFull => IoReason::DiskFull,
        Reason::Missing => IoReason::Missing,
        Reason::Damaged => IoReason::Damaged,
    }
}

fn spin_block_row(block: Option<SpinBlock>) -> Option<NoticeRow> {
    let base = NoticeRow {
        id: 0,
        kind: NoticeKind::TooFewEntries,
        count: 0,
        path: SharedString::default(),
        subject: SharedString::default(),
        reason: IoReason::Other,
        dismissible: false,
    };
    match block? {
        SpinBlock::TooFewEntries { min, .. } => {
            Some(NoticeRow { kind: NoticeKind::TooFewEntries, count: count_i32(min), ..base })
        }
        SpinBlock::TooManyEntries { max, .. } => {
            Some(NoticeRow { kind: NoticeKind::TooManyEntries, count: count_i32(max), ..base })
        }
        SpinBlock::PickerRefused => Some(NoticeRow { kind: NoticeKind::PickerRefused, ..base }),
    }
}

fn notice_row(notice: &Notice) -> NoticeRow {
    let base = NoticeRow {
        id: notice.id as i32,
        kind: NoticeKind::ListsSkipped,
        count: 0,
        path: SharedString::default(),
        subject: SharedString::default(),
        reason: IoReason::Other,
        dismissible: true,
    };
    match &notice.warning {
        Warning::ListsSkipped { count } => {
            NoticeRow { kind: NoticeKind::ListsSkipped, count: count_i32(*count), ..base }
        }
        Warning::SettingsReset { kept_as } => NoticeRow {
            kind: NoticeKind::SettingsReset,
            path: kept_as.as_ref().map(|p| SharedString::from(p.display().to_string())).unwrap_or_default(),
            ..base
        },
        Warning::SettingsUnreadable { reason } => {
            NoticeRow { kind: NoticeKind::SettingsUnreadable, reason: io_reason(*reason), ..base }
        }
        Warning::DataFolderReset { kept_as, reason } => NoticeRow {
            kind: NoticeKind::DataFolderReset,
            path: kept_as.as_ref().map(|p| SharedString::from(p.display().to_string())).unwrap_or_default(),
            reason: io_reason(*reason),
            ..base
        },
        Warning::DataFolderUnavailable { folder, reason } => NoticeRow {
            kind: NoticeKind::DataFolderReset,
            path: SharedString::from(folder.display().to_string()),
            reason: io_reason(*reason),
            ..base
        },
        Warning::ListsSetAside { count, folder } => NoticeRow {
            kind: NoticeKind::ListsSetAside,
            count: count_i32(*count),
            path: SharedString::from(folder.display().to_string()),
            ..base
        },
        Warning::OpenFailed { path, reason } => NoticeRow {
            kind: NoticeKind::OpenFailed,
            path: SharedString::from(path.display().to_string()),
            reason: io_reason(*reason),
            ..base
        },
        Warning::SettingsSaveFailed { reason } => {
            NoticeRow { kind: NoticeKind::SettingsSaveFailed, reason: io_reason(*reason), ..base }
        }
        Warning::ListSaveFailed { title, reason, .. } => NoticeRow {
            kind: NoticeKind::ListSaveFailed,
            subject: SharedString::from(title.as_str()),
            reason: io_reason(*reason),
            ..base
        },
        Warning::ListDeleteFailed { title, reason } => NoticeRow {
            kind: NoticeKind::ListDeleteFailed,
            subject: SharedString::from(title.as_str()),
            reason: io_reason(*reason),
            ..base
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn spin_block_row_maps_each_kind() {
        assert_eq!(spin_block_row(None), None);

        let few = spin_block_row(Some(SpinBlock::TooFewEntries { visible: 1, min: 2 })).unwrap();
        assert_eq!(few.id, 0);
        assert!(!few.dismissible);
        assert_eq!(few.kind, NoticeKind::TooFewEntries);
        assert_eq!(few.count, 2);

        let many = spin_block_row(Some(SpinBlock::TooManyEntries { visible: 1001, max: 1000 })).unwrap();
        assert_eq!(many.id, 0);
        assert!(!many.dismissible);
        assert_eq!(many.kind, NoticeKind::TooManyEntries);
        assert_eq!(many.count, 1000);

        let refused = spin_block_row(Some(SpinBlock::PickerRefused)).unwrap();
        assert_eq!(refused.id, 0);
        assert!(!refused.dismissible);
        assert_eq!(refused.kind, NoticeKind::PickerRefused);
        assert_eq!(refused.count, 0);
    }

    #[test]
    fn notice_rows_carry_kind_count_and_id() {
        let row = notice_row(&Notice { id: 7, warning: Warning::ListsSkipped { count: 3 } });
        assert_eq!(row.id, 7);
        assert_eq!(row.kind, NoticeKind::ListsSkipped);
        assert_eq!(row.count, 3);
        assert_eq!(row.path, "");
        assert_eq!(row.subject, "");
        assert_eq!(row.reason, IoReason::Other);
        assert!(row.dismissible);
    }

    #[test]
    fn notice_rows_carry_paths_and_reasons() {
        let reset = notice_row(&Notice {
            id: 1,
            warning: Warning::SettingsReset { kept_as: Some(PathBuf::from("/d/settings.json.corrupt-x")) },
        });
        assert_eq!(reset.kind, NoticeKind::SettingsReset);
        assert_eq!(reset.path, "/d/settings.json.corrupt-x");

        let open = notice_row(&Notice {
            id: 2,
            warning: Warning::OpenFailed { path: PathBuf::from("/d/lists"), reason: Reason::DiskFull },
        });
        assert_eq!(open.kind, NoticeKind::OpenFailed);
        assert_eq!(open.path, "/d/lists");
        assert_eq!(open.reason, IoReason::DiskFull);

        let unavailable = notice_row(&Notice {
            id: 3,
            warning: Warning::DataFolderUnavailable {
                folder: PathBuf::from("/mnt/usb/Sorte"),
                reason: Reason::PermissionDenied,
            },
        });
        assert_eq!(unavailable.kind, NoticeKind::DataFolderReset);
        assert_eq!(unavailable.path, "/mnt/usb/Sorte");
        assert_eq!(unavailable.reason, IoReason::PermissionDenied);
    }

    #[test]
    fn notice_rows_name_the_list_that_failed_to_save() {
        let save = notice_row(&Notice {
            id: 4,
            warning: Warning::ListSaveFailed {
                list: ListId::random(),
                title: "Pranzo".to_owned(),
                reason: Reason::DiskFull,
            },
        });
        assert_eq!(save.kind, NoticeKind::ListSaveFailed);
        assert_eq!(save.subject, "Pranzo");
        assert_eq!(save.reason, IoReason::DiskFull);

        let delete = notice_row(&Notice {
            id: 5,
            warning: Warning::ListDeleteFailed { title: "B".to_owned(), reason: Reason::PermissionDenied },
        });
        assert_eq!(delete.kind, NoticeKind::ListDeleteFailed);
        assert_eq!(delete.subject, "B");
        assert_eq!(delete.reason, IoReason::PermissionDenied);
    }
}
