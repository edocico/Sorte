//! Headless UI tests: the real `MainWindow` on Slint's testing backend, with no GPU, display
//! or audio device.
//!
//! Each libtest thread gets its own platform. Element searches (`by_type`) need the debug info
//! that `build.rs` emits in dev and test builds only, so the tests that search are ignored in
//! release builds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, TestingBackend, TestingBackendOptions};
use slint::platform::{Clipboard, Key, Platform, PlatformError, WindowAdapter, WindowEvent};
use slint::private_unstable_api::re_exports::ColorScheme;
use slint::{Color, ComponentHandle, LogicalSize, Model, SharedString};
use tempfile::TempDir;

use crate::controller::AppController;
use crate::locale::UiLanguage;
use crate::slint_ui::{MainWindow, Tokens};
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

/// Presses and releases one key, as the keyboard does.
fn press(ui: &MainWindow, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text });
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
