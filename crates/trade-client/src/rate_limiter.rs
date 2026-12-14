//! Adaptive client-side rate limiter driven by GGG `X-Rate-Limit-*` response headers
//! with queue prevention (`prevent_queue_creation`) to avoid HTTP 429 penalties.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;
use tracing::{debug, warn};

use crate::TradeError;

const DEFAULT_DESYNC_MARGIN: Duration = Duration::from_millis(1000);
const QUEUE_PREVENT_THRESHOLD: Duration = Duration::from_millis(1500);

/// Trade API endpoint quota bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateLimitBucket {
    Search,
    Fetch,
    Data,
}

/// Server rule specification parsed from `X-Rate-Limit-<Rule>: max:window:penalty`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuleLimit {
    pub max_hits: usize,
    pub window_secs: f64,
    pub penalty_secs: u64,
}

/// Server current usage state parsed from `X-Rate-Limit-<Rule>-State: hits:window:active_penalty`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuleState {
    pub current_hits: usize,
    pub window_secs: f64,
    pub active_penalty_secs: u64,
}

#[derive(Debug, Clone)]
struct SlidingWindow {
    max_hits: usize,
    base_window_secs: f64,
    effective_window: Duration,
    hits: VecDeque<Instant>,
}

impl SlidingWindow {
    fn new(max_hits: usize, base_window_secs: f64, desync_margin: Duration) -> Self {
        let effective = Duration::from_secs_f64(base_window_secs.max(0.1)) + desync_margin;
        Self {
            max_hits: max_hits.max(1),
            base_window_secs,
            effective_window: effective,
            hits: VecDeque::new(),
        }
    }

    fn matches(&self, limit: RuleLimit) -> bool {
        self.max_hits == limit.max_hits.max(1)
            && (self.base_window_secs - limit.window_secs).abs() < 0.001
    }

    fn prune(&mut self, now: Instant) {
        while let Some(&front) = self.hits.front() {
            if now.saturating_duration_since(front) >= self.effective_window {
                self.hits.pop_front();
            } else {
                break;
            }
        }
    }

    fn sync_server_hits(&mut self, server_hits: usize, now: Instant) {
        self.prune(now);
        if server_hits > self.hits.len() {
            let delta = server_hits - self.hits.len();
            for _ in 0..delta {
                self.hits.push_back(now);
            }
        }
    }
}

#[derive(Debug)]
struct BucketState {
    windows: Vec<SlidingWindow>,
    penalty_until: Option<Instant>,
}

impl BucketState {
    fn with_defaults(bucket: RateLimitBucket, desync_margin: Duration) -> Self {
        let windows = match bucket {
            RateLimitBucket::Search | RateLimitBucket::Fetch => {
                vec![SlidingWindow::new(2, 5.0, desync_margin)]
            }
            RateLimitBucket::Data => vec![SlidingWindow::new(5, 10.0, desync_margin)],
        };
        Self {
            windows,
            penalty_until: None,
        }
    }

    fn active_penalty(&mut self, now: Instant) -> Duration {
        if let Some(until) = self.penalty_until {
            if until > now {
                return until.duration_since(now);
            }
            self.penalty_until = None;
        }
        Duration::ZERO
    }

    fn estimate_wait(&mut self, count: usize, now: Instant) -> Duration {
        let penalty = self.active_penalty(now);
        if count == 0 {
            return penalty;
        }

        // Simulate consuming `count` slots across all windows in this bucket.
        let mut simulated: Vec<(usize, Duration, Vec<Duration>)> = self
            .windows
            .iter_mut()
            .map(|w| {
                w.prune(now);
                let remaining: Vec<Duration> = w
                    .hits
                    .iter()
                    .map(|&t| {
                        w.effective_window
                            .saturating_sub(now.saturating_since_or_zero(t))
                    })
                    .collect();
                (w.max_hits, w.effective_window, remaining)
            })
            .collect();

        let mut total = Duration::ZERO;
        for _ in 0..count {
            loop {
                let mut wait_step = Duration::ZERO;
                for (max_hits, _, rem) in &simulated {
                    if rem.len() >= *max_hits
                        && let Some(&oldest_rem) = rem.first()
                        && oldest_rem > total
                    {
                        wait_step = wait_step.max(oldest_rem - total);
                    }
                }
                if wait_step.is_zero() {
                    break;
                }
                total += wait_step;
                for (_, _, rem) in &mut simulated {
                    rem.retain(|&r| r > total);
                }
            }

            for (_, win_dur, rem) in &mut simulated {
                rem.push(total + *win_dur);
            }
        }

        total.max(penalty)
    }
}

