//! Client accounts and the daily broker login (brief ALG-6 rules A6, B1, B5, B6, C2, C3, D1 and D2; PICK 1, 6, 7, 9,
//! 10, 13 and 14): the account's name, which session counts for today, when the login reminders and the session checks
//! are due, how often the Interactive API screen reads the account, the Broker light and how often an account's alert
//! may repeat.

use std::collections::HashMap;
use std::hash::Hash;

use jiff::civil::Time;
use jiff::{SignedDuration, Timestamp};
use thiserror::Error;

use crate::market_time::{MARKET_OPEN, MarketMoment, TradingCalendar, ist_timestamp};

/// A6, PICK 1: an account's name has at most this many characters.
pub const MAX_NAME_CHARS: usize = 32;

/// B1: a broker session lasts at most 24 hours from its login.
pub const SESSION_LASTS: SignedDuration = SignedDuration::from_hours(24);

/// B5, PICK 6: on a trading day, an account without today's session is reminded at start-up, at these times, and at
/// the open ([`MARKET_OPEN`], where the reminder becomes "the market is open").
pub const LOGIN_REMINDERS: [Time; 2] = [Time::constant(8, 45, 0, 0), Time::constant(9, 5, 0, 0)];

/// B6, PICK 7: sessions are checked with the broker every minute from 08:30 ...
pub const SESSION_CHECKS_FROM: Time = Time::constant(8, 30, 0, 0);
/// ... to 16:00 IST on trading days, 15 minutes past the close (brief ALG-24 N8).
pub const SESSION_CHECKS_UNTIL: Time = Time::constant(16, 0, 0, 0);
pub const SESSION_CHECK_EVERY: SignedDuration = SignedDuration::from_mins(1);

/// D2, PICK 14: an account's alert for one reason repeats at most once in this time.
pub const ALERT_AGAIN_AFTER: SignedDuration = SignedDuration::from_mins(10);

/// C2, PICK 9: while the Interactive API screen shows an account, its margin is read this often (besides the session
/// checks, B6, and "Check margin"). XTS allows one balance call a second.
pub const MARGIN_READ_EVERY: SignedDuration = SignedDuration::from_secs(15);

/// C3, PICK 10: while the Interactive API screen shows an account, its order book and positions are read this often.
/// XTS allows one call a second for each.
pub const BOOK_READ_EVERY: SignedDuration = SignedDuration::from_secs(10);

/// A6, PICK 1: the name you give a client account, such as CLIENT-04: 1 to 32 characters once the spaces around it
/// are dropped, no control characters. Two accounts cannot have names that differ only in letter case
/// ([`AccountName::same_as`]); the name keeps the case you typed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AccountName(String);

/// Why a typed name cannot be used. The words are shown next to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AccountNameError {
    #[error("Give the account a name, such as CLIENT-04.")]
    Empty,
    #[error("The name can have at most 32 characters.")]
    TooLong,
    #[error("The name cannot hold tabs, line breaks or other control characters.")]
    ControlCharacters,
}

impl AccountName {
    pub fn parse(text: &str) -> Result<Self, AccountNameError> {
        let name = text.trim();
        if name.is_empty() {
            return Err(AccountNameError::Empty);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(AccountNameError::TooLong);
        }
        if name.chars().any(char::is_control) {
            return Err(AccountNameError::ControlCharacters);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `other` names the same account: the same letters, whatever their case.
    pub fn same_as(&self, other: &str) -> bool {
        self.0.to_lowercase() == other.trim().to_lowercase()
    }
}

impl std::fmt::Display for AccountName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// B5: how an account's session stands at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// A session that counts: on a trading day one made that day, on another day one within its 24 hours. Whether
    /// the broker still accepts it is checked separately (B6).
    GoodForToday,
    /// A trading day without such a session: "Log in needed for today".
    NeedsLogin,
    /// A day without trading and no valid session: none is needed until the next trading day.
    NotNeeded,
}

/// B5, PICK 6: whether a session made at `logged_in_at` counts at `moment`. Every API session ends before the next
/// trading day (SEBI's framework, B1a), so on a trading day only a session made that day (IST) counts; on a day
/// without trading a session counts for its 24 hours.
pub fn session_counts(logged_in_at: Timestamp, moment: &MarketMoment) -> bool {
    let within_its_hours =
        logged_in_at <= moment.at && logged_in_at.checked_add(SESSION_LASTS).is_ok_and(|ends| moment.at < ends);
    if !within_its_hours {
        return false;
    }
    if moment.is_trading_day {
        let made_on = logged_in_at.to_zoned_datetime(crate::market_time::market_time_zone()).date();
        made_on == moment.date
    } else {
        true
    }
}

/// B5: the standing of an account whose session (if any) was made at `logged_in_at`.
pub fn standing(logged_in_at: Option<Timestamp>, moment: &MarketMoment) -> Standing {
    match logged_in_at {
        Some(at) if session_counts(at, moment) => Standing::GoodForToday,
        _ if moment.is_trading_day => Standing::NeedsLogin,
        _ => Standing::NotNeeded,
    }
}

/// B5, D2: what a login reminder says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reminder {
    /// Before the open: "Log in to CLIENT-04 before 09:15".
    BeforeOpen,
    /// From the open: "CLIENT-04 is not logged in and the market is open".
    MarketOpen,
}

