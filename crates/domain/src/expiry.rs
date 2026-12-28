//! Expiry choice and the expiry-day roll (plan p.16-18 "Which expiry is used" and "Expiry rules", decisions 2 and 3;
//! brief ALG-4 C1-C5). Expiry dates always come from the day's instrument list, so an expiry moved by a holiday is
//! followed as it is.

use jiff::Timestamp;
use jiff::civil::{Date, Time};

use crate::market_time::{CalendarDay, MarketMoment, SPOT_CLOSE, TradingCalendar, ist_timestamp};

/// The plan's roll time on expiry day: 13:30 IST (decision 3). A run setting with this default (addendum C.12).
pub const PLAN_ROLL_TIME: Time = Time::constant(13, 30, 0, 0);

/// Why a new trade uses its expiry (addendum D.1: "expiry chosen and why").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryReason {
    /// The instrument's nearest expiry.
    Nearest,
    /// Today is the nearest expiry's day, so the next expiry is used.
    ExpiryDay,
    /// Today is the trading day just before the nearest expiry, so the next expiry is used.
    DayBeforeExpiry,
}

impl ExpiryReason {
    /// The stable name stored with the order intent.
    pub const fn as_str(self) -> &'static str {
        match self {
            ExpiryReason::Nearest => "nearest",
            ExpiryReason::ExpiryDay => "expiry_day",
            ExpiryReason::DayBeforeExpiry => "day_before_expiry",
        }
    }
}

/// The expiry a new trade (or the 15:15 hedge) uses today, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiryChoice {
    pub expiry: Date,
    pub reason: ExpiryReason,
}

/// Rule C1: a new trade uses the instrument's nearest expiry, except on expiry day or the trading day just before it,
/// when it uses the next expiry ("No new trade is ever opened in an option that expires within a day"). The 15:15
/// hedge uses the same expiry (rule C5). `None` when the instrument list holds no usable expiry: then nothing new is
/// opened (addendum C.13).
pub fn expiry_for_new_trade(today: Date, expiries: &[Date], calendar: &TradingCalendar) -> Option<ExpiryChoice> {
    let mut upcoming: Vec<Date> = expiries.iter().copied().filter(|expiry| *expiry >= today).collect();
    upcoming.sort_unstable();
    upcoming.dedup();
    let nearest = *upcoming.first()?;
    let reason = if nearest == today {
        ExpiryReason::ExpiryDay
    } else if calendar.previous_trading_day(nearest) == today || could_be_day_before(today, nearest, calendar) {
        ExpiryReason::DayBeforeExpiry
    } else {
        return Some(ExpiryChoice { expiry: nearest, reason: ExpiryReason::Nearest });
    };
    upcoming.get(1).map(|next| ExpiryChoice { expiry: *next, reason })
}

/// K-15 (brief ALG-8 C2, PICK 10): while the days up to the nearest expiry are not all known (next year's holiday file
/// is missing), each unknown weekday is taken as a possible holiday. Today could then be the trading day before the
/// expiry when no day between them is known to be a trading day and at least one is unknown.
fn could_be_day_before(today: Date, expiry: Date, calendar: &TradingCalendar) -> bool {
    let mut any_unknown = false;
    let mut day = today;
    while let Ok(next) = day.tomorrow() {
        day = next;
        if day >= expiry {
            break;
        }
        match calendar.day(day) {
            CalendarDay::Trading => return false,
            CalendarDay::Unknown => any_unknown = true,
            CalendarDay::Weekend | CalendarDay::Holiday => {}
        }
    }
    any_unknown
}

/// Rule C2: on expiry day, from the roll time until 15:30, when the contract stops trading, a position still held in the
/// expiring contract is rolled to the next expiry.
pub fn is_roll_due(held_expiry: Date, moment: &MarketMoment, roll_at: Time) -> bool {
    moment.date == held_expiry && moment.is_timed_action_due(roll_at)
}

