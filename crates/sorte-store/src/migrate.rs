//! Schema inspection and forward migration of persisted `ListDoc` documents.

use std::path::PathBuf;

use serde_json::Value;
use sorte_core::{ListDoc, SCHEMA_VERSION};

use crate::StoreError;

/// Parses raw JSON bytes into a validated [`ListDoc`], migrating older schema versions step by
/// step and rejecting unsupported legacy or future versions.
pub fn parse_and_migrate_list(bytes: &[u8]) -> Result<ListDoc, StoreError> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|source| StoreError::Json { path: PathBuf::new(), source })?;

    let raw_schema =
        value.as_object().and_then(|obj| obj.get("schema")).and_then(Value::as_u64).ok_or(StoreError::MissingSchema)?;

    let version = u32::try_from(raw_schema)
        .map_err(|_| StoreError::UnsupportedFutureSchema { found: u32::MAX, supported: SCHEMA_VERSION })?;

    if version > SCHEMA_VERSION {
        return Err(StoreError::UnsupportedFutureSchema { found: version, supported: SCHEMA_VERSION });
    }
    // Schema starts at version 1; step-by-step `1 -> 2` migrations hook in here when SCHEMA_VERSION grows.
    if version < SCHEMA_VERSION {
        return Err(StoreError::UnsupportedLegacySchema { found: version, supported: SCHEMA_VERSION });
    }

    let doc: ListDoc =
        serde_json::from_value(value).map_err(|source| StoreError::Json { path: PathBuf::new(), source })?;
    doc.validate()?;
    Ok(doc)
}
