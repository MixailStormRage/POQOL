//! Minimal unique substring computation and optimization table builder for ETL output.

use std::collections::{BTreeMap, HashMap};

use core_types::Locale;
use regex_gen::matcher::{has_unsupported_optional, match_quoted_group};
use regex_gen::model::{GameToken, OptimizationEntry};
use regex_gen::path_d::{has_path_d_group, path_d_transform};

const MIN_LEN_DEFAULT: usize = 5;

/// Computes minimal unique PoE 2-compatible regex substrings (`regex[locale]`) across `tokens`.
pub fn compute_regexes_for_tokens(tokens: &mut [GameToken], category: &str, locale: Locale) {
    let min_len = match category {
        "tablet" | "jewel-desecrated" => 10,
        "waystone" | "waystone-desecrated" | "jewel-corrupted" => 7,
        _ => MIN_LEN_DEFAULT,
    };

    let all_texts: Vec<(String, String)> = tokens
        .iter()
        .map(|t| {
            (
                t.family_key.get(locale).to_owned(),
                t.raw_text.get(locale).to_lowercase(),
            )
        })
        .collect();

    for token in tokens.iter_mut() {
        let tpl = token.raw_text_template.get(locale).to_owned();
        let fkey = token.family_key.get(locale).to_owned();
        if tpl.is_empty() {
            continue;
        }

        let candidate = find_minimal_unique_substring(&tpl, &fkey, &all_texts, min_len);
        let safe = if has_path_d_group(&candidate) {
            path_d_transform(&candidate)
        } else {
            candidate
        };
        token.regex.set(locale, safe);
    }
}

/// Builds deterministic same-family / shared-prefix optimization entries for `tokens`.
#[must_use]
pub fn compute_optimization_table(
    tokens: &[GameToken],
    locale: Locale,
) -> HashMap<String, OptimizationEntry> {
    let mut table = HashMap::new();
    let mut by_family: BTreeMap<String, Vec<&GameToken>> = BTreeMap::new();

    for tok in tokens {
        let fkey = tok.family_key.get(locale);
        if !fkey.is_empty() {
            by_family.entry(fkey.to_owned()).or_default().push(tok);
        }
    }

    for members in by_family.into_values() {
        if members.len() < 2 {
            continue;
        }
        let first_regex = members[0].regex.get(locale);
        if first_regex.is_empty() {
            continue;
        }

        let all_different_individual = members.iter().any(|m| m.regex.get(locale) != first_regex);
        if !all_different_individual {
            continue;
        }

        // Compute longest common suffix substring among all members' individual regexes.
        if let Some(shared) = common_meaningful_substring(
            &members
                .iter()
                .map(|m| m.regex.get(locale))
                .collect::<Vec<_>>(),
        ) {
            let mut ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
            ids.sort();
            let key = ids.join(":");
            let mut entry = OptimizationEntry {
                ids,
                weight: members.len() as f64 * 2.0,
                count: members.len(),
                ..Default::default()
            };
            entry.regex.set(locale, shared);
            table.insert(key, entry);
        }
    }

    table
}

pub(crate) fn find_minimal_unique_substring(
    template: &str,
    own_family: &str,
    all_texts: &[(String, String)],
    min_len: usize,
) -> String {
    let pure_suffix = extract_suffix(template, false);
    let extended_suffix = extract_suffix(template, true);

    let mut search_pool = Vec::new();
    if !pure_suffix.is_empty() {
        search_pool.push(pure_suffix);
    }
    if !extended_suffix.is_empty() && Some(&extended_suffix) != search_pool.first() {
        search_pool.push(extended_suffix);
    }
    if search_pool.is_empty() {
        search_pool.push(template.to_owned());
    }

    for source in &search_pool {
        let chars: Vec<char> = source.chars().collect();
        let target_min = min_len.min(chars.len());

        // Pass 1: prefer word-boundary tail suffixes (e.g. "maximum Life", "к силе")
        // without leading whitespace.
        for len in target_min..=chars.len() {
            let start = chars.len() - len;
            let on_word_boundary = start == 0 || chars[start - 1].is_whitespace();
            if !on_word_boundary || chars[start].is_whitespace() {
                continue;
            }
            let cand: String = chars[start..].iter().collect();
            if is_candidate_valid(&cand, own_family, all_texts) {
                return cand;
            }
        }

        // Pass 2: fallback to shortest non-whitespace-leading tail substring.
        for len in target_min..=chars.len() {
            let start = chars.len() - len;
            if chars[start].is_whitespace() {
                continue;
            }
            let cand: String = chars[start..].iter().collect();
            if is_candidate_valid(&cand, own_family, all_texts) {
                return cand;
            }
        }
    }

    search_pool.last().cloned().unwrap_or_default()
}

fn is_candidate_valid(cand: &str, own_family: &str, all_texts: &[(String, String)]) -> bool {
    let trimmed = cand.trim();
    if trimmed.chars().count() < 3
        || trimmed.contains('(')
        || trimmed.contains(')')
        || has_unsupported_optional(trimmed)
    {
        return false;
    }

    !all_texts.iter().any(|(other_family, other_raw)| {
        other_family != own_family && match_quoted_group(trimmed, other_raw)
    })
}

fn extract_suffix(template: &str, from_first_hash: bool) -> String {
    let rest = if from_first_hash {
        match template.find('#') {
            Some(pos) => template[pos..].trim_start_matches('#'),
            None => template,
        }
    } else if let Some(pos) = template.rfind("##") {
        &template[pos + 2..]
    } else if let Some(pos) = template.rfind('#') {
        &template[pos + 1..]
    } else {
        template
    };

    let start = rest
        .char_indices()
        .find(|&(_, c)| c.is_alphabetic())
        .map_or(rest.len(), |(i, _)| i);
    rest[start..].trim().to_owned()
}

fn common_meaningful_substring(strs: &[&str]) -> Option<String> {
    let first = *strs.first()?;
    let words: Vec<&str> = first.split_whitespace().collect();
    for len in (1..=words.len()).rev() {
        let candidate = words[words.len() - len..].join(" ");
        if candidate.chars().count() >= 6 && strs.iter().all(|s| s.contains(&candidate)) {
            return Some(candidate);
        }
    }
    None
}
