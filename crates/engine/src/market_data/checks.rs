//! Check now (rule H3; the dialog approved on 2026-12-15): every Market Data check run on demand, each Pass, Warning,
//! Fail or Not checked with what it found in plain words. The session check asks the server for one spot price
//! (NIFTY 50), which also times the server's answer. The price stream asks the same when XTS closes it (brief ALG-22).

use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use domain::calendar::CalendarWarning;
use domain::market_time::{CalendarDay, MARKET_CLOSE, MarketMoment};
use domain::prices::MAX_CLOCK_LEAD;

use super::plan::spot_ref;
use super::service::Service;
use super::status::{Connection, ListView, MarketDataStatus, PricesHealth, Readiness, StreamView};
use super::views::{ClockView, clock_view};
use super::words::{self, indian};
use crate::brokers::xts::rest::XtsError;

/// How long the session check waits for the server's answer.
const SESSION_CHECK_WAIT: Duration = Duration::from_secs(5);
/// A last update this close to the close counts as "at the close".
const AT_THE_CLOSE: SignedDuration = SignedDuration::from_mins(1);

/// What Check now found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckReport {
    pub checked_at: Timestamp,
    /// How long the checks took.
    pub took_ms: u64,
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
    /// Session, stream, subscriptions, last tick, today's list, trading calendar, PC clock.
    pub checks: Vec<CheckResult>,
}

/// One check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckResult {
    /// "session", "stream", "subscriptions", "last_tick", "list", "calendar" or "clock".
    pub code: &'static str,
    pub title: &'static str,
    pub state: CheckState,
    /// What it found, in plain words. A part between double asterisks (**like this**) is shown in bold.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Pass,
    Warning,
    Fail,
    NotChecked,
}

/// The server's answer to one price request.
pub(super) enum Answer {
    /// Not asked: no session, or no spot to ask for.
    NotAsked,
    Answered {
        took: Duration,
        price_time: Option<Timestamp>,
    },
    SessionEnded(String),
    Failed(String),
}

impl Service {
    /// Runs every check now (rule H3).
    pub async fn run_checks(&mut self, trace_id: Uuid) -> CheckReport {
        let started = Instant::now();
        let answer = self.ask_server(trace_id).await;
        let now = self.now();
        let moment = self.deps.calendar.trading.moment(now);
        let status = self.status();
        let checks = vec![
            self.check_session(&status, &answer),
            check_stream(&status, &moment),
            self.check_subscriptions(&status),
            self.check_last_tick(&status, &moment),
            check_list(&status, &moment),
            self.check_calendar(&moment),
            self.check_clock(&moment, &answer, now),
        ];
        let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let failed = checks.iter().filter(|check| check.state == CheckState::Fail).count();
        tracing::info!(event = "market_data.checked", trace_id = %trace_id.simple(), failed, took_ms, "Check now ran");
        CheckReport { checked_at: now, took_ms, trace_id, checks }
    }

    /// Asks the server for NIFTY 50's price (or another spot), to see the session works and how fast it answers. When
    /// the answer is that the session has ended, rule K4 has already been followed: the app logged in again.
    pub(super) async fn ask_server(&mut self, trace_id: Uuid) -> Answer {
        let Some(session) = self.session.clone() else { return Answer::NotAsked };
        let spot = self.header_spots.first().cloned().or_else(|| self.picked_spots().into_iter().next());
        let Some(spot) = spot else { return Answer::NotAsked };
        let asked = [spot_ref(&spot)];
        let started = Instant::now();
        match tokio::time::timeout(SESSION_CHECK_WAIT, session.client.quotes(&session.token, &asked)).await {
            Ok(Ok(quotes)) => {
                let took = started.elapsed();
                let price_time = quotes.first().and_then(|quote| quote.updated_at);
                for quote in quotes {
                    self.prices.update(quote);
                }
                Answer::Answered { took, price_time }
            }
            Ok(Err(XtsError::SessionEnded { description, .. })) => {
                self.session_ended(&description, trace_id).await;
                Answer::SessionEnded(description)
            }
            Ok(Err(e)) => Answer::Failed(e.to_string()),
            Err(_) => Answer::Failed(format!("no answer within {} s", SESSION_CHECK_WAIT.as_secs())),
        }
    }

