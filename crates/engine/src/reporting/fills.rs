//! Trades (plan p.22: "Every fill received from the broker", "Match fills with orders"; flow B4.5; brief ALG-8b D1 to
//! D4; brief ALG-9b D1 to D3): one client account's paper fills and live executions of one IST day, one row per fill,
//! newest first, 100 a page; a paper fill with the quote it used and the order it filled, a live execution with the
//! broker's trade number and its order (the broker's order number, its try and how many of its lots had filled); a
//! settlement at expiry, or a position taken from the broker by Check positions, is a fill with no order.

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, RunName, decimal, label_of, mode_text, optional_decimal};
use super::{DayQuery, PAGE_ROWS, SortBy, words};
use crate::platform::config::TradingMode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradesPage {
    pub account_id: Uuid,
    pub day: Date,
    pub runs: Vec<RunName>,
    pub summary: FillsSummary,
    pub rows: Vec<TradeFillRow>,
    pub total: u32,
    pub page: u32,
    pub page_rows: u32,
}

/// The match of the day's fills with their orders (rule D3; 9b D3), for the run, decision and mode picked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FillsSummary {
    pub fills: u32,
    /// Of them, live executions and positions taken from the broker (9b D3).
    pub live: u32,
    /// Fills that name their order (every order fill does).
    pub matched: u32,
    /// The orders those fills filled, each counted once (9b D3: "4 executions for 3 orders").
    pub orders: u32,
    /// Fills with no order: settlements at expiry.
    pub settlements: u32,
    /// Fills with no order: live positions taken from the broker by Check positions (9b D2).
    pub taken: u32,
    /// The day's orders without a fill: open, not filled, cancelled; live also rejected or not found (9b D3).
    pub orders_without_fill: u32,
}

/// One fill (rules D1, D2; 9b D1, D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeFillRow {
    pub fill_id: Uuid,
    /// The mode it was made in (9b A3).
    pub mode: TradingMode,
    /// A live execution: the exchange's time of it.
    pub filled_at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
    pub decision_id: i64,
    pub trade: Option<u32>,
    pub contract: String,
    /// `bought`, `sold`, or at expiry `settled_bought` (a sold line bought back) or `settled_sold` (rule D2).
    pub side: &'static str,
    pub lots: Option<u32>,
    pub units: u32,
    pub price: Decimal,
    /// `ask`, `bid` or `expiry`; a live execution `execution`, a position taken by Check positions `taken` (9b D2).
    pub quote: &'static str,
    /// The exchange time of the quote it used.
    pub quote_at: Option<Timestamp>,
    /// A settlement's spot.
    pub spot: Option<Decimal>,
    pub order_id: Option<Uuid>,
    /// When its order was sent (a live order: written to go out).
    pub sent_at: Option<Timestamp>,
    pub child: Option<u32>,
    pub children: Option<u32>,
    /// A paper order's attempt; a live order's try.
    pub attempt: Option<u32>,
    /// From sending to the fill, in milliseconds.
    pub after_sending_ms: Option<i64>,
    /// A live execution: the broker's trade number (9b D1).
    pub trade_number: Option<String>,
    /// A live execution's order: the broker's order number (9b D1).
    pub broker_order_id: Option<String>,
    pub tries_at_most: Option<u32>,
    /// A live order's lots, and how many of them had filled with this execution ("2 of 5 lots", 9b D1).
    pub order_lots: Option<u32>,
    pub lots_so_far: Option<u32>,
    /// Its number among its order's executions: 2 and on read "3 of 5 lots now".
    pub execution: Option<u32>,
}

/// Paper fills and live executions as one list (9b D1): the columns both have and each one's own facts.
const FILL_SOURCE: &str = "(\
    SELECT 'paper'::text AS mode, f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.account_id, f.symbol, \
           f.expiry, f.strike, f.option_type, f.side, f.units, f.price, f.quote_at, f.spot, f.filled_at, f.created_at, \
           o.sent_at, o.child_number, o.attempt AS try_number, o.lot_size, \
           (SELECT count(*) FROM paper_order s WHERE s.decision_id = o.decision_id AND s.intent_id = o.intent_id \
              AND s.option_type = o.option_type AND s.side = o.side AND s.attempt = 1) AS children, \
           NULL::text AS trade_number, NULL::text AS broker_order_id, NULL::integer AS tries_at_most, \
           NULL::integer AS order_lots, NULL::bigint AS units_so_far, NULL::bigint AS execution \
      FROM paper_fill f LEFT JOIN paper_order o ON o.order_id = f.order_id \
    UNION ALL \
    SELECT 'live', f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.account_id, f.symbol, f.expiry, f.strike, \
           f.option_type, f.side, f.units, f.price, NULL::timestamptz, NULL::numeric, f.filled_at, f.created_at, \
           o.written_at, o.child_number, o.try_number, f.lot_size, \
           (SELECT count(*) FROM live_order t WHERE t.decision_id = o.decision_id AND t.intent_id = o.intent_id \
              AND t.option_type = o.option_type AND t.side = o.side AND t.try_number = 1), \
           f.trade_number, \
           (SELECT b.broker_order_id FROM live_order_state b WHERE b.order_id = o.order_id \
               AND b.broker_order_id IS NOT NULL ORDER BY b.state_id DESC LIMIT 1), \
           o.tries_at_most, o.lots, \
           (SELECT sum(g.units) FROM live_fill g WHERE g.order_id = f.order_id \
               AND (g.filled_at, g.created_at) <= (f.filled_at, f.created_at)), \
           (SELECT count(*) FROM live_fill g WHERE g.order_id = f.order_id \
               AND (g.filled_at, g.created_at) <= (f.filled_at, f.created_at)) \
      FROM live_fill f LEFT JOIN live_order o ON o.order_id = f.order_id \
) f";

