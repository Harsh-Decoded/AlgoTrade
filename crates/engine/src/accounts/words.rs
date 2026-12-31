//! The words client accounts show: the Broker light's text (rule D1), the alerts (rule D2), the session log details
//! (rule C6), why a read at the broker failed (rules C2 and C3) and the account history's details, with times in IST
//! (addendum F.6) and amounts in rupees with Indian digit grouping (addendum F.5). One place, so the screens, the logs
//! and the alerts say the same thing.

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;

use domain::accounts::{BrokerLevel, LightAccount, Reminder, Standing, broker_level};
use domain::market_time::{MARKET_OPEN, MarketMoment, market_time_zone};

use super::records::LoginMethod;
use super::status::{AccountState, AccountView, AppLoginState, AppReason, CancelReason, LoginView, Refusal};
use crate::brokers::xts::rest::XtsError;
use crate::market_data::words::{AlertLevel, indian, ist_time};
use crate::market_data::{Light, LightLevel};

/// The F&O segments v1 trades (decision 0001): an account without one of them cannot trade it (rule C7, PICK 12).
const TRADED_SEGMENTS: [&str; 2] = ["NSEFO", "BSEFO"];

/// "Mon 14 Dec".
pub fn short_day(date: Date) -> String {
    date.strftime("%a %-d %b").to_string()
}

/// The IST day of `at`.
pub fn ist_date(at: Timestamp) -> Date {
    at.to_zoned_datetime(market_time_zone()).date()
}

/// An exchange segment as the screens name it: NSEFO is "NSE F&O", NSECM "NSE cash".
pub fn segment_name(code: &str) -> String {
    match code {
        "NSEFO" => "NSE F&O".to_owned(),
        "BSEFO" => "BSE F&O".to_owned(),
        "NSECM" => "NSE cash".to_owned(),
        "BSECM" => "BSE cash".to_owned(),
        "NSECD" => "NSE currency".to_owned(),
        "BSECD" => "BSE currency".to_owned(),
        "MCXFO" => "MCX".to_owned(),
        other => other.to_owned(),
    }
}

/// Rule C7: the traded F&O segments missing from a login's segments, by name. An empty list means the broker named
/// none, so nothing is known and nothing is flagged.
pub fn cannot_trade(segments: &[String]) -> Vec<String> {
    if segments.is_empty() {
        return Vec::new();
    }
    TRADED_SEGMENTS
        .iter()
        .filter(|traded| !segments.iter().any(|segment| segment == *traded))
        .map(|traded| segment_name(traded))
        .collect()
}

/// "client DEMO412, investor key".
pub fn client_and_key(client_code: &str, key_kind: &str) -> String {
    format!("client {client_code}, {key_kind} key")
}

/// The session log line of a finished login: "client DEMO412, investor key; session for today".
pub fn login_finished(client_code: &str, key_kind: &str) -> String {
    format!("{}; session for today", client_and_key(client_code, key_kind))
}

pub fn cancelled_detail(reason: CancelReason) -> &'static str {
    match reason {
        CancelReason::WindowClosed => "the login window was closed before the broker returned",
        CancelReason::YouCancelled => "you cancelled the login",
        CancelReason::TimedOut => "the login was not finished within 10 minutes",
        CancelReason::WindowFailed => "the login window could not be opened",
    }
}

/// Why the broker no longer accepts a session (rule B6), as the account's state and the session log say it.
pub fn session_refused(code: &str, description: &str) -> String {
    format!("the broker refused the session token: “{description}” (code {code})")
}

/// Why a read at the broker failed, for "Could not refresh at 11:24:40 IST: the broker did not answer within 10 s."
pub fn read_failure(error: &XtsError) -> String {
    match error {
        XtsError::Timeout { secs } => format!("the broker did not answer within {secs} s"),
        XtsError::TooManyRequests => "the broker answered “too many requests”".to_owned(),
        XtsError::Unreachable(cause) => format!("cannot reach the broker: {cause}"),
        XtsError::Refused { code, description, .. } | XtsError::SessionEnded { code, description }
            if code.is_empty() =>
        {
            format!("the broker refused the read: “{description}”")
        }
        XtsError::Refused { code, description, .. } | XtsError::SessionEnded { code, description } => {
            format!("the broker refused the read: “{description}” (code {code})")
        }
        XtsError::BadAnswer(cause) => format!("the broker’s answer could not be read: {cause}"),
    }
}

/// The session log line of a failed read: "no answer within 10 s; next try 11:24:55".
pub fn read_failed_detail(error: &XtsError, next_try_at: Timestamp) -> String {
    format!("{error}; next try {}", ist_time(next_try_at))
}

/// The session log line at the day's last session check: "last read of the day: ₹6,12,430.25 available".
pub fn day_end_margin(available: Decimal) -> String {
    format!("last read of the day: {} available", rupees(available))
}

/// An amount in rupees with Indian digit grouping and two decimals, cut (not rounded) as the screens show prices:
/// ₹5,74,999.50, −₹1,250.00.
pub fn rupees(amount: Decimal) -> String {
    let cut = amount.round_dp_with_strategy(2, RoundingStrategy::ToZero);
    let text = format!("{:.2}", cut.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, "00"));
    let grouped = whole.parse::<usize>().map_or_else(|_| whole.to_owned(), indian);
    let sign = if cut.is_sign_negative() && !cut.is_zero() { "−" } else { "" };
    format!("{sign}₹{grouped}.{fraction}")
}

/// "Mon 14 Dec’s session is no longer valid".
pub fn expired_detail(logged_in_at: Timestamp) -> String {
    format!("{}’s session is no longer valid", short_day(ist_date(logged_in_at)))
}

/// What a reminder says (rule B5), for the alert's title and the session log.
pub fn reminder_title(name: &str, reminder: Reminder) -> String {
    match reminder {
        Reminder::BeforeOpen => format!("Log in to {name} before 09:15"),
        Reminder::MarketOpen => format!("{name} is not logged in and the market is open"),
    }
}

/// The reminder's session log line: "log in to CLIENT-04 before 09:15".
pub fn reminder_log(name: &str, reminder: Reminder) -> String {
    match reminder {
        Reminder::BeforeOpen => format!("log in to {name} before 09:15"),
        Reminder::MarketOpen => format!("{name} is not logged in and the market is open"),
    }
}

