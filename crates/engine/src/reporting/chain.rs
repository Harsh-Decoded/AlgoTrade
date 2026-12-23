//! The Event log (brief ALG-8c rules C1 to C4, PICK 64 to 67; addendum D.1, D.2, D.4, D.5): one IST day's decisions,
//! and one decision's whole chain in time order: the message as received (or the timer, or your action), each run's
//! decision, the order plans with their strike tables and margin checks, the orders with their fills or cancels (a live
//! order with its tag, price, tries, the broker's order number and trades: brief ALG-9 G1, G4), the runs' state changes
//! with the alerts they raised, and the audit entries that carry the number. Everything is read from what the alert
//! intake and the runs already store; nothing is written.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{decimal, optional_decimal};
use super::words::{contract, order_for};
use crate::audit::read::{self as audit_read, AuditRow};
use crate::events::RunDecisionLine;
use crate::runs::view::{detail_of, tone_of};
use crate::runs::words::event_words;

/// Rows a page of the day's decisions shows (rule A1, PICK 60).
pub const PAGE_ROWS: i64 = 100;
/// An alert a run raised this soon after one of its state changes was sent with it (rule C2).
const ALERT_WITH_CHANGE: SignedDuration = SignedDuration::from_secs(2);
/// A decision at the open on a kept message asks for a side; the other timers ask for what came due (8a).
const SIDES: [&str; 3] = ["long", "short", "flat"];
/// The run changes that come once a step's orders have filled or failed. Written at the same moment as those orders
/// (a test clock), they still follow them, and a next step's orders follow them in turn: among these, the order the
/// database stored them in decides.
const AFTER_ORDERS: [&str; 10] = [
    "run.step_filled",
    "run.held_long",
    "run.held_short",
    "run.flat",
    "run.hedge_held",
    "run.hedge_sold",
    "run.step_failed",
    "run.closing_lone_leg",
    "run.settled_at_expiry",
    "order.filled",
];
/// The steps whose plan is written as their orders are sent, after the run's change that started the operation; an
/// opening's plan (open legs, buy the hedge) is written once its prices are in, before that change. Written at the same
/// moment (a test clock), they keep that order, and such a plan comes before its orders, as a running clock gives it by
/// time.
const PLANNED_AS_SENT: [&str; 4] = ["close_legs", "close_lone_leg", "sell_hedge", "close_leftovers"];

/// What started a decision (rule C1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// A TradingView message.
    Message,
    /// A message kept while the market was closed, decided at the 09:15 open under a new number (rule C3).
    KeptMessage,
    /// A timer, such as the 13:30 roll or the 09:16 hedge sale.
    Timer,
    /// Your action.
    Owner,
    /// The start-up check.
    StartUp,
    /// The minute match with the paper ledger.
    Match,
}

impl Trigger {
    fn of_run(trigger: &str, asked: &str) -> Self {
        match trigger {
            "message" => Trigger::Message,
            "timer" if SIDES.contains(&asked) => Trigger::KeptMessage,
            "timer" => Trigger::Timer,
            "owner" => Trigger::Owner,
            "start_up" => Trigger::StartUp,
            _ => Trigger::Match,
        }
    }
}

/// The day's decisions (rule C1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionsQuery {
    /// Today (IST) when left out.
    pub day: Option<Date>,
    pub run_id: Option<Uuid>,
    /// Shows the messages with nothing to do too.
    #[serde(default)]
    pub show_all: bool,
    /// From 0.
    pub page: Option<u32>,
}

/// A message as received: what it said and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageFacts {
    /// The message's own number.
    pub decision_id: i64,
    pub strategy: String,
    pub instrument: String,
    pub side: String,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
}

/// One decision of the day's list, and the head of its chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionLine {
    pub decision_id: i64,
    /// When it was decided.
    pub at: Timestamp,
    pub trigger: Trigger,
    /// What the trigger asked: the message's side, the timer that came due (such as `roll_time`), or your action.
    pub asked: String,
    /// The message; for a decision at the open, the kept message it acted on (rule C3).
    pub message: Option<MessageFacts>,
    /// The decision's own action and reason; a message's sums up its runs' (8a B1).
    pub action: String,
    pub reason: String,
    /// Each run's decision, with what became of its orders.
    pub runs: Vec<RunDecisionLine>,
}

/// One page of the day's decisions, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionsPage {
    pub day: Date,
    pub rows: Vec<DecisionLine>,
    /// The decisions the filters keep, on every page.
    pub total: i64,
    /// The day's messages with nothing to do (with the run filter), hidden unless asked for.
    pub nothing_to_do: i64,
    pub page: u32,
    pub page_rows: i64,
    /// When the first decision was made, for the day picker; `None` before any.
    pub first_at: Option<Timestamp>,
}

/// One decision's whole chain (rule C2).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DecisionChain {
    pub line: DecisionLine,
    /// The chain's trace id; a step shows its own only when it differs.
    pub trace_id: Uuid,
    /// Rule C3: a message kept while the market was closed was decided at the open under these numbers.
    pub decided_at_open: Vec<OpenLink>,
    /// In time order, to the millisecond.
    pub steps: Vec<ChainStep>,
    /// The audit entries that carry this number.
    pub audit: Vec<AuditRow>,
}

/// A decision at the open that acted on a kept message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenLink {
    pub decision_id: i64,
    pub at: Timestamp,
    pub run_label: String,
}

/// A step of a chain.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChainStep {
    Message(MessageStep),
    Decided(DecidedStep),
    Plan(PlanStep),
    Orders(OrdersStep),
    Changed(ChangedStep),
    Alert(AlertStep),
}

impl ChainStep {
    fn at(&self) -> Timestamp {
        match self {
            ChainStep::Message(step) => step.at,
            ChainStep::Decided(step) => step.at,
            ChainStep::Plan(step) => step.at,
            ChainStep::Orders(step) => step.at,
            ChainStep::Changed(step) => step.at,
            ChainStep::Alert(step) => step.at,
        }
    }

    /// Steps written at the same moment keep the order they happen in.
    fn rank(&self) -> u8 {
        match self {
            ChainStep::Message(_) => 0,
            ChainStep::Decided(_) => 1,
            ChainStep::Plan(plan) if PLANNED_AS_SENT.contains(&plan.step.as_str()) => 4,
            ChainStep::Plan(_) => 2,
            ChainStep::Changed(change) if AFTER_ORDERS.contains(&change.event.as_str()) => 4,
            ChainStep::Changed(_) => 3,
            ChainStep::Orders(_) => 4,
            ChainStep::Alert(_) => 5,
        }
    }

    /// When the database stored the step; only the orders and the runs' changes carry it.
    fn written(&self) -> Option<Timestamp> {
        match self {
            ChainStep::Orders(step) => Some(step.written),
            ChainStep::Changed(step) => Some(step.written),
            _ => None,
        }
    }
}

