//! Constructors shared by the unit tests of this crate.

use std::time::Instant;

use sorte_audio::AudioController;
use sorte_store::{AppPaths, Store};
use tempfile::TempDir;

use crate::controller::AppController;
use crate::fonts::bundled_assets;

/// A store whose config and data folders live inside `dir`.
pub(crate) fn open_store(dir: &TempDir) -> Store {
    Store::open(AppPaths::with_dirs(dir.path().join("cfg"), dir.path().join("data"))).expect("open store")
}

/// A controller on `store`, with silent audio and the bundled fonts.
pub(crate) fn ctrl_with(store: Store) -> AppController {
    let assets = bundled_assets().expect("bundled assets");
    AppController::new(store, AudioController::silent(), assets, Instant::now()).expect("init controller")
}

/// A controller on a fresh temporary folder, with silent audio and the bundled fonts, and the
/// instant it started at. Keep the folder alive as long as the controller: its autosave
/// worker writes there until it is dropped.
pub(crate) fn test_controller() -> (TempDir, AppController, Instant) {
    let dir = TempDir::new().expect("tempdir");
    let store = open_store(&dir);
    let ctrl = ctrl_with(store);
    (dir, ctrl, Instant::now())
}
