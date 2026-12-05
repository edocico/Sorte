use std::fs;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;
use sorte_core::{AssetRefError, Entry, ListDoc, ListId, ValidationError};
use sorte_store::{
    AppPaths, AppSettings, AutosaveWorker, DataDirIssue, FailureKind, Language, SettingsIssue, Store, StoreError,
    ThemeMode, WindowSize, parse_and_migrate_list, write_atomic,
};
use tempfile::TempDir;

const GOLDEN_SCHEMA_1: &[u8] = include_bytes!("../../sorte-core/tests/fixtures/list-schema-1.json");

fn temp_store() -> (TempDir, Store) {
    let dir = TempDir::new().expect("tempdir");
    let config = dir.path().join("config");
    let data = dir.path().join("data");
    let paths = AppPaths::with_dirs(config, data);
    let store = Store::open(paths).expect("open store");
    (dir, store)
}

/// The wall-clock instant every test that stamps a file name uses.
fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 10, 15, 0).unwrap()
}

/// Sets a folder's permission bits for one test and puts the old ones back when dropped, even
/// after a failed assertion, so `TempDir` can still delete the folder.
#[cfg(unix)]
struct PermissionsGuard {
    path: PathBuf,
    previous: fs::Permissions,
}

#[cfg(unix)]
impl PermissionsGuard {
    fn set_mode(path: &Path, mode: u32) -> Self {
        let previous = fs::metadata(path).expect("read permissions").permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set permissions");
        Self { path: path.to_path_buf(), previous }
    }
}

#[cfg(unix)]
impl Drop for PermissionsGuard {
    fn drop(&mut self) {
        // A panic here, while a failed test unwinds, would abort the whole test binary.
        let _ = fs::set_permissions(&self.path, self.previous.clone());
    }
}

/// Whether a file can be created in `dir` despite its permission bits, as root can: tests of
/// a read-only folder return early then.
#[cfg(unix)]
fn permissions_are_ignored(dir: &Path) -> bool {
    let probe = dir.join("probe");
    let created = fs::write(&probe, b"").is_ok();
    if created {
        let _ = fs::remove_file(&probe);
    }
    created
}

#[test]
fn golden_schema_1_fixture_parses_and_roundtrips() {
    let doc = parse_and_migrate_list(GOLDEN_SCHEMA_1).expect("parse golden fixture");
    assert_eq!(doc.title, "Pranzo del venerdì");
    assert_eq!(doc.entries.len(), 3);
    assert_eq!(doc.visible_entries().count(), 2);

    let (_dir, store) = temp_store();
    store.save_list(&doc).expect("save golden fixture");
    let loaded = store.load_list(doc.id).expect("reload golden fixture");
    assert_eq!(loaded, doc);
}

