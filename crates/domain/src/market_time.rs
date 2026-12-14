//! Market time (addendum C.8; plan p.17 "A normal trading day"): the exchange time zone, the NSE and BSE F&O session
//! from 09:15 to 15:30 IST, and the trading days of the trading calendar. Times are stored in UTC and turned into IST
//! only to apply these rules.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;

/// The session opens at 09:15:00 IST. NSE and BSE share market hours (plan decision 17).
pub const MARKET_OPEN: Time = Time::constant(9, 15, 0, 0);

/// The session closes at 15:30:00 IST: from this moment the market is closed and no order can be placed.
pub const MARKET_CLOSE: Time = Time::constant(15, 30, 0, 0);

/// The exchange time zone, Asia/Kolkata (addendum C.8). The time zone data is bundled with the app, so this never
/// depends on the computer's own copy.
pub fn market_time_zone() -> TimeZone {
    static ZONE: LazyLock<TimeZone> =
        LazyLock::new(|| TimeZone::get("Asia/Kolkata").expect("the bundled time zone data holds Asia/Kolkata"));
    ZONE.clone()
}

/// The moment `date` at `time` IST.
pub fn ist_timestamp(date: Date, time: Time) -> Timestamp {
    date.to_datetime(time)
        .to_zoned_datetime(market_time_zone())
        .expect("every IST time exists, because IST has no daylight saving")
        .timestamp()
}

/// One moment seen in market terms: its IST date and time, and whether that date is a trading day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarketMoment {
    pub at: Timestamp,
    pub date: Date,
    pub time: Time,
    pub is_trading_day: bool,
}

impl MarketMoment {
    /// Whether the market is open: a trading day, from 09:15:00 up to (not including) 15:30:00 IST.
    pub fn is_market_open(&self) -> bool {
        self.is_trading_day && self.time >= MARKET_OPEN && self.time < MARKET_CLOSE
    }

    /// Whether this is a trading day at or after `time` and before the close: the window in which a timed action
    /// set for `time` (such as the 15:15 hedge) is due.
    pub fn is_at_or_after(&self, time: Time) -> bool {
        self.is_market_open() && self.time >= time
    }
}

/// The trading calendar: Monday to Friday, except the exchange holidays it lists. Special sessions (such as Muhurat
/// trading) are not modelled in this version; they come with the trading calendar brief (decision 0026).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradingCalendar {
    holidays: BTreeSet<Date>,
}

impl TradingCalendar {
    pub fn new(holidays: impl IntoIterator<Item = Date>) -> Self {
        Self { holidays: holidays.into_iter().collect() }
    }

