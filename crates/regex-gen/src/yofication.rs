//! Cyrillic `[её]` yofication helper respecting the 250-character search budget.

use core_types::Locale;

use crate::limits::{MAX_SEARCH_LENGTH, get_char_count};
use crate::model::GameToken;

/// Replaces Cyrillic `е`/`ё` at the specified **character indices** in `text` with `[её]`
/// only as long as `can_afford(extra_chars)` permits. Each replacement costs 3 characters.
#[must_use]
pub fn apply_yofication<F>(text: &str, positions: &[usize], mut can_afford: F) -> String
where
    F: FnMut(usize) -> bool,
{
    let mut sorted = positions.to_vec();
    sorted.sort_unstable();
    sorted.dedup();

    let mut chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;

    for pos in sorted {
        let adjusted = pos + offset;
        if adjusted < chars.len()
            && matches!(chars[adjusted], 'е' | 'ё' | 'Е' | 'Ё')
            && can_afford(3)
        {
            chars.splice(adjusted..=adjusted, ['[', 'е', 'ё', ']']);
            offset += 3;
        }
    }

    chars.into_iter().collect()
}

/// Applies runtime `[её]` yofication to a compiled `regex` string for `tokens` without exceeding
/// the 250-character PoE 2 limit.
#[must_use]
pub fn apply_runtime_yofication(regex: &str, tokens: &[GameToken], locale: Locale) -> String {
    if regex.is_empty() || locale != Locale::Ru {
        return regex.to_owned();
    }

    let regex_chars: Vec<char> = regex.chars().collect();
    let mut all_positions: Vec<usize> = Vec::new();

    for token in tokens {
        if !token.has_yofication || token.yofication_positions.is_empty() {
            continue;
        }
        let token_regex = token.regex.get(locale);
        if token_regex.is_empty() {
            continue;
        }

        let token_chars: Vec<char> = token_regex.chars().collect();
        let mut candidates: Vec<&[char]> = vec![&token_chars];
        if token_chars.len() > 5 {
            let max_suffix = (token_chars.len() - 1).min(8);
            for len in (4..=max_suffix).rev() {
                candidates.push(&token_chars[token_chars.len() - len..]);
            }
        }

        for candidate in candidates {
            if candidate.len() > regex_chars.len() {
                continue;
            }
            let offset_in_token = token_chars.len() - candidate.len();
            for start in 0..=regex_chars.len() - candidate.len() {
                if &regex_chars[start..start + candidate.len()] == candidate {
                    for &pos in &token.yofication_positions {
                        if let Some(adj) = pos.checked_sub(offset_in_token)
                            && adj < candidate.len()
                        {
                            let mapped = start + adj;
                            if matches!(regex_chars[mapped], 'е' | 'ё' | 'Е' | 'Ё')
                                && !all_positions.contains(&mapped)
                            {
                                all_positions.push(mapped);
                            }
                        }
                    }
                }
            }
        }
    }

    if all_positions.is_empty() {
        return regex.to_owned();
    }

    let mut current_len = get_char_count(regex);
    apply_yofication(regex, &all_positions, |extra| {
        if current_len + extra <= MAX_SEARCH_LENGTH {
            current_len += extra;
            true
        } else {
            false
        }
    })
}
