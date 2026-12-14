//! `poe.ninja/poe2` economy overview client and atomic snapshot store.
//!
//! Fetches `/poe2/api/economy/exchange/current/overview` concurrently across exchange categories,
//! normalizes `primaryValue` against `core.primary` (`"divine"` on Softcore, `"exalted"` on Hardcore)
//! and `core.rates`, and caches snapshots on disk.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use core_types::{Item, ItemCategory, ItemRarity, NinjaPrice};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use crate::TradeError;
use crate::data_cache::{TradeDictionaries, normalize_name_key};

/// Exchange overview categories queried on `poe.ninja/poe2`.
pub const NINJA_EXCHANGE_CATEGORIES: &[&str] = &[
    "Currency",
    "Fragments",
    "Runes",
    "SoulCores",
    "Omens",
    "Essences",
    "Catalysts",
    "DistilledEmotions",
    "UncutGems",
    "Expedition",
];

const NINJA_CACHE_TTL: Duration = Duration::from_secs(20 * 60);

/// Parsed result of a single `poe.ninja/poe2` category overview response.
#[derive(Debug, Clone)]
pub struct ParsedOverview {
    pub prices: HashMap<String, NinjaPrice>,
    pub exalted_per_divine: Option<f64>,
    pub chaos_per_divine: Option<f64>,
}

/// Atomic market snapshot of `poe.ninja/poe2` prices for a league.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct NinjaSnapshot {
    pub league: String,
    pub fetched_at: Option<DateTime<Utc>>,
    pub prices: HashMap<String, NinjaPrice>,
    pub exalted_per_divine: Option<f64>,
    pub chaos_per_divine: Option<f64>,
}

impl NinjaSnapshot {
    /// Looks up an instant `poe.ninja/poe2` valuation for a parsed [`Item`].
    ///
    /// Supports currency, runes, soul cores, omens, essences, catalysts, distilled emotions,
    /// map fragments, trial coins, logbooks, Uncut Gems by exact level, and Uniques if cached.
    #[must_use]
    pub fn lookup_item(&self, item: &Item, dicts: &TradeDictionaries) -> Option<NinjaPrice> {
        if self.prices.is_empty() {
            return None;
        }

        // Uncut Gems: `poe.ninja` prices each exact gem level as `"Uncut Skill Gem (Level 19)"`.
        if matches!(
            item.category,
            ItemCategory::UncutSkillGem
                | ItemCategory::UncutSpiritGem
                | ItemCategory::UncutSupportGem
        ) {
            let en_base = match item.category {
                ItemCategory::UncutSkillGem => "Uncut Skill Gem",
                ItemCategory::UncutSpiritGem => "Uncut Spirit Gem",
                ItemCategory::UncutSupportGem => "Uncut Support Gem",
                _ => unreachable!(),
            };
            if let Some(lvl) = item.gem_level {
                let exact_key = normalize_name_key(&format!("{en_base} (Level {lvl})"));
                if let Some(hit) = self.prices.get(&exact_key) {
                    return Some(hit.clone());
                }
            }
            if let Some(hit) = self.prices.get(&normalize_name_key(en_base)) {
                return Some(hit.clone());
            }
        }

        let is_exchange_or_unique = matches!(
            item.category,
            ItemCategory::Currency
                | ItemCategory::Rune
                | ItemCategory::SoulCore
                | ItemCategory::Omen
                | ItemCategory::Essence
                | ItemCategory::Catalyst
                | ItemCategory::DistilledEmotion
                | ItemCategory::MapFragment
                | ItemCategory::TrialCoin
                | ItemCategory::ExpeditionLogbook
                | ItemCategory::DivinationCard
        ) || (item.rarity == ItemRarity::Unique
            && !item.flags.unidentified);

        if !is_exchange_or_unique {
            return None;
        }

        // For identified uniques, prefer `item.name`; otherwise use `item.base_type`.
        let raw_lookup = if item.rarity == ItemRarity::Unique {
            item.name.as_deref().unwrap_or(&item.base_type)
        } else {
            &item.base_type
        };

        let en_name = dicts.translate_to_english(raw_lookup);
        let key = normalize_name_key(&en_name);
        if let Some(hit) = self.prices.get(&key) {
            return Some(hit.clone());
        }

        // Also try raw base_type if translation matched partially or item was already EN.
        let raw_key = normalize_name_key(raw_lookup);
        self.prices.get(&raw_key).cloned()
    }

