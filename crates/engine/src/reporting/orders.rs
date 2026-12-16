//! Orders (plan p.22: "Every order sent, with status"; flow B4.4; brief ALG-8b C1 to C5): one client account's paper
//! orders of one IST day, one row per child order, newest first, 100 a page, with what each was for, its trade, its
//! status and its latency; the openings that sent no order above them; and the day's counts.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, RunName, decimal, label_of, optional_decimal};
use super::{DayQuery, PAGE_ROWS, SortBy, words};
use crate::runs::executor::FILL_CHECK;

/// The latency target of an order, from the message or timer to sending (flow B4.4; 8a PICK 15).
pub const LATENCY_TARGET_US: i64 = 500_000;

/// Why the app cancelled an order at its fill check (rule C8): it is "Not filled"; any other cancel is "Cancelled".
const NOT_FILLED_AT_CHECK: &str = "not_filled_at_check";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrdersPage {
    pub account_id: Uuid,
    pub day: Date,
    pub runs: Vec<RunName>,
    pub summary: OrdersSummary,
    /// The openings that sent no order (rule C4), newest first.
    pub sent_nothing: Vec<NotSent>,
    /// The decision picked (rule A6), when one is.
    pub decision: Option<DecisionView>,
    pub rows: Vec<OrderRow>,
    /// The rows the filters match, on every page.
    pub total: u32,
    pub page: u32,
    pub page_rows: u32,
}

/// The day's counts for the run (and decision) picked, every status counted (rule C5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OrdersSummary {
    pub orders: u32,
    pub filled: u32,
    pub open: u32,
    pub not_filled: u32,
    pub cancelled: u32,
    pub sent_nothing: u32,
    /// Orders sent within [`LATENCY_TARGET_US`].
    pub within_target: u32,
    pub slowest: Option<Slowest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slowest {
    pub run_id: Uuid,
    pub decision_id: i64,
    pub latency_us: i64,
    pub why: Option<String>,
}

/// One child order (rules C1 to C3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderRow {
    pub order_id: Uuid,
    pub sent_at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
    pub decision_id: i64,
    /// The run's trade it belongs to (rule E1); `None` for a step that filled nothing outside any trade.
    pub trade: Option<u32>,
    /// Such as "Reverse to Short: close the Long".
    pub what_for: String,
    pub contract: String,
    /// `buy` or `sell`.
    pub side: &'static str,
    pub lots: u32,
    pub units: u32,
    /// "2 of 3".
    pub child: u32,
    pub children: u32,
    /// 2 for the order sent again after its fill check (rule C8).
    pub attempt: u32,
    /// `filled`, `open`, `not_filled` or `cancelled` (rule C2).
    pub status: &'static str,
    pub filled_at: Option<Timestamp>,
    /// The best ask (a buy) or best bid (a sell) it filled at.
    pub price: Option<Decimal>,
    /// How long it waited for a price on its side (rule C2), in milliseconds.
    pub waited_ms: Option<i64>,
    /// An open order's fill check (rule C8).
    pub check_at: Option<Timestamp>,
    pub cancelled_at: Option<Timestamp>,
    /// From the message or timer to sending (rule C10).
    pub latency_us: i64,
    /// Above the target, why, when the records know (rule C3).
    pub latency_why: Option<String>,
}

/// An opening that sent no order (rule C4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotSent {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
    pub decision_id: i64,
    /// Such as "Enter Long".
    pub what_for: String,
    /// `not_placed`, `margin_short` or `margin_not_checked`.
    pub outcome: String,
    pub margin_required: Option<Decimal>,
    pub margin_available: Option<Decimal>,
    pub margin_freed: Option<Decimal>,
    /// Margin short: how much was missing.
    pub missing: Option<Decimal>,
    pub detail: Option<String>,
}

