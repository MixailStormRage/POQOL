//! Binary schema and compact `zstd`-compressed `postcard` codec for the offline PoE 2 modifier database.

use std::io::{Read, Write};

use core_types::Locale;
use serde::{Deserialize, Serialize};

use crate::ModDbError;

/// Magic header identifying PoQoL compressed modifier database files.
pub const MAGIC: &[u8; 4] = b"PQMD";

/// Binary schema format version.
pub const FORMAT_VERSION: u16 = 1;

/// Affix slot classification for a modifier record.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum ModAffix {
    #[default]
    Prefix,
    Suffix,
    CorruptedImplicit,
}

impl ModAffix {
    /// Short badge label for compact UI rendering.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Prefix => "PRE",
            Self::Suffix => "SUF",
            Self::CorruptedImplicit => "CORR",
        }
    }
}

/// Acquisition / crafting source of a modifier in PoE 2.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum ModSource {
    #[default]
    Base,
    Desecrated,
    Essence,
    Corrupted,
    Breach,
}

impl ModSource {
    /// Human-readable source label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Base => "Base",
            Self::Desecrated => "Desecrated",
            Self::Essence => "Essence",
            Self::Corrupted => "Corrupted",
            Self::Breach => "Breach",
        }
    }

    /// Compact uppercase source badge for Slint rows.
    #[must_use]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Base => "BASE",
            Self::Desecrated => "DESC",
            Self::Essence => "ESS",
            Self::Corrupted => "CORR",
            Self::Breach => "BRCH",
        }
    }

    /// Numeric identifier matching UI source pills / color styling.
    #[must_use]
    pub const fn ui_kind(self) -> i32 {
        match self {
            Self::Base => 0,
            Self::Desecrated => 1,
            Self::Essence => 2,
            Self::Corrupted => 3,
            Self::Breach => 4,
        }
    }
}

/// Bilingual deduplicated modifier definition stored once in [`ModDatabaseData::mods`].
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModRecord {
    pub id: String,
    pub affix: ModAffix,
    pub source: ModSource,
    pub mod_group: String,
    pub name_en: String,
    pub name_ru: String,
    pub text_en: String,
    pub text_ru: String,
    pub template_en: String,
    pub template_ru: String,
    pub regex_en: String,
    pub regex_ru: String,
    pub ilvl: u16,
    pub tags: Vec<String>,
    pub ranges: Vec<[f64; 2]>,
}

impl ModRecord {
    /// Returns localized modifier name, falling back to the alternate locale if empty.
    #[must_use]
    pub fn name(&self, locale: Locale) -> &str {
        pick_localized(&self.name_en, &self.name_ru, locale)
    }

    /// Returns localized modifier description text, falling back to the alternate locale if empty.
    #[must_use]
    pub fn text(&self, locale: Locale) -> &str {
        pick_localized(&self.text_en, &self.text_ru, locale)
    }

    /// Returns localized placeholder template (`#` / `##`), falling back to alternate locale.
    #[must_use]
    pub fn template(&self, locale: Locale) -> &str {
        pick_localized(&self.template_en, &self.template_ru, locale)
    }

    /// Returns localized PoE 2 search regex fragment, falling back to alternate locale.
    #[must_use]
    pub fn regex(&self, locale: Locale) -> &str {
        pick_localized(&self.regex_en, &self.regex_ru, locale)
    }
}

/// Reference tying a pooled item class to one [`ModRecord`] with pool-specific weight and tier.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolModRef {
    pub mod_idx: u32,
    pub weight: u32,
    /// `1` = highest/best tier (`T1`) within the same `(mod_group, affix, source)` in this pool.
    pub tier: u16,
}

/// Complete modifier pool for one `poe2db.tw` item class / base group slug (e.g. `"Bows"`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemModPool {
    pub slug: String,
    pub label_en: String,
    pub label_ru: String,
    pub category_slug: String,
    pub entries: Vec<PoolModRef>,
}

impl ItemModPool {
    /// Returns localized pool display label, falling back to alternate locale when empty.
    #[must_use]
    pub fn label(&self, locale: Locale) -> &str {
        pick_localized(&self.label_en, &self.label_ru, locale)
    }
}

/// Top-level prebuilt offline modifier database serialized into `data.bin.zst`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModDatabaseData {
    pub version: u32,
    pub generated_at: String,
    pub mods: Vec<ModRecord>,
    pub pools: Vec<ItemModPool>,
}

fn pick_localized<'a>(en: &'a str, ru: &'a str, locale: Locale) -> &'a str {
    match locale {
        Locale::En => {
            if !en.is_empty() {
                en
            } else {
                ru
            }
        }
        Locale::Ru => {
            if !ru.is_empty() {
                ru
            } else {
                en
            }
        }
    }
}

/// Encodes `data` into `[MAGIC (4B)][VERSION LE (2B)][zstd(postcard(data))]`.
pub fn encode_zstd(data: &ModDatabaseData, level: i32) -> Result<Vec<u8>, ModDbError> {
    let encoded = postcard::to_stdvec(data)?;
    let mut out = Vec::with_capacity(6 + encoded.len() / 3);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());

    let mut encoder = zstd::Encoder::new(Vec::new(), level).map_err(ModDbError::Zstd)?;
    encoder.write_all(&encoded).map_err(ModDbError::Zstd)?;
    let compressed = encoder.finish().map_err(ModDbError::Zstd)?;
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Validates header magic/version and decodes a `data.bin.zst` byte slice.
pub fn decode_zstd(bytes: &[u8]) -> Result<ModDatabaseData, ModDbError> {
    if bytes.len() < 6 || &bytes[..4] != MAGIC {
        return Err(ModDbError::InvalidMagic);
    }

    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != FORMAT_VERSION {
        return Err(ModDbError::UnsupportedVersion(version));
    }

    let mut decoder = zstd::Decoder::new(&bytes[6..]).map_err(ModDbError::Zstd)?;
    let mut raw = Vec::new();
    decoder.read_to_end(&mut raw).map_err(ModDbError::Zstd)?;
    Ok(postcard::from_bytes(&raw)?)
}
