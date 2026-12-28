//! Orders (plan p.22: "Every order sent, with status (filled, part-filled, rejected)"; flow B4.4; brief ALG-8b C1 to
//! C5; brief ALG-9b C1 to C5): one client account's paper and live orders of one IST day, one row per child order and
//! try, newest first, 100 a page, with what each was for, its trade, its status and its latency; a live order with its
//! type and price, its try, the broker's order number and its state as the broker reported it; the openings that sent
//! no order above them; and the day's counts.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, RunName, decimal, label_of, mode_text, optional_decimal, room_percent};
use super::{DayQuery, PAGE_ROWS, SortBy, words};
use crate::platform::config::TradingMode;
use crate::runs::executor::FILL_CHECK;

/// The latency target of an order, from the message or timer to sending (flow B4.4; 8a PICK 15).
pub const LATENCY_TARGET_US: i64 = 500_000;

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

/// The day's counts for the run, decision and mode picked, every status counted (rule C5; 9b C3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OrdersSummary {
    pub orders: u32,
    /// Of them, live orders (9b C3).
    pub live: u32,
    pub filled: u32,
    /// Open, or sent and not answered yet.
    pub open: u32,
    pub part_filled: u32,
    pub not_filled: u32,
    pub cancelled: u32,
    pub rejected: u32,
    pub not_found: u32,
    pub sent_nothing: u32,
    /// Orders sent within [`LATENCY_TARGET_US`].
    pub within_target: u32,
    pub slowest: Option<Slowest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slowest {
    pub run_id: Uuid,
    pub decision_id: i64,
    /// `call`, `put` or `hedge` (9b C3: "D-6120's put").
    pub leg: &'static str,
    pub latency_us: i64,
    pub why: Option<String>,
}

/// One child order, or one try of it (rules C1 to C3; 9b C1, C2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderRow {
    pub order_id: Uuid,
    /// The mode it was sent in (9b rule A3).
    pub mode: TradingMode,
    /// A live order: when it was written to go out (9a C11).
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
    /// 2 for the paper order sent again after its fill check (rule C8); a live order's try (9a C6).
    pub attempt: u32,
    /// `filled`, `open`, `not_filled` or `cancelled` (rule C2); a live order also `sent` (no answer yet),
    /// `part_filled`, `rejected`, `not_found` or `not_sent` (9b C2).
    pub status: &'static str,
    /// When it filled: a live order's last execution.
    pub filled_at: Option<Timestamp>,
    /// The best ask (a buy) or best bid (a sell) a paper order filled at; a live order's executions, weighted by their
    /// units.
    pub price: Option<Decimal>,
    /// How long it waited for a price on its side (rule C2), in milliseconds.
    pub waited_ms: Option<i64>,
    /// An open order's fill check (rule C8; a live order's: the run's Retry after from the broker's answer).
    pub check_at: Option<Timestamp>,
    /// When it was cancelled, rejected or found not to be at the broker.
    pub cancelled_at: Option<Timestamp>,
    /// From the message or timer to sending (rule C10): a live order to being written to go out.
    pub latency_us: i64,
    /// Above the target, why, when the records know (rule C3; 9b C4).
    pub latency_why: Option<String>,
    /// A live order's own facts (9b C1, C2, C4); none for a paper order.
    pub live: Option<LiveOrderView>,
}

/// What a live order was and what the broker did with it, as the app stored it (9b C1, C2, C4; rule A5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveOrderView {
    /// `limit` or `market`.
    pub order_type: String,
    pub limit_price: Option<Decimal>,
    /// The best ask (a buy) or bid (a sell) the limit came from (9a C4).
    pub best_price: Option<Decimal>,
    /// How far the limit stood from that price, in % (9b C1: "best ask 182.45 + 1%").
    pub room_percent: Option<Decimal>,
    /// "try 2 of 3" (9a C6).
    pub tries_at_most: u32,
    /// The limit tries of its child before it ("Market, after 2 limit tries", in rows stored before ALG-23).
    pub limit_tries_before: u32,
    pub broker_order_id: Option<String>,
    /// Its last state as stored (9a C11): `answered`, `open`, `part_filled`, `filled`, `cancel_sent`, `cancelled`,
    /// `rejected`, `not_sent`, `outcome_unknown`, `found` or `not_found`; `None` while it has no answer.
    pub state: Option<String>,
    /// The broker's words for a rejection or cancel, or why it was not sent.
    pub detail: Option<String>,
    pub filled_lots: u32,
    /// The broker's executions of it (one Trades row each, 9b D1).
    pub executions: u32,
    /// From sending to the broker's answer (9b C4: "broker 85 ms").
    pub answered_us: Option<i64>,
}

