//! The intake and decision transactions. A request's records (receipt, alert, audit row) are written in one
//! transaction, so all of them exist or none does: an alert is never acknowledged without its audit row (decision
//! 0010, brief ALG-3 "audit write fails"; brief ALG-7 rule C1: every request is recorded with its outcome).

use domain::alert::{Alert, IgnoreReason, IntakeVerdict, intake_verdict};
use domain::code::Code;
use domain::decision::Decision;
use jiff::Timestamp;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::body::{Claimed, ReadBody};
use super::intake::{Arrival, ignored_event};
use super::strategies::BookEntry;
use crate::audit::{self, Actor, AuditEntry};
use crate::clock::start_of_market_day;
use crate::dashboard::run_decision_lines;
use crate::events::{DecisionSummary, Outcome, ReceiptRow};
use crate::platform::config::TradingMode;
use crate::runs::MessageFacts;

/// The strategy and alert row a request claimed (rule C1), so the Strategies screen counts it on its row. Both are
/// empty when the claimed name is no strategy's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Attribution {
    pub strategy_id: Option<Uuid>,
    pub alert_row_id: Option<Uuid>,
}

/// A message whose fields and secret code were good: its alert, its strategy as the book had it, and the alert row
/// it came through (rule D1), when the strategy has one for its instrument.
#[derive(Debug, Clone, Copy)]
pub(super) struct Message<'a> {
    pub alert: &'a Alert,
    pub strategy: &'a BookEntry,
    pub alert_row_id: Option<Uuid>,
}

impl Message<'_> {
    fn attribution(&self) -> Attribution {
        Attribution { strategy_id: Some(self.strategy.strategy_id), alert_row_id: self.alert_row_id }
    }

    /// What an audit entry keeps of the message (never the secret code).
    fn details(&self, remote_addr: &str) -> serde_json::Value {
        let alert = self.alert;
        json!({
            "strategy": self.strategy.name.as_str(),
            "strategy_id": self.strategy.strategy_id,
            "instrument": alert.instrument.as_str(),
            "side": alert.side.as_str(),
            "candle_time": alert.candle_time,
            "script_version": alert.script_version.as_str(),
            "remote_addr": remote_addr,
        })
    }
}

/// What one receipt row records.
struct ReceiptFacts<'a> {
    outcome: Outcome,
    reason: &'a str,
    claimed: &'a Claimed,
    body: &'a str,
    alert_id: Option<Uuid>,
    decision_id: Option<i64>,
    attribution: Attribution,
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
         body, remote_addr, handled_us, alert_id, decision_id, trace_id, strategy_id, alert_row_id) \
         VALUES ($1, $2, $3::receipt_outcome, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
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
    .bind(facts.attribution.strategy_id)
    .bind(facts.attribution.alert_row_id)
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

/// The stored outcome of a message that passed rules C2-C7.
#[derive(Debug)]
pub(super) enum Checked {
    Accepted { row: ReceiptRow, alert_id: Uuid, decision_id: i64 },
    Ignored { row: ReceiptRow, reason: IgnoreReason },
}

/// Applies rule C8 and stores the outcome (C9). An advisory lock per strategy and instrument makes concurrent alerts
/// for the same pair take turns, so "newest candle" is decided on a stable view. The alert keeps the strategy's name
/// as saved, whatever letter case the message used.
pub(super) async fn record_checked(
    pool: &PgPool,
    message: &Message<'_>,
    read: &ReadBody,
    arrival: &Arrival,
    mode: TradingMode,
) -> Result<Checked, sqlx::Error> {
    let (alert, strategy) = (message.alert, message.strategy);
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("alert:{}/{}", strategy.strategy_id, alert.instrument))
        .execute(&mut *tx)
        .await?;
    let candle = jiff_sqlx::Timestamp::from(alert.candle_time);
    let existing: Option<(Uuid, i64)> = sqlx::query_as(
        "SELECT alert_id, decision_id FROM alert WHERE strategy = $1 AND instrument = $2 AND candle_time = $3",
    )
    .bind(strategy.name.as_str())
    .bind(alert.instrument.as_str())
    .bind(candle)
    .fetch_optional(&mut *tx)
    .await?;
    let latest: Option<jiff_sqlx::Timestamp> =
        sqlx::query_scalar("SELECT max(candle_time) FROM alert WHERE strategy = $1 AND instrument = $2")
            .bind(strategy.name.as_str())
            .bind(alert.instrument.as_str())
            .fetch_one(&mut *tx)
            .await?;

    let details = message.details(&arrival.remote_addr);
    let checked = match intake_verdict(existing.is_some(), latest.map(|t| t.to_jiff()), alert.candle_time) {
        IntakeVerdict::Accept => {
            let decision_id: i64 = sqlx::query_scalar("SELECT nextval('decision_id_seq')").fetch_one(&mut *tx).await?;
            let alert_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO alert (alert_id, decision_id, strategy, instrument, side, candle_time, received_at, payload, \
                 trace_id, strategy_id, alert_row_id, previous_side, side_since, side_since_price, script_version) \
                 VALUES ($1, $2, $3, $4, $5::alert_side, $6, $7, $8, $9, $10, $11, $12::alert_side, $13, $14::numeric, $15)",
            )
            .bind(alert_id)
            .bind(decision_id)
            .bind(strategy.name.as_str())
            .bind(alert.instrument.as_str())
            .bind(alert.side.as_str())
            .bind(candle)
            .bind(jiff_sqlx::Timestamp::from(arrival.received_at))
            .bind(read.redacted.clone().unwrap_or_default())
            .bind(arrival.trace_id)
            .bind(strategy.strategy_id)
            .bind(message.alert_row_id)
            .bind(alert.previous_side.as_str())
            .bind(jiff_sqlx::Timestamp::from(alert.side_since))
            .bind(alert.side_since_price.to_string())
            .bind(alert.script_version.as_str())
            .execute(&mut *tx)
            .await?;
            let facts = ReceiptFacts {
                outcome: Outcome::Accepted,
                reason: "accepted",
                claimed: &read.claimed,
                body: &read.stored,
                alert_id: Some(alert_id),
                decision_id: Some(decision_id),
                attribution: message.attribution(),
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
                attribution: message.attribution(),
            };
            let row = insert_receipt(&mut tx, arrival, facts).await?;
            let event = ignored_event(reason);
            audit::record(&mut tx, &audit_entry(arrival, mode, event, alert_id, decision_id, details)).await?;
            Checked::Ignored { row, reason }
        }
    };
    tx.commit().await?;
    Ok(checked)
}

