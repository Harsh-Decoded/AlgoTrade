//! The TradingView alerts screen's Received tab (brief ALG-7 part 7b, approved preview of 2026-12-15): today's
//! messages, newest first, with their results, the day's counts per result and a search; and one message's details
//! with the checks it went through (rules C1-C9), up to the one that decided. Read-only: it changes no record and
//! takes no part in the intake.

use std::net::SocketAddr;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use domain::alert_address::is_tradingview_sender;
use domain::strategy::{CandleLength, ScriptVersion, candle_end, version_needs_copy};

use crate::clock::start_of_market_day;
use crate::dashboard::{add_run_decisions, receipt_from_row};
use crate::events::{Outcome, ReceiptRow};
use crate::market_data::words::{ist_hour_minute, ist_time};

/// The rows one page holds; "Show more" reads the next.
pub const PAGE_ROWS: i64 = 100;
/// The longest search text used; the rest is dropped.
const MAX_SEARCH_CHARS: usize = 64;

/// The filter chips of the approved preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultFilter {
    #[default]
    All,
    /// A run sent orders on it (brief ALG-8 B8); a message whose operations were all refused (margin short, prices
    /// missing) counts under No action.
    Traded,
    NoAction,
    Ignored,
    Rejected,
}

impl ResultFilter {
    const fn as_str(self) -> &'static str {
        match self {
            ResultFilter::All => "all",
            ResultFilter::Traded => "traded",
            ResultFilter::NoAction => "no_action",
            ResultFilter::Ignored => "ignored",
            ResultFilter::Rejected => "rejected",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReceivedQuery {
    #[serde(default)]
    pub filter: ResultFilter,
    /// A strategy, an instrument or a decision ("D-404" or "404"); empty for every message.
    #[serde(default)]
    pub search: String,
    /// The last row already shown: the page starts after it.
    #[serde(default)]
    pub after: Option<Cursor>,
}

/// Where a page starts: after this row (newest first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub received_at: Timestamp,
    pub receipt_id: Uuid,
}

/// Who sent a message (rule F5): one of TradingView's addresses, this PC's own tools, or another allowed sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sender {
    TradingView,
    ThisPc,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReceivedRow {
    #[serde(flatten)]
    pub receipt: ReceiptRow,
    /// The sender's address without its port: "52.89.214.238".
    pub from: String,
    pub sender: Sender,
    /// When its candle ended (rule A7), for a message that named a strategy and a candle time.
    pub candle_end: Option<Timestamp>,
}

/// Today's messages by result (the chips). The search does not change them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ReceivedCounts {
    pub all: i64,
    pub traded: i64,
    pub no_action: i64,
    pub ignored: i64,
    pub rejected: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReceivedPage {
    pub rows: Vec<ReceivedRow>,
    pub counts: ReceivedCounts,
    /// Today's first message ("Today since 09:15").
    pub first_at: Option<Timestamp>,
    /// Whether a message was ever received, for the empty state's words.
    pub ever: bool,
    /// Midnight IST of the day shown, so the screen can tell when the day turns.
    pub day_start: Timestamp,
    /// More rows follow these.
    pub more: bool,
}

/// One message in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReceivedDetail {
    #[serde(flatten)]
    pub row: ReceivedRow,
    /// The answer the sender got, from the result: 200 for accepted and ignored messages.
    pub http_status: u16,
    /// The body as received, with the secret code removed.
    pub body: String,
    /// What an accepted message carried besides its side (rule B2).
    pub message: Option<MessageFacts>,
    /// The checks in order (rules C1-C9), up to the one that decided.
    pub checks: Vec<CheckLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageFacts {
    pub previous_side: Option<String>,
    pub side_since: Option<Timestamp>,
    /// As stored, such as "24180.5500".
    pub side_since_price: Option<String>,
    pub script_version: Option<String>,
    pub version: VersionState,
}

/// Rule E4: the message's script version against the strategy's newest dated copy, as they are now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VersionState {
    NewestCopy,
    Differs {
        newest: String,
    },
    NoCopy,
    /// The DEMO strategy, or a message from before versions were sent.
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckLine {
    pub passed: bool,
    pub text: String,
}

/// Today's messages that pass the filter and the search, newest first, one page at a time.
pub async fn page(pool: &PgPool, now: Timestamp, query: &ReceivedQuery) -> Result<ReceivedPage, sqlx::Error> {
    let day_start = start_of_market_day(now);
    let since = jiff_sqlx::Timestamp::from(day_start);
    let search: String = query.search.trim().chars().take(MAX_SEARCH_CHARS).collect();
    let pattern = format!("%{}%", like_escaped(&search));
    let rows = sqlx::query(
        "SELECT r.receipt_id, r.received_at, r.outcome::text AS outcome, r.reason, r.strategy, r.instrument, r.side, \
                r.candle_time, r.decision_id, r.handled_us, r.remote_addr, s.candle_minutes, \
                d.action::text AS action, d.reason AS decision_reason, d.decided_at, d.latency_us \
         FROM alert_receipt r \
         LEFT JOIN decision d ON r.outcome = 'accepted' AND d.decision_id = r.decision_id \
         LEFT JOIN strategy s ON s.strategy_id = r.strategy_id \
         WHERE r.received_at >= $1 \
           AND ($2 = 'all' \
                OR ($2 = 'ignored' AND r.outcome = 'ignored') \
                OR ($2 = 'rejected' AND r.outcome = 'rejected') \
                OR ($2 = 'no_action' AND d.action IS NOT NULL AND NOT (d.action::text = 'trade' \
                     AND EXISTS (SELECT 1 FROM order_intent o \
                                 WHERE o.decision_id = d.decision_id AND o.outcome = 'placed'))) \
                OR ($2 = 'traded' AND (d.action::text = 'trade' \
                     AND EXISTS (SELECT 1 FROM order_intent o \
                                 WHERE o.decision_id = d.decision_id AND o.outcome = 'placed')))) \
           AND ($3 = '' OR r.strategy ILIKE $4 OR r.instrument ILIKE $4 OR r.decision_id = $5) \
           AND ($6::timestamptz IS NULL OR (r.received_at, r.receipt_id) < ($6, $7)) \
         ORDER BY r.received_at DESC, r.receipt_id DESC \
         LIMIT $8",
    )
    .bind(since)
    .bind(query.filter.as_str())
    .bind(&search)
    .bind(&pattern)
    .bind(decision_number(&search))
    .bind(query.after.map(|cursor| jiff_sqlx::Timestamp::from(cursor.received_at)))
    .bind(query.after.map(|cursor| cursor.receipt_id))
    .bind(PAGE_ROWS + 1)
    .fetch_all(pool)
    .await?;
    let more = i64::try_from(rows.len()).is_ok_and(|count| count > PAGE_ROWS);
    let mut rows: Vec<ReceivedRow> = rows
        .iter()
        .take(usize::try_from(PAGE_ROWS).unwrap_or(usize::MAX))
        .map(received_row)
        .collect::<Result<_, _>>()?;
    add_run_decisions(pool, rows.iter_mut().map(|row| &mut row.receipt)).await?;

    let totals = sqlx::query(
        "SELECT count(*) AS total, \
                count(*) FILTER (WHERE r.outcome = 'ignored') AS ignored, \
                count(*) FILTER (WHERE r.outcome = 'rejected') AS rejected, \
                count(*) FILTER (WHERE d.action IS NOT NULL AND NOT (d.action::text = 'trade' \
                     AND EXISTS (SELECT 1 FROM order_intent o \
                                 WHERE o.decision_id = d.decision_id AND o.outcome = 'placed'))) AS no_action, \
                count(*) FILTER (WHERE (d.action::text = 'trade' \
                     AND EXISTS (SELECT 1 FROM order_intent o \
                                 WHERE o.decision_id = d.decision_id AND o.outcome = 'placed'))) AS traded, \
                min(r.received_at) AS first_at \
         FROM alert_receipt r \
         LEFT JOIN decision d ON r.outcome = 'accepted' AND d.decision_id = r.decision_id \
         WHERE r.received_at >= $1",
    )
    .bind(since)
    .fetch_one(pool)
    .await?;
    let counts = ReceivedCounts {
        all: totals.try_get("total")?,
        traded: totals.try_get("traded")?,
        no_action: totals.try_get("no_action")?,
        ignored: totals.try_get("ignored")?,
        rejected: totals.try_get("rejected")?,
    };
    let first_at = totals.try_get::<Option<jiff_sqlx::Timestamp>, _>("first_at")?.map(|at| at.to_jiff());
    let ever = counts.all > 0
        || sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM alert_receipt)").fetch_one(pool).await?;
    Ok(ReceivedPage { rows, counts, first_at, ever, day_start, more })
}