/// An opening that sent no order (rule C4; 9b C5: a live run's with the broker's margin figures).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotSent {
    pub at: Timestamp,
    pub mode: TradingMode,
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
    /// Its opening was sent without a margin figure (rule Y2).
    pub margin_not_known: bool,
    pub orders: u32,
    pub filled: u32,
}

/// The rows of one day for the filters, without the status filter.
struct Scope<'a> {
    query: &'a DayQuery,
    from: Timestamp,
    to: Timestamp,
}

/// Paper and live orders as one list (9b C1): the columns both have and each one's own facts. A paper order the app
/// cancelled at its fill check (rule C8, reason `not_filled_at_check`) is "Not filled"; any other cancel is "Cancelled".
/// A live order's status is worked out in the 9b C2 words from its last state, whether the app cancelled it at its
/// check and its executions.
/// The previous order of its decision says why a slow live order went when it did (9b C4).
const ORDER_SOURCE: &str = "(\
    SELECT 'paper'::text AS mode, p.order_id, p.run_id, p.run_number, p.decision_id, p.intent_id, p.account_id, \
           p.child_number, p.attempt AS try_number, p.symbol, p.expiry, p.strike, p.option_type, p.side, p.units, \
           p.lot_size, p.sent_at, p.created_at, p.latency_us, \
           CASE WHEN f.fill_id IS NOT NULL THEN 'filled' WHEN c.order_id IS NULL THEN 'open' \
                WHEN c.reason = 'not_filled_at_check' THEN 'not_filled' ELSE 'cancelled' END AS status, \
           f.price AS fill_price, f.filled_at, c.at AS ended_at, \
           NULL::text AS order_type, NULL::numeric AS limit_price, NULL::numeric AS best_price, \
           NULL::integer AS tries_at_most, NULL::text AS last_state, NULL::text AS detail, \
           NULL::text AS broker_order_id, NULL::bigint AS answered_us, NULL::timestamptz AS followed_at, \
           NULL::bigint AS filled_units, NULL::bigint AS executions, NULL::bigint AS limit_tries_before, \
           (SELECT count(*) FROM paper_order s WHERE s.decision_id = p.decision_id AND s.intent_id = p.intent_id \
              AND s.option_type = p.option_type AND s.side = p.side AND s.attempt = 1) AS children, \
           EXISTS (SELECT 1 FROM paper_order q WHERE q.decision_id = p.decision_id AND q.run_id = p.run_id \
              AND q.intent_id <> p.intent_id AND q.sent_at < p.sent_at) AS after_step, \
           EXISTS (SELECT 1 FROM paper_order q WHERE q.intent_id = p.intent_id AND q.sent_at < p.sent_at) \
              AS after_order, \
           NULL::text AS prev_option, NULL::text AS prev_purpose, NULL::boolean AS prev_same_step, \
           NULL::boolean AS prev_same_contract, NULL::integer AS prev_try, NULL::text AS prev_state \
      FROM paper_order p LEFT JOIN paper_fill f ON f.order_id = p.order_id \
      LEFT JOIN paper_cancel c ON c.order_id = p.order_id \
    UNION ALL \
    SELECT 'live', l.order_id, l.run_id, l.run_number, l.decision_id, l.intent_id, l.account_id, l.child_number, \
           l.try_number, l.symbol, l.expiry, l.strike, l.option_type, l.side, l.lots * l.lot_size, l.lot_size, \
           l.written_at, l.created_at, l.latency_us, \
           CASE WHEN s.state IS NULL THEN 'sent' WHEN s.state = 'filled' THEN 'filled' \
                WHEN s.state = 'cancelled' AND z.cancel_sent AND x.units > 0 THEN 'part_filled' \
                WHEN s.state = 'cancelled' AND z.cancel_sent THEN 'not_filled' \
                WHEN s.state IN ('cancelled', 'rejected', 'not_found', 'not_sent') THEN s.state ELSE 'open' END, \
           x.price, x.filled_at, \
           CASE WHEN s.state IN ('cancelled', 'rejected', 'not_found', 'not_sent') THEN s.at END, \
           l.order_type, l.limit_price, l.best_price, l.tries_at_most, s.state, s.detail, z.broker_order_id, \
           z.answered_us, z.followed_at, x.units, x.executions, \
           (SELECT count(*) FROM live_order t WHERE t.intent_id = l.intent_id AND t.child_number = l.child_number \
              AND t.option_type = l.option_type AND t.side = l.side AND t.try_number < l.try_number \
              AND t.order_type = 'limit'), \
           (SELECT count(*) FROM live_order t WHERE t.decision_id = l.decision_id AND t.intent_id = l.intent_id \
              AND t.option_type = l.option_type AND t.side = l.side AND t.try_number = 1), \
           NULL::boolean, NULL::boolean, \
           v.option_type, v.purpose, v.intent_id = l.intent_id, v.instrument_id = l.instrument_id, v.try_number, \
           (SELECT w.state FROM live_order_state w WHERE w.order_id = v.order_id ORDER BY w.state_id DESC LIMIT 1) \
      FROM live_order l \
      LEFT JOIN LATERAL (SELECT at, state, detail FROM live_order_state WHERE order_id = l.order_id \
                          ORDER BY state_id DESC LIMIT 1) s ON true \
      LEFT JOIN LATERAL (SELECT bool_or(state = 'cancel_sent') AS cancel_sent, \
                                (array_agg(broker_order_id ORDER BY state_id DESC) \
                                   FILTER (WHERE broker_order_id IS NOT NULL))[1] AS broker_order_id, \
                                min(latency_us) FILTER (WHERE state = 'answered') AS answered_us, \
                                min(at) FILTER (WHERE state IN ('answered', 'found')) AS followed_at \
                           FROM live_order_state WHERE order_id = l.order_id) z ON true \
      LEFT JOIN LATERAL (SELECT coalesce(sum(units), 0)::bigint AS units, count(*) AS executions, \
                                round(sum(price * units) / NULLIF(sum(units), 0), 2) AS price, \
                                max(filled_at) AS filled_at \
                           FROM live_fill WHERE order_id = l.order_id AND kind = 'order') x ON true \
      LEFT JOIN LATERAL (SELECT order_id, option_type, purpose, intent_id, instrument_id, try_number FROM live_order \
                          WHERE decision_id = l.decision_id AND run_id = l.run_id \
                            AND (written_at, created_at) < (l.written_at, l.created_at) \
                          ORDER BY written_at DESC, created_at DESC LIMIT 1) v ON true \
) o";

