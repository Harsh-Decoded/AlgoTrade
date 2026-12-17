//! Live orders (brief ALG-9 B9, C4, C6, C7; Q-22, decision 0037; PICK 100, 115 to 117): a live run's order settings,
//! the price of a limit order and what comes after a try that did not fill in full. The rules of a run know no paper
//! or live (addendum C.11): only the engine's live order route uses these.

use rust_decimal::Decimal;
use thiserror::Error;

use crate::orders::OrderSide;

/// PICK 115: a limit's room from the best price is 0% to 5%, in steps of 0.1%.
pub const MAX_LIMIT_ROOM_PERCENT: Decimal = Decimal::from_parts(5, 0, 0, false, 0);
/// PICK 115: an unfilled order is cancelled and sent again after 5 to 60 seconds (the plan's fill check is every 10
/// to 15 seconds, safety rule 4).
pub const MIN_RETRY_AFTER_SECS: u32 = 5;
pub const MAX_RETRY_AFTER_SECS: u32 = 60;
/// PICK 115: 0 to 5 tries at the new best price before the market order (Limit runs only).
pub const MAX_RETRIES_AT_BEST: u32 = 5;

/// How a live run's orders go to the broker (B9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveOrderType {
    /// At the best price made worse by the run's room (C4); unfilled, at the new best price, then as a market order.
    Limit,
    /// With no price; unfilled, once more as a market order (PICK 117).
    Market,
}

impl LiveOrderType {
    pub const fn as_str(self) -> &'static str {
        match self {
            LiveOrderType::Limit => "limit",
            LiveOrderType::Market => "market",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [LiveOrderType::Limit, LiveOrderType::Market].into_iter().find(|kind| kind.as_str() == text)
    }
}

/// A live run's order settings (B9, PICK 115), with the brief's defaults: Limit, room 1%, retry after 10 s, 1 try at
/// the new best price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveOrders {
    pub order_type: LiveOrderType,
    pub limit_room_percent: Decimal,
    pub retry_after_secs: u32,
    pub retries_at_best: u32,
}

impl Default for LiveOrders {
    fn default() -> Self {
        Self {
            order_type: LiveOrderType::Limit,
            limit_room_percent: Decimal::ONE,
            retry_after_secs: 10,
            retries_at_best: 1,
        }
    }
}

/// What is wrong with a live order setting, in the words the form shows next to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LiveSettingError {
    #[error("Use 0% to 5%, with at most one decimal place.")]
    LimitRoom,
    #[error("Use a whole number of seconds from 5 to 60.")]
    RetryAfter,
    #[error("Use a whole number from 0 to 5.")]
    RetriesAtBest,
}

/// PICK 115: 0% to 5%, at most one decimal place.
pub fn check_limit_room(percent: Decimal) -> Result<Decimal, LiveSettingError> {
    let in_range = (Decimal::ZERO..=MAX_LIMIT_ROOM_PERCENT).contains(&percent);
    let one_place = (percent * Decimal::TEN).fract().is_zero();
    if in_range && one_place { Ok(percent.normalize()) } else { Err(LiveSettingError::LimitRoom) }
}

/// PICK 115: whole seconds from 5 to 60.
pub fn check_retry_after(secs: i64) -> Result<u32, LiveSettingError> {
    u32::try_from(secs)
        .ok()
        .filter(|secs| (MIN_RETRY_AFTER_SECS..=MAX_RETRY_AFTER_SECS).contains(secs))
        .ok_or(LiveSettingError::RetryAfter)
}

/// PICK 115: 0 to 5 tries at the new best price.
pub fn check_retries_at_best(tries: i64) -> Result<u32, LiveSettingError> {
    u32::try_from(tries).ok().filter(|tries| *tries <= MAX_RETRIES_AT_BEST).ok_or(LiveSettingError::RetriesAtBest)
}

/// C4 (PICK 100): a limit's price from the best ask (a buy) or best bid (a sell), made worse by `room_percent` so the
/// order still fills when the price moves a little, rounded to the tick: up for a buy, down for a sell. With any room
/// it is at least one tick from the best price; with 0% it is the best price itself. A sell never goes below one tick
/// (the lowest price an option can trade at). `None` when the best price or the tick is not above zero.
pub fn limit_price(side: OrderSide, best: Decimal, room_percent: Decimal, tick: Decimal) -> Option<Decimal> {
    if best <= Decimal::ZERO || tick <= Decimal::ZERO {
        return None;
    }
    let room = best * room_percent / Decimal::ONE_HUNDRED;
    let has_room = room_percent > Decimal::ZERO;
    let price = match side {
        OrderSide::Buy => {
            let price = ticks_up(best + room, tick);
            if has_room { price.max(ticks_up(best, tick) + tick) } else { ticks_up(best, tick) }
        }
        OrderSide::Sell => {
            let price = ticks_down(best - room, tick);
            let price = if has_room { price.min(ticks_down(best, tick) - tick) } else { ticks_down(best, tick) };
            price.max(tick)
        }
    };
    Some(price.normalize())
}