/// One message with its checks; `None` when there is no such receipt.
pub async fn detail(pool: &PgPool, receipt_id: Uuid) -> Result<Option<ReceivedDetail>, sqlx::Error> {
    let found = sqlx::query(
        "SELECT r.receipt_id, r.received_at, r.outcome::text AS outcome, r.reason, r.strategy, r.instrument, r.side, \
                r.candle_time, r.decision_id, r.handled_us, r.remote_addr, r.body, r.strategy_id, r.alert_id, \
                s.name AS strategy_name, s.candle_minutes, s.development, \
                d.action::text AS action, d.reason AS decision_reason, d.decided_at, d.latency_us, \
                a.previous_side::text AS previous_side, a.side_since, a.side_since_price::text AS side_since_price, \
                a.script_version, \
                (SELECT version_label FROM strategy_script c WHERE c.strategy_id = r.strategy_id \
                  ORDER BY c.added_at DESC LIMIT 1) AS newest_copy \
         FROM alert_receipt r \
         LEFT JOIN decision d ON r.outcome = 'accepted' AND d.decision_id = r.decision_id \
         LEFT JOIN strategy s ON s.strategy_id = r.strategy_id \
         LEFT JOIN alert a ON r.outcome = 'accepted' AND a.alert_id = r.alert_id \
         WHERE r.receipt_id = $1",
    )
    .bind(receipt_id)
    .fetch_optional(pool)
    .await?;
    let Some(found) = found else {
        return Ok(None);
    };
    let mut row = received_row(&found)?;
    add_run_decisions(pool, [&mut row.receipt]).await?;
    let strategy_id: Option<Uuid> = found.try_get("strategy_id")?;
    let alert_id: Option<Uuid> = found.try_get("alert_id")?;
    let newest_before = match (strategy_id, row.receipt.instrument.as_deref()) {
        (Some(strategy_id), Some(instrument)) => {
            newest_before(pool, strategy_id, instrument, row.receipt.received_at, alert_id).await?
        }
        _ => None,
    };
    let candle = found.try_get::<Option<i32>, _>("candle_minutes")?.and_then(|m| CandleLength::from_minutes(m.into()));
    let strategy_name: Option<String> = found.try_get("strategy_name")?;
    let message = if row.receipt.outcome == Outcome::Accepted {
        let script_version: Option<String> = found.try_get("script_version")?;
        let development = found.try_get::<Option<bool>, _>("development")?.unwrap_or(false);
        let newest: Option<String> = found.try_get("newest_copy")?;
        Some(MessageFacts {
            previous_side: found.try_get("previous_side")?,
            side_since: found.try_get::<Option<jiff_sqlx::Timestamp>, _>("side_since")?.map(|at| at.to_jiff()),
            side_since_price: found.try_get("side_since_price")?,
            version: version_state(script_version.as_deref(), newest.as_deref(), development),
            script_version,
        })
    } else {
        None
    };
    let facts = CheckFacts {
        outcome: row.receipt.outcome,
        reason: &row.receipt.reason,
        sender: row.sender,
        strategy: strategy_name.as_deref().or(row.receipt.strategy.as_deref()),
        instrument: row.receipt.instrument.as_deref(),
        side: row.receipt.side.as_deref(),
        candle_time: row.receipt.candle_time,
        candle,
        received_at: row.receipt.received_at,
        duplicate_of: row.receipt.decision_id,
        newest_before,
    };
    let checks = checks(&facts);
    let http_status = http_status(row.receipt.outcome, &row.receipt.reason);
    Ok(Some(ReceivedDetail { http_status, body: found.try_get("body")?, message, checks, row }))
}