    fn check_session(&self, status: &MarketDataStatus, answer: &Answer) -> CheckResult {
        let result = |state, detail: String| CheckResult { code: "session", title: "Session", state, detail };
        if let Answer::SessionEnded(reason) = answer {
            return result(
                CheckState::Fail,
                format!("The server says the session has ended ({reason}). Logging in again."),
            );
        }
        let Some(session) = &status.session else {
            let (state, detail) = not_logged_in(&status.connection);
            return result(state, detail);
        };
        let valid = format!("Valid until **{}**.", words::ist_day_time(session.valid_until));
        match answer {
            Answer::Answered { took, .. } => {
                result(CheckState::Pass, format!("{valid} The server answered in {} ms.", took.as_millis()))
            }
            Answer::Failed(problem) => {
                result(CheckState::Warning, format!("{valid} The server did not answer a price request: {problem}."))
            }
            Answer::NotAsked | Answer::SessionEnded(_) => result(CheckState::Pass, valid),
        }
    }

    fn check_subscriptions(&self, status: &MarketDataStatus) -> CheckResult {
        let result =
            |state, detail: String| CheckResult { code: "subscriptions", title: "Subscriptions", state, detail };
        if status.session.is_none() {
            return result(CheckState::NotChecked, "Not logged in, so nothing streams.".to_owned());
        }
        let subscriptions = &status.subscriptions;
        let count = |n: u32| indian(usize::try_from(n).unwrap_or(usize::MAX));
        let busiest = match subscriptions.limit {
            Some(limit) => format!("up to {} of {}", count(subscriptions.busiest), count(limit)),
            None => format!("up to {} (the key's limit is not known yet)", count(subscriptions.busiest)),
        };
        if !self.stream_joined {
            return result(
                CheckState::Warning,
                format!("{} to restore when the stream is back ({busiest}).", count(subscriptions.in_use)),
            );
        }
        let in_use = format!("{} in use, {busiest} on the busiest day.", count(subscriptions.in_use));
        if let Some(pick) = status.picks.iter().find(|pick| !pick.readiness.is_ready()) {
            let why = match &pick.readiness {
                Readiness::NotStreaming { reason }
                | Readiness::Waiting { reason }
                | Readiness::Subscribing { reason } => reason.clone(),
                Readiness::NotTradable { reasons } => reasons.join("; "),
                Readiness::Ready => String::new(),
            };
            return result(CheckState::Warning, format!("{in_use} {} is not ready: {why}.", pick.name));
        }
        if subscriptions.limit.is_some_and(|limit| subscriptions.in_use >= limit) {
            return result(CheckState::Warning, format!("{in_use} The limit is reached."));
        }
        let names: Vec<&str> = status.picks.iter().map(|pick| pick.name.as_str()).collect();
        let whole = match names.as_slice() {
            [] => " Only the header's spots stream: nothing is picked.".to_owned(),
            [one] => format!(" {one} streams its whole window."),
            [rest @ .., last] => format!(" {} and {last} stream their whole windows.", rest.join(", ")),
        };
        result(CheckState::Pass, format!("{in_use}{whole}"))
    }

