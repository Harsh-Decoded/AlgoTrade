//! The runs' records in the database (migration 0007): the settings, the saved state, each run's decisions and
//! events, the order intents, the minute match, the daily profit/loss snapshot and the Stop new orders switch. Every
//! change of a run's settings writes its audit entry in the same transaction (addendum D.3).

use std::collections::HashMap;

use domain::hedge::{HedgeMode, HedgeSettings};
use domain::instruments::{Exchange, InstrumentKey};
use domain::risk::MaxLoss;
use domain::run::{OrderGate, TimedAction};
use domain::side::Side;
use domain::start::StartSetting;
use domain::strategy::CandleLength;
use domain::watch::WatchSettings;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use super::settings::{RunSettings, minute_text};
use crate::audit::{self, AuditEntry};
use crate::platform::config::TradingMode;

/// The settings of every run, oldest first, each with its saved record (`None` for a run whose record is missing).
pub async fn load_runs(pool: &PgPool) -> Result<Vec<(RunSettings, Option<SavedRecord>)>, sqlx::Error> {
    let rows =
        sqlx::query(sqlx::AssertSqlSafe(format!("{SETTINGS_SELECT} ORDER BY r.run_number"))).fetch_all(pool).await?;
    let mut runs = Vec::with_capacity(rows.len());
    for row in &rows {
        let Some(settings) = settings_of(row)? else {
            let run_id: Uuid = row.try_get("run_id")?;
            tracing::error!(event = "run.unreadable", run_id = %run_id, "A run's settings cannot be read; it is left out");
            continue;
        };
        let state: Option<Value> = row.try_get("state")?;
        let revision: Option<i64> = row.try_get("revision")?;
        let saved = state.zip(revision).map(|(state, revision)| SavedRecord { state, revision });
        runs.push((settings, saved));
    }
    Ok(runs)
}

/// One run's settings as stored now.
pub async fn load_settings(pool: &PgPool, run_id: Uuid) -> Result<Option<RunSettings>, sqlx::Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("{SETTINGS_SELECT} WHERE r.run_id = $1")))
        .bind(run_id)
        .fetch_optional(pool)
        .await?;
    match row {
        Some(row) => settings_of(&row),
        None => Ok(None),
    }
}

const SETTINGS_SELECT: &str = "SELECT r.run_id, r.run_number, r.label, r.strategy_id, s.name AS strategy_name, \
    s.candle_minutes, r.alert_row_id, r.exchange, r.instrument, r.account_id, a.name AS account_name, r.lots, \
    r.max_loss::text AS max_loss, r.start_setting::text AS start_setting, r.alert_after_secs, \
    r.square_off_after_secs, r.hedge_on, r.hedge_distance_pct::text AS hedge_distance_pct, r.hedge_buy_at, \
    r.hedge_sell_at, r.roll_at, r.started_at, r.stopped_at, rr.state, rr.revision \
    FROM strategy_run r JOIN strategy s ON s.strategy_id = r.strategy_id \
    JOIN client_account a ON a.account_id = r.account_id LEFT JOIN run_record rr ON rr.run_id = r.run_id";

/// A run's saved state and its revision.
#[derive(Debug, Clone)]
pub struct SavedRecord {
    pub state: Value,
    pub revision: i64,
}

fn settings_of(row: &PgRow) -> Result<Option<RunSettings>, sqlx::Error> {
    let text = |name: &str| row.try_get::<String, _>(name);
    let exchange = match text("exchange")?.as_str() {
        "NSE" => Exchange::Nse,
        "BSE" => Exchange::Bse,
        _ => return Ok(None),
    };
    let Some(candle) = CandleLength::from_minutes(row.try_get::<i32, _>("candle_minutes")?.into()) else {
        return Ok(None);
    };
    let Some(start) = StartSetting::parse(&text("start_setting")?) else {
        return Ok(None);
    };
    let max_loss = match row.try_get::<Option<String>, _>("max_loss")? {
        None => None,
        Some(text) => match text.parse::<Decimal>().ok().and_then(|rupees| MaxLoss::new(rupees).ok()) {
            Some(limit) => Some(limit),
            None => return Ok(None),
        },
    };
    let Ok(distance_percent) = text("hedge_distance_pct")?.parse::<Decimal>() else {
        return Ok(None);
    };
    let time = |name: &str| row.try_get::<jiff_sqlx::Time, _>(name).map(jiff_sqlx::Time::to_jiff);
    Ok(Some(RunSettings {
        run_id: row.try_get("run_id")?,
        run_number: row.try_get("run_number")?,
        label: text("label")?,
        strategy_id: row.try_get("strategy_id")?,
        strategy_name: text("strategy_name")?,
        candle,
        alert_row_id: row.try_get("alert_row_id")?,
        instrument: InstrumentKey::new(exchange, &text("instrument")?),
        account_id: row.try_get("account_id")?,
        account_name: text("account_name")?,
        lots: u32::try_from(row.try_get::<i32, _>("lots")?).unwrap_or(0),
        max_loss,
        start,
        watch: WatchSettings {
            alert_after: SignedDuration::from_secs(row.try_get::<i32, _>("alert_after_secs")?.into()),
            square_off_after: SignedDuration::from_secs(row.try_get::<i32, _>("square_off_after_secs")?.into()),
        },
        hedge: HedgeSettings {
            mode: if row.try_get::<bool, _>("hedge_on")? { HedgeMode::On } else { HedgeMode::Off },
            distance_percent,
            buy_at: time("hedge_buy_at")?,
            sell_at: time("hedge_sell_at")?,
        },
        roll_at: time("roll_at")?,
        started_at: row.try_get::<jiff_sqlx::Timestamp, _>("started_at")?.to_jiff(),
        stopped_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("stopped_at")?.map(jiff_sqlx::Timestamp::to_jiff),
    }))
}

