//! Builds and verifies the compact binary PoE 2 modifier pool database (`data/mods/data.bin.zst`)
//! from `poe2db.tw` EN + RU modifier pages.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use core_types::Locale;
use mod_db::schema::{
    ItemModPool, ModAffix, ModDatabaseData, ModRecord, ModSource, PoolModRef, decode_zstd,
    encode_zstd,
};
use regex_gen::matcher::has_unsupported_optional;
use regex_gen::model::ModOrigin;
use regex_gen::path_d::{has_path_d_group, path_d_transform};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tracing::{info, warn};

use crate::compute_regex::find_minimal_unique_substring;
use crate::normalize::{
    extract_segments_from_html, short_id_hash, strip_gender_markup, strip_html_tags,
};
use crate::parse_mods_view::{
    extract_mods_view_slice, extract_tags_from_mod_no, sanitize_js_object_literal,
};
use crate::parse_tables::parse_type_a_page;

const USER_AGENT: &str = "PoQoL-ETL/0.1.0 (https://github.com/MixailStormRage/POQOL)";

#[derive(Debug, Clone, Copy)]
struct PoolSpec {
    slug: &'static str,
    label_en: &'static str,
    label_ru: &'static str,
    category_slug: &'static str,
    is_waystone_table: bool,
}

const MOD_DB_POOLS: &[PoolSpec] = &[
    // Weapons (18)
    PoolSpec {
        slug: "Bows",
        label_en: "Bows",
        label_ru: "Луки",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Crossbows",
        label_en: "Crossbows",
        label_ru: "Арбалеты",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "One_Hand_Swords",
        label_en: "One-Hand Swords",
        label_ru: "Одноручные мечи",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Two_Hand_Swords",
        label_en: "Two-Hand Swords",
        label_ru: "Двуручные мечи",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "One_Hand_Axes",
        label_en: "One-Hand Axes",
        label_ru: "Одноручные топоры",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Two_Hand_Axes",
        label_en: "Two-Hand Axes",
        label_ru: "Двуручные топоры",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "One_Hand_Maces",
        label_en: "One-Hand Maces",
        label_ru: "Одноручные булавы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Two_Hand_Maces",
        label_en: "Two-Hand Maces",
        label_ru: "Двуручные булавы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Quarterstaves",
        label_en: "Quarterstaves",
        label_ru: "Боевые посохи",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Spears",
        label_en: "Spears",
        label_ru: "Копья",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Flails",
        label_en: "Flails",
        label_ru: "Цепы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Claws",
        label_en: "Claws",
        label_ru: "Когти",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Daggers",
        label_en: "Daggers",
        label_ru: "Кинжалы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Wands",
        label_en: "Wands",
        label_ru: "Жезлы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Staves",
        label_en: "Staves",
        label_ru: "Посохи",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Sceptres",
        label_en: "Sceptres",
        label_ru: "Скипетры",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Talismans",
        label_en: "Talismans",
        label_ru: "Талисманы",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Traps",
        label_en: "Traps",
        label_ru: "Ловушки",
        category_slug: "weapon",
        is_waystone_table: false,
    },
    // Body Armours (7)
    PoolSpec {
        slug: "Body_Armours_str",
        label_en: "Body Armour (STR)",
        label_ru: "Нагрудники (Сила)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_dex",
        label_en: "Body Armour (DEX)",
        label_ru: "Нагрудники (Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_int",
        label_en: "Body Armour (INT)",
        label_ru: "Нагрудники (Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_str_dex",
        label_en: "Body Armour (STR/DEX)",
        label_ru: "Нагрудники (Сила/Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_str_int",
        label_en: "Body Armour (STR/INT)",
        label_ru: "Нагрудники (Сила/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_dex_int",
        label_en: "Body Armour (DEX/INT)",
        label_ru: "Нагрудники (Ловк/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Body_Armours_str_dex_int",
        label_en: "Body Armour (STR/DEX/INT)",
        label_ru: "Нагрудники (Сила/Ловк/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    // Helmets (6)
    PoolSpec {
        slug: "Helmets_str",
        label_en: "Helmets (STR)",
        label_ru: "Шлемы (Сила)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Helmets_dex",
        label_en: "Helmets (DEX)",
        label_ru: "Шлемы (Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Helmets_int",
        label_en: "Helmets (INT)",
        label_ru: "Шлемы (Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Helmets_str_dex",
        label_en: "Helmets (STR/DEX)",
        label_ru: "Шлемы (Сила/Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Helmets_str_int",
        label_en: "Helmets (STR/INT)",
        label_ru: "Шлемы (Сила/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Helmets_dex_int",
        label_en: "Helmets (DEX/INT)",
        label_ru: "Шлемы (Ловк/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    // Gloves (6)
    PoolSpec {
        slug: "Gloves_str",
        label_en: "Gloves (STR)",
        label_ru: "Перчатки (Сила)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Gloves_dex",
        label_en: "Gloves (DEX)",
        label_ru: "Перчатки (Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Gloves_int",
        label_en: "Gloves (INT)",
        label_ru: "Перчатки (Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Gloves_str_dex",
        label_en: "Gloves (STR/DEX)",
        label_ru: "Перчатки (Сила/Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Gloves_str_int",
        label_en: "Gloves (STR/INT)",
        label_ru: "Перчатки (Сила/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Gloves_dex_int",
        label_en: "Gloves (DEX/INT)",
        label_ru: "Перчатки (Ловк/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    // Boots (6)
    PoolSpec {
        slug: "Boots_str",
        label_en: "Boots (STR)",
        label_ru: "Сапоги (Сила)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Boots_dex",
        label_en: "Boots (DEX)",
        label_ru: "Сапоги (Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Boots_int",
        label_en: "Boots (INT)",
        label_ru: "Сапоги (Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Boots_str_dex",
        label_en: "Boots (STR/DEX)",
        label_ru: "Сапоги (Сила/Ловк)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Boots_str_int",
        label_en: "Boots (STR/INT)",
        label_ru: "Сапоги (Сила/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Boots_dex_int",
        label_en: "Boots (DEX/INT)",
        label_ru: "Сапоги (Ловк/Инт)",
        category_slug: "armour",
        is_waystone_table: false,
    },
    // Offhands (6)
    PoolSpec {
        slug: "Tower_Shields",
        label_en: "Tower Shields (STR)",
        label_ru: "Башенные щиты",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Targes",
        label_en: "Targes (STR/DEX)",
        label_ru: "Тарчи",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Crest_Shields",
        label_en: "Crest Shields (STR/INT)",
        label_ru: "Гербовые щиты",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Bucklers",
        label_en: "Bucklers (DEX)",
        label_ru: "Баклеры",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Foci",
        label_en: "Foci (INT)",
        label_ru: "Фокусы",
        category_slug: "armour",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Quivers",
        label_en: "Quivers",
        label_ru: "Колчаны",
        category_slug: "armour",
        is_waystone_table: false,
    },
    // Jewellery (3)
    PoolSpec {
        slug: "Amulets",
        label_en: "Amulets",
        label_ru: "Амулеты",
        category_slug: "amulet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Rings",
        label_en: "Rings",
        label_ru: "Кольца",
        category_slug: "ring",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Belts",
        label_en: "Belts",
        label_ru: "Пояса",
        category_slug: "belt",
        is_waystone_table: false,
    },
    // Flasks & Charms (3)
    PoolSpec {
        slug: "Life_Flasks",
        label_en: "Life Flasks",
        label_ru: "Флаконы жизни",
        category_slug: "flask",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Mana_Flasks",
        label_en: "Mana Flasks",
        label_ru: "Флаконы маны",
        category_slug: "flask",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Charms",
        label_en: "Charms",
        label_ru: "Амулеты-обереги",
        category_slug: "charm",
        is_waystone_table: false,
    },
    // Jewels (8)
    PoolSpec {
        slug: "Ruby",
        label_en: "Ruby Jewel",
        label_ru: "Рубин",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Emerald",
        label_en: "Emerald Jewel",
        label_ru: "Изумруд",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Sapphire",
        label_en: "Sapphire Jewel",
        label_ru: "Сапфир",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Diamond",
        label_en: "Diamond Jewel",
        label_ru: "Алмаз",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Time-Lost_Ruby",
        label_en: "Time-Lost Ruby",
        label_ru: "Затерянный рубин",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Time-Lost_Emerald",
        label_en: "Time-Lost Emerald",
        label_ru: "Затерянный изумруд",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Time-Lost_Sapphire",
        label_en: "Time-Lost Sapphire",
        label_ru: "Затерянный сапфир",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Time-Lost_Diamond",
        label_en: "Time-Lost Diamond",
        label_ru: "Затерянный алмаз",
        category_slug: "jewel",
        is_waystone_table: false,
    },
    // Endgame (16)
    PoolSpec {
        slug: "Waystones",
        label_en: "Waystones",
        label_ru: "Путевые камни",
        category_slug: "waystone",
        is_waystone_table: true,
    },
    PoolSpec {
        slug: "Breach_Tablet",
        label_en: "Breach Tablet",
        label_ru: "Плитка Разлома",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Delirium_Tablet",
        label_en: "Delirium Tablet",
        label_ru: "Плитка Делириума",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Expedition_Tablet",
        label_en: "Expedition Tablet",
        label_ru: "Плитка Экспедиции",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Ritual_Tablet",
        label_en: "Ritual Tablet",
        label_ru: "Плитка Ритуала",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Overseer_Tablet",
        label_en: "Overseer Tablet",
        label_ru: "Плитка Надзирателя",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Irradiated_Tablet",
        label_en: "Irradiated Tablet",
        label_ru: "Облучённая плитка",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Abyss_Tablet",
        label_en: "Abyss Tablet",
        label_ru: "Плитка Бездны",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Temple_Tablet",
        label_en: "Temple Tablet",
        label_ru: "Плитка Храма",
        category_slug: "tablet",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Urn_Relic",
        label_en: "Urn Relic",
        label_ru: "Урна-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Amphora_Relic",
        label_en: "Amphora Relic",
        label_ru: "Амфора-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Coffer_Relic",
        label_en: "Coffer Relic",
        label_ru: "Ларец-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Incense_Relic",
        label_en: "Incense Relic",
        label_ru: "Курильница-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Seal_Relic",
        label_en: "Seal Relic",
        label_ru: "Печать-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Tapestry_Relic",
        label_en: "Tapestry Relic",
        label_ru: "Гобелен-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
    PoolSpec {
        slug: "Vase_Relic",
        label_en: "Vase Relic",
        label_ru: "Ваза-реликвия",
        category_slug: "relic",
        is_waystone_table: false,
    },
];

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ModsViewBuckets {
    normal: Vec<RawPoolMod>,
    corrupted: Vec<RawPoolMod>,
    desecrated: Vec<RawPoolMod>,
    essence: Vec<RawPoolMod>,
    perfect_essence: Vec<RawPoolMod>,
    breach_otherworldly: Vec<RawPoolMod>,
    breach_minion: Vec<RawPoolMod>,
    breach_caster: Vec<RawPoolMod>,
    breach_tree: Vec<RawPoolMod>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawPoolMod {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Level")]
    level: serde_json::Value,
    #[serde(rename = "ModGenerationTypeID")]
    generation_id: serde_json::Value,
    #[serde(rename = "ModFamilyList")]
    mod_family_list: Vec<String>,
    #[serde(rename = "DropChance")]
    drop_chance: serde_json::Value,
    #[serde(rename = "str")]
    description_html: String,
    #[serde(rename = "Code")]
    code: String,
    mod_no: Vec<String>,
    fossil_no: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedPoolMod {
    pub affix: ModAffix,
    pub source: ModSource,
    pub mod_group: String,
    pub name: String,
    pub text: String,
    pub template: String,
    pub ilvl: u16,
    pub weight: u32,
    pub tags: Vec<String>,
    pub ranges: Vec<[f64; 2]>,
}

pub async fn run_build_mod_db(out_path: &Path, cache_dir: &Path, fresh: bool) -> Result<()> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir_all(cache_dir)?;

    let client = Arc::new(
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()?,
    );
    let semaphore = Arc::new(Semaphore::new(6));

    let mut handles = Vec::with_capacity(MOD_DB_POOLS.len());
    for spec in MOD_DB_POOLS {
        let http = Arc::clone(&client);
        let sem = Arc::clone(&semaphore);
        let cache = cache_dir.to_path_buf();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.ok()?;
            let en_html = fetch_pool_page(&http, &cache, spec.slug, Locale::En, fresh).await;
            let ru_html = fetch_pool_page(&http, &cache, spec.slug, Locale::Ru, fresh).await;
            Some((spec, en_html, ru_html))
        }));
    }

    let mut fetched_pools = Vec::new();
    for handle in handles {
        if let Some((spec, en_res, ru_res)) = handle.await? {
            let en_html = match en_res {
                Ok(h) => Some(h),
                Err(err) => {
                    warn!(slug = spec.slug, error = %err, "Failed EN fetch for mod-db pool");
                    None
                }
            };
            let ru_html = match ru_res {
                Ok(h) => Some(h),
                Err(err) => {
                    warn!(slug = spec.slug, error = %err, "Failed RU fetch for mod-db pool");
                    None
                }
            };
            fetched_pools.push((spec, en_html, ru_html));
        }
    }

    let mut global_mods: Vec<ModRecord> = Vec::new();
    let mut mod_dedup: HashMap<ModDedupKey, u32> = HashMap::new();
    let mut pools: Vec<ItemModPool> = Vec::new();

    for (spec, en_html, ru_html) in fetched_pools {
        let en_mods = en_html
            .as_deref()
            .map(|h| parse_pool_html(h, *spec, Locale::En))
            .unwrap_or_default();
        let ru_mods = ru_html
            .as_deref()
            .map(|h| parse_pool_html(h, *spec, Locale::Ru))
            .unwrap_or_default();

        if en_mods.is_empty() && ru_mods.is_empty() {
            warn!(
                slug = spec.slug,
                "Skipping empty mod pool (no ModsView rows)"
            );
            continue;
        }

        let paired = pair_en_and_ru_mods(en_mods, ru_mods);
        let entries = build_pool_entries(*spec, paired, &mut global_mods, &mut mod_dedup);
        if !entries.is_empty() {
            pools.push(ItemModPool {
                slug: spec.slug.to_owned(),
                label_en: spec.label_en.to_owned(),
                label_ru: spec.label_ru.to_owned(),
                category_slug: spec.category_slug.to_owned(),
                entries,
            });
        }
    }

    info!(
        pools = pools.len(),
        unique_mods = global_mods.len(),
        "Parsed pools cleanly; computing PoE 2 search regex fragments..."
    );
    populate_mod_regexes(&mut global_mods);
    info!("Compressing mod-db binary with zstd...");

    let generated_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let data = ModDatabaseData {
        version: u32::from(mod_db::FORMAT_VERSION),
        generated_at: format!("unix:{generated_secs}"),
        mods: global_mods,
        pools,
    };

    let compressed = encode_zstd(&data, 19)?;
    fs::write(out_path, &compressed)?;
    info!(
        path = %out_path.display(),
        pools = data.pools.len(),
        unique_mods = data.mods.len(),
        bytes = compressed.len(),
        "Built compressed mod-db binary"
    );

    run_verify_mod_db(out_path)
}

pub fn run_verify_mod_db(file: &Path) -> Result<()> {
    if !file.exists() {
        bail!("mod-db binary not found: {}", file.display());
    }
    let bytes = fs::read(file)?;
    let data = decode_zstd(&bytes)?;
    if data.pools.is_empty() {
        bail!("mod-db contains 0 item pools");
    }
    if data.mods.is_empty() {
        bail!("mod-db contains 0 modifier records");
    }

    let mut unsupported_regex = 0usize;
    let mut en_populated = 0usize;
    let mut ru_populated = 0usize;
    for rec in &data.mods {
        if !rec.text_en.is_empty() {
            en_populated += 1;
        }
        if !rec.text_ru.is_empty() {
            ru_populated += 1;
        }
        for pat in [&rec.regex_en, &rec.regex_ru] {
            if !pat.is_empty() && has_unsupported_optional(pat) {
                unsupported_regex += 1;
                warn!(id = %rec.id, pattern = %pat, "Unsupported `?` quantifier in mod-db regex");
            }
        }
    }

    if unsupported_regex > 0 {
        bail!(
            "Found {unsupported_regex} unsupported `?` quantifier regexes in {}",
            file.display()
        );
    }

    for pool in &data.pools {
        if pool.entries.is_empty() {
            bail!("Empty pool {} found in mod-db", pool.slug);
        }
        for entry in &pool.entries {
            if entry.mod_idx as usize >= data.mods.len() {
                bail!(
                    "Out-of-bounds mod_idx {} in pool {}",
                    entry.mod_idx,
                    pool.slug
                );
            }
        }
    }

    info!(
        file = %file.display(),
        bytes = bytes.len(),
        pools = data.pools.len(),
        unique_mods = data.mods.len(),
        en_populated,
        ru_populated,
        "Verified mod-db binary cleanly"
    );
    Ok(())
}

async fn fetch_pool_page(
    client: &reqwest::Client,
    cache_dir: &Path,
    slug: &str,
    locale: Locale,
    fresh: bool,
) -> Result<String> {
    let lang = match locale {
        Locale::En => "us",
        Locale::Ru => "ru",
    };
    let safe_slug = slug.replace('/', "_");
    let cache_path = cache_dir.join(format!("{safe_slug}_{lang}.html"));
    if !fresh && cache_path.exists() {
        return Ok(fs::read_to_string(&cache_path)?);
    }

    let url = format!("https://poe2db.tw/{lang}/{slug}");
    let mut last_err = None;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(350 * attempt as u64)).await;
        }
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.text().await?;
                fs::write(&cache_path, &body)?;
                return Ok(body);
            }
            Ok(resp) => {
                last_err = Some(anyhow::anyhow!("HTTP {} from {url}", resp.status()));
            }
            Err(err) => {
                last_err = Some(err.into());
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("failed to fetch {url}")))
}

