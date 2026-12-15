//! The picked instruments (rules I1 and I2): kept in the database, oldest pick first, each pick and unpick audited in
//! the same transaction (decision 0010).

use jiff::Timestamp;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use domain::instruments::{Exchange, InstrumentKey};

use crate::audit::{self, Actor, AuditEntry};
use crate::platform::config::TradingMode;

/// A picked instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub pick_id: Uuid,
    pub key: InstrumentKey,
    pub picked_at: Timestamp,
}

/// The picked instruments, oldest pick first (the order decides which one stops streaming first, rule P5).
pub async fn load_picks(pool: &PgPool) -> Result<Vec<Pick>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT pick_id, exchange, name, picked_at FROM instrument_pick WHERE unpicked_at IS NULL \
         ORDER BY picked_at, pick_id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            let exchange = read_exchange(&row.try_get::<String, _>("exchange")?)?;
            Ok(Pick {
                pick_id: row.try_get("pick_id")?,
                key: InstrumentKey::new(exchange, row.try_get::<String, _>("name")?),
                picked_at: row.try_get::<jiff_sqlx::Timestamp, _>("picked_at")?.to_jiff(),
            })
        })
        .collect()
}

/// Records a pick with its audit entry.
pub async fn add_pick(
    pool: &PgPool,
    key: &InstrumentKey,
    at: Timestamp,
    mode: TradingMode,
    trace_id: Uuid,
) -> Result<Pick, sqlx::Error> {
    let pick = Pick { pick_id: Uuid::now_v7(), key: key.clone(), picked_at: at };
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT INTO instrument_pick (pick_id, exchange, name, picked_at) VALUES ($1, $2, $3, $4)")
        .bind(pick.pick_id)
        .bind(key.exchange.as_str())
        .bind(&key.name)
        .bind(jiff_sqlx::Timestamp::from(at))
        .execute(&mut *tx)
        .await?;
    let entry = AuditEntry {
        at,
        actor: Actor::Operator,
        event: "instrument.picked",
        mode,
        alert_id: None,
        decision_id: None,
        trace_id,
        details: json!({ "exchange": key.exchange.as_str(), "name": key.name, "pick_id": pick.pick_id }),
    };
    audit::record(&mut tx, &entry).await?;
    tx.commit().await?;
    Ok(pick)
}

/// Records an unpick with its audit entry. False when the instrument was not picked.
pub async fn end_pick(
    pool: &PgPool,
    key: &InstrumentKey,
    at: Timestamp,
    mode: TradingMode,
    trace_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let ended: Option<Uuid> = sqlx::query_scalar(
        "UPDATE instrument_pick SET unpicked_at = $3, updated_at = now() \
         WHERE exchange = $1 AND name = $2 AND unpicked_at IS NULL RETURNING pick_id",
    )
    .bind(key.exchange.as_str())
    .bind(&key.name)
    .bind(jiff_sqlx::Timestamp::from(at))
    .fetch_optional(&mut *tx)
    .await?;
    let Some(pick_id) = ended else {
        return Ok(false);
    };
    let entry = AuditEntry {
        at,
        actor: Actor::Operator,
        event: "instrument.unpicked",
        mode,
        alert_id: None,
        decision_id: None,
        trace_id,
        details: json!({ "exchange": key.exchange.as_str(), "name": key.name, "pick_id": pick_id }),
    };
    audit::record(&mut tx, &entry).await?;
    tx.commit().await?;
    Ok(true)
}

/// The stored exchange name; the table's check allows only "NSE" and "BSE".
pub(crate) fn read_exchange(text: &str) -> Result<Exchange, sqlx::Error> {
    Exchange::parse(text).ok_or_else(|| sqlx::Error::Decode(format!("unknown exchange {text:?}").into()))
}