/// The newest candle accepted for the strategy and instrument before `received_at` (rule C8), other than `alert_id`.
async fn newest_before(
    pool: &PgPool,
    strategy_id: Uuid,
    instrument: &str,
    received_at: Timestamp,
    alert_id: Option<Uuid>,
) -> Result<Option<(Timestamp, i64)>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT candle_time, decision_id FROM alert \
          WHERE strategy_id = $1 AND upper(instrument) = upper($2) AND received_at <= $3 \
            AND ($4::uuid IS NULL OR alert_id <> $4) \
          ORDER BY candle_time DESC LIMIT 1",
    )
    .bind(strategy_id)
    .bind(instrument)
    .bind(jiff_sqlx::Timestamp::from(received_at))
    .bind(alert_id)
    .fetch_optional(pool)
    .await?;
    row.map(|row| Ok((row.try_get::<jiff_sqlx::Timestamp, _>("candle_time")?.to_jiff(), row.try_get("decision_id")?)))
        .transpose()
}

fn received_row(row: &sqlx::postgres::PgRow) -> Result<ReceivedRow, sqlx::Error> {
    let receipt = receipt_from_row(row)?;
    let remote_addr: String = row.try_get("remote_addr")?;
    let (from, sender) = sender_of(&remote_addr);
    let candle = row.try_get::<Option<i32>, _>("candle_minutes")?.and_then(|m| CandleLength::from_minutes(m.into()));
    let candle_end = receipt.candle_time.zip(candle).map(|(at, length)| candle_end(at, length));
    Ok(ReceivedRow { receipt, from, sender, candle_end })
}