/// The settings as the audit log records them (before and after, addendum D.3).
pub fn settings_json(settings: &RunSettings) -> Value {
    json!({
        "run_id": settings.run_id,
        "run_number": settings.run_number,
        "label": settings.label,
        "strategy": settings.strategy_name,
        "strategy_id": settings.strategy_id,
        "instrument": settings.instrument.to_string(),
        "account": settings.account_name,
        "account_id": settings.account_id,
        "mode": "paper",
        "lots": settings.lots,
        "max_loss": settings.max_loss.map(MaxLoss::rupees),
        "start_setting": settings.start.as_str(),
        "alert_after_secs": settings.watch.alert_after.as_secs(),
        "square_off_after_secs": settings.watch.square_off_after.as_secs(),
        "hedge": settings.hedge.mode == HedgeMode::On,
        "hedge_distance_pct": settings.hedge.distance_percent,
        "hedge_buy_at": minute_text(settings.hedge.buy_at),
        "hedge_sell_at": minute_text(settings.hedge.sell_at),
        "roll_at": minute_text(settings.roll_at),
    })
}

/// The next run number (rule C9: the run's tag on its orders).
pub async fn next_run_number(conn: &mut PgConnection) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT nextval('run_number_seq')::integer").fetch_one(conn).await
}

/// Whether a decision number is a message's (an alert row carries it), not a timer's or an owner's.
pub async fn is_message_decision(pool: &PgPool, decision_id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM alert WHERE decision_id = $1)")
        .bind(decision_id)
        .fetch_one(pool)
        .await
}

/// A new decision number for a timer, an action or the start-up (decision 0010: the alerts' sequence, so numbers
/// never clash).
pub async fn next_decision_id(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT nextval('decision_id_seq')").fetch_one(pool).await
}

/// PICK 6: whether a label is taken by any run, stopped ones too, whatever the letter case; `except` is the run being
/// modified.
pub async fn label_taken(pool: &PgPool, label: &str, except: Option<Uuid>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM strategy_run WHERE lower(label) = lower($1) AND run_id IS DISTINCT FROM $2)",
    )
    .bind(label)
    .bind(except)
    .fetch_one(pool)
    .await
}

/// How many runs there are, for the suggested label's number.
pub async fn count_runs(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM strategy_run").fetch_one(pool).await
}

/// Inserts a new run's settings (its number already taken).
pub async fn insert_run(conn: &mut PgConnection, settings: &RunSettings) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO strategy_run (run_id, run_number, label, strategy_id, alert_row_id, exchange, instrument, \
         account_id, mode, lots, max_loss, start_setting, alert_after_secs, square_off_after_secs, hedge_on, \
         hedge_distance_pct, hedge_buy_at, hedge_sell_at, roll_at, started_at) VALUES ($1, $2, $3, $4, $5, $6, $7, \
         $8, 'paper', $9, $10::numeric, $11::run_start_setting, $12, $13, $14, $15::numeric, $16, $17, $18, $19)",
    )
    .bind(settings.run_id)
    .bind(settings.run_number)
    .bind(&settings.label)
    .bind(settings.strategy_id)
    .bind(settings.alert_row_id)
    .bind(settings.instrument.exchange.as_str())
    .bind(&settings.instrument.name)
    .bind(settings.account_id)
    .bind(i32::try_from(settings.lots).unwrap_or(i32::MAX))
    .bind(settings.max_loss.map(|limit| limit.rupees().to_string()))
    .bind(settings.start.as_str())
    .bind(secs(settings.watch.alert_after))
    .bind(secs(settings.watch.square_off_after))
    .bind(settings.hedge.mode == HedgeMode::On)
    .bind(settings.hedge.distance_percent.to_string())
    .bind(jiff_sqlx::Time::from(settings.hedge.buy_at))
    .bind(jiff_sqlx::Time::from(settings.hedge.sell_at))
    .bind(jiff_sqlx::Time::from(settings.roll_at))
    .bind(jiff_sqlx::Timestamp::from(settings.started_at))
    .execute(conn)
    .await?;
    Ok(())
}