/// The message as received, with its checks (rule C2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageStep {
    pub at: Timestamp,
    pub message: MessageFacts,
    /// Microseconds from its arrival until it was accepted.
    pub handled_us: Option<i64>,
    /// The body as received, with the secret removed (decision 0023, pick 8).
    pub body: Option<String>,
    pub remote_addr: Option<String>,
    /// The market was closed: it was kept for the 09:15 open (rule C3).
    pub kept: bool,
    pub trace_id: Option<Uuid>,
}

/// One run's decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecidedStep {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub label: String,
    /// `message`, `timer`, `owner`, `start_up` or `match`.
    pub trigger: String,
    pub held: String,
    pub asked: String,
    pub action: String,
    pub reason: String,
    /// From the message's arrival; none for a timer or an action.
    pub latency_us: Option<i64>,
    pub trace_id: Option<Uuid>,
}

/// An order plan (addendum D.1, D.4): what a step was to send and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanStep {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub label: String,
    pub operation: String,
    /// `open_legs`, `close_legs`, `buy_hedge`, `sell_hedge`, `close_lone_leg` or `close_leftovers`.
    pub step: String,
    /// What its orders were for, in the Orders screen's words.
    pub what_for: Option<String>,
    /// `placed` (with a `margin_detail` when it was sent without the margin check: rule Y2), `not_placed`,
    /// `margin_short` or `margin_not_checked`.
    pub outcome: String,
    pub expiry: Option<Date>,
    /// `nearest`, `expiry_day` or `day_before_expiry`.
    pub expiry_reason: Option<String>,
    pub spot: Option<Decimal>,
    pub strike: Option<Decimal>,
    /// The candidate table the strike was chosen from (D.4), or the hedge's level, as stored.
    pub strike_table: Option<Value>,
    pub margin_required: Option<Decimal>,
    pub margin_available: Option<Decimal>,
    pub margin_freed: Option<Decimal>,
    /// Why nothing was placed, or what the margin check said.
    pub margin_detail: Option<String>,
    pub planned_orders: usize,
    /// From the run's decision to this plan: the wait for fresh prices and the margin check.
    pub prepared_ms: Option<i64>,
    pub trace_id: Option<Uuid>,
}

/// The orders of one plan, with their fills or cancels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrdersStep {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub label: String,
    pub what_for: String,
    pub rows: Vec<ChainOrder>,
    pub trace_id: Option<Uuid>,
    /// When the database stored its first order (or the settlement).
    #[serde(skip)]
    pub written: Timestamp,
}

/// One order and its fill or cancel; an expiry settlement and a live record's adjustment have no order (8a D8; brief
/// ALG-9 E5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChainOrder {
    pub order_id: Option<Uuid>,
    pub sent_at: Option<Timestamp>,
    pub contract: String,
    pub side: String,
    pub units: i32,
    pub lots: Option<i32>,
    pub child: Option<i32>,
    pub attempt: Option<i32>,
    pub latency_us: Option<i64>,
    pub filled_at: Option<Timestamp>,
    pub price: Option<Decimal>,
    pub quote_at: Option<Timestamp>,
    pub cancelled_at: Option<Timestamp>,
    pub cancel_reason: Option<String>,
    pub settlement: bool,
    /// Check positions brought a live run's record to the broker's position (brief ALG-9 E5): no order.
    pub adjustment: bool,
    /// A live order's own facts (brief ALG-9 G1); none for a paper order.
    pub live: Option<LiveOrderFacts>,
}

/// What a live order was and what the broker did with it (brief ALG-9 C4 to C8, C11, G1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveOrderFacts {
    /// "R12-345": the order's unique identifier at the broker (C11).
    pub tag: String,
    /// `limit` or `market`.
    pub order_type: String,
    pub limit_price: Option<Decimal>,
    /// The best ask (a buy) or bid (a sell) the limit was priced from (C4).
    pub best_price: Option<Decimal>,
    /// "try 2 of 3" (C6).
    pub try_number: i32,
    pub tries_at_most: i32,
    pub broker_order_id: Option<String>,
    /// The order's last state: `sent`, `answered`, `open`, `part_filled`, `filled`, `cancel_sent`, `cancelled`,
    /// `rejected`, `not_sent`, `outcome_unknown`, `found` or `not_found`.
    pub state: String,
    /// The broker's reason for a rejection or cancel, or why the order was not sent.
    pub detail: Option<String>,
    pub filled_lots: i32,
    /// From sending to the broker's answer.
    pub answered_us: Option<i64>,
    /// The broker's executions, oldest first.
    pub trades: Vec<LiveTrade>,
}

/// One execution at the broker (C5, C9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveTrade {
    pub trade_number: String,
    pub units: i32,
    pub price: Decimal,
    pub at: Timestamp,
}

/// A run's change, as its event log shows it (8a I5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedStep {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub label: String,
    pub event: String,
    pub words: String,
    /// `ok`, `warn`, `error` or `note`, as on the run card.
    pub tone: &'static str,
    pub state_before: String,
    pub state_after: String,
    /// The run's status before and after, as stored (`following`, `paused:margin_short`); none before its first.
    pub status_before: Option<String>,
    pub status_after: String,
    pub detail: Option<String>,
    /// The alert sent with this change (rule C2).
    pub alert: Option<String>,
    pub trace_id: Option<Uuid>,
    /// When the database stored it.
    #[serde(skip)]
    pub written: Timestamp,
}

/// An alert a run raised that no state change of the chain carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertStep {
    pub at: Timestamp,
    pub level: String,
    pub title: String,
    pub text: String,
}

