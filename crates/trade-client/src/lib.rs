//! Path of Exile 2 official Trade API client, metadata cache, and rate-limiter.

use thiserror::Error;

/// Errors produced by Trade API communication or rate limiting.
#[derive(Debug, Error)]
pub enum TradeError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("rate limit exceeded; retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    #[error("unexpected API response: {0}")]
    InvalidResponse(String),
}

/// Client handle for querying the PoE 2 Trade API.
#[derive(Debug, Clone)]
pub struct TradeClient {
    base_url: String,
    http: reqwest::Client,
}

impl TradeClient {
    /// Default base URL for the Path of Exile 2 Trade API.
    pub const DEFAULT_BASE_URL: &'static str = "https://www.pathofexile.com/api/trade2";

    /// Creates a new Trade API client with a default HTTP client.
    pub fn new(user_agent: impl Into<String>) -> Result<Self, TradeError> {
        let http = reqwest::Client::builder()
            .user_agent(user_agent.into())
            .build()?;

        Ok(Self {
            base_url: Self::DEFAULT_BASE_URL.to_owned(),
            http,
        })
    }

    /// Returns the configured API base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Returns a reference to the underlying HTTP client.
    #[must_use]
    pub fn http_client(&self) -> &reqwest::Client {
        &self.http
    }
}