pub(crate) fn parse_mods_view_pool(html: &str) -> Vec<ParsedPoolMod> {
    let Some(raw_obj) = extract_mods_view_slice(html) else {
        return Vec::new();
    };
    let sanitized = sanitize_js_object_literal(raw_obj);
    let Ok(buckets) = serde_json::from_str::<ModsViewBuckets>(&sanitized) else {
        return Vec::new();
    };

    let sources: &[(&[RawPoolMod], ModSource)] = &[
        (&buckets.normal, ModSource::Base),
        (&buckets.desecrated, ModSource::Desecrated),
        (&buckets.essence, ModSource::Essence),
        (&buckets.perfect_essence, ModSource::Essence),
        (&buckets.corrupted, ModSource::Corrupted),
        (&buckets.breach_otherworldly, ModSource::Breach),
        (&buckets.breach_minion, ModSource::Breach),
        (&buckets.breach_caster, ModSource::Breach),
        (&buckets.breach_tree, ModSource::Breach),
    ];

    let mut out = Vec::new();
    for &(raw_list, source) in sources {
        for raw in raw_list {
            let gen_str = match &raw.generation_id {
                serde_json::Value::String(s) => s.trim().to_owned(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let affix = match gen_str.as_str() {
                "1" => ModAffix::Prefix,
                "2" => ModAffix::Suffix,
                "5" => ModAffix::CorruptedImplicit,
                _ if source == ModSource::Corrupted => ModAffix::CorruptedImplicit,
                _ => continue,
            };

            let cleaned_html = strip_gender_markup(&raw.description_html);
            let segments = extract_segments_from_html(&cleaned_html);
            if segments.is_empty() {
                continue;
            }

            let text = segments
                .iter()
                .map(|s| s.raw_text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let template = segments
                .iter()
                .map(|s| s.raw_text_template.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let ranges: Vec<[f64; 2]> = segments
                .iter()
                .flat_map(|s| {
                    s.ranges
                        .iter()
                        .filter(|r| r.len() >= 2)
                        .map(|r| [r[0], r[1]])
                })
                .collect();

            let name = strip_html_tags(&raw.name);
            let mod_group = raw
                .mod_family_list
                .first()
                .filter(|g| !g.trim().is_empty())
                .cloned()
                .or_else(|| (!raw.code.is_empty()).then(|| raw.code.clone()))
                .unwrap_or_else(|| format!("grp_{}", short_id_hash(&template)));

            let ilvl = parse_u32_json(&raw.level)
                .unwrap_or(1)
                .min(u32::from(u16::MAX)) as u16;
            let weight = parse_u32_json(&raw.drop_chance).unwrap_or(0);
            let tags = collect_clean_tags(&raw.mod_no, &raw.fossil_no);

            out.push(ParsedPoolMod {
                affix,
                source,
                mod_group,
                name,
                text,
                template,
                ilvl,
                weight,
                tags,
                ranges,
            });
        }
    }

    out
}

fn parse_pool_html(html: &str, spec: PoolSpec, locale: Locale) -> Vec<ParsedPoolMod> {
    if !spec.is_waystone_table {
        return parse_mods_view_pool(html);
    }

    let mut out = Vec::new();
    let normal_tab = match locale {
        Locale::En => Some("WaystonesMods"),
        Locale::Ru => Some("ПутевыекамниMods"),
    };
    let normal_tokens = parse_type_a_page(html, "waystone", normal_tab, ModOrigin::Normal, locale);
    let desc_tokens = parse_type_a_page(
        html,
        "waystone-desecrated",
        Some("DesecratedWaystoneMods"),
        ModOrigin::Desecrated,
        locale,
    );

    for (tokens, source) in [
        (normal_tokens, ModSource::Base),
        (desc_tokens, ModSource::Desecrated),
    ] {
        for tok in tokens {
            let affix = match tok.affix {
                regex_gen::model::AffixType::Prefix => ModAffix::Prefix,
                regex_gen::model::AffixType::Suffix => ModAffix::Suffix,
                regex_gen::model::AffixType::Implicit => ModAffix::CorruptedImplicit,
            };
            let ranges = tok
                .ranges
                .iter()
                .filter(|r| r.len() >= 2)
                .map(|r| [r[0], r[1]])
                .collect();
            let text = tok.raw_text.get(locale).to_owned();
            let template = tok.raw_text_template.get(locale).to_owned();
            let mod_group = if tok.family_key.get(locale).is_empty() {
                format!("ws_{}", short_id_hash(&template))
            } else {
                tok.family_key.get(locale).to_owned()
            };
            out.push(ParsedPoolMod {
                affix,
                source,
                mod_group,
                name: String::new(),
                text,
                template,
                ilvl: tok.level.min(u32::from(u16::MAX)) as u16,
                weight: 1000,
                tags: tok.tags,
                ranges,
            });
        }
    }

    out
}

fn parse_u32_json(val: &serde_json::Value) -> Option<u32> {
    match val {
        serde_json::Value::Number(n) => n.as_u64().map(|v| v.min(u64::from(u32::MAX)) as u32),
        serde_json::Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn collect_clean_tags(mod_no: &[String], fossil_no: &[String]) -> Vec<String> {
    let mut tags = Vec::new();
    let mut seen = HashSet::new();

    for raw in extract_tags_from_mod_no(mod_no)
        .into_iter()
        .chain(fossil_no.iter().cloned())
    {
        let normalized = match raw.trim().to_lowercase().as_str() {
            "default" | "unveiled_mod" | "specific_weapon" | "no_tier" | "not_for_sale" | "" => {
                continue;
            }
            "amanamu_mod" => "amanamu".to_owned(),
            "ulaman_mod" => "ulaman".to_owned(),
            "kurgal_mod" => "kurgal".to_owned(),
            other => other.to_owned(),
        };
        if seen.insert(normalized.clone()) {
            tags.push(normalized);
        }
    }
    tags
}

#[derive(Hash, PartialEq, Eq)]
struct StrictPairKey {
    source: ModSource,
    affix: ModAffix,
    mod_group: String,
    ilvl: u16,
    weight: u32,
    ranges: Vec<[u64; 2]>,
}

#[derive(Hash, PartialEq, Eq)]
struct LoosePairKey {
    source: ModSource,
    affix: ModAffix,
    mod_group: String,
    ilvl: u16,
}

fn norm_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0_f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn strict_key(m: &ParsedPoolMod) -> StrictPairKey {
    StrictPairKey {
        source: m.source,
        affix: m.affix,
        mod_group: m.mod_group.clone(),
        ilvl: m.ilvl,
        weight: m.weight,
        ranges: m
            .ranges
            .iter()
            .map(|r| [norm_bits(r[0]), norm_bits(r[1])])
            .collect(),
    }
}

fn loose_key(m: &ParsedPoolMod) -> LoosePairKey {
    LoosePairKey {
        source: m.source,
        affix: m.affix,
        mod_group: m.mod_group.clone(),
        ilvl: m.ilvl,
    }
}

struct PairedPoolMod {
    en: Option<ParsedPoolMod>,
    ru: Option<ParsedPoolMod>,
}

fn pair_en_and_ru_mods(en: Vec<ParsedPoolMod>, ru: Vec<ParsedPoolMod>) -> Vec<PairedPoolMod> {
    if en.is_empty() {
        return ru
            .into_iter()
            .map(|r| PairedPoolMod {
                en: None,
                ru: Some(r),
            })
            .collect();
    }

    let mut used_ru = vec![false; ru.len()];
    let mut by_strict: HashMap<StrictPairKey, VecDeque<usize>> = HashMap::new();
    let mut by_loose: HashMap<LoosePairKey, VecDeque<usize>> = HashMap::new();

    for (ri, rm) in ru.iter().enumerate() {
        by_strict.entry(strict_key(rm)).or_default().push_back(ri);
        by_loose.entry(loose_key(rm)).or_default().push_back(ri);
    }

    let mut out = Vec::with_capacity(en.len());
    for em in en {
        let mut matched_ri = None;
        if let Some(q) = by_strict.get_mut(&strict_key(&em)) {
            while let Some(ri) = q.pop_front() {
                if !used_ru[ri] {
                    matched_ri = Some(ri);
                    break;
                }
            }
        }
        if matched_ri.is_none()
            && let Some(q) = by_loose.get_mut(&loose_key(&em))
        {
            while let Some(ri) = q.pop_front() {
                if !used_ru[ri] {
                    matched_ri = Some(ri);
                    break;
                }
            }
        }

        let rm = matched_ri.map(|ri| {
            used_ru[ri] = true;
            ru[ri].clone()
        });
        out.push(PairedPoolMod {
            en: Some(em),
            ru: rm,
        });
    }

    for (ri, rm) in ru.into_iter().enumerate() {
        if !used_ru[ri] {
            out.push(PairedPoolMod {
                en: None,
                ru: Some(rm),
            });
        }
    }
    out
}

#[derive(Hash, PartialEq, Eq)]
struct ModDedupKey {
    affix: ModAffix,
    source: ModSource,
    mod_group: String,
    ilvl: u16,
    name_en: String,
    template_en: String,
    template_ru: String,
}

fn build_pool_entries(
    spec: PoolSpec,
    paired: Vec<PairedPoolMod>,
    global_mods: &mut Vec<ModRecord>,
    mod_dedup: &mut HashMap<ModDedupKey, u32>,
) -> Vec<PoolModRef> {
    // Group by (affix, source, mod_group) inside this pool to compute T1..Tn tier rankings.
    type FamilyTierKey = (ModAffix, ModSource, String);
    type FamilyTierEntry = (u32, u32, u16, f64);
    let mut by_family: BTreeMap<FamilyTierKey, Vec<FamilyTierEntry>> = BTreeMap::new();

    for p in paired {
        let (affix, source, mod_group, ilvl, weight, tags, ranges) = match (&p.en, &p.ru) {
            (Some(e), Some(r)) => {
                let mut merged_tags = e.tags.clone();
                for t in &r.tags {
                    if !merged_tags.iter().any(|x| x == t) {
                        merged_tags.push(t.clone());
                    }
                }
                (
                    e.affix,
                    e.source,
                    e.mod_group.clone(),
                    e.ilvl,
                    e.weight,
                    merged_tags,
                    e.ranges.clone(),
                )
            }
            (Some(e), None) => (
                e.affix,
                e.source,
                e.mod_group.clone(),
                e.ilvl,
                e.weight,
                e.tags.clone(),
                e.ranges.clone(),
            ),
            (None, Some(r)) => (
                r.affix,
                r.source,
                r.mod_group.clone(),
                r.ilvl,
                r.weight,
                r.tags.clone(),
                r.ranges.clone(),
            ),
            (None, None) => continue,
        };

        let name_en = p.en.as_ref().map(|e| e.name.clone()).unwrap_or_default();
        let name_ru = p.ru.as_ref().map(|r| r.name.clone()).unwrap_or_default();
        let text_en = p.en.as_ref().map(|e| e.text.clone()).unwrap_or_default();
        let text_ru = p.ru.as_ref().map(|r| r.text.clone()).unwrap_or_default();
        let template_en =
            p.en.as_ref()
                .map(|e| e.template.clone())
                .unwrap_or_default();
        let template_ru =
            p.ru.as_ref()
                .map(|r| r.template.clone())
                .unwrap_or_default();
        let max_roll = ranges.first().map_or(0.0, |r| r[1].max(r[0]));

        let dkey = ModDedupKey {
            affix,
            source,
            mod_group: mod_group.clone(),
            ilvl,
            name_en: name_en.clone(),
            template_en: template_en.clone(),
            template_ru: template_ru.clone(),
        };

        let mod_idx = if let Some(&idx) = mod_dedup.get(&dkey) {
            idx
        } else {
            let id = format!(
                "{}.{}.{}.{}",
                spec.slug,
                source.short_badge().to_lowercase(),
                mod_group,
                short_id_hash(&format!("{name_en}|{template_en}|{template_ru}|{ilvl}"))
            );
            let idx = global_mods.len() as u32;
            global_mods.push(ModRecord {
                id,
                affix,
                source,
                mod_group: mod_group.clone(),
                name_en,
                name_ru,
                text_en,
                text_ru,
                template_en,
                template_ru,
                regex_en: String::new(),
                regex_ru: String::new(),
                ilvl,
                tags,
                ranges,
            });
            mod_dedup.insert(dkey, idx);
            idx
        };

        by_family
            .entry((affix, source, mod_group))
            .or_default()
            .push((mod_idx, weight, ilvl, max_roll));
    }

    let mut refs = Vec::new();
    for (_key, mut members) in by_family {
        members.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal))
        });

        // Deduplicate same mod_idx if duplicate lines collapsed, assign T1..Tn.
        let mut seen_mod = HashSet::new();
        let mut tier = 1u16;
        for (mod_idx, weight, _ilvl, _max_roll) in members {
            if !seen_mod.insert(mod_idx) {
                continue;
            }
            refs.push(PoolModRef {
                mod_idx,
                weight,
                tier,
            });
            tier = tier.saturating_add(1);
        }
    }

    refs
}

fn populate_mod_regexes(mods: &mut [ModRecord]) {
    let en_corpus = deduplicated_corpus(mods, Locale::En);
    let ru_corpus = deduplicated_corpus(mods, Locale::Ru);

    let mut en_memo: HashMap<(String, String), String> = HashMap::new();
    let mut ru_memo: HashMap<(String, String), String> = HashMap::new();

    for rec in mods.iter_mut() {
        if !rec.template_en.is_empty() {
            let key = (rec.mod_group.clone(), rec.template_en.clone());
            rec.regex_en = en_memo
                .entry(key)
                .or_insert_with(|| {
                    pick_safe_regex_for_lines(&rec.template_en, &rec.mod_group, &en_corpus)
                })
                .clone();
        }
        if !rec.template_ru.is_empty() {
            let key = (rec.mod_group.clone(), rec.template_ru.clone());
            rec.regex_ru = ru_memo
                .entry(key)
                .or_insert_with(|| {
                    pick_safe_regex_for_lines(&rec.template_ru, &rec.mod_group, &ru_corpus)
                })
                .clone();
        }
    }
}

fn deduplicated_corpus(mods: &[ModRecord], locale: Locale) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut corpus = Vec::new();
    for m in mods {
        let raw = match locale {
            Locale::En => m.text_en.as_str(),
            Locale::Ru => m.text_ru.as_str(),
        };
        if raw.is_empty() {
            continue;
        }
        let lower = raw.to_lowercase();
        let key = (m.mod_group.clone(), lower);
        if seen.insert(key.clone()) {
            corpus.push(key);
        }
    }
    corpus
}

fn pick_safe_regex_for_lines(
    multiline_template: &str,
    mod_group: &str,
    corpus: &[(String, String)],
) -> String {
    for line in multiline_template.lines() {
        let cand = find_minimal_unique_substring(line, mod_group, corpus, 6);
        let safe = if has_path_d_group(&cand) {
            path_d_transform(&cand)
        } else {
            cand
        };
        if !safe.is_empty() && !has_unsupported_optional(&safe) {
            return safe;
        }
    }

    // Fallback: take alphabetic tail word from first line (guaranteed free of `?`).
    multiline_template
        .lines()
        .next()
        .unwrap_or("")
        .split(|c: char| c == '#' || c.is_whitespace() || matches!(c, '(' | ')' | '?'))
        .rfind(|w| w.chars().count() >= 4)
        .unwrap_or("")
        .to_owned()
}