/// The account a reminder is for (rule B5).
#[derive(Debug, Clone, Copy)]
pub struct ReminderFor<'a> {
    pub name: &'a str,
    /// How it logs in (brief ALG-13 W1): the market-open alert says what the login needs.
    pub login_method: LoginMethod,
    pub last_login_day: Option<Date>,
    /// No key and secret in the key store: it cannot log in until they are typed again.
    pub keys_missing: bool,
    /// The app keeps trying to log it in (brief ALG-25 J9): why its tries fail, and the app's name.
    pub app_tries: Option<(&'a str, &'a str)>,
}

/// The reminder's alert: its level, title and text (rule D2).
pub fn reminder_alert(account: &ReminderFor<'_>, reminder: Reminder, today: Date) -> (AlertLevel, String, String) {
    let ReminderFor { name, login_method, last_login_day, keys_missing, app_tries } = *account;
    let title = reminder_title(name, reminder);
    if let Some((cause, product)) = app_tries {
        let level = if reminder == Reminder::MarketOpen { AlertLevel::Error } else { AlertLevel::Warning };
        return (level, title, format!("{cause}. {product} keeps trying."));
    }
    if keys_missing {
        let text = format!(
            "{name}’s key and secret are not in this computer’s key store. Type them again with Edit on Client \
             accounts, then log in."
        );
        let level = if reminder == Reminder::MarketOpen { AlertLevel::Error } else { AlertLevel::Warning };
        return (level, title, text);
    }
    match reminder {
        Reminder::BeforeOpen => {
            let ended = match last_login_day {
                Some(day) if today.yesterday().is_ok_and(|yesterday| yesterday == day) => {
                    "The broker ended yesterday’s session.".to_owned()
                }
                Some(day) => format!("The broker ended {}’s session.", short_day(day)),
                None => "The broker ends every API session before the next trading day.".to_owned(),
            };
            // part 6b: the Interactive API screen logs in too (approved preview's words)
            (AlertLevel::Warning, title, format!("{ended} Log in from Client accounts or Interactive API."))
        }
        Reminder::MarketOpen => {
            let how = match login_method {
                LoginMethod::KeyAndSecret => "with its key and secret",
                LoginMethod::BrokerPage => "on the broker’s page with your password and TOTP",
            };
            (AlertLevel::Error, title, format!("Nothing can trade on {name} until you log in {how}."))
        }
    }
}

/// How an account logs in, as the history says it (brief ALG-13 W11): "key and secret", "the broker’s page".
fn login_method_words(value: &Value) -> String {
    match value.as_str().and_then(LoginMethod::parse) {
        Some(LoginMethod::KeyAndSecret) => "key and secret".to_owned(),
        Some(LoginMethod::BrokerPage) => "the broker’s page".to_owned(),
        None => "not known".to_owned(),
    }
}

/// The session log's "Login started" detail (brief ALG-13 W11): the way, never a key or secret.
pub fn login_started(name: &str, login_method: LoginMethod, page_host: Option<&str>) -> String {
    match (login_method, page_host) {
        (LoginMethod::BrokerPage, Some(page_host)) => format!("for {name}; the broker’s page at {page_host}"),
        _ => format!("for {name}; with the key and secret"),
    }
}

/// Brief ALG-25 J5: why a try of the app failed when no answer came, as a sentence without its full stop.
pub const NO_ANSWER: &str = "The broker does not answer";

/// "by AlgoTrade, the 08:25 login": who made a login and why, in the session log and the history (brief ALG-25 J10).
pub fn by_app(product: &str, reason: AppReason) -> String {
    let why = match reason {
        AppReason::Morning => "the 08:25 login",
        AppReason::AppOpened => "the app was opened",
        AppReason::SessionEnded => "the broker ended the session",
        AppReason::SwitchedOn => "“Log in by itself” was turned on",
        AppReason::AfterYours => "after the login you started",
    };
    format!("by {product}, {why}")
}

/// "Mon 4 Jan at 08:25 IST": when the app logs in next (brief ALG-25 J2).
fn app_login_day(next_at: Timestamp) -> String {
    format!("{} at 08:25 IST", short_day(ist_date(next_at)))
}

/// The one alert when the app is logged in again after the broker ended the session (brief ALG-25 J9).
pub fn back_in_alert(name: &str, ended_at: Timestamp, at: Timestamp, product: &str) -> (AlertLevel, String, String) {
    (
        AlertLevel::Warning,
        format!("The broker ended {name}’s session at {} IST", ist_time(ended_at)),
        format!("{product} logged in again at {}.", ist_time(at)),
    )
}

/// The alert when the broker ended the session and the app's first try failed for a reason that may pass (J9).
pub fn not_back_alert(
    name: &str,
    ended_at: Timestamp,
    cause: &str,
    market_open: bool,
    product: &str,
) -> (AlertLevel, String, String) {
    let level = if market_open { AlertLevel::Error } else { AlertLevel::Warning };
    let what = if cause == NO_ANSWER { " a new login" } else { "" };
    (
        level,
        format!("The broker ended {name}’s session at {} IST", ist_time(ended_at)),
        format!("{cause}{what}. Nothing can trade on {name}. {product} keeps trying."),
    )
}

/// The alert when the app's login was refused (brief ALG-25 J6 and J9), with the broker's words.
pub fn login_refused_alert(
    name: &str,
    refusal: &Refusal,
    next_at: Timestamp,
    product: &str,
) -> (AlertLevel, String, String) {
    let Refusal { by_broker, reason, advice, .. } = refusal;
    let (title, why) = if *by_broker {
        (format!("The broker refused {name}’s login"), format!("“{reason}”"))
    } else {
        (format!("{name}’s login cannot be used"), reason_sentence(reason))
    };
    let next = app_login_day(next_at);
    (
        AlertLevel::Error,
        title,
        format!("{why}. {advice}. {product} tries again only when you open it again, or on {next}."),
    )
}

/// The app's own reason at the start of a sentence: "The key logs in as client DEMO7, not DEMO412".
fn reason_sentence(reason: &str) -> String {
    crate::market_data::words::sentence(reason)
}

