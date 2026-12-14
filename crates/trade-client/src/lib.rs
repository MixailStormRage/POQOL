//! Path of Exile 2 Trade API client, static data cache, `poe.ninja/poe2` economy snapshot,
//! Happy Eyeballs DNS/TCP race resolver, adaptive rate limiter, stat matcher, and query builder.

pub mod data_cache;
pub mod error;
pub mod happy_eyeballs;
pub mod poe_ninja;
pub mod query_builder;
pub mod rate_limiter;
pub mod stat_matcher;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use core_types::{
    ListedItemDetails, ListedItemProperty, ListingStatus, Locale, PriceListing, TradeSearchOutcome,
};
use serde::Deserialize;
use serde_json::Value;
use tracing::{debug, info, warn};

use crate::data_cache::{TradeDictionaries, trade_host};
use crate::happy_eyeballs::CachingHappyEyeballsResolver;
use crate::poe_ninja::{NinjaSnapshot, fetch_ninja_snapshot};
use crate::query_builder::build_browser_trade_url;
use crate::rate_limiter::{AdaptiveRateLimiter, RateLimitBucket, parse_retry_after};

pub use error::TradeError;

const QUERY_CACHE_TTL: Duration = Duration::from_secs(45);

/// Client facade for querying PoE 2 Trade API and `poe.ninja/poe2`.
#[derive(Debug, Clone)]
pub struct TradeClient {
    cache_dir: PathBuf,
    http: reqwest::Client,
    rate_limiter: Arc<AdaptiveRateLimiter>,
    dictionaries: Arc<RwLock<HashMap<Locale, Arc<TradeDictionaries>>>>,
    ninja: Arc<RwLock<NinjaSnapshot>>,
    query_cache: Arc<RwLock<HashMap<String, (Instant, TradeSearchOutcome)>>>,
}

impl TradeClient {
    /// Creates a new `TradeClient` configured with `HappyEyeballsResolver`, 10s connect timeout,
    /// 15s request timeout, and the given compliant `User-Agent`.
    pub fn new(cache_dir: PathBuf, user_agent: impl Into<String>) -> Result<Self, TradeError> {
        let resolver = CachingHappyEyeballsResolver::new();
        let http = reqwest::Client::builder()
            .user_agent(user_agent.into())
            .dns_resolver(resolver)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(15))
            .build()?;

        let rate_limiter = Arc::new(AdaptiveRateLimiter::with_persistence(
            cache_dir.join("rate_limit_state.json"),
        ));

