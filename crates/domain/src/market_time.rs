//! Market time (addendum C.8; plan p.17 "A normal trading day"; decision 0050): the exchange time zone, the NSE and BSE
//! F&O session from 09:15 to 15:45 IST, the 15:30 at which spot, the last candle and the contracts expiring that day
//! end, and the trading days of the trading calendar. Times are stored in UTC and turned into IST only to apply these
//! rules.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;

/// The session opens at 09:15:00 IST. NSE and BSE share market hours (plan decision 17).
pub const MARKET_OPEN: Time = Time::constant(9, 15, 0, 0);

/// The session closes at 15:45:00 IST, since 7 December 2026: from this moment the market is closed and no order can
/// be placed (brief ALG-24 N1; decision 0050).
pub const MARKET_CLOSE: Time = Time::constant(15, 45, 0, 0);

/// Spot ends at 15:30:00 IST: the indices stand still (their closing price follows once, at about 15:40), the day's
/// last candle ends, and a contract that expires that day stops trading. The timed actions and the missing-signal
/// watch end with it (brief ALG-24 N3 to N6).
pub const SPOT_CLOSE: Time = Time::constant(15, 30, 0, 0);

/// The last candle's message is still traded until 15:32:00 IST; a later one is kept for the next open (brief ALG-24
/// N9). TradingView sends it some seconds after the candle ends.
pub const MESSAGES_TRADED_UNTIL: Time = Time::constant(15, 32, 0, 0);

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
    /// Whether the market is open: a trading day, from 09:15:00 up to (not including) 15:45:00 IST. What a run holds is
    /// guarded for this long (brief ALG-24 N2).
    pub fn is_market_open(&self) -> bool {
        self.is_open_until(MARKET_CLOSE)
    }

    /// Whether spot moves and candles form: a trading day, from 09:15:00 up to (not including) 15:30:00 IST.
    pub fn is_spot_open(&self) -> bool {
        self.is_open_until(SPOT_CLOSE)
    }

    /// Whether a message is traded when it comes: a trading day, from 09:15:00 up to (not including) 15:32:00 IST. At
    /// other times it is kept for the next open (brief ALG-24 N9).
    pub fn takes_messages(&self) -> bool {
        self.is_open_until(MESSAGES_TRADED_UNTIL)
    }

    /// Whether a timed action set for `time` (such as the 15:15 hedge) is due: a trading day, from `time` up to (not
    /// including) 15:30:00 IST (brief ALG-24 N3).
    pub fn is_timed_action_due(&self, time: Time) -> bool {
        self.is_spot_open() && self.time >= time
    }

    fn is_open_until(&self, end: Time) -> bool {
        self.is_trading_day && self.time >= MARKET_OPEN && self.time < end
    }
}

/// What the trading calendar says about one date (brief ALG-5, rules C1-C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarDay {
    /// The market is open, 09:15 to 15:45 IST.
    Trading,
    /// Saturday or Sunday: always closed. A special session on a weekend, such as Muhurat trading, counts as closed
    /// (Q-11, decision 0027).
    Weekend,
    /// A weekday holiday listed in the year's file.
    Holiday,
    /// A weekday that no year file covers: the calendar cannot say whether the market is open, so nothing new opens
    /// on it (rule C5).
    Unknown,
}

/// The trading calendar: Monday to Friday, except the exchange holidays it lists. Special sessions (such as Muhurat
/// trading) count as closed (Q-11, decision 0027): they fall on weekends or listed holidays, so the calendar needs no
/// list of them.
///
/// The app builds its calendar from the yearly holiday files ([`crate::calendar::build_calendar`]), which cover only
/// their own years. A calendar made with [`TradingCalendar::new`] or `default()` covers every year; tests and day
/// replays use those.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradingCalendar {
    holidays: BTreeSet<Date>,
    /// The years a holiday file covers; `None` covers every year.
    known_years: Option<BTreeSet<i16>>,
}

impl TradingCalendar {
    /// A calendar with these holidays that covers every year.
    pub fn new(holidays: impl IntoIterator<Item = Date>) -> Self {
        Self { holidays: holidays.into_iter().collect(), known_years: None }
    }

    /// A calendar that covers only `years` (built from the year files).
    pub(crate) fn for_years(holidays: impl IntoIterator<Item = Date>, years: impl IntoIterator<Item = i16>) -> Self {
        Self { holidays: holidays.into_iter().collect(), known_years: Some(years.into_iter().collect()) }
    }

    /// Whether a holiday file covers `date`'s year.
    pub fn covers(&self, date: Date) -> bool {
        self.known_years.as_ref().is_none_or(|years| years.contains(&date.year()))
    }

