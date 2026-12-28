//! The words Market Data shows: the Data light's text (rule H1), connection log details and alerts (rule H2), with
//! times in IST and numbers in Indian digit grouping (addendum F.5, F.6). One place, so the screens, the log and the
//! alerts say the same thing.

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};

use domain::instruments::{Exchange, ListChange};
use domain::market_data::{SUBSCRIPTION_SPACING, is_down_too_long};
use domain::market_time::{MarketMoment, market_time_zone};

use super::plan::{Group, join_names};
use super::status::{
    Connection, Light, LightLevel, ListView, PickView, PricesHealth, Readiness, RequestProblem, StreamView,
    SubscriptionsView,
};
use crate::brokers::xts::rest::XtsError;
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

/// "Fri 1 Jan 2027".
pub fn day_date(date: Date) -> String {
    date.strftime("%a %-d %b %Y").to_string()
}

/// "08:25", in IST.
pub fn ist_hour_minute(at: Timestamp) -> String {
    at.to_zoned_datetime(market_time_zone()).strftime("%H:%M").to_string()
}

/// "11:24:32.981", in IST.
pub fn ist_time_millis(at: Timestamp) -> String {
    at.to_zoned_datetime(market_time_zone()).strftime("%H:%M:%S%.3f").to_string()
}

/// "NIFTY 50 not updated since 10:41:07 IST"; "since the open" when it has not been updated today.
pub fn stale_detail(name: &str, since: Option<Timestamp>) -> String {
    match since {
        Some(since) => format!("{name} not updated since {} IST", ist_time(since)),
        None => format!("{name} not updated since the open"),
    }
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

/// "strikes subscribing (1 of 2 requests sent)": why a picked instrument is not ready while its requests go (rule P5).
pub fn subscribing(sent: usize, all: usize) -> String {
    let requests = if all == 1 { "request" } else { "requests" };
    format!("strikes subscribing ({sent} of {all} {requests} sent)")
}

/// "182 subscriptions to send in 2 requests, 10 s apart", when the stream connects (rules K5 and P5).
pub fn to_send_detail(subscriptions: usize, requests: usize, restoring: bool) -> String {
    let what = if restoring { "to restore" } else { "to send" };
    let pace = match requests {
        0 => String::new(),
        1 => " in 1 request".to_owned(),
        _ => format!(" in {requests} requests, {} apart", wait(SUBSCRIPTION_SPACING)),
    };
    format!("{} subscriptions {what}{pace}", indian(subscriptions))
}

/// Whom a subscription request was for: "header spots and NIFTY".
pub(super) fn carried(groups: &[Group]) -> String {
    join_names(&groups.iter().map(Group::name).collect::<Vec<_>>())
}

/// Why a subscription request did not go through (rule P5): coming too soon in plain words with the server's code,
/// anything else as the server said it.
pub fn request_problem(error: &XtsError) -> RequestProblem {
    let refused = matches!(error, XtsError::Refused { .. } | XtsError::TooManyRequests);
    let reason = match error {
        XtsError::TooManyRequests => "too many subscription requests (HTTP 429)".to_owned(),
        XtsError::Refused { code, .. } if error.is_too_soon() && !code.is_empty() => {
            format!("too many subscription requests ({code})")
        }
        other => other.to_string(),
    };
    RequestProblem { refused, reason }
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
    Light { level: LightLevel::Off, text: "Market Data: not set up".to_owned(), code: "not_set_up" }
}

/// What the Data light is made from.
#[derive(Debug, Clone, Copy)]
pub struct LightInput<'a> {
    pub connection: &'a Connection,
    pub stream: &'a StreamView,
    pub list: &'a ListView,
    pub picks: &'a [PickView],
    pub subscriptions: &'a SubscriptionsView,
    pub prices: &'a PricesHealth,
    pub moment: MarketMoment,
    /// Today is a weekday that no holiday file covers (rule C5).
    pub day_unknown: bool,
    /// When the price stream went down; `None` while it streams.
    pub down_since: Option<Timestamp>,
}

fn lit(level: LightLevel, code: &'static str, text: impl Into<String>) -> Light {
    Light { level, text: text.into(), code }
}