    fn check_last_tick(&self, status: &MarketDataStatus, moment: &MarketMoment) -> CheckResult {
        let result = |state, detail: String| CheckResult { code: "last_tick", title: "Last tick", state, detail };
        let feed = self.prices.feed(moment.at);
        let Some(last) = feed.last_tick_at else {
            return if self.stream_joined && moment.is_market_open() {
                result(CheckState::Warning, "No price update has arrived yet.".to_owned())
            } else {
                result(CheckState::NotChecked, "No price update has arrived since the app started.".to_owned())
            };
        };
        let when = format!("{} IST", words::ist_time_millis(last));
        if !moment.is_market_open() {
            let close = domain::market_time::ist_timestamp(moment.date, MARKET_CLOSE);
            let at_close = moment.is_trading_day && last.duration_since(close).abs() <= AT_THE_CLOSE;
            let detail = if at_close {
                format!("{when}, at the close.")
            } else {
                format!("{when}. The market is closed, so no updates are expected.")
            };
            return result(CheckState::Pass, detail);
        }
        let ago = format!("{} ago ({when}).", age_words(moment.at.duration_since(last)));
        match &status.prices {
            PricesHealth::Fresh => {
                let every = if self.picked_spots().is_empty() {
                    "The header's spots updated in the last 60 s."
                } else {
                    "Every picked spot updated in the last 60 s."
                };
                result(CheckState::Pass, format!("{ago} {every}"))
            }
            PricesHealth::Opening => {
                result(CheckState::Warning, format!("{ago} Waiting for the first prices after the open."))
            }
            PricesHealth::SpotEnded => {
                result(CheckState::Pass, format!("{ago} Spot ended at 15:30 IST; options trade until 15:45 IST."))
            }
            PricesHealth::Stale { name, since } => result(
                CheckState::Fail,
                format!(
                    "{ago} {}: prices are stale, so nothing new opens.",
                    words::sentence(&words::stale_detail(name, *since))
                ),
            ),
            PricesHealth::NotMoving => result(
                CheckState::Fail,
                format!("{ago} No picked spot has moved since 09:15 IST: is the market closed today?"),
            ),
            PricesHealth::ClockBehind => {
                result(CheckState::Fail, format!("{ago} Price times run ahead of the PC clock (see PC clock)."))
            }
            PricesHealth::NotStreaming | PricesHealth::MarketClosed => {
                let state = if moment.at.duration_since(last) > domain::prices::SPOT_MAX_AGE {
                    CheckState::Fail
                } else {
                    CheckState::Warning
                };
                result(state, format!("{ago} Prices count as stale after 60 s."))
            }
        }
    }

    fn check_calendar(&self, moment: &MarketMoment) -> CheckResult {
        let result = |state, detail: String| CheckResult { code: "calendar", title: "Trading calendar", state, detail };
        let calendar = &self.deps.calendar;
        let today = moment.date;
        let warnings = calendar.warnings(today);
        if warnings.iter().any(|warning| matches!(warning, CalendarWarning::DayUnknown { .. })) {
            return result(
                CheckState::Fail,
                format!(
                    "**No holiday file covers today ({}).** Nothing new opens until the year's file is added.",
                    words::day_date(today)
                ),
            );
        }
        let base = match calendar.trading.day(today) {
            CalendarDay::Trading if !is_after_close(moment) => {
                let file = calendar.years.iter().find(|year| year.year == today.year());
                match file {
                    Some(file) if warnings.is_empty() => format!(
                        "Today is a trading day ({} file, approved {}, decision {}).",
                        file.year,
                        words::long_date(file.approved_on),
                        file.decision
                    ),
                    _ => "Today is a trading day.".to_owned(),
                }
            }
            day => {
                let next_open = calendar.trading.next_open(moment.at);
                let why = match day {
                    CalendarDay::Holiday => calendar.holiday(today).map_or_else(
                        || "Today is a holiday. ".to_owned(),
                        |holiday| format!("Today is a holiday ({}). ", holiday.name),
                    ),
                    _ => String::new(),
                };
                let login = if self.is_set_up() { "; Market Data logs in at 08:25" } else { "" };
                format!("{why}Next open **{}**{login}.", words::ist_day_time(next_open))
            }
        };
        let missing: Vec<i16> = warnings
            .iter()
            .filter_map(|warning| match warning {
                CalendarWarning::YearMissing { year } => Some(*year),
                CalendarWarning::DayUnknown { .. } => None,
            })
            .collect();
        match missing.first() {
            None => result(CheckState::Pass, base),
            Some(year) => {
                let needed = jiff::civil::Date::new(*year, 1, 1).map_or_else(|_| year.to_string(), words::day_date);
                let state = if *year == today.year() { CheckState::Fail } else { CheckState::Warning };
                result(state, format!("{base} The **{year} holiday file is missing**: it is needed before {needed}."))
            }
        }
    }

