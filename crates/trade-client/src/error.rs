//! Error types returned by `trade-client`.

use thiserror::Error;

/// Errors produced by Trade API communication, `poe.ninja` fetching, cache I/O, or rate limiting.
#[derive(Debug, Error)]
pub enum TradeError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("rate limit reached; retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    #[error("blocked by Cloudflare or HTTP 403 Forbidden")]
    CloudflareOrForbidden,
    #[error("Trade API error ({code}): {message}")]
    ApiError { code: i64, message: String },
    #[error("unexpected API response: {0}")]
    InvalidResponse(String),
    #[error("cache I/O error: {0}")]
    Io(#[from] std::io::Error),
}