const ORDER_COLUMNS: &str = "o.mode, o.order_id, o.run_id, o.decision_id, o.child_number, o.try_number, o.symbol, \
     o.expiry, o.strike::text AS strike, o.option_type, o.side::text AS side, o.units, o.lot_size, o.sent_at, \
     o.latency_us, o.status, o.fill_price::text AS price, o.filled_at, o.ended_at, o.order_type, \
     o.limit_price::text AS limit_price, o.best_price::text AS best_price, o.tries_at_most, o.last_state, o.detail, \
     o.broker_order_id, o.answered_us, o.followed_at, o.filled_units, o.executions, o.limit_tries_before, o.children, \
     o.after_step, \
     o.after_order, o.prev_option, o.prev_purpose, o.prev_same_step, o.prev_same_contract, o.prev_try, o.prev_state, \
     i.operation, i.step, \
     (SELECT min(x.created_at) FROM order_intent x WHERE x.decision_id = o.decision_id AND x.run_id = o.run_id \
        AND x.step IN ('open_legs', 'buy_hedge')) AS prepared_at, \
     (SELECT r.live_retry_after_secs FROM strategy_run r WHERE r.run_id = o.run_id) AS retry_after_secs";

/// The day's orders of the account for the run, decision and mode picked ($1 to $6).
fn order_from() -> String {
    format!(
        "FROM {ORDER_SOURCE} JOIN order_intent i ON i.intent_id = o.intent_id \
         WHERE o.account_id = $1 AND o.sent_at >= $2 AND o.sent_at < $3 \
           AND ($4::uuid IS NULL OR o.run_id = $4) AND ($5::bigint IS NULL OR o.decision_id = $5) \
           AND ($6::text IS NULL OR o.mode = $6)"
    )
}

