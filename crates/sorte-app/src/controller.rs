//! Headless application state machine connecting `sorte-core`, `sorte-store`,
//! `sorte-pickers`/`sorte-wheel`, `sorte-anim::FrameClock`, and `sorte-audio`.

use std::time::Instant;

use chrono::Utc;
use peniko::Color;
use rand::seq::SliceRandom;
use serde_json::{Value, json};
use sorte_anim::clock::FrameClock;
use sorte_core::{
    Edit, Entry, ListDoc, ListId, ListSettings, Outcome, ResultAction, SPIN_DURATION_SECS, SoundChoice, WEIGHT_RANGE,
    apply_result, draw, entries_from_lines, os_rng,
};
use sorte_pickers::{
    Assets, Choreography, CosmeticRng, Frame, Gesture, ListView, Picker, PickerError, PointerEvent, Shown, SpinRequest,
    Viewport,
};
use sorte_stage::{DebugStats, draw_debug_overlay};
use sorte_store::{AppSettings, AutosaveWorker, Language, ListSummary, Store, StoreError, ThemeMode, WindowSize};
use sorte_wheel::{IDLE_SPIN_SETTING, SPEED_SETTING, WheelPicker};

const STARTER_ITEMS: [&str; 6] = ["Pizza", "Sushi", "Pasta", "Hamburger", "Insalata", "Ramen"];

/// Result of pressing Spin when a draw succeeds, held until user closes the result overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingResult {
    /// Core outcome selected before animation began.
    pub outcome: Outcome,
    /// Display text for the drawn entry.
    pub winner_text: String,
}

/// Active choreography state while a spin is in flight.
struct ActiveSpin {
    choreo: Box<dyn Choreography>,
    outcome: Outcome,
    start_clock_t: f64,
    last_t: f64,
    w0_wall: Instant,
    last_wall: Instant,
    restart_needed: bool,
}

/// Controller owning application state, persistence, audio, and picker lifecycle.
pub struct AppController {
    store: Store,
    autosave: AutosaveWorker,
    app_settings: AppSettings,
    summaries: Vec<ListSummary>,
    doc: ListDoc,
    undo_stack: Vec<Edit>,
    redo_stack: Vec<Edit>,

    picker: Box<dyn Picker>,
    assets: Assets,
    clock: FrameClock,
    audio: sorte_audio::AudioController,

    rest: f64,
    idle_since: Instant,
    last_viewport: Option<Viewport>,
    prepared: bool,
    prepare_error: Option<PickerError>,
    scene_dirty: bool,
    show_debug_overlay: bool,
    dropped_frames: u32,
    hover_label: Option<String>,
    status_banner: Option<String>,

    active_spin: Option<ActiveSpin>,
    pending_result: Option<PendingResult>,
}

impl AppController {
    /// Loads settings and lists from `store` (creating a starter list on first run) and builds the controller.
    pub fn new(
        store: Store,
        audio: sorte_audio::AudioController,
        assets: Assets,
        now: Instant,
    ) -> Result<Self, StoreError> {
        let mut app_settings = store.load_settings()?;
        let scan = store.scan_lists()?;

        let mut status_banner = if scan.corrupt.is_empty() {
            None
        } else {
            Some(format!("{} corrupt list file(s) ignored", scan.corrupt.len()))
        };

        let doc = if let Some(active_id) = app_settings.active_list_id
            && let Ok(loaded) = store.load_list(active_id)
        {
            loaded
        } else if let Some(first) = scan.lists.first()
            && let Ok(loaded) = store.load_list(first.id)
        {
            loaded
        } else {
            let starter = starter_list();
            store.save_list(&starter)?;
            starter
        };

        app_settings.active_list_id = Some(doc.id);
        store.save_settings(&app_settings)?;

        let summaries = store.scan_lists().map(|s| s.lists).unwrap_or_else(|_| vec![ListSummary::from_doc(&doc)]);
        let autosave = AutosaveWorker::new(store.clone());
        let mut ctrl = Self {
            store,
            autosave,
            app_settings,
            summaries,
            doc,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            picker: Box::new(WheelPicker::new()),
            assets,
            clock: FrameClock::new(),
            audio,
            rest: 0.0,
            idle_since: now,
            last_viewport: None,
            prepared: false,
            prepare_error: None,
            scene_dirty: true,
            show_debug_overlay: false,
            dropped_frames: 0,
            hover_label: None,
            status_banner: None,
            active_spin: None,
            pending_result: None,
        };
        ctrl.status_banner = status_banner.take();
        Ok(ctrl)
    }

