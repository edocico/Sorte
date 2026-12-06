//! Headless UI tests: the real `MainWindow` on Slint's testing backend, with no GPU, display
//! or audio device.
//!
//! Each libtest thread gets its own platform. Element searches (`by_type`) need the debug info
//! that `build.rs` emits in dev and test builds only, so the tests that search are ignored in
//! release builds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
use slint::platform::{Clipboard, Key, Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent};
use slint::private_unstable_api::re_exports::ColorScheme;
use slint::{Color, ComponentHandle, LogicalSize, Model, ModelRc, SharedString, VecModel};
use sorte_core::SoundChoice;
use sorte_pickers::Viewport;
use tempfile::TempDir;

use crate::controller::AppController;
use crate::locale::UiLanguage;
use crate::slint_ui::{EntryRow, IoReason, MainWindow, NoticeKind, NoticeRow, PickerOption, SeedText, Tokens};
use crate::{sync_ui, test_support, wire_callbacks};

thread_local! {
    /// The default clipboard of this thread's platform.
    static CLIPBOARD: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Whether `ensure_platform` installed the test platform on this thread.
    static PLATFORM_SET: Cell<bool> = const { Cell::new(false) };
}

/// Slint's testing backend, with a default clipboard the tests can fill: the backend's own
/// clipboard is private, and Slint has no public clipboard API.
struct TestPlatform(TestingBackend);

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        self.0.create_window_adapter()
    }

    fn duration_since_start(&self) -> Duration {
        self.0.duration_since_start()
    }

    fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
        if clipboard == Clipboard::DefaultClipboard {
            CLIPBOARD.with(|slot| *slot.borrow_mut() = Some(text.to_owned()));
        }
    }

    fn clipboard_text(&self, clipboard: Clipboard) -> Option<String> {
        if clipboard == Clipboard::DefaultClipboard { CLIPBOARD.with(|slot| slot.borrow().clone()) } else { None }
    }
}

/// Installs the test platform on this thread, once. It must come before anything that creates
/// Slint's context, which would otherwise install the default (winit) backend.
fn ensure_platform() {
    PLATFORM_SET.with(|set| {
        if set.get() {
            return;
        }
        // threading: true would register a process-wide event-loop proxy, so the next test
        // thread's set_platform would fail. Mock time drives animations, timers and clicks.
        // These are all the fields while the crate's renderer features stay off; they would add
        // renderer_name, for rasterizing, which no test needs.
        let backend = TestingBackend::new(TestingBackendOptions { mock_time: true, threading: false });
        slint::platform::set_platform(Box::new(TestPlatform(backend))).expect("install the test platform");
        set.set(true);
    });
}

/// A `MainWindow` at the default window size, not shown and not wired to a controller.
///
/// A bare `test_window()` keeps the language Slint picked from the first OS locale. A test
/// that reads `@tr` text uses `wired_window()`, whose `sync_ui` selects the controller's
/// language (`ui_language()`, English in tests), or calls `slint::select_bundled_translation`
/// first.
fn test_window() -> MainWindow {
    ensure_platform();
    let ui = MainWindow::new().expect("create MainWindow");
    ui.window().set_size(LogicalSize::new(1280., 800.));
    ui
}

/// Makes the OS report a dark or a light colour scheme, as Slint's backends do when it
/// changes (winit's theme event on Windows and macOS, the XDG portal on Linux). Slint has no
/// public setter: this is its private API, which moves with the Slint pin.
fn set_os_scheme(dark: bool) {
    ensure_platform();
    let scheme = if dark { ColorScheme::Dark } else { ColorScheme::Light };
    slint::private_unstable_api::ensure_context().expect("Slint context").set_color_scheme(scheme);
}

/// Runs what an event-loop iteration runs before it draws, without advancing mock time: the due
/// timers, the change handlers and the pending items inside `if` and `for`.
fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::ZERO);
}

/// Fills the thread-local default clipboard used by `TestPlatform`.
fn set_clipboard(text: &str) {
    CLIPBOARD.with(|slot| *slot.borrow_mut() = Some(text.to_owned()));
}

/// Presses and releases one key, as the keyboard does.
fn press(ui: &MainWindow, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
}

/// Presses and releases `text` while `modifier` is held down, as a shortcut is typed.
fn press_with(ui: &MainWindow, modifier: Key, text: impl Into<SharedString>) {
    let modifier = SharedString::from(modifier);
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: modifier.clone() });
    press(ui, text);
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: modifier });
}

