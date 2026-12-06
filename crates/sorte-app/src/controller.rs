//! Headless application state machine connecting `sorte-core`, `sorte-store`,
//! `sorte-pickers` (via `PickerRegistry`), `sorte-anim::FrameClock`, and `sorte-audio`.

use std::borrow::Cow;
use std::ops::RangeInclusive;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::Utc;
use peniko::Color;
use rand::seq::SliceRandom;
use serde_json::{Value, json};
use sorte_anim::clock::FrameClock;
use sorte_core::{
    Edit, Entry, EntryId, ListDoc, ListId, ListSettings, Outcome, ResultAction, SPIN_DURATION_SECS, SoundChoice,
    WEIGHT_RANGE, apply_result, draw, entries_from_lines, os_rng,
};
use sorte_pickers::{
    Assets, Choreography, CosmeticRng, Frame, Gesture, ListView, Picker, PickerError, PointerEvent, SettingField,
    Shown, SpinRequest, Viewport,
};
use sorte_stage::{DebugStats, draw_debug_overlay};
use sorte_store::{
    AppSettings, AutosaveWorker, IoChannel, IoOp, IoReport, Language, ListSummaries, ListSummary, SettingsIssue,
    StartupReport, Store, StoreError, ThemeMode, WindowSize,
};

use crate::locale::{UiLanguage, resolve_language};
use crate::notices::{Notice, Notices, Reason, Warning, startup_warnings};
use crate::registry::PickerRegistry;
use crate::stop_splice::StopSplice;
use crate::undo::UndoHistory;

/// Default titles and items sourced from the active UI language when seeding new lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSeeds {
    /// Title for the first-launch or last-deleted starter list.
    pub starter_title: String,
    /// Entries for the starter list.
    pub starter_items: Vec<String>,
    /// Default title when creating a new blank list.
    pub new_list_title: String,
    /// Default placeholder entries when creating a new list.
    pub new_list_items: Vec<String>,
}

/// Result of pressing Spin when a draw succeeds, held until user closes the result overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingResult {
    /// Core outcome selected before animation began.
    pub outcome: Outcome,
    /// Display text for the drawn entry.
    pub winner_text: String,
}

/// Reason the active picker cannot currently spin the active list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinBlock {
    /// Fewer visible entries than the picker's minimum.
    TooFewEntries {
        #[allow(dead_code)]
        visible: usize,
        min: usize,
    },
    /// More visible entries than the picker's maximum.
    TooManyEntries {
        #[allow(dead_code)]
        visible: usize,
        max: usize,
    },
    /// The picker rejected the list for another reason.
    PickerRefused,
}

impl SpinBlock {
    /// Maps a [`PickerError`] to the UI-facing spin-block reason.
    pub fn from_error(err: &PickerError) -> Self {
        match err {
            PickerError::EntryCount { count, accepted } if *count < *accepted.start() => {
                Self::TooFewEntries { visible: *count, min: *accepted.start() }
            }
            PickerError::EntryCount { count, accepted } if *count > *accepted.end() => {
                Self::TooManyEntries { visible: *count, max: *accepted.end() }
            }
            _ => Self::PickerRefused,
        }
    }
}

/// Registered picker summary prepared for UI display and selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerOptionView {
    /// Stable picker identifier.
    pub id: String,
    /// Localized picker name.
    pub name: String,
    /// Whether this picker supports the current list's enabled entry count.
    pub enabled: bool,
    /// Inclusive visible-entry count range accepted by this picker.
    pub entries: RangeInclusive<usize>,
    /// Whether this picker is active on the current list.
    pub active: bool,
}

/// Typed schema-driven setting value for rendering the Aspetto panel generically.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerFieldKind {
    Bool(bool),
    Int { value: i64, min: i64, max: i64 },
    Float { value: f64, min: f64, max: f64, step: f64 },
    Choice { selected: String, options: Vec<(String, String)> },
}

/// Schema field + current validated value rendered by the Aspetto panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerFieldView {
    /// JSON key inside `ListDoc::picker_settings`.
    pub key: String,
    /// Localized field label.
    pub label: String,
    /// Typed field metadata and validated current value.
    pub kind: PickerFieldKind,
}

const UI_DELAY_PERIODS: f64 = 2.0;

/// Active choreography state while a spin is in flight.
struct ActiveSpin {
    choreo: Box<dyn Choreography>,
    outcome: Outcome,
    w0_wall: Instant,
    origin_clock_t: Option<f64>,
    last_t: Option<f64>,
    #[cfg_attr(not(test), allow(dead_code))]
    stop_at: Option<f64>,
}

/// Live drag preview kept out of `ListDoc`, `UndoHistory`, and autosave until slider release.
#[derive(Clone, Debug, PartialEq)]
enum SliderPreview {
    SpinDuration(u32),
    PickerSetting { key: String, value: Value },
}

/// Dependencies and startup recovery state passed into [`AppController::new`].
pub struct ControllerInit {
    /// Opened store backing persistence.
    pub store: Store,
    /// Non-fatal startup recovery report (`settings`, `lists`, issues).
    pub startup: StartupReport,
    /// Audio controller initialized from startup settings.
    pub audio: sorte_audio::AudioController,
    /// Bundled font and picker assets.
    pub assets: Assets,
    /// Cross-thread channel for background autosave failure/recovery reports.
    pub io: IoChannel,
    /// Available picker implementations.
    pub registry: PickerRegistry,
    /// Localized default titles and entries for newly created lists.
    pub seeds: ListSeeds,
}

/// Controller owning application state, persistence, audio, and picker lifecycle.
pub struct AppController {
    store: Store,
    autosave: AutosaveWorker,
    io_reports: mpsc::Receiver<IoReport>,
    app_settings: AppSettings,
    persist_settings: bool,
    /// The OS's language, which the "System" language preference follows.
    os_language: UiLanguage,
    seeds: ListSeeds,
    summaries: ListSummaries,
    doc: ListDoc,
    history: UndoHistory,

    registry: PickerRegistry,
    picker: Box<dyn Picker>,
    assets: Assets,
    clock: FrameClock,
    audio: sorte_audio::AudioController,

    rest: f64,
    idle_since: Instant,
    last_viewport: Option<Viewport>,
    prepared: bool,
    prepare_error: Option<PickerError>,
    ui_refresh: bool,
    scene_dirty: bool,
    /// The scene's background, as the UI's theme reports it (`set_stage_bg`).
    stage_bg: Color,
    show_debug_overlay: bool,
    dropped_frames: u32,
    hover_label: Option<String>,
    notices: Notices,

    active_spin: Option<ActiveSpin>,
    pending_result: Option<PendingResult>,
    slider_preview: Option<SliderPreview>,
}