    /// Returns the currently active [`ListDoc`].
    pub fn doc(&self) -> &ListDoc {
        &self.doc
    }

    /// Returns global [`AppSettings`].
    pub fn app_settings(&self) -> &AppSettings {
        &self.app_settings
    }

    /// Returns metadata for all saved lists ordered newest-first.
    pub fn summaries(&self) -> &[ListSummary] {
        &self.summaries
    }

    /// Returns `true` while a choreography is running.
    pub fn is_spinning(&self) -> bool {
        self.active_spin.is_some()
    }

    /// Returns `true` when the active picker can currently stage the list (`>= 2` enabled entries).
    pub fn can_spin(&self) -> bool {
        self.picker.meta().accepts(self.doc.visible_entries().count()).is_ok()
    }

    /// Returns `true` if `undo()` can be invoked.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if `redo()` can be invoked.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns the pending drawn result awaiting confirmation in the overlay, if any.
    pub fn pending_result(&self) -> Option<&PendingResult> {
        self.pending_result.as_ref()
    }

    /// Returns the entry text under the cursor when hovering a slice.
    pub fn hover_label(&self) -> Option<&str> {
        self.hover_label.as_deref()
    }

    /// Returns a non-fatal startup/store status warning, if any.
    pub fn status_banner(&self) -> Option<&str> {
        self.status_banner.as_deref()
    }

    /// Sets F12 debug overlay visibility and requests a redraw.
    pub fn set_debug_overlay(&mut self, enabled: bool) {
        self.show_debug_overlay = enabled;
        self.scene_dirty = true;
    }

    /// Toggles F12 debug overlay visibility.
    pub fn toggle_debug_overlay(&mut self) {
        self.set_debug_overlay(!self.show_debug_overlay);
    }

    /// Returns the current wheel speed level (`1..=10`).
    pub fn wheel_speed(&self) -> i64 {
        let validated = self.picker.settings_schema().validate(&self.doc.picker_settings);
        validated.int(&SPEED_SETTING)
    }

    /// Returns whether gentle idle spin is active for the current list.
    pub fn wheel_idle_spin(&self) -> bool {
        let validated = self.picker.settings_schema().validate(&self.doc.picker_settings);
        validated.bool(&IDLE_SPIN_SETTING)
    }

    /// Returns `true` when frames must continue ticking (spinning or idle animation).
    pub fn needs_animation(&self) -> bool {
        self.active_spin.is_some() || self.picker.idle_animates()
    }

    /// Returns `true` when at least one static redraw is needed while idle.
    pub fn is_scene_dirty(&self) -> bool {
        self.scene_dirty
    }

    /// Returns `true` when a frame must be drawn for animation, dirty edits, or viewport resize.
    pub fn needs_render(&self, viewport: Viewport) -> bool {
        self.needs_animation() || self.scene_dirty || self.last_viewport != Some(viewport)
    }

    /// Notifies the clock of the display's nominal refresh rate in Hz.
    pub fn set_nominal_hz(&mut self, hz: f64) {
        self.clock.set_nominal_hz(hz);
    }

    /// Applies an [`Edit`] atomically, pushes its inverse onto the undo stack, and schedules autosave.
    pub fn apply_edit(&mut self, edit: Edit) -> bool {
        if self.is_spinning() {
            return false;
        }
        match edit.apply(&mut self.doc) {
            Ok(inverse) => {
                self.undo_stack.push(inverse);
                self.redo_stack.clear();
                self.invalidate_scene_and_save();
                true
            }
            Err(_) => false,
        }
    }