trait InstantExt {
    fn saturating_since_or_zero(self, earlier: Instant) -> Duration;
}

impl InstantExt for Instant {
    fn saturating_since_or_zero(self, earlier: Instant) -> Duration {
        self.saturating_duration_since(earlier)
    }
}

/// Parses `X-Rate-Limit-Rules`, `X-Rate-Limit-{Rule}`, and `X-Rate-Limit-{Rule}-State` headers.
#[must_use]
pub fn parse_rate_limit_headers(headers: &HeaderMap) -> Option<Vec<(RuleLimit, RuleState)>> {
    let rules_raw = headers.get("x-rate-limit-rules")?.to_str().ok()?;
    let mut parsed = Vec::new();

    for rule in rules_raw
        .split(',')
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        let rule_lower = rule.to_ascii_lowercase();
        let limit_header_name = format!("x-rate-limit-{rule_lower}");
        let state_header_name = format!("x-rate-limit-{rule_lower}-state");

        let Some(limit_str) = headers
            .get(&limit_header_name)
            .and_then(|v| v.to_str().ok())
        else {
            continue;
        };
        let Some(state_str) = headers
            .get(&state_header_name)
            .and_then(|v| v.to_str().ok())
        else {
            continue;
        };

        for (l_seg, s_seg) in limit_str.split(',').zip(state_str.split(',')) {
            if let (Some(limit), Some(state)) = (parse_limit_tuple(l_seg), parse_state_tuple(s_seg))
            {
                parsed.push((limit, state));
            }
        }
    }

    (!parsed.is_empty()).then_some(parsed)
}

fn parse_limit_tuple(seg: &str) -> Option<RuleLimit> {
    let mut parts = seg.trim().split(':');
    let max_hits = parts.next()?.trim().parse::<usize>().ok()?;
    let window_secs = parts.next()?.trim().parse::<f64>().ok()?;
    let penalty_secs = parts.next()?.trim().parse::<u64>().ok()?;
    Some(RuleLimit {
        max_hits,
        window_secs,
        penalty_secs,
    })
}

fn parse_state_tuple(seg: &str) -> Option<RuleState> {
    let mut parts = seg.trim().split(':');
    let current_hits = parts.next()?.trim().parse::<usize>().ok()?;
    let window_secs = parts.next()?.trim().parse::<f64>().ok()?;
    let active_penalty_secs = parts.next()?.trim().parse::<u64>().ok()?;
    Some(RuleState {
        current_hits,
        window_secs,
        active_penalty_secs,
    })
}

/// Parses standard `Retry-After` header in integer seconds.
#[must_use]
pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
}

/// Thread-safe adaptive rate limiter shared across all `TradeClient` requests.
#[derive(Debug)]
pub struct AdaptiveRateLimiter {
    buckets: Mutex<HashMap<RateLimitBucket, BucketState>>,
    desync_margin: Duration,
    queue_prevent_threshold: Duration,
}

impl Default for AdaptiveRateLimiter {
    fn default() -> Self {
        Self::new(DEFAULT_DESYNC_MARGIN, QUEUE_PREVENT_THRESHOLD)
    }
}

impl AdaptiveRateLimiter {
    /// Creates an [`AdaptiveRateLimiter`] with custom safety desync margin and queue threshold.
    #[must_use]
    pub fn new(desync_margin: Duration, queue_prevent_threshold: Duration) -> Self {
        let mut map = HashMap::new();
        for bucket in [
            RateLimitBucket::Search,
            RateLimitBucket::Fetch,
            RateLimitBucket::Data,
        ] {
            map.insert(bucket, BucketState::with_defaults(bucket, desync_margin));
        }
        Self {
            buckets: Mutex::new(map),
            desync_margin,
            queue_prevent_threshold,
        }
    }

