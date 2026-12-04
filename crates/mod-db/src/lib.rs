//! Local modifier pool database (prefixes, suffixes, tiers, item level requirements, weights).

use thiserror::Error;

/// Errors returned while loading or querying the modifier database.
#[derive(Debug, Error)]
pub enum ModDbError {
    #[error("failed to read modifier database: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse modifier database JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// In-memory handle to the prebuilt PoE 2 modifier database.
#[derive(Debug, Default)]
pub struct ModDatabase;

impl ModDatabase {
    /// Creates an empty modifier database placeholder.
    #[must_use]
    pub const fn empty() -> Self {
        Self
    }
}