/// The address without its port, and who it is (rule F5).
fn sender_of(remote_addr: &str) -> (String, Sender) {
    let Ok(address) = remote_addr.parse::<SocketAddr>() else {
        return (remote_addr.to_owned(), Sender::Other);
    };
    let ip = address.ip().to_canonical();
    let sender = match ip {
        _ if ip.is_loopback() => Sender::ThisPc,
        std::net::IpAddr::V4(v4) if is_tradingview_sender(v4) => Sender::TradingView,
        _ => Sender::Other,
    };
    (ip.to_string(), sender)
}

/// The search's decision number: "D-404", "d404" or "404".
fn decision_number(search: &str) -> Option<i64> {
    let digits = search.strip_prefix(['D', 'd']).map_or(search, |rest| rest.trim_start_matches('-'));
    digits.parse().ok().filter(|number: &i64| *number > 0)
}

/// The search text for ILIKE: its own '%', '_' and '\' match only themselves.
fn like_escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// The answer the receiver gave for a result (signals::intake): accepted and ignored messages get 200.
pub fn http_status(outcome: Outcome, reason: &str) -> u16 {
    match outcome {
        Outcome::Accepted | Outcome::Ignored => 200,
        Outcome::Rejected => match reason {
            "body_too_large" => 413,
            "unknown_strategy" | "retired_strategy" | "wrong_secret" | "no_secret_code" => 401,
            "side_not_sent" | "not_mapped" => 422,
            // Not JSON, or a field missing or not valid.
            _ => 400,
        },
    }
}