/// The day's decisions.
pub async fn decisions(
    pool: &PgPool,
    query: &DecisionsQuery,
    day: Date,
    bounds: (Timestamp, Timestamp),
) -> Result<DecisionsPage, sqlx::Error> {
    let from = jiff_sqlx::Timestamp::from(bounds.0);
    let to = jiff_sqlx::Timestamp::from(bounds.1);
    let page = query.page.unwrap_or(0);
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT decision_id FROM ( \
             SELECT d.decision_id, d.decided_at AS at FROM decision d \
             WHERE d.decided_at >= $1 AND d.decided_at < $2 \
               AND ($3 OR d.action <> 'no_action' OR d.reason = 'market_closed') \
               AND ($4::uuid IS NULL OR EXISTS ( \
                   SELECT 1 FROM run_decision r WHERE r.decision_id = d.decision_id AND r.run_id = $4)) \
             UNION ALL \
             SELECT r.decision_id, min(r.decided_at) FROM run_decision r \
             WHERE r.trigger <> 'message' AND r.decided_at >= $1 AND r.decided_at < $2 \
               AND ($4::uuid IS NULL OR r.run_id = $4) \
             GROUP BY r.decision_id \
         ) day ORDER BY at DESC, decision_id DESC LIMIT $5 OFFSET $6",
    )
    .bind(from)
    .bind(to)
    .bind(query.show_all)
    .bind(query.run_id)
    .bind(PAGE_ROWS)
    .bind(i64::from(page) * PAGE_ROWS)
    .fetch_all(pool)
    .await?;
    let (total, nothing_to_do): (i64, i64) = sqlx::query_as(
        "SELECT \
             (SELECT count(*) FROM decision d \
              WHERE d.decided_at >= $1 AND d.decided_at < $2 \
                AND ($3 OR d.action <> 'no_action' OR d.reason = 'market_closed') \
                AND ($4::uuid IS NULL OR EXISTS ( \
                    SELECT 1 FROM run_decision r WHERE r.decision_id = d.decision_id AND r.run_id = $4))) \
           + (SELECT count(DISTINCT r.decision_id) FROM run_decision r \
              WHERE r.trigger <> 'message' AND r.decided_at >= $1 AND r.decided_at < $2 \
                AND ($4::uuid IS NULL OR r.run_id = $4)), \
             (SELECT count(*) FROM decision d \
              WHERE d.decided_at >= $1 AND d.decided_at < $2 AND d.action = 'no_action' \
                AND d.reason <> 'market_closed' \
                AND ($4::uuid IS NULL OR EXISTS ( \
                    SELECT 1 FROM run_decision r WHERE r.decision_id = d.decision_id AND r.run_id = $4)))",
    )
    .bind(from)
    .bind(to)
    .bind(query.show_all)
    .bind(query.run_id)
    .fetch_one(pool)
    .await?;
    let first_at: Option<jiff_sqlx::Timestamp> = sqlx::query_scalar(
        "SELECT least((SELECT min(decided_at) FROM decision), (SELECT min(decided_at) FROM run_decision))",
    )
    .fetch_one(pool)
    .await?;
    let mut lines = lines_of(pool, &ids).await?;
    let rows = ids.iter().filter_map(|decision_id| lines.remove(decision_id)).collect();
    let first_at = first_at.map(jiff_sqlx::Timestamp::to_jiff);
    Ok(DecisionsPage { day, rows, total, nothing_to_do, page, page_rows: PAGE_ROWS, first_at })
}

/// One run's stored decision with what the list needs besides its line.
struct RunRow {
    line: RunDecisionLine,
    trigger: String,
    asked: String,
    decided_at: Timestamp,
    latency_us: Option<i64>,
    trace_id: Uuid,
}

/// The decision lines of these numbers (a number with no stored decision has none).
async fn lines_of(pool: &PgPool, ids: &[i64]) -> Result<HashMap<i64, DecisionLine>, sqlx::Error> {
    let messages = messages_of(pool, ids).await?;
    let mut runs = run_rows(pool, ids).await?;
    let mut lines = HashMap::new();
    for &decision_id in ids {
        let rows = runs.remove(&decision_id).unwrap_or_default();
        let line = match messages.get(&decision_id) {
            Some((facts, action, reason, decided_at)) => DecisionLine {
                decision_id,
                at: *decided_at,
                trigger: Trigger::Message,
                asked: facts.side.clone(),
                message: Some(facts.clone()),
                action: action.clone(),
                reason: reason.clone(),
                runs: rows.into_iter().map(|row| row.line).collect(),
            },
            None => {
                let Some(first) = rows.first() else {
                    continue;
                };
                let trigger = Trigger::of_run(&first.trigger, &first.asked);
                let message = if trigger == Trigger::KeptMessage {
                    kept_message(pool, first.line.run_id, first.decided_at).await?
                } else {
                    None
                };
                DecisionLine {
                    decision_id,
                    at: rows.iter().map(|row| row.decided_at).min().unwrap_or(first.decided_at),
                    trigger,
                    asked: first.asked.clone(),
                    message,
                    action: first.line.action.clone(),
                    reason: first.line.reason.clone(),
                    runs: rows.into_iter().map(|row| row.line).collect(),
                }
            }
        };
        lines.insert(decision_id, line);
    }
    Ok(lines)
}

type MessageRow = (MessageFacts, String, String, Timestamp);

/// The messages among these numbers, with their own decision (action, reason, when).
async fn messages_of(pool: &PgPool, ids: &[i64]) -> Result<HashMap<i64, MessageRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT a.decision_id, a.strategy, a.instrument, a.side::text AS side, a.candle_time, a.received_at, \
                d.action::text AS action, d.reason, d.decided_at \
         FROM alert a JOIN decision d ON d.decision_id = a.decision_id WHERE a.decision_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut messages = HashMap::new();
    for row in &rows {
        let facts = message_facts(row)?;
        let decided_at = row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff();
        messages.insert(facts.decision_id, (facts, row.try_get("action")?, row.try_get("reason")?, decided_at));
    }
    Ok(messages)
}

fn message_facts(row: &sqlx::postgres::PgRow) -> Result<MessageFacts, sqlx::Error> {
    Ok(MessageFacts {
        decision_id: row.try_get("decision_id")?,
        strategy: row.try_get("strategy")?,
        instrument: row.try_get("instrument")?,
        side: row.try_get("side")?,
        candle_time: row.try_get::<jiff_sqlx::Timestamp, _>("candle_time")?.to_jiff(),
        received_at: row.try_get::<jiff_sqlx::Timestamp, _>("received_at")?.to_jiff(),
    })
}

/// Every run decision of these numbers, with what became of its orders (as the Dashboard's lines: brief ALG-8 B8).
async fn run_rows(pool: &PgPool, ids: &[i64]) -> Result<BTreeMap<i64, Vec<RunRow>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT d.decision_id, d.run_id, r.label, d.trigger::text AS trigger, d.held, d.asked, d.action, d.reason, \
                d.decided_at, d.latency_us, d.trace_id, i.outcome, i.missing, i.detail \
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
         WHERE d.decision_id = ANY($1) \
         ORDER BY d.decision_id, d.decided_at, d.run_decision_id",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut runs: BTreeMap<i64, Vec<RunRow>> = BTreeMap::new();
    for row in &rows {
        runs.entry(row.try_get("decision_id")?).or_default().push(RunRow {
            line: RunDecisionLine {
                run_id: row.try_get("run_id")?,
                label: row.try_get("label")?,
                held: row.try_get("held")?,
                action: row.try_get("action")?,
                reason: row.try_get("reason")?,
                outcome: row.try_get("outcome")?,
                // numeric(16, 2) as text, which always parses
                missing: row.try_get::<Option<String>, _>("missing")?.and_then(|text| text.parse().ok()),
                detail: row.try_get("detail")?,
            },
            trigger: row.try_get("trigger")?,
            asked: row.try_get("asked")?,
            decided_at: row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff(),
            latency_us: row.try_get("latency_us")?,
            trace_id: row.try_get("trace_id")?,
        });
    }
    Ok(runs)
}