impl AppController {
    /// Builds the controller from startup recovery results, never failing on corrupt files or read-only storage.
    pub fn new(init: ControllerInit, now: Instant) -> Self {
        let ControllerInit { store, startup, audio, assets, io, registry, seeds } = init;
        let mut app_settings = startup.settings.clone();
        let persist_settings = startup.settings_issue.as_ref().is_none_or(SettingsIssue::allows_saving);

        let mut notices = Notices::default();
        for warning in startup_warnings(&startup, &store.paths().lists_dir()) {
            notices.push(warning);
        }

        let autosave = AutosaveWorker::with_reporter(store.clone(), io.reporter);

        let doc = if let Some(active_id) = app_settings.active_list_id
            && let Ok(loaded) = store.load_list(active_id)
        {
            loaded
        } else if let Some(first) = startup.lists.first()
            && let Ok(loaded) = store.load_list(first.id)
        {
            loaded
        } else {
            let starter = starter_list(&seeds);
            autosave.schedule_list(starter.clone());
            starter
        };

        app_settings.active_list_id = Some(doc.id);

        let mut summaries = ListSummaries::new(startup.lists);
        summaries.upsert(ListSummary::from_doc(&doc));
        let picker = registry.instantiate_or_default(&doc.picker);

        let ctrl = Self {
            store,
            autosave,
            io_reports: io.reports,
            app_settings,
            persist_settings,
            os_language: UiLanguage::En,
            seeds,
            summaries,
            doc,
            history: UndoHistory::default(),
            registry,
            picker,
            assets,
            clock: FrameClock::new(),
            audio,
            rest: 0.0,
            idle_since: now,
            last_viewport: None,
            prepared: false,
            prepare_error: None,
            ui_refresh: false,
            scene_dirty: true,
            // The dark stage, until the UI reports its colour.
            stage_bg: Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF),
            show_debug_overlay: false,
            dropped_frames: 0,
            hover_label: None,
            notices,
            active_spin: None,
            pending_result: None,
            slider_preview: None,
        };
        ctrl.save_settings_later();
        ctrl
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
        self.summaries.as_slice()
    }

    /// Returns `true` while a choreography is running.
    pub fn is_spinning(&self) -> bool {
        self.active_spin.is_some()
    }

    /// Returns why the active picker cannot currently stage the list, if blocked.
    pub fn spin_block(&self) -> Option<SpinBlock> {
        let visible = self.doc.visible_entries().count();
        if let Err(err) = self.picker.meta().accepts(visible) {
            return Some(SpinBlock::from_error(&err));
        }
        self.prepare_error.as_ref().map(SpinBlock::from_error)
    }

    /// Returns `true` when the active picker can currently stage the list.
    pub fn can_spin(&self) -> bool {
        self.spin_block().is_none()
    }

    /// Returns `true` once after `ensure_prepared` changed the cached prepare error.
    pub fn take_ui_refresh(&mut self) -> bool {
        std::mem::replace(&mut self.ui_refresh, false)
    }

    /// Returns `true` if `undo()` can be invoked.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Returns `true` if `redo()` can be invoked.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Returns the pending drawn result awaiting confirmation in the overlay, if any.
    pub fn pending_result(&self) -> Option<&PendingResult> {
        self.pending_result.as_ref()
    }

    /// Returns the entry text under the cursor when hovering a slice.
    pub fn hover_label(&self) -> Option<&str> {
        self.hover_label.as_deref()
    }

    /// Returns active non-fatal notices in display order.
    pub fn notices(&self) -> &[Notice] {
        self.notices.as_slice()
    }

    /// Dismisses the notice with `id`, returning whether one was removed.
    pub fn dismiss_notice(&mut self, id: u32) -> bool {
        self.notices.dismiss(id)
    }

    /// Drains pending background save failure/recovery reports into active notices.
    pub fn drain_io_reports(&mut self) -> bool {
        let mut changed = false;
        while let Ok(report) = self.io_reports.try_recv() {
            match report {
                IoReport::Failed { op, kind, .. } => {
                    let reason = Reason::from_failure(kind);
                    let warning = match op {
                        IoOp::SaveSettings => Warning::SettingsSaveFailed { reason },
                        IoOp::SaveList(id) => {
                            let title = if self.doc.id == id {
                                self.doc.title.clone()
                            } else if let Some(s) = self.summaries.get(id) {
                                s.title.clone()
                            } else {
                                id.to_string()
                            };
                            Warning::ListSaveFailed { list: id, title, reason }
                        }
                    };
                    self.notices.push(warning);
                    changed = true;
                }
                IoReport::Recovered { op } => {
                    if self.notices.resolve_save(op) {
                        changed = true;
                    }
                }
            }
        }
        changed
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

    /// Returns registered pickers and their eligibility for the current list's active entries.
    pub fn picker_options(&self) -> Vec<PickerOptionView> {
        let lang = self.ui_language().picker_language();
        let count = self.doc.visible_entries().count();
        self.registry
            .all()
            .iter()
            .map(|entry| {
                let meta = entry.meta();
                PickerOptionView {
                    id: meta.id.to_owned(),
                    name: meta.name.get(lang).to_owned(),
                    enabled: meta.accepts(count).is_ok(),
                    entries: meta.entries.clone(),
                    active: meta.id == self.picker.meta().id,
                }
            })
            .collect()
    }

    /// Returns the spin duration currently displayed (live drag preview, or document setting).
    pub fn shown_spin_duration(&self) -> u32 {
        match self.slider_preview {
            Some(SliderPreview::SpinDuration(secs)) => secs,
            _ => self.doc.settings.spin_duration_secs,
        }
    }

    /// Generates UI field descriptors from the active picker's [`sorte_pickers::SettingsSchema`].
    pub fn picker_schema_fields(&self) -> Vec<PickerFieldView> {
        let lang = self.ui_language().picker_language();
        let schema = self.picker.settings_schema();
        let effective = self.effective_picker_settings();
        let validated = schema.validate(&effective);
        schema
            .fields()
            .iter()
            .map(|field| {
                let kind = match field {
                    SettingField::Bool(f) => PickerFieldKind::Bool(validated.bool(f)),
                    SettingField::Int(f) => PickerFieldKind::Int { value: validated.int(f), min: f.min, max: f.max },
                    SettingField::Float(f) => {
                        PickerFieldKind::Float { value: validated.float(f), min: f.min, max: f.max, step: f.step }
                    }
                    SettingField::Choice(f) => PickerFieldKind::Choice {
                        selected: validated.choice(f).to_owned(),
                        options: f.options.iter().map(|o| (o.key.to_owned(), o.label.get(lang).to_owned())).collect(),
                    },
                };
                PickerFieldView { key: field.key().to_owned(), label: field.label().get(lang).to_owned(), kind }
            })
            .collect()
    }

    /// Switches the active list's picker (undoable) when compatible with the current entry count.
    pub fn select_picker(&mut self, id: &str, now: Instant) -> bool {
        if self.is_spinning() || self.picker.meta().id == id {
            return false;
        }
        let Some(entry) = self.registry.find(id) else {
            return false;
        };
        if entry.meta().accepts(self.doc.visible_entries().count()).is_err() {
            return false;
        }
        let settings = self.doc.picker_settings.clone();
        if self.apply_edit(Edit::SetPicker { picker: id.to_owned(), settings }) {
            self.rest = 0.0;
            self.idle_since = now;
            return true;
        }
        false
    }

    /// Selects the registered picker at zero-based shortcut index (`Ctrl+1` => `0`).
    pub fn select_picker_by_index(&mut self, idx: usize, now: Instant) -> bool {
        let Some(id) = self.registry.get(idx).map(|e| e.meta().id) else {
            return false;
        };
        self.select_picker(id, now)
    }

    /// Updates a boolean picker setting defined in the active picker's schema.
    pub fn set_picker_bool(&mut self, key: &str, value: bool) -> bool {
        let schema = self.picker.settings_schema();
        let Some(SettingField::Bool(_)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        self.update_picker_setting_value(key, json!(value))
    }

    /// Updates an integer picker setting defined in the active picker's schema.
    pub fn set_picker_int(&mut self, key: &str, value: i64) -> bool {
        self.clear_slider_preview();
        let schema = self.picker.settings_schema();
        let Some(SettingField::Int(f)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        self.update_picker_setting_value(key, json!(value.clamp(f.min, f.max)))
    }

    /// Updates a float picker setting defined in the active picker's schema.
    pub fn set_picker_float(&mut self, key: &str, value: f64) -> bool {
        self.clear_slider_preview();
        if !value.is_finite() {
            return false;
        }
        let schema = self.picker.settings_schema();
        let Some(SettingField::Float(f)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        self.update_picker_setting_value(key, json!(value.clamp(f.min, f.max)))
    }

    /// Previews an integer picker setting while dragging without mutating the document or undo stack.
    pub fn preview_picker_int(&mut self, key: &str, value: i64) -> bool {
        if self.is_spinning() {
            return false;
        }
        let schema = self.picker.settings_schema();
        let Some(SettingField::Int(f)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        let clamped = value.clamp(f.min, f.max);
        let current = schema.validate(&self.effective_picker_settings()).int(f);
        if clamped == current {
            return false;
        }
        self.set_picker_setting_preview(key, json!(clamped))
    }

    /// Previews a float picker setting while dragging without mutating the document or undo stack.
    pub fn preview_picker_float(&mut self, key: &str, value: f64) -> bool {
        if self.is_spinning() || !value.is_finite() {
            return false;
        }
        let schema = self.picker.settings_schema();
        let Some(SettingField::Float(f)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        let clamped = value.clamp(f.min, f.max);
        let current = schema.validate(&self.effective_picker_settings()).float(f);
        if clamped == current {
            return false;
        }
        self.set_picker_setting_preview(key, json!(clamped))
    }

    /// Updates a choice picker setting defined in the active picker's schema.
    pub fn set_picker_choice(&mut self, key: &str, value: &str) -> bool {
        let schema = self.picker.settings_schema();
        let Some(SettingField::Choice(f)) = schema.fields().iter().find(|f| f.key() == key) else {
            return false;
        };
        if !f.options.iter().any(|o| o.key == value) {
            return false;
        }
        self.update_picker_setting_value(key, json!(value))
    }

    fn update_picker_setting_value(&mut self, key: &str, new_val: Value) -> bool {
        let mut obj = self.doc.picker_settings.as_object().cloned().unwrap_or_default();
        if obj.get(key) == Some(&new_val) {
            return false;
        }
        obj.insert(key.to_owned(), new_val);
        self.apply_edit(Edit::SetPickerSettings(Value::Object(obj)))
    }

    fn set_picker_setting_preview(&mut self, key: &str, new_val: Value) -> bool {
        self.clear_slider_preview();
        let doc_matches = self.doc.picker_settings.as_object().and_then(|o| o.get(key)) == Some(&new_val);
        if !doc_matches {
            self.slider_preview = Some(SliderPreview::PickerSetting { key: key.to_owned(), value: new_val });
        }
        self.prepared = false;
        self.scene_dirty = true;
        true
    }

    fn effective_picker_settings(&self) -> Cow<'_, Value> {
        if let Some(SliderPreview::PickerSetting { key, value }) = &self.slider_preview {
            let mut obj = self.doc.picker_settings.as_object().cloned().unwrap_or_default();
            obj.insert(key.clone(), value.clone());
            Cow::Owned(Value::Object(obj))
        } else {
            Cow::Borrowed(&self.doc.picker_settings)
        }
    }

    fn clear_slider_preview(&mut self) {
        if let Some(SliderPreview::PickerSetting { .. }) = self.slider_preview.take() {
            self.prepared = false;
            self.scene_dirty = true;
        }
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
        self.clear_slider_preview();
        match edit.apply(&mut self.doc) {
            Ok(inverse) => {
                self.history.record(inverse);
                self.sync_picker_instance();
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
        self.clear_slider_preview();
        let Some(edit) = self.history.take_undo() else {
            return false;
        };
        match edit.apply(&mut self.doc) {
            Ok(redo_edit) => {
                self.history.push_redo(redo_edit);
                self.sync_picker_instance();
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
        self.clear_slider_preview();
        let Some(edit) = self.history.take_redo() else {
            return false;
        };
        match edit.apply(&mut self.doc) {
            Ok(undo_edit) => {
                self.history.push_undo(undo_edit);
                self.sync_picker_instance();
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
        let trimmed = single_line(&title).trim().to_owned();
        if trimmed.is_empty() || trimmed == self.doc.title {
            return false;
        }
        self.apply_edit(Edit::SetTitle(trimmed))
    }

    /// Toggles visibility of entry `id`.
    pub fn toggle_entry_enabled(&mut self, id: EntryId) -> bool {
        let Some(entry) = self.doc.entry(id) else {
            return false;
        };
        let updated = Entry { enabled: !entry.enabled, ..entry.clone() };
        self.apply_edit(Edit::ReplaceEntry(updated))
    }

    /// Updates entry text for `id`.
    pub fn set_entry_text(&mut self, id: EntryId, text: String) -> bool {
        let Some(entry) = self.doc.entry(id) else {
            return false;
        };
        let normalized = single_line(&text);
        if entry.text == normalized {
            return false;
        }
        let updated = Entry { text: normalized, ..entry.clone() };
        self.apply_edit(Edit::ReplaceEntry(updated))
    }

    /// Adjusts weight of entry `id` by `delta`, clamped to [`WEIGHT_RANGE`].
    pub fn step_entry_weight(&mut self, id: EntryId, delta: i32) -> bool {
        let Some(entry) = self.doc.entry(id) else {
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

    /// Moves entry `id` to the position currently held by `onto`.
    pub fn move_entry(&mut self, id: EntryId, onto: EntryId) -> bool {
        let (Some(from), Some(to)) = (self.doc.index_of(id), self.doc.index_of(onto)) else {
            return false;
        };
        if from == to {
            return false;
        }
        self.apply_edit(Edit::MoveEntry { from, to })
    }

    /// Duplicates entry `id` right after itself with a fresh id and zero count.
    pub fn duplicate_entry(&mut self, id: EntryId) -> bool {
        if self.is_spinning() {
            return false;
        }
        let Some(index) = self.doc.index_of(id) else {
            return false;
        };
        let orig = &self.doc.entries[index];
        let copy = Entry { id: EntryId::random(), count: 0, ..orig.clone() };
        self.apply_edit(Edit::InsertEntries { at: index + 1, entries: vec![copy] })
    }

    /// Removes entry `id`.
    pub fn remove_entry(&mut self, id: EntryId) -> bool {
        let Some(index) = self.doc.index_of(id) else {
            return false;
        };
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

    /// Previews a spin duration (`1..=30` s) while dragging without creating an undo step or saving.
    pub fn preview_spin_duration(&mut self, secs: u32) -> bool {
        if self.is_spinning() {
            return false;
        }
        let clamped = secs.clamp(*SPIN_DURATION_SECS.start(), *SPIN_DURATION_SECS.end());
        if clamped == self.shown_spin_duration() {
            return false;
        }
        self.clear_slider_preview();
        if clamped != self.doc.settings.spin_duration_secs {
            self.slider_preview = Some(SliderPreview::SpinDuration(clamped));
        }
        true
    }

    /// Updates spin duration (`1..=30` s).
    pub fn set_spin_duration(&mut self, secs: u32) -> bool {
        self.clear_slider_preview();
        let clamped = secs.clamp(*SPIN_DURATION_SECS.start(), *SPIN_DURATION_SECS.end());
        if clamped == self.doc.settings.spin_duration_secs {
            return false;
        }
        let next = ListSettings { spin_duration_secs: clamped, ..self.doc.settings.clone() };
        self.apply_edit(Edit::SetSettings(next))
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
        self.touch_summary();
        self.autosave.schedule_list(self.doc.clone());
    }

    /// Starts a new fair draw + choreography, or returns `false` if unavailable/already spinning.
    pub fn start_spin(&mut self, fling: Option<f64>, now: Instant) -> bool {
        self.clear_slider_preview();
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
        let preroll = if fling.is_some() { 0.0 } else { self.audio.preroll_s(self.ui_delay_s()) };
        let w0 = now + Duration::from_secs_f64(preroll);
        self.audio.begin_spin();
        self.audio.schedule_spin_events(w0, now, choreo.events(), &self.doc.settings.sounds, fling.unwrap_or(0.0));

        self.active_spin =
            Some(ActiveSpin { choreo, outcome, w0_wall: w0, origin_clock_t: None, last_t: None, stop_at: None });
        self.hover_label = None;
        self.scene_dirty = true;
        true
    }

    /// Accelerates an active spin toward a quick settle on the exact same outcome (`F7` / Stop button).
    pub fn stop_spin(&mut self, now: Instant) -> bool {
        let Some(mut active) = self.active_spin.take() else {
            return false;
        };
        self.audio.poll_sync(now);
        let lead = self.audio.preroll_s(self.ui_delay_s());
        let switch_at = (secs_between(active.w0_wall, now) + lead).max(0.0);
        let splice = match StopSplice::try_new(active.choreo, switch_at) {
            Ok(splice) => splice,
            Err(draw) => {
                active.choreo = draw;
                self.active_spin = Some(active);
                return false;
            }
        };
        let at = splice.at();
        let keep = splice.keep();
        active.choreo = Box::new(splice);
        active.stop_at = Some(at);
        self.audio.on_manual_stop(active.choreo.events(), keep, at, &self.doc.settings.sounds, active.w0_wall, now);
        self.active_spin = Some(active);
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
                self.history.record(undo_edit);
                self.prepared = false;
                self.scene_dirty = true;
            }
            self.touch_summary();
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
        match self.store.load_list(id) {
            Ok(loaded) => {
                self.set_active_doc(loaded, now);
                Ok(())
            }
            Err(err) => {
                let reason = Reason::from_failure(err.failure_kind());
                self.notices.push(Warning::OpenFailed { path: self.store.paths().list_path(id), reason });
                if matches!(reason, Reason::Damaged | Reason::Missing) {
                    self.summaries.remove(id);
                }
                Err(err)
            }
        }
    }

    /// Updates localized defaults used when creating a new list or falling back to a starter.
    pub fn set_list_seeds(&mut self, seeds: ListSeeds) {
        self.seeds = seeds;
    }

    /// Creates, saves, and activates a new list with placeholder entries.
    pub fn create_new_list(&mut self, title: String, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        let normalized = single_line(&title);
        let clean = normalized.trim();
        let mut doc = ListDoc::new(if clean.is_empty() { self.seeds.new_list_title.as_str() } else { clean });
        doc.entries = self.seeds.new_list_items.iter().map(|item| Entry::new(item.as_str())).collect();
        self.autosave.schedule_list(doc.clone());
        self.set_active_doc(doc, now);
        Ok(())
    }

    /// Duplicates the active list under a fresh UUID and activates the copy.
    pub fn duplicate_current_list(&mut self, title: String, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        let ts = Utc::now();
        let normalized = single_line(&title);
        let clean = normalized.trim();
        let mut copy = self.doc.clone();
        copy.id = ListId::random();
        copy.title = if clean.is_empty() { self.doc.title.clone() } else { clean.to_owned() };
        copy.created_at = ts;
        copy.updated_at = ts;
        self.autosave.schedule_list(copy.clone());
        self.set_active_doc(copy, now);
        Ok(())
    }

    /// Deletes a saved list; creates a starter list if it was the last remaining one.
    pub fn delete_list(&mut self, id: ListId, now: Instant) -> Result<(), StoreError> {
        if self.is_spinning() {
            return Ok(());
        }
        self.flush_storage()?;
        if let Err(err) = self.store.delete_list(id) {
            let title = self.summaries.get(id).map_or_else(|| id.to_string(), |s| s.title.clone());
            self.notices.push(Warning::ListDeleteFailed { title, reason: Reason::from_failure(err.failure_kind()) });
            return Err(err);
        }
        self.summaries.remove(id);

        if self.doc.id == id {
            if let Some(first) = self.summaries.first()
                && let Ok(next) = self.store.load_list(first.id)
            {
                self.set_active_doc(next, now);
            } else {
                let starter = starter_list(&self.seeds);
                self.autosave.schedule_list(starter.clone());
                self.set_active_doc(starter, now);
            }
        }
        Ok(())
    }

    /// Updates global theme preference.
    pub fn set_pref_theme(&mut self, theme: ThemeMode) {
        self.app_settings.theme = theme;
        self.scene_dirty = true;
        self.save_settings_later();
    }

    /// Updates global language preference.
    pub fn set_pref_language(&mut self, lang: Language) {
        self.app_settings.language = lang;
        self.save_settings_later();
    }

    /// Previews master audio volume (`0.0..=1.0`) while dragging without scheduling a save.
    pub fn preview_pref_volume(&mut self, volume: f32) {
        self.apply_pref_volume(volume);
    }

    /// Updates master audio volume (`0.0..=1.0`) and schedules a settings save.
    pub fn set_pref_volume(&mut self, volume: f32) {
        self.apply_pref_volume(volume);
        self.save_settings_later();
    }

    fn apply_pref_volume(&mut self, volume: f32) {
        let clamped = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.85 };
        self.app_settings.master_volume = clamped;
        self.audio.set_master_volume(clamped);
    }

    /// Updates reduce-motion preference.
    pub fn set_pref_reduce_motion(&mut self, reduce: bool) {
        self.app_settings.reduce_motion = reduce;
        self.save_settings_later();
    }

    /// Previews audio latency calibration offset (`-100..=100` ms) while dragging without scheduling a save.
    pub fn preview_pref_trim_ms(&mut self, trim_ms: i32) {
        self.apply_pref_trim_ms(trim_ms);
    }

    /// Updates audio latency calibration offset (`-100..=100` ms) and schedules a settings save.
    pub fn set_pref_trim_ms(&mut self, trim_ms: i32) {
        self.apply_pref_trim_ms(trim_ms);
        self.save_settings_later();
    }

    fn apply_pref_trim_ms(&mut self, trim_ms: i32) {
        let clamped = trim_ms.clamp(-100, 100);
        self.app_settings.audio_trim_ms = clamped;
        self.audio.set_trim_ms(f64::from(clamped));
    }

    /// Saves latest window dimensions across launches.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.app_settings.window_size = Some(WindowSize { width, height });
            self.save_settings_later();
        }
    }

    fn save_settings_later(&self) {
        if self.persist_settings {
            self.autosave.schedule_settings(self.app_settings.clone());
        }
    }

    /// Sets the colour the scene is painted on, as the UI's theme reports it (`[r, g, b, a]`).
    /// Returns whether it changed; a change marks the scene dirty.
    pub fn set_stage_bg(&mut self, rgba: [u8; 4]) -> bool {
        let [r, g, b, a] = rgba;
        let color = Color::from_rgba8(r, g, b, a);
        if color == self.stage_bg {
            return false;
        }
        self.stage_bg = color;
        self.scene_dirty = true;
        true
    }

    /// Sets the OS's language, which the "System" language preference follows. It is English
    /// until this is called.
    pub fn set_os_language(&mut self, lang: UiLanguage) {
        self.os_language = lang;
    }

    /// Returns the language the interface is shown in: the language preference, or with
    /// "System" the OS's language.
    pub fn ui_language(&self) -> UiLanguage {
        resolve_language(self.app_settings.language, self.os_language)
    }

    /// Advances the clock and renders the next [`Frame`] for `viewport`.
    /// Returns `(frame, arrived_now)`.
    pub fn step_frame(
        &mut self,
        now: Instant,
        viewport: Viewport,
        backend_label: &'static str,
        blur_enabled: bool,
    ) -> (Frame, bool) {
        let vp_changed = self.last_viewport != Some(viewport);
        if vp_changed {
            self.last_viewport = Some(viewport);
            self.prepared = false;
        }
        self.ensure_prepared(viewport);

        self.audio.poll_sync(now);

        let period = self.clock.period();
        let mut frame =
            Frame::new(viewport.width.max(1), viewport.height.max(1), viewport.scale, self.stage_bg, period);

        let mut arrived_now = false;
        let mut clock_mode = self.clock.mode();

        if let Some(mut active) = self.active_spin.take() {
            let (ft, origin) = match active.origin_clock_t {
                Some(origin) => (self.clock.tick(now), origin),
                None => {
                    let ft = self.clock.tick_restart(now);
                    let origin = self.clock.t_at(active.w0_wall);
                    active.origin_clock_t = Some(origin);
                    (ft, origin)
                }
            };
            self.dropped_frames = self.dropped_frames.saturating_add(ft.dropped);
            clock_mode = ft.mode;

            let t = ft.t - origin;
            if t < 0.0 {
                self.picker.render_idle(&mut frame, self.rest, 0.0);
                active.last_t = None;
            } else {
                active.choreo.render(&mut frame, t);
                active.last_t = Some(t);
            }

            self.audio.schedule_spin_events(
                active.w0_wall,
                now,
                active.choreo.events(),
                &self.doc.settings.sounds,
                frame.motion_blur.map_or(0.0, |b| b.omega),
            );

            if active.last_t.is_some_and(|t| t >= active.choreo.duration()) {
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
            let preroll_ms = self.audio.preroll_s(self.ui_delay_s()) * 1000.0;
            let stats = debug_stats(
                backend_label,
                self.clock.period() * 1000.0,
                clock_mode,
                self.dropped_frames,
                blur_enabled && frame.motion_blur.is_some(),
                &am,
                preroll_ms,
            );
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
        let effective = self.effective_picker_settings();
        let validated = self.picker.settings_schema().validate(&effective);
        let new_error = self.picker.prepare(&view, &validated, viewport, &mut self.assets).err();
        if new_error != self.prepare_error {
            self.prepare_error = new_error;
            self.ui_refresh = true;
        }
        self.prepared = true;
    }

    fn sync_picker_instance(&mut self) {
        if self.picker.meta().id != self.doc.picker {
            self.picker = self.registry.instantiate_or_default(&self.doc.picker);
            self.prepare_error = None;
            self.prepared = false;
        }
    }

    fn invalidate_scene_and_save(&mut self) {
        self.prepared = false;
        self.scene_dirty = true;
        self.touch_summary();
        self.autosave.schedule_list(self.doc.clone());
    }

    fn set_active_doc(&mut self, doc: ListDoc, now: Instant) {
        self.clear_slider_preview();
        self.doc = doc;
        self.history.clear();
        self.pending_result = None;
        self.hover_label = None;
        self.rest = 0.0;
        self.idle_since = now;
        self.picker = self.registry.instantiate_or_default(&self.doc.picker);
        self.prepare_error = None;
        self.prepared = false;
        self.scene_dirty = true;
        self.app_settings.active_list_id = Some(self.doc.id);
        self.touch_summary();
        self.save_settings_later();
    }

    fn ui_delay_s(&self) -> f64 {
        UI_DELAY_PERIODS * self.clock.period()
    }

    fn touch_summary(&mut self) {
        self.summaries.upsert(ListSummary::from_doc(&self.doc));
    }
}

fn secs_between(from: Instant, to: Instant) -> f64 {
    if to >= from { to.duration_since(from).as_secs_f64() } else { -from.duration_since(to).as_secs_f64() }
}

fn debug_stats(
    backend: &'static str,
    period_ms: f64,
    clock_mode: sorte_anim::clock::Mode,
    dropped_frames: u32,
    blur_active: bool,
    audio: &sorte_audio::AudioMetrics,
    preroll_ms: f64,
) -> DebugStats {
    DebugStats {
        backend,
        period_ms,
        clock_mode,
        dropped_frames,
        blur_active,
        audio_synced: audio.synced,
        audio_latency_ms: audio.l_cpal_ms,
        audio_xruns: audio.xruns,
        audio_late_ticks: audio.late_ticks,
        audio_limit_errors: audio.limit_errors,
        audio_preroll_ms: preroll_ms,
    }
}

fn single_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

fn starter_list(seeds: &ListSeeds) -> ListDoc {
    let mut doc = ListDoc::new(seeds.starter_title.as_str());
    doc.entries = seeds.starter_items.iter().map(|item| Entry::new(item.as_str())).collect();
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

    use sorte_pickers::LocalizedStr;

    use super::*;
    use crate::test_support::test_controller;

    #[test]
    fn first_launch_creates_starter_list_and_supports_paste_undo_redo() {
        let (_dir, mut ctrl, _now) = test_controller();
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
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert!(ctrl.set_spin_duration(2));

        let (_frame0, arrived0) = ctrl.step_frame(start, vp, "vello-cpu", false);
        assert!(!arrived0);

        assert!(ctrl.start_spin(None, start));
        assert!(ctrl.is_spinning());

        let mut t = start + Duration::from_millis(16);
        let (_, arrived) = ctrl.step_frame(t, vp, "vello-cpu", false);
        assert!(!arrived);

        let target_before_stop = ctrl.active_spin.as_ref().unwrap().outcome.selected;
        assert!(ctrl.stop_spin(t));

        let mut finished = false;
        for _ in 0..300 {
            t += Duration::from_millis(16);
            let (_, arrived) = ctrl.step_frame(t, vp, "vello-cpu", false);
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

        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().visible_entries().count(), 6);
        assert_eq!(ctrl.doc().history.len(), 1);
    }

    #[test]
    fn list_switching_duplication_and_deletion_work_cleanly() {
        let (_dir, mut ctrl, now) = test_controller();
        let first_id = ctrl.doc().id;

        ctrl.duplicate_current_list("Pranzo (copia)".into(), now).expect("duplicate");
        assert_ne!(ctrl.doc().id, first_id);
        assert_eq!(ctrl.summaries().len(), 2);

        ctrl.switch_list(first_id, now).expect("switch back");
        assert_eq!(ctrl.doc().id, first_id);

        ctrl.delete_list(first_id, now).expect("delete first");
        assert_ne!(ctrl.doc().id, first_id);
        assert_eq!(ctrl.summaries().len(), 1);
    }

    #[test]
    fn schema_driven_picker_settings_and_registry_selection_undo_cleanly() {
        let (_dir, mut ctrl, now) = test_controller();

        let opts = ctrl.picker_options();
        assert_eq!(opts.len(), 1);
        assert_eq!(opts[0].id, "wheel");
        assert!(opts[0].active);
        assert!(opts[0].enabled);

        let fields = ctrl.picker_schema_fields();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].key, "speed");
        assert_eq!(fields[0].kind, PickerFieldKind::Int { value: 5, min: 1, max: 10 });
        assert_eq!(fields[1].key, "idle_spin");
        assert_eq!(fields[1].kind, PickerFieldKind::Bool(false));

        assert!(ctrl.set_picker_int("speed", 9));
        assert!(ctrl.set_picker_bool("idle_spin", true));
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(ctrl.needs_animation());

        let fields_after = ctrl.picker_schema_fields();
        assert_eq!(fields_after[0].kind, PickerFieldKind::Int { value: 9, min: 1, max: 10 });
        assert_eq!(fields_after[1].kind, PickerFieldKind::Bool(true));

        assert!(ctrl.undo());
        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(!ctrl.needs_animation());
        assert!(ctrl.undo());
        assert_eq!(ctrl.picker_schema_fields()[0].kind, PickerFieldKind::Int { value: 5, min: 1, max: 10 });

        assert!(!ctrl.select_picker_by_index(0, now)); // already active
        assert!(!ctrl.select_picker_by_index(4, now)); // no picker #5
    }

    #[test]
    fn scene_paints_the_stage_colour_the_ui_reports() {
        let (_dir, mut ctrl, now) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        let dark = Color::from_rgba8(0x1E, 0x1F, 0x24, 0xFF);
        let light = Color::from_rgba8(0xF3, 0xF5, 0xF8, 0xFF);

        let (frame, _) = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert_eq!(frame.background.to_rgba8(), dark.to_rgba8(), "dark until the UI reports a colour");

        assert!(ctrl.set_stage_bg([0xF3, 0xF5, 0xF8, 0xFF]));
        assert!(ctrl.is_scene_dirty(), "a new stage colour repaints the scene");
        let (frame, _) = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert_eq!(frame.background.to_rgba8(), light.to_rgba8());

        assert!(!ctrl.set_stage_bg([0xF3, 0xF5, 0xF8, 0xFF]), "the same colour changes nothing");
        assert!(!ctrl.is_scene_dirty());
    }

    #[test]
    fn system_language_follows_the_os_language() {
        let (_dir, mut ctrl, _now) = test_controller();
        assert_eq!(ctrl.app_settings().language, Language::System);
        assert_eq!(ctrl.ui_language(), UiLanguage::En, "English until the OS language is set");

        ctrl.set_os_language(UiLanguage::It);
        assert_eq!(ctrl.ui_language(), UiLanguage::It);
        assert_eq!(ctrl.picker_options()[0].name, "Ruota");

        ctrl.set_pref_language(Language::En);
        assert_eq!(ctrl.ui_language(), UiLanguage::En);
        assert_eq!(ctrl.picker_options()[0].name, "Wheel");

        ctrl.set_pref_language(Language::System);
        assert_eq!(ctrl.ui_language(), UiLanguage::It);
        assert_eq!(ctrl.picker_options()[0].name, "Ruota");
    }

    /// Picker names and setting labels travel with the picker crates, outside the .po check.
    /// In every language, each registered picker's name and each field of the active picker
    /// shows that language's text, and none is blank.
    #[test]
    fn every_ui_language_names_pickers_and_fields_in_that_language() {
        let (_dir, mut ctrl, _now) = test_controller();
        for lang in [UiLanguage::En, UiLanguage::It] {
            ctrl.set_os_language(lang);
            // Picked by hand rather than through picker_language(), which this test checks.
            let text_in = |text: LocalizedStr| match lang {
                UiLanguage::En => text.en,
                UiLanguage::It => text.it,
            };

            let options = ctrl.picker_options();
            assert_eq!(options.len(), ctrl.registry.all().len());
            for (option, entry) in options.iter().zip(ctrl.registry.all()) {
                assert!(!option.name.trim().is_empty(), "{lang:?}: picker {} has no name", option.id);
                assert_eq!(option.name, text_in(entry.meta().name), "{lang:?}: picker {}", option.id);
            }

            let schema = ctrl.picker.settings_schema();
            let fields = ctrl.picker_schema_fields();
            assert_eq!(fields.len(), schema.fields().len());
            for (field, setting) in fields.iter().zip(schema.fields()) {
                assert!(!field.label.trim().is_empty(), "{lang:?}: field {} has no label", field.key);
                assert_eq!(field.label, text_in(setting.label()), "{lang:?}: field {}", field.key);
                if let (PickerFieldKind::Choice { options: shown, .. }, SettingField::Choice(declared)) =
                    (&field.kind, setting)
                {
                    assert_eq!(shown.len(), declared.options.len());
                    for ((key, label), choice) in shown.iter().zip(declared.options) {
                        assert!(!label.trim().is_empty(), "{lang:?}: choice {key} has no label");
                        assert_eq!(label, text_in(choice.label), "{lang:?}: choice {key}");
                    }
                }
            }
        }
    }

    #[test]
    fn duplicate_and_move_entry_support_undo_and_redo() {
        let (_dir, mut ctrl, _now) = test_controller();
        assert_eq!(ctrl.doc().entries.len(), 6);
        let first_text = ctrl.doc().entries[0].text.clone();
        let first_id = ctrl.doc().entries[0].id;

        assert!(ctrl.duplicate_entry(first_id));
        assert_eq!(ctrl.doc().entries.len(), 7);
        assert_eq!(ctrl.doc().entries[1].text, first_text);
        assert_ne!(ctrl.doc().entries[1].id, first_id);
        assert_eq!(ctrl.doc().entries[1].count, 0);

        let dup_id = ctrl.doc().entries[1].id;
        let fourth_id = ctrl.doc().entries[3].id;
        assert!(ctrl.move_entry(dup_id, fourth_id));
        assert_eq!(ctrl.doc().entries[3].id, dup_id);

        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().entries[1].id, dup_id);
        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().entries.len(), 6);

        assert!(ctrl.redo());
        assert_eq!(ctrl.doc().entries.len(), 7);
        assert_eq!(ctrl.doc().entries[1].id, dup_id);
        assert!(ctrl.redo());
        assert_eq!(ctrl.doc().entries[3].id, dup_id);

        assert!(!ctrl.duplicate_entry(EntryId::random()));
    }

    #[test]
    fn entry_edits_by_id_ignore_an_id_that_undo_removed() {
        let (_dir, mut ctrl, _now) = test_controller();
        let start: Vec<String> = ctrl.doc().entries.iter().map(|e| e.text.clone()).collect();
        let pizza = ctrl.doc().entries[0].id;
        assert!(ctrl.duplicate_entry(pizza));
        let dup = ctrl.doc().entries[1].id;
        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().entries.len(), 6);

        assert!(!ctrl.toggle_entry_enabled(dup));
        assert!(!ctrl.set_entry_text(dup, "X".into()));
        assert!(!ctrl.step_entry_weight(dup, 1));
        assert!(!ctrl.duplicate_entry(dup));
        assert!(!ctrl.remove_entry(dup));
        assert!(!ctrl.move_entry(dup, pizza));

        let texts: Vec<String> = ctrl.doc().entries.iter().map(|e| e.text.clone()).collect();
        assert_eq!(texts, start);
        assert!(ctrl.doc().entries.iter().all(|e| e.enabled && e.weight == 1));
        assert!(ctrl.can_redo());
    }

    #[test]
    fn entry_edits_by_id_follow_the_entry_after_it_moves() {
        let (_dir, mut ctrl, _now) = test_controller();
        let start: Vec<String> = ctrl.doc().entries.iter().map(|e| e.text.clone()).collect();
        let pizza = ctrl.doc().entries[0].id;
        let pasta = ctrl.doc().entries[2].id;

        assert!(ctrl.move_entry(pasta, pizza));
        assert_eq!(ctrl.doc().entries[0].id, pasta);
        assert_eq!(ctrl.doc().entries[1].text, "Pizza");

        assert!(ctrl.toggle_entry_enabled(pasta));
        assert!(!ctrl.doc().entries[0].enabled);

        assert!(ctrl.step_entry_weight(pasta, 2));
        assert_eq!(ctrl.doc().entries[0].weight, 3);

        assert!(ctrl.set_entry_text(pasta, "Penne".into()));
        assert_eq!(ctrl.doc().entries[0].text, "Penne");

        assert!(ctrl.remove_entry(pasta));
        assert_eq!(ctrl.doc().entries.len(), 5);

        for _ in 0..5 {
            assert!(ctrl.undo());
        }
        let texts: Vec<String> = ctrl.doc().entries.iter().map(|e| e.text.clone()).collect();
        assert_eq!(texts, start);
    }

    #[test]
    fn single_line_fields_store_no_line_breaks() {
        let (_dir, mut ctrl, now) = test_controller();
        let first_id = ctrl.doc().entries[0].id;

        assert!(ctrl.set_entry_text(first_id, "A\r\nB".into()));
        assert_eq!(ctrl.doc().entries[0].text, "A B");

        assert!(ctrl.set_title("A\rB".into()));
        assert_eq!(ctrl.doc().title, "A B");

        ctrl.create_new_list("A\nB".into(), now).expect("create_new_list");
        assert_eq!(ctrl.doc().title, "A B");
    }

    #[test]
    fn undo_keeps_the_newest_100_steps() {
        let (_dir, mut ctrl, _now) = test_controller();
        for i in 1..=101 {
            assert!(ctrl.set_title(format!("t{i}")));
        }
        for _ in 0..crate::undo::UNDO_LIMIT {
            assert!(ctrl.undo());
        }
        assert!(!ctrl.undo());
        assert_eq!(ctrl.doc().title, "t1");
        assert!(!ctrl.can_undo());
    }

    #[test]
    fn a_duration_drag_through_several_values_is_one_undo_step() {
        let (_dir, mut ctrl, _now) = test_controller();
        for secs in [9, 12, 15, 20] {
            assert!(ctrl.preview_spin_duration(secs));
        }
        assert!(!ctrl.can_undo());
        assert_eq!(ctrl.doc().settings.spin_duration_secs, 8);
        assert_eq!(ctrl.shown_spin_duration(), 20);

        assert!(ctrl.set_spin_duration(20));
        assert_eq!(ctrl.doc().settings.spin_duration_secs, 20);
        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().settings.spin_duration_secs, 8);
        assert!(!ctrl.can_undo());
    }

    #[test]
    fn a_speed_drag_is_one_undo_step() {
        let (_dir, mut ctrl, now) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(!ctrl.is_scene_dirty());

        for speed in 6..=9 {
            assert!(ctrl.preview_picker_int("speed", speed));
        }
        assert!(!ctrl.can_undo());
        assert!(ctrl.is_scene_dirty());
        assert_eq!(ctrl.picker_schema_fields()[0].kind, PickerFieldKind::Int { value: 9, min: 1, max: 10 });
        assert_ne!(ctrl.doc().picker_settings.get("speed"), Some(&json!(9)));

        assert!(ctrl.set_picker_int("speed", 9));
        assert!(ctrl.undo());
        assert_eq!(ctrl.picker_schema_fields()[0].kind, PickerFieldKind::Int { value: 5, min: 1, max: 10 });
        assert!(!ctrl.can_undo());
    }

    #[test]
    fn a_drag_released_on_its_start_value_leaves_no_undo_step() {
        let (_dir, mut ctrl, _now) = test_controller();
        assert!(ctrl.preview_spin_duration(12));
        assert!(!ctrl.set_spin_duration(8));
        assert!(!ctrl.can_undo());
        assert_eq!(ctrl.shown_spin_duration(), 8);
    }

    #[test]
    fn an_undo_during_a_drag_drops_the_preview() {
        let (_dir, mut ctrl, _now) = test_controller();
        assert!(ctrl.set_spin_duration(10));
        assert!(ctrl.preview_spin_duration(20));
        assert!(ctrl.undo());
        assert_eq!(ctrl.doc().settings.spin_duration_secs, 8);
        assert_eq!(ctrl.shown_spin_duration(), 8);
        assert!(ctrl.can_redo());
    }

    #[test]
    fn slider_previews_are_never_saved() {
        let (_dir, mut ctrl, _now) = test_controller();
        assert!(ctrl.set_spin_duration(10));
        assert!(ctrl.preview_spin_duration(20));
        assert!(ctrl.preview_picker_int("speed", 9));
        ctrl.flush_storage().expect("flush");
        let saved = ctrl.store.load_list(ctrl.doc().id).expect("load saved");
        assert_eq!(saved.settings.spin_duration_secs, 10);
        assert_ne!(saved.picker_settings.get("speed"), Some(&json!(9)));
    }

    #[test]
    fn preference_drags_save_once_on_release() {
        let (_dir, mut ctrl, _now) = test_controller();
        ctrl.preview_pref_volume(0.5);
        ctrl.preview_pref_volume(0.3);
        ctrl.preview_pref_trim_ms(40);
        assert_eq!(ctrl.app_settings().master_volume, 0.3);
        assert_eq!(ctrl.app_settings().audio_trim_ms, 40);

        ctrl.flush_storage().expect("flush");
        let before_release = ctrl.store.load_settings().expect("load settings");
        assert_eq!(before_release.master_volume, 0.85);
        assert_eq!(before_release.audio_trim_ms, 0);

        ctrl.set_pref_volume(0.3);
        ctrl.set_pref_trim_ms(40);
        ctrl.flush_storage().expect("flush");
        let after_release = ctrl.store.load_settings().expect("reload settings");
        assert_eq!(after_release.master_volume, 0.3);
        assert_eq!(after_release.audio_trim_ms, 40);
    }

    #[test]
    fn list_files_left_in_place_are_counted_in_one_notice() {
        let (_dir, clean_ctrl, _now) = test_controller();
        assert!(clean_ctrl.notices().is_empty());

        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        let bad_path = store.paths().lists_dir().join(format!("{}.json", ListId::random()));
        std::fs::write(&bad_path, b"{\"schema\":99}").expect("write newer-schema list");

        let ctrl = crate::test_support::ctrl_with(store);
        assert_eq!(ctrl.notices(), &[Notice { id: 1, warning: Warning::ListsSkipped { count: 1 } }]);
    }

    #[test]
    fn edits_update_summaries_without_rescanning_the_lists_folder() {
        let (_dir, mut ctrl, _now) = test_controller();
        let stray = ListDoc::new("Stray");
        sorte_store::write_json_atomic(&ctrl.store.paths().list_path(stray.id), &stray).expect("write stray");

        assert!(ctrl.set_title("Renamed".into()));
        assert_eq!(ctrl.summaries().len(), 1);
        assert_eq!(ctrl.summaries()[0].title, "Renamed");
    }

    #[test]
    fn summaries_follow_create_switch_edit_and_delete() {
        let (_dir, mut ctrl, mut now) = test_controller();
        let a = ctrl.doc().id;
        fn titles(c: &AppController) -> Vec<&str> {
            c.summaries().iter().map(|s| s.title.as_str()).collect()
        }

        ctrl.create_new_list("B".into(), now).expect("create B");
        let b = ctrl.doc().id;
        assert_eq!(titles(&ctrl), ["B", "Pranzo"]);

        ctrl.switch_list(a, now).expect("switch A");
        assert_eq!(titles(&ctrl), ["B", "Pranzo"]);

        assert!(ctrl.set_title("A2".into()));
        assert_eq!(titles(&ctrl), ["A2", "B"]);

        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(ctrl.start_spin(None, now));
        for _ in 0..1500 {
            now += Duration::from_millis(16);
            let (_, arrived) = ctrl.step_frame(now, vp, "vello-cpu", false);
            if arrived {
                break;
            }
        }
        ctrl.apply_result_action(ResultAction::Done);
        ctrl.clear_history();
        assert_eq!(titles(&ctrl), ["A2", "B"]);

        ctrl.delete_list(b, now).expect("delete B");
        assert_eq!(titles(&ctrl), ["A2"]);
    }

    #[test]
    fn damaged_settings_start_with_defaults_and_a_notice() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        std::fs::write(store.paths().settings_path(), b"{oops").expect("write damaged settings");

        let ctrl = crate::test_support::ctrl_with(store.clone());
        assert_eq!(ctrl.app_settings(), &AppSettings { active_list_id: Some(ctrl.doc().id), ..AppSettings::default() });
        let backup = store.paths().data_dir().join("settings.json.corrupt-20261205T101500Z");
        assert_eq!(crate::test_support::warnings(&ctrl), [Warning::SettingsReset { kept_as: Some(backup.clone()) }]);
        assert_eq!(std::fs::read(&backup).expect("read backup"), b"{oops");

        ctrl.flush_storage().expect("flush settings");
        let saved = store.load_settings().expect("reload saved settings");
        assert_eq!(saved.active_list_id, Some(ctrl.doc().id));
    }

    #[test]
    fn unreadable_settings_are_never_overwritten() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        std::fs::create_dir(store.paths().settings_path()).expect("settings path as dir");

        let mut ctrl = crate::test_support::ctrl_with(store.clone());
        assert!(matches!(crate::test_support::warnings(&ctrl).as_slice(), [Warning::SettingsUnreadable { .. }]));

        ctrl.set_pref_theme(ThemeMode::Dark);
        ctrl.flush_storage().expect("flush skips disabled settings save");
        assert!(store.paths().settings_path().is_dir());
        let has_corrupt = std::fs::read_dir(store.paths().data_dir())
            .expect("read data dir")
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains("settings.json.corrupt-"));
        assert!(!has_corrupt);
    }

    #[test]
    fn damaged_list_files_are_set_aside_and_newer_ones_left_in_place() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        let lists_dir = store.paths().lists_dir();
        let a_id = ListId::random();
        let b_id = ListId::random();
        std::fs::write(lists_dir.join(format!("{a_id}.json")), b"{oops").expect("write damaged list");
        std::fs::write(lists_dir.join(format!("{b_id}.json")), b"{\"schema\":99}").expect("write newer list");

        let ctrl = crate::test_support::ctrl_with(store);
        assert_eq!(
            crate::test_support::warnings(&ctrl),
            [Warning::ListsSetAside { count: 1, folder: lists_dir.clone() }, Warning::ListsSkipped { count: 1 },]
        );
        let backup = lists_dir.join(format!("{a_id}.json.corrupt-20261205T101500Z"));
        assert_eq!(std::fs::read(&backup).expect("read set-aside list"), b"{oops");
        assert_eq!(std::fs::read(lists_dir.join(format!("{b_id}.json"))).expect("newer untouched"), b"{\"schema\":99}");
        assert_eq!(ctrl.summaries().len(), 1);
        assert_eq!(ctrl.summaries()[0].title, "Pranzo");
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_data_folder_does_not_stop_startup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        let data_dir = store.paths().data_dir().to_path_buf();
        let lists_dir = store.paths().lists_dir();
        let _lists_guard = crate::test_support::PermissionsGuard::set_mode(&lists_dir, 0o555);
        let _data_guard = crate::test_support::PermissionsGuard::set_mode(&data_dir, 0o555);
        if crate::test_support::permissions_are_ignored(&data_dir) {
            return;
        }

        let ctrl = crate::test_support::ctrl_with(store);
        assert_eq!(ctrl.doc().title, "Pranzo");
        assert!(ctrl.flush_storage().is_err());
    }

    #[test]
    fn switching_to_a_damaged_list_reports_it_and_drops_it_from_the_lists() {
        let (_dir, mut ctrl, now) = test_controller();
        let a = ctrl.doc().id;
        ctrl.create_new_list("B".into(), now).expect("create B");
        ctrl.flush_storage().expect("flush lists");

        let a_path = ctrl.store.paths().list_path(a);
        std::fs::write(&a_path, b"{oops").expect("corrupt list A");

        assert!(ctrl.switch_list(a, now).is_err());
        assert_eq!(ctrl.doc().title, "B");
        assert_eq!(ctrl.summaries().len(), 1);
        assert_eq!(ctrl.summaries()[0].title, "B");
        assert_eq!(
            crate::test_support::warnings(&ctrl).last(),
            Some(&Warning::OpenFailed { path: a_path, reason: Reason::Damaged })
        );
    }

    #[test]
    fn failed_autosave_raises_a_notice_and_recovery_clears_it() {
        let (_dir, mut ctrl, _now) = test_controller();
        ctrl.flush_storage().expect("settle startup");

        let lists = ctrl.store.paths().lists_dir();
        std::fs::remove_dir_all(&lists).expect("remove lists dir");
        std::fs::write(&lists, b"not a folder").expect("block lists dir");

        assert!(ctrl.add_entries_from_input("Tacos"));
        assert!(ctrl.flush_storage().is_err());
        assert!(ctrl.drain_io_reports());
        assert!(crate::test_support::warnings(&ctrl).contains(&Warning::ListSaveFailed {
            list: ctrl.doc().id,
            title: "Pranzo".to_owned(),
            reason: Reason::Other,
        }));

        std::fs::remove_file(&lists).expect("remove blocker file");
        std::fs::create_dir_all(&lists).expect("recreate lists dir");
        ctrl.flush_storage().expect("recovery flush");
        assert!(ctrl.drain_io_reports());
        assert!(ctrl.notices().is_empty());
    }

    #[test]
    fn new_lists_are_saved_through_autosave_and_report_failures() {
        let (_dir, mut ctrl, now) = test_controller();
        ctrl.flush_storage().expect("settle startup");

        let lists = ctrl.store.paths().lists_dir();
        std::fs::remove_dir_all(&lists).expect("remove lists dir");
        std::fs::write(&lists, b"not a folder").expect("block lists dir");

        ctrl.create_new_list("B".into(), now).expect("create_new_list queues via autosave");
        assert_eq!(ctrl.doc().title, "B");
        assert!(ctrl.flush_storage().is_err());
        assert!(ctrl.drain_io_reports());
        assert!(crate::test_support::warnings(&ctrl).iter().any(|w| matches!(
            w,
            Warning::ListSaveFailed { title, .. } if title == "B"
        )));
    }

    #[cfg(unix)]
    #[test]
    fn saves_keep_failing_while_the_user_keeps_editing() {
        let (_dir, mut ctrl, now) = test_controller();
        let a = ctrl.doc().id;
        ctrl.create_new_list("B".into(), now).expect("create B");
        ctrl.switch_list(a, now).expect("switch A");
        ctrl.flush_storage().expect("flush initial lists");

        let data_dir = ctrl.store.paths().data_dir().to_path_buf();
        let lists_dir = ctrl.store.paths().lists_dir();
        let mut lists_guard = Some(crate::test_support::PermissionsGuard::set_mode(&lists_dir, 0o555));
        let mut data_guard = Some(crate::test_support::PermissionsGuard::set_mode(&data_dir, 0o555));
        if crate::test_support::permissions_are_ignored(&data_dir) {
            return;
        }

        assert!(ctrl.add_entries_from_input("Tacos"));
        assert!(ctrl.add_entries_from_input("Paella"));
        ctrl.set_pref_volume(0.5);

        assert!(ctrl.flush_storage().is_err());
        let b = ctrl.summaries().iter().find(|s| s.id != a).expect("list B summary").id;
        assert!(ctrl.switch_list(b, now).is_err(), "refused switch while pending flush fails");
        assert_eq!(ctrl.doc().id, a);
        assert!(ctrl.doc().entries.iter().any(|e| e.text == "Tacos"));
        assert!(ctrl.doc().entries.iter().any(|e| e.text == "Paella"));

        assert!(ctrl.drain_io_reports());
        let w = crate::test_support::warnings(&ctrl);
        assert_eq!(w.len(), 2, "got warnings {w:?}");
        assert!(w.contains(&Warning::ListSaveFailed {
            list: a,
            title: "Pranzo".to_owned(),
            reason: Reason::PermissionDenied,
        }));
        assert!(w.contains(&Warning::SettingsSaveFailed { reason: Reason::PermissionDenied }));

        drop(data_guard.take());
        drop(lists_guard.take());
        ctrl.flush_storage().expect("recovery flush");
        assert!(ctrl.drain_io_reports());
        assert!(ctrl.notices().is_empty());

        let reloaded = ctrl.store.load_list(a).expect("reload A");
        assert!(reloaded.entries.iter().any(|e| e.text == "Tacos"));
        assert!(reloaded.entries.iter().any(|e| e.text == "Paella"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_list_delete_raises_a_notice() {
        let (_dir, mut ctrl, now) = test_controller();
        let a = ctrl.doc().id;
        ctrl.create_new_list("B".into(), now).expect("create B");
        let b = ctrl.doc().id;
        ctrl.switch_list(a, now).expect("switch A");
        ctrl.flush_storage().expect("flush lists");

        let lists_dir = ctrl.store.paths().lists_dir();
        let _lists_guard = crate::test_support::PermissionsGuard::set_mode(&lists_dir, 0o555);
        if crate::test_support::permissions_are_ignored(&lists_dir) {
            return;
        }

        assert!(ctrl.delete_list(b, now).is_err());
        assert_eq!(
            crate::test_support::warnings(&ctrl),
            [Warning::ListDeleteFailed { title: "B".to_owned(), reason: Reason::PermissionDenied }]
        );
        assert!(ctrl.summaries().iter().any(|s| s.id == b));
    }

    #[derive(Debug)]
    struct StubPicker {
        meta: sorte_pickers::PickerMeta,
        prepare_min: usize,
    }

    impl Picker for StubPicker {
        fn meta(&self) -> &sorte_pickers::PickerMeta {
            &self.meta
        }

        fn settings_schema(&self) -> sorte_pickers::SettingsSchema {
            sorte_pickers::SettingsSchema::new(vec![])
        }

        fn prepare(
            &mut self,
            list: &ListView,
            _settings: &sorte_pickers::PickerSettings,
            _viewport: Viewport,
            _assets: &mut Assets,
        ) -> Result<(), PickerError> {
            let count = list.entries().len();
            if count < self.prepare_min {
                Err(PickerError::EntryCount { count, accepted: self.prepare_min..=*self.meta.entries.end() })
            } else {
                Ok(())
            }
        }

        fn render_idle(&self, _frame: &mut Frame, _rest: f64, _t: f64) {}

        fn choreograph(&self, _outcome: &Outcome, _req: &SpinRequest, _rng: &mut CosmeticRng) -> Box<dyn Choreography> {
            unreachable!("stub picker does not spin")
        }
    }

    fn stub_3_to_8() -> Box<dyn Picker> {
        Box::new(StubPicker {
            meta: sorte_pickers::PickerMeta {
                id: "stub",
                name: LocalizedStr::new("Prova", "Stub"),
                outcome: sorte_pickers::OutcomeKind::Single,
                entries: 3..=8,
                supports_images: false,
            },
            prepare_min: 0,
        })
    }

    fn stub_prepare_min_3() -> Box<dyn Picker> {
        Box::new(StubPicker {
            meta: sorte_pickers::PickerMeta {
                id: "stub",
                name: LocalizedStr::new("Prova", "Stub"),
                outcome: sorte_pickers::OutcomeKind::Single,
                entries: 1..=1000,
                supports_images: false,
            },
            prepare_min: 3,
        })
    }

    #[test]
    fn a_list_below_the_wheels_minimum_reports_too_few_entries() {
        let (_dir, mut ctrl, _now) = test_controller();
        let to_hide: Vec<Entry> = ctrl.doc().entries[1..6].to_vec();
        for e in to_hide {
            assert!(ctrl.apply_edit(Edit::ReplaceEntry(Entry { enabled: false, ..e })));
        }
        assert_eq!(ctrl.spin_block(), Some(SpinBlock::TooFewEntries { visible: 1, min: 2 }));
        assert!(!ctrl.can_spin());

        ctrl.show_all_entries();
        assert_eq!(ctrl.spin_block(), None);
        assert!(ctrl.can_spin());
    }

    #[test]
    fn the_too_few_state_names_the_pickers_own_minimum() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        let now = Instant::now();
        let mut ctrl = AppController::new(
            ControllerInit {
                registry: PickerRegistry::with_pickers(vec![stub_3_to_8]),
                ..crate::test_support::test_init(store)
            },
            now,
        );
        assert!(ctrl.apply_edit(Edit::SetPicker { picker: "stub".into(), settings: json!({}) }));

        let to_hide: Vec<Entry> = ctrl.doc().entries[2..6].to_vec();
        for e in to_hide {
            assert!(ctrl.apply_edit(Edit::ReplaceEntry(Entry { enabled: false, ..e })));
        }
        assert_eq!(ctrl.spin_block(), Some(SpinBlock::TooFewEntries { visible: 2, min: 3 }));

        ctrl.show_all_entries();
        assert!(ctrl.add_entries_from_input("Tacos\nPaella\nRisotto"));
        assert_eq!(ctrl.spin_block(), Some(SpinBlock::TooManyEntries { visible: 9, max: 8 }));
    }

    #[test]
    fn a_prepare_error_reaches_the_ui_state() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let store = crate::test_support::open_store(&dir);
        let now = Instant::now();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        let mut ctrl = AppController::new(
            ControllerInit {
                registry: PickerRegistry::with_pickers(vec![stub_prepare_min_3]),
                ..crate::test_support::test_init(store)
            },
            now,
        );
        assert!(ctrl.apply_edit(Edit::SetPicker { picker: "stub".into(), settings: json!({}) }));

        let to_hide: Vec<Entry> = ctrl.doc().entries[2..6].to_vec();
        for e in to_hide {
            assert!(ctrl.apply_edit(Edit::ReplaceEntry(Entry { enabled: false, ..e })));
        }
        assert_eq!(ctrl.spin_block(), None);

        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(ctrl.take_ui_refresh());
        assert_eq!(ctrl.spin_block(), Some(SpinBlock::TooFewEntries { visible: 2, min: 3 }));
        assert!(!ctrl.can_spin());
        assert!(!ctrl.start_spin(None, now));

        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(!ctrl.take_ui_refresh());

        ctrl.show_all_entries();
        let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        assert!(ctrl.take_ui_refresh());
        assert_eq!(ctrl.spin_block(), None);
    }

    #[test]
    fn disabled_picker_reports_its_entry_range() {
        let (_dir, mut ctrl, _now) = test_controller();
        let before = ctrl.picker_options();
        assert!(before[0].enabled);
        assert_eq!(before[0].entries, 2..=1000);
        let name = before[0].name.clone();

        let hide_ids: Vec<EntryId> = ctrl.doc().entries[1..6].iter().map(|e| e.id).collect();
        for id in hide_ids {
            assert!(ctrl.toggle_entry_enabled(id));
        }

        let after = ctrl.picker_options();
        assert!(!after[0].enabled);
        assert_eq!(after[0].entries, 2..=1000);
        assert_eq!(after[0].name, name);
    }

    #[test]
    fn new_lists_use_the_seeds_of_the_interface_language() {
        let (_dir, mut ctrl, now) = test_controller();
        assert_eq!(ctrl.doc().title, "Pranzo");
        assert_eq!(
            ctrl.doc().entries.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["Pizza", "Sushi", "Pasta", "Hamburger", "Insalata", "Ramen"]
        );

        ctrl.set_list_seeds(crate::test_support::english_seeds());
        ctrl.create_new_list("  ".into(), now).expect("create blank list");
        assert_eq!(ctrl.doc().title, "New list");
        assert_eq!(ctrl.doc().entries.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["Option 1", "Option 2"]);

        let new_id = ctrl.doc().id;
        ctrl.duplicate_current_list("New list (copy)".into(), now).expect("duplicate");
        assert_ne!(ctrl.doc().id, new_id);
        assert_eq!(ctrl.doc().title, "New list (copy)");

        let ids: Vec<ListId> = ctrl.summaries().iter().map(|s| s.id).collect();
        for id in ids {
            ctrl.delete_list(id, now).expect("delete");
        }
        assert_eq!(ctrl.doc().title, "Lunch");
        assert_eq!(ctrl.doc().entries.len(), 6);
        assert_eq!(ctrl.doc().entries[5].text, "Ramen");
    }

    #[test]
    fn spin_waits_one_preroll_after_the_request_showing_the_rest_state() {
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert!(ctrl.set_spin_duration(2));
        let idle = ctrl.step_frame(start, vp, "vello-cpu", false).0;

        let press = start + Duration::from_millis(100);
        assert!(ctrl.start_spin(None, press));
        let w0 = ctrl.active_spin.as_ref().expect("active spin").w0_wall;
        let preroll = secs_between(press, w0);
        assert!((preroll - 0.060).abs() < 1e-6, "got preroll {preroll}");

        for k in 0..=12 {
            let now = press + Duration::from_secs_f64(f64::from(k) / 60.0);
            let (frame, _) = ctrl.step_frame(now, vp, "vello-cpu", false);
            let t = ctrl.active_spin.as_ref().expect("still spinning").last_t;
            if secs_between(now, w0) >= 1.0 / 60.0 {
                assert_eq!(t, None, "step {k}");
                assert_eq!(frame, idle, "step {k}");
                assert!(frame.motion_blur.is_none());
            } else if secs_between(w0, now) >= 1.0 / 60.0 {
                assert!(t.is_some_and(|v| v > 0.0), "step {k}: {t:?}");
                assert!(frame.motion_blur.is_some(), "step {k}");
            }
            if let Some(t) = t {
                assert!((t - secs_between(w0, now)).abs() <= 1.0 / 60.0 + 1e-9, "step {k}: {t}");
            }
        }
    }

    #[test]
    fn a_fling_starts_moving_at_once() {
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        let _ = ctrl.step_frame(start, vp, "vello-cpu", false);

        let press = start + Duration::from_millis(100);
        assert!(ctrl.start_spin(Some(25.0), press));
        assert_eq!(ctrl.active_spin.as_ref().expect("active spin").w0_wall, press);

        let (frame, _) = ctrl.step_frame(press, vp, "vello-cpu", false);
        assert_eq!(ctrl.active_spin.as_ref().expect("active spin").last_t, Some(0.0));
        assert!(frame.motion_blur.is_some());
    }

    #[test]
    fn a_long_frame_gap_during_the_pre_roll_never_runs_time_backwards() {
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert!(ctrl.set_spin_duration(10));
        let _ = ctrl.step_frame(start, vp, "vello-cpu", false);

        let press = start + Duration::from_millis(100);
        assert!(ctrl.start_spin(None, press));
        let drawn = ctrl.active_spin.as_ref().expect("active spin").outcome.selected;
        let drawn_text = ctrl.doc().entry(drawn).expect("drawn entry").text.clone();

        let mut extra_gap = Duration::ZERO;
        let mut mid_gap_added = false;
        let mut prev_t: Option<f64> = None;
        let mut arrived = false;

        for k in 0..1000 {
            if k == 1 {
                extra_gap += Duration::from_secs(2);
            } else if !mid_gap_added && prev_t.is_some_and(|t| t > 5.0) {
                extra_gap += Duration::from_secs(2);
                mid_gap_added = true;
            }
            let now = press + Duration::from_secs_f64(f64::from(k) / 60.0) + extra_gap;
            let (_frame, done) = ctrl.step_frame(now, vp, "vello-cpu", false);
            if done {
                arrived = true;
                break;
            }
            let cur_t = ctrl.active_spin.as_ref().expect("active spin").last_t;
            if let Some(prev) = prev_t {
                let cur = cur_t.expect("time must never revert to None during pre-roll/spin");
                assert!(cur >= prev, "time ran backwards: {cur} < {prev}");
            }
            prev_t = cur_t;
        }

        assert!(arrived, "spin should arrive within 1000 frames");
        assert_eq!(ctrl.pending_result().expect("pending result").winner_text, drawn_text);
    }

    #[test]
    fn manual_stop_switches_one_lead_ahead_without_restarting_time() {
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert!(ctrl.set_spin_duration(2));
        let _ = ctrl.step_frame(start, vp, "vello-cpu", false);

        let press = start + Duration::from_millis(100);
        assert!(ctrl.start_spin(None, press));
        let w0 = ctrl.active_spin.as_ref().expect("active spin").w0_wall;
        let drawn = ctrl.active_spin.as_ref().expect("active spin").outcome.selected;

        for k in 0..=40 {
            let now = press + Duration::from_secs_f64(f64::from(k) / 60.0);
            let _ = ctrl.step_frame(now, vp, "vello-cpu", false);
        }
        let t_40 = ctrl.active_spin.as_ref().expect("active spin").last_t.expect("past pre-roll");

        let stop_now = press + Duration::from_secs_f64(40.0 / 60.0) + Duration::from_millis(5);
        assert!(ctrl.stop_spin(stop_now));
        let stop_at = ctrl.active_spin.as_ref().expect("active spin").stop_at.expect("stop_at set");
        assert!((stop_at - (secs_between(w0, stop_now) + 0.060)).abs() < 1e-6);

        let next_now = press + Duration::from_secs_f64(41.0 / 60.0);
        let _ = ctrl.step_frame(next_now, vp, "vello-cpu", false);
        let t_41 = ctrl.active_spin.as_ref().expect("active spin").last_t.expect("t_41");
        assert!((t_41 - t_40 - 1.0 / 60.0).abs() < 1e-6, "time jumped: {t_40} -> {t_41}");

        let mut arrived = false;
        let mut arrived_t = 0.0;
        for k in 42..=200 {
            let now = press + Duration::from_secs_f64(f64::from(k) / 60.0);
            let (_frame, done) = ctrl.step_frame(now, vp, "vello-cpu", false);
            if done {
                arrived = true;
                arrived_t = secs_between(w0, now);
                break;
            }
        }
        assert!(arrived);
        assert!(arrived_t <= 2.0 + 1.0 / 60.0 + 1e-6, "arrived_t {arrived_t}");
        assert_eq!(ctrl.pending_result().expect("pending result").outcome.selected, drawn);
    }

    #[test]
    fn manual_stop_during_the_preroll_lands_on_the_same_outcome() {
        let (_dir, mut ctrl, start) = test_controller();
        let vp = Viewport { width: 800, height: 600, scale: 1.0 };
        ctrl.set_nominal_hz(60.0);
        assert_eq!(ctrl.doc().settings.spin_duration_secs, 8);
        let _ = ctrl.step_frame(start, vp, "vello-cpu", false);

        let press = start + Duration::from_millis(100);
        assert!(ctrl.start_spin(None, press));
        let w0 = ctrl.active_spin.as_ref().expect("active spin").w0_wall;
        let drawn = ctrl.active_spin.as_ref().expect("active spin").outcome.selected;

        let _ = ctrl.stop_spin(press + Duration::from_millis(10));

        let mut arrived = false;
        let mut arrived_t = 0.0;
        for k in 0..=600 {
            let now = press + Duration::from_secs_f64(f64::from(k) / 60.0);
            let (_frame, done) = ctrl.step_frame(now, vp, "vello-cpu", false);
            if done {
                arrived = true;
                arrived_t = secs_between(w0, now);
                break;
            }
        }
        assert!(arrived);
        assert!(arrived_t <= 8.0 + 1.0 / 60.0 + 1e-6, "arrived_t {arrived_t}");
        assert_eq!(ctrl.pending_result().expect("pending result").outcome.selected, drawn);
    }

    #[test]
    fn debug_stats_carry_the_audio_engine_counters() {
        let metrics = sorte_audio::AudioMetrics {
            late_ticks: 4,
            limit_errors: 1,
            xruns: 2,
            synced: true,
            l_cpal_ms: 31.9,
            ..Default::default()
        };
        let stats = debug_stats("vello-cpu", 16.67, sorte_anim::clock::Mode::Locked, 0, false, &metrics, 60.0);
        assert_eq!(stats.audio_late_ticks, 4);
        assert_eq!(stats.audio_limit_errors, 1);
        assert_eq!(stats.audio_xruns, 2);
        assert!(stats.audio_synced);
        assert!((stats.audio_latency_ms - 31.9).abs() < 1e-12);
        assert!((stats.audio_preroll_ms - 60.0).abs() < 1e-12);
    }
}