/// The smallest multiple of `tick` that is not below `price`.
fn ticks_up(price: Decimal, tick: Decimal) -> Decimal {
    (price / tick).ceil() * tick
}

/// The largest multiple of `tick` that is not above `price`.
fn ticks_down(price: Decimal, tick: Decimal) -> Decimal {
    (price / tick).floor() * tick
}

/// What one try of a leg's order is (C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryKind {
    /// A limit at the best price of the moment (C4).
    Limit,
    /// A market order: no price.
    Market,
}

impl TryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            TryKind::Limit => "limit",
            TryKind::Market => "market",
        }
    }
}

/// What comes after a try that did not fill in full (C6, PICK 117).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextTry {
    Send(TryKind),
    /// Every try is used: the leg has failed and the run's rules act (safety rule 5).
    LegFailed,
}

impl LiveOrders {
    /// The first try: a limit on a Limit run, a market order on a Market run.
    pub const fn first_try(&self) -> TryKind {
        match self.order_type {
            LiveOrderType::Limit => TryKind::Limit,
            LiveOrderType::Market => TryKind::Market,
        }
    }

    /// The most tries a leg's order gets: on a Limit run the first limit, its tries at the new best price and one market
    /// order; on a Market run two market orders.
    pub const fn tries_at_most(&self) -> u32 {
        match self.order_type {
            LiveOrderType::Limit => self.retries_at_best + 2,
            LiveOrderType::Market => 2,
        }
    }

    /// What follows when `tries_made` tries (counted from 1, a limit that found no fresh price included) have not filled
    /// the order in full.
    pub const fn next_try(&self, tries_made: u32) -> NextTry {
        let at_most = self.tries_at_most();
        if tries_made >= at_most {
            return NextTry::LegFailed;
        }
        match self.order_type {
            LiveOrderType::Limit if tries_made + 1 < at_most => NextTry::Send(TryKind::Limit),
            LiveOrderType::Limit | LiveOrderType::Market => NextTry::Send(TryKind::Market),
        }
    }
}