/// First visible element with id `id` in `main.slint`, after settling.
fn element(ui: &MainWindow, id: &str) -> ElementHandle {
    settle();
    ElementHandle::find_by_element_id(ui, &format!("MainWindow::{id}"))
        .next()
        .unwrap_or_else(|| panic!("no element with the id {id}"))
}

/// First visible element with accessible label `label`, after settling.
fn by_label(ui: &MainWindow, label: &str) -> ElementHandle {
    settle();
    ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .unwrap_or_else(|| panic!("no element with the label {label}"))
}

/// Clicks the centre of the element with the id `id` in `main.slint` with the left button,
/// after settling, so that the items inside `if` and `for` exist.
fn click(ui: &MainWindow, id: &str) {
    element(ui, id).mock_single_click(PointerEventButton::Left);
}

/// Clicks `id` at fraction `fx` of its width and vertical midpoint.
fn click_at(ui: &MainWindow, id: &str, fx: f32) {
    let el = element(ui, id);
    let pos = el.absolute_position();
    let size = el.size();
    let pt = slint::LogicalPosition::new(pos.x + size.width * fx, pos.y + size.height / 2.0);
    let button = PointerEventButton::Left;
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: pt });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: pt, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: pt, button });
    settle();
}

/// Drags `slider` starting from its thumb center for `start_val` across `deltas` pixels, then releases.
fn drag_slider(ui: &MainWindow, slider: &ElementHandle, start_val: f32, min: f32, max: f32, deltas: &[f32]) {
    let pos = slider.absolute_position();
    let size = slider.size();
    let track = (size.width - 20.0).max(1.0);
    let frac = ((start_val - min) / (max - min)).clamp(0.0, 1.0);
    let x0 = pos.x + 10.0 + frac * track;
    let y = pos.y + size.height / 2.0;
    let button = PointerEventButton::Left;

    let p0 = slint::LogicalPosition::new(x0, y);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: p0 });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: p0, button });
    for &dx in deltas {
        let p = slint::LogicalPosition::new(x0 + dx, y);
        ui.window().dispatch_event(WindowEvent::PointerMoved { position: p });
    }
    let last_dx = deltas.last().copied().unwrap_or(0.0);
    let end = slint::LogicalPosition::new(x0 + last_dx, y);
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: end, button });
    settle();
}

/// A call counter and a callback that bumps it. The callback holds only the counter: a spy that
/// held the window would form a cycle and leak it.
fn counter() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
    let count = Rc::new(Cell::new(0));
    let bump = Rc::clone(&count);
    (count, move || bump.set(bump.get() + 1))
}

/// The visible elements of `type_name`, or of a type that inherits from it.
fn by_type(ui: &MainWindow, type_name: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_type_name(ui, type_name).collect()
}

/// The window shown and wired to a controller on a temporary folder, as `run()` wires it.
/// Fields drop in order: the window, then the controller, then the folder.
struct Wired {
    ui: MainWindow,
    ctrl: Rc<RefCell<AppController>>,
    _dir: TempDir,
}

impl Drop for Wired {
    fn drop(&mut self) {
        // show() keeps the component alive until hide(), and with it the controller clones
        // that the callbacks hold: without this, the folder would go before the controller.
        let _ = self.ui.hide();
    }
}

/// A `test_window()`, shown, synced with a fresh `test_controller()` and wired to it (no GPU).
fn wired_window() -> Wired {
    let ui = test_window();
    let (dir, ctrl, _now) = test_support::test_controller();
    let ctrl = Rc::new(RefCell::new(ctrl));
    ui.show().expect("show MainWindow");
    sync_ui(&ui, &ctrl.borrow());
    wire_callbacks(&ui, &ctrl, false);
    Wired { ui, ctrl, _dir: dir }
}

#[test]
fn space_draws_at_startup() {
    let ui = test_window();
    let (count, spy) = counter();
    ui.on_spin_or_stop(spy);
    press(&ui, Key::Space);
    assert_eq!(count.get(), 1);
}

