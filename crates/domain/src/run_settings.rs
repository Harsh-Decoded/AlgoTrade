//! A strategy run's settings (plan p.23 and addendum C.12; brief ALG-8 A2 to A10, PICKs 1, 2, 4 and 6): their limits
//! and the plan's defaults. Each check gives the problem in the words the New strategy run form shows next to the
//! field.

use jiff::civil::Time;
use rust_decimal::Decimal;
use thiserror::Error;

use crate::hedge::{PLAN_HEDGE_BUY_TIME, PLAN_HEDGE_DISTANCE_PERCENT, PLAN_HEDGE_SELL_TIME};
use crate::risk::MaxLoss;

/// PICK 1: a run trades 1 to 1,000 whole lots.
pub const MAX_LOTS: u32 = 1000;
/// PICK 6: a label is 1 to 40 characters.
pub const MAX_LABEL_CHARS: usize = 40;
/// PICK 4: the hedge distance is 0.5% to 10%, with one decimal place.
pub const MIN_HEDGE_DISTANCE_PERCENT: Decimal = Decimal::from_parts(5, 0, 0, false, 1);
pub const MAX_HEDGE_DISTANCE_PERCENT: Decimal = Decimal::from_parts(10, 0, 0, false, 0);
/// PICK 4: the hedge and roll times are whole minutes from 09:16 to 15:29 IST.
pub const EARLIEST_TIMED_ACTION: Time = Time::constant(9, 16, 0, 0);
pub const LATEST_TIMED_ACTION: Time = Time::constant(15, 29, 0, 0);

/// What is wrong with a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SettingError {
    #[error("Type a label.")]
    LabelEmpty,
    #[error("Use at most 40 characters.")]
    LabelTooLong,
    #[error("Use letters, digits, spaces and # - _ . only.")]
    LabelCharacters,
    #[error("Use a whole number of lots from 1 to 1,000.")]
    Lots,
    #[error("Leave it empty for no limit, or type whole rupees above zero.")]
    MaxLoss,
    #[error("Use 0.5% to 10%, with at most one decimal place.")]
    HedgeDistance,
    #[error("Use a whole minute from 09:16 to 15:29 IST.")]
    TimedAction,
    #[error("The hedge buy time must be later than its sell time.")]
    HedgeBuyBeforeSale,
}

/// A run's label (PICK 6): 1 to 40 letters, digits, spaces and "#", "-", "_" or "."; unique among all runs, stopped
/// ones too, whatever the letter case (the engine checks that part).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLabel(String);

