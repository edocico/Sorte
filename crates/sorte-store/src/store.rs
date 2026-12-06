//! High-level file store for lists, global settings and content-addressed assets.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sorte_core::{AssetRef, ListDoc, ListId};

use crate::{
    AppPaths, AppSettings, DataDirIssue, FailureKind, StoreError, parse_and_migrate_list, write_atomic,
    write_json_atomic,
};

/// Lightweight metadata describing one saved list found during directory scanning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSummary {
    /// List identifier.
    pub id: ListId,
    /// Display title.
    pub title: String,
    /// Active picker id (e.g. `"wheel"`).
    pub picker: String,
    /// Total entries (enabled and hidden).
    pub entry_count: usize,
    /// Enabled entries eligible to be drawn.
    pub visible_count: usize,
    /// Last modification timestamp stored in the list document.
    pub updated_at: DateTime<Utc>,
}

impl ListSummary {
    /// Extracts summary metadata from a full [`ListDoc`].
    pub fn from_doc(doc: &ListDoc) -> Self {
        Self {
            id: doc.id,
            title: doc.title.clone(),
            picker: doc.picker.clone(),
            entry_count: doc.entries.len(),
            visible_count: doc.visible_entries().count(),
            updated_at: doc.updated_at,
        }
    }
}

/// Canonical ordering for saved list summaries: newest `updated_at` first, then `ListId`.
pub(crate) fn newest_first(a: &ListSummary, b: &ListSummary) -> std::cmp::Ordering {
    b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id))
}

/// In-memory collection of [`ListSummary`] items ordered newest-first.
///
/// Built once from startup's directory scan and updated on edits/switches/deletes; list files
/// modified externally on disk appear only after restarting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListSummaries {
    items: Vec<ListSummary>,
}

impl ListSummaries {
    /// Builds an ordered collection, keeping only the newest summary for any duplicate [`ListId`].
    pub fn new(mut items: Vec<ListSummary>) -> Self {
        items.sort_by(newest_first);
        let mut deduped: Vec<ListSummary> = Vec::with_capacity(items.len());
        for item in items {
            if !deduped.iter().any(|existing| existing.id == item.id) {
                deduped.push(item);
            }
        }
        Self { items: deduped }
    }

    /// Returns all summaries ordered newest-first.
    pub fn as_slice(&self) -> &[ListSummary] {
        &self.items
    }

    /// Looks up the summary for `id`, if present.
    pub fn get(&self, id: ListId) -> Option<&ListSummary> {
        self.items.iter().find(|s| s.id == id)
    }

    /// Returns the newest summary, if any.
    pub fn first(&self) -> Option<&ListSummary> {
        self.items.first()
    }

    /// Inserts or replaces `summary` and places it in newest-first order.
    pub fn upsert(&mut self, summary: ListSummary) {
        if let Some(pos) = self.items.iter().position(|s| s.id == summary.id) {
            self.items.remove(pos);
        }
        let insert_at = self.items.partition_point(|s| newest_first(s, &summary) == std::cmp::Ordering::Less);
        self.items.insert(insert_at, summary);
    }

    /// Removes the summary for `id`, returning whether one existed.
    pub fn remove(&mut self, id: ListId) -> bool {
        let Some(pos) = self.items.iter().position(|s| s.id == id) else {
            return false;
        };
        self.items.remove(pos);
        true
    }

    /// Number of tracked lists.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` when no lists are tracked.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Result of scanning `lists/`: valid lists sorted by `updated_at` descending plus any corrupt files.
#[derive(Debug, Default)]
pub struct ListScan {
    /// Valid lists ordered newest-first.
    pub lists: Vec<ListSummary>,
    /// Files that could not be opened or parsed, paired with their error so UI can notify without failing startup.
    pub corrupt: Vec<(PathBuf, StoreError)>,
}

/// Persistence store managing `settings.json`, `lists/<uuid>.json` and `assets/<sha256>.<ext>`.
#[derive(Clone, Debug)]
pub struct Store {
    paths: AppPaths,
}

impl Store {
    /// Opens a store using `paths`, ensuring the root, `lists/` and `assets/` directories exist.
    pub fn open(paths: AppPaths) -> Result<Self, StoreError> {
        ensure_dir(paths.data_dir())?;
        ensure_dir(&paths.lists_dir())?;
        ensure_dir(&paths.assets_dir())?;
        Ok(Self { paths })
    }