    /// Estimates how long acquiring `count` sequential requests in `bucket` would wait right now.
    #[must_use]
    pub fn estimate_wait(&self, bucket: RateLimitBucket, count: usize) -> Duration {
        self.estimate_wait_at(bucket, count, Instant::now())
    }

    fn estimate_wait_at(&self, bucket: RateLimitBucket, count: usize, now: Instant) -> Duration {
        let Ok(mut guard) = self.buckets.lock() else {
            return Duration::ZERO;
        };
        let state = guard
            .entry(bucket)
            .or_insert_with(|| BucketState::with_defaults(bucket, self.desync_margin));
        state.estimate_wait(count, now)
    }

    /// Rejects a multi-step operation up front if queuing would exceed `queue_prevent_threshold`
    /// (`1500ms`) or if an active server penalty is in effect.
    pub fn prevent_queue_creation(
        &self,
        requirements: &[(RateLimitBucket, usize)],
    ) -> Result<(), TradeError> {
        self.prevent_queue_creation_at(requirements, Instant::now())
    }

    fn prevent_queue_creation_at(
        &self,
        requirements: &[(RateLimitBucket, usize)],
        now: Instant,
    ) -> Result<(), TradeError> {
        let mut max_wait = Duration::ZERO;
        for &(bucket, count) in requirements {
            let wait = self.estimate_wait_at(bucket, count, now);
            max_wait = max_wait.max(wait);
        }

        if max_wait >= self.queue_prevent_threshold {
            let retry_after_secs = max_wait.as_secs().max(1);
            return Err(TradeError::RateLimited { retry_after_secs });
        }

        Ok(())
    }

    /// Waits briefly if needed (< threshold) and records a request slot in `bucket`.
    /// Returns [`TradeError::RateLimited`] if waiting would exceed `queue_prevent_threshold`.
    pub async fn acquire(&self, bucket: RateLimitBucket) -> Result<(), TradeError> {
        loop {
            let wait = {
                let now = Instant::now();
                let mut guard = self.buckets.lock().map_err(|_| {
                    TradeError::InvalidResponse("rate limiter mutex poisoned".to_owned())
                })?;
                let state = guard
                    .entry(bucket)
                    .or_insert_with(|| BucketState::with_defaults(bucket, self.desync_margin));

                let needed = state.estimate_wait(1, now);
                if needed.is_zero() {
                    for w in &mut state.windows {
                        w.prune(now);
                        w.hits.push_back(now);
                    }
                    return Ok(());
                }
                needed
            };

            if wait >= self.queue_prevent_threshold {
                let retry_after_secs = wait.as_secs().max(1);
                return Err(TradeError::RateLimited { retry_after_secs });
            }

            debug!(
                ?bucket,
                wait_ms = wait.as_millis(),
                "Waiting briefly for rate limit slot"
            );
            tokio::time::sleep(wait + Duration::from_millis(25)).await;
        }
    }

    /// Synchronizes internal sliding windows and penalty state from GGG response headers.
    pub fn update_from_headers(&self, bucket: RateLimitBucket, headers: &HeaderMap) {
        self.update_from_headers_at(bucket, headers, Instant::now());
    }

    fn update_from_headers_at(&self, bucket: RateLimitBucket, headers: &HeaderMap, now: Instant) {
        let Some(rules) = parse_rate_limit_headers(headers) else {
            return;
        };

        let Ok(mut guard) = self.buckets.lock() else {
            return;
        };
        let state = guard
            .entry(bucket)
            .or_insert_with(|| BucketState::with_defaults(bucket, self.desync_margin));

        let mut next_windows = Vec::with_capacity(rules.len());
        let mut max_penalty = 0u64;

        for (limit, rstate) in rules {
            let mut win = if let Some(existing) = state.windows.iter().find(|w| w.matches(limit)) {
                existing.clone()
            } else {
                SlidingWindow::new(limit.max_hits, limit.window_secs, self.desync_margin)
            };
            win.sync_server_hits(rstate.current_hits, now);
            next_windows.push(win);
            max_penalty = max_penalty.max(rstate.active_penalty_secs);
        }

        if !next_windows.is_empty() {
            state.windows = next_windows;
        }

        if max_penalty > 0 {
            let until = now + Duration::from_secs(max_penalty);
            state.penalty_until = Some(match state.penalty_until {
                Some(prev) => prev.max(until),
                None => until,
            });
            warn!(
                ?bucket,
                penalty_secs = max_penalty,
                "Server reported active rate-limit penalty"
            );
        }
    }

