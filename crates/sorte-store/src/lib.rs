//! Persistence: one JSON file per list, atomic writes, migrations, assets stored by
//! hash and debounced background saving.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod atomic;
mod autosave;
mod migrate;
mod paths;
mod recovery;
mod settings;
mod store;

use std::path::PathBuf;

use sorte_core::{AssetRefError, ListId, ValidationError};

pub use atomic::{write_atomic, write_json_atomic};
pub use autosave::{AutosaveWorker, DEFAULT_DEBOUNCE};
pub use migrate::parse_and_migrate_list;
pub use paths::{AppPaths, DataDirIssue};
pub use settings::{AppSettings, Language, ThemeMode, WindowSize};
pub use store::{ListScan, ListSummary, Store};

/// Errors returned while reading, validating or persisting files in [`Store`].
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Operating system did not expose a standard project directory.
    #[error("could not determine standard application directories")]
    NoProjectDirs,

    /// Underlying filesystem error with the path involved.
    #[error("I/O error at {}: {source}", path.display())]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },

    /// JSON decoding error.
    #[error("invalid JSON at {}: {source}", if path.as_os_str().is_empty() { "<memory>".into() } else { path.display().to_string() })]
    Json {
        /// File path when reading from disk, or empty when parsing raw bytes.
        path: PathBuf,
        /// Underlying serde error.
        #[source]
        source: serde_json::Error,
    },

    /// JSON encoding error.
    #[error("failed to serialize JSON for {}: {source}", path.display())]
    Serialize {
        /// Target file path.
        path: PathBuf,
        /// Underlying serde error.
        #[source]
        source: serde_json::Error,
    },

    /// List JSON lacked a numeric `"schema"` field.
    #[error("list document is missing a numeric \"schema\" field")]
    MissingSchema,

    /// Document was written by a newer version of Sorte.
    #[error("list document uses newer schema version {found} (this version supports up to {supported})")]
    UnsupportedFutureSchema {
        /// Schema version found in the file.
        found: u32,
        /// Maximum supported schema version.
        supported: u32,
    },

    /// Document uses an unsupported older schema version with no migration path.
    #[error("list document uses unsupported legacy schema version {found} (expected {supported})")]
    UnsupportedLegacySchema {
        /// Schema version found in the file.
        found: u32,
        /// Expected schema version.
        supported: u32,
    },

    /// List document failed `sorte_core::ListDoc::validate`.
    #[error(transparent)]
    Validation(#[from] ValidationError),

    /// Loaded list file carried a different UUID than its filename/requested id.
    #[error("list file expected id {expected}, but document contained {found}")]
    ListIdMismatch {
        /// Requested list id.
        expected: ListId,
        /// Id stored inside the JSON document.
        found: ListId,
    },

    /// Invalid asset reference extension or hash.
    #[error(transparent)]
    AssetRef(#[from] AssetRefError),

    /// Background autosave worker has already stopped.
    #[error("autosave worker thread has stopped")]
    WorkerStopped,
}
