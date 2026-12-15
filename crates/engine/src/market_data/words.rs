//! The words Market Data shows: the Data light's text (rule H1, connection and list parts), connection log details
//! and alerts, with times in IST and numbers in Indian digit grouping (addendum F.5, F.6). One place, so the screens,
//! the log and the alerts say the same thing.

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};

use domain::instruments::{Exchange, ListChange};
use domain::market_time::{MARKET_OPEN, MarketMoment, market_time_zone};

use super::status::{Connection, Light, LightLevel, ListView, PickView, Readiness, StreamView};
use crate::instruments::daily::DayList;

/// A session lasts 24 hours from its login (rule K3).
const SESSION_HOURS: i64 = 24;

/// How loud an in-app alert is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertLevel {
    Warning,
    Error,
}

impl AlertLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            AlertLevel::Warning => "warning",
            AlertLevel::Error => "error",
        }
    }
}

/// When a session that started at `logged_in_at` ends.
pub fn session_ends(logged_in_at: Timestamp) -> Timestamp {
    logged_in_at.checked_add(SignedDuration::from_hours(SESSION_HOURS)).unwrap_or(logged_in_at)
}

/// "10:03:12", in IST.
pub fn ist_time(at: Timestamp) -> String {
    at.to_zoned_datetime(market_time_zone()).strftime("%H:%M:%S").to_string()
}

/// "Tue 15 Dec, 08:25 IST".
pub fn ist_day_time(at: Timestamp) -> String {
    at.to_zoned_datetime(market_time_zone()).strftime("%a %-d %b, %H:%M IST").to_string()
}

/// "29 Sep 2027".
pub fn long_date(date: Date) -> String {
    date.strftime("%-d %b %Y").to_string()
}

/// "1 s", "30 s".
pub fn wait(duration: SignedDuration) -> String {
    format!("{} s", duration.as_secs())
}

/// Indian digit grouping: 1,02,418 (addendum F.5).
pub fn indian(n: usize) -> String {
    let digits = n.to_string();
    if digits.len() <= 3 {
        return digits;
    }
    let (head, last_three) = digits.split_at(digits.len() - 3);
    let mut groups: Vec<&str> = Vec::new();
    let mut end = head.len();
    while end > 2 {
        groups.push(&head[end - 2..end]);
        end -= 2;
    }
    groups.push(&head[..end]);
    groups.reverse();
    format!("{},{last_three}", groups.join(","))
}

/// The first letter in capitals, for a reason that starts a sentence.
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

pub fn no_certificates(problem: &str) -> String {
    format!("server certificates cannot be checked on this computer ({problem})")
}

/// "NIFTY: 173 subscriptions, its spot and option window".
pub fn subscribed_detail(name: &str, subscriptions: usize) -> String {
    let what = if subscriptions > 1 { "its spot and option window" } else { "its spot" };
    format!("{name}: {} subscriptions, {what}", indian(subscriptions))
}

/// "1,02,418 contracts, 0 skipped, 1 change".
pub fn downloaded_detail(list: &DayList) -> String {
    let changes = list.changes.len();
    let plural = if changes == 1 { "change" } else { "changes" };
    format!(
        "{} contracts, {} skipped, {changes} {plural}",
        indian(usize::try_from(list.list.contracts()).unwrap_or(usize::MAX)),
        indian(usize::try_from(list.list.skipped_rows).unwrap_or(usize::MAX)),
    )
}

pub fn list_in_use(list: &DayList) -> ListView {
    let contracts = |exchange: Exchange| -> u32 {
        list.list
            .instruments
            .values()
            .filter(|instrument| instrument.key.exchange == exchange)
            .map(|instrument| instrument.contracts())
            .fold(0, u32::saturating_add)
    };
    ListView::InUse {
        trading_day: list.trading_day,
        downloaded_at: list.downloaded_at,
        instruments: u32::try_from(list.list.instruments.len()).unwrap_or(u32::MAX),
        contracts: list.list.contracts(),
        contracts_nse: contracts(Exchange::Nse),
        contracts_bse: contracts(Exchange::Bse),
        skipped_rows: list.list.skipped_rows,
        changes: u32::try_from(list.changes.len()).unwrap_or(u32::MAX),
        previous_day: list.previous_day,
        file_name: list.file_name.clone(),
        file_bytes: list.file_bytes,
    }
}

