//! The side a strategy wants to hold. The app never works out Buy or Sell itself: the side comes from the strategy's
//! alert (plan, "match the side").

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Long,
    Short,
    Flat,
}

/// The text is not a side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("must be Long, Short or Flat")]
pub struct SideError;

impl Side {
    /// Reads "long", "short" or "flat" in any letter case; spaces around it are dropped.
    pub fn parse(text: &str) -> Result<Self, SideError> {
        let text = text.trim();
        [Side::Long, Side::Short, Side::Flat]
            .into_iter()
            .find(|s| text.eq_ignore_ascii_case(s.as_str()))
            .ok_or(SideError)
    }

    /// The stable lower-case name used in the database, the logs and the UI contract.
    pub const fn as_str(self) -> &'static str {
        match self {
            Side::Long => "long",
            Side::Short => "short",
            Side::Flat => "flat",
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_side_in_any_letter_case() {
        assert_eq!(Side::parse("Long"), Ok(Side::Long));
        assert_eq!(Side::parse(" SHORT "), Ok(Side::Short));
        assert_eq!(Side::parse("flat"), Ok(Side::Flat));
    }

    #[test]
    fn rejects_anything_else() {
        for text in ["", "buy", "sell", "longg", "lo ng"] {
            assert_eq!(Side::parse(text), Err(SideError), "{text:?}");
        }
    }
}