/// One decision, when the screen shows only its rows (rule A6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionView {
    pub decision_id: i64,
    pub run_id: Uuid,
    pub run_label: String,
    /// `message`, `timer`, `owner`, ...
    pub trigger: String,
    pub decided_at: Timestamp,
    /// Such as "Reverse to Short".
    pub what: String,
    /// How long its opening took to price (fresh prices and the margin check), in milliseconds.
    pub prepared_ms: Option<i64>,
    pub strike: Option<Decimal>,
    pub expiry: Option<Date>,
    pub call_price: Option<Decimal>,
    pub put_price: Option<Decimal>,
    pub difference: Option<Decimal>,
    pub margin_required: Option<Decimal>,
    pub margin_available: Option<Decimal>,
    pub margin_freed: Option<Decimal>,
    pub orders: u32,
    pub filled: u32,
}

/// The rows of one day for the filters, without the status filter.
struct Scope<'a> {
    query: &'a DayQuery,
    from: Timestamp,
    to: Timestamp,
}

const ORDER_COLUMNS: &str = "o.order_id, o.run_id, o.decision_id, o.intent_id, o.child_number, o.attempt, o.symbol, \
     o.expiry, o.strike::text AS strike, o.option_type, o.side::text AS side, o.units, o.lot_size, o.sent_at, \
     o.latency_us, i.operation, i.step, f.fill_id, f.price::text AS price, f.filled_at, c.at AS cancelled_at, \
     c.reason AS cancel_reason, \
     (SELECT count(*) FROM paper_order s WHERE s.decision_id = o.decision_id AND s.intent_id = o.intent_id \
        AND s.option_type = o.option_type AND s.side = o.side AND s.attempt = 1) AS children, \
     (SELECT min(x.created_at) FROM order_intent x WHERE x.decision_id = o.decision_id AND x.run_id = o.run_id \
        AND x.step IN ('open_legs', 'buy_hedge')) AS prepared_at, \
     EXISTS (SELECT 1 FROM paper_order p WHERE p.decision_id = o.decision_id AND p.run_id = o.run_id \
        AND p.intent_id <> o.intent_id AND p.sent_at < o.sent_at) AS after_step, \
     EXISTS (SELECT 1 FROM paper_order q WHERE q.intent_id = o.intent_id AND q.sent_at < o.sent_at) AS after_order";

const ORDER_FROM: &str = "FROM paper_order o JOIN order_intent i ON i.intent_id = o.intent_id \
     LEFT JOIN paper_fill f ON f.order_id = o.order_id LEFT JOIN paper_cancel c ON c.order_id = o.order_id \
     WHERE o.account_id = $1 AND o.sent_at >= $2 AND o.sent_at < $3 \
       AND ($4::uuid IS NULL OR o.run_id = $4) AND ($5::bigint IS NULL OR o.decision_id = $5)";

/// The status filter's SQL: fixed text only, chosen from the query's status (standard 10.4).
fn status_condition(status: Option<&str>) -> &'static str {
    match status {
        Some("filled") => " AND f.fill_id IS NOT NULL",
        Some("open") => " AND f.fill_id IS NULL AND c.order_id IS NULL",
        Some("not_filled") => " AND c.reason = 'not_filled_at_check'",
        Some("cancelled") => " AND c.reason IS NOT NULL AND c.reason <> 'not_filled_at_check'",
        _ => "",
    }
}

/// Rule A4: newest first by default; by run or latency when picked. Only fixed column names go into the SQL.
fn order_by(query: &DayQuery) -> String {
    let dir = super::direction(query.ascending);
    match query.sort {
        SortBy::Run => format!("o.run_number {dir}, o.sent_at DESC, o.child_number DESC, o.order_id"),
        SortBy::Latency => format!("o.latency_us {dir}, o.sent_at DESC, o.child_number DESC, o.order_id"),
        _ => format!("o.sent_at {dir}, o.child_number {dir}, o.order_id"),
    }
}

