//! Atlas Passive Tree search regex builder for Timeless Jewels (`Undying Hate` &
//! `Heroic Tragedy`), supporting multi-word OR inside quotes and greedy 250-char splitting.

use std::collections::HashSet;

use crate::limits::{MAX_SEARCH_LENGTH, get_char_count};

/// Result of compiling Atlas Passive Tree node names into a PoE 2 search regex.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AtlasRegexResult {
    pub regex: String,
    pub is_overflow: bool,
    pub regex_parts: Vec<String>,
}

/// Compiles selected Timeless Jewel node names into `"Name One|Name Two"` (split into
/// <= 250-character quoted chunks on overflow).
#[must_use]
pub fn build_atlas_regex(names: &[&str]) -> AtlasRegexResult {
    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for &raw in names {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed) {
            cleaned.push(trimmed);
        }
    }

    if cleaned.is_empty() {
        return AtlasRegexResult::default();
    }

    cleaned.sort_unstable();
    let full = format!("\"{}\"", cleaned.join("|"));

    if get_char_count(&full) <= MAX_SEARCH_LENGTH {
        return AtlasRegexResult {
            regex: full,
            is_overflow: false,
            regex_parts: Vec::new(),
        };
    }

    let mut parts = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut current_len = 2usize;

    for name in cleaned {
        let name_len = get_char_count(name);
        let pipe = usize::from(!current.is_empty());
        let next_len = current_len + pipe + name_len;
        if next_len <= MAX_SEARCH_LENGTH {
            current.push(name);
            current_len = next_len;
        } else {
            if !current.is_empty() {
                parts.push(format!("\"{}\"", current.join("|")));
            }
            current = vec![name];
            current_len = 2 + name_len;
        }
    }
    if !current.is_empty() {
        parts.push(format!("\"{}\"", current.join("|")));
    }

    AtlasRegexResult {
        regex: full,
        is_overflow: true,
        regex_parts: parts,
    }
}