/// Saves Modify's settings (rule F2: the account, strategy and instrument never change) and the new start.
pub async fn update_settings(conn: &mut PgConnection, settings: &RunSettings) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE strategy_run SET label = $2, lots = $3, max_loss = $4::numeric, start_setting = $5::run_start_setting, \
         alert_after_secs = $6, square_off_after_secs = $7, hedge_on = $8, hedge_distance_pct = $9::numeric, \
         hedge_buy_at = $10, hedge_sell_at = $11, roll_at = $12, started_at = $13, updated_at = now() WHERE run_id = $1",
    )
    .bind(settings.run_id)
    .bind(&settings.label)
    .bind(i32::try_from(settings.lots).unwrap_or(i32::MAX))
    .bind(settings.max_loss.map(|limit| limit.rupees().to_string()))
    .bind(settings.start.as_str())
    .bind(secs(settings.watch.alert_after))
    .bind(secs(settings.watch.square_off_after))
    .bind(settings.hedge.mode == HedgeMode::On)
    .bind(settings.hedge.distance_percent.to_string())
    .bind(jiff_sqlx::Time::from(settings.hedge.buy_at))
    .bind(jiff_sqlx::Time::from(settings.hedge.sell_at))
    .bind(jiff_sqlx::Time::from(settings.roll_at))
    .bind(jiff_sqlx::Timestamp::from(settings.started_at))
    .execute(conn)
    .await?;
    Ok(())
}

/// Marks a run stopped (rule A12).
pub async fn mark_stopped(conn: &mut PgConnection, run_id: Uuid, at: Timestamp) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE strategy_run SET stopped_at = $2, updated_at = now() WHERE run_id = $1 AND stopped_at IS NULL")
        .bind(run_id)
        .bind(jiff_sqlx::Timestamp::from(at))
        .execute(conn)
        .await?;
    Ok(())
}

fn secs(duration: SignedDuration) -> i32 {
    i32::try_from(duration.as_secs()).unwrap_or(i32::MAX)
}

/// Saves a run's state (rule G3). A revision older than the stored one is never written over a newer one.
pub async fn save_record(conn: &mut PgConnection, run_id: Uuid, record: &RecordRow<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO run_record (run_id, status, run_state, state, revision, saved_at) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (run_id) DO UPDATE SET status = EXCLUDED.status, run_state = EXCLUDED.run_state, \
         state = EXCLUDED.state, revision = EXCLUDED.revision, saved_at = EXCLUDED.saved_at, updated_at = now() \
         WHERE run_record.revision < EXCLUDED.revision",
    )
    .bind(run_id)
    .bind(record.status)
    .bind(record.run_state)
    .bind(record.state)
    .bind(record.revision)
    .bind(jiff_sqlx::Timestamp::from(record.saved_at))
    .execute(conn)
    .await?;
    Ok(())
}

/// A run's state as `run_record` stores it.
#[derive(Debug, Clone, Copy)]
pub struct RecordRow<'a> {
    /// `following`, `paused` or `stopped`.
    pub status: &'a str,
    pub run_state: &'a str,
    pub state: &'a Value,
    pub revision: i64,
    pub saved_at: Timestamp,
}

/// One run's decision (rule B1).
#[derive(Debug, Clone)]
pub struct DecisionRow {
    pub decision_id: i64,
    pub run_id: Uuid,
    /// `message`, `timer`, `owner`, `start_up` or `match`.
    pub trigger: &'static str,
    pub alert_id: Option<Uuid>,
    pub held: &'static str,
    pub asked: String,
    pub action: &'static str,
    pub reason: &'static str,
    pub decided_at: Timestamp,
    pub latency_us: Option<i64>,
    pub trace_id: Uuid,
}

