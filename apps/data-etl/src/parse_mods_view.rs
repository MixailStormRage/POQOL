//! Type B `new ModsView({...});` parser for `poe2db.tw` Belts, Rings, Amulets, and Relics.

use std::collections::HashMap;

use core_types::Locale;
use regex_gen::model::{AffixType, GameToken, ModOrigin};
use serde::Deserialize;

use crate::normalize::{
    TokenBuildParams, build_token, extract_segments_from_html, short_id_hash, strip_gender_markup,
};

#[derive(Debug, Deserialize)]
struct ModsViewPayload {
    #[serde(default)]
    normal: Vec<RawModsViewMod>,
    #[serde(default)]
    corrupted: Vec<RawModsViewMod>,
    #[serde(default)]
    desecrated: Vec<RawModsViewMod>,
    #[serde(default)]
    essence: Vec<RawModsViewMod>,
    #[serde(default)]
    perfect_essence: Vec<RawModsViewMod>,
    #[serde(default)]
    breach_tree: Vec<RawModsViewMod>,
    #[serde(default)]
    breach_minion: Vec<RawModsViewMod>,
    #[serde(default)]
    breach_caster: Vec<RawModsViewMod>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawModsViewMod {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Level")]
    level: serde_json::Value,
    #[serde(rename = "ModGenerationTypeID")]
    generation_id: String,
    #[serde(rename = "str")]
    description_html: String,
    #[serde(rename = "Code")]
    code: String,
    hover: String,
    mod_no: Vec<String>,
}

/// Sanitizes non-strict JavaScript object literals (`unquoted keys`, `'single quotes'`, trailing
/// commas) extracted from `new ModsView({...})` into valid JSON without `eval`.
#[must_use]
pub fn sanitize_js_object_literal(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;

    while i < chars.len() {
        let ch = chars[i];
        if escape {
            out.push(ch);
            escape = false;
            i += 1;
            continue;
        }
        if ch == '\\' && (in_double || in_single) {
            out.push(ch);
            escape = true;
            i += 1;
            continue;
        }

        if ch == '"' && !in_single {
            in_double = !in_double;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            out.push('"');
            i += 1;
            continue;
        }
        if in_double || in_single {
            if in_single && ch == '"' {
                out.push_str("\\\"");
            } else {
                out.push(ch);
            }
            i += 1;
            continue;
        }

        // Handle '{' or ',': drop trailing commas before '}' / ']', otherwise quote unquoted keys
        if matches!(ch, '{' | ',') {
            if ch == ',' {
                let mut look = i + 1;
                while look < chars.len() && chars[look].is_whitespace() {
                    look += 1;
                }
                if look < chars.len() && matches!(chars[look], '}' | ']') {
                    i += 1;
                    continue;
                }
            }
            out.push(ch);
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                out.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && (chars[i].is_ascii_alphabetic() || matches!(chars[i], '_' | '$'))
            {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '$'))
                {
                    i += 1;
                }
                let mut colon_look = i;
                while colon_look < chars.len() && chars[colon_look].is_whitespace() {
                    colon_look += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                if colon_look < chars.len() && chars[colon_look] == ':' {
                    out.push('"');
                    out.push_str(&ident);
                    out.push('"');
                } else {
                    out.push_str(&ident);
                }
            }
            continue;
        }

        out.push(ch);
        i += 1;
    }

    out
}