    /// Undoes the most recent edit.
    pub fn undo(&mut self) -> bool {
        if self.is_spinning() {
            return false;
        }
        let Some(edit) = self.undo_stack.pop() else {
            return false;
        };
        match edit.apply(&mut self.doc) {
            Ok(redo_edit) => {
                self.redo_stack.push(redo_edit);
                self.invalidate_scene_and_save();
                true
            }
            Err(_) => false,
        }
    }

    /// Redoes the most recently undone edit.
    pub fn redo(&mut self) -> bool {
        if self.is_spinning() {
            return false;
        }
        let Some(edit) = self.redo_stack.pop() else {
            return false;
        };
        match edit.apply(&mut self.doc) {
            Ok(undo_edit) => {
                self.undo_stack.push(undo_edit);
                self.invalidate_scene_and_save();
                true
            }
            Err(_) => false,
        }
    }

    /// Splits single- or multi-line input and inserts the resulting entries.
    pub fn add_entries_from_input(&mut self, raw: &str) -> bool {
        let entries = entries_from_lines(raw);
        if entries.is_empty() {
            return false;
        }
        self.apply_edit(Edit::InsertEntries { at: self.doc.entries.len(), entries })
    }

    /// Renames the current list if `title` differs.
    pub fn set_title(&mut self, title: String) -> bool {
        let trimmed = title.trim().to_owned();
        if trimmed.is_empty() || trimmed == self.doc.title {
            return false;
        }
        self.apply_edit(Edit::SetTitle(trimmed))
    }

    /// Toggles visibility of entry at `index`.
    pub fn toggle_entry_enabled(&mut self, index: usize) -> bool {
        let Some(entry) = self.doc.entries.get(index) else {
            return false;
        };
        let updated = Entry { enabled: !entry.enabled, ..entry.clone() };
        self.apply_edit(Edit::ReplaceEntry(updated))
    }

    /// Updates entry text at `index`.
    pub fn set_entry_text(&mut self, index: usize, text: String) -> bool {
        let Some(entry) = self.doc.entries.get(index) else {
            return false;
        };
        if entry.text == text {
            return false;
        }
        let updated = Entry { text, ..entry.clone() };
        self.apply_edit(Edit::ReplaceEntry(updated))
    }

    /// Adjusts entry weight at `index` by `delta`, clamped to [`WEIGHT_RANGE`].
    pub fn step_entry_weight(&mut self, index: usize, delta: i32) -> bool {
        let Some(entry) = self.doc.entries.get(index) else {
            return false;
        };
        let next = (i64::from(entry.weight) + i64::from(delta))
            .clamp(i64::from(*WEIGHT_RANGE.start()), i64::from(*WEIGHT_RANGE.end())) as u32;
        if next == entry.weight {
            return false;
        }
        let updated = Entry { weight: next, ..entry.clone() };
        self.apply_edit(Edit::ReplaceEntry(updated))
    }

    /// Moves entry at `from` to `to`.
    pub fn move_entry(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.doc.entries.len() || to >= self.doc.entries.len() {
            return false;
        }
        self.apply_edit(Edit::MoveEntry { from, to })
    }

    /// Removes entry at `index`.
    pub fn remove_entry(&mut self, index: usize) -> bool {
        if index >= self.doc.entries.len() {
            return false;
        }
        self.apply_edit(Edit::RemoveEntries(index..index + 1))
    }

    /// Re-enables all hidden entries cleanly via one undoable edit.
    pub fn show_all_entries(&mut self) -> bool {
        if self.doc.entries.iter().all(|e| e.enabled) {
            return false;
        }
        let entries = self.doc.entries.iter().map(|e| Entry { enabled: true, ..e.clone() }).collect();
        self.apply_edit(Edit::ReplaceAllEntries(entries))
    }

    /// Resets every entry's score counter to `0` via one undoable edit.
    pub fn reset_all_counts(&mut self) -> bool {
        if self.doc.entries.iter().all(|e| e.count == 0) {
            return false;
        }
        let entries = self.doc.entries.iter().map(|e| Entry { count: 0, ..e.clone() }).collect();
        self.apply_edit(Edit::ReplaceAllEntries(entries))
    }