fn version_state(message: Option<&str>, newest: Option<&str>, development: bool) -> VersionState {
    let Some(message) = message.filter(|_| !development).and_then(|v| ScriptVersion::parse(v).ok()) else {
        return VersionState::NotChecked;
    };
    let newest_copy = newest.and_then(|v| ScriptVersion::parse(v).ok());
    match (&newest_copy, version_needs_copy(&message, newest_copy.as_ref())) {
        (_, false) => VersionState::NewestCopy,
        (Some(copy), true) => VersionState::Differs { newest: copy.to_string() },
        (None, true) => VersionState::NoCopy,
    }
}

/// What the check lines are made from.
#[derive(Debug, Clone, Copy)]
struct CheckFacts<'a> {
    outcome: Outcome,
    reason: &'a str,
    sender: Sender,
    /// The strategy's name as kept, or as the message wrote it when it is no strategy's.
    strategy: Option<&'a str>,
    instrument: Option<&'a str>,
    side: Option<&'a str>,
    candle_time: Option<Timestamp>,
    candle: Option<CandleLength>,
    received_at: Timestamp,
    /// A duplicate's: the decision of the alert it repeats.
    duplicate_of: Option<i64>,
    /// Rule C8: the newest candle accepted before it, and its decision.
    newest_before: Option<(Timestamp, i64)>,
}

/// The checks, in the order the intake runs them (rules C1-C9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Fields,
    Strategy,
    Row,
    Candle,
    NewCandle,
}

/// The check that decided a message that was not accepted; `None` for an accepted one (all passed).
fn decided_by(outcome: Outcome, reason: &str) -> Option<Stage> {
    if outcome == Outcome::Accepted {
        return None;
    }
    Some(match reason {
        "unknown_strategy" | "retired_strategy" | "wrong_secret" | "no_secret_code" | "side_not_sent" => {
            Stage::Strategy
        }
        "not_mapped" => Stage::Row,
        "not_on_candles" | "candle_not_finished" | "late" => Stage::Candle,
        "duplicate" | "older_candle" => Stage::NewCandle,
        _ => Stage::Fields,
    })
}

/// "From an allowed sender (TradingView)", "Every field present and valid", … up to the check that decided.
fn checks(facts: &CheckFacts<'_>) -> Vec<CheckLine> {
    let decided = decided_by(facts.outcome, facts.reason);
    let mut lines = vec![CheckLine { passed: true, text: sender_words(facts.sender).to_owned() }];
    for stage in [Stage::Fields, Stage::Strategy, Stage::Row, Stage::Candle, Stage::NewCandle] {
        if decided == Some(stage) {
            lines.push(CheckLine { passed: false, text: failed_words(stage, facts) });
            break;
        }
        lines.push(CheckLine { passed: true, text: passed_words(stage, facts) });
    }
    lines
}

fn sender_words(sender: Sender) -> &'static str {
    match sender {
        Sender::TradingView => "From an allowed sender (TradingView)",
        Sender::Other => "From an allowed sender",
        Sender::ThisPc => "From this PC",
    }
}

fn passed_words(stage: Stage, f: &CheckFacts<'_>) -> String {
    let strategy = f.strategy.unwrap_or("the strategy");
    let instrument = f.instrument.unwrap_or("the instrument");
    match stage {
        Stage::Fields => "Every field present and valid".to_owned(),
        Stage::Strategy => {
            format!(
                "{strategy}, active; right secret code; {} is a side it sends",
                side_word(f.side.unwrap_or("its side"))
            )
        }
        Stage::Row => format!("{instrument} has an alert on {strategy}"),
        Stage::Candle => match f.candle_time.zip(f.candle) {
            Some((at, length)) => {
                let end = candle_end(at, length);
                format!(
                    "On {strategy}’s candles; finished at {}; came {} later",
                    ist_time(end),
                    gap_words(f.received_at.duration_since(end))
                )
            }
            None => format!("On {strategy}’s candles"),
        },
        Stage::NewCandle => match f.newest_before {
            Some((at, decision)) => {
                format!("A new candle (the newest before it was {}, D-{decision})", ist_hour_minute(at))
            }
            None => format!("A new candle (the first for {strategy} on {instrument})"),
        },
    }
}