pub async fn write_decision(conn: &mut PgConnection, row: &DecisionRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO run_decision (decision_id, run_id, trigger, alert_id, held, asked, action, reason, decided_at, \
         latency_us, mode, trace_id) VALUES ($1, $2, $3::run_trigger, $4, $5, $6, $7, $8, $9, $10, 'paper', $11)",
    )
    .bind(row.decision_id)
    .bind(row.run_id)
    .bind(row.trigger)
    .bind(row.alert_id)
    .bind(row.held)
    .bind(&row.asked)
    .bind(row.action)
    .bind(row.reason)
    .bind(jiff_sqlx::Timestamp::from(row.decided_at))
    .bind(row.latency_us)
    .bind(row.trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// One change of a run (addendum D.1, D.2).
#[derive(Debug, Clone)]
pub struct EventRow {
    pub run_id: Uuid,
    pub decision_id: Option<i64>,
    pub at: Timestamp,
    pub event: &'static str,
    pub reason: Option<&'static str>,
    pub state_before: &'static str,
    pub state_after: &'static str,
    pub status_after: String,
    pub details: Value,
    pub trace_id: Uuid,
}

pub async fn write_event(conn: &mut PgConnection, row: &EventRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO run_event (run_id, decision_id, at, event, reason, state_before, state_after, status_after, \
         details, mode, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'paper', $10)",
    )
    .bind(row.run_id)
    .bind(row.decision_id)
    .bind(jiff_sqlx::Timestamp::from(row.at))
    .bind(row.event)
    .bind(row.reason)
    .bind(row.state_before)
    .bind(row.state_after)
    .bind(&row.status_after)
    .bind(&row.details)
    .bind(row.trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// What a step was to send and why (addendum D.1, D.4).
#[derive(Debug, Clone, Default)]
pub struct IntentRow {
    pub intent_id: Uuid,
    pub run_id: Uuid,
    pub decision_id: i64,
    pub operation: &'static str,
    pub step: &'static str,
    /// `placed`, `not_placed`, `margin_short` or `margin_not_checked`.
    pub outcome: &'static str,
    pub expiry: Option<Date>,
    pub expiry_reason: Option<&'static str>,
    pub spot: Option<Decimal>,
    pub strike: Option<Decimal>,
    pub strike_table: Option<Value>,
    pub margin_required: Option<Decimal>,
    pub margin_available: Option<Decimal>,
    pub margin_freed: Option<Decimal>,
    pub margin_detail: Option<String>,
    pub planned_orders: Value,
    pub created_at: Option<Timestamp>,
    pub trace_id: Uuid,
}

pub async fn write_intent(conn: &mut PgConnection, row: &IntentRow) -> Result<(), sqlx::Error> {
    let detail = row.margin_detail.as_ref().map(|detail| detail.chars().take(400).collect::<String>());
    sqlx::query(
        "INSERT INTO order_intent (intent_id, run_id, decision_id, operation, step, outcome, expiry, expiry_reason, \
         spot, strike, strike_table, margin_required, margin_available, margin_freed, margin_detail, planned_orders, \
         created_at, mode, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, round($9::numeric, 2), $10::numeric, $11, \
         round($12::numeric, 2), round($13::numeric, 2), round($14::numeric, 2), $15, $16, $17, 'paper', $18)",
    )
    .bind(row.intent_id)
    .bind(row.run_id)
    .bind(row.decision_id)
    .bind(row.operation)
    .bind(row.step)
    .bind(row.outcome)
    .bind(row.expiry.map(jiff_sqlx::Date::from))
    .bind(row.expiry_reason)
    .bind(row.spot.map(|value| value.to_string()))
    .bind(row.strike.map(|value| value.to_string()))
    .bind(&row.strike_table)
    .bind(row.margin_required.map(|value| value.to_string()))
    .bind(row.margin_available.map(|value| value.to_string()))
    .bind(row.margin_freed.map(|value| value.to_string()))
    .bind(detail)
    .bind(&row.planned_orders)
    .bind(jiff_sqlx::Timestamp::from(row.created_at.unwrap_or_else(Timestamp::now)))
    .bind(row.trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// What the app says when it stopped between a run's decision to trade on a message and that operation's first order
/// intent.
pub const STOPPED_BEFORE_SENDING: &str = "the app stopped before its orders were sent";

/// At start-up, before any preparation can be under way: a run's decision to trade on a message that has no order
/// intent sent nothing (an order is written only with its intent, rule C9), so it gets a `not_placed` intent saying the
/// app stopped first; its message's Result then says so instead of waiting for orders that never come (brief ALG-8 B7,
/// B8). Returns how many were written.
pub async fn mark_unsent_at_start_up(pool: &PgPool, now: Timestamp) -> Result<u64, sqlx::Error> {
    let written = sqlx::query(
        "INSERT INTO order_intent (intent_id, run_id, decision_id, operation, step, outcome, margin_detail, \
                                   created_at, mode, trace_id) \
         SELECT gen_random_uuid(), d.run_id, d.decision_id, d.action, \
                CASE WHEN d.action = 'square_off' THEN 'close_legs' ELSE 'open_legs' END, 'not_placed', $1, $2, \
                d.mode, d.trace_id \
         FROM run_decision d \
         WHERE d.trigger = 'message' AND d.action <> 'no_action' \
           AND NOT EXISTS (SELECT 1 FROM order_intent o WHERE o.decision_id = d.decision_id AND o.run_id = d.run_id)",
    )
    .bind(STOPPED_BEFORE_SENDING)
    .bind(jiff_sqlx::Timestamp::from(now))
    .execute(pool)
    .await?
    .rows_affected();
    Ok(written)
}

/// Why a paper order that was out when the app stopped is cancelled at the next start-up (rule G1).
pub const CANCELLED_AT_START_UP: &str = "app_stopped";

/// At start-up, before any order can be sent: a paper order with neither a fill nor a cancel was out when the app
/// stopped. Nothing can fill it any more (a paper order fills only while the app waits on it), so it is cancelled and
/// its chain ends there (addendum D.1); the run that sent it needs attention (rule G1). Returns how many there were.
pub async fn cancel_orders_out_at_start_up(pool: &PgPool, now: Timestamp) -> Result<u64, sqlx::Error> {
    let cancelled = sqlx::query(
        "INSERT INTO paper_cancel (order_id, at, reason) \
         SELECT o.order_id, $1, $2 FROM paper_order o \
          WHERE NOT EXISTS (SELECT 1 FROM paper_fill f WHERE f.order_id = o.order_id) \
            AND NOT EXISTS (SELECT 1 FROM paper_cancel c WHERE c.order_id = o.order_id)",
    )
    .bind(jiff_sqlx::Timestamp::from(now))
    .bind(CANCELLED_AT_START_UP)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(cancelled)
}

/// One match of a run's record with the paper ledger (rules G1, G2; addendum D.5).
#[derive(Debug, Clone)]
pub struct MatchRow {
    pub at: Timestamp,
    /// `start_up` or `minute`.
    pub kind: &'static str,
    pub run_id: Uuid,
    pub matched: bool,
    pub record_lines: i32,
    pub ledger_lines: i32,
    pub detail: Option<Value>,
    pub trace_id: Uuid,
}

pub async fn write_matches(conn: &mut PgConnection, rows: &[MatchRow]) -> Result<(), sqlx::Error> {
    for row in rows {
        sqlx::query(
            "INSERT INTO match_result (at, kind, run_id, matched, record_lines, ledger_lines, detail, mode, trace_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'paper', $8)",
        )
        .bind(jiff_sqlx::Timestamp::from(row.at))
        .bind(row.kind)
        .bind(row.run_id)
        .bind(row.matched)
        .bind(row.record_lines)
        .bind(row.ledger_lines)
        .bind(&row.detail)
        .bind(row.trace_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Rule E4 (PICK 20): a run's profit/loss since start at the close, or at the next start-up; one per run and day.
pub async fn write_snapshot(
    conn: &mut PgConnection,
    run_id: Uuid,
    trading_day: Date,
    since_start: Option<Decimal>,
    kind: &'static str,
    at: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO pnl_snapshot (run_id, trading_day, since_start, taken_at, kind) \
         VALUES ($1, $2, round($3::numeric, 2), $4, $5) ON CONFLICT (run_id, trading_day) DO NOTHING",
    )
    .bind(run_id)
    .bind(jiff_sqlx::Date::from(trading_day))
    .bind(since_start.map(|value| value.to_string()))
    .bind(jiff_sqlx::Timestamp::from(at))
    .bind(kind)
    .execute(conn)
    .await?;
    Ok(())
}

/// Each run's newest snapshot before `day` (its last close), and whether `day` already has one.
pub async fn snapshots(pool: &PgPool, day: Date) -> Result<HashMap<Uuid, Snapshots>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT run_id, trading_day, since_start::text AS since_start FROM pnl_snapshot \
         WHERE trading_day <= $1 ORDER BY run_id, trading_day DESC",
    )
    .bind(jiff_sqlx::Date::from(day))
    .fetch_all(pool)
    .await?;
    let mut by_run: HashMap<Uuid, Snapshots> = HashMap::new();
    for row in rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let trading_day = row.try_get::<jiff_sqlx::Date, _>("trading_day")?.to_jiff();
        let since_start = row.try_get::<Option<String>, _>("since_start")?.and_then(|text| text.parse().ok());
        let entry = by_run.entry(run_id).or_default();
        if trading_day == day {
            entry.today_taken = true;
        } else if entry.last_close.is_none() {
            entry.last_close = Some(Snapshot { trading_day, since_start });
        }
    }
    Ok(by_run)
}

/// A run's snapshots as the service needs them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Snapshots {
    pub last_close: Option<Snapshot>,
    pub today_taken: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub trading_day: Date,
    pub since_start: Option<Decimal>,
}

/// The Stop new orders switch as it stands (rule F5, PICK 28): the newest row, or allowed when there is none.
pub async fn read_switch(pool: &PgPool) -> Result<Switch, sqlx::Error> {
    let row = sqlx::query(
        "SELECT at, new_orders, hedge_buys_run, rolls_run FROM order_switch ORDER BY switch_id DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(Switch::default());
    };
    let at = row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff();
    if row.try_get::<String, _>("new_orders")? == "allowed" {
        return Ok(Switch { gate: OrderGate::Open, since: Some(at) });
    }
    let choice = |runs: Option<bool>| if runs.unwrap_or(false) { TimedAction::StillRuns } else { TimedAction::Stopped };
    let gate = OrderGate::NewOrdersStopped {
        hedge_buy: choice(row.try_get("hedge_buys_run")?),
        roll: choice(row.try_get("rolls_run")?),
    };
    Ok(Switch { gate, since: Some(at) })
}

/// The switch and since when it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch {
    pub gate: OrderGate,
    pub since: Option<Timestamp>,
}

impl Default for Switch {
    fn default() -> Self {
        Self { gate: OrderGate::Open, since: None }
    }
}

/// Writes a change of the switch with its audit entry (rule F5).
pub async fn write_switch(conn: &mut PgConnection, switch: Switch, entry: &AuditEntry) -> Result<(), sqlx::Error> {
    let (new_orders, hedge_buys_run, rolls_run) = match switch.gate {
        OrderGate::Open => ("allowed", None, None),
        OrderGate::NewOrdersStopped { hedge_buy, roll } => {
            ("stopped", Some(hedge_buy == TimedAction::StillRuns), Some(roll == TimedAction::StillRuns))
        }
    };
    sqlx::query(
        "INSERT INTO order_switch (at, new_orders, hedge_buys_run, rolls_run, trace_id) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(jiff_sqlx::Timestamp::from(switch.since.unwrap_or(entry.at)))
    .bind(new_orders)
    .bind(hedge_buys_run)
    .bind(rolls_run)
    .bind(entry.trace_id)
    .execute(&mut *conn)
    .await?;
    audit::record(conn, entry).await
}

/// The newest accepted message of an alert row received at or after `since` (rule A12: a run started while the market
/// is closed takes it as its first).
pub async fn newest_message(
    pool: &PgPool,
    alert_row_id: Uuid,
    since: Timestamp,
) -> Result<Option<StoredMessage>, sqlx::Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{MESSAGE_SELECT} WHERE alert_row_id = $1 AND received_at >= $2 ORDER BY candle_time DESC LIMIT 1"
    )))
    .bind(alert_row_id)
    .bind(jiff_sqlx::Timestamp::from(since))
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(message_of).transpose().map(Option::flatten)
}

