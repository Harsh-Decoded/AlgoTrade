//! The side a strategy wants to hold. The app never works out Buy or Sell itself: the side comes from the strategy's
//! alert (plan, "match the side"). A [`Direction`] is a side that holds a position: Long or Short, never Flat.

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

    /// The word the plan and the alert messages use: Long, Short or Flat.
    pub const fn label(self) -> &'static str {
        match self {
            Side::Long => "Long",
            Side::Short => "Short",
            Side::Flat => "Flat",
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The direction of a synthetic future: Long gains when the price rises, Short when it falls (plan p.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Long,
    Short,
}

impl Direction {
    /// The direction a side asks for; Flat asks for none.
    pub const fn of(side: Side) -> Option<Direction> {
        match side {
            Side::Long => Some(Direction::Long),
            Side::Short => Some(Direction::Short),
            Side::Flat => None,
        }
    }

    pub const fn opposite(self) -> Direction {
        match self {
            Direction::Long => Direction::Short,
            Direction::Short => Direction::Long,
        }
    }

    /// The stable lower-case name used in the database, the logs and the UI contract.
    pub const fn as_str(self) -> &'static str {
        match self {
            Direction::Long => "long",
            Direction::Short => "short",
        }
    }
}

impl fmt::Display for Direction {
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
    fn each_side_has_the_plans_word_and_reads_back_from_it() {
        for side in [Side::Long, Side::Short, Side::Flat] {
            assert_eq!(Side::parse(side.label()), Ok(side));
        }
        assert_eq!(Side::Flat.label(), "Flat");
    }

    #[test]
    fn rejects_anything_else() {
        for text in ["", "buy", "sell", "longg", "lo ng"] {
            assert_eq!(Side::parse(text), Err(SideError), "{text:?}");
        }
    }

    #[test]
    fn long_and_short_ask_for_a_direction_and_flat_for_none() {
        assert_eq!(Direction::of(Side::Long), Some(Direction::Long));
        assert_eq!(Direction::of(Side::Short), Some(Direction::Short));
        assert_eq!(Direction::of(Side::Flat), None);
        assert_eq!(Direction::Long.opposite(), Direction::Short);
        assert_eq!(Direction::Short.opposite(), Direction::Long);
    }
}
