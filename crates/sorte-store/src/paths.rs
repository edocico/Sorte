//! OS standard application directories and optional `data-dir.json` override in `config_dir`.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sorte_core::{AssetRef, ListId};

use crate::recovery::set_aside;
use crate::{StoreError, write_json_atomic};

const OVERRIDE_FILE_NAME: &str = "data-dir.json";

#[derive(Debug, Serialize, Deserialize)]
struct DataDirOverride {
    data_dir: PathBuf,
}

/// Why `data-dir.json` was ignored, which leaves the default data folder in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataDirIssue {
    /// The pointer is not valid JSON, or it names a relative folder.
    Damaged {
        /// Where the pointer was moved, beside its old name. `None` when it could not be moved:
        /// it then stays in place, and is read and reported again at the next start.
        kept_as: Option<PathBuf>,
    },
    /// The pointer could not be read, so it is left in place.
    Unreadable {
        /// Why reading failed.
        kind: std::io::ErrorKind,
    },
    /// The custom folder named by `data-dir.json` could not be created, so Sorte uses the default folder for the session.
    Unavailable {
        /// Custom folder path named in `data-dir.json`.
        path: PathBuf,
        /// Why opening/creating that folder failed.
        kind: std::io::ErrorKind,
    },
}

/// Resolved configuration and data directories for Sorte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
}

impl AppPaths {
    /// Resolves OS standard paths via `ProjectDirs` (`io.github.edocico`, `""`, `"Sorte"`) and
    /// applies `<config_dir>/data-dir.json` when present.
    pub fn resolve() -> Result<Self, StoreError> {
        let project = project_dirs()?;
        Self::from_config_and_default_data(project.config_dir().to_path_buf(), project.data_dir().to_path_buf())
    }

    /// Like [`AppPaths::resolve`], but a `data-dir.json` that cannot be used leaves the default
    /// data folder in use instead of failing, as [`AppPaths::from_config_or_default_data`] says.
    /// The only error is an OS that exposes no standard application directories.
    pub fn resolve_or_default(now: DateTime<Utc>) -> Result<(Self, Option<DataDirIssue>), StoreError> {
        let project = project_dirs()?;
        Ok(Self::from_config_or_default_data(project.config_dir().to_path_buf(), project.data_dir().to_path_buf(), now))
    }

