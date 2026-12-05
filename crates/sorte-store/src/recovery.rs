//! Recovery from damaged files: each one is moved aside under a dated name, so startup can go on
//! with defaults and the user can still get the old bytes back. [`Store::load_at_startup`] gathers
//! what startup found, problems included, into one [`StartupReport`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::atomic::{parent_dir, sync_dir};
use crate::{AppSettings, DataDirIssue, FailureKind, ListSummary, Store, StoreError};

/// Why the saved settings were not used at startup, which leaves the defaults in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsIssue {
    /// `settings.json` is not valid settings JSON.
    Damaged {
        /// Where the file was moved, beside its old name. `None` when it could not be moved: it
        /// then stays in place, and is read and reported again at the next start.
        kept_as: Option<PathBuf>,
    },
    /// `settings.json` could not be read, so it is left in place.
    Unreadable {
        /// Why reading failed.
        kind: io::ErrorKind,
    },
}

impl SettingsIssue {
    /// Whether the app may write `settings.json` in this session: only once the damaged file
    /// has been moved aside. Otherwise a save would replace a file the user may still need.
    pub fn allows_saving(&self) -> bool {
        matches!(self, Self::Damaged { kept_as: Some(_) })
    }
}

/// What startup read from the data folder, with every problem it met on the way, so the app can
/// report them together.
#[derive(Debug)]
pub struct StartupReport {
    /// The settings to use: the saved ones, or the defaults when there are none or
    /// `settings_issue` says why they were not used.
    pub settings: AppSettings,
    /// Why the saved settings were not used, if they were not.
    pub settings_issue: Option<SettingsIssue>,
    /// Why `data-dir.json` was ignored, as resolving the data folder reported it.
    pub data_dir_issue: Option<DataDirIssue>,
    /// The lists that loaded, newest first.
    pub lists: Vec<ListSummary>,
    /// Why the `lists` folder could not be read. `lists` is then empty.
    pub lists_unreadable: Option<io::ErrorKind>,
    /// Where damaged list files were moved, beside their old names.
    pub lists_set_aside: Vec<PathBuf>,
    /// List files left where they are, each with the error that kept it out of `lists`: written
    /// by a newer Sorte, unreadable, or damaged but impossible to move.
    pub lists_left_in_place: Vec<(PathBuf, StoreError)>,
}

impl Store {
    /// Loads `settings.json` like [`Store::load_settings`], but never fails: whenever the file
    /// cannot be used, the defaults are used and the issue says why.
    ///
    /// - No file: the defaults, with no issue.
    /// - A file that cannot be read: [`SettingsIssue::Unreadable`], and the file is left alone.
    /// - A file that is not valid settings JSON: [`SettingsIssue::Damaged`]. It is moved aside to
    ///   `settings.json.corrupt-<now as UTC>`, or to the first free name with a `-1`, `-2`, …
    ///   suffix. If another instance moved it first, that counts as no issue.
    pub fn load_settings_or_reset(&self, now: DateTime<Utc>) -> (AppSettings, Option<SettingsIssue>) {
        let path = self.paths().settings_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return (AppSettings::default(), None),
            Err(err) => return (AppSettings::default(), Some(SettingsIssue::Unreadable { kind: err.kind() })),
        };
        match serde_json::from_slice::<AppSettings>(&bytes) {
            Ok(settings) => (settings.sanitized(), None),
            Err(_) => (AppSettings::default(), set_aside_damaged_settings(&path, now)),
        }
    }

    /// Reads what the app needs at startup, and never fails: whatever cannot be used is replaced
    /// by defaults or left out, and the report says what and why. `data_dir_issue` is what
    /// resolving the data folder reported, passed through so that every startup problem arrives
    /// in one report.
    ///
    /// The settings come from [`Store::load_settings_or_reset`]. Then the `lists` folder is
    /// scanned once:
    /// - If the folder cannot be read, there are no lists and
    ///   [`lists_unreadable`](StartupReport::lists_unreadable) says why.
    /// - Each damaged list file is moved aside to `<name>.corrupt-<now as UTC>`, which later
    ///   scans skip because it no longer ends in `.json`. A file that cannot be moved stays in
    ///   place.
    /// - Files written by a newer Sorte, and files that cannot be read, stay in place untouched.
    /// - A file that is gone by the time it is read or moved was handled by another instance,
    ///   and is reported nowhere.
    pub fn load_at_startup(&self, now: DateTime<Utc>, data_dir_issue: Option<DataDirIssue>) -> StartupReport {
        let (settings, settings_issue) = self.load_settings_or_reset(now);
        let mut report = StartupReport {
            settings,
            settings_issue,
            data_dir_issue,
            lists: Vec::new(),
            lists_unreadable: None,
            lists_set_aside: Vec::new(),
            lists_left_in_place: Vec::new(),
        };
        match self.scan_lists() {
            Ok(scan) => {
                report.lists = scan.lists;
                (report.lists_set_aside, report.lists_left_in_place) = recover_corrupt_lists(scan.corrupt, now);
            }
            Err(err) => {
                report.lists_unreadable = Some(match err.failure_kind() {
                    FailureKind::Io(kind) => kind,
                    // A scan fails only on I/O errors.
                    FailureKind::Damaged | FailureKind::Newer | FailureKind::Internal => io::ErrorKind::Other,
                });
            }
        }
        report
    }
}

