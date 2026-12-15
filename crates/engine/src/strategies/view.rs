//! The Strategies screen's view (brief ALG-7 rules A4-A13, C4, C10, D2-D4, E3, E4): each strategy with its settings,
//! the state of its secret code (never the code), its alert rows with their last accepted message, today's counts and
//! on-time light, the instruments its messages named without a row, its script copies, the script version its messages
//! name, and its history from the audit log. Built from the database and the strategy book in force.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use jiff::civil::Date;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use domain::instruments::Exchange;
use domain::market_time::{MARKET_CLOSE, MarketMoment, ist_timestamp};
use domain::strategy::{CandleLength, Preset, RowLight, candle_end, row_light, version_needs_copy};

use super::activity::{HistoryEntry, LastMessage, ListInstrument, MessageVersion, NotFollowed, NotMapped, RowCounts};
use super::records::{AlertRow, ScriptRow, StrategyRow};
use crate::signals::strategies::{SecretCode, StrategyBook};

/// The whole screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StrategiesView {
    /// When the view was read.
    pub as_of: Timestamp,
    /// The DEMO strategy first, then active strategies oldest first, then retired ones most recently retired first.
    pub strategies: Vec<StrategyView>,
    /// What Add strategy offers (rule A5).
    pub presets: Vec<PresetView>,
    /// Where secret codes are kept: `system` or `memory` (development).
    pub key_store: &'static str,
    /// Where the local receiver listens, such as "127.0.0.1:8442/hooks/tradingview".
    pub receiver: String,
    /// Whether the market is open now, and when it next opens (for the rows' "Market closed" light).
    pub market_open: bool,
    pub next_open: Timestamp,
}

/// One strategy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StrategyView {
    pub strategy_id: Uuid,
    pub name: String,
    /// `adc_tf`, `ema_band` or `other`: what Add strategy started from.
    pub preset: &'static str,
    pub candle_minutes: i64,
    /// Rule A7: the messages expected per day and the day's last candle, by its start ("15:29").
    pub messages_per_day: i64,
    pub last_candle: String,
    /// The last candle's length in minutes: shorter than a candle when the session ends first (EMA Band's 15:25
    /// candle lasts 5 minutes).
    pub last_candle_minutes: i64,
    /// `long`, `short`, `flat`, in that order.
    pub sides: Vec<&'static str>,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
    pub development: bool,
    pub added_at: Timestamp,
    pub retired_at: Option<Timestamp>,
    pub secret: SecretState,
    pub rows: Vec<AlertRowView>,
    /// Rule C4: instruments its messages named today without an alert row.
    pub not_mapped: Vec<NotMappedView>,
    /// Script copies, newest first; the first is "in use" (rule E3).
    pub copies: Vec<ScriptCopyView>,
    /// Rule E4: the script version its newest accepted message named.
    pub message_version: Option<MessageVersionView>,
    pub history: Vec<HistoryRow>,
}

/// Where a strategy's secret code stands; never the code itself (rule A10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SecretState {
    /// In the computer's key store.
    Kept,
    /// Not in the key store: messages are rejected until New code makes one.
    Missing,
    /// The key store could not be read: messages are rejected.
    Unreadable { problem: String },
    /// The DEMO strategy's, from the development settings (rule A13).
    Development,
}

/// One alert row (rule D3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertRowView {
    pub alert_row_id: Uuid,
    pub exchange: &'static str,
    pub instrument: String,
    pub name_in_messages: String,
    /// `index` or `stock`, from the latest instrument list; `None` when that list does not hold it.
    pub kind: Option<&'static str>,
    pub listed: Listing,
    /// Picked on the Instruments screen, so its option prices are read (rule D2).
    pub picked: bool,
    pub added_at: Timestamp,
    pub last: Option<LastMessageView>,
    pub accepted_today: i64,
    pub not_followed_today: i64,
    /// The newest few messages of today that were not followed, newest first.
    pub not_followed: Vec<NotFollowedView>,
    pub light: RowLightView,
}

