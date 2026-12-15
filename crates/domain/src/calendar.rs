//! The trading calendar's year files (brief ALG-5, rules C1-C6; decision 0027).
//!
//! Each year's holidays come from a file built from the exchanges' circulars and approved by the owner (C1); expiry
//! dates never come from here, only from the day's instrument list (plan p.18). One calendar serves NSE F&O and BSE
//! F&O, which share market hours (C2). Special sessions such as Muhurat trading count as closed (C4, Q-11): they fall
//! on weekends or listed holidays. A weekday that no file covers is unknown, and from 1 December the app warns when
//! next year's file is missing (C5). Spot prices that do not move after the open, on a day the calendar calls open,
//! hint at a closure missing from the file (C6).

use std::collections::BTreeSet;

use jiff::civil::{Date, Weekday};
use jiff::{SignedDuration, Timestamp};
use thiserror::Error;

use crate::market_time::{CalendarDay, MARKET_OPEN, MarketMoment, TradingCalendar, ist_timestamp};

/// From 1 December the app warns when next year's file is missing (rule C5, PICK 10).
const NEXT_YEAR_WARNING_MONTH: i8 = 12;
const NEXT_YEAR_WARNING_DAY: i8 = 1;

/// Rule C6 (PICK 10): on a day the calendar calls open, how long after 09:15 the spot prices may go without an update
/// before the market seems closed.
pub const PRICES_NOT_MOVING_AFTER: SignedDuration = SignedDuration::from_secs(60);

/// A weekday on which the exchanges do not trade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    pub date: Date,
    /// As the circular names it, such as "Christmas".
    pub name: String,
}

/// One year's holiday file (rules C1-C3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarYear {
    pub year: i16,
    /// The weekday holidays. Weekends are closed anyway and are not listed.
    pub holidays: Vec<Holiday>,
    /// The circulars the holidays come from, such as "NSE circular 212/2025 (NSE/FAOP/71777) of 12 Dec 2025".
    pub sources: Vec<String>,
    /// When the owner approved the file.
    pub approved_on: Date,
    /// The decision record that holds the approval, such as "0027".
    pub decision: String,
}

/// Why a year file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CalendarFileError {
    #[error("the {year} file lists {date}, which is not in {year}")]
    HolidayOutsideYear { year: i16, date: Date },
    #[error(
        "the {year} file lists {date}, a Saturday or Sunday: weekends are closed anyway, so only weekday holidays are \
         listed"
    )]
    HolidayOnWeekend { year: i16, date: Date },
    #[error("the {year} file lists {date} twice")]
    HolidayListedTwice { year: i16, date: Date },
    #[error("the {year} file gives {date} no name")]
    HolidayWithoutName { year: i16, date: Date },
    #[error("the {year} file names no circular its holidays come from")]
    NoSources { year: i16 },
    #[error("there are two files for {year}")]
    YearListedTwice { year: i16 },
}

impl CalendarYear {
    /// Checks the file: every holiday a named weekday of its own year, listed once, and at least one circular named.
    pub fn check(&self) -> Result<(), CalendarFileError> {
        let year = self.year;
        if self.sources.iter().all(|source| source.trim().is_empty()) {
            return Err(CalendarFileError::NoSources { year });
        }
        let mut seen = BTreeSet::new();
        for holiday in &self.holidays {
            let date = holiday.date;
            if date.year() != year {
                return Err(CalendarFileError::HolidayOutsideYear { year, date });
            }
            if matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) {
                return Err(CalendarFileError::HolidayOnWeekend { year, date });
            }
            if holiday.name.trim().is_empty() {
                return Err(CalendarFileError::HolidayWithoutName { year, date });
            }
            if !seen.insert(date) {
                return Err(CalendarFileError::HolidayListedTwice { year, date });
            }
        }
        Ok(())
    }
}

/// The app's trading calendar: the holidays of every year file, covering only those years (rules C1, C5).
pub fn build_calendar(years: &[CalendarYear]) -> Result<TradingCalendar, CalendarFileError> {
    let mut covered = BTreeSet::new();
    for file in years {
        if !covered.insert(file.year) {
            return Err(CalendarFileError::YearListedTwice { year: file.year });
        }
        file.check()?;
    }
    let holidays = years.iter().flat_map(|file| file.holidays.iter().map(|holiday| holiday.date));
    Ok(TradingCalendar::for_years(holidays, covered))
}

/// Something about the calendar that a person must act on (rule C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarWarning {
    /// No file covers `year`: the current year, or next year from 1 December. Its weekdays count as unknown and open
    /// nothing new until the file is added.
    YearMissing { year: i16 },
    /// Today is a weekday that no file covers: nothing new opens today.
    DayUnknown { date: Date },
}

impl CalendarWarning {
    /// The stable event name for logs and alerts (standard 8.2).
    pub const fn event(self) -> &'static str {
        match self {
            CalendarWarning::YearMissing { .. } => "calendar.year_missing",
            CalendarWarning::DayUnknown { .. } => "calendar.day_unknown",
        }
    }
}