    /// Randomly shuffles list entries via one undoable edit.
    pub fn shuffle_entries(&mut self) -> bool {
        if self.doc.entries.len() < 2 {
            return false;
        }
        let mut entries = self.doc.entries.clone();
        entries.shuffle(&mut os_rng());
        self.apply_edit(Edit::ReplaceAllEntries(entries))
    }

    /// Updates spin duration (`1..=30` s).
    pub fn set_spin_duration(&mut self, secs: u32) -> bool {
        let clamped = secs.clamp(*SPIN_DURATION_SECS.start(), *SPIN_DURATION_SECS.end());
        if clamped == self.doc.settings.spin_duration_secs {
            return false;
        }
        let next = ListSettings { spin_duration_secs: clamped, ..self.doc.settings.clone() };
        self.apply_edit(Edit::SetSettings(next))
    }

    /// Updates wheel speed level (`1..=10`).
    pub fn set_wheel_speed(&mut self, level: i64) -> bool {
        let clamped = level.clamp(SPEED_SETTING.min, SPEED_SETTING.max);
        if clamped == self.wheel_speed() {
            return false;
        }
        let mut obj = self.doc.picker_settings.as_object().cloned().unwrap_or_default();
        obj.insert("speed".to_owned(), json!(clamped));
        self.apply_edit(Edit::SetPickerSettings(Value::Object(obj)))
    }

    /// Enables or disables gentle idle rotation.
    pub fn set_wheel_idle_spin(&mut self, enabled: bool) -> bool {
        if enabled == self.wheel_idle_spin() {
            return false;
        }
        let mut obj = self.doc.picker_settings.as_object().cloned().unwrap_or_default();
        obj.insert("idle_spin".to_owned(), json!(enabled));
        self.apply_edit(Edit::SetPickerSettings(Value::Object(obj)))
    }

    /// Enables or disables one sound slot (`0 = start`, `1 = ticks`, `2 = end`).
    pub fn set_sound_enabled(&mut self, slot: usize, enabled: bool) -> bool {
        let mut settings = self.doc.settings.clone();
        let choice = if enabled { SoundChoice::Default } else { SoundChoice::Off };
        let slot_ref = match slot {
            0 => &mut settings.sounds.start,
            1 => &mut settings.sounds.ticks,
            _ => &mut settings.sounds.end,
        };
        if *slot_ref == choice {
            return false;
        }
        *slot_ref = choice;
        self.apply_edit(Edit::SetSettings(settings))
    }

    /// Clears recorded draw history on the active list.
    pub fn clear_history(&mut self) {
        if self.doc.history.is_empty() {
            return;
        }
        self.doc.history.clear();
        self.doc.updated_at = Utc::now();
        self.autosave.schedule_list(self.doc.clone());
    }

    /// Starts a new fair draw + choreography, or returns `false` if unavailable/already spinning.
    pub fn start_spin(&mut self, fling: Option<f64>, now: Instant) -> bool {
        if self.is_spinning() || self.pending_result.is_some() {
            return false;
        }
        let Some(vp) = self.last_viewport else {
            return false;
        };
        self.ensure_prepared(vp);
        if self.prepare_error.is_some() || !self.can_spin() {
            return false;
        }
        let Ok(outcome) = draw(&self.doc, &mut os_rng()) else {
            return false;
        };

        let idle_dt = now.saturating_duration_since(self.idle_since).as_secs_f64();
        let current_rest = self.picker.idle_rest(self.rest, idle_dt);
        self.rest = current_rest;
        self.idle_since = now;

        let mut req = SpinRequest::new(f64::from(self.doc.settings.spin_duration_secs))
            .with_start(current_rest)
            .with_reduce_motion(self.app_settings.reduce_motion);
        if let Some(omega) = fling {
            req = req.with_fling(omega);
        }

        let choreo = self.picker.choreograph(&outcome, &req, &mut CosmeticRng::from_os());
        self.audio.poll_sync(now);
        self.audio.begin_spin();
        self.audio.schedule_spin_events(now, now, choreo.events(), &self.doc.settings.sounds, fling.unwrap_or(0.0));

        self.active_spin = Some(ActiveSpin {
            choreo,
            outcome,
            start_clock_t: 0.0,
            last_t: 0.0,
            w0_wall: now,
            last_wall: now,
            restart_needed: true,
        });
        self.hover_label = None;
        self.scene_dirty = true;
        true
    }

