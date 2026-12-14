//! Shared HTML cleanup, range extraction, and text normalization helpers for ETL parsers.

use regex_gen::model::{AffixType, GameToken, LocalizedString, ModOrigin};

/// Extracted modifier segment with numeric range metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedSegment {
    pub raw_text: String,
    pub raw_text_template: String,
    pub ranges: Vec<Vec<f64>>,
    pub values: Vec<f64>,
}

/// Strips HTML tags and decodes HTML entities into trimmed plain text.
#[must_use]
pub fn strip_html_tags(fragment_html: &str) -> String {
    let mut plain = String::with_capacity(fragment_html.len());
    let mut in_tag = false;
    for ch in fragment_html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => plain.push(ch),
            _ => {}
        }
    }
    decode_html_entities(&plain).trim().to_owned()
}

/// Splits an HTML fragment on `<br>` tags and extracts plain text per segment.
#[must_use]
pub fn extract_segments_from_html(fragment_html: &str) -> Vec<ExtractedSegment> {
    let normalized_breaks = fragment_html
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<BR>", "\n")
        .replace("<br>", "\n");

    let decoded = strip_html_tags(&normalized_breaks);
    decoded
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(extract_numbers_and_template)
        .collect()
}

/// Converts a plain modifier line (e.g. `"Monsters deal (5—9)% extra Fire Damage"`) into
/// template + extracted numeric `ranges`/`values`.
#[must_use]
pub fn extract_numbers_and_template(raw_line: &str) -> ExtractedSegment {
    let chars: Vec<char> = raw_line.chars().collect();
    let mut template = String::with_capacity(raw_line.len());
    let mut ranges: Vec<Vec<f64>> = Vec::new();
    let mut values: Vec<f64> = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        // Parenthesized range: `(10—20)` or `(10-20)`
        if chars[i] == '('
            && let Some((end_idx, lo, hi)) = try_parse_paren_range(&chars, i)
        {
            template.push_str("##");
            ranges.push(vec![lo, hi]);
            i = end_idx + 1;
            continue;
        }

        // Plain standalone number
        if chars[i].is_ascii_digit()
            && !is_alpha_attached(&chars, i)
            && let Some((end_idx, val)) = try_parse_number(&chars, i)
        {
            template.push('#');
            values.push(val);
            i = end_idx;
            continue;
        }

        template.push(chars[i]);
        i += 1;
    }

    ExtractedSegment {
        raw_text: raw_line.to_owned(),
        raw_text_template: template,
        ranges,
        values,
    }
}

fn try_parse_paren_range(chars: &[char], open_idx: usize) -> Option<(usize, f64, f64)> {
    let mut j = open_idx + 1;
    let mut close_idx = None;
    while j < chars.len() {
        if chars[j] == ')' {
            close_idx = Some(j);
            break;
        }
        if j - open_idx > 24 {
            return None;
        }
        j += 1;
    }
    let close = close_idx?;
    let inner: String = chars[open_idx + 1..close].iter().collect();
    let sep = if inner.contains('—') {
        '—'
    } else if inner.contains('–') {
        '–'
    } else if inner.contains('-') {
        '-'
    } else {
        return None;
    };

    let (left, right) = inner.split_once(sep)?;
    let lo = left.trim().replace(',', ".").parse::<f64>().ok()?;
    let hi = right.trim().replace(',', ".").parse::<f64>().ok()?;
    Some((close, lo, hi))
}

fn try_parse_number(chars: &[char], start: usize) -> Option<(usize, f64)> {
    let mut i = start;
    let mut seen_dot = false;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            i += 1;
        } else if (chars[i] == '.' || chars[i] == ',')
            && !seen_dot
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
        {
            seen_dot = true;
            i += 1;
        } else {
            break;
        }
    }
    let s: String = chars[start..i].iter().collect();
    let val = s.replace(',', ".").parse::<f64>().ok()?;
    Some((i, val))
}

fn is_alpha_attached(chars: &[char], idx: usize) -> bool {
    idx > 0 && chars[idx - 1].is_alphabetic()
}

/// Replaces `#` and `##` consistently to build a normalized family grouping key.
#[must_use]
pub fn normalize_family_key(template: &str) -> String {
    let mut normalized = template.replace("##", "#");
    while normalized.contains("  ") {
        normalized = normalized.replace("  ", " ");
    }
    normalized.trim().to_owned()
}

/// Collects Unicode char indices where Cyrillic `е`/`ё` appears in `text`.
#[must_use]
pub fn detect_yofication_positions(text: &str) -> (bool, Vec<usize>) {
    let positions: Vec<usize> = text
        .chars()
        .enumerate()
        .filter_map(|(idx, c)| matches!(c, 'е' | 'ё' | 'Е' | 'Ё').then_some(idx))
        .collect();
    (!positions.is_empty(), positions)
}

/// Strips `[a|b]` or PoE gender markers such as `[ms|...]` into a clean display string.
#[must_use]
pub fn strip_gender_markup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '['
            && let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
            if inner.contains('|') {
                if let Some(first) = inner.split('|').next() {
                    let clean = first.split(':').next_back().unwrap_or(first);
                    out.push_str(clean);
                }
                i += rel_end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Stable FNV-1a short hash for deterministic offline IDs when `modCode` is missing.
#[must_use]
pub fn short_id_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", hash & 0xffff_ffff)
}

/// Metadata required by [`build_token`] to construct a localized [`GameToken`].
#[derive(Debug)]
pub struct TokenBuildParams<'a> {
    pub id: String,
    pub category: &'a str,
    pub origin: ModOrigin,
    pub affix: AffixType,
    pub level: u32,
    pub tags: Vec<String>,
    pub locale: core_types::Locale,
}

/// Constructs a bilingual-ready [`GameToken`] from parsed segment metadata.
#[must_use]
pub fn build_token(params: TokenBuildParams<'_>, segment: ExtractedSegment) -> GameToken {
    let fkey = normalize_family_key(&segment.raw_text_template);
    let (has_yo, yo_pos) = if params.locale == core_types::Locale::Ru {
        detect_yofication_positions(&segment.raw_text)
    } else {
        (false, Vec::new())
    };

    let mut raw_text = LocalizedString::default();
    let mut raw_text_template = LocalizedString::default();
    let mut family_key = LocalizedString::default();
    raw_text.set(params.locale, segment.raw_text);
    raw_text_template.set(params.locale, segment.raw_text_template);
    family_key.set(params.locale, fkey);

    GameToken {
        id: params.id,
        category: params.category.to_owned(),
        origin: params.origin,
        raw_text,
        raw_text_template,
        family_key,
        has_multi_placeholder: (segment.ranges.len() + segment.values.len()) > 1,
        affix: params.affix,
        tags: params.tags,
        ranges: segment.ranges,
        values: segment.values,
        has_yofication: has_yo,
        yofication_positions: yo_pos,
        level: params.level,
        ..Default::default()
    }
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}