/// The alert title for a lot size or freeze quantity change on a picked instrument (PICK 9).
pub fn change_title(change: &ListChange) -> String {
    let instrument = &change.instrument().name;
    match change {
        ListChange::LotSize { .. } => format!("{instrument} lot size changes"),
        ListChange::FreezeQuantity { .. } => format!("{instrument} freeze quantity changes"),
        other => format!("{instrument}: {}", other.code()),
    }
}

pub fn change_text(change: &ListChange) -> String {
    let instrument = &change.instrument().name;
    let from = |every: bool, expiry: &Date| {
        if every { String::new() } else { format!(" from the {} expiry", long_date(*expiry)) }
    };
    match change {
        ListChange::LotSize { from_expiry, every_expiry, before, after, .. } => format!(
            "{instrument} lot size changes from {before} to {after}{} (today's list). Runs keep their lots; a position \
             rolled into such an expiry trades {after} units a lot.",
            from(*every_expiry, from_expiry)
        ),
        ListChange::FreezeQuantity { from_expiry, every_expiry, before, after, .. } => format!(
            "{instrument} freeze quantity changes from {before} to {after}{} (today's list). Orders are split below it.",
            from(*every_expiry, from_expiry)
        ),
        other => other.to_string(),
    }
}

pub fn light_not_set_up() -> Light {
    Light { level: LightLevel::Off, text: "Market Data: not set up".to_owned() }
}

/// What the Data light is made from.
#[derive(Debug, Clone, Copy)]
pub struct LightInput<'a> {
    pub connection: &'a Connection,
    pub stream: &'a StreamView,
    pub list: &'a ListView,
    pub picks: &'a [PickView],
    pub moment: MarketMoment,
}

/// The Data light (rule H1), from the connection, the stream, today's list and the picks. Price freshness joins it
/// with part 5c.
pub fn light(input: &LightInput<'_>) -> Light {
    let light = |level, text: String| Light { level, text };
    match input.connection {
        Connection::NotSetUp => light_not_set_up(),
        Connection::NoKeyStore { .. } => {
            light(LightLevel::Off, "Market Data: off, this computer has no key store for the keys".to_owned())
        }
        Connection::Waiting { next_login_at } => {
            light(LightLevel::Off, format!("Market Data: not connected; next login {}", ist_day_time(*next_login_at)))
        }
        Connection::LoggingIn { .. } => light(LightLevel::Warn, "Market Data: logging in".to_owned()),
        Connection::Retrying { next_try_at, .. } => light(
            LightLevel::Warn,
            format!("Market Data: the login failed; next try at {} IST", ist_time(*next_try_at)),
        ),
        Connection::LoginRefused { .. } => light(LightLevel::Error, "Market Data: login refused".to_owned()),
        Connection::KeyInUseElsewhere { .. } => {
            light(LightLevel::Error, "Market Data: stopped, another program is using the key".to_owned())
        }
        Connection::Disconnected { .. } => light(LightLevel::Off, "Market Data: disconnected".to_owned()),
        Connection::Connected { .. } => connected_light(input),
    }
}