/// Moves the damaged `settings.json` at `path` aside and returns the issue to report. A file that
/// is already gone was moved by another instance starting at the same time, so it counts as
/// handled: no issue, as if there had been no file.
fn set_aside_damaged_settings(path: &Path, now: DateTime<Utc>) -> Option<SettingsIssue> {
    match set_aside(path, now) {
        Ok(kept_as) => Some(SettingsIssue::Damaged { kept_as: Some(kept_as) }),
        Err(err) if is_gone(&err) => None,
        Err(_) => Some(SettingsIssue::Damaged { kept_as: None }),
    }
}

/// Deals with the files a scan of `lists` could not load, given with the scan's errors. Returns
/// where the damaged files were moved, and the files left in place with their scan error: those
/// written by a newer Sorte, those that cannot be read, and damaged files that cannot be moved.
/// A file that is gone, because another instance moved or deleted it first, counts as handled
/// and is in neither.
fn recover_corrupt_lists(
    corrupt: Vec<(PathBuf, StoreError)>,
    now: DateTime<Utc>,
) -> (Vec<PathBuf>, Vec<(PathBuf, StoreError)>) {
    let mut set_aside_paths = Vec::new();
    let mut left_in_place = Vec::new();
    for (path, err) in corrupt {
        match err.failure_kind() {
            // Gone between listing the folder and reading the file.
            FailureKind::Io(io::ErrorKind::NotFound) => {}
            FailureKind::Damaged => match set_aside(&path, now) {
                Ok(kept_as) => set_aside_paths.push(kept_as),
                Err(move_err) if is_gone(&move_err) => {}
                Err(_) => left_in_place.push((path, err)),
            },
            FailureKind::Io(_) | FailureKind::Newer | FailureKind::Internal => left_in_place.push((path, err)),
        }
    }
    (set_aside_paths, left_in_place)
}

/// Whether `err` from [`set_aside`] means the file is gone: another instance moved or deleted it
/// first, so there is nothing left to recover.
fn is_gone(err: &StoreError) -> bool {
    err.failure_kind() == FailureKind::Io(io::ErrorKind::NotFound)
}

/// The name a damaged file called `file_name` is moved to: `<file_name>.corrupt-<UTC time>`, such
/// as `settings.json.corrupt-20261205T101500Z`, with `-<attempt>` appended after the first
/// attempt. It holds no `:`, so it is a valid file name on Windows too.
pub(crate) fn set_aside_name(file_name: &str, now: DateTime<Utc>, attempt: u32) -> String {
    let stamp = now.format("%Y%m%dT%H%M%SZ");
    match attempt {
        0 => format!("{file_name}.corrupt-{stamp}"),
        _ => format!("{file_name}.corrupt-{stamp}-{attempt}"),
    }
}