/// The alert when the broker ended the session 3 times in 10 minutes and the app stops (brief ALG-25 J4 and J9).
pub fn login_stopped_alert(name: &str, product: &str) -> (AlertLevel, String, String) {
    (
        AlertLevel::Error,
        format!("The broker ended {name}’s session 3 times in 10 minutes"),
        format!("Probably another program or PC uses its key. {product} has stopped logging in."),
    )
}

/// The alert when the broker ends a session (rules B6 and D2).
pub fn ended_alert(name: &str, at: Timestamp, market_open: bool) -> (AlertLevel, String, String) {
    let level = if market_open { AlertLevel::Error } else { AlertLevel::Warning };
    (
        level,
        format!("The broker ended {name}’s session"),
        format!("{} IST. Log in again to trade on {name}.", ist_time(at)),
    )
}

/// The alert when an account lacks a traded segment (rules C7 and D2).
pub fn cannot_trade_alert(name: &str, missing: &[String]) -> (AlertLevel, String, String) {
    let segments = missing.join(" and ");
    let verb = if missing.len() > 1 { "are" } else { "is" };
    (
        AlertLevel::Warning,
        format!("{name} cannot trade {segments}"),
        format!(
            "{segments} {verb} not among the segments the broker gave {name}’s login, so strategy runs cannot trade it \
             for {name}. Ask your broker to enable it."
        ),
    )
}

/// What the Broker light is made from.
#[derive(Debug, Clone, Copy)]
pub struct LightInput<'a> {
    pub accounts: &'a [AccountView],
    pub login: Option<&'a LoginView>,
    pub moment: MarketMoment,
    /// Why the accounts could not be read at start-up, if they could not.
    pub load_problem: Option<&'a str>,
}

fn lit(level: LightLevel, code: &'static str, text: impl Into<String>) -> Light {
    Light { level, text: text.into(), code }
}

/// The Broker light (rule D1, PICK 13): off with no linked account; green when every linked account has a session good
/// for today (or any valid session on a day without trading); amber while a login is waiting or an account needs a
/// login and the market is not open; red when an account has no valid session while the market is open. The text names
/// each linked account and its state.
pub fn light(input: &LightInput<'_>) -> Light {
    if let Some(problem) = input.load_problem {
        return lit(
            LightLevel::Error,
            "unreadable",
            format!("Broker: the client accounts could not be read ({problem})"),
        );
    }
    let linked: Vec<&AccountView> = input.accounts.iter().filter(|account| account.unlinked_at.is_none()).collect();
    if linked.is_empty() {
        let text = if input.accounts.is_empty() {
            "Broker: no client account yet"
        } else {
            "Broker: no linked client account"
        };
        return lit(LightLevel::Off, "no_account", text);
    }
    let waiting_for =
        |account: &AccountView| input.login.is_some_and(|login| login.account_id == Some(account.account_id));
    let lights: Vec<LightAccount> = linked
        .iter()
        .map(|account| LightAccount { standing: standing(account, &input.moment), login_waiting: waiting_for(account) })
        .collect();
    let level = broker_level(&lights, &input.moment);
    let single = linked.len() == 1;
    let phrases: Vec<String> =
        linked.iter().map(|account| phrase(account, waiting_for(account), single, &input.moment)).collect();
    let text = format!("Broker: {}", phrases.join("; "));
    let lacking = lights.iter().any(|light| light.standing == Standing::NeedsLogin);
    let (level, code) = match level {
        BrokerLevel::Off => (LightLevel::Off, "not_needed"),
        BrokerLevel::Ok => (LightLevel::Ok, "logged_in"),
        BrokerLevel::Warn if lacking => (LightLevel::Warn, "login_needed"),
        BrokerLevel::Warn => (LightLevel::Warn, "login_waiting"),
        BrokerLevel::Error => (LightLevel::Error, "no_session_market_open"),
    };
    lit(level, code, text)
}

/// How an account stands for the light (rule B5): logged in, or on a trading day without a session, or neither.
fn standing(account: &AccountView, moment: &MarketMoment) -> Standing {
    match account.state {
        AccountState::LoggedIn => Standing::GoodForToday,
        _ if moment.is_trading_day => Standing::NeedsLogin,
        _ => Standing::NotNeeded,
    }
}

/// What the light says about the app's own logins to an account without a session (brief ALG-25); `None` when it says
/// the same as for a login that is yours.
fn app_phrase(account: &AccountView, single: bool, moment: &MarketMoment) -> Option<String> {
    let name = &account.name;
    let app_login = account.app_login.as_ref()?;
    let no_session = |note: String| {
        let missing = if moment.is_market_open() {
            format!("{name} is not logged in and the market is open")
        } else {
            format!("{name} needs today’s login")
        };
        if single { format!("{missing}; {note}") } else { format!("{missing} ({note})") }
    };
    match (&account.state, &app_login.state) {
        (AccountState::NoLoginNeeded { .. }, _) => {
            Some(format!("{name}: no trading today; the next login is on {}", app_login_day(app_login.next_at)))
        }
        (AccountState::LogInNeeded | AccountState::Ended { .. }, AppLoginState::Trying { next_try_at, .. }) => {
            Some(no_session(next_try_at.map_or("logging in".to_owned(), |at| format!("next try {}", ist_time(at)))))
        }
        (AccountState::LogInNeeded | AccountState::Ended { .. }, AppLoginState::Refused { at, .. }) => {
            Some(format!("{name}’s login was refused at {} IST", ist_time(*at)))
        }
        (AccountState::LogInNeeded, AppLoginState::LoggedOut { .. }) => Some(no_session("you logged out".to_owned())),
        (AccountState::LogInNeeded, AppLoginState::Scheduled) if ist_date(app_login.next_at) == moment.date => {
            Some(format!("{name} logs in at 08:25 IST"))
        }
        (AccountState::LogInNeeded, AppLoginState::Scheduled) => {
            Some(format!("{name} logs in on {}", app_login_day(app_login.next_at)))
        }
        _ => None,
    }
}