#[test]
fn f12_toggles_the_debug_overlay_at_startup() {
    let ui = test_window();
    let (count, spy) = counter();
    ui.on_toggle_debug_overlay(spy);
    press(&ui, Key::F12);
    assert_eq!(count.get(), 1);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn result_overlay_takes_the_keyboard_and_gives_it_back() {
    let ui = test_window();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&actions);
    ui.on_result_action(move |action| record.borrow_mut().push(action));
    let (adds, add) = counter();
    ui.on_add_entries(move |_| {
        add();
        true
    });
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    ui.set_result_open(true);
    press(&ui, Key::Return);
    assert_eq!(*actions.borrow(), [0], "Return applies the highlighted action, Done");
    assert_eq!(adds.get(), 0, "the add field lost the keyboard when the result opened");

    ui.set_result_open(false);
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1, "Space draws again once the result is closed");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn closing_the_lists_modal_gives_the_keyboard_back() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    press_with(&ui, Key::Control, "n");
    assert!(ui.get_lists_open(), "Ctrl+N opens the lists");
    click(&ui, "new-list-edit");
    press(&ui, Key::Escape);
    assert!(!ui.get_lists_open(), "Esc closes the lists");
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn switching_tabs_gives_the_keyboard_back() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "title-edit");
    ui.set_active_tab(1);
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn pressing_the_stage_gives_the_keyboard_back() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    click(&ui, "stage-touch");
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
    assert_eq!(ui.get_new_entry_text(), "");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn escape_leaves_a_text_field() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    press(&ui, Key::Escape);
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
    assert_eq!(ui.get_new_entry_text(), "");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn enter_in_the_title_gives_the_keyboard_back() {
    let ui = test_window();
    // Start empty: a click places the caret (here after the default title) instead of selecting
    // the text as Tab focus does, and the commit should get just what was typed.
    ui.set_list_title("".into());
    let titles = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&titles);
    ui.on_commit_list_title(move |title| record.borrow_mut().push(title));
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "title-edit");
    press(&ui, "A");
    press(&ui, Key::Return);
    assert_eq!(*titles.borrow(), ["A"]);
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn enter_in_an_entry_row_gives_the_keyboard_back() {
    let ui = test_window();
    ui.set_entries(ModelRc::new(VecModel::from(vec![EntryRow { text: "Pizza".into(), ..Default::default() }])));
    ui.show().expect("show MainWindow");
    // The spy takes any arguments: the test is about where the keyboard goes, not the edit.
    let (edits, edit) = counter();
    ui.on_set_entry_text(move |_, _| edit());
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "entry-text-edit");
    press(&ui, "x");
    press(&ui, Key::Return);
    assert_eq!(edits.get(), 1);
    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1);
    ui.hide().expect("hide MainWindow");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn enter_in_the_new_list_field_gives_the_keyboard_back() {
    let ui = test_window();
    let names = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&names);
    ui.on_create_list(move |name| record.borrow_mut().push(name));

    press_with(&ui, Key::Control, "n");
    click(&ui, "new-list-edit");
    press(&ui, "A");
    press(&ui, Key::Return);
    assert_eq!(*names.borrow(), ["A"]);
    // The lists stay open after a create, and Space draws nothing behind them: a key that the
    // field would type shows where the keyboard went.
    press(&ui, "B");
    assert_eq!(ui.get_new_list_title(), "", "the new-list field kept the keyboard");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn ctrl_enter_draws_from_a_text_field() {
    let ui = test_window();
    let (adds, add) = counter();
    ui.on_add_entries(move |_| {
        add();
        true
    });
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    press(&ui, "x");
    press_with(&ui, Key::Control, Key::Return);
    assert_eq!(spins.get(), 1);
    assert_eq!(adds.get(), 0, "the field never sees the Return");
    assert_eq!(ui.get_new_entry_text(), "x");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn space_types_in_text_fields() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    press(&ui, Key::Space);
    assert_eq!(ui.get_new_entry_text(), " ");
    assert_eq!(spins.get(), 0);
}

/// Opens or closes one overlay through its property, as Rust and the Slint handlers do.
type SetOpen = fn(&MainWindow, bool);

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn every_overlay_takes_the_keyboard_from_a_field() {
    let ui = test_window();
    let overlays: [(&str, SetOpen); 5] = [
        ("result", MainWindow::set_result_open),
        ("lists", MainWindow::set_lists_open),
        ("preferences", MainWindow::set_settings_open),
        ("about", MainWindow::set_about_open),
        ("menu", MainWindow::set_menu_open),
    ];
    for (name, set_open) in overlays {
        click(&ui, "add-edit");
        set_open(&ui, true);
        press(&ui, "x");
        assert_eq!(ui.get_new_entry_text(), "", "the {name} overlay left the keyboard in the add field");
        set_open(&ui, false);
    }
}