#[test]
fn rejects_missing_legacy_and_future_schemas() {
    assert!(matches!(parse_and_migrate_list(br#"{"title":"x"}"#), Err(StoreError::MissingSchema)));
    assert!(matches!(
        parse_and_migrate_list(br#"{"schema":0}"#),
        Err(StoreError::UnsupportedLegacySchema { found: 0, supported: 1 })
    ));
    assert!(matches!(
        parse_and_migrate_list(br#"{"schema":99}"#),
        Err(StoreError::UnsupportedFutureSchema { found: 99, supported: 1 })
    ));
}

#[test]
fn data_dir_override_lives_in_config_dir_and_can_be_cleared() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("cfg");
    let default_data = dir.path().join("default_data");
    let custom_data = dir.path().join("custom_data");

    let initial =
        AppPaths::from_config_and_default_data(config_dir.clone(), default_data.clone()).expect("default resolution");
    assert_eq!(initial.data_dir(), default_data);
    assert!(!initial.data_dir_override_path().exists());

    initial.set_custom_data_dir(Some(&custom_data)).expect("set custom dir");
    assert!(initial.data_dir_override_path().exists());
    assert!(!custom_data.join("data-dir.json").exists());

    let resolved =
        AppPaths::from_config_and_default_data(config_dir.clone(), default_data.clone()).expect("override resolution");
    assert_eq!(resolved.data_dir(), custom_data);

    resolved.set_custom_data_dir(None).expect("clear override");
    let reset = AppPaths::from_config_and_default_data(config_dir, default_data.clone()).expect("reset resolution");
    assert_eq!(reset.data_dir(), default_data);
}

#[test]
fn damaged_data_dir_pointer_falls_back_to_the_default_folder() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("cfg");
    let default_data = dir.path().join("default_data");
    let pointer = config_dir.join("data-dir.json");
    fs::create_dir(&config_dir).expect("create config dir");
    fs::write(&pointer, b"{oops").expect("write damaged pointer");

    let (paths, issue) = AppPaths::from_config_or_default_data(config_dir.clone(), default_data.clone(), fixed_now());
    let kept = config_dir.join("data-dir.json.corrupt-20261205T101500Z");
    assert_eq!(paths.data_dir(), default_data);
    assert_eq!(issue, Some(DataDirIssue::Damaged { kept_as: Some(kept.clone()) }));
    assert_eq!(fs::read(&kept).expect("read kept pointer"), b"{oops");
    assert!(!pointer.exists());

    // Another damaged pointer set aside within the same second takes the next free name.
    fs::write(&pointer, b"[1,").expect("write second damaged pointer");
    let (_, issue) = AppPaths::from_config_or_default_data(config_dir.clone(), default_data, fixed_now());
    let kept_again = config_dir.join("data-dir.json.corrupt-20261205T101500Z-1");
    assert_eq!(issue, Some(DataDirIssue::Damaged { kept_as: Some(kept_again.clone()) }));
    assert_eq!(fs::read(&kept_again).expect("read second kept pointer"), b"[1,");
    assert_eq!(fs::read(&kept).expect("read first kept pointer"), b"{oops");
}

#[test]
fn relative_data_dir_pointer_counts_as_damaged() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("cfg");
    let default_data = dir.path().join("default_data");
    fs::create_dir(&config_dir).expect("create config dir");
    fs::write(config_dir.join("data-dir.json"), br#"{"data_dir":"relative/folder"}"#).expect("write pointer");

    let (paths, issue) = AppPaths::from_config_or_default_data(config_dir, default_data.clone(), fixed_now());
    assert_eq!(paths.data_dir(), default_data);
    assert!(matches!(issue, Some(DataDirIssue::Damaged { kept_as: Some(_) })), "got {issue:?}");
}

#[test]
fn unreadable_data_dir_pointer_is_left_in_place() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("cfg");
    let default_data = dir.path().join("default_data");
    let pointer = config_dir.join("data-dir.json");
    fs::create_dir_all(&pointer).expect("create the pointer as a folder");

    let (paths, issue) = AppPaths::from_config_or_default_data(config_dir, default_data.clone(), fixed_now());
    assert_eq!(paths.data_dir(), default_data);
    assert!(matches!(issue, Some(DataDirIssue::Unreadable { .. })), "got {issue:?}");
    assert!(pointer.is_dir());
}

#[cfg(unix)]
#[test]
fn damaged_pointer_that_cannot_be_moved_stays_in_place() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("cfg");
    let default_data = dir.path().join("default_data");
    let pointer = config_dir.join("data-dir.json");
    fs::create_dir(&config_dir).expect("create config dir");
    fs::write(&pointer, b"{oops").expect("write damaged pointer");
    let _read_only = PermissionsGuard::set_mode(&config_dir, 0o555);
    if permissions_are_ignored(&config_dir) {
        return;
    }

    let (paths, issue) = AppPaths::from_config_or_default_data(config_dir, default_data.clone(), fixed_now());
    assert_eq!(paths.data_dir(), default_data);
    assert_eq!(issue, Some(DataDirIssue::Damaged { kept_as: None }));
    assert_eq!(fs::read(&pointer).expect("read pointer"), b"{oops");
}

#[test]
fn atomic_write_overwrites_cleanly_without_leaving_temp_files() {
    let dir = TempDir::new().expect("tempdir");
    let target = dir.path().join("nested").join("settings.json");

    write_atomic(&target, b"first payload").expect("first write");
    assert_eq!(fs::read(&target).expect("read first"), b"first payload");

    write_atomic(&target, b"second").expect("second write");
    assert_eq!(fs::read(&target).expect("read second"), b"second");

    let leftovers: Vec<_> = fs::read_dir(target.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
}

#[cfg(unix)]
#[test]
fn write_atomic_names_the_target_when_the_folder_is_read_only() {
    let dir = TempDir::new().expect("tempdir");
    let folder = dir.path().join("data");
    fs::create_dir(&folder).expect("create folder");
    let target = folder.join("settings.json");
    let _read_only = PermissionsGuard::set_mode(&folder, 0o555);
    if permissions_are_ignored(&folder) {
        return;
    }

    match write_atomic(&target, b"x") {
        Err(StoreError::Io { path, source }) => {
            assert_eq!(path, target);
            assert_eq!(source.kind(), ErrorKind::PermissionDenied);
        }
        other => panic!("expected StoreError::Io, got {other:?}"),
    }
    let leftovers: Vec<_> = fs::read_dir(&folder)
        .expect("list folder")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
}

#[test]
fn settings_defaults_clamping_and_persistence() {
    let (_dir, store) = temp_store();
    assert_eq!(store.load_settings().expect("missing settings uses default"), AppSettings::default());
    assert_eq!(store.load_settings_or_reset(fixed_now()), (AppSettings::default(), None));

    let custom = AppSettings {
        schema: 1,
        theme: ThemeMode::Dark,
        language: Language::It,
        master_volume: 1.8,
        reduce_motion: true,
        active_list_id: Some(ListId::random()),
        audio_trim_ms: -250,
        window_size: Some(WindowSize { width: 1280, height: 800 }),
    };
    store.save_settings(&custom).expect("save settings");
    let loaded = store.load_settings().expect("load settings");
    assert_eq!(store.load_settings_or_reset(fixed_now()), (loaded.clone(), None));
    assert_eq!(loaded.theme, ThemeMode::Dark);
    assert_eq!(loaded.language, Language::It);
    assert_eq!(loaded.master_volume, 1.0);
    assert_eq!(loaded.audio_trim_ms, -100);
    assert_eq!(loaded.window_size, Some(WindowSize { width: 1280, height: 800 }));
    assert!(loaded.reduce_motion);
    assert_eq!(loaded.active_list_id, custom.active_list_id);

    // Partial JSON still decodes missing fields cleanly to defaults.
    fs::write(store.paths().settings_path(), serde_json::to_vec(&json!({ "theme": "light" })).unwrap()).unwrap();
    let partial = store.load_settings().expect("partial settings");
    assert_eq!(partial.theme, ThemeMode::Light);
    assert_eq!(partial.language, Language::System);
    assert!((partial.master_volume - 0.85).abs() < 1e-6);
}

#[test]
fn damaged_settings_are_set_aside_and_replaced_by_defaults() {
    let (_dir, store) = temp_store();
    let settings = store.paths().settings_path();
    fs::write(&settings, b"{oops").expect("write damaged settings");

    let (loaded, issue) = store.load_settings_or_reset(fixed_now());
    let kept = store.paths().data_dir().join("settings.json.corrupt-20261205T101500Z");
    assert_eq!(loaded, AppSettings::default());
    assert_eq!(issue, Some(SettingsIssue::Damaged { kept_as: Some(kept.clone()) }));
    assert_eq!(fs::read(&kept).expect("read kept settings"), b"{oops");
    assert!(!settings.exists());
    assert!(issue.is_some_and(|issue| issue.allows_saving()));
}

#[test]
fn unreadable_settings_are_left_in_place() {
    let (_dir, store) = temp_store();
    let settings = store.paths().settings_path();
    fs::create_dir(&settings).expect("create settings.json as a folder");

    let (loaded, issue) = store.load_settings_or_reset(fixed_now());
    assert_eq!(loaded, AppSettings::default());
    let issue = issue.expect("unreadable settings are reported");
    assert!(matches!(issue, SettingsIssue::Unreadable { .. }), "got {issue:?}");
    assert!(!issue.allows_saving());
    assert!(settings.is_dir());
}

#[cfg(unix)]
#[test]
fn damaged_settings_that_cannot_be_moved_stay_put() {
    let (_dir, store) = temp_store();
    let data = store.paths().data_dir();
    let settings = store.paths().settings_path();
    fs::write(&settings, b"{oops").expect("write damaged settings");
    let _read_only = PermissionsGuard::set_mode(data, 0o555);
    if permissions_are_ignored(data) {
        return;
    }

    let (loaded, issue) = store.load_settings_or_reset(fixed_now());
    assert_eq!(loaded, AppSettings::default());
    let issue = issue.expect("damaged settings are reported");
    assert_eq!(issue, SettingsIssue::Damaged { kept_as: None });
    assert!(!issue.allows_saving());
    assert_eq!(fs::read(&settings).expect("read settings"), b"{oops");
}

#[test]
fn store_crud_scan_ordering_and_corrupt_file_isolation() {
    let (_dir, store) = temp_store();

    let mut older = ListDoc::new("Older list");
    older.entries.push(Entry::new("A"));
    older.updated_at = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();

    let mut newer = ListDoc::new("Newer list");
    newer.entries.push(Entry::new("B"));
    newer.entries.push(Entry::new("C"));
    newer.updated_at = Utc.with_ymd_and_hms(2026, 2, 1, 12, 0, 0).unwrap();

    store.save_list(&older).expect("save older");
    store.save_list(&newer).expect("save newer");

    // Temp staging file is ignored; corrupt file is reported in `corrupt` without hiding valid lists.
    fs::write(store.paths().lists_dir().join(".tmp-staged.json"), b"partial").unwrap();
    fs::write(store.paths().lists_dir().join("broken.json"), b"{not valid json").unwrap();

    let scan = store.scan_lists().expect("scan lists");
    assert_eq!(scan.lists.len(), 2);
    assert_eq!(scan.lists[0].id, newer.id);
    assert_eq!(scan.lists[0].entry_count, 2);
    assert_eq!(scan.lists[1].id, older.id);
    assert_eq!(scan.corrupt.len(), 1);
    assert!(scan.corrupt[0].0.ends_with("broken.json"));

    assert!(store.delete_list(older.id).expect("delete existing"));
    assert!(!store.delete_list(older.id).expect("delete already missing"));
    let scan_after = store.scan_lists().expect("scan after delete");
    assert_eq!(scan_after.lists.len(), 1);
    assert_eq!(scan_after.lists[0].id, newer.id);
}

#[test]
fn startup_sets_damaged_lists_aside_and_leaves_newer_ones() {
    let (_dir, store) = temp_store();
    let mut older = ListDoc::new("Older list");
    older.updated_at = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
    let mut newer = ListDoc::new("Newer list");
    newer.updated_at = Utc.with_ymd_and_hms(2026, 2, 1, 12, 0, 0).unwrap();
    store.save_list(&older).expect("save older");
    store.save_list(&newer).expect("save newer");
    let damaged_id = ListId::random();
    let damaged = store.paths().list_path(damaged_id);
    let from_newer_sorte = store.paths().list_path(ListId::random());
    fs::write(&damaged, b"{oops").expect("write damaged list");
    fs::write(&from_newer_sorte, br#"{"schema":99}"#).expect("write list from a newer Sorte");

    let report = store.load_at_startup(fixed_now(), None);
    let ids: Vec<ListId> = report.lists.iter().map(|list| list.id).collect();
    assert_eq!(ids, [newer.id, older.id]);
    let kept = store.paths().lists_dir().join(format!("{damaged_id}.json.corrupt-20261205T101500Z"));
    assert_eq!(fs::read(&kept).expect("read kept list"), b"{oops");
    assert_eq!(report.lists_set_aside, [kept]);
    assert!(!damaged.exists());
    assert_eq!(report.lists_left_in_place.len(), 1, "left in place: {:?}", report.lists_left_in_place);
    let (left_path, left_error) = &report.lists_left_in_place[0];
    assert_eq!(left_path, &from_newer_sorte);
    assert!(matches!(left_error, StoreError::UnsupportedFutureSchema { found: 99, .. }), "got {left_error:?}");
    assert_eq!(fs::read(&from_newer_sorte).expect("read list from a newer Sorte"), br#"{"schema":99}"#);
    assert_eq!(report.settings, AppSettings::default());
    assert_eq!(report.settings_issue, None);

    // The kept file no longer ends in .json, so the next start does not meet it again.
    let again = store.load_at_startup(fixed_now(), None);
    assert!(again.lists_set_aside.is_empty(), "set aside again: {:?}", again.lists_set_aside);
}

#[test]
fn startup_survives_a_lists_path_that_is_not_a_folder() {
    let (_dir, store) = temp_store();
    let saved = AppSettings { theme: ThemeMode::Dark, reduce_motion: true, ..AppSettings::default() };
    store.save_settings(&saved).expect("save settings");
    let lists = store.paths().lists_dir();
    fs::remove_dir(&lists).expect("remove the lists folder");
    fs::write(&lists, b"not a folder").expect("write a file in its place");
    let data_dir_issue = Some(DataDirIssue::Damaged { kept_as: None });

    let report = store.load_at_startup(fixed_now(), data_dir_issue.clone());
    assert!(report.lists.is_empty(), "lists: {:?}", report.lists);
    assert!(report.lists_unreadable.is_some(), "got {report:?}");
    // The rest of the report still arrives: the saved settings, and the data-folder issue that
    // resolving the folder reported.
    assert_eq!(report.settings, saved);
    assert_eq!(report.settings_issue, None);
    assert_eq!(report.data_dir_issue, data_dir_issue);
}

#[test]
fn the_report_carries_the_settings_issue() {
    let (_dir, store) = temp_store();
    fs::write(store.paths().settings_path(), b"{oops").expect("write damaged settings");

    let report = store.load_at_startup(fixed_now(), None);
    let kept = store.paths().data_dir().join("settings.json.corrupt-20261205T101500Z");
    assert_eq!(report.settings, AppSettings::default());
    assert_eq!(report.settings_issue, Some(SettingsIssue::Damaged { kept_as: Some(kept) }));
}

#[cfg(unix)]
#[test]
fn damaged_lists_that_cannot_be_moved_stay_put() {
    let (_dir, store) = temp_store();
    let lists = store.paths().lists_dir();
    let damaged = store.paths().list_path(ListId::random());
    fs::write(&damaged, b"{oops").expect("write damaged list");
    let _read_only = PermissionsGuard::set_mode(&lists, 0o555);
    if permissions_are_ignored(&lists) {
        return;
    }

    let report = store.load_at_startup(fixed_now(), None);
    assert!(report.lists_set_aside.is_empty(), "set aside: {:?}", report.lists_set_aside);
    assert_eq!(report.lists_left_in_place.len(), 1, "left in place: {:?}", report.lists_left_in_place);
    let (left_path, left_error) = &report.lists_left_in_place[0];
    assert_eq!(left_path, &damaged);
    // The entry keeps the scan's error, which says why the list was not loaded.
    assert_eq!(left_error.failure_kind(), FailureKind::Damaged, "got {left_error:?}");
    assert_eq!(fs::read(&damaged).expect("read damaged list"), b"{oops");
}

#[test]
fn store_errors_name_their_failure_kind_and_path() {
    let file = PathBuf::from("data").join("lists").join("a.json");
    let json_error = || serde_json::from_slice::<serde_json::Value>(b"{oops").unwrap_err();
    let cases = [
        (StoreError::NoProjectDirs, FailureKind::Internal, None),
        (
            StoreError::Io { path: file.clone(), source: ErrorKind::PermissionDenied.into() },
            FailureKind::Io(ErrorKind::PermissionDenied),
            Some(file.as_path()),
        ),
        (StoreError::Json { path: file.clone(), source: json_error() }, FailureKind::Damaged, Some(file.as_path())),
        // JSON parsed from memory names no file.
        (StoreError::Json { path: PathBuf::new(), source: json_error() }, FailureKind::Damaged, None),
        (
            StoreError::Serialize { path: file.clone(), source: json_error() },
            FailureKind::Internal,
            Some(file.as_path()),
        ),
        (StoreError::MissingSchema, FailureKind::Damaged, None),
        (StoreError::UnsupportedFutureSchema { found: 99, supported: 1 }, FailureKind::Newer, None),
        (StoreError::UnsupportedLegacySchema { found: 0, supported: 1 }, FailureKind::Damaged, None),
        (StoreError::Validation(ValidationError::SpinDurationOutOfRange { secs: 0 }), FailureKind::Damaged, None),
        (
            StoreError::ListIdMismatch { expected: ListId::random(), found: ListId::random() },
            FailureKind::Damaged,
            None,
        ),
        (StoreError::AssetRef(AssetRefError::InvalidExtension("../png".to_owned())), FailureKind::Internal, None),
        (StoreError::WorkerStopped, FailureKind::Internal, None),
    ];
    for (err, kind, path) in cases {
        assert_eq!(err.failure_kind(), kind, "{err:?}");
        assert_eq!(err.path(), path, "{err:?}");
    }
}

#[test]
fn asset_store_deduplicates_by_sha256_and_rejects_bad_extensions() {
    let (_dir, store) = temp_store();
    let payload = b"fake-png-bytes";

    let first = store.put_asset(payload, "PNG").expect("put asset");
    assert_eq!(first.ext(), "png");
    assert!(store.has_asset(&first));
    assert_eq!(store.read_asset(&first).expect("read asset"), payload);

    let second = store.put_asset(payload, "png").expect("dedup put");
    assert_eq!(first, second);

    assert!(matches!(store.put_asset(payload, "../png"), Err(StoreError::AssetRef(_))));
}

#[test]
fn autosave_worker_coalesces_debounces_flushes_and_finishes_on_drop() {
    let (_dir, store) = temp_store();
    let mut doc = ListDoc::new("Draft");
    doc.entries.push(Entry::new("One"));
    let id = doc.id;

    let worker = AutosaveWorker::with_debounce(store.clone(), Duration::from_millis(60));
    worker.schedule_list(doc.clone());

    doc.title = "Edited".to_owned();
    doc.entries.push(Entry::new("Two"));
    worker.schedule_list(doc.clone());

    let prefs = AppSettings { reduce_motion: true, ..Default::default() };
    worker.schedule_settings(prefs);

    // Explicit synchronous flush guarantees persistence right away.
    worker.flush().expect("explicit flush");
    assert_eq!(store.load_list(id).expect("load flushed").title, "Edited");
    assert!(store.load_settings().expect("load settings").reduce_motion);

    // Debounced timer flush without explicit `flush()`.
    doc.title = "Debounced".to_owned();
    worker.schedule_list(doc.clone());
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if store.load_list(id).expect("load").title == "Debounced" {
            break;
        }
        assert!(Instant::now() < deadline, "debounce timer did not flush within 2s");
        std::thread::sleep(Duration::from_millis(15));
    }

    // Pending edit scheduled right before drop is flushed cleanly on drop.
    doc.title = "Final on drop".to_owned();
    worker.schedule_list(doc);
    drop(worker);
    assert_eq!(store.load_list(id).expect("load after drop").title, "Final on drop");
}