/// The accepted messages received before `before` that have no decision of their own because the app stopped (rule
/// B7, K-2), oldest first. Messages received since `before` are in the decision worker's queue.
pub async fn undecided_messages(pool: &PgPool, before: Timestamp) -> Result<Vec<StoredMessage>, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{MESSAGE_SELECT} WHERE alert_row_id IS NOT NULL AND received_at < $1 AND NOT EXISTS \
         (SELECT 1 FROM decision d WHERE d.decision_id = alert.decision_id) ORDER BY received_at"
    )))
    .bind(jiff_sqlx::Timestamp::from(before))
    .fetch_all(pool)
    .await?;
    let mut messages = Vec::with_capacity(rows.len());
    for row in &rows {
        if let Some(message) = message_of(row)? {
            messages.push(message);
        }
    }
    Ok(messages)
}

/// Whether a newer message than `candle_time` was accepted for the alert row (rule B7: only the newest is decided).
pub async fn has_newer_message(pool: &PgPool, alert_row_id: Uuid, candle_time: Timestamp) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM alert WHERE alert_row_id = $1 AND candle_time > $2)")
        .bind(alert_row_id)
        .bind(jiff_sqlx::Timestamp::from(candle_time))
        .fetch_one(pool)
        .await
}

/// The candle length of the strategy an alert row belongs to (rule B7: whether a message is still on time).
pub async fn strategy_candle(pool: &PgPool, alert_row_id: Uuid) -> Result<Option<CandleLength>, sqlx::Error> {
    let minutes: Option<i32> = sqlx::query_scalar(
        "SELECT s.candle_minutes FROM strategy_alert a JOIN strategy s ON s.strategy_id = a.strategy_id \
         WHERE a.alert_row_id = $1",
    )
    .bind(alert_row_id)
    .fetch_optional(pool)
    .await?;
    Ok(minutes.and_then(|minutes| CandleLength::from_minutes(i64::from(minutes))))
}

