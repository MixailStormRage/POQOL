//! Clipboard item text parser for Path of Exile 2 (EN and RU clients).

use core_types::Item;
use thiserror::Error;

/// Errors returned while parsing clipboard item text.
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("clipboard text is empty")]
    EmptyInput,
    #[error("unrecognized item format: {0}")]
    InvalidFormat(String),
    #[error("item parsing is not implemented yet")]
    Unimplemented,
}

/// Parses raw clipboard text produced by `Ctrl+C` in Path of Exile 2.
pub fn parse_item(raw: &str) -> Result<Item, ParseError> {
    if raw.trim().is_empty() {
        return Err(ParseError::EmptyInput);
    }

    Err(ParseError::Unimplemented)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_input() {
        let err = parse_item("   ").expect_err("empty text should fail");
        assert!(matches!(err, ParseError::EmptyInput));
    }
}
