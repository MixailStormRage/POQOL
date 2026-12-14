//! Data model types for the PoE 2 regex generator catalog (`tokens`, `optimizationTable`,
//! `AtlasJewelCategoryData`, and UI family pooling).

use std::collections::{BTreeMap, HashMap};

use core_types::Locale;
use serde::{Deserialize, Serialize};

/// Bilingual string (`ru` / `en`) serialized with camelCase keys in category JSON bundles.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedString {
    #[serde(default)]
    pub ru: String,
    #[serde(default)]
    pub en: String,
}

impl LocalizedString {
    /// Creates a [`LocalizedString`] from `(ru, en)` slices.
    #[must_use]
    pub fn new(ru: impl Into<String>, en: impl Into<String>) -> Self {
        Self {
            ru: ru.into(),
            en: en.into(),
        }
    }

    /// Returns the exact non-empty translation for `locale`, if populated.
    #[must_use]
    pub fn get_exact(&self, locale: Locale) -> Option<&str> {
        let s = match locale {
            Locale::Ru => self.ru.as_str(),
            Locale::En => self.en.as_str(),
        };
        (!s.is_empty()).then_some(s)
    }

    /// Returns the text for `locale`, falling back to the alternate locale when empty.
    #[must_use]
    pub fn get(&self, locale: Locale) -> &str {
        if let Some(exact) = self.get_exact(locale) {
            return exact;
        }
        match locale {
            Locale::Ru => self.en.as_str(),
            Locale::En => self.ru.as_str(),
        }
    }

    /// Updates the string for `locale`.
    pub fn set(&mut self, locale: Locale, value: String) {
        match locale {
            Locale::Ru => self.ru = value,
            Locale::En => self.en = value,
        }
    }
}

/// Bilingual list of patterns (`regexExclude`, etc.).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedList {
    #[serde(default)]
    pub ru: Vec<String>,
    #[serde(default)]
    pub en: Vec<String>,
}

impl LocalizedList {
    /// Returns the exclude list specifically associated with `locale` (no cross-locale mixing).
    #[must_use]
    pub fn get_exact(&self, locale: Locale) -> &[String] {
        match locale {
            Locale::Ru => &self.ru,
            Locale::En => &self.en,
        }
    }
}

/// Modifier slot category in PoE 2 regex data.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum AffixType {
    Prefix,
    #[default]
    Suffix,
    Implicit,
}

impl AffixType {
    /// Short badge label for compact UI rendering.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Prefix => "PRE",
            Self::Suffix => "SUF",
            Self::Implicit => "IMP",
        }
    }
}

/// Origin bucket of a modifier token.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModOrigin {
    #[default]
    Normal,
    Desecrated,
    Corrupted,
    Essence,
    Breachborn,
}

/// Search combination strategy inside the regex generator.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchLogic {
    /// All selected mods (`AND` across quoted groups).
    #[default]
    And,
    /// Any selected mod (`OR` inside one quoted group).
    Or,
    /// Combined `!BAD` + `"MUST"` + `"OPT1|OPT2"` query.
    Mixed,
}

/// Grammatical gender forms extracted from PoE2DB headers.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenderForms {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ns: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub np: Option<String>,
}

/// Single searchable modifier token produced by ETL (`data/regex/*.json`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameToken {
    pub id: String,
    pub category: String,
    #[serde(default)]
    pub origin: ModOrigin,
    #[serde(default)]
    pub raw_text: LocalizedString,
    #[serde(default)]
    pub raw_text_template: LocalizedString,
    #[serde(default)]
    pub regex: LocalizedString,
    #[serde(default)]
    pub family_key: LocalizedString,
    #[serde(default)]
    pub regex_prefix: LocalizedString,
    #[serde(default)]
    pub has_multi_placeholder: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_exclude: Option<LocalizedList>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_prefix_context: Option<LocalizedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jewel_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub functional_category: Option<String>,
    #[serde(default)]
    pub gender_forms: HashMap<String, GenderForms>,
    #[serde(default)]
    pub affix: AffixType,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub ranges: Vec<Vec<f64>>,
    #[serde(default)]
    pub values: Vec<f64>,
    #[serde(default)]
    pub has_yofication: bool,
    #[serde(default)]
    pub yofication_positions: Vec<usize>,
    #[serde(default)]
    pub level: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_stat_id: Option<String>,
    #[serde(default)]
    pub manual_override: bool,
}

impl GameToken {
    /// Returns the locale whose `regex`, `regexPrefixContext`, and `regexExclude` are paired
    /// consistently for compilation (prefers `preferred`, falls back to Russian).
    #[must_use]
    pub fn compile_locale(&self, preferred: Locale) -> Locale {
        if self.regex.get_exact(preferred).is_some() {
            preferred
        } else if self.regex.get_exact(Locale::Ru).is_some() {
            Locale::Ru
        } else {
            preferred
        }
    }

