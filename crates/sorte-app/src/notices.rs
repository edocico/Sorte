//! Structured non-fatal notices shown over the stage.
//!
//! Rust tracks only typed warning data and stable ids; Slint formats and localizes every message.

use std::mem;
use std::path::{Path, PathBuf};

use sorte_core::ListId;
use sorte_store::{DataDirIssue, FailureKind, IoOp, SettingsIssue, StartupReport};

/// Categorized I/O or file-format reason surfaced to Slint (`IoReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Other,
    PermissionDenied,
    ReadOnly,
    DiskFull,
    Missing,
    Damaged,
}

impl Reason {
    /// Maps an `std::io::ErrorKind` into a user-facing [`Reason`].
    pub fn from_io(kind: std::io::ErrorKind) -> Self {
        use std::io::ErrorKind;
        match kind {
            ErrorKind::PermissionDenied => Self::PermissionDenied,
            ErrorKind::ReadOnlyFilesystem => Self::ReadOnly,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::DiskFull,
            ErrorKind::NotFound | ErrorKind::NotADirectory => Self::Missing,
            _ => Self::Other,
        }
    }

    /// Maps a [`FailureKind`] into a user-facing [`Reason`].
    pub fn from_failure(kind: FailureKind) -> Self {
        match kind {
            FailureKind::Io(k) => Self::from_io(k),
            FailureKind::Damaged => Self::Damaged,
            FailureKind::Newer | FailureKind::Internal => Self::Other,
        }
    }
}

/// A non-fatal condition surfaced in the notice stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// One or more list files could not be opened or moved aside and were left untouched.
    ListsSkipped { count: usize },
    /// Damaged settings were reset to defaults (optionally kept as a backup file).
    SettingsReset { kept_as: Option<PathBuf> },
    /// Existing settings could not be read; defaults apply and saves stay disabled for this session.
    SettingsUnreadable { reason: Reason },
    /// `data-dir.json` could not be parsed or read, so the default data folder is in use.
    DataFolderReset { kept_as: Option<PathBuf>, reason: Reason },
    /// The custom folder named by `data-dir.json` could not be created; the default folder is used for the session.
    DataFolderUnavailable { folder: PathBuf, reason: Reason },
    /// One or more damaged list files were moved aside under `folder`.
    ListsSetAside { count: usize, folder: PathBuf },
    /// A list file or lists directory could not be opened.
    OpenFailed { path: PathBuf, reason: Reason },
    /// Background save of `settings.json` failed with an I/O error.
    SettingsSaveFailed { reason: Reason },
    /// Background save of a list failed with an I/O error.
    ListSaveFailed { list: ListId, title: String, reason: Reason },
    /// Deleting a list file failed.
    ListDeleteFailed { title: String, reason: Reason },
}

impl Warning {
    fn same_subject(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::OpenFailed { path: a, .. }, Self::OpenFailed { path: b, .. }) => a == b,
            (Self::ListSaveFailed { list: a, .. }, Self::ListSaveFailed { list: b, .. }) => a == b,
            (Self::ListDeleteFailed { title: a, .. }, Self::ListDeleteFailed { title: b, .. }) => a == b,
            _ => mem::discriminant(self) == mem::discriminant(other),
        }
    }
}

/// Converts a [`StartupReport`] into warnings in fixed display order.
pub fn startup_warnings(report: &StartupReport, lists_dir: &Path) -> Vec<Warning> {
    let mut out = Vec::new();
    match &report.data_dir_issue {
        Some(DataDirIssue::Damaged { kept_as }) => {
            out.push(Warning::DataFolderReset { kept_as: kept_as.clone(), reason: Reason::Damaged });
        }
        Some(DataDirIssue::Unreadable { kind }) => {
            out.push(Warning::DataFolderReset { kept_as: None, reason: Reason::from_io(*kind) });
        }
        Some(DataDirIssue::Unavailable { path, kind }) => {
            out.push(Warning::DataFolderUnavailable { folder: path.clone(), reason: Reason::from_io(*kind) });
        }
        None => {}
    }
    match &report.settings_issue {
        Some(SettingsIssue::Damaged { kept_as }) => {
            out.push(Warning::SettingsReset { kept_as: kept_as.clone() });
        }
        Some(SettingsIssue::Unreadable { kind }) => {
            out.push(Warning::SettingsUnreadable { reason: Reason::from_io(*kind) });
        }
        None => {}
    }
    if let Some(kind) = report.lists_unreadable {
        out.push(Warning::OpenFailed { path: lists_dir.to_path_buf(), reason: Reason::from_io(kind) });
    }
    if !report.lists_set_aside.is_empty() {
        out.push(Warning::ListsSetAside { count: report.lists_set_aside.len(), folder: lists_dir.to_path_buf() });
    }
    if !report.lists_left_in_place.is_empty() {
        out.push(Warning::ListsSkipped { count: report.lists_left_in_place.len() });
    }
    out
}