/// B5 (PICK 96): what a run booked since it started in its mode: a change of mode starts its money afresh, so what it
/// booked before the change no longer counts (paper and real money never add up).
pub fn booked_since_start(booked_in_all: Decimal, booked_before_start: Decimal) -> Decimal {
    booked_in_all - booked_before_start
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    const TICK: Decimal = Decimal::from_parts(5, 0, 0, false, 2);

    #[test]
    fn b9_the_defaults_are_limit_one_percent_ten_seconds_and_one_try_at_the_best_price() {
        let orders = LiveOrders::default();
        assert_eq!(orders.order_type, LiveOrderType::Limit);
        assert_eq!((orders.limit_room_percent, orders.retry_after_secs, orders.retries_at_best), (dec!(1), 10, 1));
        assert_eq!(LiveOrderType::parse("market"), Some(LiveOrderType::Market));
        assert_eq!(LiveOrderType::parse("Limit"), None);
    }

    #[test]
    fn pick_115_the_settings_stay_within_their_limits() {
        assert_eq!(check_limit_room(dec!(0)), Ok(dec!(0)));
        assert_eq!(check_limit_room(dec!(1.0)), Ok(dec!(1)));
        assert_eq!(check_limit_room(dec!(0.1)), Ok(dec!(0.1)));
        assert_eq!(check_limit_room(dec!(5)), Ok(dec!(5)));
        for bad in [dec!(-0.1), dec!(5.1), dec!(1.25)] {
            assert_eq!(check_limit_room(bad), Err(LiveSettingError::LimitRoom));
        }
        assert_eq!(check_retry_after(5), Ok(5));
        assert_eq!(check_retry_after(60), Ok(60));
        for bad in [4, 61, -10] {
            assert_eq!(check_retry_after(bad), Err(LiveSettingError::RetryAfter));
        }
        assert_eq!(check_retries_at_best(0), Ok(0));
        assert_eq!(check_retries_at_best(5), Ok(5));
        for bad in [6, -1] {
            assert_eq!(check_retries_at_best(bad), Err(LiveSettingError::RetriesAtBest));
        }
    }

    #[test]
    fn c4_a_limit_is_the_best_price_made_worse_by_the_room_and_rounded_to_the_tick() {
        // The brief's example: the best ask 182.45 at 1% becomes 184.30 (184.2745 rounded up).
        assert_eq!(limit_price(OrderSide::Buy, dec!(182.45), dec!(1), TICK), Some(dec!(184.30)));
        // A sell: the best bid 170.10 less 1% is 168.399, rounded down to 168.35.
        assert_eq!(limit_price(OrderSide::Sell, dec!(170.10), dec!(1), TICK), Some(dec!(168.35)));
        // 5%: 200 becomes 210 for a buy and 190 for a sell.
        assert_eq!(limit_price(OrderSide::Buy, dec!(200), dec!(5), TICK), Some(dec!(210)));
        assert_eq!(limit_price(OrderSide::Sell, dec!(200), dec!(5), TICK), Some(dec!(190)));
    }

    #[test]
    fn c4_with_any_room_a_limit_is_at_least_one_tick_from_the_best_price_and_with_none_it_is_the_best_price() {
        // 1% of 3.20 is 0.032, less than a tick: one tick all the same.
        assert_eq!(limit_price(OrderSide::Buy, dec!(3.20), dec!(1), TICK), Some(dec!(3.25)));
        assert_eq!(limit_price(OrderSide::Sell, dec!(3.20), dec!(1), TICK), Some(dec!(3.15)));
        assert_eq!(limit_price(OrderSide::Buy, dec!(182.45), dec!(0), TICK), Some(dec!(182.45)));
        assert_eq!(limit_price(OrderSide::Sell, dec!(170.10), dec!(0), TICK), Some(dec!(170.10)));
    }

    #[test]
    fn c4_a_sell_never_goes_below_one_tick_and_no_price_comes_from_nothing() {
        assert_eq!(limit_price(OrderSide::Sell, dec!(0.05), dec!(1), TICK), Some(dec!(0.05)));
        assert_eq!(limit_price(OrderSide::Sell, dec!(0.10), dec!(5), TICK), Some(dec!(0.05)));
        assert_eq!(limit_price(OrderSide::Buy, dec!(0), dec!(1), TICK), None);
        assert_eq!(limit_price(OrderSide::Buy, dec!(100), dec!(1), dec!(0)), None);
    }

    #[test]
    fn c6_a_limit_run_tries_at_the_new_best_price_then_once_as_a_market_order() {
        let orders = LiveOrders::default();
        assert_eq!(orders.first_try(), TryKind::Limit);
        assert_eq!(orders.tries_at_most(), 3);
        assert_eq!(orders.next_try(1), NextTry::Send(TryKind::Limit));
        assert_eq!(orders.next_try(2), NextTry::Send(TryKind::Market));
        assert_eq!(orders.next_try(3), NextTry::LegFailed);
    }

    #[test]
    fn c6_with_no_tries_at_the_best_price_the_market_order_comes_straight_after_the_first_check() {
        let orders = LiveOrders { retries_at_best: 0, ..LiveOrders::default() };
        assert_eq!(orders.tries_at_most(), 2);
        assert_eq!(orders.next_try(1), NextTry::Send(TryKind::Market));
        assert_eq!(orders.next_try(2), NextTry::LegFailed);
    }

    #[test]
    fn c6_five_tries_at_the_best_price_make_seven_orders_at_most() {
        let orders = LiveOrders { retries_at_best: 5, ..LiveOrders::default() };
        assert_eq!(orders.tries_at_most(), 7);
        for made in 1..=5 {
            assert_eq!(orders.next_try(made), NextTry::Send(TryKind::Limit), "after {made} tries");
        }
        assert_eq!(orders.next_try(6), NextTry::Send(TryKind::Market));
        assert_eq!(orders.next_try(7), NextTry::LegFailed);
    }

    #[test]
    fn pick_117_a_market_run_sends_one_more_market_order_then_the_leg_has_failed() {
        let orders = LiveOrders { order_type: LiveOrderType::Market, retries_at_best: 3, ..LiveOrders::default() };
        assert_eq!(orders.first_try(), TryKind::Market);
        assert_eq!(orders.tries_at_most(), 2, "tries at the best price are for Limit runs only");
        assert_eq!(orders.next_try(1), NextTry::Send(TryKind::Market));
        assert_eq!(orders.next_try(2), NextTry::LegFailed);
    }

    #[test]
    fn b5_a_change_of_mode_starts_the_runs_money_afresh() {
        // Paper booked +4,250.00 before the run went live; live has since booked -1,120.50.
        assert_eq!(booked_since_start(dec!(3129.50), dec!(4250.00)), dec!(-1120.50));
        assert_eq!(booked_since_start(dec!(0), dec!(0)), dec!(0));
    }
}