    /// Normalizes a Trade2 listing price (`amount` + `currency` id such as `"divine"`, `"exalted"`,
    /// `"chaos"`) into `(divine_value, exalted_value)`.
    #[must_use]
    pub fn normalize_listing_price(
        &self,
        amount: f64,
        currency_id: &str,
    ) -> (Option<f64>, Option<f64>) {
        if amount <= 0.0 {
            return (None, None);
        }

        let ex_per_div = self.exalted_per_divine.filter(|&v| v > 0.0);
        let chaos_per_div = self.chaos_per_divine.filter(|&v| v > 0.0);

        match currency_id.to_ascii_lowercase().as_str() {
            "divine" | "div" => (Some(amount), ex_per_div.map(|r| amount * r)),
            "exalted" | "exa" | "exalt" => (ex_per_div.map(|r| amount / r), Some(amount)),
            "chaos" => {
                let div = chaos_per_div.map(|c| amount / c);
                let ex = div.and_then(|d| ex_per_div.map(|r| d * r));
                (div, ex)
            }
            other => {
                // Attempt lookup via currency slug or label inside snapshot prices.
                let key = normalize_name_key(other);
                if let Some(entry) = self.prices.get(&key)
                    && entry.has_market_data
                {
                    let div = (entry.divine_value > 0.0).then_some(amount * entry.divine_value);
                    let ex = (entry.exalted_value > 0.0).then_some(amount * entry.exalted_value);
                    return (div, ex);
                }
                (None, None)
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct OverviewPayload {
    #[serde(default)]
    core: Option<CoreInfo>,
    #[serde(default)]
    items: Vec<OverviewItem>,
    #[serde(default)]
    lines: Vec<OverviewLine>,
}

#[derive(Debug, Deserialize)]
struct CoreInfo {
    #[serde(default)]
    primary: Option<String>,
    #[serde(default)]
    rates: HashMap<String, f64>,
}

#[derive(Debug, Deserialize)]
struct OverviewItem {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OverviewLine {
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "primaryValue", default)]
    primary_value: Option<f64>,
}

/// Parses a single `/poe2/api/economy/exchange/current/overview` JSON response.
///
/// Handles both Softcore (`core.primary == "divine"`) and Hardcore (`core.primary == "exalted"`)
/// scaling, as well as items with `primaryValue: null` (`has_market_data = false`).
pub fn parse_overview_json(json: &str, category: &str) -> Result<ParsedOverview, TradeError> {
    let payload: OverviewPayload = serde_json::from_str(json)
        .map_err(|err| TradeError::InvalidResponse(format!("poe.ninja JSON error: {err}")))?;

    let mut id_to_name: HashMap<String, String> = HashMap::with_capacity(payload.items.len());
    for item in payload.items {
        if let (Some(id), Some(name)) = (item.id, item.name) {
            id_to_name.insert(id, name);
        }
    }

    let core = payload.core.as_ref();
    let primary = core
        .and_then(|c| c.primary.as_deref())
        .unwrap_or("divine")
        .to_ascii_lowercase();

    let rates = core.map(|c| &c.rates);

    let divine_per_primary = if primary == "divine" {
        1.0
    } else {
        rates.and_then(|r| r.get("divine").copied()).unwrap_or(0.0)
    };

    let exalted_per_primary = if primary == "exalted" {
        1.0
    } else {
        rates.and_then(|r| r.get("exalted").copied()).unwrap_or(0.0)
    };

    let chaos_per_primary = if primary == "chaos" {
        Some(1.0)
    } else {
        rates.and_then(|r| r.get("chaos").copied())
    };

    let exalted_per_divine = if primary == "divine" {
        rates.and_then(|r| r.get("exalted").copied())
    } else if divine_per_primary > 0.0 && exalted_per_primary > 0.0 {
        Some(exalted_per_primary / divine_per_primary)
    } else {
        None
    };

    let chaos_per_divine = if primary == "divine" {
        chaos_per_primary
    } else if divine_per_primary > 0.0 {
        chaos_per_primary.map(|c| c / divine_per_primary)
    } else {
        None
    };

    let mut prices = HashMap::new();
    for line in payload.lines {
        let Some(id) = line.id else { continue };
        let Some(name) = id_to_name.get(&id) else {
            continue;
        };
        let key = normalize_name_key(name);
        if key.is_empty() {
            continue;
        }

        let entry = match line.primary_value {
            Some(pv) => NinjaPrice {
                name: name.clone(),
                category: category.to_owned(),
                divine_value: pv * divine_per_primary,
                exalted_value: pv * exalted_per_primary,
                chaos_value: chaos_per_primary.map(|c| pv * c),
                primary_currency: primary.clone(),
                has_market_data: true,
            },
            None => NinjaPrice {
                name: name.clone(),
                category: category.to_owned(),
                divine_value: 0.0,
                exalted_value: 0.0,
                chaos_value: None,
                primary_currency: primary.clone(),
                has_market_data: false,
            },
        };
        prices.insert(key, entry);
    }

    Ok(ParsedOverview {
        prices,
        exalted_per_divine,
        chaos_per_divine,
    })
}

/// Fetches all `NINJA_EXCHANGE_CATEGORIES` concurrently for `league` and returns a merged [`NinjaSnapshot`].
///
/// Falls back to cached `{cache_dir}/poe_ninja/{league_slug}.json` if fresh or if network fails.
pub async fn fetch_ninja_snapshot(
    http: &reqwest::Client,
    cache_dir: &Path,
    league: &str,
    force_refresh: bool,
) -> Result<NinjaSnapshot, TradeError> {
    let ninja_dir = cache_dir.join("poe_ninja");
    tokio::fs::create_dir_all(&ninja_dir).await?;
    let league_slug = league
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let cache_path = ninja_dir.join(format!("{league_slug}.json"));

    if !force_refresh
        && is_fresh(&cache_path, NINJA_CACHE_TTL)
        && let Ok(raw) = tokio::fs::read_to_string(&cache_path).await
        && let Ok(snapshot) = serde_json::from_str::<NinjaSnapshot>(&raw)
        && !snapshot.prices.is_empty()
    {
        debug!(
            league,
            count = snapshot.prices.len(),
            "Using cached poe.ninja snapshot"
        );
        return Ok(snapshot);
    }

    let mut handles = Vec::with_capacity(NINJA_EXCHANGE_CATEGORIES.len());
    let encoded_league =
        url::form_urlencoded::byte_serialize(league.as_bytes()).collect::<String>();
    let web_slug = league.replace(' ', "").to_ascii_lowercase();

    for &category in NINJA_EXCHANGE_CATEGORIES {
        let client = http.clone();
        let url = format!(
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={encoded_league}&type={category}"
        );
        let referer = format!(
            "https://poe.ninja/poe2/economy/{web_slug}/{}",
            category.to_ascii_lowercase()
        );
        handles.push(tokio::spawn(async move {
            fetch_single_category(&client, &url, &referer, category).await
        }));
    }

    let mut merged = NinjaSnapshot {
        league: league.to_owned(),
        fetched_at: Some(Utc::now()),
        prices: HashMap::new(),
        exalted_per_divine: None,
        chaos_per_divine: None,
    };

    for handle in handles {
        match handle.await {
            Ok(Ok(overview)) => {
                if merged.exalted_per_divine.is_none() {
                    merged.exalted_per_divine = overview.exalted_per_divine;
                }
                if merged.chaos_per_divine.is_none() {
                    merged.chaos_per_divine = overview.chaos_per_divine;
                }
                for (k, v) in overview.prices {
                    merged.prices.insert(k, v);
                }
            }
            Ok(Err(err)) => {
                debug!(error = %err, "poe.ninja category request failed");
            }
            Err(err) => {
                warn!(error = %err, "poe.ninja category task panicked");
            }
        }
    }

    if merged.prices.is_empty() {
        if let Ok(raw) = tokio::fs::read_to_string(&cache_path).await
            && let Ok(cached) = serde_json::from_str::<NinjaSnapshot>(&raw)
            && !cached.prices.is_empty()
        {
            warn!(
                league,
                "poe.ninja returned 0 items; falling back to stale disk cache"
            );
            return Ok(cached);
        }
        return Err(TradeError::InvalidResponse(format!(
            "poe.ninja returned 0 prices for league '{league}'"
        )));
    }

    if let Ok(serialized) = serde_json::to_string(&merged) {
        let _ = tokio::fs::write(&cache_path, serialized).await;
    }

    info!(
        league,
        items = merged.prices.len(),
        ex_per_div = ?merged.exalted_per_divine,
        "Refreshed poe.ninja/poe2 economy snapshot"
    );

    Ok(merged)
}

async fn fetch_single_category(
    http: &reqwest::Client,
    url: &str,
    referer: &str,
    category: &str,
) -> Result<ParsedOverview, TradeError> {
    let resp = http
        .get(url)
        .header(reqwest::header::REFERER, referer)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(TradeError::InvalidResponse(format!(
            "poe.ninja {category} HTTP {}",
            resp.status()
        )));
    }

    let body = resp.text().await?;
    parse_overview_json(&body, category)
}

fn is_fresh(path: &Path, ttl: Duration) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|elapsed| elapsed < ttl)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{ItemFlags, Locale};

