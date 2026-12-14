//! The overnight hedge (plan p.17 "A normal trading day", decision 4; brief ALG-4 E1-E5, decision 0026).
//!
//! At 15:15 a run holding a position buys a cheap protective option 3% away from spot, of the same quantity; at 09:16
//! the next trading day it is sold. Which hedge goes with which position change is decided by the run (see
//! [`crate::run`]); this module holds the settings and the choice of option and strike.

use jiff::civil::Time;
use rust_decimal::Decimal;

use crate::orders::OptionType;
use crate::side::Direction;

/// The plan's hedge distance: 3% from spot (decision 4).
pub const PLAN_HEDGE_DISTANCE_PERCENT: Decimal = Decimal::from_parts(3, 0, 0, false, 0);
/// The plan's hedge buy time: 15:15 IST (decision 4).
pub const PLAN_HEDGE_BUY_TIME: Time = Time::constant(15, 15, 0, 0);
/// The plan's hedge sell time: 09:16 IST the next trading day (decision 4).
pub const PLAN_HEDGE_SELL_TIME: Time = Time::constant(9, 16, 0, 0);

/// Whether a run buys the overnight hedge (a run setting, plan p.23).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HedgeMode {
    On,
    Off,
}

/// A run's hedge settings (addendum C.12), with the plan's values as defaults: on, 3%, 15:15, 09:16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HedgeSettings {
    pub mode: HedgeMode,
    pub distance_percent: Decimal,
    pub buy_at: Time,
    pub sell_at: Time,
}

impl Default for HedgeSettings {
    fn default() -> Self {
        Self {
            mode: HedgeMode::On,
            distance_percent: PLAN_HEDGE_DISTANCE_PERCENT,
            buy_at: PLAN_HEDGE_BUY_TIME,
            sell_at: PLAN_HEDGE_SELL_TIME,
        }
    }
}

/// The option the hedge of a position buys (rule E1): a put below spot for a Long, a call above spot for a Short.
pub const fn hedge_option(protects: Direction) -> OptionType {
    match protects {
        Direction::Long => OptionType::Put,
        Direction::Short => OptionType::Call,
    }
}

/// The price level the hedge aims at (rule E1): spot less the distance for a Long, spot plus it for a Short.
pub fn hedge_level(spot: Decimal, protects: Direction, distance_percent: Decimal) -> Decimal {
    let distance = spot * distance_percent / Decimal::ONE_HUNDRED;
    match protects {
        Direction::Long => spot - distance,
        Direction::Short => spot + distance,
    }
}

/// The hedge strike (rule E2): the listed strike nearest to the hedge level. Exactly halfway between two strikes:
/// the one further from spot, which is the cheaper option (decision 0026, PICK 4). `None` when no strike is listed.
pub fn hedge_strike(level: Decimal, spot: Decimal, strikes: impl IntoIterator<Item = Decimal>) -> Option<Decimal> {
    strikes.into_iter().min_by(|a, b| {
        (*a - level).abs().cmp(&(*b - level).abs()).then_with(|| (*b - spot).abs().cmp(&(*a - spot).abs()))
    })
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    fn strikes(from: i64, to: i64, gap: i64) -> Vec<Decimal> {
        (from..=to).step_by(usize::try_from(gap).unwrap()).map(Decimal::from).collect()
    }

    #[test]
    fn the_plan_defaults_are_on_3_percent_15_15_and_09_16() {
        let settings = HedgeSettings::default();
        assert_eq!(settings.mode, HedgeMode::On);
        assert_eq!(settings.distance_percent, dec!(3));
        assert_eq!(settings.buy_at, Time::constant(15, 15, 0, 0));
        assert_eq!(settings.sell_at, Time::constant(9, 16, 0, 0));
    }

    #[test]
    fn a_long_is_hedged_with_a_put_below_spot_and_a_short_with_a_call_above() {
        assert_eq!(hedge_option(Direction::Long), OptionType::Put);
        assert_eq!(hedge_option(Direction::Short), OptionType::Call);
        assert_eq!(hedge_level(dec!(24250), Direction::Long, dec!(3)), dec!(23522.50));
        assert_eq!(hedge_level(dec!(24250), Direction::Short, dec!(3)), dec!(24977.50));
    }

    #[test]
    fn plan_example_3_percent_below_24250_is_about_23500() {
        let level = hedge_level(dec!(24250), Direction::Long, dec!(3));
        assert_eq!(hedge_strike(level, dec!(24250), strikes(23000, 25000, 50)), Some(dec!(23500)));
        let level = hedge_level(dec!(24250), Direction::Short, dec!(3));
        assert_eq!(hedge_strike(level, dec!(24250), strikes(23000, 26000, 50)), Some(dec!(25000)));
    }

    #[test]
    fn a_level_exactly_halfway_takes_the_strike_further_from_spot() {
        // Spot 25000: 3% below is 24250 exactly; with a 100-point gap 24200 and 24300 are equally near 24250.
        let list = strikes(24000, 26000, 100);
        let below = hedge_level(dec!(25000), Direction::Long, dec!(3));
        assert_eq!(below, dec!(24250));
        assert_eq!(hedge_strike(below, dec!(25000), list.clone()), Some(dec!(24200)), "the cheaper put");
        let above = hedge_level(dec!(25000), Direction::Short, dec!(3));
        assert_eq!(above, dec!(25750));
        assert_eq!(hedge_strike(above, dec!(25000), list), Some(dec!(25800)), "the cheaper call");
    }

    #[test]
    fn no_hedge_strike_when_none_is_listed() {
        assert_eq!(hedge_strike(dec!(23522.5), dec!(24250), []), None);
    }
}