/// Moves the damaged file at `path` aside, into the same folder under [`set_aside_name`], and
/// returns its new path.
///
/// `fs::rename` replaces an existing target on every OS, so the move takes the first attempt
/// whose name nothing in the folder uses yet. Errors name `path`; `NotFound` means the file is
/// gone, for example because another instance moved it first. Once the rename succeeds the file
/// has moved, so a failure to sync the folder afterwards is ignored: it cannot undo the move.
pub(crate) fn set_aside(path: &Path, now: DateTime<Utc>) -> Result<PathBuf, StoreError> {
    let io_error = |source| StoreError::Io { path: path.to_path_buf(), source };
    let name = path.file_name().ok_or_else(|| io_error(io::ErrorKind::InvalidInput.into()))?.to_string_lossy();
    let mut attempt = 0;
    let target = loop {
        let candidate = path.with_file_name(set_aside_name(&name, now, attempt));
        match fs::symlink_metadata(&candidate) {
            Ok(_) => attempt += 1,
            Err(err) if err.kind() == io::ErrorKind::NotFound => break candidate,
            Err(source) => return Err(io_error(source)),
        }
    };
    fs::rename(path, &target).map_err(io_error)?;
    let _ = sync_dir(parent_dir(path));
    Ok(target)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use sorte_core::ListId;

    use super::*;
    use crate::AppPaths;

    fn fixed_now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 5, 10, 15, 0).unwrap()
    }

    #[test]
    fn set_aside_of_a_file_that_vanished_counts_as_handled() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let open = || {
            let paths = AppPaths::with_dirs(dir.path().join("config"), dir.path().join("data"));
            Store::open(paths).expect("open store")
        };
        let (store_a, store_b) = (open(), open());
        let damaged = store_a.paths().list_path(ListId::random());
        let staged = store_a.paths().lists_dir().join(".tmp-x.json");
        fs::write(&damaged, b"{oops").expect("write damaged list");
        fs::write(&staged, b"{oops").expect("write staged list");

        // Two instances start on one data folder: B scans the lists, then A sets the damaged
        // one aside before B gets to it.
        let scan_b = store_b.scan_lists().expect("scan lists");
        let corrupt_b: Vec<&Path> = scan_b.corrupt.iter().map(|(path, _)| path.as_path()).collect();
        assert_eq!(corrupt_b, [damaged.as_path()]);
        let report_a = store_a.load_at_startup(fixed_now(), None);
        assert_eq!(report_a.lists_set_aside.len(), 1, "A set aside {:?}", report_a.lists_set_aside);

        // B finds the file gone, which counts as handled: no entry in either vector.
        let (set_aside_b, left_in_place_b) = recover_corrupt_lists(scan_b.corrupt, fixed_now());
        assert!(set_aside_b.is_empty(), "B set aside {set_aside_b:?}");
        assert!(left_in_place_b.is_empty(), "B left in place {left_in_place_b:?}");
        let err = set_aside(&damaged, fixed_now()).expect_err("the damaged file is gone");
        assert_eq!(err.failure_kind(), FailureKind::Io(io::ErrorKind::NotFound));
        // Neither instance touches a staged .tmp- file.
        assert_eq!(fs::read(&staged).expect("read staged list"), b"{oops");
    }

    #[test]
    fn damaged_settings_another_instance_already_moved_count_as_handled() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let settings = dir.path().join("settings.json");
        fs::write(&settings, b"{oops").expect("write damaged settings");

        // Two instances read the same damaged settings; the first one moves them aside.
        let first = set_aside_damaged_settings(&settings, fixed_now());
        assert!(matches!(first, Some(SettingsIssue::Damaged { kept_as: Some(_) })), "got {first:?}");
        assert_eq!(set_aside_damaged_settings(&settings, fixed_now()), None);
    }

    #[test]
    fn unreadable_list_files_stay_and_vanished_ones_are_dropped() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let unreadable = dir.path().join("a.json");
        let vanished = dir.path().join("b.json");
        fs::write(&unreadable, b"{}").expect("write list file");
        let io_error =
            |path: &Path, kind: io::ErrorKind| StoreError::Io { path: path.to_path_buf(), source: kind.into() };

        // What a scan reports for a file it may not read, and for one that another instance
        // moved or deleted between listing the folder and reading the file.
        let corrupt = vec![
            (unreadable.clone(), io_error(&unreadable, io::ErrorKind::PermissionDenied)),
            (vanished.clone(), io_error(&vanished, io::ErrorKind::NotFound)),
        ];
        let (moved, left_in_place) = recover_corrupt_lists(corrupt, fixed_now());

        assert!(moved.is_empty(), "set aside {moved:?}");
        assert_eq!(left_in_place.len(), 1, "left in place {left_in_place:?}");
        assert_eq!(left_in_place[0].0, unreadable);
        assert_eq!(left_in_place[0].1.failure_kind(), FailureKind::Io(io::ErrorKind::PermissionDenied));
        assert_eq!(fs::read(&unreadable).expect("read list file"), b"{}");
    }

    #[test]
    fn set_aside_name_stamps_utc_time_and_counts_collisions() {
        let first = set_aside_name("data-dir.json", fixed_now(), 0);
        let third = set_aside_name("data-dir.json", fixed_now(), 2);

        assert_eq!(first, "data-dir.json.corrupt-20261205T101500Z");
        assert_eq!(third, "data-dir.json.corrupt-20261205T101500Z-2");
        assert!(!first.contains(':') && !third.contains(':'), "':' is not allowed in Windows file names");
    }

    #[cfg(unix)]
    #[test]
    fn set_aside_keeps_the_move_when_the_folder_cannot_be_synced() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::TempDir::new().expect("tempdir");
        let folder = dir.path().join("data");
        let damaged = folder.join("settings.json");
        fs::create_dir(&folder).expect("create folder");
        fs::write(&damaged, b"{oops").expect("write damaged file");

        // Without read permission the folder cannot be opened to sync it, but its files can
        // still be renamed.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o300)).expect("make the folder unreadable");
        let sync_fails = sync_dir(&folder).is_err();
        let moved = set_aside(&damaged, fixed_now());
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("restore permissions");
        if !sync_fails {
            // Root ignores the permission bits, so the folder syncs and there is nothing to test.
            return;
        }

        let kept = folder.join("settings.json.corrupt-20261205T101500Z");
        assert_eq!(moved.expect("a moved file counts as set aside"), kept);
        assert_eq!(fs::read(&kept).expect("read kept file"), b"{oops");
        assert!(!damaged.exists());
    }
}
