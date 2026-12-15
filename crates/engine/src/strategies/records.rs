//! What strategies keep in the database (brief ALG-7 rules A1-A13, D1-D5, E1-E4): the strategies without their secret
//! codes, their alert rows and script copies. Every change is audited in the same transaction (decision 0010, addendum
//! D.3). What the Strategies screen reads about their messages is in [`super::activity`].

use jiff::Timestamp;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use domain::code::Code;
use domain::instruments::Exchange;
use domain::side::Side;
use domain::strategy::{CandleLength, Preset, ScriptValue, ScriptVersion, Sides, StrategyName};
use domain::watch::WatchSettings;

use crate::audit::{self, Actor, AuditEntry};
use crate::platform::config::TradingMode;

/// A strategy as the database keeps it (never its secret code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyRow {
    pub strategy_id: Uuid,
    pub name: StrategyName,
    pub preset: Preset,
    pub candle: CandleLength,
    pub sides: Sides,
    pub watch: WatchSettings,
    pub development: bool,
    pub added_at: Timestamp,
    pub retired_at: Option<Timestamp>,
}

impl StrategyRow {
    /// The fields an audit entry shows (never the secret code).
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name.as_str(),
            "preset": self.preset.as_str(),
            "candle_minutes": self.candle.minutes(),
            "sides": self.sides.list().iter().map(|side| side.as_str()).collect::<Vec<_>>(),
            "alert_after_secs": self.watch.alert_after.as_secs(),
            "square_off_after_secs": self.watch.square_off_after.as_secs(),
            "development": self.development,
            "retired": self.retired_at.is_some(),
        })
    }
}

/// An alert row (rule D1): one strategy's TradingView alert for one instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertRow {
    pub alert_row_id: Uuid,
    pub strategy_id: Uuid,
    pub exchange: Exchange,
    /// The instrument list's name, such as "M&M".
    pub instrument: String,
    /// What the messages carry (rule D2), such as "M_M".
    pub name_in_messages: Code,
    pub added_at: Timestamp,
}

impl AlertRow {
    pub fn describe(&self) -> Value {
        json!({
            "alert_row_id": self.alert_row_id,
            "exchange": self.exchange.as_str(),
            "instrument": self.instrument,
            "name_in_messages": self.name_in_messages.as_str(),
        })
    }
}

/// A script copy without its text (rule E3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRow {
    pub script_id: Uuid,
    pub strategy_id: Uuid,
    pub version: ScriptVersion,
    pub file_name: Option<String>,
    pub values: Vec<ScriptValue>,
    pub bytes: i64,
    pub added_at: Timestamp,
}

/// Every strategy, oldest first. A row that no longer reads (a value outside today's rules) is left out and logged.
pub async fn load_strategies(pool: &PgPool) -> Result<Vec<StrategyRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT strategy_id, name, preset, candle_minutes, sends_long, sends_short, sends_flat, alert_after_secs, \
                square_off_after_secs, development, added_at, retired_at \
           FROM strategy ORDER BY added_at, strategy_id",
    )
    .fetch_all(pool)
    .await?;
    let mut strategies = Vec::new();
    for row in rows {
        let strategy_id: Uuid = row.try_get("strategy_id")?;
        match read_strategy(&row) {
            Some(strategy) => strategies.push(strategy),
            None => {
                tracing::error!(event = "strategy.unreadable", strategy_id = %strategy_id, "A strategy row could not be read; it is left out");
            }
        }
    }
    Ok(strategies)
}

fn read_strategy(row: &PgRow) -> Option<StrategyRow> {
    let secs = |name: &str| row.try_get::<i32, _>(name).ok().map(|secs| jiff::SignedDuration::from_secs(secs.into()));
    let sides =
        Sides::new(row.try_get("sends_long").ok()?, row.try_get("sends_short").ok()?, row.try_get("sends_flat").ok()?)
            .ok()?;
    Some(StrategyRow {
        strategy_id: row.try_get("strategy_id").ok()?,
        name: StrategyName::parse(&row.try_get::<String, _>("name").ok()?).ok()?,
        preset: Preset::parse(&row.try_get::<String, _>("preset").ok()?)?,
        candle: CandleLength::from_minutes(row.try_get::<i32, _>("candle_minutes").ok()?.into())?,
        sides,
        watch: WatchSettings {
            alert_after: secs("alert_after_secs")?,
            square_off_after: secs("square_off_after_secs")?,
        },
        development: row.try_get("development").ok()?,
        added_at: row.try_get::<jiff_sqlx::Timestamp, _>("added_at").ok()?.to_jiff(),
        retired_at: row
            .try_get::<Option<jiff_sqlx::Timestamp>, _>("retired_at")
            .ok()?
            .map(jiff_sqlx::Timestamp::to_jiff),
    })
}