pub async fn read(
    pool: &PgPool,
    query: &DayQuery,
    day: Date,
    (from, to): (Timestamp, Timestamp),
    runs: Vec<RunName>,
) -> Result<OrdersPage, sqlx::Error> {
    let scope = Scope { query, from, to };
    let page = query.page.unwrap_or(0);
    let condition = status_condition(query.status.as_deref());
    let rows = bind(
        &scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ORDER_COLUMNS} {ORDER_FROM}{condition} ORDER BY {} LIMIT {PAGE_ROWS} OFFSET {}",
            order_by(query),
            i64::from(page) * PAGE_ROWS
        ))),
    )
    .fetch_all(pool)
    .await?;
    let total: i64 =
        bind(&scope, sqlx::query(sqlx::AssertSqlSafe(format!("SELECT count(*) AS n {ORDER_FROM}{condition}"))))
            .fetch_one(pool)
            .await?
            .try_get("n")?;
    let run_ids: Vec<Uuid> = {
        let mut ids: Vec<Uuid> = rows.iter().map(|row| row.try_get("run_id")).collect::<Result<_, _>>()?;
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let records = AccountRecords::read(pool, &run_ids).await?;
    let reasons = square_off_reasons(pool, &rows).await?;
    let mut order_rows = Vec::with_capacity(rows.len());
    for row in &rows {
        order_rows.push(order_row(row, &runs, &records, &reasons)?);
    }
    let mut summary = summary(pool, &scope).await?;
    let sent_nothing = sent_nothing(pool, &scope, &runs).await?;
    summary.sent_nothing = u32::try_from(sent_nothing.len()).unwrap_or(u32::MAX);
    let decision = match query.decision_id {
        Some(decision_id) => decision_view(pool, &scope, decision_id, &runs).await?,
        None => None,
    };
    Ok(OrdersPage {
        account_id: query.account_id,
        day,
        runs,
        summary,
        sent_nothing,
        decision,
        rows: order_rows,
        total: u32::try_from(total).unwrap_or(u32::MAX),
        page,
        page_rows: u32::try_from(PAGE_ROWS).unwrap_or(100),
    })
}

fn bind<'q>(
    scope: &Scope<'_>,
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query
        .bind(scope.query.account_id)
        .bind(jiff_sqlx::Timestamp::from(scope.from))
        .bind(jiff_sqlx::Timestamp::from(scope.to))
        .bind(scope.query.run_id)
        .bind(scope.query.decision_id)
}

/// Why each square-off on the page happened (its words in "what it was for").
async fn square_off_reasons(
    pool: &PgPool,
    rows: &[sqlx::postgres::PgRow],
) -> Result<HashMap<(Uuid, i64), String>, sqlx::Error> {
    let mut decisions: Vec<i64> = Vec::new();
    for row in rows {
        if row.try_get::<String, _>("operation")? == "square_off" {
            decisions.push(row.try_get("decision_id")?);
        }
    }
    if decisions.is_empty() {
        return Ok(HashMap::new());
    }
    let reasons = sqlx::query(
        "SELECT run_id, decision_id, reason FROM run_event \
          WHERE decision_id = ANY($1) AND event = 'run.squaring_off' AND reason IS NOT NULL",
    )
    .bind(&decisions)
    .fetch_all(pool)
    .await?;
    let mut map = HashMap::new();
    for row in reasons {
        map.insert((row.try_get("run_id")?, row.try_get("decision_id")?), row.try_get("reason")?);
    }
    Ok(map)
}

