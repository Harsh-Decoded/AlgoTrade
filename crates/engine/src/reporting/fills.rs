//! Trades (plan p.22: "Every fill received from the broker", "Match fills with orders"; flow B4.5; brief ALG-8b D1 to
//! D4): one client account's fills of one IST day, one row per fill, newest first, 100 a page, each with the quote it
//! used and the order it filled; a settlement at expiry is a fill with no order.

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, RunName, decimal, label_of, optional_decimal};
use super::{DayQuery, PAGE_ROWS, SortBy, words};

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

/// The match of the day's fills with their orders (rule D3), for the run (and decision) picked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FillsSummary {
    pub fills: u32,
    /// Fills that name their order (every order fill does).
    pub matched: u32,
    /// Fills with no order: settlements at expiry only.
    pub settlements: u32,
    /// The day's orders without a fill: open, not filled or cancelled.
    pub orders_without_fill: u32,
}

/// One fill (rules D1, D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeFillRow {
    pub fill_id: Uuid,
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
    /// `ask`, `bid` or `expiry`.
    pub quote: &'static str,
    /// The exchange time of the quote it used.
    pub quote_at: Option<Timestamp>,
    /// A settlement's spot.
    pub spot: Option<Decimal>,
    pub order_id: Option<Uuid>,
    pub sent_at: Option<Timestamp>,
    pub child: Option<u32>,
    pub children: Option<u32>,
    pub attempt: Option<u32>,
    /// From sending to the fill, in milliseconds.
    pub after_sending_ms: Option<i64>,
}

const FILL_FROM: &str = "FROM paper_fill f LEFT JOIN paper_order o ON o.order_id = f.order_id \
     WHERE f.account_id = $1 AND f.filled_at >= $2 AND f.filled_at < $3 \
       AND ($4::uuid IS NULL OR f.run_id = $4) AND ($5::bigint IS NULL OR f.decision_id = $5)";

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
    };
    let rows = bind(format!(
        "SELECT f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.symbol, f.expiry, f.strike::text AS strike, \
                f.option_type, f.side::text AS side, f.units, f.price::text AS price, f.quote_at, f.spot::text AS spot, \
                f.filled_at, o.sent_at, o.child_number, o.attempt, o.lot_size, \
                (SELECT count(*) FROM paper_order s WHERE s.decision_id = o.decision_id AND s.intent_id = o.intent_id \
                   AND s.option_type = o.option_type AND s.side = o.side AND s.attempt = 1) AS children \
           {FILL_FROM} ORDER BY {} LIMIT {PAGE_ROWS} OFFSET {}",
        fill_order_by(query),
        i64::from(page) * PAGE_ROWS
    ))
    .fetch_all(pool)
    .await?;
    let counts = bind(format!(
        "SELECT count(*) AS fills, count(*) FILTER (WHERE f.kind = 'order') AS matched, \
                count(*) FILTER (WHERE f.kind = 'expiry_settlement') AS settlements {FILL_FROM}"
    ))
    .fetch_one(pool)
    .await?;
    let unfilled: i64 = sqlx::query(
        "SELECT count(*) AS n FROM paper_order o \
          WHERE o.account_id = $1 AND o.sent_at >= $2 AND o.sent_at < $3 \
            AND ($4::uuid IS NULL OR o.run_id = $4) AND ($5::bigint IS NULL OR o.decision_id = $5) \
            AND NOT EXISTS (SELECT 1 FROM paper_fill f WHERE f.order_id = o.order_id)",
    )
    .bind(query.account_id)
    .bind(jiff_sqlx::Timestamp::from(from))
    .bind(jiff_sqlx::Timestamp::from(to))
    .bind(query.run_id)
    .bind(query.decision_id)
    .fetch_one(pool)
    .await?
    .try_get("n")?;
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
        matched: count("matched")?,
        settlements: count("settlements")?,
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
    let is_settlement = row.try_get::<String, _>("kind")? == "expiry_settlement";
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
    let quote = match (is_settlement, is_buy) {
        (true, _) => "expiry",
        (false, true) => "ask",
        (false, false) => "bid",
    };
    Ok(TradeFillRow {
        fill_id,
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
        lots: lot_size.filter(|size| *size > 0 && units.is_multiple_of(*size)).map(|size| units / size),
        units,
        price: decimal(row, "price")?,
        quote,
        quote_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("quote_at")?.map(|at| at.to_jiff()),
        spot: optional_decimal(row, "spot")?,
        order_id: row.try_get("order_id")?,
        sent_at,
        child: row.try_get::<Option<i32>, _>("child_number")?.and_then(|n| u32::try_from(n).ok()),
        children: row.try_get::<Option<i64>, _>("children")?.and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0),
        attempt: row.try_get::<Option<i32>, _>("attempt")?.and_then(|n| u32::try_from(n).ok()),
        after_sending_ms: sent_at
            .and_then(|sent_at| i64::try_from(filled_at.duration_since(sent_at).as_millis()).ok())
            .map(|ms| ms.max(0)),
    })
}