    pub fn is_trading_day(&self, date: Date) -> bool {
        !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) && !self.holidays.contains(&date)
    }

    /// The first trading day after `date`.
    pub fn next_trading_day(&self, date: Date) -> Date {
        let mut day = date;
        loop {
            day = day.tomorrow().expect("trading dates are far from the end of the calendar");
            if self.is_trading_day(day) {
                return day;
            }
        }
    }

    /// The last trading day before `date`. "The trading day before expiry" skips weekends and holidays (plan p.18).
    pub fn previous_trading_day(&self, date: Date) -> Date {
        let mut day = date;
        loop {
            day = day.yesterday().expect("trading dates are far from the start of the calendar");
            if self.is_trading_day(day) {
                return day;
            }
        }
    }

    /// `at` in market terms.
    pub fn moment(&self, at: Timestamp) -> MarketMoment {
        let local = at.to_zoned_datetime(market_time_zone()).datetime();
        let date = local.date();
        MarketMoment { at, date, time: local.time(), is_trading_day: self.is_trading_day(date) }
    }

    /// The next time the market opens after `at`: 09:15 on the same trading day if `at` is earlier, otherwise 09:15
    /// on the next trading day. A message received while the market is closed is matched then (plan p.17).
    pub fn next_open(&self, at: Timestamp) -> Timestamp {
        let moment = self.moment(at);
        let date = if moment.is_trading_day && moment.time < MARKET_OPEN {
            moment.date
        } else {
            self.next_trading_day(moment.date)
        };
        ist_timestamp(date, MARKET_OPEN)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn ist(text: &str) -> Timestamp {
        let local: jiff::civil::DateTime = text.parse().unwrap();
        ist_timestamp(local.date(), local.time())
    }

    /// The plan's sample expiry week (plan p.18) with a made-up holiday on Wed 25 Nov 2026.
    fn calendar() -> TradingCalendar {
        TradingCalendar::new([date(2026, 11, 25)])
    }

    #[test]
    fn ist_is_utc_plus_five_thirty() {
        assert_eq!(ist("2026-12-14T09:15:00"), "2026-12-14T03:45:00Z".parse::<Timestamp>().unwrap());
    }

    #[test]
    fn weekends_and_listed_holidays_are_not_trading_days() {
        let calendar = calendar();
        assert!(calendar.is_trading_day(date(2026, 11, 26)), "Thursday");
        assert!(!calendar.is_trading_day(date(2026, 11, 25)), "holiday");
        assert!(!calendar.is_trading_day(date(2026, 11, 28)), "Saturday");
        assert!(!calendar.is_trading_day(date(2026, 11, 29)), "Sunday");
    }

    #[test]
    fn the_next_and_previous_trading_days_skip_weekends_and_holidays() {
        let calendar = calendar();
        assert_eq!(calendar.next_trading_day(date(2026, 11, 27)), date(2026, 11, 30), "Friday to Monday");
        assert_eq!(calendar.next_trading_day(date(2026, 11, 24)), date(2026, 11, 26), "over the holiday");
        assert_eq!(calendar.previous_trading_day(date(2026, 11, 30)), date(2026, 11, 27), "Monday to Friday");
        assert_eq!(calendar.previous_trading_day(date(2026, 11, 26)), date(2026, 11, 24), "over the holiday");
    }

    #[test]
    fn the_market_is_open_from_09_15_up_to_15_30_on_trading_days() {
        let calendar = calendar();
        assert!(!calendar.moment(ist("2026-11-26T09:14:59")).is_market_open());
        assert!(calendar.moment(ist("2026-11-26T09:15:00")).is_market_open());
        assert!(calendar.moment(ist("2026-11-26T15:29:59")).is_market_open());
        assert!(!calendar.moment(ist("2026-11-26T15:30:00")).is_market_open(), "closed from 15:30:00");
        assert!(!calendar.moment(ist("2026-11-25T11:00:00")).is_market_open(), "holiday");
        assert!(!calendar.moment(ist("2026-11-28T11:00:00")).is_market_open(), "Saturday");
    }

    #[test]
    fn a_moment_knows_its_ist_date_across_utc_midnight() {
        // 00:30 IST on Thursday is still Wednesday in UTC.
        let moment = calendar().moment("2026-11-25T19:00:00Z".parse().unwrap());
        assert_eq!(moment.date, date(2026, 11, 26));
        assert_eq!(moment.time, Time::constant(0, 30, 0, 0));
    }

    #[test]
    fn a_timed_action_is_due_from_its_time_until_the_close() {
        let calendar = calendar();
        let hedge_time = Time::constant(15, 15, 0, 0);
        assert!(!calendar.moment(ist("2026-11-26T15:14:59")).is_at_or_after(hedge_time));
        assert!(calendar.moment(ist("2026-11-26T15:15:00")).is_at_or_after(hedge_time));
        assert!(!calendar.moment(ist("2026-11-26T15:30:00")).is_at_or_after(hedge_time), "market closed");
    }

    #[test]
    fn the_next_open_is_09_15_on_the_next_trading_day() {
        let calendar = calendar();
        // The 15:29 candle closes at 15:30; its message is matched at 09:15 on the next trading day (plan p.17).
        assert_eq!(calendar.next_open(ist("2026-11-27T15:30:00")), ist("2026-11-30T09:15:00"), "Friday to Monday");
        assert_eq!(calendar.next_open(ist("2026-11-24T16:00:00")), ist("2026-11-26T09:15:00"), "over the holiday");
        assert_eq!(calendar.next_open(ist("2026-11-26T08:00:00")), ist("2026-11-26T09:15:00"), "same morning");
    }
}