/// The day's fills of the account for the run, decision and mode picked ($1 to $6).
fn fill_from() -> String {
    format!(
        "FROM {FILL_SOURCE} \
         WHERE f.account_id = $1 AND f.filled_at >= $2 AND f.filled_at < $3 \
           AND ($4::uuid IS NULL OR f.run_id = $4) AND ($5::bigint IS NULL OR f.decision_id = $5) \
           AND ($6::text IS NULL OR f.mode = $6)"
    )
}

/// The day's orders, paper and live, that no fill names (rule D3; 9b D3), for the same filters.
const UNFILLED: &str = "SELECT count(*) AS n FROM (\
    SELECT o.order_id, o.account_id, o.run_id, o.decision_id, o.sent_at, 'paper'::text AS mode FROM paper_order o \
     WHERE NOT EXISTS (SELECT 1 FROM paper_fill f WHERE f.order_id = o.order_id) \
    UNION ALL \
    SELECT o.order_id, o.account_id, o.run_id, o.decision_id, o.written_at, 'live' FROM live_order o \
     WHERE NOT EXISTS (SELECT 1 FROM live_fill f WHERE f.order_id = o.order_id) \
) o WHERE o.account_id = $1 AND o.sent_at >= $2 AND o.sent_at < $3 \
      AND ($4::uuid IS NULL OR o.run_id = $4) AND ($5::bigint IS NULL OR o.decision_id = $5) \
      AND ($6::text IS NULL OR o.mode = $6)";

/// Rule A4: newest first by default; by run or price when picked. Only fixed column names go into the SQL.
fn fill_order_by(query: &DayQuery) -> String {
    let dir = super::direction(query.ascending);
    match query.sort {
        SortBy::Run => format!(
            "(SELECT r.run_number FROM strategy_run r WHERE r.run_id = f.run_id) {dir}, f.filled_at DESC, \
             f.created_at DESC"
        ),
        SortBy::Price => format!("f.price {dir}, f.filled_at DESC, f.created_at DESC"),
        _ => format!("f.filled_at {dir}, f.created_at {dir}"),
    }
}

pub async fn read(
    pool: &PgPool,
    query: &DayQuery,
    day: Date,
    (from, to): (Timestamp, Timestamp),
    runs: Vec<RunName>,
) -> Result<TradesPage, sqlx::Error> {
    let page = query.page.unwrap_or(0);
    let bind = |sql: String| {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(query.account_id)
            .bind(jiff_sqlx::Timestamp::from(from))
            .bind(jiff_sqlx::Timestamp::from(to))
            .bind(query.run_id)
            .bind(query.decision_id)
            .bind(mode_text(query.mode))
    };
    let source = fill_from();
    let rows = bind(format!(
        "SELECT f.mode, f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.symbol, f.expiry, \
                f.strike::text AS strike, f.option_type, f.side::text AS side, f.units, f.price::text AS price, \
                f.quote_at, f.spot::text AS spot, f.filled_at, f.sent_at, f.child_number, f.try_number, f.lot_size, \
                f.children, f.trade_number, f.broker_order_id, f.tries_at_most, f.order_lots, f.units_so_far, \
                f.execution \
           {source} ORDER BY {} LIMIT {PAGE_ROWS} OFFSET {}",
        fill_order_by(query),
        i64::from(page) * PAGE_ROWS
    ))
    .fetch_all(pool)
    .await?;
    let counts = bind(format!(
        "SELECT count(*) AS fills, count(*) FILTER (WHERE f.mode = 'live') AS live, \
                count(*) FILTER (WHERE f.kind = 'order') AS matched, \
                count(DISTINCT f.order_id) FILTER (WHERE f.kind = 'order') AS orders, \
                count(*) FILTER (WHERE f.kind = 'expiry_settlement') AS settlements, \
                count(*) FILTER (WHERE f.kind = 'adjustment') AS taken {source}"
    ))
    .fetch_one(pool)
    .await?;
    let unfilled: i64 = bind(UNFILLED.to_owned()).fetch_one(pool).await?.try_get("n")?;
    let mut run_ids: Vec<Uuid> = rows.iter().map(|row| row.try_get("run_id")).collect::<Result<_, _>>()?;
    run_ids.sort_unstable();
    run_ids.dedup();
    let records = AccountRecords::read(pool, &run_ids).await?;
    let mut fill_rows = Vec::with_capacity(rows.len());
    for row in &rows {
        fill_rows.push(fill_row(row, &runs, &records)?);
    }
    let count = |name: &str| counts.try_get::<i64, _>(name).map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    let summary = FillsSummary {
        fills: count("fills")?,
        live: count("live")?,
        matched: count("matched")?,
        orders: count("orders")?,
        settlements: count("settlements")?,
        taken: count("taken")?,
        orders_without_fill: u32::try_from(unfilled).unwrap_or(u32::MAX),
    };
    let summary_total = summary.fills;
    Ok(TradesPage {
        account_id: query.account_id,
        day,
        runs,
        summary,
        rows: fill_rows,
        total: summary_total,
        page,
        page_rows: u32::try_from(PAGE_ROWS).unwrap_or(100),
    })
}

