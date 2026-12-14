//! Strategy and instrument codes, as alerts name them ("DEMO", "NIFTY").

use std::fmt;

/// The longest code accepted, in characters.
pub const MAX_CODE_LEN: usize = 32;

/// A strategy or instrument code: 1 to 32 of A-Z, 0-9, `_` and `-`. Kept in upper case, so "nifty" and "NIFTY" name
/// the same instrument.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Code(String);

/// Why a text is not a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error("is empty")]
    Empty,
    #[error("is longer than {MAX_CODE_LEN} characters")]
    TooLong,
    #[error("may only hold letters, digits, '_' and '-'")]
    BadCharacter,
}

impl Code {
    /// Reads a code; spaces around it are dropped and letters are upper-cased.
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CodeError::Empty);
        }
        if text.chars().count() > MAX_CODE_LEN {
            return Err(CodeError::TooLong);
        }
        if !text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(CodeError::BadCharacter);
        }
        Ok(Self(text.to_ascii_uppercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_code_in_any_letter_case_and_keeps_it_upper_case() {
        assert_eq!(Code::parse(" nifty ").unwrap().as_str(), "NIFTY");
        assert_eq!(Code::parse("ADC_TF-1").unwrap().as_str(), "ADC_TF-1");
    }

    #[test]
    fn rejects_empty_long_and_odd_codes() {
        assert_eq!(Code::parse("  "), Err(CodeError::Empty));
        assert_eq!(Code::parse(&"A".repeat(MAX_CODE_LEN + 1)), Err(CodeError::TooLong));
        assert!(Code::parse(&"A".repeat(MAX_CODE_LEN)).is_ok());
        assert_eq!(Code::parse("NIFTY 50"), Err(CodeError::BadCharacter));
        assert_eq!(Code::parse("NIFTÝ"), Err(CodeError::BadCharacter));
    }
}
