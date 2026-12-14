//! Loader and disk cache for official PoE 2 `/api/trade2/data/*` dictionaries
//! (`leagues`, `stats`, `items`, `static`, `filters`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use core_types::Locale;
use serde::Deserialize;
use tracing::{debug, info, warn};

use crate::TradeError;
use crate::rate_limiter::{AdaptiveRateLimiter, RateLimitBucket, parse_retry_after};

const LEAGUES_TTL: Duration = Duration::from_secs(60 * 60); // 1 hour
const DICT_TTL: Duration = Duration::from_secs(24 * 60 * 60); // 24 hours

/// Returns the official Path of Exile Trade web host for the given [`Locale`].
#[must_use]
pub const fn trade_host(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "https://www.pathofexile.com",
        Locale::Ru => "https://ru.pathofexile.com",
    }
}

/// Trade league metadata returned by `/api/trade2/data/leagues`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeLeague {
    pub id: String,
    pub text: String,
    pub realm: Option<String>,
}

/// Optional discrete choice under a Trade2 stat entry (e.g. `Allocates #` -> passive skill ID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeStatOption {
    pub id: u32,
    pub text: String,
}

/// Single modifier entry returned by `/api/trade2/data/stats`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeStatEntry {
    pub id: String,
    pub text: String,
    pub kind: String,
    pub options: Vec<TradeStatOption>,
}

/// Single static entry (currency, rune, fragment, omen, essence, etc.) from `/api/trade2/data/static`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeStaticEntry {
    pub id: String,
    pub text: String,
}

/// In-memory indexed dictionaries parsed from `/api/trade2/data/*`.
#[derive(Debug, Clone)]
pub struct TradeDictionaries {
    pub locale: Locale,
    pub leagues: Vec<TradeLeague>,
    pub stats_by_group: HashMap<String, Vec<TradeStatEntry>>,
    pub currency_labels: HashMap<String, String>,
    pub ru_to_en_names: HashMap<String, String>,
    pub(crate) exact_stats: HashMap<(String, String), Vec<usize>>,
    pub(crate) normalized_stats: HashMap<(String, String), Vec<usize>>,
}

impl Default for TradeDictionaries {
    fn default() -> Self {
        Self::empty(Locale::En)
    }
}

impl TradeDictionaries {
    /// Creates empty dictionaries populated only with built-in RU->EN currency fallbacks.
    #[must_use]
    pub fn empty(locale: Locale) -> Self {
        let mut dicts = Self {
            locale,
            leagues: Vec::new(),
            stats_by_group: HashMap::new(),
            currency_labels: HashMap::new(),
            ru_to_en_names: HashMap::new(),
            exact_stats: HashMap::new(),
            normalized_stats: HashMap::new(),
        };
        dicts.seed_builtin_translations();
        dicts
    }

    /// Parses dictionaries from raw JSON strings (useful for cache loading and offline tests).
    pub fn from_raw_json(
        locale: Locale,
        leagues_json: Option<&str>,
        stats_json: Option<&str>,
        static_json: Option<&str>,
        en_static_json: Option<&str>,
    ) -> Result<Self, TradeError> {
        let mut dicts = Self::empty(locale);

        if let Some(raw) = leagues_json {
            dicts.leagues = parse_leagues_json(raw)?;
        }
        if let Some(raw) = stats_json {
            dicts.stats_by_group = parse_stats_json(raw)?;
            dicts.rebuild_stat_indexes();
        }
        if let Some(raw) = static_json {
            let groups = parse_static_json(raw)?;
            for entries in groups.values() {
                for entry in entries {
                    dicts
                        .currency_labels
                        .insert(entry.id.clone(), entry.text.clone());
                }
            }

            if locale == Locale::Ru
                && let Some(en_raw) = en_static_json
            {
                let en_groups = parse_static_json(en_raw)?;
                let mut en_by_id: HashMap<&str, &str> = HashMap::new();
                for entries in en_groups.values() {
                    for e in entries {
                        en_by_id.insert(e.id.as_str(), e.text.as_str());
                    }
                }
                for entries in groups.values() {
                    for ru_entry in entries {
                        if let Some(&en_text) = en_by_id.get(ru_entry.id.as_str()) {
                            dicts
                                .ru_to_en_names
                                .insert(normalize_name_key(&ru_entry.text), en_text.to_owned());
                        }
                    }
                }
            }
        }

        Ok(dicts)
    }