    #[test]
    fn parses_softcore_divine_primary_and_null_market_data() {
        let raw = r#"{
            "core": {
                "primary": "divine",
                "rates": { "exalted": 120.0, "chaos": 45.0 }
            },
            "items": [
                {"id": "exalted", "name": "Exalted Orb"},
                {"id": "mirror", "name": "Mirror of Kalandra"},
                {"id": "unlisted", "name": "Rare Experimental Rune"}
            ],
            "lines": [
                {"id": "exalted", "primaryValue": 0.008333333},
                {"id": "mirror", "primaryValue": 450.0},
                {"id": "unlisted", "primaryValue": null}
            ]
        }"#;

        let parsed = parse_overview_json(raw, "Currency").expect("parse softcore overview");
        assert_eq!(parsed.exalted_per_divine, Some(120.0));
        assert_eq!(parsed.chaos_per_divine, Some(45.0));

        let mirror = &parsed.prices["mirror of kalandra"];
        assert!(mirror.has_market_data);
        assert_eq!(mirror.divine_value, 450.0);
        assert_eq!(mirror.exalted_value, 54000.0);

        let unlisted = &parsed.prices["rare experimental rune"];
        assert!(!unlisted.has_market_data);
        assert_eq!(unlisted.formatted_price(), "No market data");
    }

    #[test]
    fn parses_hardcore_exalted_primary_correctly() {
        let raw = r#"{
            "core": {
                "primary": "exalted",
                "rates": { "divine": 0.025, "chaos": 2.5 }
            },
            "items": [
                {"id": "greater-iron-rune", "name": "Greater Iron Rune"}
            ],
            "lines": [
                {"id": "greater-iron-rune", "primaryValue": 4.0}
            ]
        }"#;

        let parsed = parse_overview_json(raw, "Runes").expect("parse hardcore overview");
        // 1 primary (exalted) = 0.025 divine -> 1 divine = 40 exalted
        assert!((parsed.exalted_per_divine.unwrap() - 40.0).abs() < 1e-6);

        let rune = &parsed.prices["greater iron rune"];
        assert_eq!(rune.primary_currency, "exalted");
        assert!((rune.exalted_value - 4.0).abs() < 1e-6);
        assert!((rune.divine_value - 0.1).abs() < 1e-6);
    }

    #[test]
    fn looks_up_ru_currency_and_exact_uncut_gem_level() {
        let mut snap = NinjaSnapshot {
            league: "Standard".to_owned(),
            fetched_at: Some(Utc::now()),
            prices: HashMap::new(),
            exalted_per_divine: Some(100.0),
            chaos_per_divine: Some(40.0),
        };
        snap.prices.insert(
            "divine orb".to_owned(),
            NinjaPrice {
                name: "Divine Orb".to_owned(),
                category: "Currency".to_owned(),
                divine_value: 1.0,
                exalted_value: 100.0,
                chaos_value: Some(40.0),
                primary_currency: "divine".to_owned(),
                has_market_data: true,
            },
        );
        snap.prices.insert(
            "uncut skill gem (level 19)".to_owned(),
            NinjaPrice {
                name: "Uncut Skill Gem (Level 19)".to_owned(),
                category: "UncutGems".to_owned(),
                divine_value: 0.15,
                exalted_value: 15.0,
                chaos_value: Some(6.0),
                primary_currency: "divine".to_owned(),
                has_market_data: true,
            },
        );

        let dicts = TradeDictionaries::empty(Locale::Ru);
        let ru_divine = Item {
            locale: Locale::Ru,
            rarity: ItemRarity::Currency,
            category: ItemCategory::Currency,
            item_class: "Валюта".to_owned(),
            name: None,
            base_type: "Божественная сфера".to_owned(),
            item_level: None,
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
            has_advanced_mod_desc: false,
            mods: Vec::new(),
            raw_text: String::new(),
        };
        let found_div = snap
            .lookup_item(&ru_divine, &dicts)
            .expect("lookup RU divine");
        assert_eq!(found_div.divine_value, 1.0);

        let ru_uncut = Item {
            locale: Locale::Ru,
            rarity: ItemRarity::Currency,
            category: ItemCategory::UncutSkillGem,
            item_class: "Неогранённые камни умений".to_owned(),
            name: None,
            base_type: "Неогранённый камень умений (уровень 19)".to_owned(),
            item_level: None,
            quality: None,
            quality_type: None,
            gem_level: Some(19),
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
            has_advanced_mod_desc: false,
            mods: Vec::new(),
            raw_text: String::new(),
        };
        let found_gem = snap
            .lookup_item(&ru_uncut, &dicts)
            .expect("lookup RU uncut gem");
        assert_eq!(found_gem.exalted_value, 15.0);
    }
}