fn phrase(account: &AccountView, waiting: bool, single: bool, moment: &MarketMoment) -> String {
    let state = app_phrase(account, single, moment).unwrap_or_else(|| state_phrase(account, single, moment));
    if !waiting {
        return state;
    }
    match account.state {
        AccountState::LoggedIn => format!("{state}; a new login is waiting"),
        _ => format!("{state}; its login is waiting"),
    }
}

fn state_phrase(account: &AccountView, single: bool, moment: &MarketMoment) -> String {
    let name = &account.name;
    match &account.state {
        AccountState::LoggedIn => match account.logged_in_at {
            Some(at) if ist_date(at) == moment.date && single => {
                format!("{name} logged in today at {} IST", ist_time(at))
            }
            Some(at) if ist_date(at) == moment.date => format!("{name} logged in at {} IST", ist_time(at)),
            Some(at) => format!("{name} logged in on {} at {} IST", short_day(ist_date(at)), ist_time(at)),
            None => format!("{name} logged in"),
        },
        AccountState::Ended { at, .. } => format!("the broker ended {name}’s session at {} IST", ist_time(*at)),
        AccountState::KeysUnavailable { .. } => format!("{name} has no key and secret in the key store"),
        AccountState::NoLoginNeeded { next_trading_day } => {
            format!("{name}: no trading today; the next login is due {} before 09:15 IST", short_day(*next_trading_day))
        }
        AccountState::LogInNeeded | AccountState::Unlinked => {
            if moment.is_market_open() {
                format!("{name} is not logged in and the market is open")
            } else if moment.time < MARKET_OPEN && single {
                format!("{name} needs today’s login; the market opens at 09:15 IST")
            } else if moment.time < MARKET_OPEN {
                format!("{name} needs today’s login (the market opens at 09:15 IST)")
            } else {
                format!("{name} needs today’s login")
            }
        }
    }
}

/// The account history's detail for one audit entry: what it was, in a few words. Never a key, secret or session
/// value (the entries hold none). `product` is the app's name, for a login the app made by itself.
pub fn history_detail(event: &str, details: &Value, product: &str) -> String {
    let text = |name: &str| details.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    match event {
        "client_account.added" => {
            let provider = crate::brokers::Provider::parse(&text("provider"))
                .map_or_else(|| text("provider"), |p| p.label().to_owned());
            // an entry written before brief ALG-12 holds no version, and one before ALG-13 no way to log in
            let version = details.get("api_version").map(|version| format!(", API version {}", version_name(version)));
            let method =
                details.get("login_method").map(|method| format!("; log in with {}", login_method_words(method)));
            format!("{provider}, {}{}{}", text("server"), version.unwrap_or_default(), method.unwrap_or_default())
        }
        "client_account.keys_saved" => "in this computer’s key store".to_owned(),
        "client_account.keys_removed" => "from this computer’s key store".to_owned(),
        "client_account.unlinked" => "key, secret and session removed; the account and its records stay".to_owned(),
        "client_account.changed" => changes(details),
        "client_account.algo_changed" => {
            format!("{} (before: {})", algo_words(details.get("after")), algo_words(details.get("before")))
        }
        "broker.logged_in" if text("purpose") == "log_in" => {
            let by = AppReason::parse(&text("by_app")).map(|reason| format!("; {}", by_app(product, reason)));
            format!("client {}; session for today{}", text("client_code"), by.unwrap_or_default())
        }
        "broker.logged_in" => client_and_key(&text("client_code"), &text("key_kind")),
        "broker.logged_out" => match text("reason").as_str() {
            "operator" => "you logged out".to_owned(),
            "unlink" => "the account was unlinked".to_owned(),
            other => other.replace('_', " "),
        },
        _ => String::new(),
    }
}

/// An account's algo ID for its live orders (brief ALG-9 D1): "algo ID 21001, category 211", "no algo ID needed",
/// "not set".
fn algo_words(value: Option<&Value>) -> String {
    let text = |name: &str| value.and_then(|value| value.get(name)).and_then(Value::as_str).map(str::to_owned);
    match text("choice").as_deref() {
        Some("set") => {
            let id = text("id").unwrap_or_default();
            text("category")
                .map_or_else(|| format!("algo ID {id}"), |category| format!("algo ID {id}, category {category}"))
        }
        Some("not_needed") => "no algo ID needed".to_owned(),
        _ => "not set".to_owned(),
    }
}

/// An API version as the history shows it (brief ALG-12 V9): the name, or "none" when none is sent.
fn version_name(value: &Value) -> String {
    value.as_str().map_or_else(|| "none".to_owned(), str::to_owned)
}

/// The API version a login's host lookup sent, for the session log and the app log (brief ALG-12 V7): "API version
/// interactive_1.0.1", or "no API version".
pub fn api_version_words(version: Option<&crate::brokers::ApiVersion>) -> String {
    version.map_or_else(|| "no API version".to_owned(), |version| format!("API version {version}"))
}