/// The status filter's SQL (9b C3): fixed text only, chosen from the query's status (standard 10.4). Open counts the
/// live orders sent and not answered yet.
fn status_condition(status: Option<&str>) -> &'static str {
    match status {
        Some("open") => " AND o.status IN ('open', 'sent')",
        Some("filled") => " AND o.status = 'filled'",
        Some("part_filled") => " AND o.status = 'part_filled'",
        Some("not_filled") => " AND o.status = 'not_filled'",
        Some("cancelled") => " AND o.status = 'cancelled'",
        Some("rejected") => " AND o.status = 'rejected'",
        Some("not_found") => " AND o.status = 'not_found'",
        _ => "",
    }
}

/// Rule A4: newest first by default; by run or latency when picked. Only fixed column names go into the SQL.
fn order_by(query: &DayQuery) -> String {
    let dir = super::direction(query.ascending);
    match query.sort {
        SortBy::Run => {
            format!("o.run_number {dir}, o.sent_at DESC, o.created_at DESC, o.child_number DESC, o.order_id")
        }
        SortBy::Latency => {
            format!("o.latency_us {dir}, o.sent_at DESC, o.created_at DESC, o.child_number DESC, o.order_id")
        }
        _ => format!("o.sent_at {dir}, o.created_at {dir}, o.child_number {dir}, o.order_id"),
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
    let source = order_from();
    let rows = bind(
        &scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ORDER_COLUMNS} {source}{condition} ORDER BY {} LIMIT {PAGE_ROWS} OFFSET {}",
            order_by(query),
            i64::from(page) * PAGE_ROWS
        ))),
    )
    .fetch_all(pool)
    .await?;
    let total: i64 =
        bind(&scope, sqlx::query(sqlx::AssertSqlSafe(format!("SELECT count(*) AS n {source}{condition}"))))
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
        .bind(mode_text(scope.query.mode))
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

/// A stored status as the screen's word (9b C2); an unknown one cannot be stored (the source's CASE).
fn status_word(status: &str) -> &'static str {
    match status {
        "filled" => "filled",
        "sent" => "sent",
        "part_filled" => "part_filled",
        "not_filled" => "not_filled",
        "cancelled" => "cancelled",
        "rejected" => "rejected",
        "not_found" => "not_found",
        "not_sent" => "not_sent",
        _ => "open",
    }
}

