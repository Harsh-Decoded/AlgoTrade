//! The trading calendar the app runs on (brief ALG-5 part 5a, rules C1-C5; decision 0027): the yearly holiday files
//! in crates/engine/calendar/, built into the app. A file is added or changed only once the owner has approved it
//! (rule C6). The rules themselves live in the domain's calendar module.

use domain::calendar::{CalendarFileError, CalendarWarning, CalendarYear, Holiday, build_calendar, warnings};
use domain::market_time::TradingCalendar;
use jiff::civil::Date;
use serde::Deserialize;
use thiserror::Error;

/// The year files, oldest first. A year joins this list when the owner approves its file.
const YEAR_FILES: &[(&str, &str)] =
    &[("2026.toml", include_str!("../../calendar/2026.toml")), ("2027.toml", include_str!("../../calendar/2027.toml"))];

/// One year file as written (see crates/engine/calendar/2026.toml).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct YearFile {
    year: i16,
    approved_on: Date,
    decision: String,
    sources: Vec<String>,
    holidays: Vec<HolidayEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HolidayEntry {
    date: Date,
    name: String,
}

/// Why the built-in calendar cannot be used. Only a broken build can cause it; the test
/// `the_built_in_year_files_are_valid` keeps that from shipping.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CalendarLoadError {
    #[error("calendar/{file} cannot be read: {message}")]
    Unreadable { file: &'static str, message: String },
    #[error("calendar/{file} holds the year {year}; each file is named after its year")]
    NamedForAnotherYear { file: &'static str, year: i16 },
    #[error("calendar/{file}: {source}")]
    Invalid { file: &'static str, source: CalendarFileError },
}

/// The trading calendar with the year files it was built from (the files' details are shown on the Instruments
/// screen).
#[derive(Debug, Clone)]
pub struct Calendar {
    pub trading: TradingCalendar,
    /// Oldest first.
    pub years: Vec<CalendarYear>,
}

impl Calendar {
    /// The calendar from the year files built into the app.
    pub fn built_in() -> Result<Self, CalendarLoadError> {
        Self::from_files(YEAR_FILES)
    }

    fn from_files(files: &[(&'static str, &str)]) -> Result<Self, CalendarLoadError> {
        let years = files.iter().map(|(file, text)| read_year(file, text)).collect::<Result<Vec<_>, _>>()?;
        let trading = build_calendar(&years).map_err(|source| CalendarLoadError::Invalid { file: "*", source })?;
        Ok(Self { trading, years })
    }

    /// The warnings on `today` (rule C5).
    pub fn warnings(&self, today: Date) -> Vec<CalendarWarning> {
        warnings(&self.trading, today)
    }

    /// The holiday listed for `date`, if any.
    pub fn holiday(&self, date: Date) -> Option<&Holiday> {
        self.years.iter().flat_map(|year| &year.holidays).find(|holiday| holiday.date == date)
    }

    /// Logs what the calendar covers and its warnings on `today`.
    pub fn log_status(&self, today: Date) {
        let years = self.years.iter().map(|year| year.year.to_string()).collect::<Vec<_>>().join(", ");
        let holidays: usize = self.years.iter().map(|year| year.holidays.len()).sum();
        tracing::info!(event = "calendar.loaded", years = %years, holidays, "Trading calendar loaded");
        self.log_warnings(today);
    }

    /// Logs the warnings on `today` (rule C5): at start-up and again at each new market day.
    pub fn log_warnings(&self, today: Date) {
        for warning in self.warnings(today) {
            match warning {
                CalendarWarning::YearMissing { year } => tracing::warn!(
                    event = warning.event(),
                    year,
                    "The {year} holiday file is missing: its weekdays count as unknown and open nothing new until it is added"
                ),
                CalendarWarning::DayUnknown { date } => tracing::error!(
                    event = warning.event(),
                    date = %date,
                    "Today is not covered by a holiday file: nothing new opens today"
                ),
            }
        }
    }
}

fn read_year(file: &'static str, text: &str) -> Result<CalendarYear, CalendarLoadError> {
    let written: YearFile =
        toml::from_str(text).map_err(|e| CalendarLoadError::Unreadable { file, message: e.message().to_owned() })?;
    if file != format!("{}.toml", written.year) {
        return Err(CalendarLoadError::NamedForAnotherYear { file, year: written.year });
    }
    let year = CalendarYear {
        year: written.year,
        holidays: written.holidays.into_iter().map(|entry| Holiday { date: entry.date, name: entry.name }).collect(),
        sources: written.sources,
        approved_on: written.approved_on,
        decision: written.decision,
    };
    year.check().map_err(|source| CalendarLoadError::Invalid { file, source })?;
    Ok(year)
}

#[cfg(test)]
mod tests {
    use domain::calendar::market_seems_closed;
    use domain::expiry::{ExpiryReason, expiry_for_new_trade};
    use domain::market_time::{CalendarDay, MARKET_OPEN, ist_timestamp};
    use jiff::ToSpan;
    use jiff::civil::{Time, date};

    use super::*;

    fn calendar() -> Calendar {
        Calendar::built_in().expect("the built-in year files are valid")
    }

    #[test]
    fn the_built_in_year_files_are_valid() {
        let calendar = Calendar::built_in().unwrap();
        assert_eq!(calendar.years.iter().map(|year| year.year).collect::<Vec<_>>(), vec![2026, 2027]);
    }

    #[test]
    fn c3_the_2026_file_holds_the_16_weekday_holidays_of_the_circulars() {
        let calendar = calendar();
        let listed: Vec<(Date, &str)> =
            calendar.years[0].holidays.iter().map(|holiday| (holiday.date, holiday.name.as_str())).collect();
        assert_eq!(
            listed,
            vec![
                (date(2026, 1, 15), "Municipal Corporation Elections in Maharashtra"),
                (date(2026, 1, 26), "Republic Day"),
                (date(2026, 3, 3), "Holi"),
                (date(2026, 3, 26), "Shri Ram Navami"),
                (date(2026, 3, 31), "Shri Mahavir Jayanti"),
                (date(2026, 4, 3), "Good Friday"),
                (date(2026, 4, 14), "Dr. Baba Saheb Ambedkar Jayanti"),
                (date(2026, 5, 1), "Maharashtra Day"),
                (date(2026, 5, 28), "Bakri Id"),
                (date(2026, 6, 26), "Muharram"),
                (date(2026, 9, 14), "Ganesh Chaturthi"),
                (date(2026, 10, 2), "Mahatma Gandhi Jayanti"),
                (date(2026, 10, 20), "Dussehra"),
                (date(2026, 11, 10), "Diwali-Balipratipada"),
                (date(2026, 11, 24), "Prakash Gurpurb Sri Guru Nanak Dev"),
                (date(2026, 12, 25), "Christmas"),
            ]
        );
        assert_eq!(calendar.years[0].sources.len(), 4, "both exchanges' lists and both 15 Jan notices");
        assert_eq!((calendar.years[0].approved_on, calendar.years[0].decision.as_str()), (date(2026, 12, 14), "0027"));
    }

    #[test]
    fn c3_the_2027_file_holds_the_10_weekday_holidays_of_the_circulars() {
        let calendar = calendar();
        let listed: Vec<(Date, &str)> =
            calendar.years[1].holidays.iter().map(|holiday| (holiday.date, holiday.name.as_str())).collect();
        assert_eq!(
            listed,
            vec![
                (date(2027, 1, 26), "Republic Day"),
                (date(2027, 3, 10), "Id-Ul-Fitr"),
                (date(2027, 3, 22), "Holi"),
                (date(2027, 3, 26), "Good Friday"),
                (date(2027, 4, 14), "Dr. Baba Saheb Ambedkar Jayanti"),
                (date(2027, 4, 15), "Shri Ram Navami"),
                (date(2027, 4, 19), "Shri Mahavir Jayanti"),
                (date(2027, 5, 17), "Bakri Id"),
                (date(2027, 6, 16), "Muharram"),
                (date(2027, 10, 29), "Diwali Laxmi Pujan"),
            ]
        );
        assert_eq!(calendar.years[1].sources.len(), 2, "both exchanges' lists");
        assert_eq!((calendar.years[1].approved_on, calendar.years[1].decision.as_str()), (date(2026, 12, 23), "0045"));
    }

    #[test]
    fn c3_every_date_of_the_files_is_a_trading_day_only_on_a_weekday_off_the_list() {
        let calendar = calendar();
        let trading_days = |year: i16| {
            let mut day = date(year, 1, 1);
            let mut trading_days = 0;
            while day.year() == year {
                let expected = if day.weekday().to_monday_one_offset() > 5 {
                    CalendarDay::Weekend
                } else if calendar.holiday(day).is_some() {
                    CalendarDay::Holiday
                } else {
                    CalendarDay::Trading
                };
                assert_eq!(calendar.trading.day(day), expected, "{day}");
                if expected == CalendarDay::Trading {
                    trading_days += 1;
                }
                day = day.checked_add(1.day()).unwrap();
            }
            trading_days
        };
        // 365 days: 104 weekend days in each year, 16 weekday holidays in 2026 and 10 in 2027.
        assert_eq!(trading_days(2026), 245);
        assert_eq!(trading_days(2027), 251);
    }

    #[test]
    fn acceptance_christmas_2026_is_closed_and_the_day_before_the_2_mar_expiry_is_fri_27_feb() {
        let calendar = calendar();
        assert_eq!(calendar.trading.day(date(2026, 12, 25)), CalendarDay::Holiday);
        assert_eq!(calendar.holiday(date(2026, 12, 25)).map(|holiday| holiday.name.as_str()), Some("Christmas"));
        // NIFTY's weekly expiry moved from Tue 3 Mar 2026 (Holi) to Mon 2 Mar in the instrument list.
        assert_eq!(calendar.trading.previous_trading_day(date(2026, 3, 2)), date(2026, 2, 27));
        let expiries = [date(2026, 3, 2), date(2026, 3, 10)];
        let choice = expiry_for_new_trade(date(2026, 2, 27), &expiries, &calendar.trading).unwrap();
        assert_eq!((choice.expiry, choice.reason), (date(2026, 3, 10), ExpiryReason::DayBeforeExpiry));
    }

    #[test]
    fn acceptance_without_the_2027_file_14_dec_2026_warns_and_fri_1_jan_2027_is_unknown() {
        let calendar = Calendar::from_files(&YEAR_FILES[..1]).unwrap();
        assert_eq!(calendar.warnings(date(2026, 12, 14)), vec![CalendarWarning::YearMissing { year: 2027 }]);
        assert_eq!(calendar.trading.day(date(2027, 1, 1)), CalendarDay::Unknown);
        assert_eq!(
            calendar.warnings(date(2027, 1, 1)),
            vec![CalendarWarning::YearMissing { year: 2027 }, CalendarWarning::DayUnknown { date: date(2027, 1, 1) }]
        );
        assert_eq!(calendar.warnings(date(2026, 11, 30)), vec![], "no warning before 1 December");
    }

    #[test]
    fn acceptance_with_the_2027_file_nothing_warns_and_fri_1_jan_2027_is_a_trading_day() {
        let calendar = calendar();
        assert_eq!(calendar.warnings(date(2026, 12, 23)), vec![]);
        assert_eq!(calendar.warnings(date(2027, 1, 1)), vec![]);
        assert_eq!(calendar.trading.day(date(2027, 1, 1)), CalendarDay::Trading);
        // The next file is due in December 2027.
        assert_eq!(calendar.warnings(date(2027, 12, 1)), vec![CalendarWarning::YearMissing { year: 2028 }]);
    }

    #[test]
    fn acceptance_a_new_trade_on_thu_31_dec_2026_takes_the_nearest_expiry_only_with_the_2027_file() {
        let expiries = [date(2027, 1, 5), date(2027, 1, 12)];
        let chosen = |calendar: &Calendar| {
            let choice = expiry_for_new_trade(date(2026, 12, 31), &expiries, &calendar.trading).unwrap();
            (choice.expiry, choice.reason)
        };
        assert_eq!(chosen(&calendar()), (date(2027, 1, 5), ExpiryReason::Nearest));
        let without = Calendar::from_files(&YEAR_FILES[..1]).unwrap();
        assert_eq!(
            chosen(&without),
            (date(2027, 1, 12), ExpiryReason::DayBeforeExpiry),
            "Fri 1 Jan could be a holiday"
        );
    }

    #[test]
    fn acceptance_the_day_before_an_expiry_skips_the_2027_holidays() {
        let calendar = calendar();
        // NIFTY's expiry moves from Tue 26 Jan (Republic Day) to Mon 25 Jan: the day before it is Fri 22 Jan.
        assert_eq!(calendar.trading.previous_trading_day(date(2027, 1, 25)), date(2027, 1, 22));
        // SENSEX's moves from Thu 15 Apr (Wed 14 and Thu 15 are both closed) to Tue 13 Apr.
        assert_eq!(calendar.trading.previous_trading_day(date(2027, 4, 15)), date(2027, 4, 13));
        assert_eq!(calendar.trading.previous_trading_day(date(2027, 4, 13)), date(2027, 4, 12));
    }

    #[test]
    fn c4_muhurat_trading_on_sun_8_nov_2026_counts_as_closed() {
        let calendar = calendar();
        let session = calendar.trading.moment(ist_timestamp(date(2026, 11, 8), Time::constant(18, 15, 0, 0)));
        assert_eq!(calendar.trading.day(date(2026, 11, 8)), CalendarDay::Weekend);
        assert!(!session.is_market_open());
        // A signal from the session is matched at 09:15 on Mon 9 Nov; Tue 10 Nov is Diwali-Balipratipada.
        assert_eq!(calendar.trading.next_open(session.at), ist_timestamp(date(2026, 11, 9), MARKET_OPEN));
        assert_eq!(calendar.trading.next_trading_day(date(2026, 11, 9)), date(2026, 11, 11));
    }

    #[test]
    fn c4_muhurat_trading_on_fri_29_oct_2027_counts_as_closed() {
        let calendar = calendar();
        let session = calendar.trading.moment(ist_timestamp(date(2027, 10, 29), Time::constant(18, 15, 0, 0)));
        assert_eq!(calendar.trading.day(date(2027, 10, 29)), CalendarDay::Holiday);
        assert!(!session.is_market_open());
        // A signal from the session is matched at 09:15 on Mon 1 Nov.
        assert_eq!(calendar.trading.next_open(session.at), ist_timestamp(date(2027, 11, 1), MARKET_OPEN));
    }

    #[test]
    fn c6_on_15_jan_2026_without_its_late_notice_unmoving_prices_would_have_raised_the_alarm() {
        // The case rule C6 is for: a holiday announced after the yearly list. Without the 12 Jan 2026 notices the
        // calendar would call Thu 15 Jan open; no spot update by 09:16 then means the market seems closed.
        let without_notice = Calendar::from_files(&[(
            "2026.toml",
            &YEAR_FILES[0].1.replace(
                "  { date = \"2026-01-15\", name = \"Municipal Corporation Elections in Maharashtra\" },\n",
                "",
            ),
        )])
        .unwrap();
        let moment = without_notice.trading.moment(ist_timestamp(date(2026, 1, 15), Time::constant(9, 16, 0, 0)));
        assert!(moment.is_market_open(), "the calendar alone would call it open");
        let wednesdays_close = Some(ist_timestamp(date(2026, 1, 14), Time::constant(15, 29, 59, 0)));
        assert!(market_seems_closed(&moment, wednesdays_close));
    }

    #[test]
    fn a_broken_file_is_refused_with_its_name_and_reason() {
        let bad_toml = Calendar::from_files(&[("2026.toml", "year = ")]).unwrap_err();
        assert!(matches!(bad_toml, CalendarLoadError::Unreadable { file: "2026.toml", .. }), "{bad_toml}");
        let misnamed = Calendar::from_files(&[("2027.toml", YEAR_FILES[0].1)]).unwrap_err();
        assert_eq!(misnamed, CalendarLoadError::NamedForAnotherYear { file: "2027.toml", year: 2026 });
        let weekend = YEAR_FILES[0].1.replace("2026-12-25", "2026-12-26");
        let invalid = Calendar::from_files(&[("2026.toml", &weekend)]).unwrap_err();
        assert_eq!(
            invalid.to_string(),
            "calendar/2026.toml: the 2026 file lists 2026-12-26, a Saturday or Sunday: weekends are closed anyway, \
             so only weekday holidays are listed"
        );
        let unknown_field = format!("{}\nspecial_sessions = []\n", YEAR_FILES[0].1);
        assert!(matches!(
            Calendar::from_files(&[("2026.toml", &unknown_field)]).unwrap_err(),
            CalendarLoadError::Unreadable { .. }
        ));
    }
}
