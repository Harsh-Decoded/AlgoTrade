//! The Dashboard stub's data (brief ALG-3): today's receipts, newest first, with their decisions, the day's counts and
//! the connection health. "Today" is the IST market day (addendum C.8).

use jiff::Timestamp;
use serde::Serialize;
use sqlx::{PgPool, Row};

use crate::clock::start_of_market_day;
use crate::events::{DecisionSummary, Outcome, ReceiptRow};
use crate::health::Health;

/// The most receipts the snapshot lists; the Logs and alerts page (later) shows them all.
pub const ROW_LIMIT: i64 = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub accepted: i64,
    pub ignored: i64,
    pub rejected: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DashboardSnapshot {
    pub health: Health,
    pub receipts: Vec<ReceiptRow>,
    pub counts: Counts,
    /// Midnight IST of the day shown, so the UI can tell when the day turns.
    pub day_start: Timestamp,
    pub row_limit: i64,
}

pub async fn snapshot(pool: &PgPool, now: Timestamp, health: Health) -> Result<DashboardSnapshot, sqlx::Error> {
    let day_start = start_of_market_day(now);
    let since = jiff_sqlx::Timestamp::from(day_start);
    let rows = sqlx::query(
        "SELECT r.receipt_id, r.received_at, r.outcome::text AS outcome, r.reason, r.strategy, r.instrument, r.side, \
                r.candle_time, r.decision_id, r.handled_us, d.action::text AS action, d.reason AS decision_reason, \
                d.decided_at, d.latency_us \
         FROM alert_receipt r \
         LEFT JOIN decision d ON r.outcome = 'accepted' AND d.decision_id = r.decision_id \
         WHERE r.received_at >= $1 \
         ORDER BY r.received_at DESC, r.receipt_id DESC \
         LIMIT $2",
    )
    .bind(since)
    .bind(ROW_LIMIT)
    .fetch_all(pool)
    .await?;
    let receipts = rows.iter().map(receipt_from_row).collect::<Result<Vec<_>, _>>()?;

    let mut counts = Counts::default();
    let totals: Vec<(String, i64)> =
        sqlx::query_as("SELECT outcome::text, count(*) FROM alert_receipt WHERE received_at >= $1 GROUP BY outcome")
            .bind(since)
            .fetch_all(pool)
            .await?;
    for (outcome, count) in totals {
        match Outcome::parse(&outcome) {
            Some(Outcome::Accepted) => counts.accepted = count,
            Some(Outcome::Ignored) => counts.ignored = count,
            Some(Outcome::Rejected) => counts.rejected = count,
            None => {}
        }
    }
    Ok(DashboardSnapshot { health, receipts, counts, day_start, row_limit: ROW_LIMIT })
}

/// A receipt and its decision from a row that selects the columns of [`snapshot`]'s query.
pub(crate) fn receipt_from_row(row: &sqlx::postgres::PgRow) -> Result<ReceiptRow, sqlx::Error> {
    let outcome: String = row.try_get("outcome")?;
    let outcome = Outcome::parse(&outcome)
        .ok_or_else(|| sqlx::Error::Decode(format!("unknown receipt outcome {outcome}").into()))?;
    let decision = match row.try_get::<Option<String>, _>("action")? {
        Some(action) => Some(DecisionSummary {
            action,
            reason: row.try_get("decision_reason")?,
            decided_at: row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff(),
            latency_us: row.try_get("latency_us")?,
        }),
        None => None,
    };
    Ok(ReceiptRow {
        receipt_id: row.try_get("receipt_id")?,
        received_at: row.try_get::<jiff_sqlx::Timestamp, _>("received_at")?.to_jiff(),
        outcome,
        reason: row.try_get("reason")?,
        strategy: row.try_get("strategy")?,
        instrument: row.try_get("instrument")?,
        side: row.try_get("side")?,
        candle_time: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("candle_time")?.map(|t| t.to_jiff()),
        decision_id: row.try_get("decision_id")?,
        handled_us: row.try_get("handled_us")?,
        decision,
    })
}