    /// What the calendar says about `date`. Weekends are closed in every year, holidays as listed; a weekday no file
    /// covers is unknown (rule C5).
    pub fn day(&self, date: Date) -> CalendarDay {
        if matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) {
            CalendarDay::Weekend
        } else if self.holidays.contains(&date) {
            CalendarDay::Holiday
        } else if self.covers(date) {
            CalendarDay::Trading
        } else {
            CalendarDay::Unknown
        }
    }

    /// Monday to Friday, except the listed holidays. A weekday no file covers counts as a trading day here, so the
    /// timing rules (next open, the trading day before an expiry) keep working past the last file; whether anything
    /// new may open on such a day is decided by [`TradingCalendar::day`], which calls it unknown (rule C5).
    pub fn is_trading_day(&self, date: Date) -> bool {
        !matches!(self.day(date), CalendarDay::Weekend | CalendarDay::Holiday)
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
    fn n1_the_market_is_open_from_09_15_up_to_15_45_on_trading_days() {
        let calendar = calendar();
        assert!(!calendar.moment(ist("2026-11-26T09:14:59")).is_market_open());
        assert!(calendar.moment(ist("2026-11-26T09:15:00")).is_market_open());
        assert!(calendar.moment(ist("2026-11-26T15:44:59")).is_market_open());
        assert!(!calendar.moment(ist("2026-11-26T15:45:00")).is_market_open(), "closed from 15:45:00");
        assert!(!calendar.moment(ist("2026-11-25T11:00:00")).is_market_open(), "holiday");
        assert!(!calendar.moment(ist("2026-11-28T11:00:00")).is_market_open(), "Saturday");
    }

    #[test]
    fn n5_n9_spot_ends_at_15_30_and_a_message_is_still_traded_until_15_32() {
        let calendar = calendar();
        let at = |text| calendar.moment(ist(text));
        assert!(!at("2026-11-26T09:14:59").is_spot_open());
        assert!(at("2026-11-26T09:15:00").is_spot_open());
        assert!(at("2026-11-26T15:29:59").is_spot_open());
        assert!(!at("2026-11-26T15:30:00").is_spot_open(), "the last candle has ended");
        assert!(!at("2026-11-26T09:14:59").takes_messages());
        assert!(at("2026-11-26T15:30:36").takes_messages(), "the last candle's message");
        assert!(at("2026-11-26T15:31:59").takes_messages());
        assert!(!at("2026-11-26T15:32:00").takes_messages(), "kept for the next open");
        assert!(!at("2026-11-25T11:00:00").is_spot_open(), "holiday");
        assert!(!at("2026-11-25T11:00:00").takes_messages(), "holiday");
    }

    #[test]
    fn a_moment_knows_its_ist_date_across_utc_midnight() {
        // 00:30 IST on Thursday is still Wednesday in UTC.
        let moment = calendar().moment("2026-11-25T19:00:00Z".parse().unwrap());
        assert_eq!(moment.date, date(2026, 11, 26));
        assert_eq!(moment.time, Time::constant(0, 30, 0, 0));
    }

    #[test]
    fn n3_a_timed_action_is_due_from_its_time_until_15_30() {
        let calendar = calendar();
        let hedge_time = Time::constant(15, 15, 0, 0);
        assert!(!calendar.moment(ist("2026-11-26T15:14:59")).is_timed_action_due(hedge_time));
        assert!(calendar.moment(ist("2026-11-26T15:15:00")).is_timed_action_due(hedge_time));
        assert!(calendar.moment(ist("2026-11-26T15:29:59")).is_timed_action_due(hedge_time));
        assert!(!calendar.moment(ist("2026-11-26T15:30:00")).is_timed_action_due(hedge_time), "nothing new by timer");
        assert!(!calendar.moment(ist("2026-11-25T15:15:00")).is_timed_action_due(hedge_time), "holiday");
    }

    #[test]
    fn c5_a_calendar_from_year_files_knows_only_its_years_and_weekends_stay_closed() {
        let calendar = TradingCalendar::for_years([date(2026, 12, 25)], [2026]);
        assert_eq!(calendar.day(date(2026, 12, 24)), CalendarDay::Trading);
        assert_eq!(calendar.day(date(2026, 12, 25)), CalendarDay::Holiday);
        assert_eq!(calendar.day(date(2026, 12, 26)), CalendarDay::Weekend);
        assert_eq!(calendar.day(date(2027, 1, 1)), CalendarDay::Unknown, "a Friday that no file covers");
        assert_eq!(calendar.day(date(2027, 1, 2)), CalendarDay::Weekend, "weekends are closed in every year");
        assert!(calendar.covers(date(2026, 1, 1)));
        assert!(!calendar.covers(date(2027, 1, 1)));
    }

    #[test]
    fn c5_unknown_weekdays_still_count_for_the_timing_rules() {
        // The 15:29 candle of Thu 31 Dec 2026 is matched at 09:15 on Fri 1 Jan 2027; that day being unknown is what
        // keeps anything new from opening then.
        let calendar = TradingCalendar::for_years([], [2026]);
        assert!(calendar.is_trading_day(date(2027, 1, 1)));
        assert_eq!(calendar.next_open(ist("2026-12-31T15:30:00")), ist("2027-01-01T09:15:00"));
    }

    #[test]
    fn a_calendar_made_from_a_plain_holiday_list_covers_every_year() {
        let calendar = calendar();
        assert!(calendar.covers(date(1999, 6, 1)));
        assert!(calendar.covers(date(2040, 6, 1)));
        assert_eq!(calendar.day(date(2040, 6, 1)), CalendarDay::Trading, "a Friday");
        assert_eq!(calendar.day(date(2026, 11, 25)), CalendarDay::Holiday);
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