/// The strategy named `name`, whatever its letter case (rule A6: names stay taken by retired strategies too).
pub async fn find_by_name(pool: &PgPool, name: &StrategyName) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT strategy_id FROM strategy WHERE upper(name) = $1")
        .bind(name.key())
        .fetch_optional(pool)
        .await
}

/// Every alert row in use (not removed), oldest first.
pub async fn load_rows(pool: &PgPool) -> Result<Vec<AlertRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT alert_row_id, strategy_id, exchange, instrument, name_in_messages, added_at FROM strategy_alert \
          WHERE removed_at IS NULL ORDER BY added_at, alert_row_id",
    )
    .fetch_all(pool)
    .await?;
    let mut alert_rows = Vec::new();
    for row in rows {
        let alert_row_id: Uuid = row.try_get("alert_row_id")?;
        let read = || -> Option<AlertRow> {
            Some(AlertRow {
                alert_row_id,
                strategy_id: row.try_get("strategy_id").ok()?,
                exchange: Exchange::parse(&row.try_get::<String, _>("exchange").ok()?)?,
                instrument: row.try_get("instrument").ok()?,
                name_in_messages: Code::parse(&row.try_get::<String, _>("name_in_messages").ok()?).ok()?,
                added_at: row.try_get::<jiff_sqlx::Timestamp, _>("added_at").ok()?.to_jiff(),
            })
        };
        match read() {
            Some(alert_row) => alert_rows.push(alert_row),
            None => {
                tracing::error!(event = "strategy_alert.unreadable", alert_row_id = %alert_row_id, "An alert row could not be read; it is left out");
            }
        }
    }
    Ok(alert_rows)
}

/// Every script copy without its text, newest first.
pub async fn load_scripts(pool: &PgPool) -> Result<Vec<ScriptRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT script_id, strategy_id, version_label, file_name, script_values, \
                octet_length(script_text)::bigint AS bytes, added_at \
           FROM strategy_script ORDER BY added_at DESC, script_id DESC",
    )
    .fetch_all(pool)
    .await?;
    rows.iter().filter_map(read_script).map(Ok).collect()
}

fn read_script(row: &PgRow) -> Option<ScriptRow> {
    let values: Value = row.try_get("script_values").ok()?;
    let values = values
        .as_array()?
        .iter()
        .filter_map(|value| {
            Some(ScriptValue {
                name: value.get("name")?.as_str()?.to_owned(),
                value: value.get("value")?.as_str()?.to_owned(),
            })
        })
        .collect();
    Some(ScriptRow {
        script_id: row.try_get("script_id").ok()?,
        strategy_id: row.try_get("strategy_id").ok()?,
        version: ScriptVersion::parse(&row.try_get::<String, _>("version_label").ok()?).ok()?,
        file_name: row.try_get("file_name").ok()?,
        values,
        bytes: row.try_get("bytes").ok()?,
        added_at: row.try_get::<jiff_sqlx::Timestamp, _>("added_at").ok()?.to_jiff(),
    })
}

/// One script copy with its text (View, rule E3).
pub async fn load_script(pool: &PgPool, script_id: Uuid) -> Result<Option<(ScriptRow, String)>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT script_id, strategy_id, version_label, file_name, script_values, \
                octet_length(script_text)::bigint AS bytes, added_at, script_text \
           FROM strategy_script WHERE script_id = $1",
    )
    .bind(script_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|row| Some((read_script(&row)?, row.try_get::<String, _>("script_text").ok()?))))
}

/// Who and why, for the audit entries of one change.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub at: Timestamp,
    pub actor: Actor,
    pub mode: TradingMode,
    pub trace_id: Uuid,
}

impl Change {
    fn entry(&self, event: &'static str, details: Value) -> AuditEntry {
        AuditEntry {
            at: self.at,
            actor: self.actor,
            event,
            mode: self.mode,
            alert_id: None,
            decision_id: None,
            trace_id: self.trace_id,
            details,
        }
    }
}