fn connected_light(input: &LightInput<'_>) -> Light {
    let light = |level, text: String| Light { level, text };
    match input.stream {
        StreamView::Reconnecting { since, .. } => {
            return light(
                LightLevel::Warn,
                format!("Market Data: stream lost at {} IST, reconnecting", ist_time(*since)),
            );
        }
        StreamView::Off | StreamView::Connecting { .. } => {
            return light(LightLevel::Warn, "Market Data: starting the price stream".to_owned());
        }
        StreamView::Connected { .. } => {}
    }
    match input.list {
        ListView::InUse { .. } => {
            if let Some(pick) = input.picks.iter().find(|pick| !pick.readiness.is_ready()) {
                let name = &pick.name;
                let text = match &pick.readiness {
                    Readiness::NotTradable { .. } => format!("Market Data: {name} is not tradable today"),
                    Readiness::NotStreaming { .. } => format!("Market Data: {name} is not streaming"),
                    Readiness::Waiting { reason } => format!("Market Data: {name} is not ready ({reason})"),
                    Readiness::Ready => String::new(),
                };
                return light(LightLevel::Warn, text);
            }
            if input.moment.is_market_open() {
                light(LightLevel::Ok, "Market Data: connected, today's list in use".to_owned())
            } else {
                light(LightLevel::Ok, "Market Data: connected, market closed, today's list in use".to_owned())
            }
        }
        ListView::NotNeeded { .. } => light(LightLevel::Ok, "Market Data: connected, market closed today".to_owned()),
        ListView::Waiting { .. } | ListView::Downloading { .. } | ListView::Failing { .. } => {
            if input.moment.is_at_or_after(MARKET_OPEN) {
                light(LightLevel::Error, "Market Data: no instrument list for today".to_owned())
            } else {
                light(LightLevel::Warn, "Market Data: connected; today's list not downloaded yet (08:30)".to_owned())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn numbers_use_indian_digit_grouping() {
        let cases = [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (65_000, "65,000"),
            (102_418, "1,02,418"),
            (1_234_567, "12,34,567"),
            (10_000_000, "1,00,00,000"),
        ];
        for (n, text) in cases {
            assert_eq!(indian(n), text);
        }
    }

    #[test]
    fn times_are_shown_in_ist() {
        let at: Timestamp = "2026-12-15T02:55:00Z".parse().unwrap();
        assert_eq!(ist_time(at), "08:25:00");
        assert_eq!(ist_day_time(at), "Tue 15 Dec, 08:25 IST");
        assert_eq!(long_date(date(2027, 9, 29)), "29 Sep 2027");
        assert_eq!(
            session_ends("2026-12-14T02:55:01Z".parse().unwrap()),
            "2026-12-15T02:55:01Z".parse::<Timestamp>().unwrap()
        );
        assert_eq!(sentence("expiry 2026-12-25 falls on a holiday"), "Expiry 2026-12-25 falls on a holiday");
    }

    fn moment(time: &str, is_trading_day: bool) -> MarketMoment {
        let local: jiff::civil::DateTime = format!("2026-12-14T{time}").parse().unwrap();
        MarketMoment {
            at: domain::market_time::ist_timestamp(local.date(), local.time()),
            date: local.date(),
            time: local.time(),
            is_trading_day,
        }
    }

    #[test]
    fn h1_the_light_shows_connection_and_list_problems() {
        let connected = Connection::Connected { since: Timestamp::UNIX_EPOCH };
        let stream = StreamView::Connected { since: Timestamp::UNIX_EPOCH };
        let waiting = ListView::Waiting { from: None, last_list_day: None };
        let input = |connection, list, time| LightInput {
            connection,
            stream: &stream,
            list,
            picks: &[],
            moment: moment(time, true),
        };
        assert_eq!(light(&input(&connected, &waiting, "08:27:00")).level, LightLevel::Warn);
        let late = light(&input(&connected, &waiting, "09:16:40"));
        assert_eq!((late.level, late.text.as_str()), (LightLevel::Error, "Market Data: no instrument list for today"));
        let kicked = Connection::KeyInUseElsewhere { since: Timestamp::UNIX_EPOCH, reason: String::new() };
        assert_eq!(light(&input(&kicked, &waiting, "10:41:30")).level, LightLevel::Error);
        assert_eq!(light(&input(&Connection::NotSetUp, &waiting, "10:41:30")).level, LightLevel::Off);
        let lost = StreamView::Reconnecting {
            since: "2026-12-14T04:32:11Z".parse().unwrap(),
            reason: String::new(),
            tries: 5,
            next_try_at: Timestamp::UNIX_EPOCH,
        };
        let reconnecting = light(&LightInput { stream: &lost, ..input(&connected, &waiting, "10:02:52") });
        assert_eq!(reconnecting.text, "Market Data: stream lost at 10:02:11 IST, reconnecting");
    }
}
