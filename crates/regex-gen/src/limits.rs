//! PoE 2 250-character search budget tracking and top-level alternation splitter.

use core_types::{CharHealth, CharHealthLevel};

use crate::RegexError;
use crate::path_d::split_top_level_alternation;

/// Maximum Unicode character length accepted by the in-game Path of Exile 2 search bar.
pub const MAX_SEARCH_LENGTH: usize = 250;

/// Returns the Unicode character count matching PoE 2's in-game search input counter.
#[must_use]
pub fn get_char_count(regex: &str) -> usize {
    regex.chars().count()
}

/// Returns `true` if `regex` exceeds [`MAX_SEARCH_LENGTH`] (250) characters.
#[must_use]
pub fn is_overflow(regex: &str) -> bool {
    get_char_count(regex) > MAX_SEARCH_LENGTH
}

/// Computes health level (`Green <= 200`, `Yellow <= 240`, `Red > 240`) for `regex`.
#[must_use]
pub fn get_char_health(regex: &str) -> CharHealth {
    let count = get_char_count(regex);
    let percentage = (count as f32 / MAX_SEARCH_LENGTH as f32) * 100.0;
    let level = if count <= 200 {
        CharHealthLevel::Green
    } else if count <= 240 {
        CharHealthLevel::Yellow
    } else {
        CharHealthLevel::Red
    };
    CharHealth {
        count,
        max: MAX_SEARCH_LENGTH,
        level,
        percentage,
    }
}

/// Estimates compiled character length for `regexes` before full AST compilation.
#[must_use]
pub fn estimate_multi_mod_length(
    regexes: &[&str],
    has_range: bool,
    contexts: &[&str],
    excludes: &[&[&str]],
) -> usize {
    let mut total = 0usize;
    for (i, regex) in regexes.iter().enumerate() {
        let context = contexts.get(i).copied().unwrap_or("");
        let exc = excludes.get(i).copied().unwrap_or(&[]);

        let mut mod_len = get_char_count(regex) + 2;
        if !context.is_empty() {
            mod_len += get_char_count(context) + 3;
        }
        for &ex in exc {
            mod_len += get_char_count(ex) + 3;
        }
        if has_range {
            mod_len += 15;
        }
        total += mod_len;
    }

    total + regexes.len().saturating_sub(1)
}

/// Checks if appending one more modifier would exceed the 250-character budget.
#[must_use]
pub fn would_exceed_budget(
    current_length: usize,
    additional_mod_regex: &str,
    has_context: bool,
    context_length: usize,
    excludes_count: usize,
    total_exclude_len: usize,
) -> bool {
    let mut additional = get_char_count(additional_mod_regex) + 2;
    if has_context {
        additional += context_length + 3;
    }
    additional += total_exclude_len + excludes_count * 3;
    additional += 1;
    current_length + additional > MAX_SEARCH_LENGTH
}

/// Validates that a generated regex fits inside [`MAX_SEARCH_LENGTH`].
pub fn validate_length(pattern: &str) -> Result<(), RegexError> {
    let len = get_char_count(pattern);
    if len > MAX_SEARCH_LENGTH {
        return Err(RegexError::LimitExceeded {
            len,
            limit: MAX_SEARCH_LENGTH,
        });
    }
    Ok(())
}

/// Splits an over-limit compiled `"alt1|alt2|..."` regex into unquoted inner parts such that
/// wrapping each part in double quotes stays within `MAX_SEARCH_LENGTH` characters.
#[must_use]
pub fn split_over_limit_regex(compiled_regex: &str) -> Vec<String> {
    let inner = compiled_regex
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(compiled_regex);

    if get_char_count(compiled_regex) <= MAX_SEARCH_LENGTH {
        return vec![inner.to_owned()];
    }

    let alternatives = split_top_level_alternation(inner);
    if alternatives.len() <= 1 {
        return vec![inner.to_owned()];
    }

    group_alternatives_by_budget(&alternatives, MAX_SEARCH_LENGTH)
        .into_iter()
        .map(|g| g.join("|"))
        .collect()
}

fn group_alternatives_by_budget(alternatives: &[String], limit: usize) -> Vec<Vec<String>> {
    if alternatives.is_empty() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    let mut current_group: Vec<String> = Vec::new();
    let mut current_length = 2usize; // outer quotes

    for alt in alternatives {
        let alt_len = get_char_count(alt);
        let pipe = usize::from(!current_group.is_empty());
        let next_length = current_length + pipe + alt_len;

        if next_length <= limit {
            current_group.push(alt.clone());
            current_length = next_length;
        } else {
            if !current_group.is_empty() {
                groups.push(std::mem::take(&mut current_group));
            }
            current_group.push(alt.clone());
            current_length = 2 + alt_len;
        }
    }

    if !current_group.is_empty() {
        groups.push(current_group);
    }
    groups
}