fn order_row(
    row: &sqlx::postgres::PgRow,
    runs: &[RunName],
    records: &AccountRecords,
    reasons: &HashMap<(Uuid, i64), String>,
) -> Result<OrderRow, sqlx::Error> {
    let order_id: Uuid = row.try_get("order_id")?;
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
    let mode = TradingMode::parse(&row.try_get::<String, _>("mode")?).unwrap_or_default();
    let units = u32::try_from(row.try_get::<i32, _>("units")?).unwrap_or_default();
    let lot_size = u32::try_from(row.try_get::<i32, _>("lot_size")?).unwrap_or(1).max(1);
    let status = status_word(&row.try_get::<String, _>("status")?);
    let filled_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("filled_at")?.map(|at| at.to_jiff());
    let cancelled_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("ended_at")?.map(|at| at.to_jiff());
    let trade = records
        .trade_of_order(order_id)
        .or_else(|| records.trade_of_decision(run_id, decision_id, step == "open_legs" || step == "buy_hedge"));
    let latency_us: i64 = row.try_get("latency_us")?;
    let attempt = u32::try_from(row.try_get::<i32, _>("try_number")?).unwrap_or(1);
    let why = latency_why(&LatencyFacts::of(row, mode)?);
    let instrument = runs
        .iter()
        .find(|run| run.run_id == run_id)
        .map_or_else(|| row.try_get::<String, _>("symbol").unwrap_or_default(), |run| run.instrument.clone());
    let live = match mode {
        TradingMode::Live => Some(live_view(row, lot_size)?),
        TradingMode::Paper => None,
    };
    let check_at = match (status, mode) {
        ("open", TradingMode::Paper) => Some(sent_at + FILL_CHECK),
        ("open", TradingMode::Live) => {
            let followed_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("followed_at")?.map(|at| at.to_jiff());
            let retry_after: Option<i32> = row.try_get("retry_after_secs")?;
            followed_at.zip(retry_after).map(|(at, secs)| at + SignedDuration::from_secs(i64::from(secs)))
        }
        _ => None,
    };
    Ok(OrderRow {
        order_id,
        mode,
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
        check_at,
        cancelled_at,
        latency_us,
        latency_why: why,
        live,
    })
}

/// A live order's own facts from its row (9b C1, C2, C4).
fn live_view(row: &sqlx::postgres::PgRow, lot_size: u32) -> Result<LiveOrderView, sqlx::Error> {
    let filled_units = row.try_get::<Option<i64>, _>("filled_units")?.unwrap_or_default();
    let (limit_price, best_price) = (optional_decimal(row, "limit_price")?, optional_decimal(row, "best_price")?);
    Ok(LiveOrderView {
        order_type: row.try_get::<Option<String>, _>("order_type")?.unwrap_or_default(),
        limit_price,
        best_price,
        room_percent: room_percent(limit_price, best_price),
        tries_at_most: row.try_get::<Option<i32>, _>("tries_at_most")?.and_then(|n| u32::try_from(n).ok()).unwrap_or(1),
        limit_tries_before: row
            .try_get::<Option<i64>, _>("limit_tries_before")?
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0),
        broker_order_id: row.try_get("broker_order_id")?,
        state: row.try_get("last_state")?,
        detail: row.try_get("detail")?,
        filled_lots: u32::try_from(filled_units / i64::from(lot_size)).unwrap_or_default(),
        executions: row.try_get::<Option<i64>, _>("executions")?.and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        answered_us: row.try_get("answered_us")?,
    })
}

/// What the records know about an order's latency.
struct LatencyFacts {
    latency_us: i64,
    /// A paper order's attempt or a live order's try.
    attempt: u32,
    live: bool,
    sent_at: Timestamp,
    /// When the decision's opening was priced (its first opening intent was written).
    prepared_at: Option<Timestamp>,
    sent_after: SentAfter,
}

impl LatencyFacts {
    fn of(row: &sqlx::postgres::PgRow, mode: TradingMode) -> Result<Self, sqlx::Error> {
        Ok(Self {
            latency_us: row.try_get("latency_us")?,
            attempt: u32::try_from(row.try_get::<i32, _>("try_number")?).unwrap_or(1),
            live: mode.is_live(),
            sent_at: row.try_get::<jiff_sqlx::Timestamp, _>("sent_at")?.to_jiff(),
            prepared_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("prepared_at")?.map(|at| at.to_jiff()),
            sent_after: SentAfter::of(row, mode)?,
        })
    }
}