/// "name CLIENT-04 → CLIENT-05; API version interactive_1.0.1 → interactive_1.0.3; log in with the broker’s page → key
/// and secret; return URL changed".
fn changes(details: &Value) -> String {
    let (Some(before), Some(after)) = (details.get("before"), details.get("after")) else {
        return String::new();
    };
    let field = |value: &Value, name: &str| value.get(name).cloned().unwrap_or(Value::Null);
    let shown = |value: Value| match value {
        Value::String(text) => text,
        other => other.to_string(),
    };
    let mut parts = Vec::new();
    for (name, label) in [("name", "name"), ("server", "server"), ("client_code", "client"), ("key_kind", "key")] {
        let (old, new) = (field(before, name), field(after, name));
        if old != new {
            parts.push(format!("{label} {} → {}", shown(old), shown(new)));
        }
    }
    let (old, new) = (field(before, "api_version"), field(after, "api_version"));
    if old != new {
        parts.push(format!("API version {} → {}", version_name(&old), version_name(&new)));
    }
    // brief ALG-13 W7: an entry written before ALG-13 holds no way to log in
    if let (Some(old), Some(new)) = (before.get("login_method"), after.get("login_method"))
        && old != new
    {
        parts.push(format!("log in with {} → {}", login_method_words(old), login_method_words(new)));
    }
    // brief ALG-25 J11: an entry written before it holds no switch
    if let (Some(old), Some(new)) = (before.get("log_in_by_itself"), after.get("log_in_by_itself"))
        && old != new
    {
        let on_off = |value: &Value| if value == &Value::Bool(true) { "on" } else { "off" };
        parts.push(format!("log in by itself: {} to {}", on_off(old), on_off(new)));
    }
    if field(before, "return_url") != field(after, "return_url") {
        parts.push("return URL changed".to_owned());
    }
    if field(before, "linked") == Value::Bool(false) && field(after, "linked") == Value::Bool(true) {
        parts.push("linked again".to_owned());
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::accounts::AppLoginView;
    use crate::brokers::Provider;
    use crate::brokers::xts::interactive::KeyKind;
    use crate::market_data::KeyStoreView;

    fn moment(day: Date, hour: i8, minute: i8, is_trading_day: bool) -> MarketMoment {
        let at = domain::market_time::ist_timestamp(day, time(hour, minute, 0, 0));
        MarketMoment { at, date: day, time: time(hour, minute, 0, 0), is_trading_day }
    }

    fn account(name: &str, state: AccountState, logged_in_at: Option<Timestamp>) -> AccountView {
        AccountView {
            account_id: Uuid::new_v4(),
            name: name.to_owned(),
            provider: Provider::Xts,
            server: "https://xts.example.com".to_owned(),
            api_version: Some("interactive_1.0.1".to_owned()),
            login_method: LoginMethod::KeyAndSecret,
            log_in_by_itself: false,
            return_url: "https://broker-login.invalid/return".to_owned(),
            client_code: "DEMO412".to_owned(),
            key_kind: KeyKind::Investor,
            state,
            logged_in_at,
            logged_in_by_app: false,
            app_login: None,
            last_login_day: None,
            segments: Vec::new(),
            cannot_trade: Vec::new(),
            check_failed: None,
            algo: crate::accounts::AlgoChoice::NotSet,
            created_at: Timestamp::UNIX_EPOCH,
            unlinked_at: None,
        }
    }

    fn at(day: Date, hour: i8, minute: i8, second: i8) -> Timestamp {
        domain::market_time::ist_timestamp(day, time(hour, minute, second, 0))
    }

    fn light_of(accounts: &[AccountView], moment: MarketMoment) -> Light {
        light(&LightInput { accounts, login: None, moment, load_problem: None })
    }

    #[test]
    fn d1_the_light_is_off_without_an_account() {
        let light = light_of(&[], moment(date(2026, 12, 15), 11, 0, true));
        assert_eq!((light.level, light.text.as_str()), (LightLevel::Off, "Broker: no client account yet"));
    }

    #[test]
    fn d1_the_light_says_the_previews_words_for_one_and_two_accounts() {
        let tue = date(2026, 12, 15);
        let logged = account("CLIENT-04", AccountState::LoggedIn, Some(at(tue, 8, 52, 14)));
        let one = light_of(std::slice::from_ref(&logged), moment(tue, 11, 24, true));
        assert_eq!(
            (one.level, one.text.as_str()),
            (LightLevel::Ok, "Broker: CLIENT-04 logged in today at 08:52:14 IST")
        );

        let needs = account("CLIENT-04", AccountState::LogInNeeded, None);
        let before_open = light_of(std::slice::from_ref(&needs), moment(tue, 8, 45, true));
        assert_eq!(
            (before_open.level, before_open.text.as_str()),
            (LightLevel::Warn, "Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST")
        );
        let open = light_of(std::slice::from_ref(&needs), moment(tue, 9, 15, true));
        assert_eq!(
            (open.level, open.text.as_str()),
            (LightLevel::Error, "Broker: CLIENT-04 is not logged in and the market is open")
        );

        let seven = account("CLIENT-07", AccountState::LogInNeeded, None);
        let two = light_of(&[logged, seven], moment(tue, 9, 2, true));
        assert_eq!(
            (two.level, two.text.as_str()),
            (
                LightLevel::Warn,
                "Broker: CLIENT-04 logged in at 08:52:14 IST; CLIENT-07 needs today’s login (the market opens at 09:15 IST)"
            )
        );
    }

    /// An account the app logs in by itself, on Fri 1 Jan 2027, with its next 08:25 on Monday.
    fn by_itself(name: &str, state: AccountState, app: AppLoginState) -> AccountView {
        let next_at = at(date(2027, 1, 4), 8, 25, 0);
        AccountView {
            log_in_by_itself: true,
            app_login: Some(AppLoginView { next_at, state: app }),
            ..account(name, state, None)
        }
    }

    #[test]
    fn j2_to_j7_the_light_says_what_the_app_is_doing_about_the_login() {
        let fri = date(2027, 1, 1);
        let ended = || AccountState::Ended { at: at(fri, 11, 20, 58), reason: "x".to_owned() };
        let trying = |next_try_at: Option<Timestamp>| AppLoginState::Trying {
            under_way: next_try_at.is_none(),
            cause: Some(NO_ANSWER.to_owned()),
            next_try_at,
        };
        let refusal = Refusal { by_broker: true, reason: "x".to_owned(), advice: "y", in_edit: true };
        let refused = AppLoginState::Refused { at: at(fri, 8, 25, 2), refusal };
        let (before, open) = (moment(fri, 8, 26, true), moment(fri, 11, 21, true));
        let one = [
            (
                AccountState::LogInNeeded,
                trying(Some(at(fri, 8, 26, 15))),
                before,
                "CLIENT-01 needs today’s login; next try 08:26:15",
            ),
            (AccountState::LogInNeeded, trying(None), before, "CLIENT-01 needs today’s login; logging in"),
            (
                ended(),
                trying(Some(at(fri, 11, 21, 15))),
                open,
                "CLIENT-01 is not logged in and the market is open; next try 11:21:15",
            ),
            (AccountState::LogInNeeded, refused.clone(), before, "CLIENT-01’s login was refused at 08:25:02 IST"),
            (
                ended(),
                AppLoginState::Stopped { at: at(fri, 11, 20, 58) },
                open,
                "the broker ended CLIENT-01’s session at 11:20:58 IST",
            ),
            (
                AccountState::LogInNeeded,
                AppLoginState::LoggedOut { at: at(fri, 11, 5, 10) },
                open,
                "CLIENT-01 is not logged in and the market is open; you logged out",
            ),
            (
                AccountState::LogInNeeded,
                AppLoginState::Scheduled,
                moment(fri, 16, 0, true),
                "CLIENT-01 logs in on Mon 4 Jan at 08:25 IST",
            ),
        ];
        for (state, app, moment, text) in one {
            let light = light_of(&[by_itself("CLIENT-01", state, app)], moment);
            assert_eq!(light.text, format!("Broker: {text}"));
            let level = if moment.is_market_open() { LightLevel::Error } else { LightLevel::Warn };
            assert_eq!(light.level, level, "{text}");
        }
        // with two accounts, a note is in brackets, so the "; " between accounts stays clear
        let logged = account("CLIENT-02", AccountState::LoggedIn, Some(at(fri, 8, 25, 3)));
        let waits = by_itself("CLIENT-01", AccountState::LogInNeeded, trying(Some(at(fri, 8, 26, 15))));
        assert_eq!(
            light_of(&[waits, logged], before).text,
            "Broker: CLIENT-01 needs today’s login (next try 08:26:15); CLIENT-02 logged in at 08:25:03 IST"
        );
        let sat = date(2027, 1, 2);
        let no_trading = AccountState::NoLoginNeeded { next_trading_day: date(2027, 1, 4) };
        assert_eq!(
            light_of(&[by_itself("CLIENT-01", no_trading, AppLoginState::Scheduled)], moment(sat, 10, 0, false)).text,
            "Broker: CLIENT-01: no trading today; the next login is on Mon 4 Jan at 08:25 IST"
        );
    }

    #[test]
    fn j9_the_alerts_say_the_previews_words() {
        let fri = date(2027, 1, 1);
        let (ended_at, next_at) = (at(fri, 11, 20, 58), at(date(2027, 1, 4), 8, 25, 0));
        let ended = "The broker ended CLIENT-01’s session at 11:20:58 IST".to_owned();
        assert_eq!(
            back_in_alert("CLIENT-01", ended_at, at(fri, 11, 20, 59), "AlgoTrade"),
            (AlertLevel::Warning, ended.clone(), "AlgoTrade logged in again at 11:20:59.".to_owned())
        );
        let not_back = |cause: &str, open| not_back_alert("CLIENT-01", ended_at, cause, open, "AlgoTrade");
        let text = "The broker does not answer a new login. Nothing can trade on CLIENT-01. AlgoTrade keeps trying.";
        assert_eq!(not_back(NO_ANSWER, true), (AlertLevel::Error, ended.clone(), text.to_owned()));
        let text = "The broker’s server has an error. Nothing can trade on CLIENT-01. AlgoTrade keeps trying.";
        assert_eq!(not_back("The broker’s server has an error", false), (AlertLevel::Warning, ended, text.to_owned()));

        let next = "AlgoTrade tries again only when you open it again, or on Mon 4 Jan at 08:25 IST.";
        let refused = |by_broker, reason: &str| {
            let refusal =
                Refusal { by_broker, reason: reason.to_owned(), advice: "Check the key and secret", in_edit: true };
            let (level, title, text) = login_refused_alert("CLIENT-01", &refusal, next_at, "AlgoTrade");
            assert_eq!(level, AlertLevel::Error);
            format!("{title} | {text}")
        };
        assert_eq!(
            refused(true, "Invalid App Key or Secret Key"),
            format!(
                "The broker refused CLIENT-01’s login | “Invalid App Key or Secret Key”. Check the key and secret. {next}"
            )
        );
        assert_eq!(
            refused(false, "the key logs in as client DEMO7, not DEMO101"),
            format!(
                "CLIENT-01’s login cannot be used | The key logs in as client DEMO7, not DEMO101. Check the key and \
                 secret. {next}"
            )
        );
        let (level, title, text) = login_stopped_alert("CLIENT-01", "AlgoTrade");
        assert_eq!(
            (level, title.as_str()),
            (AlertLevel::Error, "The broker ended CLIENT-01’s session 3 times in 10 minutes")
        );
        assert_eq!(text, "Probably another program or PC uses its key. AlgoTrade has stopped logging in.");
    }

    #[test]
    fn j11_the_history_says_that_log_in_by_itself_was_turned_on_or_off() {
        let changed = |before: Value, after: Value| {
            history_detail("client_account.changed", &json!({ "before": before, "after": after }), "AlgoTrade")
        };
        assert_eq!(
            changed(json!({ "log_in_by_itself": false }), json!({ "log_in_by_itself": true })),
            "log in by itself: off to on"
        );
        assert_eq!(
            changed(json!({ "log_in_by_itself": true }), json!({ "log_in_by_itself": false })),
            "log in by itself: on to off"
        );
        assert_eq!(changed(json!({}), json!({ "log_in_by_itself": true })), "", "saved before ALG-25");
    }

    #[test]
    fn d1_an_ended_session_is_red_in_market_hours_and_named() {
        let tue = date(2026, 12, 15);
        let ended = account("CLIENT-04", AccountState::Ended { at: at(tue, 11, 2, 7), reason: "x".to_owned() }, None);
        let light = light_of(&[ended], moment(tue, 11, 3, true));
        assert_eq!(light.level, LightLevel::Error);
        assert_eq!(light.text, "Broker: the broker ended CLIENT-04’s session at 11:02:07 IST");
    }

    #[test]
    fn d1_on_a_day_without_trading_a_valid_session_is_green_and_none_is_off() {
        let sat = date(2026, 12, 19);
        let logged = account("CLIENT-04", AccountState::LoggedIn, Some(at(date(2026, 12, 18), 16, 0, 3)));
        let green = light_of(&[logged], moment(sat, 10, 0, false));
        assert_eq!(
            (green.level, green.text.as_str()),
            (LightLevel::Ok, "Broker: CLIENT-04 logged in on Fri 18 Dec at 16:00:03 IST")
        );
        let none = account("CLIENT-04", AccountState::NoLoginNeeded { next_trading_day: date(2026, 12, 21) }, None);
        let off = light_of(&[none], moment(sat, 10, 0, false));
        assert_eq!(off.level, LightLevel::Off);
        assert_eq!(off.text, "Broker: CLIENT-04: no trading today; the next login is due Mon 21 Dec before 09:15 IST");
    }

    #[test]
    fn d1_a_waiting_login_turns_the_light_amber_and_unlinked_accounts_are_left_out() {
        let tue = date(2026, 12, 15);
        let logged = account("CLIENT-04", AccountState::LoggedIn, Some(at(tue, 8, 52, 14)));
        let mut unlinked = account("CLIENT-09", AccountState::Unlinked, None);
        unlinked.unlinked_at = Some(Timestamp::UNIX_EPOCH);
        let login = LoginView {
            login_id: Uuid::nil(),
            account_id: Some(logged.account_id),
            account_name: "CLIENT-04".to_owned(),
            purpose: super::super::status::Purpose::LogIn,
            stage: super::super::status::LoginStage::Waiting,
            page_host: Some("xts.example.com/interactive".to_owned()),
            started_at: Timestamp::UNIX_EPOCH,
            deadline: Timestamp::UNIX_EPOCH,
        };
        let accounts = [logged, unlinked];
        let light = light(&LightInput {
            accounts: &accounts,
            login: Some(&login),
            moment: moment(tue, 11, 0, true),
            load_problem: None,
        });
        assert_eq!(light.level, LightLevel::Warn);
        assert_eq!(light.text, "Broker: CLIENT-04 logged in today at 08:52:14 IST; a new login is waiting");
        let only_unlinked = light_of(&accounts[1..], moment(tue, 11, 0, true));
        assert_eq!(
            (only_unlinked.level, only_unlinked.text.as_str()),
            (LightLevel::Off, "Broker: no linked client account")
        );
        let _ = KeyStoreView { kind: crate::platform::keystore::KeyStoreKind::Memory, problem: None };
    }

    #[test]
    fn c7_a_missing_fo_segment_is_named_and_an_empty_list_flags_nothing() {
        let segments = |codes: &[&str]| codes.iter().map(|code| (*code).to_owned()).collect::<Vec<_>>();
        assert_eq!(cannot_trade(&segments(&["NSECM", "NSEFO", "BSECM"])), vec!["BSE F&O".to_owned()]);
        assert!(cannot_trade(&segments(&["NSEFO", "BSEFO"])).is_empty());
        assert!(cannot_trade(&[]).is_empty());
        let (_, title, text) = cannot_trade_alert("CLIENT-04", &["BSE F&O".to_owned()]);
        assert_eq!(title, "CLIENT-04 cannot trade BSE F&O");
        assert!(text.starts_with("BSE F&O is not among the segments"));
    }

    fn reminder_for(last_login_day: Option<Date>, login_method: LoginMethod) -> ReminderFor<'static> {
        ReminderFor { name: "CLIENT-04", login_method, last_login_day, keys_missing: false, app_tries: None }
    }

    #[test]
    fn d2_the_reminders_and_the_ended_alert_say_the_briefs_words() {
        let tue = date(2026, 12, 15);
        let page = LoginMethod::BrokerPage;
        let (level, title, text) =
            reminder_alert(&reminder_for(Some(date(2026, 12, 14)), page), Reminder::BeforeOpen, tue);
        assert_eq!((level, title.as_str()), (AlertLevel::Warning, "Log in to CLIENT-04 before 09:15"));
        assert_eq!(text, "The broker ended yesterday’s session. Log in from Client accounts or Interactive API.");
        let (_, _, older) =
            reminder_alert(&reminder_for(Some(date(2026, 12, 11)), page), Reminder::BeforeOpen, date(2026, 12, 14));
        assert_eq!(older, "The broker ended Fri 11 Dec’s session. Log in from Client accounts or Interactive API.");
        let (level, title, text) = reminder_alert(&reminder_for(None, page), Reminder::MarketOpen, tue);
        assert_eq!((level, title.as_str()), (AlertLevel::Error, "CLIENT-04 is not logged in and the market is open"));
        assert_eq!(
            text,
            "Nothing can trade on CLIENT-04 until you log in on the broker’s page with your password and TOTP."
        );
        let (level, title, text) = ended_alert("CLIENT-04", at(tue, 11, 2, 7), true);
        assert_eq!(level, AlertLevel::Error);
        assert_eq!(title, "The broker ended CLIENT-04’s session");
        assert_eq!(text, "11:02:07 IST. Log in again to trade on CLIENT-04.");
        assert_eq!(expired_detail(at(date(2026, 12, 14), 16, 20, 3)), "Mon 14 Dec’s session is no longer valid");
    }

    #[test]
    fn the_history_says_what_each_entry_was_without_any_secret() {
        let added = json!({"name": "CLIENT-04", "provider": "xts", "server": "https://xts.examplebroker.in"});
        assert_eq!(history_detail("client_account.added", &added, "AlgoTrade"), "XTS, https://xts.examplebroker.in");
        let first = json!({"name": "CLIENT-04", "purpose": "add", "client_code": "DEMO412", "key_kind": "investor"});
        assert_eq!(history_detail("broker.logged_in", &first, "AlgoTrade"), "client DEMO412, investor key");
        let daily = json!({"name": "CLIENT-04", "purpose": "log_in", "client_code": "DEMO412", "key_kind": "investor"});
        assert_eq!(history_detail("broker.logged_in", &daily, "AlgoTrade"), "client DEMO412; session for today");
        assert_eq!(
            history_detail("client_account.keys_saved", &json!({}), "AlgoTrade"),
            "in this computer’s key store"
        );
        let changed = json!({
            "name": "CLIENT-05",
            "before": {"name": "CLIENT-04", "return_url": "https://a.invalid/r", "linked": true},
            "after": {"name": "CLIENT-05", "return_url": "https://b.invalid/r", "linked": true},
        });
        assert_eq!(
            history_detail("client_account.changed", &changed, "AlgoTrade"),
            "name CLIENT-04 → CLIENT-05; return URL changed"
        );
        assert_eq!(history_detail("broker.logged_out", &json!({"reason": "operator"}), "AlgoTrade"), "you logged out");
        let algo = json!({
            "name": "CLIENT-04",
            "before": {"choice": "not_set"},
            "after": {"choice": "set", "id": "21001", "category": "211"},
        });
        assert_eq!(
            history_detail("client_account.algo_changed", &algo, "AlgoTrade"),
            "algo ID 21001, category 211 (before: not set)"
        );
        let none =
            json!({"before": {"choice": "set", "id": "21001", "category": null}, "after": {"choice": "not_needed"}});
        assert_eq!(
            history_detail("client_account.algo_changed", &none, "AlgoTrade"),
            "no algo ID needed (before: algo ID 21001)"
        );
    }

    #[test]
    fn w11_the_market_open_reminder_says_what_the_accounts_login_needs() {
        let (_, _, text) =
            reminder_alert(&reminder_for(None, LoginMethod::KeyAndSecret), Reminder::MarketOpen, date(2026, 12, 18));
        assert_eq!(text, "Nothing can trade on CLIENT-04 until you log in with its key and secret.");
        let mut missing = reminder_for(None, LoginMethod::KeyAndSecret);
        missing.keys_missing = true;
        let (level, _, text) = reminder_alert(&missing, Reminder::MarketOpen, date(2026, 12, 18));
        assert_eq!(level, AlertLevel::Error);
        assert!(text.starts_with("CLIENT-04’s key and secret are not in this computer’s key store."), "{text}");
    }

    #[test]
    fn w11_the_session_log_and_the_history_name_the_way_to_log_in() {
        assert_eq!(
            login_started("CLIENT-01", LoginMethod::KeyAndSecret, None),
            "for CLIENT-01; with the key and secret"
        );
        assert_eq!(
            login_started("CLIENT-01", LoginMethod::BrokerPage, Some("xts.examplebroker.in/interactive")),
            "for CLIENT-01; the broker’s page at xts.examplebroker.in/interactive"
        );
        let added = json!({
            "provider": "xts",
            "server": "https://xts.examplebroker.in",
            "api_version": "interactive_1.0.1",
            "login_method": "key_and_secret",
        });
        assert_eq!(
            history_detail("client_account.added", &added, "AlgoTrade"),
            "XTS, https://xts.examplebroker.in, API version interactive_1.0.1; log in with key and secret"
        );
        let switched = json!({
            "name": "CLIENT-01",
            "before": {"name": "CLIENT-01", "login_method": "broker_page", "linked": true},
            "after": {"name": "CLIENT-01", "login_method": "key_and_secret", "linked": true},
        });
        assert_eq!(
            history_detail("client_account.changed", &switched, "AlgoTrade"),
            "log in with the broker’s page → key and secret",
            "the preview's words (W7)"
        );
        let older = json!({
            "before": {"name": "CLIENT-01", "linked": true},
            "after": {"name": "CLIENT-01", "login_method": "broker_page", "linked": true},
        });
        assert_eq!(
            history_detail("client_account.changed", &older, "AlgoTrade"),
            "",
            "an entry from before ALG-13 names no way"
        );
    }

    #[test]
    fn v9_the_history_names_the_api_version_and_its_changes() {
        let added = json!({
            "name": "CLIENT-01",
            "provider": "xts",
            "server": "https://xts.examplebroker.in",
            "api_version": "interactive_1.0.1",
        });
        assert_eq!(
            history_detail("client_account.added", &added, "AlgoTrade"),
            "XTS, https://xts.examplebroker.in, API version interactive_1.0.1"
        );
        let none = json!({"provider": "xts", "server": "https://xts.examplebroker.in", "api_version": null});
        assert_eq!(
            history_detail("client_account.added", &none, "AlgoTrade"),
            "XTS, https://xts.examplebroker.in, API version none"
        );
        let upgrade = json!({
            "name": "CLIENT-01",
            "before": {"name": "CLIENT-01", "api_version": "interactive_1.0.1", "linked": true},
            "after": {"name": "CLIENT-01", "api_version": "interactive_1.0.3", "linked": true},
        });
        assert_eq!(
            history_detail("client_account.changed", &upgrade, "AlgoTrade"),
            "API version interactive_1.0.1 → interactive_1.0.3"
        );
        let emptied = json!({
            "before": {"api_version": "interactive_1.0.3"},
            "after": {"api_version": null},
        });
        assert_eq!(
            history_detail("client_account.changed", &emptied, "AlgoTrade"),
            "API version interactive_1.0.3 → none"
        );
        assert_eq!(api_version_words(None), "no API version");
        let version = crate::brokers::ApiVersion::parse("interactive_1.0.2").unwrap();
        assert_eq!(api_version_words(version.as_ref()), "API version interactive_1.0.2");
    }
    #[test]
    fn f5_amounts_show_in_rupees_with_indian_grouping_cut_to_two_decimals() {
        use rust_decimal_macros::dec;
        assert_eq!(rupees(dec!(574999.50)), "₹5,74,999.50");
        assert_eq!(rupees(dec!(612430.258)), "₹6,12,430.25", "cut, not rounded");
        assert_eq!(rupees(dec!(-1250)), "−₹1,250.00");
        assert_eq!(rupees(dec!(99999999949541.72)), "₹9,99,99,99,99,49,541.72");
        assert_eq!(rupees(dec!(-0.001)), "₹0.00");
        assert_eq!(day_end_margin(dec!(612430.25)), "last read of the day: ₹6,12,430.25 available");
    }

    #[test]
    fn c2_a_failed_read_says_why_in_words() {
        let at = domain::market_time::ist_timestamp(date(2026, 12, 15), time(11, 24, 55, 0));
        let timeout = XtsError::Timeout { secs: 10 };
        assert_eq!(read_failure(&timeout), "the broker did not answer within 10 s");
        assert_eq!(read_failed_detail(&timeout, at), "no answer within 10 s; next try 11:24:55");
        let refused =
            XtsError::Refused { status: 400, code: "e-orders-0005".into(), description: "Bad request".into() };
        assert_eq!(read_failure(&refused), "the broker refused the read: “Bad request” (code e-orders-0005)");
        assert_eq!(read_failure(&XtsError::TooManyRequests), "the broker answered “too many requests”");
        assert_eq!(
            session_refused("e-session-0007", "Invalid Token"),
            "the broker refused the session token: “Invalid Token” (code e-session-0007)"
        );
    }
}