fn failed_words(stage: Stage, f: &CheckFacts<'_>) -> String {
    let strategy = f.strategy.unwrap_or("the strategy");
    let instrument = f.instrument.unwrap_or("the instrument");
    let end = f.candle_time.zip(f.candle).map(|(at, length)| candle_end(at, length));
    match (stage, f.reason) {
        (Stage::Fields, "invalid_json") => "The body is not a JSON message".to_owned(),
        (Stage::Fields, "body_too_large") => "The body is over 4 KB".to_owned(),
        (Stage::Fields, reason) => field_words(reason),
        (Stage::Strategy, "unknown_strategy") => match f.strategy {
            Some(name) => format!("No strategy is named “{name}”"),
            None => "The message names no strategy".to_owned(),
        },
        (Stage::Strategy, "retired_strategy") => format!("{strategy} is retired"),
        (Stage::Strategy, "wrong_secret") => format!("Wrong secret code for {strategy}"),
        (Stage::Strategy, "no_secret_code") => format!("{strategy}’s secret code is not in this computer’s key store"),
        (Stage::Strategy, _) => format!("{strategy} does not send {}", side_word(f.side.unwrap_or("that side"))),
        (Stage::Row, _) => format!("{instrument} has no alert on {strategy}"),
        (Stage::Candle, "not_on_candles") => match (f.candle_time, f.candle) {
            (Some(at), Some(length)) => {
                format!("{} is not on {strategy}’s {}-minute candles", ist_hour_minute(at), length.minutes())
            }
            _ => format!("Not on {strategy}’s candles"),
        },
        (Stage::Candle, "candle_not_finished") => match end {
            Some(end) => format!(
                "Came {} before its candle ended at {}",
                gap_words(end.duration_since(f.received_at)),
                ist_time(end)
            ),
            None => "Came before its candle ended".to_owned(),
        },
        (Stage::Candle, _) => match (end, f.candle) {
            (Some(end), Some(length)) => format!(
                "Late: came {} after its candle ended at {} (at most {} min)",
                gap_words(f.received_at.duration_since(end)),
                ist_time(end),
                length.minutes()
            ),
            _ => "Late".to_owned(),
        },
        (Stage::NewCandle, "duplicate") => match f.duplicate_of {
            Some(decision) => format!("The same candle as D-{decision}"),
            None => "The same candle again".to_owned(),
        },
        (Stage::NewCandle, _) => match f.newest_before {
            Some((at, decision)) => format!("An older candle than the newest, {} (D-{decision})", ist_hour_minute(at)),
            None => "An older candle than the newest".to_owned(),
        },
    }
}

/// "missing_script_version" → "No script version in the message"; "invalid_side_since" → "The side since is not valid".
fn field_words(reason: &str) -> String {
    let field = |name: &str| match name {
        "secret" => "secret code".to_owned(),
        other => other.replace('_', " "),
    };
    if let Some(name) = reason.strip_prefix("missing_") {
        return format!("No {} in the message", field(name));
    }
    if let Some(name) = reason.strip_prefix("invalid_") {
        return format!("The {} is not valid", field(name));
    }
    format!("Refused: {}", reason.replace('_', " "))
}

/// "long" → "Long"; anything else as sent.
fn side_word(side: &str) -> String {
    match side.trim().to_ascii_lowercase().as_str() {
        "long" => "Long".to_owned(),
        "short" => "Short".to_owned(),
        "flat" => "Flat".to_owned(),
        _ => side.to_owned(),
    }
}