/// The runs' own decisions on a message (action and reason), for a message whose runs decided before the app stopped
/// but whose own decision was not stored (rule B7): the runs are not asked again.
pub async fn run_decisions_on(pool: &PgPool, decision_id: i64) -> Result<Vec<(String, String)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT action, reason FROM run_decision WHERE decision_id = $1 AND trigger = 'message' \
         ORDER BY run_decision_id",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| Ok((row.try_get("action")?, row.try_get("reason")?))).collect()
}

const MESSAGE_SELECT: &str = "SELECT alert_id, decision_id, trace_id, alert_row_id, side::text AS side, side_since, \
    side_since_price::text AS side_since_price, candle_time, received_at FROM alert";

/// An accepted message as stored.
#[derive(Debug, Clone)]
pub struct StoredMessage {
    pub alert_id: Uuid,
    pub decision_id: i64,
    pub trace_id: Uuid,
    pub alert_row_id: Uuid,
    pub side: Side,
    pub side_since: Timestamp,
    pub side_since_price: Decimal,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
}

fn message_of(row: &PgRow) -> Result<Option<StoredMessage>, sqlx::Error> {
    let Some(alert_row_id) = row.try_get::<Option<Uuid>, _>("alert_row_id")? else {
        return Ok(None);
    };
    let Ok(side) = Side::parse(&row.try_get::<String, _>("side")?) else {
        return Ok(None);
    };
    let Some(side_since) = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("side_since")? else {
        return Ok(None);
    };
    let price = row.try_get::<Option<String>, _>("side_since_price")?.and_then(|text| text.parse::<Decimal>().ok());
    Ok(Some(StoredMessage {
        alert_id: row.try_get("alert_id")?,
        decision_id: row.try_get("decision_id")?,
        trace_id: row.try_get("trace_id")?,
        alert_row_id,
        side,
        side_since: side_since.to_jiff(),
        side_since_price: price.unwrap_or_default(),
        candle_time: row.try_get::<jiff_sqlx::Timestamp, _>("candle_time")?.to_jiff(),
        received_at: row.try_get::<jiff_sqlx::Timestamp, _>("received_at")?.to_jiff(),
    }))
}

