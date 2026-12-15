//! The strategy book: every strategy as alert intake checks it (brief ALG-7 rules A6-A13, C3, C4, E4), with its secret
//! code from the computer's key store and its alert rows. The strategies service builds a new book after every change
//! and publishes it; intake takes the book in force when a message arrives, so each message is checked with the
//! settings of that moment.

use std::collections::HashMap;

use domain::code::Code;
use domain::strategy::{CandleLength, ScriptVersion, Sides, StrategyName};
use uuid::Uuid;

use crate::platform::config::Secret;

/// Where a strategy's secret code stands in the book.
#[derive(Debug, Clone)]
pub enum SecretCode {
    /// The code to compare with (rule A10; the DEMO strategy's from APP_DEMO_SECRET, rule A13).
    Known(Secret),
    /// The key store has no code for it: every message is rejected until New code makes one.
    Missing,
    /// The key store could not be read: every message is rejected; the words say why.
    Unreadable(String),
}

/// One strategy as intake checks it.
#[derive(Debug, Clone)]
pub struct BookEntry {
    pub strategy_id: Uuid,
    pub name: StrategyName,
    pub candle: CandleLength,
    pub sides: Sides,
    /// Rule A11: a retired strategy's messages are rejected like an unknown strategy's.
    pub retired: bool,
    /// Rule A13: the DEMO strategy of development builds.
    pub development: bool,
    pub secret: SecretCode,
    /// The active alert rows by name in messages (rule D2): the row's id.
    pub rows: HashMap<Code, Uuid>,
    /// The newest script copy's version label (rule E4).
    pub newest_copy: Option<ScriptVersion>,
}

impl BookEntry {
    /// The alert row of an instrument, if the strategy has one (rule C4).
    pub fn row_for(&self, instrument: &Code) -> Option<Uuid> {
        self.rows.get(instrument).copied()
    }
}

/// Every strategy, retired ones included, found by name whatever its letter case (rule A6).
#[derive(Debug, Clone, Default)]
pub struct StrategyBook {
    entries: Vec<BookEntry>,
}

impl StrategyBook {
    pub fn new(entries: Vec<BookEntry>) -> Self {
        Self { entries }
    }

    /// The strategy a message names, by its name's key ("adc tf" finds "ADC TF").
    pub fn find(&self, name: &StrategyName) -> Option<&BookEntry> {
        self.entries.iter().find(|entry| entry.name.same_as(name))
    }

    /// The strategy a claimed text names, when the text is a strategy name at all: receipts name the strategy their
    /// message claimed even when the message is rejected.
    pub fn find_claimed(&self, claimed: &str) -> Option<&BookEntry> {
        StrategyName::parse(claimed).ok().and_then(|name| self.find(&name))
    }

    /// Every known secret code, so a body that carries one in an unexpected place is still redacted before storing.
    pub fn secret_values(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter_map(|entry| match &entry.secret {
                SecretCode::Known(secret) => Some(secret.expose()),
                SecretCode::Missing | SecretCode::Unreadable(_) => None,
            })
            .collect()
    }

    pub fn entries(&self) -> &[BookEntry] {
        &self.entries
    }

    /// The strategies whose messages can be accepted: not retired, with a known secret code.
    pub fn active_count(&self) -> usize {
        self.entries.iter().filter(|entry| !entry.retired && matches!(entry.secret, SecretCode::Known(_))).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, secret: SecretCode) -> BookEntry {
        BookEntry {
            strategy_id: Uuid::new_v4(),
            name: StrategyName::parse(name).unwrap(),
            candle: CandleLength::One,
            sides: Sides::ALL,
            retired: false,
            development: false,
            secret,
            rows: HashMap::from([(Code::parse("NIFTY").unwrap(), Uuid::new_v4())]),
            newest_copy: None,
        }
    }

    #[test]
    fn a6_finds_a_strategy_whatever_the_letter_case_of_its_name() {
        let book = StrategyBook::new(vec![entry("ADC TF", SecretCode::Missing)]);
        assert!(book.find(&StrategyName::parse("adc tf").unwrap()).is_some());
        assert!(book.find_claimed("Adc Tf").is_some());
        assert!(book.find_claimed("ADC  TF").is_none(), "another name");
        assert!(book.find_claimed("ADC/TF").is_none(), "not a name");
    }

    #[test]
    fn c4_a_strategy_knows_the_rows_of_its_instruments() {
        let adc = entry("ADC TF", SecretCode::Missing);
        assert!(adc.row_for(&Code::parse("nifty").unwrap()).is_some());
        assert!(adc.row_for(&Code::parse("BANKNIFTY").unwrap()).is_none());
    }

    #[test]
    fn redacts_only_known_codes_and_counts_only_strategies_that_can_accept() {
        let mut retired = entry("OLD", SecretCode::Known(Secret::new("old-code-0123456789abcdefghijklm")));
        retired.retired = true;
        let book = StrategyBook::new(vec![
            entry("ADC TF", SecretCode::Known(Secret::new("adc-code-0123456789abcdefghijklm"))),
            entry("EMA Band", SecretCode::Unreadable("locked".to_owned())),
            retired,
        ]);
        assert_eq!(book.secret_values().len(), 2, "a retired strategy's code is still redacted");
        assert_eq!(book.active_count(), 1);
        assert!(!format!("{book:?}").contains("adc-code"), "Debug never shows a code");
    }
}