/// Whether the instrument list holds an alert row's instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Listing {
    /// In today's list.
    Today,
    /// Today's list is not downloaded yet; the last list holds it.
    LastList,
    /// Not in the latest list (an instrument that left F&O).
    NotListed,
    /// No list was ever downloaded.
    NoList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastMessageView {
    pub side: String,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
    pub script_version: Option<String>,
    pub decision_id: i64,
    /// Sent from this PC (127.0.0.1), such as by "just send-alert".
    pub from_this_pc: bool,
    /// Rule E4: its script version is not the newest copy's.
    pub version_differs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotFollowedView {
    pub received_at: Timestamp,
    /// `ignored` or `rejected`.
    pub outcome: String,
    pub reason: String,
    pub candle_time: Option<Timestamp>,
    pub decision_id: Option<i64>,
}

/// Rule D4: an alert row's on-time light.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RowLightView {
    /// Grey: outside market hours.
    MarketClosed,
    /// Green.
    OnTime,
    /// Amber: no accepted message for longer than the strategy's alert time; `last_today` is the last one since
    /// today's open, if any.
    Quiet { last_today: Option<Timestamp> },
    /// Grey: the strategy is retired.
    Retired,
}

/// Rule H1 (brief ALG-7, PICK 26): an alert row quiet past its strategy's alert time in market hours, which turns the
/// TradingView light amber; `last_today` is its last accepted message since the open, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuietRow {
    pub strategy: String,
    pub instrument: String,
    pub last_today: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotMappedView {
    pub instrument: String,
    pub count: i64,
    pub last_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptCopyView {
    pub script_id: Uuid,
    pub added_at: Timestamp,
    pub version: String,
    pub file_name: Option<String>,
    pub bytes: i64,
    pub values: Vec<ValueView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValueView {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageVersionView {
    pub version: String,
    /// Since when its messages name this version.
    pub since: Timestamp,
    /// Rule E4: the newest copy has this version.
    pub matches_newest_copy: bool,
}

/// One line of a strategy's history, from the audit log; never the secret code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryRow {
    pub audit_id: i64,
    pub at: Timestamp,
    /// Such as `strategy.added` or `strategy_alert.removed`.
    pub event: String,
    /// What happened, in a few words, such as "Alert added".
    pub what: String,
    /// The detail, such as "NIFTY (NSE), name in messages NIFTY".
    pub detail: String,
}

/// A preset of Add strategy (rule A5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PresetView {
    pub preset: &'static str,
    /// "ADC TF", "EMA Band" or "Other".
    pub label: &'static str,
    pub name: &'static str,
    pub candle_minutes: Option<i64>,
    pub sides: Vec<&'static str>,
    pub alert_after_secs: Option<i64>,
    pub square_off_after_secs: Option<i64>,
    /// The plan's script values, the first script copy's values (rule A5).
    pub values: Vec<ValueView>,
}

/// What the view is built from.
#[derive(Debug)]
pub struct ViewInput<'a> {
    pub now: Timestamp,
    pub moment: MarketMoment,
    pub next_open: Timestamp,
    pub book: &'a StrategyBook,
    pub strategies: Vec<StrategyRow>,
    pub rows: Vec<AlertRow>,
    pub scripts: Vec<ScriptRow>,
    pub last: HashMap<Uuid, LastMessage>,
    pub counts: HashMap<Uuid, RowCounts>,
    pub not_mapped: HashMap<Uuid, Vec<NotMapped>>,
    pub versions: HashMap<Uuid, MessageVersion>,
    pub list: Option<(Date, Vec<ListInstrument>)>,
    pub history: HashMap<Uuid, Vec<HistoryEntry>>,
    pub key_store: &'static str,
    pub receiver: String,
}