/// A line of a run's event log (brief ALG-8 I1, I5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EventLine {
    pub at: Timestamp,
    pub decision_id: Option<i64>,
    /// What decided it (the run's decision with that number): `message`, `timer`, `owner`, `start_up` or `match`.
    pub trigger: Option<String>,
    pub event: String,
    pub reason: Option<String>,
    pub state_after: String,
    pub details: Value,
}

/// A run's newest events, newest first.
pub async fn read_events(pool: &PgPool, run_id: Uuid, limit: i64) -> Result<Vec<EventLine>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT e.at, e.decision_id, e.event, e.reason, e.state_after, e.details, (SELECT d.trigger::text FROM \
         run_decision d WHERE d.decision_id = e.decision_id AND d.run_id = e.run_id ORDER BY d.run_decision_id \
         LIMIT 1) AS trigger FROM run_event e WHERE e.run_id = $1 ORDER BY e.at DESC, e.event_id DESC LIMIT $2",
    )
    .bind(run_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(EventLine {
                at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
                decision_id: row.try_get("decision_id")?,
                trigger: row.try_get("trigger")?,
                event: row.try_get("event")?,
                reason: row.try_get("reason")?,
                state_after: row.try_get("state_after")?,
                details: row.try_get("details")?,
            })
        })
        .collect()
}