    /// Accelerates an active spin toward a quick settle on the exact same outcome (`F7` / Stop button).
    pub fn stop_spin(&mut self, now: Instant) -> bool {
        let Some(active) = &mut self.active_spin else {
            return false;
        };
        let wall_advance = now.saturating_duration_since(active.last_wall).as_secs_f64();
        let elapsed = (active.last_t + wall_advance).max(0.0);
        let Some(replanned) = active.choreo.replan_stop(elapsed) else {
            return false;
        };
        active.choreo = replanned;
        active.last_t = 0.0;
        active.w0_wall = now;
        active.last_wall = now;
        active.restart_needed = true;
        self.audio.on_manual_stop(active.choreo.events(), &self.doc.settings.sounds, now, now);
        self.scene_dirty = true;
        true
    }

    /// Applies one of the 4 result-overlay actions and logs the draw in list history.
    pub fn apply_result_action(&mut self, action: ResultAction) {
        let Some(pending) = self.pending_result.take() else {
            return;
        };
        let picker_id = self.doc.picker.clone();
        if let Ok(undo_opt) = apply_result(&mut self.doc, &pending.outcome, action, &picker_id, Utc::now()) {
            if let Some(undo_edit) = undo_opt {
                self.undo_stack.push(undo_edit);
                self.redo_stack.clear();
                self.prepared = false;
                self.scene_dirty = true;
            }
            self.refresh_summaries();
            self.autosave.schedule_list(self.doc.clone());
        }
    }

    /// Handles stage pointer input (drag, fling, and hover entry inspection).
    pub fn handle_pointer(&mut self, event: PointerEvent, now: Instant) {
        if self.is_spinning() || self.pending_result.is_some() {
            self.hover_label = None;
            return;
        }
        self.last_viewport = Some(event.viewport);
        self.ensure_prepared(event.viewport);

        let idle_dt = now.saturating_duration_since(self.idle_since).as_secs_f64();
        let current_rest = self.picker.idle_rest(self.rest, idle_dt);

        match self.picker.on_pointer(&event, current_rest) {
            Gesture::None => {}
            Gesture::Drag { rest } => {
                self.rest = rest;
                self.idle_since = now;
                self.scene_dirty = true;
            }
            Gesture::Fling { rest, omega } => {
                self.rest = rest;
                self.idle_since = now;
                let _ = self.start_spin(Some(omega), now);
                return;
            }
        }

        let dt = now.saturating_duration_since(self.idle_since).as_secs_f64();
        self.hover_label = self
            .picker
            .entry_at(event.position, event.viewport, self.rest, dt)
            .and_then(|id| self.doc.entry(id))
            .map(|e| e.text.clone());
    }

    /// Switches to another saved list by id.
    pub fn switch_list(&mut self, id: ListId, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        let loaded = self.store.load_list(id)?;
        self.set_active_doc(loaded, now);
        Ok(())
    }

    /// Creates, saves, and activates a new empty (or titled) list.
    pub fn create_new_list(&mut self, title: String, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        let clean = title.trim();
        let mut doc = ListDoc::new(if clean.is_empty() { "Nuova lista" } else { clean });
        doc.entries.push(Entry::new("Opzione 1"));
        doc.entries.push(Entry::new("Opzione 2"));
        self.store.save_list(&doc)?;
        self.set_active_doc(doc, now);
        Ok(())
    }