/// Builds the screen. Strategies not in the book (the DEMO strategy of a build or settings without it) are left out.
pub fn strategies_view(mut input: ViewInput<'_>) -> StrategiesView {
    let listed: HashMap<(Exchange, &str), &ListInstrument> = input
        .list
        .as_ref()
        .map(|(_, instruments)| instruments.iter().map(|i| ((i.exchange, i.name.as_str()), i)).collect())
        .unwrap_or_default();
    let list_is_today = input.list.as_ref().is_some_and(|(day, _)| *day == input.moment.date);
    let has_list = input.list.is_some();
    let mut strategies: Vec<StrategyView> = Vec::new();
    for strategy in &input.strategies {
        let Some(entry) = input.book.entries().iter().find(|entry| entry.strategy_id == strategy.strategy_id) else {
            continue;
        };
        let newest_copy = input.scripts.iter().find(|copy| copy.strategy_id == strategy.strategy_id);
        let newest_version = newest_copy.map(|copy| &copy.version);
        let rows: Vec<AlertRowView> = input
            .rows
            .iter()
            .filter(|row| row.strategy_id == strategy.strategy_id)
            .map(|row| {
                let item = listed.get(&(row.exchange, row.instrument.as_str()));
                let listing = match (item, has_list, list_is_today) {
                    (_, false, _) => Listing::NoList,
                    (None, true, _) => Listing::NotListed,
                    (Some(_), true, true) => Listing::Today,
                    (Some(_), true, false) => Listing::LastList,
                };
                let last = input.last.get(&row.alert_row_id);
                let counts = input.counts.remove(&row.alert_row_id).unwrap_or_default();
                let light = if strategy.retired_at.is_some() {
                    RowLightView::Retired
                } else {
                    match row_light(last.map(|last| last.received_at), &input.moment, &strategy.watch) {
                        RowLight::MarketClosed => RowLightView::MarketClosed,
                        RowLight::OnTime => RowLightView::OnTime,
                        RowLight::Quiet { last_today } => RowLightView::Quiet { last_today },
                    }
                };
                AlertRowView {
                    alert_row_id: row.alert_row_id,
                    exchange: row.exchange.as_str(),
                    instrument: row.instrument.clone(),
                    name_in_messages: row.name_in_messages.to_string(),
                    kind: item.map(|item| item.kind.as_str()),
                    listed: listing,
                    picked: item.is_some_and(|item| item.picked),
                    added_at: row.added_at,
                    last: last.map(|last| last_message(last, strategy.development, newest_version)),
                    accepted_today: counts.accepted,
                    not_followed_today: counts.not_followed,
                    not_followed: counts.latest_not_followed.into_iter().map(not_followed).collect(),
                    light,
                }
            })
            .collect();
        let mapped: HashSet<&str> = rows.iter().map(|row| row.name_in_messages.as_str()).collect();
        let not_mapped = input
            .not_mapped
            .remove(&strategy.strategy_id)
            .unwrap_or_default()
            .into_iter()
            .filter(|item| !mapped.contains(item.instrument.as_str()))
            .map(|item| NotMappedView { instrument: item.instrument, count: item.count, last_at: item.last_at })
            .collect();
        let message_version = input.versions.remove(&strategy.strategy_id).map(|version| {
            let matches_newest_copy = newest_version.is_some_and(|newest| newest.as_str() == version.version);
            MessageVersionView { version: version.version, since: version.since, matches_newest_copy }
        });
        let (last_candle, last_candle_minutes) = last_candle(strategy.candle);
        strategies.push(StrategyView {
            strategy_id: strategy.strategy_id,
            name: strategy.name.to_string(),
            preset: strategy.preset.as_str(),
            candle_minutes: strategy.candle.minutes(),
            messages_per_day: strategy.candle.messages_per_day(),
            last_candle,
            last_candle_minutes,
            sides: strategy.sides.list().iter().map(|side| side.as_str()).collect(),
            alert_after_secs: strategy.watch.alert_after.as_secs(),
            square_off_after_secs: strategy.watch.square_off_after.as_secs(),
            development: strategy.development,
            added_at: strategy.added_at,
            retired_at: strategy.retired_at,
            secret: match (&entry.secret, strategy.development) {
                (_, true) => SecretState::Development,
                (SecretCode::Known(_), false) => SecretState::Kept,
                (SecretCode::Missing, false) => SecretState::Missing,
                (SecretCode::Unreadable(problem), false) => SecretState::Unreadable { problem: problem.clone() },
            },
            rows,
            not_mapped,
            copies: input
                .scripts
                .iter()
                .filter(|copy| copy.strategy_id == strategy.strategy_id)
                .map(script_copy)
                .collect(),
            message_version,
            history: input.history.remove(&strategy.strategy_id).unwrap_or_default().iter().map(history_row).collect(),
        });
    }
    strategies.sort_by_key(|strategy| {
        let order = if strategy.development {
            0
        } else if strategy.retired_at.is_none() {
            1
        } else {
            2
        };
        // Retired: most recently retired first.
        let when = strategy.retired_at.map_or(strategy.added_at.as_second(), |at| -at.as_second());
        (order, when)
    });
    StrategiesView {
        as_of: input.now,
        strategies,
        presets: Preset::ALL.iter().map(|preset| preset_view(*preset)).collect(),
        key_store: input.key_store,
        receiver: input.receiver,
        market_open: input.moment.is_market_open(),
        next_open: input.next_open,
    }
}