/// One audit entry to write with a change: its event name and details (always with the strategy's id and name).
pub type Audit = (&'static str, Value);

async fn write_audits(conn: &mut PgConnection, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    for (event, details) in audits {
        audit::record(conn, &change.entry(event, details.clone())).await?;
    }
    Ok(())
}

/// A new strategy (rules A5-A10), with any alert rows it starts with (the DEMO strategy's NIFTY row, rule A13).
pub async fn insert_strategy(
    pool: &PgPool,
    strategy: &StrategyRow,
    rows: &[AlertRow],
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO strategy (strategy_id, name, preset, candle_minutes, sends_long, sends_short, sends_flat, \
         alert_after_secs, square_off_after_secs, development, added_at, retired_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $11, $11)",
    )
    .bind(strategy.strategy_id)
    .bind(strategy.name.as_str())
    .bind(strategy.preset.as_str())
    .bind(minutes(strategy.candle))
    .bind(strategy.sides.sends(Side::Long))
    .bind(strategy.sides.sends(Side::Short))
    .bind(strategy.sides.sends(Side::Flat))
    .bind(secs(strategy.watch.alert_after))
    .bind(secs(strategy.watch.square_off_after))
    .bind(strategy.development)
    .bind(jiff_sqlx::Timestamp::from(strategy.added_at))
    .bind(strategy.retired_at.map(jiff_sqlx::Timestamp::from))
    .execute(&mut *tx)
    .await?;
    for row in rows {
        insert_row(&mut tx, row).await?;
    }
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// A strategy's new settings: candle length, sides, missing-signal times, retired or not (rules A7-A9, A11).
pub async fn update_strategy(
    pool: &PgPool,
    strategy: &StrategyRow,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE strategy SET candle_minutes = $2, sends_long = $3, sends_short = $4, sends_flat = $5, \
         alert_after_secs = $6, square_off_after_secs = $7, retired_at = $8, updated_at = $9 \
         WHERE strategy_id = $1 AND NOT development",
    )
    .bind(strategy.strategy_id)
    .bind(minutes(strategy.candle))
    .bind(strategy.sides.sends(Side::Long))
    .bind(strategy.sides.sends(Side::Short))
    .bind(strategy.sides.sends(Side::Flat))
    .bind(secs(strategy.watch.alert_after))
    .bind(secs(strategy.watch.square_off_after))
    .bind(strategy.retired_at.map(jiff_sqlx::Timestamp::from))
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Audit entries that go with no database change of their own: a new secret code, kept in the key store (rule A10).
pub async fn audit_only(pool: &PgPool, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    write_audits(&mut conn, change, audits).await
}

async fn insert_row(conn: &mut PgConnection, row: &AlertRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO strategy_alert (alert_row_id, strategy_id, exchange, instrument, name_in_messages, added_at, \
         created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $6, $6)",
    )
    .bind(row.alert_row_id)
    .bind(row.strategy_id)
    .bind(row.exchange.as_str())
    .bind(&row.instrument)
    .bind(row.name_in_messages.as_str())
    .bind(jiff_sqlx::Timestamp::from(row.added_at))
    .execute(conn)
    .await
    .map(drop)
}

/// A new alert row (rule D2). A strategy that already has a row with the same name in messages fails with the
/// database's unique violation.
pub async fn add_row(pool: &PgPool, row: &AlertRow, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    insert_row(&mut tx, row).await?;
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Removes an alert row (rule D5): it keeps its records and the time of removal.
pub async fn remove_row(
    pool: &PgPool,
    alert_row_id: Uuid,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE strategy_alert SET removed_at = $2, updated_at = $2 WHERE alert_row_id = $1 AND removed_at IS NULL",
    )
    .bind(alert_row_id)
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Keeps a script copy (rule E3): never changed afterwards.
pub async fn insert_script(
    pool: &PgPool,
    script: &ScriptRow,
    text: &str,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let values: Vec<Value> =
        script.values.iter().map(|value| json!({ "name": value.name, "value": value.value })).collect();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO strategy_script (script_id, strategy_id, version_label, script_text, file_name, script_values, \
         added_at, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(script.script_id)
    .bind(script.strategy_id)
    .bind(script.version.as_str())
    .bind(text)
    .bind(script.file_name.as_deref())
    .bind(Value::Array(values))
    .bind(jiff_sqlx::Timestamp::from(script.added_at))
    .bind(change.trace_id)
    .execute(&mut *tx)
    .await?;
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

fn minutes(candle: CandleLength) -> i32 {
    i32::try_from(candle.minutes()).unwrap_or(i32::MAX)
}

fn secs(duration: jiff::SignedDuration) -> i32 {
    i32::try_from(duration.as_secs()).unwrap_or(i32::MAX)
}

/// Whether a database error is a unique violation (a name or row already taken).
pub fn is_unique_violation(error: &sqlx::Error) -> bool {
    error.as_database_error().is_some_and(|e| e.code().as_deref() == Some("23505"))
}
