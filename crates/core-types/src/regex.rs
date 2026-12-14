use serde::{Deserialize, Serialize};

use crate::Locale;

/// Filter mode for matching modifier patterns in the regex generator.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegexMode {
    /// Must match (`"..."`).
    #[default]
    RequireAll,
    /// Match at least one (`...|...`).
    MatchAny,
    /// Combined MUST + OPTIONAL + EXCLUDE mode (`"!BAD" "MUST" "OPT1|OPT2"`).
    Mixed,
    /// Exclude matching items (`!"..."`).
    Exclude,
}

/// Budget health level against the PoE 2 250-character search box limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CharHealthLevel {
    /// <= 200 characters.
    Green,
    /// 201..=240 characters.
    Yellow,
    /// > 240 characters (warning / overflow risk).
    Red,
}

/// Character budget measurement for a compiled PoE 2 search regex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CharHealth {
    pub count: usize,
    pub max: usize,
    pub level: CharHealthLevel,
    pub percentage: f32,
}

/// Saved user or built-in preset in the built-in regex generator.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegexPreset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub pattern: String,
    pub locale: Locale,
    pub mode: RegexMode,
    pub selected_ids: Vec<String>,
    pub optional_ids: Vec<String>,
    pub excluded_ids: Vec<String>,
    pub builtin: bool,
}