    fn check_clock(&self, moment: &MarketMoment, answer: &Answer, now: Timestamp) -> CheckResult {
        let result = |state, detail: String| CheckResult { code: "clock", title: "PC clock", state, detail };
        let from_feed = self.prices.feed(now).clock_lead;
        // A quote's time is that of the last update, which can be older than now; it can only show a clock behind.
        let from_answer = match answer {
            Answer::Answered { price_time: Some(at), .. } if moment.is_market_open() => {
                Some(at.duration_since(now)).filter(|lead| *lead > SignedDuration::from_secs(1))
            }
            _ => None,
        };
        match clock_view(from_feed.or(from_answer)) {
            ClockView::NotChecked if !moment.is_market_open() => result(
                CheckState::NotChecked,
                "Not checked: with the market closed there is no fresh exchange time to compare with.".to_owned(),
            ),
            ClockView::NotChecked => result(
                CheckState::NotChecked,
                "Not checked: no price update in the last 10 s to compare with.".to_owned(),
            ),
            ClockView::Within => result(CheckState::Pass, "Within 1 s of the exchange.".to_owned()),
            ClockView::Behind { seconds, too_far: true } => result(
                CheckState::Fail,
                format!(
                    "**{seconds} s behind the exchange: check the PC clock.** Price times more than {} s ahead of it \
                     count as stale, so nothing new opens.",
                    MAX_CLOCK_LEAD.as_secs()
                ),
            ),
            ClockView::Behind { seconds, .. } => result(
                CheckState::Warning,
                format!(
                    "{seconds} s behind the exchange. At more than {} s prices count as stale: set the clock right, \
                     for example by turning on automatic time.",
                    MAX_CLOCK_LEAD.as_secs()
                ),
            ),
            ClockView::Late { seconds } => result(
                CheckState::Warning,
                format!(
                    "Price updates arrive {seconds} s after their exchange time: the PC clock may be ahead, or the feed is slow."
                ),
            ),
        }
    }
}

fn not_logged_in(connection: &Connection) -> (CheckState, String) {
    match connection {
        Connection::NotSetUp => (CheckState::NotChecked, "Market Data is not set up.".to_owned()),
        Connection::NoKeyStore { .. } => {
            (CheckState::NotChecked, "This computer has no key store for the keys, so Market Data is off.".to_owned())
        }
        Connection::Waiting { next_login_at } => (
            CheckState::NotChecked,
            format!("Not logged in. The next login is at **{}**.", words::ist_day_time(*next_login_at)),
        ),
        Connection::LoggingIn { .. } => (CheckState::Warning, "Logging in now.".to_owned()),
        Connection::Connected { .. } => (CheckState::Warning, "Logged in, but no session is held.".to_owned()),
        Connection::Retrying { reason, next_try_at, .. } => (
            CheckState::Fail,
            format!("The last login failed ({reason}). The next try is at {} IST.", words::ist_time(*next_try_at)),
        ),
        Connection::LoginRefused { at, reason, .. } => (
            CheckState::Fail,
            format!("**The server refused the key or secret** at {} IST: {reason}.", words::ist_time(*at)),
        ),
        Connection::KeyInUseElsewhere { .. } => (
            CheckState::Fail,
            "**Stopped: another program is using the key.** Close it, then press Reconnect.".to_owned(),
        ),
        Connection::Disconnected { at } => {
            (CheckState::NotChecked, format!("Disconnected at {} IST. Connect logs in again.", words::ist_time(*at)))
        }
    }
}