    /// Opens the store at the OS default location (honoring `data-dir.json` when present).
    pub fn open_default() -> Result<Self, StoreError> {
        Self::open(AppPaths::resolve()?)
    }

    /// Opens the store resolved from `data-dir.json` or falls back to the OS default data folder.
    ///
    /// If `data-dir.json` is damaged or unreadable it is handled via
    /// [`AppPaths::from_config_or_default_data`]; if it points to an unusable custom folder, this
    /// opens the default folder for the session without altering `data-dir.json` and returns
    /// [`DataDirIssue::Unavailable`].
    pub fn open_or_default(now: DateTime<Utc>) -> Result<(Self, Option<DataDirIssue>), StoreError> {
        let project = crate::paths::project_dirs()?;
        Self::open_with_fallback(project.config_dir().to_path_buf(), project.data_dir().to_path_buf(), now)
    }

    /// Testable core of [`Store::open_or_default`] taking explicit OS directories.
    pub fn open_with_fallback(
        config_dir: PathBuf,
        default_data_dir: PathBuf,
        now: DateTime<Utc>,
    ) -> Result<(Self, Option<DataDirIssue>), StoreError> {
        let (paths, issue) = AppPaths::from_config_or_default_data(config_dir.clone(), default_data_dir.clone(), now);
        let target_dir = paths.data_dir().to_path_buf();
        let custom_target = target_dir != default_data_dir;
        match Self::open(paths) {
            Ok(store) => Ok((store, issue)),
            Err(err) if custom_target => {
                let kind = match err.failure_kind() {
                    FailureKind::Io(k) => k,
                    _ => std::io::ErrorKind::Other,
                };
                let default_store = Self::open(AppPaths::with_dirs(config_dir, default_data_dir))?;
                Ok((default_store, Some(DataDirIssue::Unavailable { path: target_dir, kind })))
            }
            Err(err) => Err(err),
        }
    }

    /// Paths managed by this store.
    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    /// Loads `settings.json`, returning [`AppSettings::default`] if the file does not yet exist.
    pub fn load_settings(&self) -> Result<AppSettings, StoreError> {
        let path = self.paths.settings_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(AppSettings::default()),
            Err(source) => return Err(StoreError::Io { path, source }),
        };
        let settings: AppSettings =
            serde_json::from_slice(&bytes).map_err(|source| StoreError::Json { path, source })?;
        Ok(settings.sanitized())
    }

    /// Validates and atomically persists `settings.json`.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StoreError> {
        let sanitized = settings.clone().sanitized();
        write_json_atomic(&self.paths.settings_path(), &sanitized)
    }

    /// Reads, migrates and validates a single list by its [`ListId`].
    pub fn load_list(&self, id: ListId) -> Result<ListDoc, StoreError> {
        let path = self.paths.list_path(id);
        let bytes = fs::read(&path).map_err(|source| StoreError::Io { path: path.clone(), source })?;
        let doc = parse_and_migrate_list(&bytes).map_err(|err| attach_path(err, &path))?;
        if doc.id != id {
            return Err(StoreError::ListIdMismatch { expected: id, found: doc.id });
        }
        Ok(doc)
    }

    /// Validates and atomically writes `doc` to `lists/<id>.json`.
    pub fn save_list(&self, doc: &ListDoc) -> Result<(), StoreError> {
        doc.validate()?;
        write_json_atomic(&self.paths.list_path(doc.id), doc)
    }

    /// Deletes a list file if present, returning `true` if a file was removed or `false` if already absent.
    pub fn delete_list(&self, id: ListId) -> Result<bool, StoreError> {
        let path = self.paths.list_path(id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    /// Scans `lists/` for all saved lists, skipping temporary staging files and isolating any corrupt JSON files.
    pub fn scan_lists(&self) -> Result<ListScan, StoreError> {
        let dir = self.paths.lists_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(ListScan::default()),
            Err(source) => return Err(StoreError::Io { path: dir, source }),
        };

        let mut scan = ListScan::default();
        for item in entries {
            let entry = item.map_err(|source| StoreError::Io { path: dir.clone(), source })?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with(".tmp-") || path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if path.is_dir() {
                continue;
            }
            match read_list_summary(&path) {
                Ok(summary) => scan.lists.push(summary),
                Err(err) => scan.corrupt.push((path, err)),
            }
        }

        scan.lists.sort_by(newest_first);
        Ok(scan)
    }

    /// Stores `bytes` in `assets/<sha256>.<ext>` deduplicated by content hash.
    pub fn put_asset(&self, bytes: &[u8], ext: &str) -> Result<AssetRef, StoreError> {
        let digest = Sha256::digest(bytes);
        let hex = format!("{digest:x}");
        let asset_ref = AssetRef::new(&hex, ext)?;
        let target = self.paths.asset_path(&asset_ref);
        if !target.exists() {
            write_atomic(&target, bytes)?;
        }
        Ok(asset_ref)
    }

    /// Reads the raw bytes of an asset from the store.
    pub fn read_asset(&self, asset: &AssetRef) -> Result<Vec<u8>, StoreError> {
        let path = self.paths.asset_path(asset);
        fs::read(&path).map_err(|source| StoreError::Io { path, source })
    }

    /// Returns `true` if the asset file already exists in `assets/`.
    pub fn has_asset(&self, asset: &AssetRef) -> bool {
        self.paths.asset_path(asset).is_file()
    }
}

