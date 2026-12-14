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
use std::time::Duration;

use chrono::{DateTime, Utc};
use core_types::{ListingStatus, Locale, PriceListing, TradeSearchOutcome};
use serde::Deserialize;
use serde_json::Value;
use tracing::{debug, info};

use crate::data_cache::{TradeDictionaries, trade_host};
use crate::happy_eyeballs::CachingHappyEyeballsResolver;
use crate::poe_ninja::{NinjaSnapshot, fetch_ninja_snapshot};
use crate::query_builder::build_browser_trade_url;
use crate::rate_limiter::{AdaptiveRateLimiter, RateLimitBucket, parse_retry_after};

pub use error::TradeError;

/// Client facade for querying PoE 2 Trade API and `poe.ninja/poe2`.
#[derive(Debug, Clone)]
pub struct TradeClient {
    cache_dir: PathBuf,
    http: reqwest::Client,
    rate_limiter: Arc<AdaptiveRateLimiter>,
    dictionaries: Arc<RwLock<HashMap<Locale, Arc<TradeDictionaries>>>>,
    ninja: Arc<RwLock<NinjaSnapshot>>,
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

        Ok(Self {
            cache_dir,
            http,
            rate_limiter: Arc::new(AdaptiveRateLimiter::default()),
            dictionaries: Arc::new(RwLock::new(HashMap::new())),
            ninja: Arc::new(RwLock::new(NinjaSnapshot::default())),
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

    /// Executes a PoE 2 Trade API `search` + `fetch` pipeline and returns grouped listings.
    pub async fn search_and_fetch(
        &self,
        locale: Locale,
        league: &str,
        query_json: &Value,
        max_listings: usize,
    ) -> Result<TradeSearchOutcome, TradeError> {
        let max_fetch = max_listings.clamp(1, 20);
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
        let ids: Vec<&str> = search
            .result
            .iter()
            .take(max_fetch)
            .map(String::as_str)
            .collect();

        let mut raw_listings = Vec::new();
        let snapshot = self.ninja_snapshot();
        let now = Utc::now();

        for chunk in ids.chunks(10) {
            if chunk.is_empty() {
                continue;
            }
            self.rate_limiter.acquire(RateLimitBucket::Fetch).await?;

            let joined_ids = chunk.join(",");
            let encoded_query =
                url::form_urlencoded::byte_serialize(search.id.as_bytes()).collect::<String>();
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

            let mut chunk_listings = parse_fetch_listings(&fetch_body, &snapshot, now)?;
            raw_listings.append(&mut chunk_listings);
        }

        let listings = group_consecutive_listings(raw_listings);
        let median_summary = compute_median_summary(&listings);

        info!(
            query_id = %search.id,
            total = search.total,
            returned = listings.len(),
            "Completed PoE 2 Trade API search"
        );

        Ok(TradeSearchOutcome {
            query_id: search.id,
            total: search.total,
            listings,
            trade_url,
            median_summary,
        })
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
    result: Vec<Option<RawFetchEntry>>,
}

#[derive(Debug, Deserialize)]
struct RawFetchEntry {
    id: String,
    #[serde(default)]
    gone: bool,
    item: RawFetchItem,
    listing: RawFetchListing,
}

#[derive(Debug, Deserialize)]
struct RawFetchItem {
    #[serde(default)]
    ilvl: Option<u32>,
    #[serde(default)]
    corrupted: bool,
    #[serde(rename = "stackSize", default)]
    stack_size: Option<u32>,
    #[serde(default)]
    properties: Vec<RawFetchProperty>,
}

#[derive(Debug, Deserialize)]
struct RawFetchProperty {
    #[serde(default)]
    r#type: Option<u32>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    values: Vec<Vec<Value>>,
}

#[derive(Debug, Deserialize)]
struct RawFetchListing {
    #[serde(default)]
    indexed: String,
    #[serde(default)]
    fee: Option<u64>,
    #[serde(default)]
    price: Option<RawListingPrice>,
    account: RawListingAccount,
}

#[derive(Debug, Deserialize)]
struct RawListingPrice {
    amount: f64,
    currency: String,
}

#[derive(Debug, Deserialize)]
struct RawListingAccount {
    name: String,
    #[serde(rename = "lastCharacterName", default)]
    last_character_name: String,
    #[serde(default)]
    online: Option<RawOnlineState>,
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
    for entry_opt in payload.result {
        let Some(entry) = entry_opt else {
            continue;
        };
        if entry.gone {
            continue;
        }

        let (price_amount, price_currency) = match entry.listing.price {
            Some(p) => (p.amount, p.currency),
            None => (0.0, "no price".to_owned()),
        };

        let (normalized_divine, normalized_exalted) =
            snapshot.normalize_listing_price(price_amount, &price_currency);

        let status = if entry.listing.fee.is_some() {
            ListingStatus::InstantBuyout
        } else if let Some(ref online) = entry.listing.account.online {
            if online.status.as_deref() == Some("afk") {
                ListingStatus::Afk
            } else {
                ListingStatus::Online
            }
        } else {
            ListingStatus::Offline
        };

        let quality = extract_quality_from_properties(&entry.item.properties);
        let item_level = entry
            .item
            .ilvl
            .or_else(|| extract_ilvl_from_properties(&entry.item.properties));
        let relative_time = format_relative_time(&entry.listing.indexed, now);

        out.push(PriceListing {
            id: entry.id,
            price_amount,
            price_currency,
            normalized_divine,
            normalized_exalted,
            seller_account: entry.listing.account.name,
            seller_ign: entry.listing.account.last_character_name,
            status,
            indexed_at: entry.listing.indexed,
            relative_time,
            item_level,
            quality,
            corrupted: entry.item.corrupted,
            stack_size: entry.item.stack_size,
            listed_count: 1,
        });
    }

    debug!(count = out.len(), "Parsed Trade2 fetch listings");
    Ok(out)
}

fn extract_quality_from_properties(props: &[RawFetchProperty]) -> Option<u32> {
    for prop in props {
        if (prop.r#type == Some(6) || prop.name.eq_ignore_ascii_case("Quality"))
            && let Some(first) = prop.values.first()
            && let Some(val_str) = first.first().and_then(Value::as_str)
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
            && let Some(val_str) = first.first().and_then(Value::as_str)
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
                (same_seller && same_price).then_some(idx)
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
    fn parses_api_error_envelope() {
        let raw = r#"{"error":{"code":3,"message":"Query is too complex."}}"#;
        let err = parse_api_error(raw).expect("parse api error");
        assert!(matches!(err, TradeError::ApiError { code: 3, .. }));
    }
}