/// An active notice identified by a session-unique non-zero `id` (`0` is reserved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Stable identifier within the session (`>= 1`).
    pub id: u32,
    /// Structured warning payload.
    pub warning: Warning,
}

/// Active dismissible notices keyed by warning subject.
#[derive(Debug, Default)]
pub struct Notices {
    items: Vec<Notice>,
    next_id: u32,
}

impl Notices {
    /// Pushes `warning`, replacing any existing notice about the same subject in place and keeping its id.
    pub fn push(&mut self, warning: Warning) -> u32 {
        if let Some(existing) = self.items.iter_mut().find(|n| n.warning.same_subject(&warning)) {
            existing.warning = warning;
            return existing.id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Notice { id, warning });
        id
    }

    /// Removes the notice with `id`, returning whether one existed.
    pub fn dismiss(&mut self, id: u32) -> bool {
        let Some(pos) = self.items.iter().position(|n| n.id == id) else {
            return false;
        };
        self.items.remove(pos);
        true
    }

    /// Removes any active save-failure notice matching `op`, returning whether one was removed.
    pub fn resolve_save(&mut self, op: IoOp) -> bool {
        let before = self.items.len();
        self.items.retain(|n| match (&n.warning, op) {
            (Warning::SettingsSaveFailed { .. }, IoOp::SaveSettings) => false,
            (Warning::ListSaveFailed { list, .. }, IoOp::SaveList(id)) => *list != id,
            _ => true,
        });
        self.items.len() != before
    }

    /// Returns all active notices in display order.
    pub fn as_slice(&self) -> &[Notice] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushing_the_same_subject_replaces_and_dismiss_removes() {
        let mut notices = Notices::default();
        let id = notices.push(Warning::ListsSkipped { count: 1 });
        assert_eq!(id, 1);

        let replaced_id = notices.push(Warning::ListsSkipped { count: 3 });
        assert_eq!(replaced_id, id);
        assert_eq!(notices.as_slice(), &[Notice { id: 1, warning: Warning::ListsSkipped { count: 3 } }]);

        assert!(notices.dismiss(id));
        assert!(notices.as_slice().is_empty());
        assert!(!notices.dismiss(id));
    }

    #[test]
    fn startup_warnings_follow_a_fixed_order() {
        use std::io::ErrorKind;

        use sorte_core::ListId;
        use sorte_store::{AppSettings, StoreError};

        let corrupt_pointer = PathBuf::from("/cfg/data-dir.json.corrupt-x");
        let lists_dir = PathBuf::from("/data/lists");
        let report = StartupReport {
            settings: AppSettings::default(),
            settings_issue: Some(SettingsIssue::Unreadable { kind: ErrorKind::PermissionDenied }),
            data_dir_issue: Some(DataDirIssue::Damaged { kept_as: Some(corrupt_pointer.clone()) }),
            lists: Vec::new(),
            lists_unreadable: Some(ErrorKind::NotFound),
            lists_set_aside: vec![lists_dir.join("a.corrupt"), lists_dir.join("b.corrupt")],
            lists_left_in_place: vec![(
                lists_dir.join("future.json"),
                StoreError::UnsupportedFutureSchema { found: 99, supported: 1 },
            )],
        };
        assert_eq!(
            startup_warnings(&report, &lists_dir),
            [
                Warning::DataFolderReset { kept_as: Some(corrupt_pointer), reason: Reason::Damaged },
                Warning::SettingsUnreadable { reason: Reason::PermissionDenied },
                Warning::OpenFailed { path: lists_dir.clone(), reason: Reason::Missing },
                Warning::ListsSetAside { count: 2, folder: lists_dir.clone() },
                Warning::ListsSkipped { count: 1 },
            ]
        );

        let unavailable_dir = PathBuf::from("/mnt/usb/Sorte");
        let report_unavailable = StartupReport {
            data_dir_issue: Some(DataDirIssue::Unavailable {
                path: unavailable_dir.clone(),
                kind: ErrorKind::PermissionDenied,
            }),
            settings_issue: None,
            lists_unreadable: None,
            lists_set_aside: Vec::new(),
            lists_left_in_place: Vec::new(),
            ..report
        };
        assert_eq!(
            startup_warnings(&report_unavailable, &lists_dir),
            [Warning::DataFolderUnavailable { folder: unavailable_dir, reason: Reason::PermissionDenied }]
        );
        let _ = ListId::random();
    }
}