    /// Duplicates the active list under a fresh UUID and activates the copy.
    pub fn duplicate_current_list(&mut self, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        let ts = Utc::now();
        let mut copy = self.doc.clone();
        copy.id = ListId::random();
        copy.title = format!("{} (copia)", self.doc.title);
        copy.created_at = ts;
        copy.updated_at = ts;
        self.store.save_list(&copy)?;
        self.set_active_doc(copy, now);
        Ok(())
    }

    /// Deletes a saved list; creates a starter list if it was the last remaining one.
    pub fn delete_list(&mut self, id: ListId, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        self.store.delete_list(id)?;
        self.refresh_summaries();

        if self.doc.id == id {
            if let Some(first) = self.summaries.first()
                && let Ok(next) = self.store.load_list(first.id)
            {
                self.set_active_doc(next, now);
            } else {
                let starter = starter_list();
                self.store.save_list(&starter)?;
                self.set_active_doc(starter, now);
            }
        }
        Ok(())
    }

    /// Updates global theme preference.
    pub fn set_pref_theme(&mut self, theme: ThemeMode) {
        self.app_settings.theme = theme;
        self.scene_dirty = true;
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    /// Updates global language preference.
    pub fn set_pref_language(&mut self, lang: Language) {
        self.app_settings.language = lang;
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    /// Updates master audio volume (`0.0..=1.0`).
    pub fn set_pref_volume(&mut self, volume: f32) {
        let clamped = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.85 };
        self.app_settings.master_volume = clamped;
        self.audio.set_master_volume(clamped);
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    /// Updates reduce-motion preference.
    pub fn set_pref_reduce_motion(&mut self, reduce: bool) {
        self.app_settings.reduce_motion = reduce;
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    /// Updates audio latency calibration offset (`-100..=100` ms).
    pub fn set_pref_trim_ms(&mut self, trim_ms: i32) {
        let clamped = trim_ms.clamp(-100, 100);
        self.app_settings.audio_trim_ms = clamped;
        self.audio.set_trim_ms(f64::from(clamped));
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    /// Saves latest window dimensions across launches.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.app_settings.window_size = Some(WindowSize { width, height });
            self.autosave.schedule_settings(self.app_settings.clone());
        }
    }

    /// Returns whether the dark palette is active given theme preference and OS hint.
    pub fn is_dark(&self, system_dark: bool) -> bool {
        match self.app_settings.theme {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }

    /// Returns whether English UI labels should be displayed given language preference and OS hint.
    pub fn is_english(&self, system_en: bool) -> bool {
        match self.app_settings.language {
            Language::System => system_en,
            Language::It => false,
            Language::En => true,
        }
    }

    /// Advances the clock and renders the next [`Frame`] for `viewport`.
    /// Returns `(frame, arrived_now)`.
    pub fn step_frame(
        &mut self,
        now: Instant,
        viewport: Viewport,
        backend_label: &'static str,
        blur_enabled: bool,
        system_dark: bool,
    ) -> (Frame, bool) {
        let vp_changed = self.last_viewport != Some(viewport);
        if vp_changed {
            self.last_viewport = Some(viewport);
            self.prepared = false;
        }
        self.ensure_prepared(viewport);

        self.audio.poll_sync(now);

        let bg = if self.is_dark(system_dark) {
            Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF)
        } else {
            Color::from_rgba8(0xF3, 0xF5, 0xF8, 0xFF)
        };
        let period = self.clock.period();
        let mut frame = Frame::new(viewport.width.max(1), viewport.height.max(1), viewport.scale, bg, period);

        let mut arrived_now = false;
        let mut clock_mode = self.clock.mode();

        if let Some(mut active) = self.active_spin.take() {
            let ft = if active.restart_needed {
                let ft = self.clock.tick_restart(now);
                active.start_clock_t = ft.t;
                active.w0_wall = self.clock.vsync_instant(ft.vsync).unwrap_or(now);
                active.restart_needed = false;
                ft
            } else {
                self.clock.tick(now)
            };
            self.dropped_frames = self.dropped_frames.saturating_add(ft.dropped);
            clock_mode = ft.mode;

            let t = (ft.t - active.start_clock_t).max(0.0);
            active.last_t = t;
            active.last_wall = now;
            active.choreo.render(&mut frame, t);

            self.audio.schedule_spin_events(
                active.w0_wall,
                now,
                active.choreo.events(),
                &self.doc.settings.sounds,
                frame.motion_blur.map_or(0.0, |b| b.omega),
            );

            if t >= active.choreo.duration() {
                self.rest = active.choreo.rest();
                self.idle_since = now;
                let shown_id = match active.choreo.shown() {
                    Shown::Single(id) => id,
                    Shown::Ranking(ids) => ids.first().copied().unwrap_or(active.outcome.selected),
                };
                let winner_text = self
                    .doc
                    .entry(shown_id)
                    .or_else(|| self.doc.entry(active.outcome.selected))
                    .map_or_else(|| "?".to_owned(), |e| e.text.clone());
                self.pending_result = Some(PendingResult { outcome: active.outcome, winner_text });
                arrived_now = true;
            } else {
                self.active_spin = Some(active);
            }
        } else {
            let idle_dt = if self.picker.idle_animates() {
                let ft = self.clock.tick(now);
                self.dropped_frames = self.dropped_frames.saturating_add(ft.dropped);
                clock_mode = ft.mode;
                now.saturating_duration_since(self.idle_since).as_secs_f64()
            } else {
                0.0
            };
            self.picker.render_idle(&mut frame, self.rest, idle_dt);
        }

        if self.show_debug_overlay {
            let am = self.audio.metrics();
            let stats = DebugStats {
                backend: backend_label,
                period_ms: self.clock.period() * 1000.0,
                clock_mode,
                dropped_frames: self.dropped_frames,
                blur_active: blur_enabled && frame.motion_blur.is_some(),
                audio_synced: am.synced,
                audio_latency_ms: am.l_cpal_ms,
                audio_xruns: am.xruns,
            };
            draw_debug_overlay(&mut frame, &mut self.assets.text, &stats);
        }

        self.scene_dirty = false;
        (frame, arrived_now)
    }

    /// Synchronously flushes any pending debounced writes to disk.
    pub fn flush_storage(&self) -> Result<(), StoreError> {
        self.autosave.flush()
    }

    fn ensure_prepared(&mut self, viewport: Viewport) {
        if self.prepared {
            return;
        }
        let view = ListView::new(&self.doc);
        let validated = self.picker.settings_schema().validate(&self.doc.picker_settings);
        match self.picker.prepare(&view, &validated, viewport, &mut self.assets) {
            Ok(()) => self.prepare_error = None,
            Err(err) => self.prepare_error = Some(err),
        }
        self.prepared = true;
    }

    fn invalidate_scene_and_save(&mut self) {
        self.prepared = false;
        self.scene_dirty = true;
        self.refresh_summaries();
        self.autosave.schedule_list(self.doc.clone());
    }

    fn set_active_doc(&mut self, doc: ListDoc, now: Instant) {
        self.doc = doc;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.pending_result = None;
        self.hover_label = None;
        self.rest = 0.0;
        self.idle_since = now;
        self.prepared = false;
        self.scene_dirty = true;
        self.app_settings.active_list_id = Some(self.doc.id);
        self.refresh_summaries();
        self.autosave.schedule_settings(self.app_settings.clone());
    }

    fn refresh_summaries(&mut self) {
        if let Ok(scan) = self.store.scan_lists() {
            self.summaries = scan.lists;
        }
        // Keep unsaved in-memory edits visible in list summary right away before debounce fires.
        if let Some(pos) = self.summaries.iter().position(|s| s.id == self.doc.id) {
            self.summaries[pos] = ListSummary::from_doc(&self.doc);
        } else {
            self.summaries.insert(0, ListSummary::from_doc(&self.doc));
        }
        self.summaries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
    }
}

fn starter_list() -> ListDoc {
    let mut doc = ListDoc::new("Pranzo");
    doc.entries = STARTER_ITEMS.into_iter().map(Entry::new).collect();
    doc
}

impl std::fmt::Debug for AppController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppController")
            .field("active_list", &self.doc.id)
            .field("entries", &self.doc.entries.len())
            .field("spinning", &self.is_spinning())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use crate::fonts::bundled_assets;
    use sorte_audio::AudioController;
    use sorte_store::AppPaths;

    fn test_ctrl() -> (TempDir, AppController, Instant) {
        let dir = TempDir::new().expect("tempdir");
        let paths = AppPaths::with_dirs(dir.path().join("cfg"), dir.path().join("data"));
        let store = Store::open(paths).expect("open store");
        let assets = bundled_assets().expect("bundled assets");
        let now = Instant::now();
        let ctrl = AppController::new(store, AudioController::silent(), assets, now).expect("init controller");
        (dir, ctrl, now)
    }

    #[test]
    fn first_launch_creates_starter_list_and_supports_paste_undo_redo() {
        let (_dir, mut ctrl, _now) = test_ctrl();
        assert_eq!(ctrl.doc().title, "Pranzo");
        assert_eq!(ctrl.doc().entries.len(), 6);
        assert!(ctrl.can_spin());

        assert!(ctrl.add_entries_from_input("Tacos\n\n  Gnocchi \n"));
        assert_eq!(ctrl.doc().entries.len(), 8);
        assert!(ctrl.can_undo());

        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().entries.len(), 6);
        assert!(ctrl.can_redo());

        assert!(ctrl.redo());
        assert_eq!(ctrl.doc().entries.len(), 8);

        ctrl.flush_storage().expect("flush");
    }