        Ok(Self {
            cache_dir,
            http,
            rate_limiter,
            dictionaries: Arc::new(RwLock::new(HashMap::new())),
            ninja: Arc::new(RwLock::new(NinjaSnapshot::default())),
            query_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Returns the disk cache directory configured for this client.
    #[must_use]
    pub fn cache_dir(&self) -> &PathBuf {
        &self.cache_dir
    }

    /// Returns a reference to the underlying `reqwest::Client`.
    #[must_use]
    pub fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    /// Returns a reference to the adaptive Trade2 API rate limiter.
    #[must_use]
    pub fn rate_limiter(&self) -> &AdaptiveRateLimiter {
        &self.rate_limiter
    }

    /// Loads Trade2 dictionaries for `locale` (using memory + disk cache) and stores them.
    pub async fn load_dictionaries(
        &self,
        locale: Locale,
    ) -> Result<Arc<TradeDictionaries>, TradeError> {
        let dicts =
            data_cache::load_dictionaries(&self.http, &self.rate_limiter, &self.cache_dir, locale)
                .await?;
        let arc = Arc::new(dicts);
        if let Ok(mut guard) = self.dictionaries.write() {
            guard.insert(locale, Arc::clone(&arc));
        }
        Ok(arc)
    }

    /// Returns currently cached dictionaries for `locale`, or built-in empty fallbacks.
    #[must_use]
    pub fn dictionaries_cached(&self, locale: Locale) -> Arc<TradeDictionaries> {
        if let Ok(guard) = self.dictionaries.read()
            && let Some(dicts) = guard.get(&locale)
        {
            return Arc::clone(dicts);
        }
        Arc::new(TradeDictionaries::empty(locale))
    }

    /// Refreshes the `poe.ninja/poe2` economy snapshot for `league`.
    ///
    /// Returns the number of priced items in the updated snapshot. Existing non-empty snapshots
    /// are never overwritten if fetching fails.
    pub async fn refresh_ninja(&self, league: &str, force: bool) -> Result<usize, TradeError> {
        let snapshot = fetch_ninja_snapshot(&self.http, &self.cache_dir, league, force).await?;
        let count = snapshot.prices.len();
        if count > 0
            && let Ok(mut guard) = self.ninja.write()
        {
            *guard = snapshot;
        }
        Ok(count)
    }

    /// Returns a cloned copy of the latest atomic `poe.ninja/poe2` snapshot.
    #[must_use]
    pub fn ninja_snapshot(&self) -> NinjaSnapshot {
        self.ninja.read().map(|g| g.clone()).unwrap_or_default()
    }

    /// Executes a PoE 2 Trade API `search` + `fetch` pipeline and returns grouped listings,
    /// hitting a short-lived 45s in-memory query cache for identical repeated searches.
    pub async fn search_and_fetch(
        &self,
        locale: Locale,
        league: &str,
        query_json: &Value,
        max_listings: usize,
    ) -> Result<TradeSearchOutcome, TradeError> {
        self.search_and_fetch_with_options(locale, league, query_json, max_listings, false)
            .await
    }

    /// Executes a PoE 2 Trade API `search` + `fetch` pipeline with explicit cache control.
    pub async fn search_and_fetch_with_options(
        &self,
        locale: Locale,
        league: &str,
        query_json: &Value,
        max_listings: usize,
        bypass_cache: bool,
    ) -> Result<TradeSearchOutcome, TradeError> {
        let max_fetch = max_listings.clamp(1, 20);
        let cache_key = format!("{}|{}|{}", locale.code(), league, query_json);

        if !bypass_cache
            && let Ok(guard) = self.query_cache.read()
            && let Some((ts, cached)) = guard.get(&cache_key)
            && ts.elapsed() < QUERY_CACHE_TTL
            && cached.fetched_count >= max_fetch.min(cached.all_result_ids.len())
        {
            debug!(%league, query_id = %cached.query_id, "Serving Trade2 search from 45s cache");
            return Ok(cached.clone());
        }

        let fetch_chunks = max_fetch.div_ceil(10);
        self.rate_limiter.prevent_queue_creation(&[
            (RateLimitBucket::Search, 1),
            (RateLimitBucket::Fetch, fetch_chunks),
        ])?;

        let host = trade_host(locale);
        let mut search_url = url::Url::parse(host)
            .map_err(|e| TradeError::InvalidResponse(format!("invalid host URL: {e}")))?;
        if let Ok(mut segments) = search_url.path_segments_mut() {
            segments.extend(["api", "trade2", "search", "poe2", league]);
        }

        self.rate_limiter.acquire(RateLimitBucket::Search).await?;
        let search_resp = self
            .http
            .post(search_url)
            .header(reqwest::header::ACCEPT, "application/json")
            .json(query_json)
            .send()
            .await?;

        let search_status = search_resp.status();
        let search_headers = search_resp.headers().clone();
        self.rate_limiter
            .update_from_headers(RateLimitBucket::Search, &search_headers);

        if search_status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.rate_limiter
                .record_429(RateLimitBucket::Search, &search_headers);
            return Err(TradeError::RateLimited {
                retry_after_secs: parse_retry_after(&search_headers).unwrap_or(10),
            });
        }
        if search_status == reqwest::StatusCode::FORBIDDEN {
            return Err(TradeError::CloudflareOrForbidden);
        }

        let search_body = search_resp.text().await?;
        if let Some(err) = parse_api_error(&search_body) {
            return Err(err);
        }
        if !search_status.is_success() {
            return Err(TradeError::InvalidResponse(format!(
                "Trade search returned HTTP {search_status}"
            )));
        }

        let search: SearchResponse = serde_json::from_str(&search_body).map_err(|err| {
            TradeError::InvalidResponse(format!("invalid Trade search JSON: {err}"))
        })?;

        let trade_url = build_browser_trade_url(locale, league, Some(&search.id), query_json);
        let all_result_ids: Vec<String> = search.result.iter().take(40).cloned().collect();
        let initial_ids: Vec<&str> = all_result_ids
            .iter()
            .take(max_fetch)
            .map(String::as_str)
            .collect();
        let fetched_count = initial_ids.len();

        let mut raw_listings = Vec::new();
        let snapshot = self.ninja_snapshot();
        let now = Utc::now();

        for chunk in initial_ids.chunks(10) {
            if chunk.is_empty() {
                continue;
            }
            let mut chunk_listings = self
                .fetch_chunk(host, &search.id, chunk, &snapshot, now)
                .await?;
            raw_listings.append(&mut chunk_listings);
        }

        let listings = group_consecutive_listings(raw_listings);
        let median_summary = compute_median_summary(&listings);

        info!(
            query_id = %search.id,
            total = search.total,
            fetched = fetched_count,
            returned = listings.len(),
            "Completed PoE 2 Trade API search"
        );

        let outcome = TradeSearchOutcome {
            query_id: search.id,
            total: search.total,
            listings,
            trade_url,
            median_summary,
            all_result_ids,
            fetched_count,
        };

        if let Ok(mut guard) = self.query_cache.write() {
            guard.retain(|_, (ts, _)| ts.elapsed() < QUERY_CACHE_TTL);
            if guard.len() >= 16 {
                guard.clear();
            }
            guard.insert(cache_key, (Instant::now(), outcome.clone()));
        }

        Ok(outcome)
    }

    /// Fetches the next batch (up to 10) of listing IDs for an already executed `query_id`
    /// without re-consuming the `Search` rate-limit bucket.
    pub async fn fetch_more_listings(
        &self,
        locale: Locale,
        query_id: &str,
        ids: &[String],
    ) -> Result<Vec<PriceListing>, TradeError> {
        let chunk: Vec<&str> = ids.iter().take(10).map(String::as_str).collect();
        if chunk.is_empty() {
            return Ok(Vec::new());
        }

        self.rate_limiter
            .prevent_queue_creation(&[(RateLimitBucket::Fetch, 1)])?;
        let host = trade_host(locale);
        let snapshot = self.ninja_snapshot();
        self.fetch_chunk(host, query_id, &chunk, &snapshot, Utc::now())
            .await
    }

    async fn fetch_chunk(
        &self,
        host: &str,
        query_id: &str,
        chunk: &[&str],
        snapshot: &NinjaSnapshot,
        now: DateTime<Utc>,
    ) -> Result<Vec<PriceListing>, TradeError> {
        self.rate_limiter.acquire(RateLimitBucket::Fetch).await?;

        let joined_ids = chunk.join(",");
        let encoded_query =
            url::form_urlencoded::byte_serialize(query_id.as_bytes()).collect::<String>();
        let fetch_url =
            format!("{host}/api/trade2/fetch/{joined_ids}?query={encoded_query}&realm=poe2");

        let fetch_resp = self
            .http
            .get(&fetch_url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await?;

        let fetch_status = fetch_resp.status();
        let fetch_headers = fetch_resp.headers().clone();
        self.rate_limiter
            .update_from_headers(RateLimitBucket::Fetch, &fetch_headers);

        if fetch_status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.rate_limiter
                .record_429(RateLimitBucket::Fetch, &fetch_headers);
            return Err(TradeError::RateLimited {
                retry_after_secs: parse_retry_after(&fetch_headers).unwrap_or(10),
            });
        }
        if fetch_status == reqwest::StatusCode::FORBIDDEN {
            return Err(TradeError::CloudflareOrForbidden);
        }

        let fetch_body = fetch_resp.text().await?;
        if let Some(err) = parse_api_error(&fetch_body) {
            return Err(err);
        }
        if !fetch_status.is_success() {
            return Err(TradeError::InvalidResponse(format!(
                "Trade fetch returned HTTP {fetch_status}"
            )));
        }

        parse_fetch_listings(&fetch_body, snapshot, now)
    }
}

#[derive(Debug, Deserialize)]
struct ApiErrorEnvelope {
    error: ApiErrorBody,
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

fn parse_api_error(body: &str) -> Option<TradeError> {
    let env: ApiErrorEnvelope = serde_json::from_str(body).ok()?;
    Some(TradeError::ApiError {
        code: env.error.code,
        message: env.error.message,
    })
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: u64,
}

#[derive(Debug, Deserialize)]
struct FetchResponse {
    result: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct RawFetchEntry {
    id: String,
    #[serde(default)]
    gone: bool,
    item: RawFetchItem,
    listing: RawFetchListing,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawFetchMod {
    Text(String),
    Structured(RawStructuredMod),
    Other(#[allow(dead_code)] Value),
}

#[derive(Debug, Deserialize)]
struct RawStructuredMod {
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    flags: Option<RawModFlags>,
}

#[derive(Debug, Default, Deserialize)]
struct RawModFlags {
    #[serde(default)]
    fractured: bool,
    #[serde(default)]
    desecrated: bool,
    #[serde(default)]
    crafted: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawOnlineField {
    State(RawOnlineState),
    Flag(bool),
    Other(#[allow(dead_code)] Value),
}

#[derive(Debug, Deserialize)]
struct RawFetchItem {
    #[serde(default)]
    name: Option<String>,
    #[serde(rename = "typeLine", default)]
    type_line: Option<String>,
    #[serde(rename = "baseType", default)]
    base_type: Option<String>,
    #[serde(rename = "frameType", default)]
    frame_type: u8,
    #[serde(default = "default_true")]
    identified: bool,
    #[serde(default)]
    ilvl: Option<u32>,
    #[serde(default)]
    corrupted: bool,
    #[serde(default)]
    fractured: bool,
    #[serde(default)]
    desecrated: bool,
    #[serde(rename = "stackSize", default)]
    stack_size: Option<u32>,
    #[serde(default)]
    sockets: Vec<Value>,
    #[serde(default)]
    properties: Vec<RawFetchProperty>,
    #[serde(rename = "grantedSkills", default)]
    granted_skills: Vec<RawFetchProperty>,
    #[serde(default)]
    requirements: Vec<RawFetchProperty>,
    #[serde(rename = "enchantMods", default)]
    enchant_mods: Vec<RawFetchMod>,
    #[serde(rename = "runeMods", default)]
    rune_mods: Vec<RawFetchMod>,
    #[serde(rename = "implicitMods", default)]
    implicit_mods: Vec<RawFetchMod>,
    #[serde(rename = "fracturedMods", default)]
    fractured_mods: Vec<RawFetchMod>,
    #[serde(rename = "explicitMods", default)]
    explicit_mods: Vec<RawFetchMod>,
    #[serde(rename = "desecratedMods", default)]
    desecrated_mods: Vec<RawFetchMod>,
    #[serde(rename = "craftedMods", default)]
    crafted_mods: Vec<RawFetchMod>,
    #[serde(default)]
    extended: Option<RawFetchExtended>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawFetchProperty {
    #[serde(default)]
    r#type: Option<u32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    values: Vec<Value>,
    #[serde(rename = "displayMode", default)]
    display_mode: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct RawFetchExtended {
    #[serde(default)]
    dps: Option<f64>,
    #[serde(default)]
    pdps: Option<f64>,
    #[serde(default)]
    edps: Option<f64>,
    #[serde(default)]
    ar: Option<f64>,
    #[serde(default)]
    ev: Option<f64>,
    #[serde(default)]
    es: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RawFetchListing {
    #[serde(default)]
    indexed: Option<String>,
    #[serde(default)]
    fee: Option<u64>,
    #[serde(default)]
    price: Option<RawListingPrice>,
    account: RawListingAccount,
}

#[derive(Debug, Deserialize)]
struct RawListingPrice {
    #[serde(default)]
    amount: Option<f64>,
    #[serde(default)]
    currency: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawListingAccount {
    #[serde(default)]
    name: Option<String>,
    #[serde(rename = "lastCharacterName", default)]
    last_character_name: Option<String>,
    #[serde(default)]
    online: Option<RawOnlineField>,
}

#[derive(Debug, Deserialize)]
struct RawOnlineState {
    #[serde(default)]
    status: Option<String>,
}

/// Parses a `/api/trade2/fetch/...` JSON payload into normalized [`PriceListing`] entries.
pub fn parse_fetch_listings(
    json: &str,
    snapshot: &NinjaSnapshot,
    now: DateTime<Utc>,
) -> Result<Vec<PriceListing>, TradeError> {
    let payload: FetchResponse = serde_json::from_str(json)
        .map_err(|err| TradeError::InvalidResponse(format!("invalid Trade fetch JSON: {err}")))?;

    let mut out = Vec::with_capacity(payload.result.len());
    for raw_entry in payload.result {
        if raw_entry.is_null() {
            continue;
        }
        let entry: RawFetchEntry = match serde_json::from_value(raw_entry) {
            Ok(parsed) => parsed,
            Err(err) => {
                warn!(error = %err, "Skipping malformed Trade2 fetch entry");
                continue;
            }
        };
        if entry.gone {
            continue;
        }

        let (price_amount, price_currency) = match entry.listing.price {
            Some(p) => (
                p.amount.unwrap_or(0.0),
                p.currency
                    .filter(|c| !c.is_empty())
                    .unwrap_or_else(|| "no price".to_owned()),
            ),
            None => (0.0, "no price".to_owned()),
        };

        let (normalized_divine, normalized_exalted) =
            snapshot.normalize_listing_price(price_amount, &price_currency);

        let status = if entry.listing.fee.is_some() {
            ListingStatus::InstantBuyout
        } else {
            match entry.listing.account.online {
                Some(RawOnlineField::State(ref st)) => {
                    if st.status.as_deref() == Some("afk") {
                        ListingStatus::Afk
                    } else {
                        ListingStatus::Online
                    }
                }
                Some(RawOnlineField::Flag(true)) => ListingStatus::Online,
                None | Some(RawOnlineField::Flag(false)) | Some(RawOnlineField::Other(_)) => {
                    ListingStatus::Offline
                }
            }
        };

        let quality = extract_quality_from_properties(&entry.item.properties);
        let item_level = entry
            .item
            .ilvl
            .or_else(|| extract_ilvl_from_properties(&entry.item.properties));
        let indexed_at = entry.listing.indexed.unwrap_or_default();
        let relative_time = format_relative_time(&indexed_at, now);
        let details = build_listed_item_details(&entry.item);

        out.push(PriceListing {
            id: entry.id,
            price_amount,
            price_currency,
            normalized_divine,
            normalized_exalted,
            seller_account: entry.listing.account.name.unwrap_or_default(),
            seller_ign: entry
                .listing
                .account
                .last_character_name
                .unwrap_or_default(),
            status,
            indexed_at,
            relative_time,
            item_level,
            quality,
            corrupted: entry.item.corrupted,
            stack_size: entry.item.stack_size,
            listed_count: 1,
            details: Some(details),
        });
    }

    debug!(count = out.len(), "Parsed Trade2 fetch listings");
    Ok(out)
}

fn clean_trade_markup(raw: &str) -> String {
    let mut s = raw.trim().to_owned();
    while s.starts_with("<<")
        && let Some(end) = s.find(">>")
    {
        s = s[end + 2..].trim_start().to_owned();
    }

    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(']') {
            let inner = &after_open[..close];
            if let Some((_, display)) = inner.split_once('|') {
                out.push_str(display);
            } else {
                out.push_str(inner);
            }
            rest = &after_open[close + 1..];
        } else {
            out.push('[');
            rest = after_open;
            break;
        }
    }
    out.push_str(rest);
    out.replace('\r', "").replace('\n', " ")
}

fn extract_mod_text(m: &RawFetchMod) -> Option<String> {
    let raw = match m {
        RawFetchMod::Text(s) => s.as_str(),
        RawFetchMod::Structured(st) => st.description.as_deref()?,
        RawFetchMod::Other(_) => return None,
    };
    let cleaned = clean_trade_markup(raw);
    (!cleaned.is_empty()).then_some(cleaned)
}

fn clean_mod_list(raw: &[RawFetchMod]) -> Vec<String> {
    raw.iter().filter_map(extract_mod_text).collect()
}

fn format_fetch_property(prop: &RawFetchProperty) -> Option<ListedItemProperty> {
    let mut name = clean_trade_markup(prop.name.as_deref().unwrap_or(""));
    let mut rendered_vals = Vec::with_capacity(prop.values.len());
    let mut any_aug = false;

    for val_entry in &prop.values {
        let Some(pair) = val_entry.as_array() else {
            continue;
        };
        let Some(first) = pair.first() else {
            continue;
        };
        let text = match first {
            Value::String(s) => clean_trade_markup(s),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        if !text.is_empty() {
            rendered_vals.push(text);
        }
        if pair.get(1).and_then(Value::as_u64).unwrap_or(0) != 0 {
            any_aug = true;
        }
    }

    if prop.display_mode == Some(3) && name.contains("{0}") {
        for (idx, val) in rendered_vals.iter().enumerate() {
            name = name.replace(&format!("{{{idx}}}"), val);
        }
        return (!name.is_empty()).then_some(ListedItemProperty {
            name,
            value: String::new(),
            augmented: any_aug,
        });
    }

    let value = rendered_vals.join(", ");
    if name.is_empty() && value.is_empty() {
        return None;
    }

    Some(ListedItemProperty {
        name,
        value,
        augmented: any_aug,
    })
}

fn build_listed_item_details(item: &RawFetchItem) -> ListedItemDetails {
    let properties = item
        .properties
        .iter()
        .chain(item.granted_skills.iter())
        .filter_map(format_fetch_property)
        .collect();

    let requirements = item
        .requirements
        .iter()
        .filter_map(|req| {
            let p = format_fetch_property(req)?;
            if p.value.is_empty() {
                Some(p.name)
            } else if p.name.is_empty() {
                Some(p.value)
            } else {
                Some(format!("{} {}", p.name, p.value))
            }
        })
        .collect();

    let round_u32 = |v: Option<f64>| -> Option<u32> {
        v.filter(|x| x.is_finite() && *x > 0.0)
            .map(|x| x.round() as u32)
    };

    let (dps, pdps, edps, armour, evasion, energy_shield) = match item.extended {
        Some(ref ext) => (
            ext.dps.filter(|v| v.is_finite() && *v > 0.0),
            ext.pdps.filter(|v| v.is_finite() && *v > 0.0),
            ext.edps.filter(|v| v.is_finite() && *v > 0.0),
            round_u32(ext.ar),
            round_u32(ext.ev),
            round_u32(ext.es),
        ),
        None => (None, None, None, None, None, None),
    };

    let mut fractured_mods = clean_mod_list(&item.fractured_mods);
    let mut desecrated_mods = clean_mod_list(&item.desecrated_mods);
    let mut crafted_mods = clean_mod_list(&item.crafted_mods);
    let mut explicit_mods = Vec::new();

    for m in &item.explicit_mods {
        let Some(text) = extract_mod_text(m) else {
            continue;
        };
        if let RawFetchMod::Structured(st) = m {
            let domain = st.domain.as_deref().unwrap_or("");
            let flags = st.flags.as_ref();
            let is_fractured = domain == "fractured" || flags.is_some_and(|f| f.fractured);
            let is_desecrated = domain == "desecrated" || flags.is_some_and(|f| f.desecrated);
            let is_crafted = domain == "crafted" || flags.is_some_and(|f| f.crafted);

            if is_fractured {
                if !fractured_mods.contains(&text) {
                    fractured_mods.push(text);
                }
                continue;
            }
            if is_desecrated {
                if !desecrated_mods.contains(&text) {
                    desecrated_mods.push(text);
                }
                continue;
            }
            if is_crafted {
                if !crafted_mods.contains(&text) {
                    crafted_mods.push(text);
                }
                continue;
            }
        }
        explicit_mods.push(text);
    }

    ListedItemDetails {
        name: clean_trade_markup(item.name.as_deref().unwrap_or("")),
        type_line: clean_trade_markup(item.type_line.as_deref().unwrap_or("")),
        base_type: clean_trade_markup(item.base_type.as_deref().unwrap_or("")),
        frame_type: item.frame_type,
        identified: item.identified,
        corrupted: item.corrupted,
        fractured: item.fractured || !fractured_mods.is_empty(),
        desecrated: item.desecrated || !desecrated_mods.is_empty(),
        sockets_count: item.sockets.len() as u32,
        properties,
        requirements,
        enchant_mods: clean_mod_list(&item.enchant_mods),
        rune_mods: clean_mod_list(&item.rune_mods),
        implicit_mods: clean_mod_list(&item.implicit_mods),
        fractured_mods,
        explicit_mods,
        desecrated_mods,
        crafted_mods,
        dps,
        pdps,
        edps,
        armour,
        evasion,
        energy_shield,
        note: item
            .note
            .as_deref()
            .map(clean_trade_markup)
            .filter(|s| !s.is_empty()),
    }
}

fn items_have_same_gear_signature(a: &PriceListing, b: &PriceListing) -> bool {
    if a.stack_size.is_some() || b.stack_size.is_some() {
        return true;
    }
    if a.item_level != b.item_level || a.corrupted != b.corrupted {
        return false;
    }
    match (&a.details, &b.details) {
        (Some(da), Some(db)) => {
            da.name == db.name
                && da.type_line == db.type_line
                && da.explicit_mods == db.explicit_mods
                && da.implicit_mods == db.implicit_mods
                && da.fractured_mods == db.fractured_mods
                && da.rune_mods == db.rune_mods
                && da.desecrated_mods == db.desecrated_mods
        }
        (None, None) => true,
        _ => false,
    }
}

fn extract_quality_from_properties(props: &[RawFetchProperty]) -> Option<u32> {
    for prop in props {
        let name = prop.name.as_deref().unwrap_or("");
        if (prop.r#type == Some(6) || name.eq_ignore_ascii_case("Quality"))
            && let Some(first) = prop.values.first()
            && let Some(arr) = first.as_array()
            && let Some(val_str) = arr.first().and_then(Value::as_str)
        {
            let digits: String = val_str.chars().filter(char::is_ascii_digit).collect();
            if let Ok(q) = digits.parse::<u32>() {
                return Some(q);
            }
        }
    }
    None
}

fn extract_ilvl_from_properties(props: &[RawFetchProperty]) -> Option<u32> {
    for prop in props {
        if prop.r#type == Some(78)
            && let Some(first) = prop.values.first()
            && let Some(arr) = first.as_array()
            && let Some(val_str) = arr.first().and_then(Value::as_str)
            && let Ok(lvl) = val_str.trim().parse::<u32>()
        {
            return Some(lvl);
        }
    }
    None
}

/// Groups consecutive or same-account/same-price listings into a single row (`listed_count`).
#[must_use]
pub fn group_consecutive_listings(listings: Vec<PriceListing>) -> Vec<PriceListing> {
    let mut grouped: Vec<PriceListing> = Vec::with_capacity(listings.len());

    for item in listings {
        let match_idx = grouped
            .iter()
            .enumerate()
            .rev()
            .take(2)
            .find_map(|(idx, prev)| {
                let same_seller = prev.seller_account == item.seller_account;
                let same_price = prev.price_currency == item.price_currency
                    && (prev.price_amount - item.price_amount).abs() < 1e-6;
                (same_seller && same_price && items_have_same_gear_signature(prev, &item))
                    .then_some(idx)
            });

        if let Some(idx) = match_idx {
            grouped[idx].listed_count += 1;
            if let (Some(prev_stack), Some(add_stack)) =
                (grouped[idx].stack_size.as_mut(), item.stack_size)
            {
                *prev_stack += add_stack;
            }
        } else {
            grouped.push(item);
        }
    }

    grouped
}

/// Formats an RFC 3339 timestamp relative to `now` (`just now`, `5m`, `3h`, `2d`).
#[must_use]
pub fn format_relative_time(indexed_iso: &str, now: DateTime<Utc>) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(indexed_iso) else {
        return String::new();
    };
    let delta = now.signed_duration_since(dt.with_timezone(&Utc));
    let secs = delta.num_seconds().max(0);
    if secs < 60 {
        "now".to_owned()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

/// Computes a concise median price summary across normalized or raw listings.
#[must_use]
pub fn compute_median_summary(listings: &[PriceListing]) -> Option<String> {
    if listings.is_empty() {
        return None;
    }

    let mut ex_values: Vec<f64> = listings
        .iter()
        .filter_map(|l| l.normalized_exalted)
        .collect();
    if !ex_values.is_empty() {
        ex_values.sort_by(f64::total_cmp);
        let median_ex = ex_values[ex_values.len() / 2];

        let mut div_values: Vec<f64> = listings
            .iter()
            .filter_map(|l| l.normalized_divine)
            .collect();
        if !div_values.is_empty() {
            div_values.sort_by(f64::total_cmp);
            let median_div = div_values[div_values.len() / 2];
            if median_div >= 0.8 {
                return Some(format!("Median: {median_div:.2} div (~{median_ex:.0} ex)"));
            }
        }
        return Some(format!("Median: {median_ex:.1} ex"));
    }

    // Fallback: median in raw currency if all priced entries share the dominant currency.
    let mut raw_prices: Vec<(f64, &str)> = listings
        .iter()
        .filter(|l| l.price_amount > 0.0)
        .map(|l| (l.price_amount, l.price_currency.as_str()))
        .collect();
    if raw_prices.is_empty() {
        return None;
    }
    let primary_cur = raw_prices[0].1;
    let same_cur: Vec<f64> = raw_prices
        .drain(..)
        .filter(|&(_, c)| c == primary_cur)
        .map(|(a, _)| a)
        .collect();
    if same_cur.is_empty() {
        return None;
    }
    let mut sorted = same_cur;
    sorted.sort_by(f64::total_cmp);
    let med = sorted[sorted.len() / 2];
    Some(format!("Median: {med:.1} {primary_cur}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_groups_and_computes_median_for_fetch_listings() {
        let snapshot = NinjaSnapshot {
            league: "Standard".to_owned(),
            fetched_at: None,
            prices: HashMap::new(),
            exalted_per_divine: Some(100.0),
            chaos_per_divine: Some(50.0),
        };
        let now = Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap();

        let raw_fetch = r#"{
            "result": [
                {
                    "id": "item1",
                    "item": {
                        "ilvl": 82,
                        "corrupted": false,
                        "properties": [{"type": 6, "name": "Quality", "values": [["+20%", 1]]}]
                    },
                    "listing": {
                        "indexed": "2026-12-14T11:45:00Z",
                        "fee": 500,
                        "price": {"amount": 2.0, "currency": "divine"},
                        "account": {"name": "SellerA", "lastCharacterName": "CharA", "online": {"status": "online"}}
                    }
                },
                {
                    "id": "item2",
                    "item": {
                        "ilvl": 82,
                        "corrupted": false,
                        "properties": []
                    },
                    "listing": {
                        "indexed": "2026-12-14T11:50:00Z",
                        "price": {"amount": 2.0, "currency": "divine"},
                        "account": {"name": "SellerA", "lastCharacterName": "CharA", "online": {"status": "online"}}
                    }
                },
                {
                    "id": "item3",
                    "item": {
                        "ilvl": 80,
                        "corrupted": true,
                        "properties": []
                    },
                    "listing": {
                        "indexed": "2026-12-14T09:00:00Z",
                        "price": {"amount": 150.0, "currency": "exalted"},
                        "account": {"name": "SellerB", "lastCharacterName": "CharB", "online": {"status": "afk"}}
                    }
                },
                null
            ]
        }"#;

        let parsed = parse_fetch_listings(raw_fetch, &snapshot, now).expect("parse fetch");
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].status, ListingStatus::InstantBuyout);
        assert_eq!(parsed[0].quality, Some(20));
        assert_eq!(parsed[0].relative_time, "15m");
        assert_eq!(parsed[0].normalized_divine, Some(2.0));
        assert_eq!(parsed[0].normalized_exalted, Some(200.0));
        assert_eq!(parsed[2].status, ListingStatus::Afk);
        assert_eq!(parsed[2].relative_time, "3h");
        assert_eq!(parsed[2].normalized_divine, Some(1.5));

        let grouped = group_consecutive_listings(parsed);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].listed_count, 2);
        assert_eq!(grouped[1].listed_count, 1);

        let median = compute_median_summary(&grouped).expect("median summary");
        assert!(median.starts_with("Median:"));
    }

    #[test]
    fn parses_full_item_details_and_keeps_distinct_rares_separate() {
        let snapshot = NinjaSnapshot::default();
        let now = Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap();

        let raw_fetch = r#"{
            "result": [
                {
                    "id": "rare1",
                    "item": {
                        "name": "<<set:MS>>Rapture Edge",
                        "typeLine": "Cultist Bow",
                        "baseType": "Cultist Bow",
                        "frameType": 2,
                        "identified": true,
                        "ilvl": 82,
                        "corrupted": false,
                        "properties": [
                            {"name": "Physical Damage", "values": [["120-210", 1]], "displayMode": 0},
                            {"name": "Attacks per Second", "values": [["1.45", 1]], "displayMode": 0}
                        ],
                        "requirements": [
                            {"name": "Requires Level {0}, {1} Dex", "values": [["78", 0], ["160", 0]], "displayMode": 3}
                        ],
                        "runeMods": ["20% increased Physical Damage"],
                        "implicitMods": ["+20% to Critical Damage Bonus"],
                        "fracturedMods": ["+140 to Accuracy Rating"],
                        "explicitMods": ["[Physical|150% increased Physical Damage]", "Adds 20 to 40 Fire Damage"],
                        "desecratedMods": ["+2 to Level of all Projectile Skills"],
                        "extended": {"dps": 485.2, "pdps": 340.0, "edps": 145.2}
                    },
                    "listing": {
                        "indexed": "2026-12-14T11:55:00Z",
                        "price": {"amount": 5.0, "currency": "divine"},
                        "account": {"name": "SellerA", "lastCharacterName": "BowVendor", "online": {"status": "online"}}
                    }
                },
                {
                    "id": "rare2",
                    "item": {
                        "name": "Gale Song",
                        "typeLine": "Cultist Bow",
                        "baseType": "Cultist Bow",
                        "frameType": 2,
                        "ilvl": 82,
                        "explicitMods": ["90% increased Physical Damage"],
                        "extended": {"dps": 290.0}
                    },
                    "listing": {
                        "indexed": "2026-12-14T11:56:00Z",
                        "price": {"amount": 5.0, "currency": "divine"},
                        "account": {"name": "SellerA", "lastCharacterName": "BowVendor", "online": {"status": "online"}}
                    }
                }
            ]
        }"#;

        let parsed = parse_fetch_listings(raw_fetch, &snapshot, now).expect("parse fetch details");
        assert_eq!(parsed.len(), 2);
        let d0 = parsed[0].details.as_ref().expect("details extracted");
        assert_eq!(d0.name, "Rapture Edge");
        assert_eq!(d0.type_line, "Cultist Bow");
        assert_eq!(d0.frame_type, 2);
        assert!(d0.fractured);
        assert!(d0.desecrated);
        assert_eq!(d0.dps, Some(485.2));
        assert_eq!(d0.requirements, vec!["Requires Level 78, 160 Dex"]);
        assert_eq!(d0.explicit_mods[0], "150% increased Physical Damage");
        assert_eq!(d0.rune_mods, vec!["20% increased Physical Damage"]);
        assert_eq!(
            d0.desecrated_mods,
            vec!["+2 to Level of all Projectile Skills"]
        );

        // Two distinct rare items from the same seller at the same price MUST stay separate.
        let grouped = group_consecutive_listings(parsed);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].listed_count, 1);
        assert_eq!(grouped[1].listed_count, 1);
    }

    #[test]
    fn parses_live_poe2_structured_mods_and_offline_boolean_online_field() {
        let snapshot = NinjaSnapshot::default();
        let now = Utc.with_ymd_and_hms(2026, 12, 15, 0, 0, 0).unwrap();

        let live_payload = r#"{
            "result": [
                {
                    "id": "live_en_bow",
                    "listing": {
                        "indexed": "2026-12-14T23:45:00Z",
                        "price": {"type": "~b/o", "amount": 1, "currency": "alch"},
                        "account": {"name": "EarnsPOE#7042", "online": {"league": "Conquerors of Wraeclast"}, "lastCharacterName": "Earns_Stancing"}
                    },
                    "item": {
                        "name": "Fate Siege",
                        "typeLine": "Ironwood Shortbow",
                        "baseType": "Ironwood Shortbow",
                        "ilvl": 68,
                        "identified": true,
                        "properties": [
                            {"name": "[Bow]", "values": [], "displayMode": 0, "type": 109},
                            {"name": "[Physical] Damage", "values": [["71-131", 1]], "displayMode": 0, "type": 9}
                        ],
                        "requirements": [
                            {"name": "Level", "values": [["67", 0]], "displayMode": 0, "type": 62}
                        ],
                        "explicitMods": [
                            {"description": "73% increased [Physical] Damage", "domain": "explicit", "hash": "stat.explicit.stat_1509134228", "mods": [{"name": "Heavy", "tier": "P8"}]},
                            {"description": "+15 to [Dexterity|Dexterity]", "domain": "explicit", "hash": "stat.explicit.stat_3261801346"}
                        ],
                        "frameType": 2,
                        "extended": {"dps": 151.88, "pdps": 151.88, "edps": 0}
                    }
                },
                {
                    "id": "live_ru_trap_offline",
                    "listing": {
                        "indexed": "2026-12-14T22:00:00Z",
                        "price": {"type": "~price", "amount": 5, "currency": "divine"},
                        "account": {"name": "LovelyKeeper#1124", "online": false}
                    },
                    "item": {
                        "name": "Ненавистная конструкция",
                        "typeLine": "Ловушка-жаровня",
                        "baseType": "Ловушка-жаровня",
                        "ilvl": 29,
                        "fractured": true,
                        "grantedSkills": [
                            {"name": "Дарует умение", "values": [["Ловушка со шрапнелью", 25]], "displayMode": 0}
                        ],
                        "runeMods": [
                            {"description": "Добавляет от 1 до 10 урона от [Lightning|молнии]", "domain": "rune"}
                        ],
                        "implicitMods": [
                            {"description": "Накладываемые [Ignite|поджоги] распространяются", "domain": "implicit"}
                        ],
                        "explicitMods": [
                            {"description": "+3 к уровню всех умений [Trap|ловушек]", "flags": {"fractured": true}, "domain": "fractured"},
                            {"description": "+66 к [Accuracy|меткости]", "domain": "explicit"},
                            {"description": "+10% от тайного ремесла", "domain": "desecrated"}
                        ],
                        "frameType": 2
                    }
                },
                null
            ]
        }"#;

        let parsed = parse_fetch_listings(live_payload, &snapshot, now)
            .expect("must parse live structured PoE 2 fetch response");
        assert_eq!(parsed.len(), 2);

        assert_eq!(parsed[0].status, ListingStatus::Online);
        let d0 = parsed[0].details.as_ref().expect("en details");
        assert_eq!(d0.name, "Fate Siege");
        assert_eq!(d0.explicit_mods[0], "73% increased Physical Damage");
        assert_eq!(d0.explicit_mods[1], "+15 to Dexterity");
        assert_eq!(d0.properties[0].name, "Bow");

        assert_eq!(parsed[1].status, ListingStatus::Offline);
        let d1 = parsed[1].details.as_ref().expect("ru details");
        assert!(d1.fractured);
        assert!(d1.desecrated);
        assert_eq!(d1.rune_mods, vec!["Добавляет от 1 до 10 урона от молнии"]);
        assert_eq!(
            d1.implicit_mods,
            vec!["Накладываемые поджоги распространяются"]
        );
        assert_eq!(d1.fractured_mods, vec!["+3 к уровню всех умений ловушек"]);
        assert_eq!(d1.explicit_mods, vec!["+66 к меткости"]);
        assert_eq!(d1.desecrated_mods, vec!["+10% от тайного ремесла"]);
        assert!(
            d1.properties
                .iter()
                .any(|p| p.name == "Дарует умение" && p.value == "Ловушка со шрапнелью")
        );
    }

    #[test]
    fn parses_api_error_envelope() {
        let raw = r#"{"error":{"code":3,"message":"Query is too complex."}}"#;
        let err = parse_api_error(raw).expect("parse api error");
        assert!(matches!(err, TradeError::ApiError { code: 3, .. }));
    }
}
