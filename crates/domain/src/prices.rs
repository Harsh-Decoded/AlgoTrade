//! Price freshness (brief ALG-5 rules P3 and P7; PICK 1 and 11): when a spot price counts as stale, and the PC clock
//! limit that the 60-second rules depend on. The options' own 60 seconds (rule P2, Q-8) live in the strike choice.

use jiff::{SignedDuration, Timestamp};

use crate::market_time::{MARKET_OPEN, MarketMoment, SPOT_CLOSE, ist_timestamp};
use crate::strike::MAX_PRICE_AGE;

/// Rule P3 (PICK 1): the same 60 seconds as the options' (Q-8). A spot the exchange has not updated in the last 60 s
/// of market hours is stale; with a stale spot no strike or hedge can be chosen, so nothing new opens.
pub const SPOT_MAX_AGE: SignedDuration = MAX_PRICE_AGE;

/// Rule P7 (PICK 11): a price whose exchange time is more than 5 s ahead of the PC clock counts as stale, because the
/// 60-second rules measure ages on the PC clock. The screens then say "Check the PC clock".
pub const MAX_CLOCK_LEAD: SignedDuration = SignedDuration::from_secs(5);

/// Rule P7: whether an exchange time `at` is more than 5 s ahead of the PC clock's `now`.
pub fn is_ahead_of_clock(at: Timestamp, now: Timestamp) -> bool {
    at.duration_since(now) > MAX_CLOCK_LEAD
}

/// What a spot price is worth at a moment (rule P3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotFreshness {
    /// Outside market hours: the price is the last one of a session, and freshness does not apply.
    MarketClosed,
    /// The market opened less than 60 s ago and the exchange has not updated the price since: what is held is the
    /// previous session's price. Nothing can be chosen from it yet; it turns stale 60 s after the open (rule C6).
    Opening,
    /// Updated by the exchange within the last 60 s.
    Fresh,
    /// From 15:30, while the options still trade until 15:45: spot stands still, and this is its last price of 15:30 (or
    /// the closing price that follows it), updated no earlier than 60 s before 15:30 (brief ALG-24 N5, N9).
    Ended,
    /// Not updated by the exchange in the last 60 s in which spot moves, or no price at all.
    Stale,
    /// Its exchange time is more than 5 s ahead of the PC clock (rule P7): it counts as stale.
    AheadOfClock,
}

impl SpotFreshness {
    /// Whether a strike or a hedge may be chosen from this price.
    pub fn is_usable(self) -> bool {
        matches!(self, SpotFreshness::Fresh | SpotFreshness::Ended)
    }

    /// The stable name for logs and the screens.
    pub const fn as_str(self) -> &'static str {
        match self {
            SpotFreshness::MarketClosed => "market_closed",
            SpotFreshness::Opening => "opening",
            SpotFreshness::Fresh => "fresh",
            SpotFreshness::Ended => "ended",
            SpotFreshness::Stale => "stale",
            SpotFreshness::AheadOfClock => "ahead_of_clock",
        }
    }
}