fn order_row(
    row: &sqlx::postgres::PgRow,
    runs: &[RunName],
    records: &AccountRecords,
    reasons: &HashMap<(Uuid, i64), String>,
) -> Result<OrderRow, sqlx::Error> {
    let run_id: Uuid = row.try_get("run_id")?;
    let decision_id: i64 = row.try_get("decision_id")?;
    let operation: String = row.try_get("operation")?;
    let step: String = row.try_get("step")?;
    let sent_at = row.try_get::<jiff_sqlx::Timestamp, _>("sent_at")?.to_jiff();
    let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
    let option = if row.try_get::<String, _>("option_type")? == "put" {
        domain::orders::OptionType::Put
    } else {
        domain::orders::OptionType::Call
    };
    let units = u32::try_from(row.try_get::<i32, _>("units")?).unwrap_or_default();
    let lot_size = u32::try_from(row.try_get::<i32, _>("lot_size")?).unwrap_or(1).max(1);
    let fill_id: Option<Uuid> = row.try_get("fill_id")?;
    let filled_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("filled_at")?.map(|at| at.to_jiff());
    let cancelled_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("cancelled_at")?.map(|at| at.to_jiff());
    let cancel_reason: Option<String> = row.try_get("cancel_reason")?;
    let status = match (fill_id, cancel_reason.as_deref()) {
        (Some(_), _) => "filled",
        (None, None) => "open",
        (None, Some(NOT_FILLED_AT_CHECK)) => "not_filled",
        (None, Some(_)) => "cancelled",
    };
    let trade = fill_id
        .and_then(|fill_id| records.trade_of_fill(fill_id))
        .or_else(|| records.trade_of_decision(run_id, decision_id, step == "open_legs" || step == "buy_hedge"));
    let latency_us: i64 = row.try_get("latency_us")?;
    let attempt = u32::try_from(row.try_get::<i32, _>("attempt")?).unwrap_or(1);
    let prepared_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("prepared_at")?.map(|at| at.to_jiff());
    let why = latency_why(&LatencyFacts { latency_us, attempt, sent_at, prepared_at, sent_after: SentAfter::of(row)? });
    let instrument = runs
        .iter()
        .find(|run| run.run_id == run_id)
        .map_or_else(|| row.try_get::<String, _>("symbol").unwrap_or_default(), |run| run.instrument.clone());
    Ok(OrderRow {
        order_id: row.try_get("order_id")?,
        sent_at,
        run_id,
        run_label: label_of(runs, run_id),
        decision_id,
        trade,
        what_for: words::order_for(
            &operation,
            &step,
            reasons.get(&(run_id, decision_id)).map(String::as_str),
            expiry,
            sent_at,
        ),
        contract: words::contract(&instrument, expiry, decimal(row, "strike")?, option),
        side: if row.try_get::<String, _>("side")? == "buy" { "buy" } else { "sell" },
        lots: units / lot_size,
        units,
        child: u32::try_from(row.try_get::<i32, _>("child_number")?).unwrap_or(1),
        children: u32::try_from(row.try_get::<i64, _>("children")?).unwrap_or(1).max(1),
        attempt,
        status,
        filled_at,
        price: optional_decimal(row, "price")?,
        waited_ms: filled_at
            .map(|at| at.duration_since(sent_at).as_millis().max(0))
            .map(|ms| i64::try_from(ms).unwrap_or(0)),
        check_at: (status == "open").then(|| sent_at + FILL_CHECK),
        cancelled_at,
        latency_us,
        latency_why: why,
    })
}

/// What the records know about an order's latency.
struct LatencyFacts {
    latency_us: i64,
    attempt: u32,
    sent_at: Timestamp,
    /// When the decision's opening was priced (its first opening intent was written).
    prepared_at: Option<Timestamp>,
    sent_after: SentAfter,
}

/// What the decision sent before an order: child orders go out one at a time, each once the one before it has filled,
/// and a step once the step before it has filled (brief ALG-8 C1, C9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SentAfter {
    /// It was the decision's first order.
    Nothing,
    /// An earlier order of its own step: a child order before it.
    Order,
    /// An order of an earlier step of the decision.
    Step,
}

impl SentAfter {
    fn of(row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Ok(match (row.try_get::<bool, _>("after_step")?, row.try_get::<bool, _>("after_order")?) {
            (true, _) => Self::Step,
            (false, true) => Self::Order,
            (false, false) => Self::Nothing,
        })
    }
}

/// Rule C3: above the target, why, when the records know: sent again after its fill check; the opening waited for
/// fresh prices and the margin check (Q-17); or it waited for the step, or the child order, before it to fill.
fn latency_why(facts: &LatencyFacts) -> Option<String> {
    if facts.latency_us <= LATENCY_TARGET_US {
        return None;
    }
    if facts.attempt >= 2 {
        return Some("sent again after its fill check".to_owned());
    }
    let started_at = facts.sent_at - SignedDuration::from_micros(facts.latency_us);
    if let Some(prepared_at) = facts.prepared_at {
        let preparing = prepared_at.duration_since(started_at);
        if preparing > SignedDuration::from_micros(LATENCY_TARGET_US) {
            return Some(format!("waited {} for fresh prices and the margin check", seconds(preparing)));
        }
    }
    match facts.sent_after {
        SentAfter::Step => Some("sent once the step before it had filled".to_owned()),
        SentAfter::Order => Some("sent once the order before it had filled".to_owned()),
        SentAfter::Nothing => None,
    }
}