fn check_stream(status: &MarketDataStatus, moment: &MarketMoment) -> CheckResult {
    let result = |state, detail: String| CheckResult { code: "stream", title: "Stream", state, detail };
    match &status.stream {
        StreamView::Connected { since } => {
            let closed =
                if moment.is_market_open() { "" } else { " The market is closed, so no updates are expected." };
            result(CheckState::Pass, format!("Connected since {} IST.{closed}", words::ist_time(*since)))
        }
        StreamView::Reconnecting { since, tries, next_try_at, .. } => {
            let tried = if *tries == 1 { "1 try".to_owned() } else { format!("{tries} tries") };
            let lead = format!(
                "Reconnecting since {} IST: {tried}, the next at {}.",
                words::ist_time(*since),
                words::ist_time(*next_try_at)
            );
            match status.down_turns_red_at {
                Some(red_at) if red_at > moment.at => result(
                    CheckState::Warning,
                    format!("{lead} Data turns red at {} if it is still down.", words::ist_time(red_at)),
                ),
                Some(_) => result(CheckState::Fail, format!("{lead} Data is red: nothing new opens until it is back.")),
                None => result(CheckState::Warning, lead),
            }
        }
        StreamView::Connecting { since } => {
            result(CheckState::Warning, format!("Connecting since {} IST.", words::ist_time(*since)))
        }
        StreamView::Off if status.session.is_some() => {
            result(CheckState::Warning, "The price stream is starting.".to_owned())
        }
        StreamView::Off => result(CheckState::NotChecked, "Not logged in, so the price stream is off.".to_owned()),
    }
}

fn check_list(status: &MarketDataStatus, moment: &MarketMoment) -> CheckResult {
    let result = |state, detail: String| CheckResult { code: "list", title: "Today\u{2019}s list", state, detail };
    let late = moment.is_market_open();
    let missing = if late { CheckState::Fail } else { CheckState::Warning };
    match &status.list {
        ListView::InUse { contracts, downloaded_at, .. } => result(
            CheckState::Pass,
            format!(
                "In use: {} contracts, downloaded at {} IST.",
                indian(usize::try_from(*contracts).unwrap_or(usize::MAX)),
                words::ist_time(*downloaded_at)
            ),
        ),
        ListView::NotNeeded { .. } => result(CheckState::Pass, "Not needed today: the market is closed.".to_owned()),
        ListView::Downloading { since, tries } => result(
            missing,
            format!("Downloading since {} IST (try {}).", words::ist_time(*since), tries.saturating_add(1)),
        ),
        ListView::Waiting { .. } if late => {
            result(CheckState::Fail, "**No list for today.** Nothing new opens until one passes its checks.".to_owned())
        }
        ListView::Waiting { .. } => result(
            CheckState::Warning,
            "Not downloaded yet: it is downloaded from 08:30 IST once Market Data is connected.".to_owned(),
        ),
        ListView::Failing { tries, last_at, detail, next_try_at, .. } => {
            let next = next_try_at.map_or_else(String::new, |at| format!(" Next try at {} IST.", words::ist_time(at)));
            result(missing, format!("Try {tries} failed at {} IST: {detail}.{next}", words::ist_time(*last_at)))
        }
    }
}

/// After the close on a trading day.
fn is_after_close(moment: &MarketMoment) -> bool {
    moment.is_trading_day && moment.time >= MARKET_CLOSE
}

/// "0.4 s", "41 s", "3 min".
fn age_words(age: SignedDuration) -> String {
    let millis = age.as_millis().max(0);
    if millis < 10_000 {
        format!("{}.{} s", millis / 1000, (millis % 1000) / 100)
    } else if millis < 120_000 {
        format!("{} s", millis / 1000)
    } else {
        format!("{} min", millis / 60_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h3_ages_read_as_the_dialog_shows_them() {
        assert_eq!(age_words(SignedDuration::from_millis(418)), "0.4 s");
        assert_eq!(age_words(SignedDuration::from_millis(41_077)), "41 s");
        assert_eq!(age_words(SignedDuration::from_mins(3)), "3 min");
    }
}