/// Stores a message ignored by rules C5-C7 (not on the strategy's candles, candle not finished, late): its receipt and
/// audit row. It never becomes an alert, so the same-candle rule does not look at it.
pub(super) async fn record_ignored(
    pool: &PgPool,
    message: &Message<'_>,
    reason: IgnoreReason,
    read: &ReadBody,
    arrival: &Arrival,
    mode: TradingMode,
) -> Result<ReceiptRow, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let facts = ReceiptFacts {
        outcome: Outcome::Ignored,
        reason: reason.as_str(),
        claimed: &read.claimed,
        body: &read.stored,
        alert_id: None,
        decision_id: None,
        attribution: message.attribution(),
    };
    let row = insert_receipt(&mut tx, arrival, facts).await?;
    let details = message.details(&arrival.remote_addr);
    audit::record(&mut tx, &audit_entry(arrival, mode, ignored_event(reason), None, None, details)).await?;
    tx.commit().await?;
    Ok(row)
}

/// Stores a rejected request: its receipt and an `alert.rejected` audit row.
pub(super) async fn record_rejection(
    pool: &PgPool,
    reason: &str,
    read: &ReadBody,
    attribution: Attribution,
    arrival: &Arrival,
    mode: TradingMode,
) -> Result<ReceiptRow, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let facts = ReceiptFacts {
        outcome: Outcome::Rejected,
        reason,
        claimed: &read.claimed,
        body: &read.stored,
        alert_id: None,
        decision_id: None,
        attribution,
    };
    let row = insert_receipt(&mut tx, arrival, facts).await?;
    let details = json!({
        "reason": reason,
        "strategy": read.claimed.strategy,
        "strategy_id": attribution.strategy_id,
        "instrument": read.claimed.instrument,
        "remote_addr": arrival.remote_addr,
    });
    audit::record(&mut tx, &audit_entry(arrival, mode, "alert.rejected", None, None, details)).await?;
    tx.commit().await?;
    Ok(row)
}

/// Rule C4: how many of a strategy's messages for an instrument without an alert row were rejected today (IST).
pub(super) async fn not_mapped_today(
    pool: &PgPool,
    strategy_id: Uuid,
    instrument: &Code,
    at: Timestamp,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM alert_receipt WHERE strategy_id = $1 AND reason = 'not_mapped' \
            AND upper(instrument) = $2 AND received_at >= $3",
    )
    .bind(strategy_id)
    .bind(instrument.as_str())
    .bind(jiff_sqlx::Timestamp::from(start_of_market_day(at)))
    .fetch_one(pool)
    .await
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
    job: &MessageFacts,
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
    let runs = run_decision_lines(&mut *tx, &[job.decision_id]).await?.remove(&job.decision_id).unwrap_or_default();
    tx.commit().await?;
    Ok(Some(DecisionSummary {
        action: decision.action().to_owned(),
        reason: decision.reason().to_owned(),
        decided_at,
        latency_us,
        runs,
    }))
}