/// Extracts and parses `new ModsView({...});` from a `poe2db.tw` Type B HTML page.
#[must_use]
pub fn parse_type_b_page(html: &str, category: &str, locale: Locale) -> Vec<GameToken> {
    let Some(json_slice) = extract_mods_view_slice(html) else {
        return Vec::new();
    };

    let payload: ModsViewPayload = match serde_json::from_str(json_slice) {
        Ok(p) => p,
        Err(_) => {
            let sanitized = sanitize_js_object_literal(json_slice);
            match serde_json::from_str(&sanitized) {
                Ok(p) => p,
                Err(_) => return Vec::new(),
            }
        }
    };

    let mut out = Vec::new();
    let buckets: &[(&[RawModsViewMod], ModOrigin)] = &[
        (&payload.normal, ModOrigin::Normal),
        (&payload.corrupted, ModOrigin::Corrupted),
        (&payload.desecrated, ModOrigin::Desecrated),
        (&payload.essence, ModOrigin::Essence),
        (&payload.perfect_essence, ModOrigin::Essence),
        (&payload.breach_tree, ModOrigin::Breachborn),
        (&payload.breach_minion, ModOrigin::Breachborn),
        (&payload.breach_caster, ModOrigin::Breachborn),
    ];

    let mut seen_ids: HashMap<String, usize> = HashMap::new();
    for &(items, origin) in buckets {
        for raw in items {
            let affix = if raw.generation_id == "1" {
                AffixType::Prefix
            } else {
                AffixType::Suffix
            };
            let level = match &raw.level {
                serde_json::Value::Number(n) => n.as_u64().unwrap_or(1) as u32,
                serde_json::Value::String(s) => s.trim().parse::<u32>().unwrap_or(1),
                _ => 1,
            };

            let tags = extract_tags_from_mod_no(&raw.mod_no);
            let hover_code = extract_code_from_hover(&raw.hover);
            let clean_code = if !raw.code.is_empty() {
                Some(raw.code.as_str())
            } else {
                hover_code.as_deref()
            };

            let cleaned_html = strip_gender_markup(&raw.description_html);
            let segments = extract_segments_from_html(&cleaned_html);
            let seg_count = segments.len();

            for seg in segments {
                let base_id = match clean_code {
                    Some(c) => format!("{category}.mod_{c}"),
                    None => {
                        let name_part = if raw.name.is_empty() {
                            &seg.raw_text
                        } else {
                            &raw.name
                        };
                        format!("{category}.mod_{}", short_id_hash(name_part))
                    }
                };

                let mut id = if seg_count > 1 {
                    format!("{base_id}.{}", short_id_hash(&seg.raw_text))
                } else {
                    base_id
                };
                let count = seen_ids.entry(id.clone()).or_insert(0);
                if *count > 0 {
                    id = format!("{id}_{count}");
                }
                *count += 1;

                out.push(build_token(
                    TokenBuildParams {
                        id,
                        category,
                        origin,
                        affix,
                        level,
                        tags: tags.clone(),
                        locale,
                    },
                    seg,
                ));
            }
        }
    }

    out
}

pub(crate) fn extract_mods_view_slice(html: &str) -> Option<&str> {
    let marker_idx = html.find("new ModsView")?;
    let after = &html[marker_idx..];
    let brace_rel = after.find('{')?;
    let slice = &after[brace_rel..];

    let mut depth = 0usize;
    let mut in_str = false;
    let mut quote = '\0';
    let mut escape = false;

    for (byte_idx, ch) in slice.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' && in_str {
            escape = true;
            continue;
        }
        if in_str {
            if ch == quote {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                in_str = true;
                quote = ch;
            }
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&slice[..=byte_idx]);
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn extract_tags_from_mod_no(badges: &[String]) -> Vec<String> {
    let mut tags = Vec::new();
    for html in badges {
        if let Some((_, rest)) = html.split_once("data-tag=\"")
            && let Some((tag, _)) = rest.split_once('"')
            && !tags.iter().any(|t| t == tag)
        {
            tags.push(tag.to_owned());
        }
    }
    tags
}

fn extract_code_from_hover(hover: &str) -> Option<String> {
    let after = hover
        .split_once("Mods%2F")
        .or_else(|| hover.split_once("Mods/"))
        .map(|(_, r)| r)?;
    let code = after.split(['&', '\'', '"']).next()?.trim();
    (!code.is_empty()).then_some(code.to_owned())
}