/// What the decision sent before an order: child orders go out one at a time, each once the one before it has filled,
/// and a step once the step before it has filled (brief ALG-8 C1, C9); a live run's legs one after the other, the buy
/// leg first (plan rule 2; ALG-9 C4 to C7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SentAfter {
    /// It was the decision's first order.
    Nothing,
    /// A paper order: an earlier order of its own step, a child order before it.
    Order,
    /// A paper order: an order of an earlier step of the decision.
    Step,
    /// A live order: the decision's live order written before it.
    Live(Before),
}

/// The decision's live order written before a live one, and how that one stands (9b C4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    /// `call`, `put` or `hedge`.
    leg: &'static str,
    /// Of the same step as the order.
    same_step: bool,
    /// The same contract: a child order before it.
    same_contract: bool,
    try_number: u32,
    ended: Ended,
}

/// How the order before a live one stands, from its last stored state (9a C11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Filled,
    Rejected,
    Cancelled,
    NotFound,
    NotSent,
    /// Not ended as the records stand.
    Other,
}

impl Ended {
    fn of(state: Option<&str>) -> Self {
        match state {
            Some("filled") => Self::Filled,
            Some("rejected") => Self::Rejected,
            Some("cancelled") => Self::Cancelled,
            Some("not_found") => Self::NotFound,
            Some("not_sent") => Self::NotSent,
            _ => Self::Other,
        }
    }
}

impl SentAfter {
    fn of(row: &sqlx::postgres::PgRow, mode: TradingMode) -> Result<Self, sqlx::Error> {
        if mode.is_live() {
            let Some(option) = row.try_get::<Option<String>, _>("prev_option")? else {
                return Ok(Self::Nothing);
            };
            let hedge = row.try_get::<Option<String>, _>("prev_purpose")?.as_deref() == Some("hedge");
            return Ok(Self::Live(Before {
                leg: match (hedge, option.as_str()) {
                    (true, _) => "hedge",
                    (false, "put") => "put",
                    (false, _) => "call",
                },
                same_step: row.try_get::<Option<bool>, _>("prev_same_step")?.unwrap_or(false),
                same_contract: row.try_get::<Option<bool>, _>("prev_same_contract")?.unwrap_or(false),
                try_number: row.try_get::<Option<i32>, _>("prev_try")?.and_then(|n| u32::try_from(n).ok()).unwrap_or(1),
                ended: Ended::of(row.try_get::<Option<String>, _>("prev_state")?.as_deref()),
            }));
        }
        let after_step = row.try_get::<Option<bool>, _>("after_step")?.unwrap_or(false);
        let after_order = row.try_get::<Option<bool>, _>("after_order")?.unwrap_or(false);
        Ok(match (after_step, after_order) {
            (true, _) => Self::Step,
            (false, true) => Self::Order,
            (false, false) => Self::Nothing,
        })
    }
}

/// Rule C3: above the target, why, when the records know: sent again after its fill check; the opening waited for
/// fresh prices and the margin check (Q-17); or it waited for the step, or the child order, before it to fill. A live
/// order in the 9b C4 words: "try 2, after its check", "after the call filled", "after the put was whole" (its last try
/// filled the rest), "after the put was rejected".
fn latency_why(facts: &LatencyFacts) -> Option<String> {
    if facts.latency_us <= LATENCY_TARGET_US {
        return None;
    }
    if facts.attempt >= 2 {
        return Some(if facts.live {
            format!("try {}, after its check", facts.attempt)
        } else {
            "sent again after its fill check".to_owned()
        });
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
        SentAfter::Live(before) => live_why(&before),
        SentAfter::Nothing => None,
    }
}

/// 9b C4: why a live order went when it did, from the order written before it in its decision.
fn live_why(before: &Before) -> Option<String> {
    let leg = before.leg;
    match before.ended {
        Ended::Rejected => Some(format!("after the {leg} was rejected")),
        Ended::Cancelled => Some(format!("after the {leg} was cancelled")),
        Ended::NotFound => Some(format!("after the {leg} was not found at the broker")),
        Ended::NotSent => Some(format!("after the {leg} was not sent")),
        Ended::Filled if !before.same_step => Some("after the step before it filled".to_owned()),
        Ended::Filled if before.same_contract => Some("after the child before it filled".to_owned()),
        Ended::Filled if before.try_number >= 2 => Some(format!("after the {leg} was whole")),
        Ended::Filled => Some(format!("after the {leg} filled")),
        Ended::Other => None,
    }
}