/// Rule C3: the message a run kept while the market was closed and acted on at the open: the run's newest kept
/// message before that decision.
async fn kept_message(pool: &PgPool, run_id: Uuid, decided_at: Timestamp) -> Result<Option<MessageFacts>, sqlx::Error> {
    let kept: Option<i64> = sqlx::query_scalar(
        "SELECT decision_id FROM run_event WHERE run_id = $1 AND event = 'run.message_kept' AND at <= $2 \
           AND decision_id IS NOT NULL \
         ORDER BY at DESC, event_id DESC LIMIT 1",
    )
    .bind(run_id)
    .bind(jiff_sqlx::Timestamp::from(decided_at))
    .fetch_optional(pool)
    .await?;
    let Some(kept) = kept else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT decision_id, strategy, instrument, side::text AS side, candle_time, received_at FROM alert \
         WHERE decision_id = $1",
    )
    .bind(kept)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(message_facts).transpose()
}

/// One decision's whole chain; `None` when no decision has the number.
pub async fn chain(pool: &PgPool, decision_id: i64) -> Result<Option<DecisionChain>, sqlx::Error> {
    let Some(line) = lines_of(pool, &[decision_id]).await?.remove(&decision_id) else {
        return Ok(None);
    };
    let runs = run_rows(pool, &[decision_id]).await?.remove(&decision_id).unwrap_or_default();
    let labels: HashMap<Uuid, String> = runs.iter().map(|row| (row.line.run_id, row.line.label.clone())).collect();
    let mut steps = Vec::new();
    // The trigger: the message (its own, or the kept one a decision at the open acted on).
    let message = match &line.message {
        Some(facts) => message_step(pool, facts, line.trigger == Trigger::KeptMessage).await?,
        None => None,
    };
    let trace_id = match (&message, runs.first()) {
        (Some((_, trace_id)), _) if line.trigger == Trigger::Message => *trace_id,
        (_, Some(first)) => first.trace_id,
        (Some((_, trace_id)), None) => *trace_id,
        (None, None) => Uuid::nil(),
    };
    let own = |id: Uuid| (id != trace_id).then_some(id);
    if let Some((mut step, message_trace)) = message {
        step.trace_id = own(message_trace);
        steps.push(ChainStep::Message(step));
    }
    for row in &runs {
        steps.push(ChainStep::Decided(DecidedStep {
            at: row.decided_at,
            run_id: row.line.run_id,
            label: row.line.label.clone(),
            trigger: row.trigger.clone(),
            held: row.line.held.clone(),
            asked: row.asked.clone(),
            action: row.line.action.clone(),
            reason: row.line.reason.clone(),
            latency_us: row.latency_us,
            trace_id: own(row.trace_id),
        }));
    }
    let decided: HashMap<Uuid, (Timestamp, String)> =
        runs.iter().map(|row| (row.line.run_id, (row.decided_at, row.line.reason.clone()))).collect();
    let instruments = run_instruments(pool, decision_id).await?;
    let mut orders = orders_of(pool, decision_id, &instruments).await?;
    orders.extend(live_orders_of(pool, decision_id, &instruments).await?);
    for plan in plans_of(pool, decision_id, &labels, &decided).await? {
        steps.push(ChainStep::Plan(PlanStep { trace_id: plan.trace_id.and_then(own), ..plan }));
    }
    for step in orders {
        steps.push(ChainStep::Orders(OrdersStep { trace_id: step.trace_id.and_then(own), ..step }));
    }
    let changes = changes_of(pool, decision_id, &line).await?;
    for change in changes {
        steps.push(ChainStep::Changed(ChangedStep { trace_id: change.trace_id.and_then(own), ..change }));
    }
    sort(&mut steps);
    attach_alerts(pool, &mut steps, labels.keys().copied().collect()).await?;
    let decided_at_open = if line.trigger == Trigger::Message { opened_on(pool, decision_id).await? } else { vec![] };
    let audit = audit_read::of_decision(pool, decision_id).await?;
    Ok(Some(DecisionChain { line, trace_id, decided_at_open, steps, audit }))
}

fn sort(steps: &mut [ChainStep]) {
    // A stable sort: steps of one kind written at the same moment keep their stored order.
    steps.sort_by_key(|step| (step.at(), step.rank(), step.written()));
}

/// The message step and the message's own trace id.
async fn message_step(
    pool: &PgPool,
    facts: &MessageFacts,
    kept: bool,
) -> Result<Option<(MessageStep, Uuid)>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT a.trace_id, r.handled_us, r.body, r.remote_addr FROM alert a \
         LEFT JOIN alert_receipt r ON r.alert_id = a.alert_id AND r.outcome = 'accepted' \
         WHERE a.decision_id = $1",
    )
    .bind(facts.decision_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let step = MessageStep {
        at: facts.received_at,
        message: facts.clone(),
        handled_us: row.try_get("handled_us")?,
        body: row.try_get("body")?,
        remote_addr: row.try_get("remote_addr")?,
        kept: kept || was_kept(pool, facts.decision_id).await?,
        trace_id: None,
    };
    Ok(Some((step, row.try_get("trace_id")?)))
}

async fn was_kept(pool: &PgPool, decision_id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM run_event WHERE decision_id = $1 AND event = 'run.message_kept')")
        .bind(decision_id)
        .fetch_one(pool)
        .await
}

/// Rule C3 the other way: the decisions at the open that acted on this message, kept by its runs while the market
/// was closed. A run's decision at the open acts on its newest kept message, so a later kept message takes over.
async fn opened_on(pool: &PgPool, decision_id: i64) -> Result<Vec<OpenLink>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT o.decision_id, o.decided_at, r.label FROM run_event k \
         JOIN strategy_run r ON r.run_id = k.run_id \
         JOIN LATERAL ( \
             SELECT d.decision_id, d.decided_at FROM run_decision d \
             WHERE d.run_id = k.run_id AND d.trigger = 'timer' AND d.asked IN ('long', 'short', 'flat') \
               AND d.decided_at >= k.at \
             ORDER BY d.decided_at, d.run_decision_id LIMIT 1 \
         ) o ON true \
         WHERE k.decision_id = $1 AND k.event = 'run.message_kept' \
           AND NOT EXISTS ( \
               SELECT 1 FROM run_event later WHERE later.run_id = k.run_id AND later.event = 'run.message_kept' \
                 AND later.at <= o.decided_at AND (later.at, later.event_id) > (k.at, k.event_id)) \
         ORDER BY o.decided_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(OpenLink {
                decision_id: row.try_get("decision_id")?,
                at: row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff(),
                run_label: row.try_get("label")?,
            })
        })
        .collect()
}