impl RunLabel {
    /// Reads a label as typed; spaces at either end are dropped.
    pub fn parse(text: &str) -> Result<Self, SettingError> {
        let label = text.trim();
        if label.is_empty() {
            return Err(SettingError::LabelEmpty);
        }
        if label.chars().count() > MAX_LABEL_CHARS {
            return Err(SettingError::LabelTooLong);
        }
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '#' | '-' | '_' | '.');
        if !label.chars().all(allowed) {
            return Err(SettingError::LabelCharacters);
        }
        Ok(Self(label.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What two labels must not share: the label in lower case.
    pub fn key(&self) -> String {
        self.0.to_lowercase()
    }
}

/// The label New strategy run suggests (PICK 6): "<instrument> <strategy> #<n>", with the first number no run uses.
pub fn suggested_label(instrument: &str, strategy: &str, taken: &[String]) -> String {
    let taken: Vec<String> = taken.iter().map(|label| label.to_lowercase()).collect();
    (1..)
        .map(|n| format!("{instrument} {strategy} #{n}"))
        .find(|label| !taken.contains(&label.to_lowercase()))
        .expect("some number is free")
}

/// PICK 1: 1 to 1,000 whole lots.
pub fn check_lots(lots: i64) -> Result<u32, SettingError> {
    u32::try_from(lots).ok().filter(|lots| (1..=MAX_LOTS).contains(lots)).ok_or(SettingError::Lots)
}

/// PICK 2: no limit, or a whole number of rupees above zero.
pub fn check_max_loss(rupees: Option<Decimal>) -> Result<Option<MaxLoss>, SettingError> {
    match rupees {
        None => Ok(None),
        Some(rupees) if rupees.fract().is_zero() => MaxLoss::new(rupees).map(Some).map_err(|_| SettingError::MaxLoss),
        Some(_) => Err(SettingError::MaxLoss),
    }
}

/// PICK 4: 0.5% to 10%, at most one decimal place.
pub fn check_hedge_distance(percent: Decimal) -> Result<Decimal, SettingError> {
    let in_range = (MIN_HEDGE_DISTANCE_PERCENT..=MAX_HEDGE_DISTANCE_PERCENT).contains(&percent);
    let one_place = (percent * Decimal::TEN).fract().is_zero();
    if in_range && one_place { Ok(percent.normalize()) } else { Err(SettingError::HedgeDistance) }
}

/// PICK 4: a whole minute from 09:16 to 15:29 IST.
pub fn check_timed_action(at: Time) -> Result<Time, SettingError> {
    let whole_minute = at.second() == 0 && at.subsec_nanosecond() == 0;
    if whole_minute && (EARLIEST_TIMED_ACTION..=LATEST_TIMED_ACTION).contains(&at) {
        Ok(at)
    } else {
        Err(SettingError::TimedAction)
    }
}

/// PICK 4: the hedge is bought later in the day than last night's is sold.
pub fn check_hedge_times(buy_at: Time, sell_at: Time) -> Result<(), SettingError> {
    if buy_at > sell_at { Ok(()) } else { Err(SettingError::HedgeBuyBeforeSale) }
}

/// The plan's defaults that every run starts with (p.23): hedge on at 3%, bought at 15:15 and sold at 09:16.
pub const PLAN_HEDGE_DEFAULTS: (Decimal, Time, Time) =
    (PLAN_HEDGE_DISTANCE_PERCENT, PLAN_HEDGE_BUY_TIME, PLAN_HEDGE_SELL_TIME);

#[cfg(test)]
mod tests {
    use jiff::civil::time;
    use rust_decimal_macros::dec;

    use super::*;

    #[test]
    fn pick_6_a_label_is_1_to_40_plain_characters_and_its_letter_case_does_not_make_it_new() {
        let label = RunLabel::parse("  NIFTY ADC TF #1 ").unwrap();
        assert_eq!(label.as_str(), "NIFTY ADC TF #1");
        assert_eq!(RunLabel::parse("nifty adc tf #1").unwrap().key(), label.key());
        assert_eq!(RunLabel::parse("   "), Err(SettingError::LabelEmpty));
        assert_eq!(RunLabel::parse(&"x".repeat(41)), Err(SettingError::LabelTooLong));
        assert!(RunLabel::parse(&"x".repeat(40)).is_ok());
        assert_eq!(RunLabel::parse("NIFTY/ADC"), Err(SettingError::LabelCharacters));
        assert!(RunLabel::parse("BANKNIFTY v2.1_test-#3").is_ok());
    }

    #[test]
    fn pick_6_the_suggested_label_takes_the_first_free_number() {
        let taken = vec!["NIFTY ADC TF #1".to_owned(), "nifty adc tf #2".to_owned()];
        assert_eq!(suggested_label("NIFTY", "ADC TF", &taken), "NIFTY ADC TF #3");
        assert_eq!(suggested_label("SENSEX", "EMA Band", &taken), "SENSEX EMA Band #1");
    }

    #[test]
    fn pick_1_quantity_is_1_to_1000_whole_lots() {
        assert_eq!(check_lots(77), Ok(77));
        assert_eq!(check_lots(1), Ok(1));
        assert_eq!(check_lots(1000), Ok(1000));
        for lots in [0, -1, 1001] {
            assert_eq!(check_lots(lots), Err(SettingError::Lots));
        }
    }

    #[test]
    fn pick_2_max_loss_is_empty_or_whole_rupees_above_zero() {
        assert_eq!(check_max_loss(None), Ok(None));
        assert_eq!(check_max_loss(Some(dec!(150000))).unwrap().map(MaxLoss::rupees), Some(dec!(150000)));
        for bad in [dec!(0), dec!(-5), dec!(1500.50)] {
            assert_eq!(check_max_loss(Some(bad)), Err(SettingError::MaxLoss));
        }
    }

    #[test]
    fn pick_4_hedge_distance_is_half_to_ten_percent_with_one_decimal() {
        assert_eq!(check_hedge_distance(dec!(3)), Ok(dec!(3)));
        assert_eq!(check_hedge_distance(dec!(0.5)), Ok(dec!(0.5)));
        assert_eq!(check_hedge_distance(dec!(10.0)), Ok(dec!(10)));
        for bad in [dec!(0.4), dec!(10.1), dec!(2.55)] {
            assert_eq!(check_hedge_distance(bad), Err(SettingError::HedgeDistance));
        }
    }

    #[test]
    fn pick_4_timed_actions_are_whole_minutes_from_09_16_to_15_29_and_the_buy_follows_the_sale() {
        assert_eq!(check_timed_action(time(13, 30, 0, 0)), Ok(time(13, 30, 0, 0)));
        assert!(check_timed_action(time(9, 16, 0, 0)).is_ok());
        assert!(check_timed_action(time(15, 29, 0, 0)).is_ok());
        for bad in [time(9, 15, 0, 0), time(15, 30, 0, 0), time(13, 30, 30, 0)] {
            assert_eq!(check_timed_action(bad), Err(SettingError::TimedAction));
        }
        assert_eq!(check_hedge_times(time(15, 15, 0, 0), time(9, 16, 0, 0)), Ok(()));
        assert_eq!(check_hedge_times(time(9, 16, 0, 0), time(9, 16, 0, 0)), Err(SettingError::HedgeBuyBeforeSale));
    }
}
