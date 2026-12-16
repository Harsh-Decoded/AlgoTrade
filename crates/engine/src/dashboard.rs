//! The Dashboard stub's data (brief ALG-3): today's receipts, newest first, with their decisions, the day's counts and
//! the connection health. "Today" is the IST market day (addendum C.8).

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::Serialize;
use sqlx::{PgExecutor, PgPool, Row};

use crate::clock::start_of_market_day;
use crate::events::{DecisionSummary, Outcome, ReceiptRow, RunDecisionLine};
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
    let mut receipts = rows.iter().map(receipt_from_row).collect::<Result<Vec<_>, _>>()?;
    add_run_decisions(pool, &mut receipts).await?;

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
            runs: Vec::new(),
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

/// Fills in each decided receipt's runs' decisions on its message (brief ALG-8: the decisions name the runs).
pub(crate) async fn add_run_decisions<'r>(
    pool: &PgPool,
    receipts: impl IntoIterator<Item = &'r mut ReceiptRow>,
) -> Result<(), sqlx::Error> {
    let decided: Vec<&mut ReceiptRow> =
        receipts.into_iter().filter(|receipt| receipt.decision.is_some() && receipt.decision_id.is_some()).collect();
    if decided.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = decided.iter().filter_map(|receipt| receipt.decision_id).collect();
    let mut lines = run_decision_lines(pool, &ids).await?;
    for receipt in decided {
        if let (Some(decision), Some(id)) = (receipt.decision.as_mut(), receipt.decision_id) {
            decision.runs = lines.remove(&id).unwrap_or_default();
        }
    }
    Ok(())
}

/// The runs' decisions on these messages, by decision number, each in the order the runs decided, with what became of
/// each operation (brief ALG-8 B8): `placed` when any of its order intents sent orders, otherwise the first intent's
/// outcome; none while the orders are being prepared.
pub(crate) async fn run_decision_lines(
    executor: impl PgExecutor<'_>,
    decision_ids: &[i64],
) -> Result<BTreeMap<i64, Vec<RunDecisionLine>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT d.decision_id, d.run_id, r.label, d.held, d.action, d.reason, i.outcome, i.missing, i.detail \
         FROM run_decision d JOIN strategy_run r ON r.run_id = d.run_id \
         LEFT JOIN LATERAL ( \
             SELECT o.outcome, \
                    CASE WHEN o.outcome = 'margin_short' \
                         THEN (o.margin_required - coalesce(o.margin_available, 0) - coalesce(o.margin_freed, 0))::text \
                    END AS missing, \
                    CASE WHEN o.outcome <> 'placed' THEN o.margin_detail END AS detail \
             FROM order_intent o \
             WHERE o.decision_id = d.decision_id AND o.run_id = d.run_id \
             ORDER BY o.outcome <> 'placed', o.created_at \
             LIMIT 1 \
         ) i ON d.action <> 'no_action' \
         WHERE d.decision_id = ANY($1) AND d.trigger = 'message' \
         ORDER BY d.decision_id, d.run_decision_id",
    )
    .bind(decision_ids)
    .fetch_all(executor)
    .await?;
    let mut lines: BTreeMap<i64, Vec<RunDecisionLine>> = BTreeMap::new();
    for row in &rows {
        lines.entry(row.try_get("decision_id")?).or_default().push(RunDecisionLine {
            run_id: row.try_get("run_id")?,
            label: row.try_get("label")?,
            held: row.try_get("held")?,
            action: row.try_get("action")?,
            reason: row.try_get("reason")?,
            outcome: row.try_get("outcome")?,
            // numeric(16, 2) as text, which always parses
            missing: row.try_get::<Option<String>, _>("missing")?.and_then(|text| text.parse().ok()),
            detail: row.try_get("detail")?,
        });
    }
    Ok(lines)
}

/// One message's decision as the screens show it, with its runs' decisions; `None` while it has none. The runs
/// service sends it again once an operation's orders went out or were refused, so the Result follows (brief ALG-8 B8).
pub(crate) async fn decision_summary(pool: &PgPool, decision_id: i64) -> Result<Option<DecisionSummary>, sqlx::Error> {
    let Some(row) = sqlx::query(
        "SELECT action::text AS action, reason, decided_at, latency_us FROM decision WHERE decision_id = $1",
    )
    .bind(decision_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let runs = run_decision_lines(pool, &[decision_id]).await?.remove(&decision_id).unwrap_or_default();
    Ok(Some(DecisionSummary {
        action: row.try_get("action")?,
        reason: row.try_get("reason")?,
        decided_at: row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff(),
        latency_us: row.try_get("latency_us")?,
        runs,
    }))
}