/// Each run's instrument name (for the contracts' names) and label, for the runs with orders on this number.
async fn run_instruments(pool: &PgPool, decision_id: i64) -> Result<HashMap<Uuid, (String, String)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT DISTINCT r.run_id, r.instrument, r.label FROM strategy_run r \
         WHERE r.run_id IN (SELECT run_id FROM order_intent WHERE decision_id = $1 \
                            UNION SELECT run_id FROM paper_fill WHERE decision_id = $1 \
                            UNION SELECT run_id FROM live_fill WHERE decision_id = $1)",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| Ok((row.try_get("run_id")?, (row.try_get("instrument")?, row.try_get("label")?)))).collect()
}

/// The paper orders of this number grouped by their plan in the order the plans' first orders were sent, with their
/// fills and cancels, and any expiry settlement.
async fn orders_of(
    pool: &PgPool,
    decision_id: i64,
    instruments: &HashMap<Uuid, (String, String)>,
) -> Result<Vec<OrdersStep>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT o.order_id, o.intent_id, o.run_id, o.child_number, o.attempt, o.expiry, o.strike::text AS strike, \
                o.option_type, o.side::text AS side, o.units, o.lot_size, o.sent_at, o.latency_us, o.trace_id, \
                i.operation, i.step, f.price::text AS price, f.quote_at, f.filled_at, c.at AS cancelled_at, \
                c.reason AS cancel_reason, o.created_at AS written \
         FROM paper_order o JOIN order_intent i ON i.intent_id = o.intent_id \
         LEFT JOIN paper_fill f ON f.order_id = o.order_id \
         LEFT JOIN paper_cancel c ON c.order_id = o.order_id \
         WHERE o.decision_id = $1 ORDER BY o.sent_at, o.created_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    let mut steps: Vec<OrdersStep> = Vec::new();
    let mut plan_of: HashMap<Uuid, usize> = HashMap::new();
    for row in &rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let (instrument, label) = instruments.get(&run_id).cloned().unwrap_or_default();
        let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
        let sent_at = row.try_get::<jiff_sqlx::Timestamp, _>("sent_at")?.to_jiff();
        let units: i32 = row.try_get("units")?;
        let lot_size: i32 = row.try_get("lot_size")?;
        let order = ChainOrder {
            order_id: Some(row.try_get("order_id")?),
            sent_at: Some(sent_at),
            contract: contract(&instrument, expiry, decimal(row, "strike")?, option_of(row)?),
            side: row.try_get("side")?,
            units,
            lots: (lot_size > 0).then(|| units / lot_size),
            child: Some(row.try_get("child_number")?),
            attempt: Some(row.try_get("attempt")?),
            latency_us: Some(row.try_get("latency_us")?),
            filled_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("filled_at")?.map(|at| at.to_jiff()),
            price: optional_decimal(row, "price")?,
            quote_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("quote_at")?.map(|at| at.to_jiff()),
            cancelled_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("cancelled_at")?.map(|at| at.to_jiff()),
            cancel_reason: row.try_get("cancel_reason")?,
            settlement: false,
            adjustment: false,
            live: None,
        };
        let intent_id: Uuid = row.try_get("intent_id")?;
        let operation: String = row.try_get("operation")?;
        let step: String = row.try_get("step")?;
        let trace_id: Uuid = row.try_get("trace_id")?;
        let written = row.try_get::<jiff_sqlx::Timestamp, _>("written")?.to_jiff();
        let index = *plan_of.entry(intent_id).or_insert_with(|| {
            steps.push(OrdersStep {
                at: sent_at,
                run_id,
                label,
                what_for: order_for(&operation, &step, None, expiry, sent_at),
                rows: Vec::new(),
                trace_id: Some(trace_id),
                written,
            });
            steps.len() - 1
        });
        steps[index].rows.push(order);
    }
    // 8a D8: a line still open at 15:30 on its expiry day is settled at its intrinsic value, without an order.
    let settled = sqlx::query(
        "SELECT run_id, expiry, strike::text AS strike, option_type, side::text AS side, units, \
                price::text AS price, filled_at, trace_id, created_at AS written \
         FROM paper_fill WHERE decision_id = $1 AND kind = 'expiry_settlement' ORDER BY filled_at, created_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    for row in &settled {
        let run_id: Uuid = row.try_get("run_id")?;
        let (instrument, label) = instruments.get(&run_id).cloned().unwrap_or_default();
        let filled_at = row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff();
        let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
        let order = ChainOrder {
            order_id: None,
            sent_at: None,
            contract: contract(&instrument, expiry, decimal(row, "strike")?, option_of(row)?),
            side: row.try_get("side")?,
            units: row.try_get("units")?,
            lots: None,
            child: None,
            attempt: None,
            latency_us: None,
            filled_at: Some(filled_at),
            price: Some(decimal(row, "price")?),
            quote_at: None,
            cancelled_at: None,
            cancel_reason: None,
            settlement: true,
            adjustment: false,
            live: None,
        };
        let trace_id: Uuid = row.try_get("trace_id")?;
        steps.push(OrdersStep {
            at: filled_at,
            run_id,
            label,
            what_for: "Settled at expiry".to_owned(),
            rows: vec![order],
            trace_id: Some(trace_id),
            written: row.try_get::<jiff_sqlx::Timestamp, _>("written")?.to_jiff(),
        });
    }
    Ok(steps)
}