/// Brief ALG-24 N6: whether a contract of `expiry` no longer trades at `at`: from 15:30 IST on its expiry day. The other
/// expiries go on until 15:45. Contracts on single shares trade until 15:45 on their expiry day too; the app ends them
/// at 15:30 as well, the careful side.
pub fn has_stopped_trading(expiry: Date, at: Timestamp) -> bool {
    at >= ist_timestamp(expiry, SPOT_CLOSE)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    /// The plan's sample expiry week (p.18): NIFTY expires on Tuesdays; current expiry 1 Dec 2026, next 8 Dec 2026.
    fn expiries() -> Vec<Date> {
        vec![date(2026, 12, 1), date(2026, 12, 8), date(2026, 12, 15)]
    }

    fn choice(today: Date) -> Option<ExpiryChoice> {
        expiry_for_new_trade(today, &expiries(), &TradingCalendar::default())
    }

    #[test]
    fn sample_expiry_week_new_trades_and_the_hedge_use_the_plan_table_expiries() {
        // "A new trade goes into" and "Hedge bought at 3:15 PM goes into" columns of the plan's table.
        let table = [
            (date(2026, 11, 26), date(2026, 12, 1), ExpiryReason::Nearest),
            (date(2026, 11, 27), date(2026, 12, 1), ExpiryReason::Nearest),
            (date(2026, 11, 30), date(2026, 12, 8), ExpiryReason::DayBeforeExpiry),
            (date(2026, 12, 1), date(2026, 12, 8), ExpiryReason::ExpiryDay),
            (date(2026, 12, 2), date(2026, 12, 8), ExpiryReason::Nearest),
        ];
        for (today, expiry, reason) in table {
            assert_eq!(choice(today), Some(ExpiryChoice { expiry, reason }), "{today}");
        }
    }

    #[test]
    fn the_day_before_expiry_is_the_trading_day_before_it_skipping_holidays() {
        // Monday 30 Nov a holiday: Friday 27 Nov becomes the day before the 1 Dec expiry.
        let calendar = TradingCalendar::new([date(2026, 11, 30)]);
        let friday = expiry_for_new_trade(date(2026, 11, 27), &expiries(), &calendar).unwrap();
        assert_eq!((friday.expiry, friday.reason), (date(2026, 12, 8), ExpiryReason::DayBeforeExpiry));
        let thursday = expiry_for_new_trade(date(2026, 11, 26), &expiries(), &calendar).unwrap();
        assert_eq!(thursday.expiry, date(2026, 12, 1));
    }

    #[test]
    fn an_expiry_moved_by_a_holiday_is_followed_as_listed() {
        // Tuesday 1 Dec a holiday: the instrument list moves that expiry to Monday 30 Nov.
        let calendar = TradingCalendar::new([date(2026, 12, 1)]);
        let moved = [date(2026, 11, 30), date(2026, 12, 8)];
        let friday = expiry_for_new_trade(date(2026, 11, 27), &moved, &calendar).unwrap();
        assert_eq!((friday.expiry, friday.reason), (date(2026, 12, 8), ExpiryReason::DayBeforeExpiry));
        let thursday = expiry_for_new_trade(date(2026, 11, 26), &moved, &calendar).unwrap();
        assert_eq!((thursday.expiry, thursday.reason), (date(2026, 11, 30), ExpiryReason::Nearest));
    }

    #[test]
    fn no_expiry_when_the_list_has_none_ahead_or_no_next_one() {
        assert_eq!(choice(date(2026, 12, 16)), None, "every listed expiry has passed");
        let only_one = [date(2026, 12, 1)];
        assert_eq!(expiry_for_new_trade(date(2026, 12, 1), &only_one, &TradingCalendar::default()), None);
    }

    #[test]
    fn expiries_are_read_in_date_order_whatever_the_list_order() {
        let unordered = [date(2026, 12, 15), date(2026, 12, 8), date(2026, 12, 1), date(2026, 12, 8)];
        let today = date(2026, 11, 26);
        assert_eq!(
            expiry_for_new_trade(today, &unordered, &TradingCalendar::default()).unwrap().expiry,
            date(2026, 12, 1)
        );
    }

    #[test]
    fn k15_pick_10_unknown_weekdays_before_the_nearest_expiry_count_as_possible_holidays() {
        // The brief's example: Thu 31 Dec 2026 with no 2027 holiday file; the nearest expiry is Tue 5 Jan 2027. Fri 1
        // Jan and Mon 4 Jan might be holidays, so 31 Dec might be the trading day before the expiry: 12 Jan is used.
        let expiries = [date(2027, 1, 5), date(2027, 1, 12)];
        let only_2026 = TradingCalendar::for_years([], [2026]);
        let choice = expiry_for_new_trade(date(2026, 12, 31), &expiries, &only_2026).unwrap();
        assert_eq!((choice.expiry, choice.reason), (date(2027, 1, 12), ExpiryReason::DayBeforeExpiry));
        // With the 2027 file, Fri 1 Jan is a trading day, so the nearest expiry is used.
        let both_years = TradingCalendar::for_years([], [2026, 2027]);
        let known = expiry_for_new_trade(date(2026, 12, 31), &expiries, &both_years).unwrap();
        assert_eq!((known.expiry, known.reason), (date(2027, 1, 5), ExpiryReason::Nearest));
        // A known trading day before the unknown ones settles it too: Wed 30 Dec still has Thu 31 Dec ahead.
        let earlier = expiry_for_new_trade(date(2026, 12, 30), &expiries, &only_2026).unwrap();
        assert_eq!(earlier.reason, ExpiryReason::Nearest);
    }

    #[test]
    fn the_roll_is_due_on_expiry_day_from_13_30_until_15_30() {
        let calendar = TradingCalendar::default();
        let at = |d: Date, h: i8, m: i8| calendar.moment(ist_timestamp(d, Time::constant(h, m, 0, 0)));
        let expiry = date(2026, 12, 1);
        assert!(!is_roll_due(expiry, &at(expiry, 13, 29), PLAN_ROLL_TIME));
        assert!(is_roll_due(expiry, &at(expiry, 13, 30), PLAN_ROLL_TIME));
        assert!(is_roll_due(expiry, &at(expiry, 15, 29), PLAN_ROLL_TIME), "still due if the app was off at 13:30");
        assert!(!is_roll_due(expiry, &at(expiry, 15, 30), PLAN_ROLL_TIME), "the contract has stopped trading");
        assert!(!is_roll_due(expiry, &at(date(2026, 11, 30), 13, 30), PLAN_ROLL_TIME), "not expiry day");
    }

    #[test]
    fn n6_a_contract_stops_trading_at_15_30_on_its_expiry_day() {
        let at = |d: Date, h: i8, m: i8, s: i8| ist_timestamp(d, Time::constant(h, m, s, 0));
        let expiry = date(2026, 12, 1);
        assert!(!has_stopped_trading(expiry, at(date(2026, 11, 30), 15, 40, 0)), "the day before, until 15:45");
        assert!(!has_stopped_trading(expiry, at(expiry, 15, 29, 59)));
        assert!(has_stopped_trading(expiry, at(expiry, 15, 30, 0)));
        assert!(has_stopped_trading(expiry, at(date(2026, 12, 2), 9, 15, 0)), "a day later");
    }
}