/// Rule P3: how fresh a spot price last updated by the exchange at `updated_at` is at `moment`. An update from before
/// today's open counts as no update: the first minute after the open is the price's grace, as in rule C6. From 15:30
/// spot stands still, so its age is measured at 15:30 (brief ALG-24 N5).
pub fn spot_freshness(moment: &MarketMoment, updated_at: Option<Timestamp>) -> SpotFreshness {
    if !moment.is_market_open() {
        return SpotFreshness::MarketClosed;
    }
    let now = moment.at;
    if updated_at.is_some_and(|at| is_ahead_of_clock(at, now)) {
        return SpotFreshness::AheadOfClock;
    }
    let open = ist_timestamp(moment.date, MARKET_OPEN);
    if !moment.is_spot_open() {
        let ends = ist_timestamp(moment.date, SPOT_CLOSE);
        let is_last = updated_at.is_some_and(|at| ends.duration_since(at) <= SPOT_MAX_AGE);
        return if is_last { SpotFreshness::Ended } else { SpotFreshness::Stale };
    }
    match updated_at.filter(|at| *at >= open) {
        Some(at) if now.duration_since(at) > SPOT_MAX_AGE => SpotFreshness::Stale,
        Some(_) => SpotFreshness::Fresh,
        None if now.duration_since(open) > SPOT_MAX_AGE => SpotFreshness::Stale,
        None => SpotFreshness::Opening,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Time, date};

    use super::*;
    use crate::market_time::TradingCalendar;

    fn ist(day: i8, h: i8, m: i8, s: i8) -> Timestamp {
        ist_timestamp(date(2026, 12, day), Time::constant(h, m, s, 0))
    }

    /// Mon 14 Dec 2026, a trading day; Wed 16 Dec a made-up holiday.
    fn at(day: i8, h: i8, m: i8, s: i8) -> MarketMoment {
        TradingCalendar::new([date(2026, 12, 16)]).moment(ist(day, h, m, s))
    }

    #[test]
    fn p3_a_spot_updated_in_the_last_60_seconds_is_fresh_and_one_not_updated_for_longer_is_stale() {
        let updated = Some(ist(14, 10, 41, 7));
        assert_eq!(spot_freshness(&at(14, 10, 41, 30), updated), SpotFreshness::Fresh);
        assert_eq!(spot_freshness(&at(14, 10, 42, 7), updated), SpotFreshness::Fresh, "exactly 60 s old");
        assert_eq!(spot_freshness(&at(14, 10, 42, 8), updated), SpotFreshness::Stale);
        assert_eq!(spot_freshness(&at(14, 10, 42, 8), None), SpotFreshness::Stale, "no price at all");
        assert!(SpotFreshness::Fresh.is_usable());
        assert!(!SpotFreshness::Stale.is_usable());
    }

    #[test]
    fn p3_freshness_does_not_apply_outside_market_hours() {
        let close = Some(ist(14, 15, 29, 59));
        assert_eq!(spot_freshness(&at(14, 16, 5, 12), close), SpotFreshness::MarketClosed);
        assert_eq!(spot_freshness(&at(15, 9, 14, 59), close), SpotFreshness::MarketClosed, "before the open");
        assert_eq!(spot_freshness(&at(16, 11, 0, 0), close), SpotFreshness::MarketClosed, "a holiday");
        assert_eq!(spot_freshness(&at(19, 11, 0, 0), close), SpotFreshness::MarketClosed, "a Saturday");
        assert!(!SpotFreshness::MarketClosed.is_usable());
    }

    #[test]
    fn p3_the_first_minute_after_the_open_waits_for_the_first_update() {
        let yesterdays_close = Some(ist(14, 15, 29, 59));
        assert_eq!(spot_freshness(&at(15, 9, 15, 0), yesterdays_close), SpotFreshness::Opening);
        assert_eq!(spot_freshness(&at(15, 9, 16, 0), yesterdays_close), SpotFreshness::Opening, "60 s after the open");
        assert_eq!(spot_freshness(&at(15, 9, 16, 1), yesterdays_close), SpotFreshness::Stale);
        assert_eq!(spot_freshness(&at(15, 9, 15, 30), None), SpotFreshness::Opening);
        assert_eq!(spot_freshness(&at(15, 9, 15, 3), Some(ist(15, 9, 15, 1))), SpotFreshness::Fresh);
        assert!(!SpotFreshness::Opening.is_usable());
    }

    #[test]
    fn n5_n9_from_15_30_the_last_price_of_the_day_stays_usable_until_the_close() {
        let last = Some(ist(14, 15, 29, 59));
        assert_eq!(spot_freshness(&at(14, 15, 29, 59), last), SpotFreshness::Fresh);
        assert_eq!(spot_freshness(&at(14, 15, 30, 0), last), SpotFreshness::Ended);
        assert_eq!(spot_freshness(&at(14, 15, 30, 36), last), SpotFreshness::Ended, "the last candle's message");
        assert_eq!(spot_freshness(&at(14, 15, 44, 59), last), SpotFreshness::Ended, "it stands still, not stale");
        let closing_price = Some(ist(14, 15, 39, 12));
        assert_eq!(spot_freshness(&at(14, 15, 41, 0), closing_price), SpotFreshness::Ended);
        assert_eq!(spot_freshness(&at(14, 15, 45, 0), last), SpotFreshness::MarketClosed);
        assert!(SpotFreshness::Ended.is_usable());
    }

    #[test]
    fn n9_a_spot_that_stopped_before_15_30_is_not_its_last_price() {
        let now = at(14, 15, 30, 36);
        assert_eq!(spot_freshness(&now, Some(ist(14, 15, 29, 0))), SpotFreshness::Ended, "60 s before 15:30");
        assert_eq!(spot_freshness(&now, Some(ist(14, 15, 28, 59))), SpotFreshness::Stale, "prices were lost");
        assert_eq!(spot_freshness(&now, Some(ist(11, 15, 29, 59))), SpotFreshness::Stale, "the last trading day's");
        assert_eq!(spot_freshness(&now, None), SpotFreshness::Stale, "no price at all");
        assert_eq!(spot_freshness(&now, Some(ist(14, 15, 30, 50))), SpotFreshness::AheadOfClock);
    }

    #[test]
    fn p7_a_price_time_more_than_5_seconds_ahead_of_the_pc_clock_counts_as_stale() {
        let now = at(14, 11, 24, 31);
        assert_eq!(spot_freshness(&now, Some(ist(14, 11, 24, 36))), SpotFreshness::Fresh, "5 s ahead is allowed");
        assert_eq!(spot_freshness(&now, Some(ist(14, 11, 24, 37))), SpotFreshness::AheadOfClock);
        assert!(!SpotFreshness::AheadOfClock.is_usable());
        assert!(is_ahead_of_clock(ist(14, 11, 24, 37), now.at));
        assert!(!is_ahead_of_clock(ist(14, 11, 24, 36), now.at));
        assert!(!is_ahead_of_clock(ist(14, 11, 20, 0), now.at), "an old price is not ahead");
    }

    #[test]
    fn freshness_has_stable_names() {
        let names = [
            SpotFreshness::MarketClosed,
            SpotFreshness::Opening,
            SpotFreshness::Fresh,
            SpotFreshness::Ended,
            SpotFreshness::Stale,
            SpotFreshness::AheadOfClock,
        ]
        .map(SpotFreshness::as_str);
        assert_eq!(names, ["market_closed", "opening", "fresh", "ended", "stale", "ahead_of_clock"]);
    }
}