    /// Records an HTTP 429 penalty duration on `bucket`.
    pub fn record_429(&self, bucket: RateLimitBucket, headers: &HeaderMap) {
        self.update_from_headers(bucket, headers);
        let retry_secs = parse_retry_after(headers).unwrap_or(10).max(1);
        if let Ok(mut guard) = self.buckets.lock() {
            let state = guard
                .entry(bucket)
                .or_insert_with(|| BucketState::with_defaults(bucket, self.desync_margin));
            let until = Instant::now() + Duration::from_secs(retry_secs);
            state.penalty_until = Some(match state.penalty_until {
                Some(prev) => prev.max(until),
                None => until,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderName, HeaderValue};

    fn make_headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for &(k, v) in pairs {
            map.insert(
                HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        map
    }

    #[test]
    fn parses_multi_rule_rate_limit_headers() {
        let headers = make_headers(&[
            ("x-rate-limit-rules", "Ip,Account"),
            ("x-rate-limit-ip", "5:10:60,15:60:120"),
            ("x-rate-limit-ip-state", "3:10:0,7:60:0"),
            ("x-rate-limit-account", "10:10:60"),
            ("x-rate-limit-account-state", "2:10:0"),
        ]);

        let parsed = parse_rate_limit_headers(&headers).expect("parse headers");
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].0.max_hits, 5);
        assert_eq!(parsed[0].0.window_secs, 10.0);
        assert_eq!(parsed[0].0.penalty_secs, 60);
        assert_eq!(parsed[0].1.current_hits, 3);
        assert_eq!(parsed[1].0.max_hits, 15);
        assert_eq!(parsed[1].1.current_hits, 7);
        assert_eq!(parsed[2].0.max_hits, 10);
        assert_eq!(parsed[2].1.current_hits, 2);
    }

    #[test]
    fn syncs_server_hits_and_prevents_queue_creation() {
        let rl = AdaptiveRateLimiter::new(Duration::from_secs(1), Duration::from_millis(1500));
        let now = Instant::now();

        let headers = make_headers(&[
            ("x-rate-limit-rules", "Ip"),
            ("x-rate-limit-ip", "3:10:60"),
            ("x-rate-limit-ip-state", "3:10:0"),
        ]);
        rl.update_from_headers_at(RateLimitBucket::Search, &headers, now);

        let wait = rl.estimate_wait_at(RateLimitBucket::Search, 1, now);
        assert!(wait >= Duration::from_secs(10));

        let err = rl
            .prevent_queue_creation_at(&[(RateLimitBucket::Search, 1)], now)
            .expect_err("should prevent queue creation");
        assert!(
            matches!(err, TradeError::RateLimited { retry_after_secs } if retry_after_secs >= 10)
        );
    }

    #[test]
    fn tracks_active_penalty_and_429_retry_after() {
        let rl = AdaptiveRateLimiter::default();
        let headers = make_headers(&[
            ("x-rate-limit-rules", "Ip"),
            ("x-rate-limit-ip", "5:10:60"),
            ("x-rate-limit-ip-state", "1:10:12"),
            ("retry-after", "15"),
        ]);
        rl.record_429(RateLimitBucket::Fetch, &headers);

        let err = rl
            .prevent_queue_creation(&[(RateLimitBucket::Fetch, 1)])
            .expect_err("429 penalty must block immediate request");
        assert!(
            matches!(err, TradeError::RateLimited { retry_after_secs } if retry_after_secs >= 12)
        );
    }
}
