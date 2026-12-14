//! The intake and decision transactions. A request's records (receipt, alert, audit row) are written in one
//! transaction, so all of them exist or none does: an alert is never acknowledged without its audit row (decision
//! 0010, brief ALG-3 "audit write fails").

use domain::alert::{Alert, IgnoreReason, IntakeVerdict, intake_verdict};
use domain::decision::Decision;
use jiff::Timestamp;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::body::{Claimed, ReadBody};
use super::decisions::DecisionJob;
use super::intake::Arrival;
use crate::audit::{self, Actor, AuditEntry};
use crate::events::{DecisionSummary, Outcome, ReceiptRow};
use crate::platform::config::TradingMode;

/// What one receipt row records.
struct ReceiptFacts<'a> {
    outcome: Outcome,
    reason: &'a str,
    claimed: &'a Claimed,
    body: &'a str,
    alert_id: Option<Uuid>,
    decision_id: Option<i64>,
}

async fn insert_receipt(
    conn: &mut PgConnection,
    arrival: &Arrival,
    facts: ReceiptFacts<'_>,
) -> Result<ReceiptRow, sqlx::Error> {
    let receipt_id = Uuid::now_v7();
    let handled_us = arrival.elapsed_us();
    sqlx::query(
        "INSERT INTO alert_receipt (receipt_id, received_at, outcome, reason, strategy, instrument, side, candle_time, \
         body, remote_addr, handled_us, alert_id, decision_id, trace_id) \
         VALUES ($1, $2, $3::receipt_outcome, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(receipt_id)
    .bind(jiff_sqlx::Timestamp::from(arrival.received_at))
    .bind(facts.outcome.as_str())
    .bind(facts.reason)
    .bind(facts.claimed.strategy.as_deref())
    .bind(facts.claimed.instrument.as_deref())
    .bind(facts.claimed.side.as_deref())
    .bind(facts.claimed.candle_time.map(jiff_sqlx::Timestamp::from))
    .bind(facts.body)
    .bind(&arrival.remote_addr)
    .bind(handled_us)
    .bind(facts.alert_id)
    .bind(facts.decision_id)
    .bind(arrival.trace_id)
    .execute(&mut *conn)
    .await?;
    Ok(ReceiptRow {
        receipt_id,
        received_at: arrival.received_at,
        outcome: facts.outcome,
        reason: facts.reason.to_owned(),
        strategy: facts.claimed.strategy.clone(),
        instrument: facts.claimed.instrument.clone(),
        side: facts.claimed.side.clone(),
        candle_time: facts.claimed.candle_time,
        decision_id: facts.decision_id,
        handled_us,
        decision: None,
    })
}

/// The stored outcome of an alert whose fields and secret were good.
#[derive(Debug)]
pub(super) enum Checked {
    Accepted { row: ReceiptRow, alert_id: Uuid, decision_id: i64 },
    Ignored { row: ReceiptRow, reason: IgnoreReason },
}

/// Applies rule C.4 and stores the outcome. An advisory lock per strategy and instrument makes concurrent alerts for
/// the same pair take turns, so "newest candle" is decided on a stable view.
pub(super) async fn record_checked(
    pool: &PgPool,
    alert: &Alert,
    read: &ReadBody,
    arrival: &Arrival,
    mode: TradingMode,
) -> Result<Checked, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("alert:{}/{}", alert.strategy, alert.instrument))
        .execute(&mut *tx)
        .await?;
    let candle = jiff_sqlx::Timestamp::from(alert.candle_time);
    let existing: Option<(Uuid, i64)> = sqlx::query_as(
        "SELECT alert_id, decision_id FROM alert WHERE strategy = $1 AND instrument = $2 AND candle_time = $3",
    )
    .bind(alert.strategy.as_str())
    .bind(alert.instrument.as_str())
    .bind(candle)
    .fetch_optional(&mut *tx)
    .await?;
    let latest: Option<jiff_sqlx::Timestamp> =
        sqlx::query_scalar("SELECT max(candle_time) FROM alert WHERE strategy = $1 AND instrument = $2")
            .bind(alert.strategy.as_str())
            .bind(alert.instrument.as_str())
            .fetch_one(&mut *tx)
            .await?;

    let details = json!({
        "strategy": alert.strategy.as_str(),
        "instrument": alert.instrument.as_str(),
        "side": alert.side.as_str(),
        "candle_time": alert.candle_time,
        "remote_addr": arrival.remote_addr,
    });
    let checked = match intake_verdict(existing.is_some(), latest.map(|t| t.to_jiff()), alert.candle_time) {
        IntakeVerdict::Accept => {
            let decision_id: i64 = sqlx::query_scalar("SELECT nextval('decision_id_seq')").fetch_one(&mut *tx).await?;
            let alert_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO alert (alert_id, decision_id, strategy, instrument, side, candle_time, received_at, payload, \
                 trace_id) VALUES ($1, $2, $3, $4, $5::alert_side, $6, $7, $8, $9)",
            )
            .bind(alert_id)
            .bind(decision_id)
            .bind(alert.strategy.as_str())
            .bind(alert.instrument.as_str())
            .bind(alert.side.as_str())
            .bind(candle)
            .bind(jiff_sqlx::Timestamp::from(arrival.received_at))
            .bind(read.redacted.clone().unwrap_or_default())
            .bind(arrival.trace_id)
            .execute(&mut *tx)
            .await?;
            let facts = ReceiptFacts {
                outcome: Outcome::Accepted,
                reason: "accepted",
                claimed: &read.claimed,
                body: &read.stored,
                alert_id: Some(alert_id),
                decision_id: Some(decision_id),
            };
            let row = insert_receipt(&mut tx, arrival, facts).await?;
            let entry = audit_entry(arrival, mode, "alert.received", Some(alert_id), Some(decision_id), details);
            audit::record(&mut tx, &entry).await?;
            Checked::Accepted { row, alert_id, decision_id }
        }
        IntakeVerdict::Ignore(reason) => {
            // A duplicate points at the alert it repeats; an older candle points at nothing.
            let (alert_id, decision_id) = match (reason, existing) {
                (IgnoreReason::Duplicate, Some((alert_id, decision_id))) => (Some(alert_id), Some(decision_id)),
                _ => (None, None),
            };
            let facts = ReceiptFacts {
                outcome: Outcome::Ignored,
                reason: reason.as_str(),
                claimed: &read.claimed,
                body: &read.stored,
                alert_id,
                decision_id,
            };
            let row = insert_receipt(&mut tx, arrival, facts).await?;
            let event = match reason {
                IgnoreReason::Duplicate => "alert.duplicate",
                IgnoreReason::OlderCandle => "alert.older_candle",
            };
            audit::record(&mut tx, &audit_entry(arrival, mode, event, alert_id, decision_id, details)).await?;
            Checked::Ignored { row, reason }
        }
    };
    tx.commit().await?;
    Ok(checked)
}