/// "1.1 s", "11 min 20 s", "2 h 5 min"; a negative gap counts as none.
pub fn gap_words(gap: SignedDuration) -> String {
    let millis = gap.as_millis().max(0);
    let tenths = (millis + 50) / 100;
    if tenths < 600 {
        return format!("{}.{} s", tenths / 10, tenths % 10);
    }
    let seconds = (millis + 500) / 1000;
    if seconds < 3600 {
        return format!("{} min {} s", seconds / 60, seconds % 60);
    }
    format!("{} h {} min", seconds / 3600, (seconds % 3600) / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn accepted() -> CheckFacts<'static> {
        CheckFacts {
            outcome: Outcome::Accepted,
            reason: "accepted",
            sender: Sender::TradingView,
            strategy: Some("ADC TF"),
            instrument: Some("NIFTY"),
            side: Some("long"),
            candle_time: Some(at("2026-12-15T05:53:00Z")),
            candle: Some(CandleLength::One),
            received_at: at("2026-12-15T05:54:01.087Z"),
            duplicate_of: None,
            newest_before: Some((at("2026-12-15T05:52:00Z"), 403)),
        }
    }

    fn texts(lines: &[CheckLine]) -> Vec<(bool, &str)> {
        lines.iter().map(|line| (line.passed, line.text.as_str())).collect()
    }

    #[test]
    fn c1_c9_an_accepted_message_passed_every_check_as_the_preview_lists_them() {
        assert_eq!(
            texts(&checks(&accepted())),
            [
                (true, "From an allowed sender (TradingView)"),
                (true, "Every field present and valid"),
                (true, "ADC TF, active; right secret code; Long is a side it sends"),
                (true, "NIFTY has an alert on ADC TF"),
                (true, "On ADC TF’s candles; finished at 11:24:00; came 1.1 s later"),
                (true, "A new candle (the newest before it was 11:22, D-403)"),
            ]
        );
    }

    #[test]
    fn c3_c8_the_checks_stop_at_the_one_that_decided() {
        let retired = CheckFacts {
            outcome: Outcome::Rejected,
            reason: "retired_strategy",
            strategy: Some("TREND 15"),
            ..accepted()
        };
        assert_eq!(
            texts(&checks(&retired)),
            [
                (true, "From an allowed sender (TradingView)"),
                (true, "Every field present and valid"),
                (false, "TREND 15 is retired")
            ]
        );
        let duplicate =
            CheckFacts { outcome: Outcome::Ignored, reason: "duplicate", duplicate_of: Some(400), ..accepted() };
        assert_eq!(checks(&duplicate).last().unwrap().text, "The same candle as D-400");
        assert_eq!(checks(&duplicate).len(), 6);
        let missing = CheckFacts {
            outcome: Outcome::Rejected,
            reason: "missing_script_version",
            sender: Sender::ThisPc,
            ..accepted()
        };
        assert_eq!(texts(&checks(&missing)), [(true, "From this PC"), (false, "No script version in the message")]);
        let unmapped =
            CheckFacts { outcome: Outcome::Rejected, reason: "not_mapped", instrument: Some("FINNIFTY"), ..accepted() };
        assert_eq!(checks(&unmapped).last().unwrap().text, "FINNIFTY has no alert on ADC TF");
    }

    #[test]
    fn c5_c7_candle_checks_say_how_early_or_late() {
        let ema = CheckFacts {
            outcome: Outcome::Ignored,
            reason: "late",
            strategy: Some("EMA Band"),
            candle_time: Some(at("2026-12-15T05:05:00Z")),
            candle: Some(CandleLength::Ten),
            received_at: at("2026-12-15T05:26:20.412Z"),
            ..accepted()
        };
        assert_eq!(
            checks(&ema).last().unwrap().text,
            "Late: came 11 min 20 s after its candle ended at 10:45:00 (at most 10 min)"
        );
        let early = CheckFacts {
            reason: "candle_not_finished",
            received_at: at("2026-12-15T05:53:30Z"),
            outcome: Outcome::Ignored,
            ..accepted()
        };
        assert_eq!(checks(&early).last().unwrap().text, "Came 30.0 s before its candle ended at 11:24:00");
        let off = CheckFacts {
            reason: "not_on_candles",
            outcome: Outcome::Ignored,
            candle: Some(CandleLength::Five),
            ..accepted()
        };
        assert_eq!(checks(&off).last().unwrap().text, "11:23 is not on ADC TF’s 5-minute candles");
    }

    #[test]
    fn answers_200_for_accepted_and_ignored_and_the_intakes_status_for_each_rejection() {
        assert_eq!(http_status(Outcome::Accepted, "accepted"), 200);
        assert_eq!(http_status(Outcome::Ignored, "late"), 200);
        assert_eq!(http_status(Outcome::Rejected, "wrong_secret"), 401);
        assert_eq!(http_status(Outcome::Rejected, "unknown_strategy"), 401);
        assert_eq!(http_status(Outcome::Rejected, "not_mapped"), 422);
        assert_eq!(http_status(Outcome::Rejected, "body_too_large"), 413);
        assert_eq!(http_status(Outcome::Rejected, "missing_side"), 400);
        assert_eq!(http_status(Outcome::Rejected, "invalid_json"), 400);
    }

    #[test]
    fn f5_tells_tradingview_this_pc_and_other_senders_apart() {
        assert_eq!(sender_of("52.89.214.238:41822"), ("52.89.214.238".to_owned(), Sender::TradingView));
        assert_eq!(sender_of("127.0.0.1:53412"), ("127.0.0.1".to_owned(), Sender::ThisPc));
        assert_eq!(sender_of("[::ffff:198.51.100.7]:443"), ("198.51.100.7".to_owned(), Sender::Other));
        assert_eq!(sender_of("not an address"), ("not an address".to_owned(), Sender::Other));
    }

    #[test]
    fn searches_a_decision_by_number_and_text_literally() {
        assert_eq!(decision_number("D-404"), Some(404));
        assert_eq!(decision_number("d404"), Some(404));
        assert_eq!(decision_number("404"), Some(404));
        assert_eq!(decision_number("NIFTY"), None);
        assert_eq!(decision_number("D-0"), None);
        assert_eq!(like_escaped("50%_a\\b"), "50\\%\\_a\\\\b");
    }

    #[test]
    fn e4_names_the_newest_copy_or_what_differs() {
        assert_eq!(version_state(Some("2026-12-14.1"), Some("2026-12-14.1"), false), VersionState::NewestCopy);
        assert_eq!(
            version_state(Some("2026-12-14.1"), Some("2026-12-10.1"), false),
            VersionState::Differs { newest: "2026-12-10.1".to_owned() }
        );
        assert_eq!(version_state(Some("v1"), None, false), VersionState::NoCopy);
        assert_eq!(version_state(Some("dev"), None, true), VersionState::NotChecked, "the DEMO strategy");
        assert_eq!(version_state(None, Some("v1"), false), VersionState::NotChecked);
    }

    #[test]
    fn gaps_read_in_seconds_minutes_or_hours() {
        assert_eq!(gap_words(SignedDuration::from_millis(1087)), "1.1 s");
        assert_eq!(gap_words(SignedDuration::from_millis(59_960)), "1 min 0 s", "rounded, not 60.0 s");
        assert_eq!(gap_words(SignedDuration::from_millis(-5)), "0.0 s");
        assert_eq!(gap_words(SignedDuration::from_secs(680)), "11 min 20 s");
        assert_eq!(gap_words(SignedDuration::from_secs(7500)), "2 h 5 min");
    }
}
