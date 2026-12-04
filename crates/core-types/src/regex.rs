use serde::{Deserialize, Serialize};

/// Filter mode for matching modifier patterns in the regex generator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegexMode {
    /// Must match (`"..."`).
    RequireAll,
    /// Match at least one (`...|...`).
    MatchAny,
    /// Exclude matching items (`!"..."`).
    Exclude,
}

/// Saved user preset in the built-in regex generator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegexPreset {
    pub name: String,
    pub category: String,
    pub pattern: String,
}
