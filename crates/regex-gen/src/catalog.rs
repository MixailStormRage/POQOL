//! Loader and in-memory catalog of categorized PoE 2 modifier regex dictionaries & presets.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use core_types::{Locale, RegexMode, RegexPreset};

use crate::RegexError;
use crate::model::{AtlasJewelCategoryData, CategoryData};

/// Logical category tabs in the built-in Regex generator.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegexCategoryId {
    #[default]
    Waystone,
    Tablet,
    Relic,
    Jewel,
    Atlas,
    Vendor,
    Belt,
    Ring,
    Amulet,
}

impl RegexCategoryId {
    /// Ordered list of all regex categories matching UI tabs (`0..9`).
    pub const ALL: &[Self] = &[
        Self::Waystone,
        Self::Tablet,
        Self::Relic,
        Self::Jewel,
        Self::Atlas,
        Self::Vendor,
        Self::Belt,
        Self::Ring,
        Self::Amulet,
    ];

    /// Converts a zero-based UI index into [`RegexCategoryId`].
    #[must_use]
    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Tablet,
            2 => Self::Relic,
            3 => Self::Jewel,
            4 => Self::Atlas,
            5 => Self::Vendor,
            6 => Self::Belt,
            7 => Self::Ring,
            8 => Self::Amulet,
            _ => Self::Waystone,
        }
    }

    /// Converts this category into its zero-based UI tab index.
    #[must_use]
    pub const fn to_index(self) -> i32 {
        match self {
            Self::Waystone => 0,
            Self::Tablet => 1,
            Self::Relic => 2,
            Self::Jewel => 3,
            Self::Atlas => 4,
            Self::Vendor => 5,
            Self::Belt => 6,
            Self::Ring => 7,
            Self::Amulet => 8,
        }
    }

    /// Stable machine identifier for config and JSON preset matching.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Waystone => "waystone",
            Self::Tablet => "tablet",
            Self::Relic => "relic",
            Self::Jewel => "jewel",
            Self::Atlas => "atlas",
            Self::Vendor => "vendor",
            Self::Belt => "belt",
            Self::Ring => "ring",
            Self::Amulet => "amulet",
        }
    }

    /// Human-readable label in `locale`.
    #[must_use]
    pub const fn label(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Waystone, Locale::Ru) => "Путевые камни",
            (Self::Waystone, Locale::En) => "Waystones",
            (Self::Tablet, Locale::Ru) => "Плитки",
            (Self::Tablet, Locale::En) => "Tablets",
            (Self::Relic, Locale::Ru) => "Реликвии",
            (Self::Relic, Locale::En) => "Relics",
            (Self::Jewel, Locale::Ru) => "Самоцветы",
            (Self::Jewel, Locale::En) => "Jewels",
            (Self::Atlas, Locale::Ru) => "Атлас",
            (Self::Atlas, Locale::En) => "Atlas Jewels",
            (Self::Vendor, Locale::Ru) => "Вендор",
            (Self::Vendor, Locale::En) => "Vendor",
            (Self::Belt, Locale::Ru) => "Пояса",
            (Self::Belt, Locale::En) => "Belts",
            (Self::Ring, Locale::Ru) => "Кольца",
            (Self::Ring, Locale::En) => "Rings",
            (Self::Amulet, Locale::Ru) => "Амулеты",
            (Self::Amulet, Locale::En) => "Amulets",
        }
    }
}

/// Complete catalog of modifier regex bundles and built-in presets.
#[derive(Debug, Default, Clone)]
pub struct RegexCatalog {
    pub categories: HashMap<RegexCategoryId, CategoryData>,
    pub atlas: AtlasJewelCategoryData,
    pub builtin_presets: Vec<RegexPreset>,
}