    #[test]
    fn spin_arrives_records_result_action_and_stop_preserves_outcome() {
        let (_dir, mut ctrl, start) = test_ctrl();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert!(ctrl.set_spin_duration(2));

        let (_frame0, arrived0) = ctrl.step_frame(start, vp, "vello-cpu", false, true);
        assert!(!arrived0);

        assert!(ctrl.start_spin(None, start));
        assert!(ctrl.is_spinning());

        // Step first spin frame to anchor the clock, then request manual stop.
        let mut t = start + Duration::from_millis(16);
        let (_, arrived) = ctrl.step_frame(t, vp, "vello-cpu", false, true);
        assert!(!arrived);

        let target_before_stop = ctrl.active_spin.as_ref().unwrap().outcome.selected;
        assert!(ctrl.stop_spin(t));

        // Step until arrival completes.
        let mut finished = false;
        for _ in 0..300 {
            t += Duration::from_millis(16);
            let (_, arrived) = ctrl.step_frame(t, vp, "vello-cpu", false, true);
            if arrived {
                finished = true;
                break;
            }
        }
        assert!(finished, "stopped spin should complete cleanly within 5s");
        assert!(!ctrl.is_spinning());

        let pending = ctrl.pending_result().expect("pending result").clone();
        assert_eq!(pending.outcome.selected, target_before_stop);

        ctrl.apply_result_action(ResultAction::HideChoice);
        assert!(ctrl.pending_result().is_none());
        assert_eq!(ctrl.doc().history.len(), 1);
        assert_eq!(ctrl.doc().visible_entries().count(), 5);

        // Undoing HideChoice brings the hidden entry back while preserving history.
        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().visible_entries().count(), 6);
        assert_eq!(ctrl.doc().history.len(), 1);
    }

    #[test]
    fn list_switching_duplication_and_deletion_work_cleanly() {
        let (_dir, mut ctrl, now) = test_ctrl();
        let first_id = ctrl.doc().id;

        ctrl.duplicate_current_list(now).expect("duplicate");
        assert_ne!(ctrl.doc().id, first_id);
        assert_eq!(ctrl.summaries().len(), 2);

        ctrl.switch_list(first_id, now).expect("switch back");
        assert_eq!(ctrl.doc().id, first_id);

        ctrl.delete_list(first_id, now).expect("delete first");
        assert_ne!(ctrl.doc().id, first_id);
        assert_eq!(ctrl.summaries().len(), 1);
    }
}