    /// Returns true if this token exposes numeric values/ranges suitable for `min`/`max` filtering.
    #[must_use]
    pub fn has_numeric_filter(&self, preferred: Locale) -> bool {
        let loc = self.compile_locale(preferred);
        (!self.ranges.is_empty() || !self.values.is_empty()) && self.regex.get_exact(loc).is_some()
    }
}

/// Shared optimization table entry collapsing multiple token IDs into a shorter regex.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationEntry {
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub regex: LocalizedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_prefix_context: Option<LocalizedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex_exclude: Option<LocalizedList>,
    #[serde(default)]
    pub weight: f64,
    #[serde(default)]
    pub count: usize,
}

/// Top-level JSON bundle schema for standard regex categories (`waystone`, `tablet`, etc.).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryData {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    #[serde(default)]
    pub tokens: Vec<GameToken>,
    #[serde(default)]
    pub optimization_table: HashMap<String, OptimizationEntry>,
}

/// Timeless Jewel atlas passive node token (`Undying Hate` / `Heroic Tragedy`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasNodeToken {
    pub id: String,
    #[serde(default)]
    pub jewel: String,
    #[serde(default)]
    pub name: LocalizedString,
    #[serde(default)]
    pub description: LocalizedString,
    #[serde(default)]
    pub icon_url: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub source_key: String,
}

/// Group of nodes belonging to a single Timeless Jewel variant.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasJewelGroup {
    pub id: String,
    #[serde(default)]
    pub name: LocalizedString,
    #[serde(default)]
    pub nodes: Vec<AtlasNodeToken>,
}

/// Top-level JSON schema for `timeless-jewel.json`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasJewelCategoryData {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    #[serde(default)]
    pub jewels: Vec<AtlasJewelGroup>,
}

/// Family-pooled group of modifier tiers sharing a normalized template and affix slot.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyGroup {
    pub key: String,
    pub family_key: String,
    pub affix: AffixType,
    pub member_ids: Vec<String>,
    pub has_numeric: bool,
    pub global_min: Option<f64>,
    pub global_max: Option<f64>,
    pub display_text: String,
    pub regex_preview: String,
}

/// Pools individual tier tokens into UI-friendly family groups sorted cleanly by affix and display text.
#[must_use]
pub fn group_tokens_into_families(tokens: &[GameToken], locale: Locale) -> Vec<FamilyGroup> {
    let mut grouped: BTreeMap<(AffixType, String), Vec<&GameToken>> = BTreeMap::new();

    for token in tokens {
        let fkey = token.family_key.get(locale);
        let key_str = if fkey.is_empty() {
            token.raw_text.get(locale).to_owned()
        } else {
            fkey.to_owned()
        };
        grouped
            .entry((token.affix, key_str))
            .or_default()
            .push(token);
    }

    let mut result = Vec::with_capacity(grouped.len());
    for ((affix, family_key), members) in grouped {
        let first = members[0];
        let mut global_min: Option<f64> = None;
        let mut global_max: Option<f64> = None;
        let mut has_numeric = false;

        for m in &members {
            if !m.ranges.is_empty() || !m.values.is_empty() {
                has_numeric = true;
            }
            if let Some(first_slot) = m.ranges.first() {
                for &v in first_slot {
                    global_min = Some(global_min.map_or(v, |cur| cur.min(v)));
                    global_max = Some(global_max.map_or(v, |cur| cur.max(v)));
                }
            } else if let Some(&v) = m.values.first() {
                global_min = Some(global_min.map_or(v, |cur| cur.min(v)));
                global_max = Some(global_max.map_or(v, |cur| cur.max(v)));
            }
        }

        let display_text = if members.len() == 1 {
            let raw = first.raw_text.get(locale);
            if raw.is_empty() {
                family_key.clone()
            } else {
                raw.to_owned()
            }
        } else if let (Some(lo), Some(hi)) = (global_min, global_max) {
            let range_str = if (lo - hi).abs() < 1e-6 {
                format_scalar(lo)
            } else {
                format!("({}–{})", format_scalar(lo), format_scalar(hi))
            };
            replace_first_placeholder(&family_key, &range_str)
        } else {
            family_key.clone()
        };

        let member_ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
        let regex_preview = first.regex.get(locale).to_owned();
        let key = format!("{:?}::{family_key}", affix);

        result.push(FamilyGroup {
            key,
            family_key,
            affix,
            member_ids,
            has_numeric,
            global_min,
            global_max,
            display_text,
            regex_preview,
        });
    }

    result
}

fn replace_first_placeholder(template: &str, replacement: &str) -> String {
    if let Some(pos) = template.find("##") {
        format!("{}{replacement}{}", &template[..pos], &template[pos + 2..])
    } else if let Some(pos) = template.find('#') {
        format!("{}{replacement}{}", &template[..pos], &template[pos + 1..])
    } else {
        template.to_owned()
    }
}

fn format_scalar(v: f64) -> String {
    if v.fract().abs() < 1e-6 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}