/// The live orders of this number grouped by their plan, as the paper orders are (brief ALG-9 G4): each with its tag,
/// order type and price, try, the broker's order number, its last state and its trades; then any adjustment Check
/// positions made to a live run's record (E5).
async fn live_orders_of(
    pool: &PgPool,
    decision_id: i64,
    instruments: &HashMap<Uuid, (String, String)>,
) -> Result<Vec<OrdersStep>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT o.order_id, o.tag, o.intent_id, o.run_id, o.child_number, o.try_number, o.tries_at_most, o.order_type, \
                o.expiry, o.strike::text AS strike, o.option_type, o.side::text AS side, o.lots, o.lot_size, \
                o.limit_price::text AS limit_price, o.best_price::text AS best_price, o.written_at, o.latency_us, \
                o.trace_id, o.created_at AS written, i.operation, i.step, \
                last.state, last.detail, last.at AS last_at, \
                (SELECT s.broker_order_id FROM live_order_state s WHERE s.order_id = o.order_id \
                   AND s.broker_order_id IS NOT NULL ORDER BY s.state_id DESC LIMIT 1) AS broker_order_id, \
                (SELECT s.latency_us FROM live_order_state s WHERE s.order_id = o.order_id AND s.state = 'answered' \
                   ORDER BY s.state_id LIMIT 1) AS answered_us \
         FROM live_order o JOIN order_intent i ON i.intent_id = o.intent_id \
         LEFT JOIN LATERAL (SELECT s.state, s.detail, s.at FROM live_order_state s WHERE s.order_id = o.order_id \
                            ORDER BY s.state_id DESC LIMIT 1) last ON true \
         WHERE o.decision_id = $1 ORDER BY o.written_at, o.created_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.try_get("order_id")).collect::<Result<_, _>>()?;
    let mut trades = live_trades(pool, &ids).await?;
    let mut steps: Vec<OrdersStep> = Vec::new();
    let mut plan_of: HashMap<Uuid, usize> = HashMap::new();
    for row in &rows {
        let order_id: Uuid = row.try_get("order_id")?;
        let run_id: Uuid = row.try_get("run_id")?;
        let (instrument, label) = instruments.get(&run_id).cloned().unwrap_or_default();
        let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
        let sent_at = row.try_get::<jiff_sqlx::Timestamp, _>("written_at")?.to_jiff();
        let lots: i32 = row.try_get("lots")?;
        let lot_size: i32 = row.try_get("lot_size")?;
        let state: Option<String> = row.try_get("state")?;
        let state = state.unwrap_or_else(|| "sent".to_owned());
        let last_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("last_at")?.map(|at| at.to_jiff());
        let detail: Option<String> = row.try_get("detail")?;
        let order_trades = trades.remove(&order_id).unwrap_or_default();
        let filled_units: i32 = order_trades.iter().map(|trade| trade.units).sum();
        let facts = LiveOrderFacts {
            tag: row.try_get("tag")?,
            order_type: row.try_get("order_type")?,
            limit_price: optional_decimal(row, "limit_price")?,
            best_price: optional_decimal(row, "best_price")?,
            try_number: row.try_get("try_number")?,
            tries_at_most: row.try_get("tries_at_most")?,
            broker_order_id: row.try_get("broker_order_id")?,
            filled_lots: if lot_size > 0 { filled_units / lot_size } else { 0 },
            answered_us: row.try_get("answered_us")?,
            trades: order_trades,
            state,
            detail,
        };
        let ended = matches!(facts.state.as_str(), "cancelled" | "rejected" | "not_sent" | "not_found");
        let order = ChainOrder {
            order_id: Some(order_id),
            sent_at: Some(sent_at),
            contract: contract(&instrument, expiry, decimal(row, "strike")?, option_of(row)?),
            side: row.try_get("side")?,
            units: lots * lot_size,
            lots: Some(lots),
            child: Some(row.try_get("child_number")?),
            attempt: Some(facts.try_number),
            latency_us: Some(row.try_get("latency_us")?),
            filled_at: if facts.state == "filled" {
                facts.trades.last().map(|trade| trade.at).or(last_at)
            } else {
                None
            },
            price: average_price(&facts.trades),
            quote_at: None,
            cancelled_at: if ended { last_at } else { None },
            cancel_reason: if ended { facts.detail.clone() } else { None },
            settlement: false,
            adjustment: false,
            live: Some(facts),
        };
        let intent_id: Uuid = row.try_get("intent_id")?;
        let operation: String = row.try_get("operation")?;
        let step: String = row.try_get("step")?;
        let trace_id: Uuid = row.try_get("trace_id")?;
        let written = row.try_get::<jiff_sqlx::Timestamp, _>("written")?.to_jiff();
        let index = *plan_of.entry(intent_id).or_insert_with(|| {
            steps.push(OrdersStep {
                at: sent_at,
                run_id,
                label,
                what_for: order_for(&operation, &step, None, expiry, sent_at),
                rows: Vec::new(),
                trace_id: Some(trace_id),
                written,
            });
            steps.len() - 1
        });
        steps[index].rows.push(order);
    }
    steps.extend(live_adjustments(pool, decision_id, instruments).await?);
    Ok(steps)
}

/// The trades of these live orders, by order, oldest first.
async fn live_trades(pool: &PgPool, order_ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<LiveTrade>>, sqlx::Error> {
    if order_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT order_id, trade_number, units, price::text AS price, filled_at FROM live_fill \
         WHERE kind = 'order' AND order_id = ANY($1) ORDER BY filled_at, created_at",
    )
    .bind(order_ids)
    .fetch_all(pool)
    .await?;
    let mut trades: HashMap<Uuid, Vec<LiveTrade>> = HashMap::new();
    for row in &rows {
        trades.entry(row.try_get("order_id")?).or_default().push(LiveTrade {
            trade_number: row.try_get("trade_number")?,
            units: row.try_get("units")?,
            price: decimal(row, "price")?,
            at: row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff(),
        });
    }
    Ok(trades)
}

/// The price of an order's trades together, weighted by their units; none before its first trade.
fn average_price(trades: &[LiveTrade]) -> Option<Decimal> {
    let units: i64 = trades.iter().map(|trade| i64::from(trade.units)).sum();
    if units == 0 {
        return None;
    }
    let value: Decimal = trades.iter().map(|trade| trade.price * Decimal::from(trade.units)).sum();
    Some((value / Decimal::from(units)).round_dp(2))
}

/// E5: what Check positions changed in a live run's record to bring it to the broker's position, with no order.
async fn live_adjustments(
    pool: &PgPool,
    decision_id: i64,
    instruments: &HashMap<Uuid, (String, String)>,
) -> Result<Vec<OrdersStep>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT run_id, expiry, strike::text AS strike, option_type, side::text AS side, units, lot_size, \
                price::text AS price, filled_at, trace_id, created_at AS written \
         FROM live_fill WHERE decision_id = $1 AND kind = 'adjustment' ORDER BY filled_at, created_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    let mut steps: Vec<OrdersStep> = Vec::new();
    for row in &rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let (instrument, label) = instruments.get(&run_id).cloned().unwrap_or_default();
        let filled_at = row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff();
        let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
        let units: i32 = row.try_get("units")?;
        let lot_size: i32 = row.try_get("lot_size")?;
        let order = ChainOrder {
            order_id: None,
            sent_at: None,
            contract: contract(&instrument, expiry, decimal(row, "strike")?, option_of(row)?),
            side: row.try_get("side")?,
            units,
            lots: (lot_size > 0).then(|| units / lot_size),
            child: None,
            attempt: None,
            latency_us: None,
            filled_at: Some(filled_at),
            price: Some(decimal(row, "price")?),
            quote_at: None,
            cancelled_at: None,
            cancel_reason: None,
            settlement: false,
            adjustment: true,
            live: None,
        };
        // One step for the adjustments of one run made at one moment.
        match steps.last_mut() {
            Some(step) if step.run_id == run_id && step.at == filled_at => step.rows.push(order),
            _ => steps.push(OrdersStep {
                at: filled_at,
                run_id,
                label,
                what_for: "Check positions: record brought to the broker's position".to_owned(),
                rows: vec![order],
                trace_id: Some(row.try_get("trace_id")?),
                written: row.try_get::<jiff_sqlx::Timestamp, _>("written")?.to_jiff(),
            }),
        }
    }
    Ok(steps)
}