    /// Resolves `data-dir.json` inside `config_dir`, falling back to `default_data_dir` when absent.
    pub fn from_config_and_default_data(config_dir: PathBuf, default_data_dir: PathBuf) -> Result<Self, StoreError> {
        let override_path = config_dir.join(OVERRIDE_FILE_NAME);
        let data_dir = match fs::read(&override_path) {
            Ok(bytes) => {
                let parsed: DataDirOverride = serde_json::from_slice(&bytes)
                    .map_err(|source| StoreError::Json { path: override_path.clone(), source })?;
                parsed.data_dir
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => default_data_dir,
            Err(source) => return Err(StoreError::Io { path: override_path, source }),
        };
        Ok(Self { config_dir, data_dir })
    }

    /// Resolves `data-dir.json` inside `config_dir` like
    /// [`AppPaths::from_config_and_default_data`], but never fails: whenever the pointer cannot
    /// be used, `default_data_dir` is used and the issue says why.
    ///
    /// - No pointer: no issue.
    /// - A pointer that cannot be read: [`DataDirIssue::Unreadable`], and the file is left alone.
    /// - A pointer that is not valid JSON or names a relative folder: [`DataDirIssue::Damaged`].
    ///   It is moved aside to `data-dir.json.corrupt-<now as UTC>`, or to the first free name
    ///   with a `-1`, `-2`, … suffix, so the next start does not meet it again. If another
    ///   instance moved it first, that counts as no issue.
    ///
    /// A valid pointer is followed even when its folder is missing or unusable:
    /// [`Store::open`](crate::Store::open) creates that folder, or fails.
    pub fn from_config_or_default_data(
        config_dir: PathBuf,
        default_data_dir: PathBuf,
        now: DateTime<Utc>,
    ) -> (Self, Option<DataDirIssue>) {
        let pointer = config_dir.join(OVERRIDE_FILE_NAME);
        let (data_dir, issue) = match fs::read(&pointer) {
            Ok(bytes) => match absolute_data_dir(&bytes) {
                Some(custom) => (custom, None),
                None => (default_data_dir, set_aside_damaged_pointer(&pointer, now)),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (default_data_dir, None),
            Err(err) => (default_data_dir, Some(DataDirIssue::Unreadable { kind: err.kind() })),
        };
        (Self { config_dir, data_dir }, issue)
    }

    /// Builds paths directly from explicit directories (primarily for isolated tests).
    pub fn with_dirs(config_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        Self { config_dir: config_dir.into(), data_dir: data_dir.into() }
    }

    /// Directory holding the out-of-data-dir `data-dir.json` pointer.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// Root data directory containing `settings.json`, `lists/` and `assets/`.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Path to `<config_dir>/data-dir.json`.
    pub fn data_dir_override_path(&self) -> PathBuf {
        self.config_dir.join(OVERRIDE_FILE_NAME)
    }

    /// Directory holding per-list JSON files (`<data_dir>/lists`).
    pub fn lists_dir(&self) -> PathBuf {
        self.data_dir.join("lists")
    }

    /// File path for a specific list (`<data_dir>/lists/<uuid>.json`).
    pub fn list_path(&self, id: ListId) -> PathBuf {
        self.lists_dir().join(format!("{id}.json"))
    }

    /// Content-addressed asset directory (`<data_dir>/assets`).
    pub fn assets_dir(&self) -> PathBuf {
        self.data_dir.join("assets")
    }

    /// File path for an [`AssetRef`] inside `assets/`.
    pub fn asset_path(&self, asset: &AssetRef) -> PathBuf {
        self.assets_dir().join(asset.file_name())
    }

    /// Global application settings file (`<data_dir>/settings.json`).
    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    /// Stores or clears the custom data directory override in `<config_dir>/data-dir.json`.
    pub fn set_custom_data_dir(&self, custom_data_dir: Option<&Path>) -> Result<(), StoreError> {
        let override_path = self.data_dir_override_path();
        match custom_data_dir {
            Some(dir) => write_json_atomic(&override_path, &DataDirOverride { data_dir: dir.to_path_buf() }),
            None => match fs::remove_file(&override_path) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(source) => Err(StoreError::Io { path: override_path, source }),
            },
        }
    }
}

/// The OS standard directories for Sorte's app id.
pub(crate) fn project_dirs() -> Result<ProjectDirs, StoreError> {
    ProjectDirs::from("io.github.edocico", "", "Sorte").ok_or(StoreError::NoProjectDirs)
}

/// The folder a `data-dir.json` holding `bytes` names, or `None` when the bytes are not a valid
/// pointer or name a relative folder, which would depend on the working directory.
fn absolute_data_dir(bytes: &[u8]) -> Option<PathBuf> {
    let DataDirOverride { data_dir } = serde_json::from_slice(bytes).ok()?;
    data_dir.is_absolute().then_some(data_dir)
}

/// Moves the damaged pointer at `pointer` aside and returns the issue to report. A pointer that
/// is already gone was moved by another instance starting at the same time, so it counts as
/// handled: no issue, as if there had been no pointer.
fn set_aside_damaged_pointer(pointer: &Path, now: DateTime<Utc>) -> Option<DataDirIssue> {
    match set_aside(pointer, now) {
        Ok(kept_as) => Some(DataDirIssue::Damaged { kept_as: Some(kept_as) }),
        Err(StoreError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(DataDirIssue::Damaged { kept_as: None }),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn a_damaged_pointer_another_instance_already_moved_counts_as_handled() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pointer = dir.path().join(OVERRIDE_FILE_NAME);
        let now = Utc.with_ymd_and_hms(2026, 12, 5, 10, 15, 0).unwrap();
        fs::write(&pointer, b"{oops").expect("write damaged pointer");

        // Two instances read the same damaged pointer; the first one moves it aside.
        let first = set_aside_damaged_pointer(&pointer, now);
        assert!(matches!(first, Some(DataDirIssue::Damaged { kept_as: Some(_) })), "got {first:?}");
        assert_eq!(set_aside_damaged_pointer(&pointer, now), None);
    }
}