/// Rule A7: the day's last candle by its start, and its length in minutes (it ends at 15:30).
fn last_candle(candle: CandleLength) -> (String, i64) {
    let start = candle.last_candle();
    // Any trading day gives the same clock times.
    let day = jiff::civil::date(2026, 12, 14);
    let start_at = ist_timestamp(day, start);
    let end = candle_end(start_at, candle);
    let minutes = end.duration_since(start_at).as_mins();
    debug_assert!(end <= ist_timestamp(day, MARKET_CLOSE));
    (start.strftime("%H:%M").to_string(), minutes)
}

fn last_message(
    last: &LastMessage,
    development: bool,
    newest: Option<&domain::strategy::ScriptVersion>,
) -> LastMessageView {
    let version_differs = !development
        && last.script_version.as_deref().is_some_and(|version| {
            domain::strategy::ScriptVersion::parse(version).is_ok_and(|version| version_needs_copy(&version, newest))
        });
    LastMessageView {
        side: last.side.clone(),
        candle_time: last.candle_time,
        received_at: last.received_at,
        script_version: last.script_version.clone(),
        decision_id: last.decision_id,
        from_this_pc: last.remote_addr.as_deref().is_some_and(is_this_pc),
        version_differs,
    }
}

/// Whether a sender's address ("127.0.0.1:53412") is this PC.
fn is_this_pc(remote_addr: &str) -> bool {
    remote_addr.parse::<std::net::SocketAddr>().is_ok_and(|addr| addr.ip().is_loopback())
}

fn not_followed(item: NotFollowed) -> NotFollowedView {
    NotFollowedView {
        received_at: item.received_at,
        outcome: item.outcome,
        reason: item.reason,
        candle_time: item.candle_time,
        decision_id: item.decision_id,
    }
}

fn script_copy(copy: &ScriptRow) -> ScriptCopyView {
    ScriptCopyView {
        script_id: copy.script_id,
        added_at: copy.added_at,
        version: copy.version.to_string(),
        file_name: copy.file_name.clone(),
        bytes: copy.bytes,
        values: copy
            .values
            .iter()
            .map(|value| ValueView { name: value.name.clone(), value: value.value.clone() })
            .collect(),
    }
}

fn preset_view(preset: Preset) -> PresetView {
    let fill = preset.fill();
    PresetView {
        preset: preset.as_str(),
        label: match preset {
            Preset::AdcTf => "ADC TF",
            Preset::EmaBand => "EMA Band",
            Preset::Other => "Other",
        },
        name: fill.name,
        candle_minutes: fill.candle.map(CandleLength::minutes),
        sides: fill.sides.list().iter().map(|side| side.as_str()).collect(),
        alert_after_secs: fill.watch.map(|watch| watch.alert_after.as_secs()),
        square_off_after_secs: fill.watch.map(|watch| watch.square_off_after.as_secs()),
        values: fill
            .script_values
            .iter()
            .map(|(name, value)| ValueView { name: (*name).to_owned(), value: (*value).to_owned() })
            .collect(),
    }
}