/// The Data light (rule H1). Red: not connected for 60 s or more in market hours, login refused, another program using
/// the key, no list by 09:15, prices stale in market hours (rules P3, P7, C6), today not covered by the calendar.
/// Amber: logging in or reconnecting, the list not yet downloaded, a picked instrument not ready, the subscription
/// limit reached, the first minute after the open. Green otherwise; off while not set up or not connected outside
/// market hours. A red reason always wins over an amber one.
pub fn light(input: &LightInput<'_>) -> Light {
    match input.connection {
        Connection::NotSetUp => return light_not_set_up(),
        Connection::NoKeyStore { .. } => {
            return lit(
                LightLevel::Off,
                "no_key_store",
                "Market Data: off, this computer has no key store for the keys",
            );
        }
        _ => {}
    }
    if input.day_unknown {
        return lit(
            LightLevel::Error,
            "day_unknown",
            "Market Data: today is not covered by a holiday file, so nothing new opens",
        );
    }
    match input.connection {
        Connection::LoginRefused { .. } => {
            return lit(LightLevel::Error, "login_refused", "Market Data: login refused");
        }
        Connection::KeyInUseElsewhere { .. } => {
            return lit(LightLevel::Error, "key_in_use", "Market Data: stopped, another program is using the key");
        }
        _ => {}
    }
    if let Some(since) = input.down_since
        && is_down_too_long(&input.moment, since)
    {
        let text = match input.connection {
            Connection::Disconnected { .. } => {
                "Market Data: disconnected in market hours, so nothing new opens".to_owned()
            }
            _ => format!("Market Data: no prices since {} IST", ist_time(since)),
        };
        return lit(LightLevel::Error, "down_too_long", text);
    }
    match input.connection {
        Connection::Waiting { next_login_at } => lit(
            LightLevel::Off,
            "waiting",
            format!("Market Data: not connected; next login {}", ist_day_time(*next_login_at)),
        ),
        Connection::LoggingIn { .. } => lit(LightLevel::Warn, "logging_in", "Market Data: logging in"),
        Connection::Retrying { next_try_at, .. } => lit(
            LightLevel::Warn,
            "retrying",
            format!("Market Data: the login failed; next try at {} IST", ist_time(*next_try_at)),
        ),
        Connection::Disconnected { .. } => lit(LightLevel::Off, "disconnected", "Market Data: disconnected"),
        Connection::Connected { .. } => connected_light(input),
        Connection::NotSetUp
        | Connection::NoKeyStore { .. }
        | Connection::LoginRefused { .. }
        | Connection::KeyInUseElsewhere { .. } => light_not_set_up(),
    }
}

fn connected_light(input: &LightInput<'_>) -> Light {
    let list_missing =
        matches!(input.list, ListView::Waiting { .. } | ListView::Downloading { .. } | ListView::Failing { .. });
    if list_missing && input.moment.is_market_open() {
        return lit(LightLevel::Error, "no_list", "Market Data: no instrument list for today");
    }
    if let Some(red) = stale_light(input.prices) {
        return red;
    }
    match input.stream {
        StreamView::Reconnecting { since, .. } => {
            return lit(
                LightLevel::Warn,
                "stream_reconnecting",
                format!("Market Data: stream lost at {} IST, reconnecting", ist_time(*since)),
            );
        }
        StreamView::Off | StreamView::Connecting { .. } => {
            return lit(LightLevel::Warn, "stream_starting", "Market Data: starting the price stream");
        }
        StreamView::Connected { .. } => {}
    }
    if list_missing {
        return lit(
            LightLevel::Warn,
            "list_waiting",
            "Market Data: connected; today's list not downloaded yet (08:30)",
        );
    }
    if matches!(input.list, ListView::NotNeeded { .. }) {
        return lit(LightLevel::Ok, "market_closed_today", "Market Data: connected, market closed today");
    }
    if let Some(pick) = input.picks.iter().find(|pick| !pick.readiness.is_ready()) {
        let name = &pick.name;
        let text = match &pick.readiness {
            Readiness::NotTradable { .. } => format!("Market Data: {name} is not tradable today"),
            Readiness::NotStreaming { .. } => format!("Market Data: {name} is not streaming"),
            Readiness::Waiting { reason } | Readiness::Subscribing { reason } => {
                format!("Market Data: {name} is not ready: {reason}")
            }
            Readiness::Ready => String::new(),
        };
        return lit(LightLevel::Warn, "pick_not_ready", text);
    }
    let subscriptions = input.subscriptions;
    if let Some(limit) = subscriptions.limit
        && subscriptions.in_use >= limit
    {
        let text = format!(
            "Market Data: subscription limit reached ({} of {})",
            indian(usize::try_from(subscriptions.in_use).unwrap_or(usize::MAX)),
            indian(usize::try_from(limit).unwrap_or(usize::MAX))
        );
        return lit(LightLevel::Warn, "limit_reached", text);
    }
    match input.prices {
        PricesHealth::Opening => {
            lit(LightLevel::Warn, "prices_opening", "Market Data: waiting for the first prices after the open")
        }
        PricesHealth::Fresh => {
            lit(LightLevel::Ok, "ok", "Market Data: connected, prices fresh, today\u{2019}s list in use")
        }
        PricesHealth::SpotEnded => lit(
            LightLevel::Ok,
            "ok",
            "Market Data: connected, spot ended at 15:30 IST, options trade until 15:45, today\u{2019}s list in use",
        ),
        _ => lit(LightLevel::Ok, "market_closed", "Market Data: connected, market closed, today\u{2019}s list in use"),
    }
}