fn option_of(row: &sqlx::postgres::PgRow) -> Result<domain::orders::OptionType, sqlx::Error> {
    let option: String = row.try_get("option_type")?;
    Ok(if option == "put" { domain::orders::OptionType::Put } else { domain::orders::OptionType::Call })
}

/// The order plans of this number (addendum D.1, D.4).
async fn plans_of(
    pool: &PgPool,
    decision_id: i64,
    labels: &HashMap<Uuid, String>,
    decided: &HashMap<Uuid, (Timestamp, String)>,
) -> Result<Vec<PlanStep>, sqlx::Error> {
    // A closing plan stores no expiry of its own: its orders carry the one they closed.
    let rows = sqlx::query(
        "SELECT i.intent_id, i.run_id, i.operation, i.step, i.outcome, i.expiry, i.expiry_reason, \
                i.spot::text AS spot, i.strike::text AS strike, i.strike_table, \
                i.margin_required::text AS margin_required, i.margin_available::text AS margin_available, \
                i.margin_freed::text AS margin_freed, i.margin_detail, \
                i.planned_orders, i.created_at, i.trace_id, o.expiry AS order_expiry, o.sent_at AS first_sent \
         FROM order_intent i \
         LEFT JOIN LATERAL ( \
             SELECT expiry, sent_at FROM paper_order WHERE intent_id = i.intent_id ORDER BY sent_at, created_at LIMIT 1 \
         ) o ON true \
         WHERE i.decision_id = $1 ORDER BY i.created_at",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    let mut plans = Vec::with_capacity(rows.len());
    let mut prepared: Vec<Uuid> = Vec::new();
    for row in &rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let at = row.try_get::<jiff_sqlx::Timestamp, _>("created_at")?.to_jiff();
        let operation: String = row.try_get("operation")?;
        let step: String = row.try_get("step")?;
        let expiry = row.try_get::<Option<jiff_sqlx::Date>, _>("expiry")?.map(|date| date.to_jiff());
        let order_expiry = row.try_get::<Option<jiff_sqlx::Date>, _>("order_expiry")?.map(|date| date.to_jiff());
        let first_sent = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("first_sent")?.map(|at| at.to_jiff());
        let (decided_at, reason) = decided.get(&run_id).cloned().unwrap_or((at, String::new()));
        let square_off_reason = (operation == "square_off").then_some(reason.as_str());
        let what_for = expiry
            .or(order_expiry)
            .map(|expiry| order_for(&operation, &step, square_off_reason, expiry, first_sent.unwrap_or(at)));
        // The first plan of a run waited for fresh prices and the margin check (8a C2, decision 0031).
        let first_of_run = !prepared.contains(&run_id);
        if first_of_run {
            prepared.push(run_id);
        }
        let planned: Value = row.try_get("planned_orders")?;
        plans.push(PlanStep {
            at,
            run_id,
            label: labels.get(&run_id).cloned().unwrap_or_default(),
            operation,
            step,
            what_for,
            outcome: row.try_get("outcome")?,
            expiry,
            expiry_reason: row.try_get("expiry_reason")?,
            spot: optional_decimal(row, "spot")?,
            strike: optional_decimal(row, "strike")?,
            strike_table: row.try_get("strike_table")?,
            margin_required: optional_decimal(row, "margin_required")?,
            margin_available: optional_decimal(row, "margin_available")?,
            margin_freed: optional_decimal(row, "margin_freed")?,
            margin_detail: row.try_get("margin_detail")?,
            planned_orders: planned.as_array().map_or(0, Vec::len),
            prepared_ms: first_of_run.then(|| i64::try_from(at.duration_since(decided_at).as_millis()).unwrap_or(0)),
            trace_id: Some(row.try_get("trace_id")?),
        });
    }
    Ok(plans)
}

/// The runs' changes on this number (8a I5), in the run card's words.
async fn changes_of(pool: &PgPool, decision_id: i64, line: &DecisionLine) -> Result<Vec<ChangedStep>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT e.run_id, r.label, e.at, e.event, e.reason, e.state_before, e.state_after, e.status_after, e.details, \
                e.trace_id, e.created_at AS written, \
                (SELECT p.status_after FROM run_event p \
                  WHERE p.run_id = e.run_id AND (p.at, p.event_id) < (e.at, e.event_id) \
                  ORDER BY p.at DESC, p.event_id DESC LIMIT 1) AS status_before \
         FROM run_event e JOIN strategy_run r ON r.run_id = e.run_id \
         WHERE e.decision_id = $1 ORDER BY e.at, e.event_id",
    )
    .bind(decision_id)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            let event: String = row.try_get("event")?;
            let reason: Option<String> = row.try_get("reason")?;
            let details: Value = row.try_get("details")?;
            let run_id: Uuid = row.try_get("run_id")?;
            let operation = line.runs.iter().find(|run| run.run_id == run_id).map_or("", |run| run.action.as_str());
            Ok(ChangedStep {
                at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
                run_id,
                label: row.try_get("label")?,
                words: event_words(&event, reason.as_deref()),
                tone: tone_of(&event, reason.as_deref()),
                state_before: state_words(&row.try_get::<String, _>("state_before")?, operation),
                state_after: state_words(&row.try_get::<String, _>("state_after")?, operation),
                status_before: row.try_get("status_before")?,
                status_after: row.try_get("status_after")?,
                detail: detail_of(&details),
                alert: None,
                trace_id: Some(row.try_get("trace_id")?),
                written: row.try_get::<jiff_sqlx::Timestamp, _>("written")?.to_jiff(),
                event,
            })
        })
        .collect()
}

/// A run's stored state in words, as the chain shows a change: "Long", "Reversing to Short".
fn state_words(state: &str, operation: &str) -> String {
    let to = |direction: &str| match direction {
        "long" => "Long",
        _ => "Short",
    };
    match state {
        "flat" => "Flat".to_owned(),
        "long" => "Long".to_owned(),
        "short" => "Short".to_owned(),
        "entering_long" => "Entering Long".to_owned(),
        "entering_short" => "Entering Short".to_owned(),
        "squaring_off" => "Squaring off".to_owned(),
        "reversing" => match operation.strip_prefix("reverse_to_") {
            Some(direction) => format!("Reversing to {}", to(direction)),
            None => "Reversing".to_owned(),
        },
        "rolling" => "Rolling to the next expiry".to_owned(),
        "needs_attention" => "Needs attention".to_owned(),
        other => other.replace('_', " "),
    }
}