/// The calendar warnings on `today` (rule C5): the current year's file missing, next year's missing from 1 December,
/// and today unknown.
pub fn warnings(calendar: &TradingCalendar, today: Date) -> Vec<CalendarWarning> {
    let mut warnings = Vec::new();
    let year = today.year();
    if !calendar.covers(today) {
        warnings.push(CalendarWarning::YearMissing { year });
    }
    let warn_from = Date::new(year, NEXT_YEAR_WARNING_MONTH, NEXT_YEAR_WARNING_DAY);
    if warn_from.is_ok_and(|from| today >= from)
        && let Ok(next_new_year) = Date::new(year + 1, 1, 1)
        && !calendar.covers(next_new_year)
    {
        warnings.push(CalendarWarning::YearMissing { year: year + 1 });
    }
    if calendar.day(today) == CalendarDay::Unknown {
        warnings.push(CalendarWarning::DayUnknown { date: today });
    }
    warnings
}

/// Rule C6: whether the market seems closed although the calendar calls today open. By 09:16:00 IST no picked
/// instrument's spot has had an exchange update since 09:15:00, so the exchanges may be closed for a reason missing
/// from the year's file (an election holiday announced late, for example): nothing new opens and the app alerts
/// "Prices are not moving: is the market closed today?". `newest_spot_update` is the newest exchange time of any
/// picked instrument's spot price; the engine asks only while the price stream is connected and an instrument is
/// picked.
pub fn market_seems_closed(moment: &MarketMoment, newest_spot_update: Option<Timestamp>) -> bool {
    if !moment.is_market_open() {
        return false;
    }
    let open = ist_timestamp(moment.date, MARKET_OPEN);
    let waited = moment.at.duration_since(open) >= PRICES_NOT_MOVING_AFTER;
    waited && newest_spot_update.is_none_or(|update| update < open)
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Time, date};

    use super::*;

    fn holiday(date: Date, name: &str) -> Holiday {
        Holiday { date, name: name.to_owned() }
    }

    /// A made-up year file: two holidays, one circular.
    fn year_2026() -> CalendarYear {
        CalendarYear {
            year: 2026,
            holidays: vec![holiday(date(2026, 3, 3), "Holi"), holiday(date(2026, 12, 25), "Christmas")],
            sources: vec!["A circular of 12 Dec 2025".to_owned()],
            approved_on: date(2026, 12, 14),
            decision: "0027".to_owned(),
        }
    }

    fn moment(calendar: &TradingCalendar, day: Date, time: Time) -> MarketMoment {
        calendar.moment(ist_timestamp(day, time))
    }

    #[test]
    fn c1_a_year_file_of_named_weekday_holidays_with_its_circulars_builds_the_calendar() {
        let calendar = build_calendar(&[year_2026()]).unwrap();
        assert_eq!(calendar.day(date(2026, 3, 3)), CalendarDay::Holiday);
        assert_eq!(calendar.day(date(2026, 12, 25)), CalendarDay::Holiday);
        assert_eq!(calendar.day(date(2026, 3, 2)), CalendarDay::Trading);
        assert_eq!(calendar.day(date(2027, 3, 2)), CalendarDay::Unknown, "only the file's own year is covered");
    }

    #[test]
    fn c1_a_file_that_is_wrong_is_refused_with_the_reason() {
        let with = |change: fn(&mut CalendarYear)| {
            let mut file = year_2026();
            change(&mut file);
            build_calendar(&[file]).unwrap_err()
        };
        assert_eq!(
            with(|f| f.holidays.push(holiday(date(2027, 1, 26), "Republic Day"))),
            CalendarFileError::HolidayOutsideYear { year: 2026, date: date(2027, 1, 26) }
        );
        assert_eq!(
            with(|f| f.holidays.push(holiday(date(2026, 8, 15), "Independence Day"))),
            CalendarFileError::HolidayOnWeekend { year: 2026, date: date(2026, 8, 15) },
            "a Saturday"
        );
        assert_eq!(
            with(|f| f.holidays.push(holiday(date(2026, 3, 3), "Holi again"))),
            CalendarFileError::HolidayListedTwice { year: 2026, date: date(2026, 3, 3) }
        );
        assert_eq!(
            with(|f| f.holidays.push(holiday(date(2026, 10, 2), " "))),
            CalendarFileError::HolidayWithoutName { year: 2026, date: date(2026, 10, 2) }
        );
        assert_eq!(with(|f| f.sources.clear()), CalendarFileError::NoSources { year: 2026 });
        assert_eq!(
            build_calendar(&[year_2026(), year_2026()]).unwrap_err(),
            CalendarFileError::YearListedTwice { year: 2026 }
        );
    }

    #[test]
    fn c1_the_error_names_the_year_and_the_date() {
        let error = CalendarFileError::HolidayOnWeekend { year: 2026, date: date(2026, 8, 15) };
        assert_eq!(
            error.to_string(),
            "the 2026 file lists 2026-08-15, a Saturday or Sunday: weekends are closed anyway, so only weekday \
             holidays are listed"
        );
    }

    #[test]
    fn c4_a_special_session_on_a_weekend_counts_as_closed_and_its_signal_waits_for_the_next_open() {
        // Muhurat trading 2026 was on Sunday 8 Nov in the evening (NSE circular 212/2025).
        let calendar = build_calendar(&[year_2026()]).unwrap();
        let muhurat = moment(&calendar, date(2026, 11, 8), Time::constant(18, 15, 0, 0));
        assert_eq!(calendar.day(date(2026, 11, 8)), CalendarDay::Weekend);
        assert!(!muhurat.is_market_open());
        assert_eq!(calendar.next_open(muhurat.at), ist_timestamp(date(2026, 11, 9), MARKET_OPEN));
    }

    #[test]
    fn c4_a_special_session_on_a_listed_holiday_counts_as_closed() {
        // Muhurat trading 2024 was on Fri 1 Nov 2024, a listed holiday (Diwali Laxmi Pujan).
        let file = CalendarYear {
            year: 2024,
            holidays: vec![holiday(date(2024, 11, 1), "Diwali Laxmi Pujan")],
            sources: vec!["A circular of Dec 2023".to_owned()],
            approved_on: date(2026, 12, 14),
            decision: "0027".to_owned(),
        };
        let calendar = build_calendar(&[file]).unwrap();
        assert!(!moment(&calendar, date(2024, 11, 1), Time::constant(18, 15, 0, 0)).is_market_open());
        assert!(!moment(&calendar, date(2024, 11, 1), Time::constant(10, 0, 0, 0)).is_market_open());
    }

    #[test]
    fn c5_next_years_missing_file_is_warned_from_1_december() {
        let calendar = build_calendar(&[year_2026()]).unwrap();
        assert_eq!(warnings(&calendar, date(2026, 11, 30)), vec![]);
        assert_eq!(warnings(&calendar, date(2026, 12, 1)), vec![CalendarWarning::YearMissing { year: 2027 }]);
        assert_eq!(warnings(&calendar, date(2026, 12, 14)), vec![CalendarWarning::YearMissing { year: 2027 }]);
        let mut next = year_2026();
        next.year = 2027;
        next.holidays = vec![holiday(date(2027, 1, 26), "Republic Day")];
        let both = build_calendar(&[year_2026(), next]).unwrap();
        assert_eq!(warnings(&both, date(2026, 12, 14)), vec![], "the 2027 file is there");
    }

    #[test]
    fn c5_a_weekday_no_file_covers_is_unknown_and_warned() {
        let calendar = build_calendar(&[year_2026()]).unwrap();
        assert_eq!(
            warnings(&calendar, date(2027, 1, 1)),
            vec![CalendarWarning::YearMissing { year: 2027 }, CalendarWarning::DayUnknown { date: date(2027, 1, 1) }],
            "Friday 1 Jan 2027 with no 2027 file: nothing new opens that day"
        );
        assert_eq!(
            warnings(&calendar, date(2027, 1, 2)),
            vec![CalendarWarning::YearMissing { year: 2027 }],
            "a Saturday is closed anyway"
        );
    }

    #[test]
    fn c5_the_warnings_have_stable_event_names() {
        assert_eq!(CalendarWarning::YearMissing { year: 2027 }.event(), "calendar.year_missing");
        assert_eq!(CalendarWarning::DayUnknown { date: date(2027, 1, 1) }.event(), "calendar.day_unknown");
    }

    #[test]
    fn c6_no_spot_update_by_09_16_on_an_open_day_means_the_market_seems_closed() {
        let calendar = build_calendar(&[year_2026()]).unwrap();
        let day = date(2026, 12, 14);
        let at = |h, m, s| moment(&calendar, day, Time::constant(h, m, s, 0));
        let yesterdays_close = Some(ist_timestamp(date(2026, 12, 11), Time::constant(15, 29, 59, 0)));
        assert!(!market_seems_closed(&at(9, 15, 59), yesterdays_close), "not before 09:16:00");
        assert!(market_seems_closed(&at(9, 16, 0), yesterdays_close));
        assert!(market_seems_closed(&at(9, 16, 0), None), "no update at all");
        let first_tick = Some(ist_timestamp(day, Time::constant(9, 15, 1, 0)));
        assert!(!market_seems_closed(&at(9, 16, 0), first_tick), "a spot moved after the open");
        assert!(!market_seems_closed(&at(11, 0, 0), first_tick), "later stalls are the stale-price rule's job");
    }

    #[test]
    fn c6_the_check_does_not_apply_while_the_calendar_calls_the_market_closed() {
        let calendar = build_calendar(&[year_2026()]).unwrap();
        assert!(!market_seems_closed(&moment(&calendar, date(2026, 12, 25), Time::constant(10, 0, 0, 0)), None));
        assert!(!market_seems_closed(&moment(&calendar, date(2026, 12, 14), Time::constant(16, 0, 0, 0)), None));
    }
}