/// The red light of stale prices (rules P3, P7 and C6), if they are.
fn stale_light(prices: &PricesHealth) -> Option<Light> {
    let light = match prices {
        PricesHealth::Stale { name, since } => {
            lit(LightLevel::Error, "prices_stale", format!("Market Data: prices stale, {}", stale_detail(name, *since)))
        }
        PricesHealth::NotMoving => lit(
            LightLevel::Error,
            "prices_not_moving",
            "Market Data: prices are not moving; is the market closed today?",
        ),
        PricesHealth::ClockBehind => lit(
            LightLevel::Error,
            "clock_behind",
            "Market Data: price times are ahead of the PC clock; check the PC clock",
        ),
        PricesHealth::NotStreaming
        | PricesHealth::MarketClosed
        | PricesHealth::Opening
        | PricesHealth::Fresh
        | PricesHealth::SpotEnded => return None,
    };
    Some(light)
}

/// The alert for a red light (rule H2): its title and text, or `None` when the light's own cause already alerted
/// (login refused, another program using the key), the calendar's reminder covers it (today unknown), or the person
/// did it (Disconnect).
pub fn red_alert(
    light: &Light,
    connection: &Connection,
    list: &ListView,
    clock_lead_secs: Option<i64>,
) -> Option<(String, String)> {
    let alert = match light.code {
        "down_too_long" if !matches!(connection, Connection::Disconnected { .. }) => (
            "No Market Data prices for 60 s".to_owned(),
            format!(
                "{}. Nothing new opens while prices are stale; the app keeps reconnecting by itself.",
                sentence(light.text.trim_start_matches("Market Data: "))
            ),
        ),
        "no_list" => {
            let last = match list {
                ListView::Failing { detail, .. } => format!(" The last try failed: {detail}."),
                _ => String::new(),
            };
            (
                "No instrument list for today".to_owned(),
                format!(
                    "Today's instrument list has not passed its checks by 09:15 IST.{last} Nothing new opens until one \
                     does; positions already held can still be squared off. It is tried again every 2 minutes."
                ),
            )
        }
        "prices_stale" => (
            "Market Data prices are stale".to_owned(),
            format!(
                "{}. Nothing new opens while prices are stale.",
                sentence(light.text.trim_start_matches("Market Data: prices stale, "))
            ),
        ),
        "prices_not_moving" => (
            "Prices are not moving: is the market closed today?".to_owned(),
            "No picked instrument's spot has moved since 09:15 IST, though the trading calendar calls today a trading \
             day. Nothing new opens. If the exchanges are closed today, the year's holiday file needs updating (you \
             approve it first)."
                .to_owned(),
        ),
        "clock_behind" => {
            let by = clock_lead_secs.map_or_else(|| "more than 5 s".to_owned(), |secs| format!("{secs} s"));
            (
                "Check the PC clock".to_owned(),
                format!(
                    "Price times are {by} ahead of this computer's clock, so prices count as stale and nothing new \
                     opens. Set the clock right, for example by turning on automatic time."
                ),
            )
        }
        _ => return None,
    };
    Some(alert)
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

    #[test]
    fn k5_p5_the_connection_log_says_in_how_many_requests_the_subscriptions_go() {
        assert_eq!(to_send_detail(182, 2, false), "182 subscriptions to send in 2 requests, 10 s apart");
        assert_eq!(to_send_detail(320, 4, true), "320 subscriptions to restore in 4 requests, 10 s apart");
        assert_eq!(to_send_detail(2, 1, false), "2 subscriptions to send in 1 request");
        assert_eq!(to_send_detail(0, 0, false), "0 subscriptions to send");
    }

    #[test]
    fn p5_a_request_is_named_after_what_it_carried() {
        let pick = |exchange, name: &str| Group::Pick(domain::instruments::InstrumentKey::new(exchange, name));
        let (nifty, sensex) = (pick(Exchange::Nse, "NIFTY"), pick(Exchange::Bse, "SENSEX"));
        assert_eq!(carried(std::slice::from_ref(&nifty)), "NIFTY");
        assert_eq!(
            carried(&[Group::Held, Group::Header, nifty, sensex]),
            "strategy runs' held contracts, header spots, NIFTY and SENSEX"
        );
    }

    #[test]
    fn k_65_why_a_request_did_not_go_through_is_told_in_the_servers_words() {
        let refused = |status, code: &str, description: &str| XtsError::Refused {
            status,
            code: code.to_owned(),
            description: description.to_owned(),
        };
        let page = "the server answered with a web page (HTTP 404 Not Found)";
        let cases = [
            (
                refused(404, "e-apirl-0004", "have reached max limit for POST /instruments/subscription"),
                true,
                "too many subscription requests (e-apirl-0004)",
            ),
            (XtsError::TooManyRequests, true, "too many subscription requests (HTTP 429)"),
            (refused(404, "", page), true, page),
            (refused(400, "e-instrument-0001", "Invalid instrument"), true, "Invalid instrument (e-instrument-0001)"),
            (XtsError::Timeout { secs: 15 }, false, "no answer within 15 s"),
        ];
        for (error, refused, reason) in cases {
            assert_eq!(request_problem(&error), RequestProblem { refused, reason: reason.to_owned() });
        }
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

    fn ist(time: &str) -> Timestamp {
        moment(time, true).at
    }

    struct Scene {
        connection: Connection,
        stream: StreamView,
        list: ListView,
        picks: Vec<PickView>,
        subscriptions: SubscriptionsView,
        prices: PricesHealth,
        day_unknown: bool,
        down_since: Option<Timestamp>,
    }

    impl Scene {
        /// Connected and streaming, today's list in use, prices fresh.
        fn good() -> Self {
            Self {
                connection: Connection::Connected { since: Timestamp::UNIX_EPOCH },
                stream: StreamView::Connected { since: Timestamp::UNIX_EPOCH },
                list: ListView::NotNeeded { last_list_day: None },
                picks: Vec::new(),
                subscriptions: SubscriptionsView { in_use: 308, today: 308, busiest: 442, limit: Some(1000) },
                prices: PricesHealth::Fresh,
                day_unknown: false,
                down_since: None,
            }
        }

        fn in_use() -> ListView {
            ListView::InUse {
                trading_day: date(2026, 12, 14),
                downloaded_at: Timestamp::UNIX_EPOCH,
                instruments: 2,
                contracts: 102_418,
                contracts_nse: 91_906,
                contracts_bse: 10_512,
                skipped_rows: 0,
                changes: 0,
                previous_day: None,
                file_name: String::new(),
                file_bytes: 0,
            }
        }

        fn light(&self, time: &str) -> Light {
            light(&LightInput {
                connection: &self.connection,
                stream: &self.stream,
                list: &self.list,
                picks: &self.picks,
                subscriptions: &self.subscriptions,
                prices: &self.prices,
                moment: moment(time, true),
                day_unknown: self.day_unknown,
                down_since: self.down_since,
            })
        }
    }

    #[test]
    fn h1_the_light_shows_connection_and_list_problems() {
        let waiting = ListView::Waiting { from: None, last_list_day: None };
        let scene = Scene { list: waiting.clone(), prices: PricesHealth::MarketClosed, ..Scene::good() };
        assert_eq!(scene.light("08:27:00").level, LightLevel::Warn);
        let late = Scene { prices: PricesHealth::Fresh, ..scene }.light("09:16:40");
        assert_eq!((late.level, late.text.as_str()), (LightLevel::Error, "Market Data: no instrument list for today"));
        let kicked = Scene {
            connection: Connection::KeyInUseElsewhere { since: Timestamp::UNIX_EPOCH, reason: String::new() },
            ..Scene::good()
        };
        assert_eq!(kicked.light("10:41:30").level, LightLevel::Error);
        let not_set_up = Scene { connection: Connection::NotSetUp, ..Scene::good() };
        assert_eq!(not_set_up.light("10:41:30").level, LightLevel::Off);
        let lost = Scene {
            stream: StreamView::Reconnecting {
                since: ist("10:02:11"),
                reason: String::new(),
                tries: 5,
                next_try_at: Timestamp::UNIX_EPOCH,
            },
            list: Scene::in_use(),
            prices: PricesHealth::NotStreaming,
            down_since: Some(ist("10:02:11")),
            ..Scene::good()
        };
        let reconnecting = lost.light("10:02:52");
        assert_eq!(reconnecting.text, "Market Data: stream lost at 10:02:11 IST, reconnecting");
        assert_eq!(reconnecting.level, LightLevel::Warn);
        let red = lost.light("10:03:11");
        assert_eq!((red.level, red.code), (LightLevel::Error, "down_too_long"));
        assert_eq!(red.text, "Market Data: no prices since 10:02:11 IST");
    }

    #[test]
    fn h1_stale_prices_a_slow_pc_clock_and_an_unknown_day_turn_data_red() {
        let base = || Scene { list: Scene::in_use(), ..Scene::good() };
        let stale = Scene {
            prices: PricesHealth::Stale { name: "NIFTY 50".to_owned(), since: Some(ist("10:41:07")) },
            ..base()
        }
        .light("10:42:10");
        assert_eq!((stale.level, stale.code), (LightLevel::Error, "prices_stale"));
        assert_eq!(stale.text, "Market Data: prices stale, NIFTY 50 not updated since 10:41:07 IST");
        let clock = Scene { prices: PricesHealth::ClockBehind, ..base() }.light("10:42:10");
        assert_eq!((clock.level, clock.code), (LightLevel::Error, "clock_behind"));
        let not_moving = Scene { prices: PricesHealth::NotMoving, ..base() }.light("09:16:00");
        assert_eq!(not_moving.text, "Market Data: prices are not moving; is the market closed today?");
        let unknown = Scene { day_unknown: true, ..base() }.light("10:00:00");
        assert_eq!((unknown.level, unknown.code), (LightLevel::Error, "day_unknown"));
    }

    #[test]
    fn h1_the_first_minute_after_the_open_and_a_full_subscription_limit_are_amber() {
        let base = || Scene { list: Scene::in_use(), ..Scene::good() };
        let opening = Scene { prices: PricesHealth::Opening, ..base() }.light("09:15:20");
        assert_eq!((opening.level, opening.code), (LightLevel::Warn, "prices_opening"));
        let full = Scene {
            subscriptions: SubscriptionsView { in_use: 1000, today: 1000, busiest: 1000, limit: Some(1000) },
            ..base()
        }
        .light("10:00:00");
        assert_eq!(full.text, "Market Data: subscription limit reached (1,000 of 1,000)");
        let good = base().light("11:24:32");
        assert_eq!((good.level, good.code), (LightLevel::Ok, "ok"));
        assert_eq!(good.text, "Market Data: connected, prices fresh, today\u{2019}s list in use");
        let closed = Scene { prices: PricesHealth::MarketClosed, ..base() }.light("15:45:00");
        assert_eq!((closed.level, closed.code), (LightLevel::Ok, "market_closed"));
    }

    #[test]
    fn i3_a_pick_whose_strikes_are_subscribing_is_amber_and_says_how_far_it_is() {
        let nifty = PickView {
            exchange: "NSE",
            name: "NIFTY".to_owned(),
            picked_at: Timestamp::UNIX_EPOCH,
            readiness: Readiness::Subscribing { reason: subscribing(1, 2) },
            need: None,
            streaming: 100,
        };
        let light = Scene { list: Scene::in_use(), picks: vec![nifty], ..Scene::good() }.light("09:20:33");
        assert_eq!((light.level, light.code), (LightLevel::Warn, "pick_not_ready"));
        assert_eq!(light.text, "Market Data: NIFTY is not ready: strikes subscribing (1 of 2 requests sent)");
        assert_eq!(subscribing(0, 1), "strikes subscribing (0 of 1 request sent)");
    }

    #[test]
    fn h2_a_red_light_alerts_unless_its_cause_already_did_or_you_disconnected() {
        let stale = lit(
            LightLevel::Error,
            "prices_stale",
            "Market Data: prices stale, NIFTY 50 not updated since 10:41:07 IST",
        );
        let connected = Connection::Connected { since: Timestamp::UNIX_EPOCH };
        let list = Scene::in_use();
        let (title, text) = red_alert(&stale, &connected, &list, None).unwrap();
        assert_eq!(title, "Market Data prices are stale");
        assert!(text.starts_with("NIFTY 50 not updated since 10:41:07 IST. Nothing new opens"), "{text}");
        let down =
            lit(LightLevel::Error, "down_too_long", "Market Data: disconnected in market hours, so nothing new opens");
        let disconnected = Connection::Disconnected { at: Timestamp::UNIX_EPOCH };
        assert_eq!(red_alert(&down, &disconnected, &list, None), None, "you disconnected yourself");
        let refused = lit(LightLevel::Error, "login_refused", "Market Data: login refused");
        assert_eq!(red_alert(&refused, &connected, &list, None), None, "the login refusal alerted already");
        let clock = lit(LightLevel::Error, "clock_behind", "");
        let (title, text) = red_alert(&clock, &connected, &list, Some(7)).unwrap();
        assert_eq!(title, "Check the PC clock");
        assert!(text.contains("7 s ahead"), "{text}");
    }
}