/// "4.10 s".
fn seconds(duration: SignedDuration) -> String {
    format!("{:.2} s", duration.as_secs_f64())
}

/// The leg of an order row: `call`, `put` or `hedge` (9b C3: "D-6120's put").
fn leg_of(row: &sqlx::postgres::PgRow) -> Result<&'static str, sqlx::Error> {
    if row.try_get::<String, _>("step")?.ends_with("hedge") {
        return Ok("hedge");
    }
    Ok(if row.try_get::<String, _>("option_type")? == "put" { "put" } else { "call" })
}

async fn summary(pool: &PgPool, scope: &Scope<'_>) -> Result<OrdersSummary, sqlx::Error> {
    let source = order_from();
    let row = bind(
        scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) AS orders, count(*) FILTER (WHERE o.mode = 'live') AS live, \
                    count(*) FILTER (WHERE o.status = 'filled') AS filled, \
                    count(*) FILTER (WHERE o.status IN ('open', 'sent')) AS open, \
                    count(*) FILTER (WHERE o.status = 'part_filled') AS part_filled, \
                    count(*) FILTER (WHERE o.status = 'not_filled') AS not_filled, \
                    count(*) FILTER (WHERE o.status = 'cancelled') AS cancelled, \
                    count(*) FILTER (WHERE o.status = 'rejected') AS rejected, \
                    count(*) FILTER (WHERE o.status = 'not_found') AS not_found, \
                    count(*) FILTER (WHERE o.latency_us <= {LATENCY_TARGET_US}) AS within_target {source}"
        ))),
    )
    .fetch_one(pool)
    .await?;
    let count = |name: &str| row.try_get::<i64, _>(name).map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    let slowest = bind(
        scope,
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {ORDER_COLUMNS} {source} ORDER BY o.latency_us DESC, o.sent_at LIMIT 1"
        ))),
    )
    .fetch_optional(pool)
    .await?;
    let slowest = match slowest {
        Some(row) => {
            let mode = TradingMode::parse(&row.try_get::<String, _>("mode")?).unwrap_or_default();
            let facts = LatencyFacts::of(&row, mode)?;
            Some(Slowest {
                run_id: row.try_get("run_id")?,
                decision_id: row.try_get("decision_id")?,
                leg: leg_of(&row)?,
                latency_us: facts.latency_us,
                why: latency_why(&facts),
            })
        }
        None => None,
    };
    Ok(OrdersSummary {
        orders: count("orders")?,
        live: count("live")?,
        filled: count("filled")?,
        open: count("open")?,
        part_filled: count("part_filled")?,
        not_filled: count("not_filled")?,
        cancelled: count("cancelled")?,
        rejected: count("rejected")?,
        not_found: count("not_found")?,
        sent_nothing: 0,
        within_target: count("within_target")?,
        slowest,
    })
}