fn read_list_summary(path: &Path) -> Result<ListSummary, StoreError> {
    let bytes = fs::read(path).map_err(|source| StoreError::Io { path: path.to_path_buf(), source })?;
    let doc = parse_and_migrate_list(&bytes).map_err(|err| attach_path(err, path))?;
    Ok(ListSummary::from_doc(&doc))
}

fn attach_path(err: StoreError, path: &Path) -> StoreError {
    match err {
        StoreError::Json { source, .. } => StoreError::Json { path: path.to_path_buf(), source },
        other => other,
    }
}

fn ensure_dir(path: &Path) -> Result<(), StoreError> {
    fs::create_dir_all(path).map_err(|source| StoreError::Io { path: path.to_path_buf(), source })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn summary(id_low: u128, secs: i64, title: &str) -> ListSummary {
        ListSummary {
            id: format!("00000000-0000-0000-0000-{id_low:012x}").parse().unwrap(),
            title: title.to_owned(),
            picker: "wheel".to_owned(),
            entry_count: 2,
            visible_count: 2,
            updated_at: Utc.timestamp_opt(secs, 0).unwrap(),
        }
    }

    #[test]
    fn summaries_stay_newest_first_through_upserts_and_removals() {
        let a = summary(10, 100, "A");
        let b = summary(20, 200, "B");
        let c = summary(30, 300, "C");
        let mut s = ListSummaries::new(vec![a.clone(), b.clone(), c.clone()]);
        assert_eq!(s.as_slice().iter().map(|x| x.id).collect::<Vec<_>>(), [c.id, b.id, a.id]);

        let a_new = ListSummary { updated_at: Utc.timestamp_opt(400, 0).unwrap(), ..a.clone() };
        s.upsert(a_new);
        assert_eq!(s.as_slice().iter().map(|x| x.id).collect::<Vec<_>>(), [a.id, c.id, b.id]);

        let d = summary(5, 200, "D"); // same timestamp as B, smaller ListId
        s.upsert(d.clone());
        assert_eq!(s.as_slice().iter().map(|x| x.id).collect::<Vec<_>>(), [a.id, c.id, d.id, b.id]);

        assert!(s.remove(c.id));
        assert_eq!(s.as_slice().iter().map(|x| x.id).collect::<Vec<_>>(), [a.id, d.id, b.id]);
        assert!(!s.remove(c.id));
        assert_eq!(s.get(d.id), Some(&d));
        assert_eq!(s.first().map(|x| x.id), Some(a.id));
        assert_eq!(s.len(), 3);
        assert!(!s.is_empty());
    }

    #[test]
    fn summaries_keep_the_newest_copy_of_a_repeated_id() {
        let old = summary(1, 100, "old");
        let newer = summary(1, 200, "new");
        let s = ListSummaries::new(vec![old.clone(), newer]);
        assert_eq!(s.len(), 1);
        assert_eq!(s.get(old.id).map(|x| x.title.as_str()), Some("new"));
    }
}