/// "1 min 30 s", "5 min", "45 s": a missing-signal time in words.
pub fn duration_words(secs: i64) -> String {
    match (secs / 60, secs % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

/// "1-minute candles", "10-minute candles".
fn candle_words(minutes: i64) -> String {
    format!("{minutes}-minute candles")
}

/// "Long, Short, Flat"; "Long and Flat".
fn sides_words(sides: &[String]) -> String {
    let words: Vec<String> = sides.iter().map(|side| capitalised(side)).collect();
    match words.as_slice() {
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        _ => words.join(", "),
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// A strategy's settings in words, from an audit entry's details: "1-minute candles; Long, Short, Flat; 1 min 30 s
/// and 5 min".
fn settings_words(details: &Value) -> String {
    let number = |name: &str| details.get(name).and_then(Value::as_i64).unwrap_or_default();
    let sides: Vec<String> = details
        .get("sides")
        .and_then(Value::as_array)
        .map(|sides| sides.iter().filter_map(|side| side.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    format!(
        "{}; {}; {} and {}",
        candle_words(number("candle_minutes")),
        sides_words(&sides),
        duration_words(number("alert_after_secs")),
        duration_words(number("square_off_after_secs"))
    )
}

/// What changed between two settings, in words: "candle length 1 → 3 minutes; sides Long and Flat".
fn changes_words(before: &Value, after: &Value) -> String {
    let mut parts = Vec::new();
    let number = |value: &Value, name: &str| value.get(name).and_then(Value::as_i64).unwrap_or_default();
    if number(before, "candle_minutes") != number(after, "candle_minutes") {
        parts.push(format!(
            "candle length {} → {} minutes",
            number(before, "candle_minutes"),
            number(after, "candle_minutes")
        ));
    }
    if before.get("sides") != after.get("sides") {
        let sides: Vec<String> = after
            .get("sides")
            .and_then(Value::as_array)
            .map(|sides| sides.iter().filter_map(|side| side.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        parts.push(format!("sides {}", sides_words(&sides)));
    }
    for (name, words) in [("alert_after_secs", "alert after"), ("square_off_after_secs", "square off after")] {
        if number(before, name) != number(after, name) {
            parts.push(format!(
                "{words} {} → {}",
                duration_words(number(before, name)),
                duration_words(number(after, name))
            ));
        }
    }
    if parts.is_empty() { "no change".to_owned() } else { parts.join("; ") }
}

fn preset_words(preset: &str) -> &'static str {
    match Preset::parse(preset) {
        Some(Preset::AdcTf) => "from the ADC TF preset",
        Some(Preset::EmaBand) => "from the EMA Band preset",
        _ => "Other",
    }
}

/// One history line in words (never a secret code: the entries hold none).
fn history_row(entry: &HistoryEntry) -> HistoryRow {
    let details = &entry.details;
    let text = |name: &str| details.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    let row_words = || format!("{} ({})", text("instrument"), text("exchange"));
    let (what, detail) = match entry.event.as_str() {
        "strategy.added" if details.get("development").and_then(Value::as_bool) == Some(true) => {
            ("Made at start-up".to_owned(), "from the development settings (APP_DEMO_SECRET)".to_owned())
        }
        "strategy.added" => {
            let preset = text("preset");
            let words = preset_words(&preset);
            ("Strategy added".to_owned(), format!("{words}: {}", settings_words(details)))
        }
        "strategy.changed" => {
            let empty = Value::Null;
            let before = details.get("before").unwrap_or(&empty);
            let after = details.get("after").unwrap_or(&empty);
            ("Settings changed".to_owned(), changes_words(before, after))
        }
        "strategy.retired" => ("Retired".to_owned(), "its messages are rejected from now on".to_owned()),
        "strategy.used_again" => ("Used again".to_owned(), "its messages are accepted again".to_owned()),
        "strategy.secret_made" => ("Secret code made".to_owned(), "kept in this computer’s key store".to_owned()),
        "strategy.secret_replaced" => {
            ("New secret code".to_owned(), "the old code stopped working; kept in this computer’s key store".to_owned())
        }
        "strategy_alert.added" => {
            ("Alert added".to_owned(), format!("{}, name in messages {}", row_words(), text("name_in_messages")))
        }
        "strategy_alert.removed" => ("Alert removed".to_owned(), row_words()),
        "strategy_script.added" => {
            let values = details.get("values").and_then(Value::as_i64).unwrap_or_default();
            let noun = if values == 1 { "value" } else { "values" };
            ("Script copy added".to_owned(), format!("{}, {values} {noun}", text("version")))
        }
        other => (other.to_owned(), String::new()),
    };
    HistoryRow { audit_id: entry.audit_id, at: entry.at, event: entry.event.clone(), what, detail }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(event: &str, details: Value) -> HistoryEntry {
        HistoryEntry { audit_id: 1, at: Timestamp::UNIX_EPOCH, event: event.to_owned(), details }
    }

    #[test]
    fn a7_the_last_candle_and_its_length_from_the_candle_length() {
        assert_eq!(last_candle(CandleLength::One), ("15:29".to_owned(), 1));
        assert_eq!(last_candle(CandleLength::Ten), ("15:25".to_owned(), 5));
        assert_eq!(last_candle(CandleLength::Fifteen), ("15:15".to_owned(), 15));
        assert_eq!(last_candle(CandleLength::Sixty), ("15:15".to_owned(), 15));
    }

    #[test]
    fn missing_signal_times_in_words() {
        assert_eq!(duration_words(90), "1 min 30 s");
        assert_eq!(duration_words(300), "5 min");
        assert_eq!(duration_words(45), "45 s");
        assert_eq!(duration_words(7200), "120 min");
    }

    #[test]
    fn a12_history_lines_in_words() {
        let added = entry(
            "strategy.added",
            json!({"strategy_id": "x", "preset": "adc_tf", "candle_minutes": 1, "sides": ["long", "short", "flat"],
                   "alert_after_secs": 90, "square_off_after_secs": 300, "development": false}),
        );
        let row = history_row(&added);
        assert_eq!(row.what, "Strategy added");
        assert_eq!(row.detail, "from the ADC TF preset: 1-minute candles; Long, Short, Flat; 1 min 30 s and 5 min");
        let other = entry(
            "strategy.added",
            json!({"preset": "other", "candle_minutes": 15, "sides": ["long", "flat"], "alert_after_secs": 1200,
                   "square_off_after_secs": 2700}),
        );
        assert_eq!(history_row(&other).detail, "Other: 15-minute candles; Long and Flat; 20 min and 45 min");
        let demo = entry("strategy.added", json!({"development": true}));
        assert_eq!(history_row(&demo).what, "Made at start-up");
        let changed = entry(
            "strategy.changed",
            json!({"before": {"candle_minutes": 1, "sides": ["long", "short", "flat"], "alert_after_secs": 90, "square_off_after_secs": 300},
                   "after": {"candle_minutes": 3, "sides": ["long", "flat"], "alert_after_secs": 240, "square_off_after_secs": 300}}),
        );
        assert_eq!(
            history_row(&changed).detail,
            "candle length 1 → 3 minutes; sides Long and Flat; alert after 1 min 30 s → 4 min"
        );
        let alert =
            entry("strategy_alert.added", json!({"instrument": "M&M", "exchange": "NSE", "name_in_messages": "M_M"}));
        assert_eq!(history_row(&alert).detail, "M&M (NSE), name in messages M_M");
        let copy = entry("strategy_script.added", json!({"version": "2026-12-14.1", "values": 6}));
        assert_eq!(history_row(&copy).detail, "2026-12-14.1, 6 values");
    }

    #[test]
    fn only_a_loopback_sender_is_this_pc() {
        assert!(is_this_pc("127.0.0.1:53412"));
        assert!(is_this_pc("[::1]:53412"));
        assert!(!is_this_pc("52.89.214.238:443"));
        assert!(!is_this_pc("not an address"));
    }
}