fn fill_row(
    row: &sqlx::postgres::PgRow,
    runs: &[RunName],
    records: &AccountRecords,
) -> Result<TradeFillRow, sqlx::Error> {
    let fill_id: Uuid = row.try_get("fill_id")?;
    let run_id: Uuid = row.try_get("run_id")?;
    let mode = TradingMode::parse(&row.try_get::<String, _>("mode")?).unwrap_or_default();
    let kind: String = row.try_get("kind")?;
    let is_settlement = kind == "expiry_settlement";
    let is_buy = row.try_get::<String, _>("side")? == "buy";
    let filled_at = row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff();
    let sent_at = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("sent_at")?.map(|at| at.to_jiff());
    let units = u32::try_from(row.try_get::<i32, _>("units")?).unwrap_or_default();
    let lot_size = row.try_get::<Option<i32>, _>("lot_size")?.and_then(|size| u32::try_from(size).ok());
    let option = if row.try_get::<String, _>("option_type")? == "put" {
        domain::orders::OptionType::Put
    } else {
        domain::orders::OptionType::Call
    };
    let expiry = row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff();
    let instrument = runs
        .iter()
        .find(|run| run.run_id == run_id)
        .map_or_else(|| row.try_get::<String, _>("symbol").unwrap_or_default(), |run| run.instrument.clone());
    let quote = match (is_settlement, kind.as_str(), mode, is_buy) {
        (true, ..) => "expiry",
        (false, "adjustment", ..) => "taken",
        (false, _, TradingMode::Live, _) => "execution",
        (false, _, TradingMode::Paper, true) => "ask",
        (false, _, TradingMode::Paper, false) => "bid",
    };
    let lots_of =
        |units: u32| lot_size.filter(|size| *size > 0 && units.is_multiple_of(*size)).map(|size| units / size);
    let units_so_far = row.try_get::<Option<i64>, _>("units_so_far")?.and_then(|n| u32::try_from(n).ok());
    Ok(TradeFillRow {
        fill_id,
        mode,
        filled_at,
        run_id,
        run_label: label_of(runs, run_id),
        decision_id: row.try_get("decision_id")?,
        trade: records.trade_of_fill(fill_id),
        contract: words::contract(&instrument, expiry, decimal(row, "strike")?, option),
        side: match (is_settlement, is_buy) {
            (true, true) => "settled_bought",
            (true, false) => "settled_sold",
            (false, true) => "bought",
            (false, false) => "sold",
        },
        lots: lots_of(units),
        units,
        price: decimal(row, "price")?,
        quote,
        quote_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("quote_at")?.map(|at| at.to_jiff()),
        spot: optional_decimal(row, "spot")?,
        order_id: row.try_get("order_id")?,
        sent_at,
        child: row.try_get::<Option<i32>, _>("child_number")?.and_then(|n| u32::try_from(n).ok()),
        children: row.try_get::<Option<i64>, _>("children")?.and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0),
        attempt: row.try_get::<Option<i32>, _>("try_number")?.and_then(|n| u32::try_from(n).ok()),
        after_sending_ms: sent_at
            .and_then(|sent_at| i64::try_from(filled_at.duration_since(sent_at).as_millis()).ok())
            .map(|ms| ms.max(0)),
        trade_number: row.try_get("trade_number")?,
        broker_order_id: row.try_get("broker_order_id")?,
        tries_at_most: row.try_get::<Option<i32>, _>("tries_at_most")?.and_then(|n| u32::try_from(n).ok()),
        order_lots: row.try_get::<Option<i32>, _>("order_lots")?.and_then(|n| u32::try_from(n).ok()),
        lots_so_far: units_so_far.and_then(lots_of),
        execution: row.try_get::<Option<i64>, _>("execution")?.and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0),
    })
}
