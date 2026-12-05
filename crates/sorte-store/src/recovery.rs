//! Recovery from damaged files: each one is moved aside under a dated name, so startup can go on
//! with defaults and the user can still get the old bytes back.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::StoreError;
use crate::atomic::{parent_dir, sync_dir};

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

    use super::*;

    fn fixed_now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 5, 10, 15, 0).unwrap()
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