impl RegexCatalog {
    /// Creates an empty catalog seeded only with built-in quick presets.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            categories: HashMap::new(),
            atlas: AtlasJewelCategoryData::default(),
            builtin_presets: default_builtin_presets(),
        }
    }

    /// Loads the offline built-in catalog bundled directly into the binary.
    #[must_use]
    pub fn load_embedded() -> Self {
        let mut catalog = Self::empty();

        let embedded: &[(RegexCategoryId, &[&str])] = &[
            (
                RegexCategoryId::Waystone,
                &[
                    include_str!("../../../data/regex/waystone.json"),
                    include_str!("../../../data/regex/waystone-desecrated.json"),
                ],
            ),
            (
                RegexCategoryId::Tablet,
                &[include_str!("../../../data/regex/tablet.json")],
            ),
            (
                RegexCategoryId::Relic,
                &[include_str!("../../../data/regex/relic.json")],
            ),
            (
                RegexCategoryId::Jewel,
                &[
                    include_str!("../../../data/regex/jewel.json"),
                    include_str!("../../../data/regex/jewel-desecrated.json"),
                    include_str!("../../../data/regex/jewel-corrupted.json"),
                ],
            ),
            (
                RegexCategoryId::Belt,
                &[include_str!("../../../data/regex/belt.json")],
            ),
            (
                RegexCategoryId::Ring,
                &[include_str!("../../../data/regex/ring.json")],
            ),
            (
                RegexCategoryId::Amulet,
                &[include_str!("../../../data/regex/amulet.json")],
            ),
        ];

        for &(cat, jsons) in embedded {
            catalog
                .insert_category_json(cat, jsons)
                .expect("embedded regex category JSON must deserialize");
        }

        catalog
            .set_atlas_json(include_str!("../../../data/regex/timeless-jewel.json"))
            .expect("embedded timeless-jewel atlas JSON must deserialize");

        catalog
    }

    /// Loads from `override_dir` if present and non-empty, otherwise falls back to [`Self::load_embedded`].
    #[must_use]
    pub fn load_with_override(override_dir: Option<&Path>) -> Self {
        if let Some(dir) = override_dir
            && dir.is_dir()
            && let Ok(disk) = Self::load_from_dir(dir)
            && !disk.categories.is_empty()
        {
            return disk;
        }
        Self::load_embedded()
    }

    /// Loads regex JSON bundles from a directory containing `waystone.json`, `tablet.json`, etc.
    pub fn load_from_dir(dir: &Path) -> Result<Self, RegexError> {
        let mut catalog = Self::empty();

        let file_mappings: &[(RegexCategoryId, &[&str])] = &[
            (
                RegexCategoryId::Waystone,
                &["waystone.json", "waystone-desecrated.json"],
            ),
            (RegexCategoryId::Tablet, &["tablet.json"]),
            (RegexCategoryId::Relic, &["relic.json"]),
            (
                RegexCategoryId::Jewel,
                &[
                    "jewel.json",
                    "jewel-desecrated.json",
                    "jewel-corrupted.json",
                ],
            ),
            (RegexCategoryId::Belt, &["belt.json"]),
            (RegexCategoryId::Ring, &["ring.json"]),
            (RegexCategoryId::Amulet, &["amulet.json"]),
        ];

        for &(cat, files) in file_mappings {
            let mut merged: Option<CategoryData> = None;
            for file in files {
                let path = dir.join(file);
                if !path.exists() {
                    continue;
                }
                let raw = fs::read_to_string(&path)?;
                let parsed: CategoryData = serde_json::from_str(&raw)?;
                match &mut merged {
                    Some(existing) => {
                        existing.tokens.extend(parsed.tokens);
                        existing
                            .optimization_table
                            .extend(parsed.optimization_table);
                    }
                    None => merged = Some(parsed),
                }
            }
            if let Some(data) = merged {
                catalog.categories.insert(cat, data);
            }
        }

        let atlas_path = dir.join("timeless-jewel.json");
        if atlas_path.exists() {
            let raw = fs::read_to_string(&atlas_path)?;
            catalog.atlas = serde_json::from_str(&raw)?;
        }

        Ok(catalog)
    }

    /// Parses [`CategoryData`] from raw JSON files and stores/merges them for `cat`.
    pub fn insert_category_json(
        &mut self,
        cat: RegexCategoryId,
        raw_jsons: &[&str],
    ) -> Result<(), RegexError> {
        let mut merged: Option<CategoryData> = None;
        for raw in raw_jsons {
            let parsed: CategoryData = serde_json::from_str(raw)?;
            match &mut merged {
                Some(existing) => {
                    existing.tokens.extend(parsed.tokens);
                    existing
                        .optimization_table
                        .extend(parsed.optimization_table);
                }
                None => merged = Some(parsed),
            }
        }
        if let Some(data) = merged {
            self.categories.insert(cat, data);
        }
        Ok(())
    }

    /// Parses [`AtlasJewelCategoryData`] from raw JSON.
    pub fn set_atlas_json(&mut self, raw: &str) -> Result<(), RegexError> {
        self.atlas = serde_json::from_str(raw)?;
        Ok(())
    }

    /// Returns modifier data for `cat`, if loaded.
    #[must_use]
    pub fn category_data(&self, cat: RegexCategoryId) -> Option<&CategoryData> {
        self.categories.get(&cat)
    }
}

fn default_builtin_presets() -> Vec<RegexPreset> {
    vec![
        RegexPreset {
            id: "builtin-ws-t15".to_owned(),
            name: "Waystone T15+ Corrupted (EN)".to_owned(),
            category: "waystone".to_owned(),
            pattern: r#""tier 1[5-6]" "corrupted""#.to_owned(),
            locale: Locale::En,
            mode: RegexMode::RequireAll,
            selected_ids: Vec::new(),
            optional_ids: Vec::new(),
            excluded_ids: Vec::new(),
            builtin: true,
        },
        RegexPreset {
            id: "builtin-ws-t15-ru".to_owned(),
            name: "Путевой камень Ур.15+ (RU)".to_owned(),
            category: "waystone".to_owned(),
            pattern: r#""Ур\. 1[5-6]""#.to_owned(),
            locale: Locale::Ru,
            mode: RegexMode::RequireAll,
            selected_ids: Vec::new(),
            optional_ids: Vec::new(),
            excluded_ids: Vec::new(),
            builtin: true,
        },
        RegexPreset {
            id: "builtin-vendor-30ms".to_owned(),
            name: "Vendor: Boots MS 30%".to_owned(),
            category: "vendor".to_owned(),
            pattern: String::new(),
            locale: Locale::En,
            mode: RegexMode::RequireAll,
            selected_ids: vec!["30ms".to_owned()],
            optional_ids: Vec::new(),
            excluded_ids: Vec::new(),
            builtin: true,
        },
        RegexPreset {
            id: "builtin-vendor-skills".to_owned(),
            name: "Vendor: +All Skills".to_owned(),
            category: "vendor".to_owned(),
            pattern: String::new(),
            locale: Locale::Ru,
            mode: RegexMode::MatchAny,
            selected_ids: vec![
                "mod-skill".to_owned(),
                "mod-skill-minion".to_owned(),
                "mod-skill-spell".to_owned(),
            ],
            optional_ids: Vec::new(),
            excluded_ids: Vec::new(),
            builtin: true,
        },
    ]
}