    /// Translates a localized item/currency name to its canonical English `poe.ninja` key if known.
    #[must_use]
    pub fn translate_to_english(&self, name: &str) -> String {
        let key = normalize_name_key(name);
        if let Some(en) = self.ru_to_en_names.get(&key) {
            return en.clone();
        }
        name.trim().to_owned()
    }

    /// Returns total number of stat entries indexed across all Trade2 groups.
    #[must_use]
    pub fn total_stat_count(&self) -> usize {
        self.stats_by_group.values().map(Vec::len).sum()
    }

    /// Returns display name for a Trade2 currency id (e.g. `"divine"` -> `"Divine Orb"`).
    #[must_use]
    pub fn currency_label<'a>(&'a self, id: &'a str) -> &'a str {
        self.currency_labels
            .get(id)
            .map(String::as_str)
            .unwrap_or(id)
    }

    /// Rebuilds exact and normalized stat lookup tables after updating `stats_by_group`.
    pub fn rebuild_stat_indexes(&mut self) {
        self.exact_stats.clear();
        self.normalized_stats.clear();

        for (group, entries) in &self.stats_by_group {
            for (idx, entry) in entries.iter().enumerate() {
                let raw_trimmed = entry.text.trim();
                let stripped = strip_scope_suffix(raw_trimmed);

                self.exact_stats
                    .entry((group.clone(), raw_trimmed.to_owned()))
                    .or_default()
                    .push(idx);
                if stripped != raw_trimmed {
                    self.exact_stats
                        .entry((group.clone(), stripped.to_owned()))
                        .or_default()
                        .push(idx);
                }

                let norm = normalize_stat_text(stripped);
                self.normalized_stats
                    .entry((group.clone(), norm))
                    .or_default()
                    .push(idx);
            }
        }
    }

    fn seed_builtin_translations(&mut self) {
        const BUILTIN_RU_EN: &[(&str, &str)] = &[
            ("божественная сфера", "Divine Orb"),
            ("сфера возвышения", "Exalted Orb"),
            ("сфера хаоса", "Chaos Orb"),
            ("сфера алхимии", "Orb of Alchemy"),
            ("сфера царей", "Regal Orb"),
            ("сфера ваал", "Vaal Orb"),
            ("сфера перемен", "Orb of Augmentation"),
            ("сфера превращения", "Orb of Transmutation"),
            ("сфера удачи", "Orb of Chance"),
            ("сфера отмены", "Orb of Annulment"),
            ("зеркало каландры", "Mirror of Kalandra"),
            ("точильный камень", "Blacksmith's Whetstone"),
            ("деталь доспеха", "Armourer's Scrap"),
            ("призма камнереза", "Gemcutter's Prism"),
            ("стекольщицкая безделушка", "Glassblower's Bauble"),
            ("сфера златокузнеца", "Artificer's Orb"),
            ("сфера малого златокузнеца", "Lesser Jeweller's Orb"),
            ("сфера великого златокузнеца", "Greater Jeweller's Orb"),
            ("сфера совершенного златокузнеца", "Perfect Jeweller's Orb"),
            ("неогранённый камень умений", "Uncut Skill Gem"),
            ("неограненный камень умений", "Uncut Skill Gem"),
            ("неогранённый камень духа", "Uncut Spirit Gem"),
            ("неограненный камень духа", "Uncut Spirit Gem"),
            ("неогранённый камень поддержки", "Uncut Support Gem"),
            ("неограненный камень поддержки", "Uncut Support Gem"),
            ("малая железная руна", "Lesser Iron Rune"),
            ("железная руна", "Iron Rune"),
            ("великая железная руна", "Greater Iron Rune"),
            ("совершенная железная руна", "Perfect Iron Rune"),
            ("свиток мудрости", "Scroll of Wisdom"),
        ];

        for &(ru, en) in BUILTIN_RU_EN {
            self.ru_to_en_names
                .insert(normalize_name_key(ru), en.to_owned());
        }
    }
}

