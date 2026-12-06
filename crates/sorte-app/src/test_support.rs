//! Constructors and test helpers shared by the unit tests of this crate.

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::{DateTime, TimeZone, Utc};
use sorte_audio::AudioController;
use sorte_store::{AppPaths, IoChannel, Store};
use tempfile::TempDir;

use crate::controller::{AppController, ControllerInit, ListSeeds};
use crate::fonts::bundled_assets;
use crate::notices::Warning;
use crate::registry::PickerRegistry;

/// Fixed UTC instant used when startup or recovery stamps corrupt backups in tests.
pub(crate) fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 10, 15, 0).unwrap()
}

/// A store whose config and data folders live inside `dir`.
pub(crate) fn open_store(dir: &TempDir) -> Store {
    Store::open(AppPaths::with_dirs(dir.path().join("cfg"), dir.path().join("data"))).expect("open store")
}

/// Italian default list seeds matching the legacy hardcoded starter content for existing tests.
pub(crate) fn italian_seeds() -> ListSeeds {
    ListSeeds {
        starter_title: "Pranzo".to_owned(),
        starter_items: ["Pizza", "Sushi", "Pasta", "Hamburger", "Insalata", "Ramen"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        new_list_title: "Nuova lista".to_owned(),
        new_list_items: ["Opzione 1", "Opzione 2"].into_iter().map(str::to_owned).collect(),
    }
}

/// English default list seeds matching `SeedText` under the English source catalogue.
pub(crate) fn english_seeds() -> ListSeeds {
    ListSeeds {
        starter_title: "Lunch".to_owned(),
        starter_items: ["Pizza", "Sushi", "Pasta", "Burger", "Salad", "Ramen"].into_iter().map(str::to_owned).collect(),
        new_list_title: "New list".to_owned(),
        new_list_items: ["Option 1", "Option 2"].into_iter().map(str::to_owned).collect(),
    }
}

/// Builds a [`ControllerInit`] from `store` with startup recovery at [`fixed_now`].
pub(crate) fn test_init(store: Store) -> ControllerInit {
    let startup = store.load_at_startup(fixed_now(), None);
    let assets = bundled_assets().expect("bundled assets");
    ControllerInit {
        store,
        startup,
        audio: AudioController::silent(),
        assets,
        io: IoChannel::new(|| {}),
        registry: PickerRegistry::default(),
        seeds: italian_seeds(),
    }
}

/// A controller on `store`, with silent audio and the bundled fonts.
pub(crate) fn ctrl_with(store: Store) -> AppController {
    AppController::new(test_init(store), Instant::now())
}

/// Active notice warnings in display order.
pub(crate) fn warnings(ctrl: &AppController) -> Vec<Warning> {
    ctrl.notices().iter().map(|n| n.warning.clone()).collect()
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

/// Restores directory/file permissions on drop so `TempDir` cleanup succeeds after failed assertions.
#[cfg(unix)]
pub(crate) struct PermissionsGuard {
    path: PathBuf,
    previous: fs::Permissions,
}

#[cfg(unix)]
impl PermissionsGuard {
    pub(crate) fn set_mode(path: &Path, mode: u32) -> Self {
        let previous = fs::metadata(path).expect("read permissions").permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set permissions");
        Self { path: path.to_path_buf(), previous }
    }
}

#[cfg(unix)]
impl Drop for PermissionsGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.previous.clone());
    }
}

/// Returns `true` when permissions can be bypassed (e.g. root), so permission tests can skip cleanly.
#[cfg(unix)]
pub(crate) fn permissions_are_ignored(dir: &Path) -> bool {
    let probe = dir.join("probe");
    let created = fs::write(&probe, b"").is_ok();
    if created {
        let _ = fs::remove_file(&probe);
    }
    created
}