/// "4.10 s".
fn seconds(duration: SignedDuration) -> String {
    format!("{:.2} s", duration.as_secs_f64())
}

async fn summary(pool: &PgPool, scope: &Scope<'_>) -> Result<OrdersSummary, sqlx::Error> {
    let row = bind(
        scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) AS orders, count(*) FILTER (WHERE f.fill_id IS NOT NULL) AS filled, \
                    count(*) FILTER (WHERE f.fill_id IS NULL AND c.order_id IS NULL) AS open, \
                    count(*) FILTER (WHERE c.reason = 'not_filled_at_check') AS not_filled, \
                    count(*) FILTER (WHERE c.reason IS NOT NULL AND c.reason <> 'not_filled_at_check') AS cancelled, \
                    count(*) FILTER (WHERE o.latency_us <= {LATENCY_TARGET_US}) AS within_target {ORDER_FROM}"
        ))),
    )
    .fetch_one(pool)
    .await?;
    let count = |name: &str| row.try_get::<i64, _>(name).map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    let slowest = bind(
        scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ORDER_COLUMNS} {ORDER_FROM} ORDER BY o.latency_us DESC, o.sent_at LIMIT 1"
        ))),
    )
    .fetch_optional(pool)
    .await?;
    let slowest = match slowest {
        Some(row) => {
            let latency_us: i64 = row.try_get("latency_us")?;
            let facts = LatencyFacts {
                latency_us,
                attempt: u32::try_from(row.try_get::<i32, _>("attempt")?).unwrap_or(1),
                sent_at: row.try_get::<jiff_sqlx::Timestamp, _>("sent_at")?.to_jiff(),
                prepared_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("prepared_at")?.map(|at| at.to_jiff()),
                sent_after: SentAfter::of(&row)?,
            };
            Some(Slowest {
                run_id: row.try_get("run_id")?,
                decision_id: row.try_get("decision_id")?,
                latency_us,
                why: latency_why(&facts),
            })
        }
        None => None,
    };
    Ok(OrdersSummary {
        orders: count("orders")?,
        filled: count("filled")?,
        open: count("open")?,
        not_filled: count("not_filled")?,
        cancelled: count("cancelled")?,
        sent_nothing: 0,
        within_target: count("within_target")?,
        slowest,
    })
}

/// Rule C4: the day's openings that sent no order, for the runs and decision picked.
async fn sent_nothing(pool: &PgPool, scope: &Scope<'_>, runs: &[RunName]) -> Result<Vec<NotSent>, sqlx::Error> {
    let run_ids: Vec<Uuid> = runs.iter().map(|run| run.run_id).collect();
    let rows = sqlx::query(
        "SELECT i.created_at, i.run_id, i.decision_id, i.operation, i.outcome, i.margin_required::text AS required, \
                i.margin_available::text AS available, i.margin_freed::text AS freed, i.margin_detail \
           FROM order_intent i \
          WHERE i.run_id = ANY($1) AND i.created_at >= $2 AND i.created_at < $3 \
            AND ($4::uuid IS NULL OR i.run_id = $4) AND ($5::bigint IS NULL OR i.decision_id = $5) \
            AND i.outcome IN ('not_placed', 'margin_short', 'margin_not_checked') \
          ORDER BY i.created_at DESC",
    )
    .bind(&run_ids)
    .bind(jiff_sqlx::Timestamp::from(scope.from))
    .bind(jiff_sqlx::Timestamp::from(scope.to))
    .bind(scope.query.run_id)
    .bind(scope.query.decision_id)
    .fetch_all(pool)
    .await?;
    let mut sent_nothing = Vec::with_capacity(rows.len());
    for row in rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let outcome: String = row.try_get("outcome")?;
        let required = optional_decimal(&row, "required")?;
        let available = optional_decimal(&row, "available")?;
        let freed = optional_decimal(&row, "freed")?;
        let missing = match (outcome.as_str(), required, available) {
            ("margin_short", Some(required), Some(available)) => {
                Some((required - available - freed.unwrap_or_default()).max(Decimal::ZERO))
            }
            _ => None,
        };
        sent_nothing.push(NotSent {
            at: row.try_get::<jiff_sqlx::Timestamp, _>("created_at")?.to_jiff(),
            run_id,
            run_label: label_of(runs, run_id),
            decision_id: row.try_get("decision_id")?,
            what_for: operation_words(&row.try_get::<String, _>("operation")?),
            outcome,
            margin_required: required,
            margin_available: available,
            margin_freed: freed,
            missing,
            detail: row.try_get("margin_detail")?,
        });
    }
    Ok(sent_nothing)
}