/// Rule C2: the alerts the chain's runs raised while it went on. An alert raised just after one of its run's changes
/// was sent with that change; any other is a step of its own.
async fn attach_alerts(pool: &PgPool, steps: &mut Vec<ChainStep>, runs: Vec<Uuid>) -> Result<(), sqlx::Error> {
    let (Some(first), Some(last)) = (steps.first().map(ChainStep::at), steps.last().map(ChainStep::at)) else {
        return Ok(());
    };
    if runs.is_empty() {
        return Ok(());
    }
    let hrefs: Vec<String> = runs.iter().map(|run_id| format!("/running?run={run_id}")).collect();
    let until = last.checked_add(ALERT_WITH_CHANGE).unwrap_or(last);
    let rows = sqlx::query(
        "SELECT at, level::text AS level, title, text, link_href FROM notice \
         WHERE link_href = ANY($1) AND at >= $2 AND at <= $3 ORDER BY at, notice_id",
    )
    .bind(&hrefs)
    .bind(jiff_sqlx::Timestamp::from(first))
    .bind(jiff_sqlx::Timestamp::from(until))
    .fetch_all(pool)
    .await?;
    for row in &rows {
        let at = row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff();
        let title: String = row.try_get("title")?;
        let href: String = row.try_get("link_href")?;
        let change = steps.iter_mut().rev().find_map(|step| match step {
            ChainStep::Changed(change)
                if href.ends_with(&change.run_id.to_string())
                    && change.alert.is_none()
                    && change.at <= at
                    && at.duration_since(change.at) <= ALERT_WITH_CHANGE =>
            {
                Some(change)
            }
            _ => None,
        });
        match change {
            Some(change) => change.alert = Some(title),
            None => steps.push(ChainStep::Alert(AlertStep {
                at,
                level: row.try_get("level")?,
                title,
                text: row.try_get("text")?,
            })),
        }
    }
    sort(steps);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c1_a_timer_that_asks_for_a_side_is_a_kept_message_decided_at_the_open() {
        assert_eq!(Trigger::of_run("timer", "short"), Trigger::KeptMessage);
        assert_eq!(Trigger::of_run("timer", "roll_time"), Trigger::Timer);
        assert_eq!(Trigger::of_run("message", "long"), Trigger::Message);
        assert_eq!(Trigger::of_run("owner", "square_off"), Trigger::Owner);
        assert_eq!(Trigger::of_run("start_up", "start_up"), Trigger::StartUp);
        assert_eq!(Trigger::of_run("match", "match"), Trigger::Match);
    }

    #[test]
    fn c2_a_reverse_written_at_one_moment_shows_each_fill_before_the_next_orders() {
        // A test clock can write a whole reverse at one moment: the order the database stored the rows in decides.
        let at: Timestamp = "2026-12-14T03:45:00Z".parse().unwrap();
        let written = |micros: i64| at.checked_add(SignedDuration::from_micros(micros)).unwrap();
        let orders = |label: &str, micros: i64| {
            ChainStep::Orders(OrdersStep {
                at,
                run_id: Uuid::nil(),
                label: label.to_owned(),
                what_for: String::new(),
                rows: Vec::new(),
                trace_id: None,
                written: written(micros),
            })
        };
        let changed = |event: &str, micros: i64| {
            ChainStep::Changed(ChangedStep {
                at,
                run_id: Uuid::nil(),
                label: String::new(),
                event: event.to_owned(),
                words: String::new(),
                tone: "ok",
                state_before: String::new(),
                state_after: String::new(),
                status_before: None,
                status_after: String::new(),
                detail: None,
                alert: None,
                trace_id: None,
                written: written(micros),
            })
        };
        // As chain() gathers them: the orders, then the changes, each in the order stored.
        let mut steps = vec![
            orders("close the Long", 2),
            orders("open the Short", 4),
            changed("run.reversing_to_short", 1),
            changed("run.step_filled", 3),
            changed("run.held_short", 5),
        ];
        sort(&mut steps);
        let names: Vec<&str> = steps
            .iter()
            .map(|step| match step {
                ChainStep::Orders(orders) => orders.label.as_str(),
                ChainStep::Changed(change) => change.event.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            names,
            ["run.reversing_to_short", "close the Long", "run.step_filled", "open the Short", "run.held_short"]
        );
    }

    #[test]
    fn c2_a_plan_written_as_its_step_is_sent_follows_the_change_that_started_the_operation() {
        // A reverse at one moment of a test clock: the opening is planned once its prices are in, then the run turns to
        // Reversing, then the close is planned as its orders are sent. A running clock gives the same order by time.
        let at: Timestamp = "2026-12-14T03:45:00Z".parse().unwrap();
        let written = |micros: i64| at.checked_add(SignedDuration::from_micros(micros)).unwrap();
        let plan = |step: &str| {
            ChainStep::Plan(PlanStep {
                at,
                run_id: Uuid::nil(),
                label: String::new(),
                operation: "reverse_to_short".to_owned(),
                step: step.to_owned(),
                what_for: None,
                outcome: "placed".to_owned(),
                expiry: None,
                expiry_reason: None,
                spot: None,
                strike: None,
                strike_table: None,
                margin_required: None,
                margin_available: None,
                margin_freed: None,
                margin_detail: None,
                planned_orders: 2,
                prepared_ms: None,
                trace_id: None,
            })
        };
        let changed = |event: &str, micros: i64| {
            ChainStep::Changed(ChangedStep {
                at,
                run_id: Uuid::nil(),
                label: String::new(),
                event: event.to_owned(),
                words: String::new(),
                tone: "ok",
                state_before: String::new(),
                state_after: String::new(),
                status_before: None,
                status_after: String::new(),
                detail: None,
                alert: None,
                trace_id: None,
                written: written(micros),
            })
        };
        let orders = |label: &str, micros: i64| {
            ChainStep::Orders(OrdersStep {
                at,
                run_id: Uuid::nil(),
                label: label.to_owned(),
                what_for: String::new(),
                rows: Vec::new(),
                trace_id: None,
                written: written(micros),
            })
        };
        // As chain() gathers them: the plans, the orders, then the changes.
        let mut steps = vec![
            plan("open_legs"),
            plan("close_legs"),
            orders("close the Long", 2),
            orders("open the Short", 4),
            changed("run.reversing_to_short", 1),
            changed("run.step_filled", 3),
            changed("run.held_short", 5),
        ];
        sort(&mut steps);
        let names: Vec<String> = steps
            .iter()
            .map(|step| match step {
                ChainStep::Plan(plan) => format!("plan {}", plan.step),
                ChainStep::Orders(orders) => orders.label.clone(),
                ChainStep::Changed(change) => change.event.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(
            names,
            [
                "plan open_legs",
                "run.reversing_to_short",
                "plan close_legs",
                "close the Long",
                "run.step_filled",
                "open the Short",
                "run.held_short",
            ]
        );
    }

    #[test]
    fn c2_a_reverse_names_where_it_goes() {
        assert_eq!(state_words("reversing", "reverse_to_short"), "Reversing to Short");
        assert_eq!(state_words("long", "reverse_to_short"), "Long");
        assert_eq!(state_words("entering_long", "enter_long"), "Entering Long");
        assert_eq!(state_words("rolling", "roll"), "Rolling to the next expiry");
    }
}