/// The margin the broker's calculator gave for the intent whose orders filled a contract last (Check positions takes
/// a position as the record with it, rule E8).
pub async fn margin_of_line(pool: &PgPool, run_id: Uuid, instrument_id: u64) -> Result<Option<Decimal>, sqlx::Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT i.margin_required::text FROM paper_fill f JOIN paper_order o ON o.order_id = f.order_id \
         JOIN order_intent i ON i.intent_id = o.intent_id WHERE f.run_id = $1 AND f.instrument_id = $2 \
         ORDER BY f.filled_at DESC LIMIT 1",
    )
    .bind(run_id)
    .bind(i64::try_from(instrument_id).unwrap_or(i64::MAX))
    .fetch_optional(pool)
    .await?
    .flatten();
    Ok(text.and_then(|text| text.parse().ok()))
}

/// What a new run needs to know about its strategy (rule A9): its name and candle length, whether it is retired, and
/// its alert row for the instrument, if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyFacts {
    pub name: String,
    pub candle_minutes: i64,
    /// The strategy's missing-signal times, a new run's defaults (rule A2).
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
    pub retired: bool,
    pub alert_row_id: Option<Uuid>,
}

/// The strategy and its alert row for the instrument; `None` when there is no such strategy.
pub async fn strategy_for_run(
    pool: &PgPool,
    strategy_id: Uuid,
    instrument: &InstrumentKey,
) -> Result<Option<StrategyFacts>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT s.name, s.candle_minutes, s.alert_after_secs, s.square_off_after_secs, s.retired_at IS NOT NULL AS \
         retired, (SELECT a.alert_row_id FROM \
         strategy_alert a WHERE a.strategy_id = s.strategy_id AND a.exchange = $2 AND a.instrument = $3 AND \
         a.removed_at IS NULL ORDER BY a.added_at DESC LIMIT 1) AS alert_row_id FROM strategy s WHERE s.strategy_id = $1",
    )
    .bind(strategy_id)
    .bind(instrument.exchange.as_str())
    .bind(&instrument.name)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(StrategyFacts {
        name: row.try_get("name")?,
        candle_minutes: row.try_get::<i32, _>("candle_minutes")?.into(),
        alert_after_secs: row.try_get::<i32, _>("alert_after_secs")?.into(),
        square_off_after_secs: row.try_get::<i32, _>("square_off_after_secs")?.into(),
        retired: row.try_get("retired")?,
        alert_row_id: row.try_get("alert_row_id")?,
    }))
}

/// What a change on another screen would take away from runs (rule J1).
#[derive(Debug, Clone, Copy)]
pub enum Using<'a> {
    Strategy(Uuid),
    AlertRow(Uuid),
    Instrument(&'a InstrumentKey),
    Account(Uuid),
}

/// The labels of the runs that are not stopped and use it, by run number (rule J1: the refusal names them).
pub async fn runs_using(pool: &PgPool, using: Using<'_>) -> Result<Vec<String>, sqlx::Error> {
    let base = "SELECT label FROM strategy_run WHERE stopped_at IS NULL AND";
    let query = match using {
        Using::Strategy(strategy_id) => {
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("{base} strategy_id = $1 ORDER BY run_number")))
                .bind(strategy_id)
        }
        Using::AlertRow(alert_row_id) => {
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("{base} alert_row_id = $1 ORDER BY run_number")))
                .bind(alert_row_id)
        }
        Using::Account(account_id) => {
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("{base} account_id = $1 ORDER BY run_number")))
                .bind(account_id)
        }
        Using::Instrument(instrument) => sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "{base} exchange = $1 AND instrument = $2 ORDER BY run_number"
        )))
        .bind(instrument.exchange.as_str())
        .bind(instrument.name.clone()),
    };
    query.fetch_all(pool).await
}

/// When the run's newest fill of a contract was made (Check positions takes a hedge with the day it was bought).
pub async fn last_fill_at(pool: &PgPool, run_id: Uuid, instrument_id: u64) -> Result<Option<Timestamp>, sqlx::Error> {
    let at: Option<jiff_sqlx::Timestamp> =
        sqlx::query_scalar("SELECT max(filled_at) FROM paper_fill WHERE run_id = $1 AND instrument_id = $2")
            .bind(run_id)
            .bind(i64::try_from(instrument_id).unwrap_or(i64::MAX))
            .fetch_one(pool)
            .await?;
    Ok(at.map(jiff_sqlx::Timestamp::to_jiff))
}

/// The audit entry of a change made by the owner or by the engine for a run.
pub fn run_audit(
    at: Timestamp,
    actor: audit::Actor,
    event: &'static str,
    decision_id: Option<i64>,
    trace_id: Uuid,
    details: Value,
) -> AuditEntry {
    AuditEntry { at, actor, event, mode: TradingMode::Paper, alert_id: None, decision_id, trace_id, details }
}
