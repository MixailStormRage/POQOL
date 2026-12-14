//! Local modifier pool database (`data.bin.zst`) for PoE 2 crafting and mod inspection.

pub mod pool_resolver;
pub mod query;
pub mod schema;

use std::fs;
use std::path::Path;

use core_types::{Item, Locale};
use thiserror::Error;

pub use pool_resolver::{poe2db_url, regex_category_for_pool, resolve_pool_slug};
pub use query::{
    AffixSlots, ModFamilyView, ModFilter, PoolQueryResult, TierView, normalize_template_for_match,
};
pub use schema::{
    FORMAT_VERSION, ItemModPool, MAGIC, ModAffix, ModDatabaseData, ModRecord, ModSource,
    PoolModRef, decode_zstd, encode_zstd,
};

/// Errors returned while encoding, loading, or decoding the modifier database.
#[derive(Debug, Error)]
pub enum ModDbError {
    #[error("failed to read or write modifier database: {0}")]
    Io(#[from] std::io::Error),
    #[error("zstd compression/decompression failed: {0}")]
    Zstd(std::io::Error),
    #[error("postcard binary codec failed: {0}")]
    Codec(#[from] postcard::Error),
    #[error("invalid modifier database header magic")]
    InvalidMagic,
    #[error("unsupported modifier database schema version {0}")]
    UnsupportedVersion(u16),
}

/// In-memory handle to the prebuilt offline PoE 2 modifier pool database.
#[derive(Debug, Default, Clone)]
pub struct ModDatabase {
    data: ModDatabaseData,
}

impl ModDatabase {
    /// Creates an empty modifier database placeholder.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Constructs a [`ModDatabase`] directly from decoded [`ModDatabaseData`].
    #[must_use]
    pub fn from_data(data: ModDatabaseData) -> Self {
        Self { data }
    }

    /// Loads and decodes a `data.bin.zst` payload from memory.
    pub fn load_from_bytes(bytes: &[u8]) -> Result<Self, ModDbError> {
        let data = decode_zstd(bytes)?;
        Ok(Self { data })
    }

    /// Loads and decodes a `data.bin.zst` file from disk.
    pub fn load_from_file(path: &Path) -> Result<Self, ModDbError> {
        let bytes = fs::read(path)?;
        Self::load_from_bytes(&bytes)
    }

    /// Loads the offline PoE 2 modifier pool database bundled directly into the binary.
    #[must_use]
    pub fn load_embedded() -> Self {
        const EMBEDDED_BYTES: &[u8] = include_bytes!("../../../data/mods/data.bin.zst");
        Self::load_from_bytes(EMBEDDED_BYTES)
            .expect("embedded data/mods/data.bin.zst must decode cleanly")
    }

    /// Loads `override_path` if present and non-empty, otherwise falls back to [`Self::load_embedded`].
    #[must_use]
    pub fn load_with_override(override_path: Option<&Path>) -> Self {
        if let Some(path) = override_path
            && path.is_file()
            && let Ok(disk) = Self::load_from_file(path)
            && !disk.pools().is_empty()
        {
            return disk;
        }
        Self::load_embedded()
    }

    /// Total number of deduplicated [`ModRecord`] definitions in the database.
    #[must_use]
    pub fn mod_count(&self) -> usize {
        self.data.mods.len()
    }

    /// All available item class modifier pools.
    #[must_use]
    pub fn pools(&self) -> &[ItemModPool] {
        &self.data.pools
    }

    /// Looks up a pool by exact `poe2db.tw` slug (case-insensitive fallback).
    #[must_use]
    pub fn find_pool(&self, slug: &str) -> Option<&ItemModPool> {
        self.data
            .pools
            .iter()
            .find(|p| p.slug.eq_ignore_ascii_case(slug))
    }

    /// Returns the underlying immutable schema data.
    #[must_use]
    pub fn data(&self) -> &ModDatabaseData {
        &self.data
    }

    /// Queries the modifier pool resolved automatically for `item` (or `None` if unsupported category).
    #[must_use]
    pub fn query_for_item(
        &self,
        item: &Item,
        filter: &ModFilter,
        locale: Locale,
    ) -> Option<PoolQueryResult> {
        let slug = resolve_pool_slug(item)?;
        let pool = self.find_pool(slug).or_else(|| {
            if item.category == core_types::ItemCategory::Shield {
                self.find_pool("Tower_Shields")
            } else {
                None
            }
        })?;
        Some(query::query_pool_inner(
            &self.data,
            pool,
            Some(item),
            filter,
            locale,
        ))
    }

    /// Queries a specific `pool_slug`, optionally matching against `item` if its pool aligns.
    #[must_use]
    pub fn query_pool(
        &self,
        pool_slug: &str,
        item: Option<&Item>,
        filter: &ModFilter,
        locale: Locale,
    ) -> Option<PoolQueryResult> {
        let pool = self.find_pool(pool_slug)?;
        let matching_item = item
            .filter(|it| resolve_pool_slug(it).is_some_and(|s| s.eq_ignore_ascii_case(pool_slug)));
        Some(query::query_pool_inner(
            &self.data,
            pool,
            matching_item,
            filter,
            locale,
        ))
    }
}

#[cfg(test)]
mod tests {
    use core_types::{
        ArmourStats, ItemCategory, ItemFlags, ItemRarity, ModGeneration, ModKind, ModScope,
        StatValue,
    };

    use super::*;

    fn sample_item(category: ItemCategory, base: &str) -> Item {
        Item {
            locale: Locale::En,
            rarity: ItemRarity::Rare,
            category,
            item_class: category.label().to_owned(),
            name: Some("Test Item".to_owned()),
            base_type: base.to_owned(),
            item_level: Some(80),
            quality: None,
            quality_type: None,
            gem_level: None,
            area_level: None,
            uses_remaining: None,
            number_of_trials: None,
            charm_slots: None,
            requirements: None,
            sockets: None,
            stack_size: None,
            weapon: None,
            armour: None,
            waystone: None,
            flags: ItemFlags::default(),
            corrupted: false,
            price_note: None,
            has_advanced_mod_desc: true,
            mods: Vec::new(),
            raw_text: String::new(),
        }
    }

    fn make_stat(
        generation: ModGeneration,
        name: &str,
        tier: u32,
        tpl: &str,
    ) -> core_types::StatMod {
        core_types::StatMod {
            raw_text: tpl.replace('#', "50"),
            template: tpl.to_owned(),
            kind: ModKind::Explicit,
            generation: Some(generation),
            affix_name: Some(name.to_owned()),
            tier: Some(tier),
            rank: None,
            tags: Vec::new(),
            scope: ModScope::Local,
            unscalable: false,
            forgemarked: false,
            values: vec![StatValue::plain(50.0)],
        }
    }

    #[test]
    fn zstd_postcard_roundtrip_and_invalid_magic_rejected() {
        let data = ModDatabaseData {
            version: 1,
            generated_at: "2026-12-14".to_owned(),
            mods: vec![ModRecord {
                id: "m1".to_owned(),
                affix: ModAffix::Prefix,
                source: ModSource::Base,
                mod_group: "IncreasedLife".to_owned(),
                name_en: "Vigorous".to_owned(),
                name_ru: "Живучий".to_owned(),
                text_en: "+(80-99) to maximum Life".to_owned(),
                text_ru: "+(80-99) к максимуму здоровья".to_owned(),
                template_en: "+## to maximum Life".to_owned(),
                template_ru: "+## к максимуму здоровья".to_owned(),
                regex_en: "maximum Life".to_owned(),
                regex_ru: "максимуму здоровья".to_owned(),
                ilvl: 54,
                tags: vec!["life".to_owned()],
                ranges: vec![[80.0, 99.0]],
            }],
            pools: vec![ItemModPool {
                slug: "Belts".to_owned(),
                label_en: "Belts".to_owned(),
                label_ru: "Пояса".to_owned(),
                category_slug: "accessory".to_owned(),
                entries: vec![PoolModRef {
                    mod_idx: 0,
                    weight: 1000,
                    tier: 1,
                }],
            }],
        };

        let bytes = encode_zstd(&data, 3).unwrap();
        assert_eq!(&bytes[..4], MAGIC);
        let decoded = decode_zstd(&bytes).unwrap();
        assert_eq!(decoded, data);

        let err = decode_zstd(b"NOPE00").unwrap_err();
        assert!(matches!(err, ModDbError::InvalidMagic));
    }

    #[test]
    fn resolves_armour_hybrid_shield_jewel_tablet_and_relic_slugs() {
        let mut chest = sample_item(ItemCategory::BodyArmour, "Soldier Cuirass");
        chest.armour = Some(ArmourStats {
            armour: Some(400),
            ..Default::default()
        });
        assert_eq!(resolve_pool_slug(&chest), Some("Body_Armours_str"));

        chest.armour = Some(ArmourStats {
            armour: Some(200),
            evasion: Some(200),
            energy_shield: Some(50),
            ..Default::default()
        });
        assert_eq!(resolve_pool_slug(&chest), Some("Body_Armours_str_dex_int"));

        let mut shield = sample_item(ItemCategory::Shield, "Crest Shield");
        shield.armour = Some(ArmourStats {
            armour: Some(150),
            energy_shield: Some(80),
            ..Default::default()
        });
        assert_eq!(resolve_pool_slug(&shield), Some("Crest_Shields"));

        let sap = sample_item(ItemCategory::Jewel, "Sapphire");
        assert_eq!(resolve_pool_slug(&sap), Some("Sapphire"));

        let tl = sample_item(ItemCategory::TimelessJewel, "Time-Lost Ruby");
        assert_eq!(resolve_pool_slug(&tl), Some("Time-Lost_Ruby"));

        let tab = sample_item(ItemCategory::Tablet, "Breach Precursor Tablet");
        assert_eq!(resolve_pool_slug(&tab), Some("Breach_Tablet"));

        let rel = sample_item(ItemCategory::Relic, "Tapestry Relic");
        assert_eq!(resolve_pool_slug(&rel), Some("Tapestry_Relic"));
    }

    #[test]
    fn query_deduplicates_hybrid_slots_blocks_mod_groups_and_computes_weights() {
        let data = ModDatabaseData {
            version: 1,
            generated_at: "2026-12-14".to_owned(),
            mods: vec![
                ModRecord {
                    id: "ar1".to_owned(),
                    affix: ModAffix::Prefix,
                    source: ModSource::Base,
                    mod_group: "LocalPhysicalDamageReductionRatingPercent".to_owned(),
                    name_en: "Impenetrable".to_owned(),
                    name_ru: "Непробиваемый".to_owned(),
                    text_en: "(101-110)% increased Armour".to_owned(),
                    text_ru: "".to_owned(),
                    template_en: "##% increased Armour".to_owned(),
                    template_ru: "".to_owned(),
                    regex_en: "increased Armour".to_owned(),
                    regex_ru: "".to_owned(),
                    ilvl: 75,
                    tags: vec!["defences".to_owned()],
                    ranges: vec![[101.0, 110.0]],
                },
                ModRecord {
                    id: "life1".to_owned(),
                    affix: ModAffix::Prefix,
                    source: ModSource::Base,
                    mod_group: "IncreasedLife".to_owned(),
                    name_en: "Rapturous".to_owned(),
                    name_ru: "".to_owned(),
                    text_en: "+(140-159) to maximum Life".to_owned(),
                    text_ru: "".to_owned(),
                    template_en: "+## to maximum Life".to_owned(),
                    template_ru: "".to_owned(),
                    regex_en: "maximum Life".to_owned(),
                    regex_ru: "".to_owned(),
                    ilvl: 84,
                    tags: vec!["life".to_owned()],
                    ranges: vec![[140.0, 159.0]],
                },
                ModRecord {
                    id: "life2".to_owned(),
                    affix: ModAffix::Prefix,
                    source: ModSource::Base,
                    mod_group: "IncreasedLife".to_owned(),
                    name_en: "Fecund".to_owned(),
                    name_ru: "".to_owned(),
                    text_en: "+(120-139) to maximum Life".to_owned(),
                    text_ru: "".to_owned(),
                    template_en: "+## to maximum Life".to_owned(),
                    template_ru: "".to_owned(),
                    regex_en: "maximum Life".to_owned(),
                    regex_ru: "".to_owned(),
                    ilvl: 64,
                    tags: vec!["life".to_owned()],
                    ranges: vec![[120.0, 139.0]],
                },
                ModRecord {
                    id: "str1".to_owned(),
                    affix: ModAffix::Suffix,
                    source: ModSource::Base,
                    mod_group: "Strength".to_owned(),
                    name_en: "of the Titan".to_owned(),
                    name_ru: "".to_owned(),
                    text_en: "+(31-33) to Strength".to_owned(),
                    text_ru: "".to_owned(),
                    template_en: "+## to Strength".to_owned(),
                    template_ru: "".to_owned(),
                    regex_en: "to Strength".to_owned(),
                    regex_ru: "".to_owned(),
                    ilvl: 72,
                    tags: vec!["attribute".to_owned()],
                    ranges: vec![[31.0, 33.0]],
                },
            ],
            pools: vec![ItemModPool {
                slug: "Body_Armours_str".to_owned(),
                label_en: "Body Armour (STR)".to_owned(),
                label_ru: "Доспехи (Сила)".to_owned(),
                category_slug: "armour".to_owned(),
                entries: vec![
                    PoolModRef {
                        mod_idx: 0,
                        weight: 1000,
                        tier: 1,
                    },
                    PoolModRef {
                        mod_idx: 1,
                        weight: 500,
                        tier: 1,
                    },
                    PoolModRef {
                        mod_idx: 2,
                        weight: 500,
                        tier: 2,
                    },
                    PoolModRef {
                        mod_idx: 3,
                        weight: 1000,
                        tier: 1,
                    },
                ],
            }],
        };

        let db = ModDatabase::from_data(data);
        let mut chest = sample_item(ItemCategory::BodyArmour, "Soldier Cuirass");
        chest.item_level = Some(80);
        chest.armour = Some(ArmourStats {
            armour: Some(1500),
            ..Default::default()
        });
        chest.mods = vec![
            make_stat(
                ModGeneration::Prefix,
                "Impenetrable",
                1,
                "#% increased Armour",
            ),
            // Hybrid mod spanning 2 lines with the same affix_name + tier -> counts as 1 slot!
            make_stat(ModGeneration::Prefix, "Hardened", 1, "+# to Armour"),
            make_stat(ModGeneration::Prefix, "Hardened", 1, "#% increased Armour"),
        ];

        let res = db
            .query_for_item(
                &chest,
                &ModFilter {
                    filter_by_ilvl: true,
                    ..Default::default()
                },
                Locale::En,
            )
            .unwrap();

        assert_eq!(res.slots.prefixes_used, 2);
        assert_eq!(res.slots.prefixes_free(), 1);
        assert!(
            res.blocked_groups
                .contains("LocalPhysicalDamageReductionRatingPercent")
        );

        // With iLvl=80, T1 Life (iLvl 84) is filtered out, leaving T2 Life (weight 500).
        let life = res
            .prefixes
            .iter()
            .find(|f| f.mod_group == "IncreasedLife")
            .unwrap();
        assert_eq!(life.best_tier, 2);
        assert_eq!(life.total_weight, 500);
        assert!(!life.blocked_by_item);
        assert!((life.approx_chance_pct.unwrap() - 100.0).abs() < 0.01);

        let blocked_ar = res
            .prefixes
            .iter()
            .find(|f| f.mod_group == "LocalPhysicalDamageReductionRatingPercent")
            .unwrap();
        assert!(blocked_ar.blocked_by_item);

        // Hide blocked + filter by tag
        let filtered = db
            .query_for_item(
                &chest,
                &ModFilter {
                    filter_by_ilvl: true,
                    hide_blocked_groups: true,
                    required_tag: Some("life".to_owned()),
                    ..Default::default()
                },
                Locale::En,
            )
            .unwrap();
        assert_eq!(filtered.prefixes.len(), 1);
        assert!(filtered.suffixes.is_empty());
    }
}