/// "Enter Long", "Reverse to Short", "Roll", "Buy the hedge".
pub fn operation_words(operation: &str) -> String {
    use crate::runs::record::parse_direction;
    use crate::runs::words::direction_words;
    if let Some(direction) = operation.strip_prefix("enter_").and_then(parse_direction) {
        return format!("Enter {}", direction_words(direction));
    }
    if let Some(direction) = operation.strip_prefix("reverse_to_").and_then(parse_direction) {
        return format!("Reverse to {}", direction_words(direction));
    }
    match operation {
        "roll" => "Roll to the next expiry".to_owned(),
        "buy_hedge" => "Buy the hedge".to_owned(),
        "sell_hedge" => "Sell the hedge".to_owned(),
        "square_off" => "Square off".to_owned(),
        other => other.replace('_', " "),
    }
}

/// Rule A6: the decision picked, from its decision row and its opening's intent.
async fn decision_view(
    pool: &PgPool,
    scope: &Scope<'_>,
    decision_id: i64,
    runs: &[RunName],
) -> Result<Option<DecisionView>, sqlx::Error> {
    let run_ids: Vec<Uuid> = runs.iter().map(|run| run.run_id).collect();
    let Some(decision) = sqlx::query(
        "SELECT run_id, trigger::text AS trigger, action, decided_at FROM run_decision \
          WHERE decision_id = $1 AND run_id = ANY($2) AND ($3::uuid IS NULL OR run_id = $3) \
          ORDER BY decided_at LIMIT 1",
    )
    .bind(decision_id)
    .bind(&run_ids)
    .bind(scope.query.run_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let run_id: Uuid = decision.try_get("run_id")?;
    let decided_at = decision.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff();
    let opening = sqlx::query(
        "SELECT operation, created_at, expiry, strike::text AS strike, strike_table, margin_required::text AS required, \
                margin_available::text AS available, margin_freed::text AS freed \
           FROM order_intent WHERE decision_id = $1 AND run_id = $2 AND step IN ('open_legs', 'buy_hedge') \
          ORDER BY created_at LIMIT 1",
    )
    .bind(decision_id)
    .bind(run_id)
    .fetch_optional(pool)
    .await?;
    let counts = sqlx::query(
        "SELECT count(*) AS orders, count(f.fill_id) AS filled FROM paper_order o \
           LEFT JOIN paper_fill f ON f.order_id = o.order_id WHERE o.decision_id = $1 AND o.run_id = $2",
    )
    .bind(decision_id)
    .bind(run_id)
    .fetch_one(pool)
    .await?;
    let count = |name: &str| counts.try_get::<i64, _>(name).map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    let mut view = DecisionView {
        decision_id,
        run_id,
        run_label: label_of(runs, run_id),
        trigger: decision.try_get("trigger")?,
        decided_at,
        what: operation_words(&decision.try_get::<String, _>("action")?),
        prepared_ms: None,
        strike: None,
        expiry: None,
        call_price: None,
        put_price: None,
        difference: None,
        margin_required: None,
        margin_available: None,
        margin_freed: None,
        orders: count("orders")?,
        filled: count("filled")?,
    };
    if let Some(opening) = opening {
        let created_at = opening.try_get::<jiff_sqlx::Timestamp, _>("created_at")?.to_jiff();
        view.what = operation_words(&opening.try_get::<String, _>("operation")?);
        view.prepared_ms = i64::try_from(created_at.duration_since(decided_at).as_millis()).ok();
        view.strike = optional_decimal(&opening, "strike")?;
        view.expiry = opening.try_get::<Option<jiff_sqlx::Date>, _>("expiry")?.map(|date| date.to_jiff());
        view.margin_required = optional_decimal(&opening, "required")?;
        view.margin_available = optional_decimal(&opening, "available")?;
        view.margin_freed = optional_decimal(&opening, "freed")?;
        let table: Option<serde_json::Value> = opening.try_get("strike_table")?;
        if let Some(chosen) = table.as_ref().and_then(|table| chosen_row(table, view.strike)) {
            view.call_price = chosen.0;
            view.put_price = chosen.1;
            view.difference = chosen.2;
        }
    }
    Ok(Some(view))
}

/// The chosen strike's row of a stored candidate table (addendum D.4): CE price, PE price, difference.
pub fn chosen_row(
    table: &serde_json::Value,
    strike: Option<Decimal>,
) -> Option<(Option<Decimal>, Option<Decimal>, Option<Decimal>)> {
    let number = |value: &serde_json::Value| -> Option<Decimal> {
        match value {
            serde_json::Value::String(text) => text.parse().ok(),
            serde_json::Value::Number(number) => number.to_string().parse().ok(),
            _ => None,
        }
    };
    let chosen = table.get("chosen").and_then(number).or(strike)?;
    let row = table.get("rows")?.as_array()?.iter().find(|row| row.get("strike").and_then(number) == Some(chosen))?;
    let price = |leg: &str| row.get(leg).and_then(|leg| leg.get("price")).and_then(number);
    Some((price("call"), price("put"), row.get("difference").and_then(number)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(latency_ms: i64, attempt: u32, prepared_after_ms: Option<i64>, sent_after: SentAfter) -> LatencyFacts {
        let sent_at: Timestamp = "2026-12-15T03:45:04.118Z".parse().unwrap();
        let started_at = sent_at - SignedDuration::from_millis(latency_ms);
        LatencyFacts {
            latency_us: latency_ms * 1000,
            attempt,
            sent_at,
            prepared_at: prepared_after_ms.map(|ms| started_at + SignedDuration::from_millis(ms)),
            sent_after,
        }
    }

    #[test]
    fn c3_latency_above_the_target_says_why_when_the_records_know() {
        assert_eq!(latency_why(&facts(230, 1, None, SentAfter::Nothing)), None, "within the target");
        assert_eq!(
            latency_why(&facts(4110, 1, Some(4100), SentAfter::Nothing)).as_deref(),
            Some("waited 4.10 s for fresh prices and the margin check")
        );
        assert_eq!(
            latency_why(&facts(10_340, 2, None, SentAfter::Order)).as_deref(),
            Some("sent again after its fill check")
        );
        assert_eq!(
            latency_why(&facts(1200, 1, Some(100), SentAfter::Step)).as_deref(),
            Some("sent once the step before it had filled")
        );
        // Child 2 of 3 waits for child 1, which waited for its price and was sent again at its fill check: the records
        // know why child 2 went 11.25 s after the message.
        assert_eq!(
            latency_why(&facts(11_250, 1, Some(100), SentAfter::Order)).as_deref(),
            Some("sent once the order before it had filled")
        );
        assert_eq!(latency_why(&facts(900, 1, None, SentAfter::Nothing)), None, "nothing in the records says why");
    }

    #[test]
    fn a6_the_chosen_strikes_prices_come_from_the_stored_table() {
        let table = serde_json::json!({
            "spot": "24288.95", "atm": "24300", "chosen": "24300",
            "rows": [
                { "strike": "24250", "call": { "price": "226.10" }, "put": { "price": "171.45" }, "difference": "54.65" },
                { "strike": "24300", "call": { "price": "196.10" }, "put": { "price": "194.45" }, "difference": "1.65" },
            ],
        });
        let (call, put, difference) = chosen_row(&table, None).unwrap();
        assert_eq!(
            (call, put, difference),
            (Some("196.10".parse().unwrap()), Some("194.45".parse().unwrap()), Some("1.65".parse().unwrap()))
        );
    }
}
