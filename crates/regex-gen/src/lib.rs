//! Regular expression generator and minimizer for PoE 2 stash, vendor, and waystone search.

use thiserror::Error;

/// Maximum length of the in-game search box in Path of Exile 2.
pub const MAX_SEARCH_LENGTH: usize = 250;

/// Errors returned by the regex builder and minimizer.
#[derive(Debug, Error)]
pub enum RegexError {
    #[error("generated regex length ({len}) exceeds game limit ({limit})")]
    LimitExceeded { len: usize, limit: usize },
}

/// Validates that a generated regex fits inside the in-game search limit.
pub fn validate_length(pattern: &str) -> Result<(), RegexError> {
    let len = pattern.chars().count();
    if len > MAX_SEARCH_LENGTH {
        return Err(RegexError::LimitExceeded {
            len,
            limit: MAX_SEARCH_LENGTH,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_character_limit() {
        assert!(validate_length("rarity|quant").is_ok());
        let too_long = "a".repeat(MAX_SEARCH_LENGTH + 1);
        assert!(matches!(
            validate_length(&too_long),
            Err(RegexError::LimitExceeded { .. })
        ));
    }
}