/// Rule C4: the day's openings that sent no order, for the runs, decision and mode picked (9b C5: a live run's with
/// the broker's margin figures).
async fn sent_nothing(pool: &PgPool, scope: &Scope<'_>, runs: &[RunName]) -> Result<Vec<NotSent>, sqlx::Error> {
    let run_ids: Vec<Uuid> = runs.iter().map(|run| run.run_id).collect();
    let rows = sqlx::query(
        "SELECT i.created_at, i.mode::text AS mode, i.run_id, i.decision_id, i.operation, i.outcome, \
                i.margin_required::text AS required, i.margin_available::text AS available, \
                i.margin_freed::text AS freed, i.margin_detail \
           FROM order_intent i \
          WHERE i.run_id = ANY($1) AND i.created_at >= $2 AND i.created_at < $3 \
            AND ($4::uuid IS NULL OR i.run_id = $4) AND ($5::bigint IS NULL OR i.decision_id = $5) \
            AND ($6::text IS NULL OR i.mode::text = $6) \
            AND i.outcome IN ('not_placed', 'margin_short', 'margin_not_checked') \
          ORDER BY i.created_at DESC",
    )
    .bind(&run_ids)
    .bind(jiff_sqlx::Timestamp::from(scope.from))
    .bind(jiff_sqlx::Timestamp::from(scope.to))
    .bind(scope.query.run_id)
    .bind(scope.query.decision_id)
    .bind(mode_text(scope.query.mode))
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
            mode: TradingMode::parse(&row.try_get::<String, _>("mode")?).unwrap_or_default(),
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
                margin_available::text AS available, margin_freed::text AS freed, \
                (outcome = 'placed' AND margin_required IS NULL) AS margin_not_known \
           FROM order_intent WHERE decision_id = $1 AND run_id = $2 AND step IN ('open_legs', 'buy_hedge') \
          ORDER BY created_at LIMIT 1",
    )
    .bind(decision_id)
    .bind(run_id)
    .fetch_optional(pool)
    .await?;
    let counts = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) AS orders, count(*) FILTER (WHERE o.status = 'filled') AS filled FROM {ORDER_SOURCE} \
          WHERE o.decision_id = $1 AND o.run_id = $2"
    )))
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
        margin_not_known: false,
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
        view.margin_not_known = opening.try_get("margin_not_known")?;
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
            live: matches!(sent_after, SentAfter::Live(_)),
            sent_at,
            prepared_at: prepared_after_ms.map(|ms| started_at + SignedDuration::from_millis(ms)),
            sent_after,
        }
    }

    fn before(leg: &'static str, same_step: bool, same_contract: bool, try_number: u32, ended: Ended) -> SentAfter {
        SentAfter::Live(Before { leg, same_step, same_contract, try_number, ended })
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
    fn u_c4_a_slow_live_order_says_why_in_the_brokers_order_of_things() {
        // The 9b preview's day: the put went 1.289 s after the message because the call is bought first (plan rule 2).
        let after_call = before("call", true, false, 1, Ended::Filled);
        assert_eq!(latency_why(&facts(1289, 1, Some(150), after_call)).as_deref(), Some("after the call filled"));
        assert_eq!(latency_why(&facts(236, 1, Some(150), SentAfter::Nothing)), None, "within the target");
        // Sent again at the new best price (9a C6): each try is its own row.
        let after_try = before("put", true, true, 1, Ended::Cancelled);
        assert_eq!(latency_why(&facts(11_943, 2, Some(150), after_try)).as_deref(), Some("try 2, after its check"));
        assert_eq!(latency_why(&facts(22_500, 3, Some(150), after_try)).as_deref(), Some("try 3, after its check"));
        // The put's second try filled the rest of it, then the call went.
        let whole = before("put", true, false, 2, Ended::Filled);
        assert_eq!(latency_why(&facts(11_854, 1, Some(150), whole)).as_deref(), Some("after the put was whole"));
        // The broker rejected the put: the lone call is sold back (plan rule 3).
        let rejected = before("put", false, false, 1, Ended::Rejected);
        assert_eq!(latency_why(&facts(2290, 1, Some(150), rejected)).as_deref(), Some("after the put was rejected"));
        let next_step = before("hedge", false, false, 1, Ended::Filled);
        assert_eq!(
            latency_why(&facts(900, 1, Some(150), next_step)).as_deref(),
            Some("after the step before it filled")
        );
        let child = before("call", true, true, 1, Ended::Filled);
        assert_eq!(latency_why(&facts(900, 1, Some(150), child)).as_deref(), Some("after the child before it filled"));
        assert_eq!(
            latency_why(&facts(4110, 1, Some(4100), after_call)).as_deref(),
            Some("waited 4.10 s for fresh prices and the margin check")
        );
        let open = before("call", true, false, 1, Ended::Other);
        assert_eq!(latency_why(&facts(900, 1, Some(150), open)), None, "nothing in the records says why");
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
