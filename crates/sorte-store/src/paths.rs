//! OS standard application directories and optional `data-dir.json` override in `config_dir`.

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sorte_core::{AssetRef, ListId};

use crate::{StoreError, write_json_atomic};

const OVERRIDE_FILE_NAME: &str = "data-dir.json";

#[derive(Debug, Serialize, Deserialize)]
struct DataDirOverride {
    data_dir: PathBuf,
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
        let project = ProjectDirs::from("io.github.edocico", "", "Sorte").ok_or(StoreError::NoProjectDirs)?;
        Self::from_config_and_default_data(project.config_dir().to_path_buf(), project.data_dir().to_path_buf())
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