/// Strips trailing `(Local)` / `(Global)` scope markers used in Trade API stat descriptions.
#[must_use]
pub fn strip_scope_suffix(text: &str) -> &str {
    let trimmed = text.trim();
    for suffix in [
        "(Local)",
        "(Global)",
        "(локальный)",
        "(локальное)",
        "(глобальный)",
        "(глобальное)",
    ] {
        if let Some(rest) = trimmed.strip_suffix(suffix) {
            return rest.trim_end();
        }
    }
    trimmed
}

/// Normalizes stat template strings for matching across minor punctuation/whitespace differences.
#[must_use]
pub fn normalize_stat_text(text: &str) -> String {
    let trimmed = text.trim();
    let without_plus = trimmed.strip_prefix("+#").map_or(trimmed, |rest| rest);
    let rebuilt = if trimmed.starts_with("+#") {
        format!("#{without_plus}")
    } else {
        trimmed.to_owned()
    };

    rebuilt
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[must_use]
pub(crate) fn normalize_name_key(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Deserialize)]
struct LeaguesPayload {
    result: Vec<RawLeague>,
}

#[derive(Debug, Deserialize)]
struct RawLeague {
    id: String,
    text: String,
    #[serde(default)]
    realm: Option<String>,
}

/// Parses `/api/trade2/data/leagues` JSON payload.
pub fn parse_leagues_json(json: &str) -> Result<Vec<TradeLeague>, TradeError> {
    let payload: LeaguesPayload = serde_json::from_str(json)
        .map_err(|err| TradeError::InvalidResponse(format!("leagues JSON parse error: {err}")))?;
    Ok(payload
        .result
        .into_iter()
        .map(|l| TradeLeague {
            id: l.id,
            text: l.text,
            realm: l.realm,
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct StatsPayload {
    result: Vec<RawStatGroup>,
}

#[derive(Debug, Deserialize)]
struct RawStatGroup {
    id: String,
    entries: Vec<RawStatEntry>,
}

#[derive(Debug, Deserialize)]
struct RawStatEntry {
    id: String,
    text: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    option: Option<RawOptionWrapper>,
}

#[derive(Debug, Deserialize)]
struct RawOptionWrapper {
    #[serde(default)]
    options: Vec<RawOptionItem>,
}

#[derive(Debug, Deserialize)]
struct RawOptionItem {
    id: serde_json::Value,
    text: String,
}

/// Parses `/api/trade2/data/stats` JSON payload into group-indexed entries.
pub fn parse_stats_json(json: &str) -> Result<HashMap<String, Vec<TradeStatEntry>>, TradeError> {
    let payload: StatsPayload = serde_json::from_str(json)
        .map_err(|err| TradeError::InvalidResponse(format!("stats JSON parse error: {err}")))?;

    let mut by_group: HashMap<String, Vec<TradeStatEntry>> = HashMap::new();
    for group in payload.result {
        let mut entries = Vec::with_capacity(group.entries.len());
        for entry in group.entries {
            let kind = if entry.kind.is_empty() {
                group.id.clone()
            } else {
                entry.kind
            };
            let options = entry
                .option
                .map(|w| {
                    w.options
                        .into_iter()
                        .filter_map(|o| {
                            let id_u32 = match o.id {
                                serde_json::Value::Number(n) => {
                                    n.as_u64().and_then(|v| u32::try_from(v).ok())
                                }
                                serde_json::Value::String(s) => s.parse::<u32>().ok(),
                                _ => None,
                            }?;
                            Some(TradeStatOption {
                                id: id_u32,
                                text: o.text,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            entries.push(TradeStatEntry {
                id: entry.id,
                text: entry.text,
                kind,
                options,
            });
        }
        by_group.insert(group.id, entries);
    }

    Ok(by_group)
}

#[derive(Debug, Deserialize)]
struct StaticPayload {
    result: Vec<RawStaticGroup>,
}

#[derive(Debug, Deserialize)]
struct RawStaticGroup {
    id: String,
    entries: Vec<RawStaticEntry>,
}

#[derive(Debug, Deserialize)]
struct RawStaticEntry {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// Parses `/api/trade2/data/static` JSON payload.
pub fn parse_static_json(json: &str) -> Result<HashMap<String, Vec<TradeStaticEntry>>, TradeError> {
    let payload: StaticPayload = serde_json::from_str(json)
        .map_err(|err| TradeError::InvalidResponse(format!("static JSON parse error: {err}")))?;

    let mut groups = HashMap::new();
    for g in payload.result {
        let entries = g
            .entries
            .into_iter()
            .filter_map(|e| {
                Some(TradeStaticEntry {
                    id: e.id?,
                    text: e.text?,
                })
            })
            .collect();
        groups.insert(g.id, entries);
    }
    Ok(groups)
}

/// Loads `/api/trade2/data/{leagues,stats,items,static,filters}` with disk caching and stale fallback.
pub async fn load_dictionaries(
    http: &reqwest::Client,
    rate_limiter: &AdaptiveRateLimiter,
    cache_dir: &Path,
    locale: Locale,
) -> Result<TradeDictionaries, TradeError> {
    let host = trade_host(locale);
    let locale_dir = cache_dir.join("trade2").join(locale.code());
    tokio::fs::create_dir_all(&locale_dir).await?;

    let leagues_raw = fetch_cached_endpoint(
        http,
        rate_limiter,
        &format!("{host}/api/trade2/data/leagues"),
        &locale_dir.join("leagues.json"),
        LEAGUES_TTL,
    )
    .await
    .ok();

    let stats_raw = fetch_cached_endpoint(
        http,
        rate_limiter,
        &format!("{host}/api/trade2/data/stats"),
        &locale_dir.join("stats.json"),
        DICT_TTL,
    )
    .await?;

    let static_raw = fetch_cached_endpoint(
        http,
        rate_limiter,
        &format!("{host}/api/trade2/data/static"),
        &locale_dir.join("static.json"),
        DICT_TTL,
    )
    .await
    .ok();

    // Warm items and filters caches in the background or best-effort so offline tools can use them.
    for (endpoint, file_name) in [("items", "items.json"), ("filters", "filters.json")] {
        let _ = fetch_cached_endpoint(
            http,
            rate_limiter,
            &format!("{host}/api/trade2/data/{endpoint}"),
            &locale_dir.join(file_name),
            DICT_TTL,
        )
        .await;
    }

    let en_static_raw = if locale == Locale::Ru {
        let en_dir = cache_dir.join("trade2").join(Locale::En.code());
        let _ = tokio::fs::create_dir_all(&en_dir).await;
        fetch_cached_endpoint(
            http,
            rate_limiter,
            &format!("{}/api/trade2/data/static", trade_host(Locale::En)),
            &en_dir.join("static.json"),
            DICT_TTL,
        )
        .await
        .ok()
    } else {
        None
    };

    let dicts = TradeDictionaries::from_raw_json(
        locale,
        leagues_raw.as_deref(),
        Some(&stats_raw),
        static_raw.as_deref(),
        en_static_raw.as_deref(),
    )?;

    info!(
        locale = locale.code(),
        leagues = dicts.leagues.len(),
        stat_groups = dicts.stats_by_group.len(),
        currencies = dicts.currency_labels.len(),
        "Loaded Trade2 API dictionaries"
    );

    Ok(dicts)
}

async fn fetch_cached_endpoint(
    http: &reqwest::Client,
    rate_limiter: &AdaptiveRateLimiter,
    url: &str,
    cache_path: &PathBuf,
    ttl: Duration,
) -> Result<String, TradeError> {
    if is_cache_fresh(cache_path, ttl)
        && let Ok(cached) = tokio::fs::read_to_string(cache_path).await
        && !cached.is_empty()
    {
        debug!(path = %cache_path.display(), "Using fresh Trade2 cache");
        return Ok(cached);
    }

    match fetch_json_with_limits(http, rate_limiter, url).await {
        Ok(body) => {
            if let Err(err) = tokio::fs::write(cache_path, &body).await {
                warn!(path = %cache_path.display(), error = %err, "Failed to write Trade2 cache");
            }
            Ok(body)
        }
        Err(err) => {
            if let Ok(stale) = tokio::fs::read_to_string(cache_path).await
                && !stale.is_empty()
            {
                warn!(
                    path = %cache_path.display(),
                    error = %err,
                    "Network fetch failed; falling back to stale Trade2 cache"
                );
                return Ok(stale);
            }
            Err(err)
        }
    }
}

async fn fetch_json_with_limits(
    http: &reqwest::Client,
    rate_limiter: &AdaptiveRateLimiter,
    url: &str,
) -> Result<String, TradeError> {
    rate_limiter.acquire(RateLimitBucket::Data).await?;
    let resp = http
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await?;

    let status = resp.status();
    let headers = resp.headers().clone();
    rate_limiter.update_from_headers(RateLimitBucket::Data, &headers);

    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        rate_limiter.record_429(RateLimitBucket::Data, &headers);
        let retry_after_secs = parse_retry_after(&headers).unwrap_or(10);
        return Err(TradeError::RateLimited { retry_after_secs });
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err(TradeError::CloudflareOrForbidden);
    }
    if !status.is_success() {
        return Err(TradeError::InvalidResponse(format!(
            "GET {url} returned HTTP {status}"
        )));
    }

    Ok(resp.text().await?)
}

fn is_cache_fresh(path: &Path, ttl: Duration) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(elapsed) = SystemTime::now().duration_since(modified) else {
        return false;
    };
    elapsed < ttl
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_LEAGUES: &str = r#"{
        "result": [
            {"id": "Standard", "realm": "poe2", "text": "Standard"},
            {"id": "Rise of the Abyssal", "realm": "poe2", "text": "Rise of the Abyssal"}
        ]
    }"#;

    const SAMPLE_STATS: &str = r##"{
        "result": [
            {
                "id": "explicit",
                "label": "Explicit",
                "entries": [
                    {"id": "explicit.stat_3299347043", "text": "# к максимуму здоровья", "type": "explicit"},
                    {"id": "explicit.stat_1509134228", "text": "#% увеличение физического урона (Local)", "type": "explicit"}
                ]
            },
            {
                "id": "enchant",
                "label": "Enchant",
                "entries": [
                    {
                        "id": "enchant.stat_2954116742",
                        "text": "Allocates #",
                        "type": "enchant",
                        "option": {"options": [{"id": 12345, "text": "Cooked"}]}
                    }
                ]
            }
        ]
    }"##;

    const SAMPLE_STATIC_RU: &str = r#"{
        "result": [
            {
                "id": "Currency",
                "entries": [
                    {"id": "divine", "text": "Божественная сфера"},
                    {"id": "exalted", "text": "Сфера возвышения"}
                ]
            }
        ]
    }"#;

    const SAMPLE_STATIC_EN: &str = r#"{
        "result": [
            {
                "id": "Currency",
                "entries": [
                    {"id": "divine", "text": "Divine Orb"},
                    {"id": "exalted", "text": "Exalted Orb"}
                ]
            }
        ]
    }"#;

    #[test]
    fn parses_leagues_stats_static_and_ru_to_en_join() {
        let dicts = TradeDictionaries::from_raw_json(
            Locale::Ru,
            Some(SAMPLE_LEAGUES),
            Some(SAMPLE_STATS),
            Some(SAMPLE_STATIC_RU),
            Some(SAMPLE_STATIC_EN),
        )
        .expect("parse sample dictionaries");

        assert_eq!(dicts.leagues.len(), 2);
        assert_eq!(dicts.leagues[1].id, "Rise of the Abyssal");

        assert_eq!(
            dicts.stats_by_group["explicit"][0].id,
            "explicit.stat_3299347043"
        );
        assert_eq!(dicts.stats_by_group["enchant"][0].options[0].id, 12345);
        assert_eq!(dicts.stats_by_group["enchant"][0].options[0].text, "Cooked");

        assert_eq!(
            dicts.translate_to_english("Божественная сфера"),
            "Divine Orb"
        );
        assert_eq!(
            dicts.translate_to_english("Сфера возвышения"),
            "Exalted Orb"
        );
        assert_eq!(dicts.currency_label("divine"), "Божественная сфера");
    }
}
