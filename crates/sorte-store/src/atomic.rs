//! Atomic write helpers (`write_to_temp -> sync_all -> rename -> sync the folder`) so no file in
//! the store is ever left truncated on crash or power loss.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::StoreError;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(all(test, unix))]
thread_local! {
    /// Folders [`sync_dir`] flushed on this thread, oldest first.
    static SYNCED_DIRS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Writes `bytes` to `path` atomically by staging in a sibling temporary file, calling
/// `sync_all`, atomically renaming over the target, and syncing the folder so the rename
/// survives a crash too.
///
/// Errors name `path` when the temporary file cannot be created, written, synced or renamed,
/// and the folder when it cannot be created or synced. After a failed folder sync the new bytes
/// are already in place, so writing them again is harmless.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| StoreError::Io { path: parent.to_path_buf(), source })?;
    }

    let tmp_path = unique_temp_path(path);
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();

    // The hidden temporary name means nothing to the user, so the error names the target.
    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(StoreError::Io { path: path.to_path_buf(), source });
    }

    if let Err(source) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(StoreError::Io { path: path.to_path_buf(), source });
    }

    let dir = parent_dir(path);
    sync_dir(dir).map_err(|source| StoreError::Io { path: dir.to_path_buf(), source })
}

/// Serializes `value` as pretty-printed JSON with a trailing newline and writes it atomically.
pub fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), StoreError> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|source| StoreError::Serialize { path: path.to_path_buf(), source })?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

/// Flushes folder `dir`'s entries to disk (with `sync_all`, an `F_FULLFSYNC` on macOS), so a
/// file renamed or created in it is still there after a crash or power loss.
///
/// Filesystems that cannot sync a folder, such as some FUSE and SMB mounts, report `Unsupported`
/// or `InvalidInput`; those count as success, since nothing more can be done there.
#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    match fs::File::open(dir).and_then(|folder| folder.sync_all()) {
        Ok(()) => {
            #[cfg(test)]
            SYNCED_DIRS.with_borrow_mut(|synced| synced.push(dir.to_path_buf()));
            Ok(())
        }
        Err(err) if matches!(err.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput) => Ok(()),
        Err(err) => Err(err),
    }
}

/// Does nothing: on Windows `File::open` cannot open a folder to flush, and NTFS journals the
/// rename.
#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// The folder that holds `path`: `.` when the parent is missing or empty, as for a bare name.
pub(crate) fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn unique_temp_path(target: &Path) -> PathBuf {
    let parent = parent_dir(target);
    let name = target.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let pid = std::process::id();
    loop {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".tmp-{name}-{pid}-{seq}"));
        if !candidate.exists() {
            return candidate;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_syncs_the_parent_directory_after_renaming() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let lists = tmp.path().join("lists");
        let target = lists.join("a.json");
        // Start from an empty record, whatever ran on this thread before.
        SYNCED_DIRS.with_borrow_mut(Vec::clear);

        write_atomic(&target, b"first").expect("first write");
        write_atomic(&target, b"second").expect("second write");

        assert_eq!(SYNCED_DIRS.take(), [lists.clone(), lists]);
        assert_eq!(fs::read(&target).expect("read target"), b"second");
    }

    #[test]
    fn parent_dir_of_a_bare_file_name_is_the_current_folder() {
        // `File::open("")` fails with NotFound, so the empty parent must become ".".
        assert_eq!(parent_dir(Path::new("settings.json")), Path::new("."));
        assert_eq!(parent_dir(Path::new("lists/a.json")), Path::new("lists"));
    }
}