#[test]
fn ctrl_enter_never_draws_behind_a_modal() {
    let ui = test_window();
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);
    let modals: [SetOpen; 4] = [
        MainWindow::set_result_open,
        MainWindow::set_lists_open,
        MainWindow::set_settings_open,
        MainWindow::set_about_open,
    ];
    for set_open in modals {
        set_open(&ui, true);
        press_with(&ui, Key::Control, Key::Return);
        set_open(&ui, false);
    }
    assert_eq!(spins.get(), 0);
    press_with(&ui, Key::Control, Key::Return);
    assert_eq!(spins.get(), 1, "Ctrl+Enter draws once the modals are closed");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_headless_window_lists_the_starter_entries() {
    let h = wired_window();
    assert_eq!(h.ctrl.borrow().doc().entries.len(), 6);
    assert_eq!(h.ui.get_entries().row_count(), 6);
    assert_eq!(by_type(&h.ui, "CheckBox").len(), 6);
    assert_eq!(h.ui.get_list_title(), "Pranzo");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn the_window_text_follows_the_ui_language() {
    let h = wired_window();
    let shown = |label: &str| ElementHandle::find_by_accessible_label(&h.ui, label).count();
    assert_eq!((shown("Undo"), shown("Annulla")), (1, 0), "tests start in English");

    h.ctrl.borrow_mut().set_os_language(UiLanguage::It);
    sync_ui(&h.ui, &h.ctrl.borrow());
    assert_eq!((shown("Undo"), shown("Annulla")), (0, 1), "System follows the OS language");

    h.ui.invoke_set_pref_lang(2); // English, as Preferences sets it
    assert_eq!((shown("Undo"), shown("Annulla")), (1, 0), "the preference overrides the OS");
}

/// The stage colours of the dark and the light theme (`Tokens.stage-bg`).
const DARK_STAGE: Color = Color::from_rgb_u8(0x1e, 0x1f, 0x24);
const LIGHT_STAGE: Color = Color::from_rgb_u8(0xf3, 0xf5, 0xf8);

#[test]
fn system_theme_follows_the_os_scheme_live() {
    // Dark before the window exists: stage-bg-changed never reports the colour a window
    // starts with.
    set_os_scheme(true);
    let ui = test_window();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    ui.on_stage_bg_changed(move |color| record.borrow_mut().push(color));
    let is_dark = || ui.global::<Tokens>().get_is_dark();

    ui.invoke_apply_appearance(0, false); // System, as sync_ui applies it at startup
    assert!(is_dark(), "System starts with the OS scheme");
    assert_eq!(ui.get_stage_bg(), DARK_STAGE);

    set_os_scheme(false);
    settle();
    assert!(!is_dark(), "System follows the OS to light");
    assert_eq!(ui.get_stage_bg(), LIGHT_STAGE);
    assert_eq!(*seen.borrow(), [LIGHT_STAGE]);

    ui.invoke_apply_appearance(2, false); // Dark
    settle();
    assert!(is_dark(), "Dark holds on a light OS");
    assert_eq!(*seen.borrow(), [LIGHT_STAGE, DARK_STAGE]);

    ui.invoke_apply_appearance(0, false); // System again
    settle();
    assert!(!is_dark(), "System follows the OS again after Dark");
    assert_eq!(*seen.borrow(), [LIGHT_STAGE, DARK_STAGE, LIGHT_STAGE]);

    set_os_scheme(true);
    settle();
    assert!(is_dark(), "System still follows the OS live after a forced theme");
    assert_eq!(*seen.borrow(), [LIGHT_STAGE, DARK_STAGE, LIGHT_STAGE, DARK_STAGE]);

    ui.invoke_apply_appearance(1, false); // Light
    settle();
    assert!(!is_dark(), "Light holds on a dark OS");
    assert_eq!(*seen.borrow(), [LIGHT_STAGE, DARK_STAGE, LIGHT_STAGE, DARK_STAGE, LIGHT_STAGE]);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn multi_line_paste_keeps_its_line_breaks() {
    let ui = test_window();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    ui.on_add_entries(move |val| {
        record.borrow_mut().push(val.to_string());
        true
    });

    click(&ui, "add-edit");
    set_clipboard("Pizza\r\nSushi\n\nRamen");
    press_with(&ui, Key::Control, "v");
    assert_eq!(ui.get_new_entry_text(), "Pizza\r\nSushi\n\nRamen");

    press(&ui, Key::Return);
    assert_eq!(*seen.borrow(), ["Pizza\r\nSushi\n\nRamen"]);
    assert_eq!(ui.get_new_entry_text(), "");
    let texts: Vec<String> = sorte_core::entries_from_lines(&seen.borrow()[0]).into_iter().map(|e| e.text).collect();
    assert_eq!(texts, ["Pizza", "Sushi", "Ramen"]);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn shift_enter_breaks_the_line() {
    let ui = test_window();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    ui.on_add_entries(move |val| {
        record.borrow_mut().push(val.to_string());
        true
    });

    click(&ui, "add-edit");
    press(&ui, "a");
    press_with(&ui, Key::Shift, Key::Return);
    assert_eq!(ui.get_new_entry_text(), "a\n");
    assert!(seen.borrow().is_empty());

    press(&ui, "b");
    press(&ui, Key::Return);
    assert_eq!(*seen.borrow(), ["a\nb"]);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn the_add_field_grows_to_five_lines() {
    let ui = test_window();
    let field_height = || {
        settle();
        ElementHandle::find_by_element_id(&ui, "MainWindow::add-edit")
            .next()
            .expect("MainWindow::add-edit")
            .size()
            .height
    };

    ui.set_new_entry_text("a".into());
    assert_eq!(field_height(), 44.0);

    ui.set_new_entry_text("a\nb\nc".into());
    assert_eq!(field_height(), 84.0);

    ui.set_new_entry_text("a\r\nb".into());
    assert_eq!(field_height(), 64.0);

    ui.set_new_entry_text("1\n2\n3\n4\n5\n6\n7".into());
    assert_eq!(field_height(), 124.0);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn pasting_lines_adds_one_entry_per_line_in_one_undo_step() {
    let h = wired_window();
    click(&h.ui, "add-edit");
    set_clipboard("Tacos\n\n  Gnocchi \n");
    press_with(&h.ui, Key::Control, "v");
    press(&h.ui, Key::Return);

    let entries = h.ui.get_entries();
    assert_eq!(entries.row_count(), 8);
    let texts: Vec<String> = (0..entries.row_count()).map(|i| entries.row_data(i).unwrap().text.to_string()).collect();
    assert!(texts.iter().any(|t| t == "Tacos"));
    assert!(texts.iter().any(|t| t == "Gnocchi"));

    h.ui.invoke_undo();
    assert_eq!(h.ui.get_entries().row_count(), 6);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn pasting_1200_mixed_lines_adds_one_entry_per_line_in_one_undo_step() {
    let h = wired_window();
    let mut pasted = String::new();
    for i in 0..1200 {
        let sep = match i % 3 {
            0 => "\r\n",
            1 => "\r",
            _ => "\n",
        };
        if i == 5 {
            pasted.push_str("\t  \r\n   \n");
        }
        let line = match i {
            10 => "🍕 Pizza".to_owned(),
            20 => "مرحبا".to_owned(),
            _ => format!("  \tEntry {i} "),
        };
        pasted.push_str(&line);
        pasted.push_str(sep);
    }

    click(&h.ui, "add-edit");
    set_clipboard(&pasted);
    press_with(&h.ui, Key::Control, "v");
    press(&h.ui, Key::Return);

    assert_eq!(h.ui.get_entries().row_count(), 1206);
    assert_eq!(h.ui.get_new_entry_text(), "");

    press(&h.ui, Key::Escape);
    press_with(&h.ui, Key::Control, "z");
    assert_eq!(h.ui.get_entries().row_count(), 6);
    assert!(!h.ctrl.borrow().can_undo());
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn an_add_during_a_spin_keeps_the_text() {
    let h = wired_window();
    let _ = h.ctrl.borrow_mut().step_frame(
        Instant::now(),
        Viewport { width: 800, height: 600, scale: 1.0 },
        "vello-cpu",
        false,
    );
    h.ui.invoke_spin_or_stop();
    assert!(h.ctrl.borrow().is_spinning());

    click(&h.ui, "add-edit");
    press(&h.ui, "x");
    press(&h.ui, Key::Return);
    assert_eq!(h.ui.get_new_entry_text(), "x");
    assert_eq!(h.ui.get_entries().row_count(), 6);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn enter_on_the_empty_add_field_gives_the_keyboard_back() {
    let ui = test_window();
    let (adds, add) = counter();
    ui.on_add_entries(move |_| {
        add();
        true
    });
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    click(&ui, "add-edit");
    press(&ui, Key::Return);
    assert_eq!(adds.get(), 0, "Return on an empty add field must not submit");

    press(&ui, Key::Space);
    assert_eq!(spins.get(), 1, "Space draws once Return on empty field restores shortcuts");
    assert_eq!(ui.get_new_entry_text(), "");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn ctrl_z_in_the_empty_add_field_undoes_the_list() {
    let ui = test_window();
    let (undos, undo) = counter();
    ui.on_undo(undo);
    let (redos, redo) = counter();
    ui.on_redo(redo);

    click(&ui, "add-edit");
    press_with(&ui, Key::Control, "z");
    assert_eq!(undos.get(), 1);
    press_with(&ui, Key::Control, "y");
    assert_eq!(redos.get(), 1);

    press(&ui, "a");
    press_with(&ui, Key::Control, "z");
    assert_eq!(undos.get(), 1, "non-empty field keeps Ctrl+Z as text-level undo");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn typing_several_entries_keeps_the_keyboard_in_the_add_field() {
    let ui = test_window();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    ui.on_add_entries(move |val| {
        record.borrow_mut().push(val.to_string());
        true
    });

    click(&ui, "add-edit");
    press(&ui, "a");
    press(&ui, Key::Return);
    press(&ui, "b");
    press(&ui, Key::Return);
    assert_eq!(*seen.borrow(), ["a", "b"]);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn sync_ui_keeps_the_entries_model_in_place() {
    let h = wired_window();
    let before = h.ui.get_entries();
    let first = by_type(&h.ui, "CheckBox").remove(0);
    let sushi_id: SharedString = h.ctrl.borrow().doc().entries[1].id.to_string().into();

    h.ui.invoke_step_entry_weight(sushi_id, 1);
    assert!(h.ui.get_entries() == before, "sync_ui must mutate VecModel in place");
    assert_eq!(before.row_data(1).unwrap().weight, 2);
    assert!(first.is_valid(), "existing row widget handle must remain valid");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn an_entry_checkbox_follows_undo() {
    let h = wired_window();
    let cb = by_type(&h.ui, "CheckBox").remove(0);
    cb.invoke_accessible_default_action();
    settle();
    assert!(!h.ctrl.borrow().doc().entries[0].enabled);

    h.ui.invoke_undo();
    settle();
    assert_eq!(cb.accessible_checked(), Some(true));
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_sound_switch_follows_undo() {
    let h = wired_window();
    h.ui.set_active_tab(1);
    let sw = by_label(&h.ui, "Spin start sound");
    sw.mock_single_click(PointerEventButton::Left);
    settle();
    assert_eq!(h.ctrl.borrow().doc().settings.sounds.start, SoundChoice::Off);

    h.ui.invoke_undo();
    settle();
    assert_eq!(sw.accessible_checked(), Some(true));
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_sound_switch_refused_during_a_spin_snaps_back() {
    let h = wired_window();
    let before = h.ctrl.borrow().doc().settings.sounds.start.clone();
    let _ = h.ctrl.borrow_mut().step_frame(
        Instant::now(),
        Viewport { width: 800, height: 600, scale: 1.0 },
        "vello-cpu",
        false,
    );
    h.ui.invoke_spin_or_stop();
    assert!(h.ctrl.borrow().is_spinning());

    h.ui.set_active_tab(1);
    let sw = by_label(&h.ui, "Spin start sound");
    sw.mock_single_click(PointerEventButton::Left);
    settle();

    assert_eq!(sw.accessible_checked(), Some(true));
    assert_eq!(h.ctrl.borrow().doc().settings.sounds.start, before);
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn the_title_field_shows_the_title_after_undo() {
    let h = wired_window();
    let title = by_type(&h.ui, "LineEdit")
        .into_iter()
        .find(|el| el.accessible_value().as_deref() == Some("Pranzo"))
        .expect("title LineEdit");
    title.set_accessible_value("Cena");
    h.ui.invoke_commit_list_title("Cena".into());
    settle();
    h.ui.invoke_undo();
    settle();
    assert_eq!(title.accessible_value().as_deref(), Some("Pranzo"));
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn an_entry_draft_survives_an_edit_of_another_row() {
    let h = wired_window();
    let sushi = by_type(&h.ui, "LineEdit")
        .into_iter()
        .find(|el| el.accessible_value().as_deref() == Some("Sushi"))
        .expect("Sushi LineEdit");
    sushi.set_accessible_value("Sush");
    let pizza_id: SharedString = h.ctrl.borrow().doc().entries[0].id.to_string().into();

    h.ui.invoke_step_entry_weight(pizza_id, 1);
    settle();
    assert!(sushi.is_valid());
    assert_eq!(sushi.accessible_value().as_deref(), Some("Sush"));
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn the_entry_row_remove_button_fits_the_side_panel() {
    let assert_inside = |inner: &ElementHandle, outer: &ElementHandle, outer_name: &str| {
        let ip = inner.absolute_position();
        let is = inner.size();
        let op = outer.absolute_position();
        let os = outer.size();
        assert!(
            ip.x >= op.x && ip.y >= op.y && ip.x + is.width <= op.x + os.width && ip.y + is.height <= op.y + os.height,
            "inner ({}, {} + {}x{}) outside {outer_name} ({}, {} + {}x{})",
            ip.x,
            ip.y,
            is.width,
            is.height,
            op.x,
            op.y,
            os.width,
            os.height,
        );
    };

    let h = wired_window();
    for lang in [UiLanguage::En, UiLanguage::It] {
        h.ctrl.borrow_mut().set_os_language(lang);
        sync_ui(&h.ui, &h.ctrl.borrow());
        let x = by_label(&h.ui, "✕");
        let panel = element(&h.ui, "side-panel");
        let list = element(&h.ui, "entry-list");
        assert_inside(&x, &panel, "side-panel");
        assert_inside(&x, &list, "entry-list");
    }
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn dragging_the_duration_slider_is_one_undo_step() {
    let h = wired_window();
    h.ui.set_active_tab(1);
    let slider = by_type(&h.ui, "Slider").remove(0);
    drag_slider(&h.ui, &slider, 8.0, 1.0, 30.0, &[15.0, 30.0, 45.0, 60.0]);

    assert!(h.ctrl.borrow().doc().settings.spin_duration_secs > 8);
    assert!(h.ctrl.borrow().can_undo());

    h.ui.invoke_undo();
    settle();
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 8);
    assert!(!h.ctrl.borrow().can_undo());
    assert_eq!(slider.accessible_value().as_deref(), Some("8"));
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn dragging_the_speed_slider_moves_several_steps() {
    use crate::controller::PickerFieldKind;

    let h = wired_window();
    h.ui.set_active_tab(1);
    let slider = by_type(&h.ui, "Slider").remove(1);
    drag_slider(&h.ui, &slider, 5.0, 1.0, 10.0, &[40.0, 80.0, 120.0, 160.0]);

    let fields = h.ctrl.borrow().picker_schema_fields();
    assert!(matches!(fields[0].kind, PickerFieldKind::Int { value: 9, .. }), "got {:?}", fields[0].kind);

    h.ui.invoke_undo();
    settle();
    let fields = h.ctrl.borrow().picker_schema_fields();
    assert!(matches!(fields[0].kind, PickerFieldKind::Int { value: 5, .. }), "got {:?}", fields[0].kind);
    assert!(!h.ctrl.borrow().can_undo());
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn space_draws_after_moving_a_picker_slider() {
    let h = wired_window();
    h.ui.set_active_tab(1);
    let _ = h.ctrl.borrow_mut().step_frame(
        Instant::now(),
        Viewport { width: 800, height: 600, scale: 1.0 },
        "vello-cpu",
        false,
    );
    click_at(&h.ui, "schema-int-slider", 0.9);
    assert_ne!(h.ui.get_picker_fields().row_data(0).unwrap().num_val, 5.0);

    press(&h.ui, Key::Space);
    assert!(h.ctrl.borrow().is_spinning());
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_duration_arrow_key_press_is_one_undo_step() {
    let h = wired_window();
    h.ui.set_active_tab(1);
    let _ = h.ctrl.borrow_mut().step_frame(
        Instant::now(),
        Viewport { width: 800, height: 600, scale: 1.0 },
        "vello-cpu",
        false,
    );
    let slider = by_type(&h.ui, "Slider").remove(0);
    drag_slider(&h.ui, &slider, 8.0, 1.0, 30.0, &[]);
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 8);

    press(&h.ui, Key::RightArrow);
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 9);
    press(&h.ui, Key::RightArrow);
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 10);

    h.ui.invoke_undo();
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 9);
    h.ui.invoke_undo();
    assert_eq!(h.ctrl.borrow().doc().settings.spin_duration_secs, 8);
    assert!(!h.ctrl.borrow().can_undo());

    press(&h.ui, Key::Space);
    assert!(h.ctrl.borrow().is_spinning());
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_notice_with_a_long_path_stays_inside_the_stage() {
    let assert_inside = |inner: &ElementHandle, outer: &ElementHandle, outer_name: &str| {
        let ip = inner.absolute_position();
        let is = inner.size();
        let op = outer.absolute_position();
        let os = outer.size();
        assert!(
            is.width > 0.0
                && is.height > 0.0
                && ip.x >= op.x
                && ip.y >= op.y
                && ip.x + is.width <= op.x + os.width
                && ip.y + is.height <= op.y + os.height,
            "inner ({}, {} + {}x{}) outside {outer_name} ({}, {} + {}x{})",
            ip.x,
            ip.y,
            is.width,
            is.height,
            op.x,
            op.y,
            os.width,
            os.height,
        );
    };

    let ui = test_window();
    ui.show().expect("show MainWindow");
    let dismissed = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&dismissed);
    let weak = ui.as_weak();
    ui.on_dismiss_notice(move |id| {
        record.borrow_mut().push(id);
        if let Some(win) = weak.upgrade() {
            win.set_notices(ModelRc::new(VecModel::from(Vec::new())));
        }
    });
    let (spins, spin) = counter();
    ui.on_spin_or_stop(spin);

    let long_path = format!("/data/{}/list.json", "a".repeat(300));
    ui.set_notices(ModelRc::new(VecModel::from(vec![NoticeRow {
        id: 1,
        kind: NoticeKind::OpenFailed,
        count: 0,
        path: long_path.into(),
        subject: SharedString::default(),
        reason: IoReason::PermissionDenied,
        dismissible: true,
    }])));

    let stage = element(&ui, "stage-area");
    for (lang, close_label) in [(UiLanguage::En, "Close"), (UiLanguage::It, "Chiudi")] {
        let _ = slint::select_bundled_translation(lang.bundle_name());
        let banner = element(&ui, "notice-banner");
        let close = by_label(&ui, close_label);
        assert!(banner.size().width <= 480.0, "banner width {} > 480", banner.size().width);
        assert_inside(&banner, &stage, "stage-area");
        assert_inside(&close, &banner, "notice-banner");
        assert_inside(&close, &stage, "stage-area");
    }

    for tabs in 1..=10 {
        ui.set_lists_open(false);
        ui.set_menu_open(false);
        settle();
        click_at(&ui, "stage-area", 0.1);
        for _ in 0..tabs {
            press(&ui, Key::Tab);
        }
        press(&ui, Key::Return);
        if !dismissed.borrow().is_empty() {
            break;
        }
    }
    assert_eq!(*dismissed.borrow(), [1], "Close must be reachable with Tab");

    let before_space = spins.get();
    press(&ui, Key::Space);
    assert_eq!(spins.get(), before_space + 1, "dismissing a notice must restore shortcut focus");
    ui.hide().expect("hide MainWindow");
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn the_banner_names_the_minimum_in_both_languages() {
    let w = wired_window();
    let hide_ids: Vec<SharedString> =
        w.ctrl.borrow().doc().entries[1..6].iter().map(|e| e.id.to_string().into()).collect();
    for id in hide_ids {
        w.ui.invoke_toggle_entry_enabled(id);
    }
    settle();

    let row = w.ui.get_notices().row_data(0).expect("spin-block notice row");
    assert_eq!(row.kind, NoticeKind::TooFewEntries);
    assert_eq!(row.count, 2);
    assert_eq!(row.id, 0);
    assert!(!row.dismissible);
    assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, "At least 2 active entries required").count(), 1);

    w.ui.invoke_set_pref_lang(1);
    settle();
    assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, "Servono almeno 2 voci attive").count(), 1);

    w.ui.set_notices(ModelRc::new(VecModel::from(vec![NoticeRow {
        id: 0,
        kind: NoticeKind::TooFewEntries,
        count: 1,
        path: SharedString::default(),
        subject: SharedString::default(),
        reason: IoReason::Other,
        dismissible: false,
    }])));
    settle();
    assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, "Serve almeno 1 voce attiva").count(), 1);

    w.ui.invoke_show_all_entries();
    settle();
    for text in ["At least 2 active entries required", "Servono almeno 2 voci attive", "Serve almeno 1 voce attiva"] {
        assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, text).count(), 0, "{text:?} should clear");
    }
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "needs Slint debug info")]
fn a_disabled_picker_shows_its_range_in_the_ui_language() {
    let w = wired_window();
    w.ui.set_active_tab(1);
    w.ui.set_pickers(ModelRc::new(VecModel::from(vec![PickerOption {
        id: "stub".into(),
        name: "Stub".into(),
        enabled: false,
        min_entries: 3,
        max_entries: 8,
        active: false,
    }])));
    settle();
    assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, "Needs 3–8 entries").count(), 1);

    slint::select_bundled_translation(UiLanguage::It.bundle_name()).expect("select it");
    settle();
    assert_eq!(ElementHandle::find_by_accessible_label(&w.ui, "Richiede 3–8 voci").count(), 1);
}

#[test]
fn seed_text_follows_the_selected_language() {
    let ui = test_window();

    slint::select_bundled_translation(UiLanguage::It.bundle_name()).expect("select it");
    assert_eq!(crate::list_seeds(&ui), test_support::italian_seeds());
    assert_eq!(ui.global::<SeedText>().invoke_copy_title("Cena".into()), "Cena (copia)");

    slint::select_bundled_translation(UiLanguage::En.bundle_name()).expect("select en");
    assert_eq!(crate::list_seeds(&ui), test_support::english_seeds());
    assert_eq!(ui.global::<SeedText>().invoke_copy_title("Cena".into()), "Cena (copy)");
}