/// Stores a rejected request: its receipt and an `alert.rejected` audit row.
pub(super) async fn record_rejection(
    pool: &PgPool,
    reason: &str,
    claimed: &Claimed,
    body: &str,
    arrival: &Arrival,
    mode: TradingMode,
) -> Result<ReceiptRow, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let facts = ReceiptFacts { outcome: Outcome::Rejected, reason, claimed, body, alert_id: None, decision_id: None };
    let row = insert_receipt(&mut tx, arrival, facts).await?;
    let details = json!({
        "reason": reason,
        "strategy": claimed.strategy,
        "instrument": claimed.instrument,
        "remote_addr": arrival.remote_addr,
    });
    audit::record(&mut tx, &audit_entry(arrival, mode, "alert.rejected", None, None, details)).await?;
    tx.commit().await?;
    Ok(row)
}

fn audit_entry(
    arrival: &Arrival,
    mode: TradingMode,
    event: &'static str,
    alert_id: Option<Uuid>,
    decision_id: Option<i64>,
    details: serde_json::Value,
) -> AuditEntry {
    AuditEntry {
        at: arrival.received_at,
        actor: Actor::Tradingview,
        event,
        mode,
        alert_id,
        decision_id,
        trace_id: arrival.trace_id,
        details,
    }
}

/// Stores a decision with its `decision.recorded` audit row. Returns `None` when this alert already has a decision,
/// so a repeated job changes nothing (standard 4.17).
pub(super) async fn record_decision(
    pool: &PgPool,
    job: &DecisionJob,
    decision: Decision,
    decided_at: Timestamp,
    latency_us: i64,
    mode: TradingMode,
) -> Result<Option<DecisionSummary>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO decision (decision_id, alert_id, action, reason, decided_at, latency_us, trace_id) \
         VALUES ($1, $2, $3::decision_action, $4, $5, $6, $7) ON CONFLICT (decision_id) DO NOTHING",
    )
    .bind(job.decision_id)
    .bind(job.alert_id)
    .bind(decision.action())
    .bind(decision.reason())
    .bind(jiff_sqlx::Timestamp::from(decided_at))
    .bind(latency_us)
    .bind(job.trace_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !inserted {
        tx.rollback().await?;
        return Ok(None);
    }
    let entry = AuditEntry {
        at: decided_at,
        actor: Actor::System,
        event: "decision.recorded",
        mode,
        alert_id: Some(job.alert_id),
        decision_id: Some(job.decision_id),
        trace_id: job.trace_id,
        details: json!({ "action": decision.action(), "reason": decision.reason(), "latency_us": latency_us }),
    };
    audit::record(&mut tx, &entry).await?;
    tx.commit().await?;
    Ok(Some(DecisionSummary {
        action: decision.action().to_owned(),
        reason: decision.reason().to_owned(),
        decided_at,
        latency_us,
    }))
}