/// B5, PICK 6: the next timed reminder after `now`: 08:45, 09:05 and 09:15 IST on trading days. The start-up
/// reminder is sent by the caller.
pub fn next_reminder(now: Timestamp, calendar: &TradingCalendar) -> (Timestamp, Reminder) {
    let moment = calendar.moment(now);
    let day = |date| {
        LOGIN_REMINDERS
            .iter()
            .map(move |time| (ist_timestamp(date, *time), Reminder::BeforeOpen))
            .chain(std::iter::once((ist_timestamp(date, MARKET_OPEN), Reminder::MarketOpen)))
    };
    if moment.is_trading_day
        && let Some(today) = day(moment.date).find(|(at, _)| *at > now)
    {
        return today;
    }
    let next = calendar.next_trading_day(moment.date);
    day(next).next().unwrap_or((ist_timestamp(next, MARKET_OPEN), Reminder::MarketOpen))
}

/// B5: the reminder due at `moment` for an account without today's session, as sent at start-up: before the open
/// "log in before 09:15", in market hours "the market is open", none after the close or on a day without trading.
pub fn start_up_reminder(moment: &MarketMoment) -> Option<Reminder> {
    if !moment.is_trading_day || moment.time >= crate::market_time::MARKET_CLOSE {
        return None;
    }
    Some(if moment.time < MARKET_OPEN { Reminder::BeforeOpen } else { Reminder::MarketOpen })
}

/// B6, PICK 7: the next session check after `now`: every minute from 08:30 to 16:00 IST on trading days. (The checks
/// at start-up and before each read are made by the caller.)
pub fn next_session_check(now: Timestamp, calendar: &TradingCalendar) -> Timestamp {
    let moment = calendar.moment(now);
    if moment.is_trading_day {
        let from = ist_timestamp(moment.date, SESSION_CHECKS_FROM);
        let until = ist_timestamp(moment.date, SESSION_CHECKS_UNTIL);
        if now < from {
            return from;
        }
        if let Ok(next) = now.checked_add(SESSION_CHECK_EVERY)
            && next <= until
        {
            return next;
        }
    }
    ist_timestamp(calendar.next_trading_day(moment.date), SESSION_CHECKS_FROM)
}

/// D1, PICK 13: the Broker light's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerLevel {
    /// No linked client account, or a day without trading on which no account has a session.
    Off,
    /// Every linked account has a session good for today (or, on a day without trading, any account has one).
    Ok,
    /// A login is waiting, or an account needs today's login and the market is not open.
    Warn,
    /// An account has no valid session while the market is open.
    Error,
}

/// One linked account as the Broker light sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightAccount {
    pub standing: Standing,
    /// A login to this account is waiting for the broker's page or finishing.
    pub login_waiting: bool,
}

/// D1, PICK 13: the Broker light from the linked accounts. Red wins over amber: an account without a valid session
/// while the market is open is red even while its login waits, because nothing can trade on it yet.
pub fn broker_level(accounts: &[LightAccount], moment: &MarketMoment) -> BrokerLevel {
    if accounts.is_empty() {
        return BrokerLevel::Off;
    }
    let lacking = |account: &LightAccount| account.standing == Standing::NeedsLogin;
    let good = |account: &LightAccount| account.standing == Standing::GoodForToday;
    if moment.is_market_open() && accounts.iter().any(lacking) {
        return BrokerLevel::Error;
    }
    if accounts.iter().any(|account| account.login_waiting || lacking(account)) {
        return BrokerLevel::Warn;
    }
    // On a trading day every account is now good for today (none lacks a session); on another day one is enough.
    if accounts.iter().any(good) { BrokerLevel::Ok } else { BrokerLevel::Off }
}

/// D2, PICK 14: lets an alert through at most once per key (account and reason) in 10 minutes.
#[derive(Debug, Clone)]
pub struct AlertGate<K> {
    last: HashMap<K, Timestamp>,
}

impl<K> Default for AlertGate<K> {
    fn default() -> Self {
        Self { last: HashMap::new() }
    }
}

