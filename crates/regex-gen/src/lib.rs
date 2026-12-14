//! Regular expression generator, 4-phase AST optimizer, PoE 2 block simulator,
//! and bilingual catalog for stash, vendor, waystone, tablet, relic, jewel, and atlas search.

pub mod ast;
pub mod atlas;
pub mod builder;
pub mod catalog;
pub mod compiler;
pub mod limits;
pub mod matcher;
pub mod model;
pub mod number_regex;
pub mod optimizer;
pub mod path_d;
pub mod vendor;
pub mod waystone;
pub mod yofication;

use thiserror::Error;

pub use limits::{MAX_SEARCH_LENGTH, validate_length};

/// Errors returned by the regex builder, optimizer, and catalog loader.
#[derive(Debug, Error)]
pub enum RegexError {
    #[error("generated regex length ({len}) exceeds game limit ({limit})")]
    LimitExceeded { len: usize, limit: usize },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
}