impl<K: Eq + Hash> AlertGate<K> {
    /// Whether the alert for `key` may go out at `now`; if so, `now` is remembered as its last time.
    pub fn allow(&mut self, key: K, now: Timestamp) -> bool {
        let recent = self.last.get(&key).is_some_and(|at| now.duration_since(*at) < ALERT_AGAIN_AFTER);
        if recent {
            return false;
        }
        self.last.insert(key, now);
        true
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

    /// A made-up holiday on Wed 16 Dec 2026.
    fn calendar() -> TradingCalendar {
        TradingCalendar::new([date(2026, 12, 16)])
    }

    fn moment(text: &str) -> MarketMoment {
        calendar().moment(ist(text))
    }

    #[test]
    fn a6_a_name_has_1_to_32_characters_without_control_characters() {
        assert_eq!(AccountName::parse("  CLIENT-04 ").unwrap().as_str(), "CLIENT-04");
        assert_eq!(AccountName::parse("Ravi’s account").unwrap().to_string(), "Ravi’s account");
        assert_eq!(AccountName::parse(&"x".repeat(32)).unwrap().as_str().len(), 32);
        assert_eq!(AccountName::parse("   "), Err(AccountNameError::Empty));
        assert_eq!(AccountName::parse(&"x".repeat(33)), Err(AccountNameError::TooLong));
        assert_eq!(AccountName::parse("CLIENT\t04"), Err(AccountNameError::ControlCharacters));
    }

    #[test]
    fn a6_names_that_differ_only_in_case_are_the_same_name() {
        let name = AccountName::parse("CLIENT-04").unwrap();
        assert!(name.same_as("client-04"));
        assert!(name.same_as(" Client-04 "));
        assert!(!name.same_as("CLIENT-07"));
    }

    #[test]
    fn b5_on_a_trading_day_only_a_session_made_that_day_counts() {
        let made = ist("2026-12-14T16:20:03");
        assert!(session_counts(made, &moment("2026-12-14T20:00:00")), "Monday evening: Monday's session");
        assert!(!session_counts(made, &moment("2026-12-15T08:45:00")), "Tuesday: yesterday's session ended");
        assert_eq!(standing(Some(made), &moment("2026-12-15T08:45:00")), Standing::NeedsLogin);
        let morning = ist("2026-12-15T08:52:14");
        assert_eq!(standing(Some(morning), &moment("2026-12-15T15:29:00")), Standing::GoodForToday);
        assert_eq!(standing(None, &moment("2026-12-15T07:00:00")), Standing::NeedsLogin);
    }

    #[test]
    fn b5_on_a_day_without_trading_a_session_counts_for_its_24_hours() {
        let friday = ist("2026-12-18T16:00:00");
        assert_eq!(standing(Some(friday), &moment("2026-12-19T10:00:00")), Standing::GoodForToday, "Saturday");
        assert_eq!(standing(Some(friday), &moment("2026-12-19T16:00:00")), Standing::NotNeeded, "24 hours passed");
        assert_eq!(standing(None, &moment("2026-12-16T10:00:00")), Standing::NotNeeded, "a holiday");
        let saturday = ist("2026-12-19T11:00:00");
        assert_eq!(standing(Some(saturday), &moment("2026-12-21T08:00:00")), Standing::NeedsLogin, "Monday");
    }

    #[test]
    fn b5_a_session_from_the_future_does_not_count() {
        // a PC clock set back after the login
        assert!(!session_counts(ist("2026-12-15T10:00:00"), &moment("2026-12-15T09:00:00")));
    }

    #[test]
    fn b5_reminders_come_at_08_45_09_05_and_at_the_open_on_trading_days() {
        let calendar = calendar();
        assert_eq!(
            next_reminder(ist("2026-12-15T07:00:00"), &calendar),
            (ist("2026-12-15T08:45:00"), Reminder::BeforeOpen)
        );
        assert_eq!(
            next_reminder(ist("2026-12-15T08:45:00"), &calendar),
            (ist("2026-12-15T09:05:00"), Reminder::BeforeOpen)
        );
        assert_eq!(
            next_reminder(ist("2026-12-15T09:05:00"), &calendar),
            (ist("2026-12-15T09:15:00"), Reminder::MarketOpen)
        );
        assert_eq!(
            next_reminder(ist("2026-12-15T09:15:00"), &calendar),
            (ist("2026-12-17T08:45:00"), Reminder::BeforeOpen),
            "Wednesday is a holiday"
        );
        assert_eq!(next_reminder(ist("2026-12-19T09:00:00"), &calendar).0, ist("2026-12-21T08:45:00"), "Saturday");
    }

    #[test]
    fn b5_the_start_up_reminder_depends_on_the_market() {
        assert_eq!(start_up_reminder(&moment("2026-12-15T08:10:00")), Some(Reminder::BeforeOpen));
        assert_eq!(start_up_reminder(&moment("2026-12-15T11:00:00")), Some(Reminder::MarketOpen));
        assert_eq!(start_up_reminder(&moment("2026-12-15T15:44:59")), Some(Reminder::MarketOpen));
        assert_eq!(start_up_reminder(&moment("2026-12-15T15:45:00")), None, "after the close");
        assert_eq!(start_up_reminder(&moment("2026-12-16T08:10:00")), None, "a holiday");
    }

    #[test]
    fn b6_n8_sessions_are_checked_every_minute_from_08_30_to_16_00_on_trading_days() {
        let calendar = calendar();
        assert_eq!(next_session_check(ist("2026-12-15T07:00:00"), &calendar), ist("2026-12-15T08:30:00"));
        assert_eq!(next_session_check(ist("2026-12-15T08:30:00"), &calendar), ist("2026-12-15T08:31:00"));
        assert_eq!(next_session_check(ist("2026-12-15T11:02:30"), &calendar), ist("2026-12-15T11:03:30"));
        assert_eq!(next_session_check(ist("2026-12-15T15:59:00"), &calendar), ist("2026-12-15T16:00:00"));
        assert_eq!(next_session_check(ist("2026-12-15T15:59:30"), &calendar), ist("2026-12-17T08:30:00"), "holiday");
        assert_eq!(next_session_check(ist("2026-12-19T10:00:00"), &calendar), ist("2026-12-21T08:30:00"), "Saturday");
    }

    fn linked(standing: Standing) -> LightAccount {
        LightAccount { standing, login_waiting: false }
    }

    #[test]
    fn d1_the_broker_light_is_off_without_a_linked_account() {
        assert_eq!(broker_level(&[], &moment("2026-12-15T11:00:00")), BrokerLevel::Off);
    }

    #[test]
    fn d1_green_when_every_linked_account_has_a_session_good_for_today() {
        let ok = linked(Standing::GoodForToday);
        assert_eq!(broker_level(&[ok, ok], &moment("2026-12-15T11:00:00")), BrokerLevel::Ok);
        assert_eq!(broker_level(&[ok], &moment("2026-12-15T07:00:00")), BrokerLevel::Ok);
    }

    #[test]
    fn d1_amber_before_the_open_and_red_in_market_hours_without_todays_login() {
        let need = linked(Standing::NeedsLogin);
        let ok = linked(Standing::GoodForToday);
        assert_eq!(broker_level(&[need], &moment("2026-12-15T08:45:00")), BrokerLevel::Warn);
        assert_eq!(broker_level(&[ok, need], &moment("2026-12-15T09:14:59")), BrokerLevel::Warn);
        assert_eq!(broker_level(&[ok, need], &moment("2026-12-15T09:15:00")), BrokerLevel::Error);
        assert_eq!(broker_level(&[need], &moment("2026-12-15T15:44:59")), BrokerLevel::Error);
        assert_eq!(broker_level(&[need], &moment("2026-12-15T15:45:00")), BrokerLevel::Warn, "after the close");
    }

    #[test]
    fn d1_a_waiting_login_is_amber_but_red_still_wins_in_market_hours() {
        let waiting = LightAccount { standing: Standing::NeedsLogin, login_waiting: true };
        assert_eq!(broker_level(&[waiting], &moment("2026-12-15T08:50:00")), BrokerLevel::Warn);
        assert_eq!(broker_level(&[waiting], &moment("2026-12-15T10:00:00")), BrokerLevel::Error);
        let again = LightAccount { standing: Standing::GoodForToday, login_waiting: true };
        assert_eq!(broker_level(&[again], &moment("2026-12-15T10:00:00")), BrokerLevel::Warn, "log in again");
    }

    #[test]
    fn d1_on_a_day_without_trading_any_valid_session_is_green_and_none_is_off() {
        let ok = linked(Standing::GoodForToday);
        let none = linked(Standing::NotNeeded);
        assert_eq!(broker_level(&[ok, none], &moment("2026-12-19T10:00:00")), BrokerLevel::Ok);
        assert_eq!(broker_level(&[none], &moment("2026-12-19T10:00:00")), BrokerLevel::Off);
    }

    #[test]
    fn d2_an_accounts_alert_repeats_at_most_once_in_10_minutes_per_reason() {
        let mut gate = AlertGate::default();
        assert!(gate.allow(("CLIENT-04", "ended"), ist("2026-12-15T11:02:00")));
        assert!(!gate.allow(("CLIENT-04", "ended"), ist("2026-12-15T11:11:59")));
        assert!(gate.allow(("CLIENT-07", "ended"), ist("2026-12-15T11:05:00")), "another account");
        assert!(gate.allow(("CLIENT-04", "market_open"), ist("2026-12-15T11:05:00")), "another reason");
        assert!(gate.allow(("CLIENT-04", "ended"), ist("2026-12-15T11:12:00")));
    }
}
