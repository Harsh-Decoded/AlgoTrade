//! The paper adapter (plan p.6 "in paper mode every step is the same, except that fills are virtual", p.22; brief
//! ALG-8 C7 to C9, E7 to E9, PICKs 12 to 14, 22 to 24; addendum C.11): paper periods, orders, fills and cancels in the
//! database, and the paper ledger worked out from the fills. Nothing here reaches the broker (rule H1).
//!
//! Lines are never stored: each run's line in a contract is the sum of its fills (average cost, domain
//! [`LedgerLine`]), so the ledger can never disagree with the fills it is made of.

use std::collections::{BTreeMap, HashMap};

use domain::orders::{OptionType, OrderSide};
use domain::paper::LedgerLine;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::brokers::xts::{InstrumentRef, Segment};
use crate::platform::config::TradingMode;
use crate::runs::record::Contract;

/// One period of a client account's paper ledger (rule E9): the paper money it started with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Period {
    pub period_id: Uuid,
    pub account_id: Uuid,
    pub number: i32,
    pub money: Decimal,
    pub started_at: Timestamp,
}

/// What an order is for (rule C9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Leg,
    Hedge,
    /// Check positions squared off a line the record did not hold (rule F4).
    Leftover,
}

impl Purpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Purpose::Leg => "leg",
            Purpose::Hedge => "hedge",
            Purpose::Leftover => "leftover",
        }
    }
}

/// A paper order as written before it is "sent" (rule C9, PICK 14).
#[derive(Debug, Clone)]
pub struct PaperOrder {
    pub order_id: Uuid,
    pub run_id: Uuid,
    pub run_number: i32,
    pub decision_id: i64,
    pub intent_id: Uuid,
    pub account_id: Uuid,
    pub period_id: Uuid,
    pub purpose: Purpose,
    pub child_number: u32,
    pub attempt: u8,
    pub contract: Contract,
    pub side: OrderSide,
    pub units: u32,
    pub sent_at: Timestamp,
    pub latency_us: i64,
    pub trace_id: Uuid,
}

/// A fill: of an order at its best bid or ask (rule C7), or a settlement at expiry (rule D8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fill {
    pub fill_id: Uuid,
    /// `order` or `expiry_settlement`.
    pub kind: &'static str,
    pub order_id: Option<Uuid>,
    pub run_id: Uuid,
    pub decision_id: i64,
    pub account_id: Uuid,
    pub period_id: Uuid,
    pub segment: Option<Segment>,
    pub instrument_id: u64,
    pub symbol: String,
    pub expiry: Date,
    pub strike: Decimal,
    pub option: OptionType,
    pub side: OrderSide,
    pub units: u32,
    pub lot_size: Option<u32>,
    pub price: Decimal,
    pub quote_at: Option<Timestamp>,
    pub spot: Option<Decimal>,
    pub filled_at: Timestamp,
}

impl Fill {
    /// Paper or live: a live run's fill belongs to no paper period (`runs::live::read_fills` reads it with the nil
    /// period), so paper money never counts it (brief ALG-9 B5, part 9b rule A3).
    pub fn mode(&self) -> TradingMode {
        if self.period_id.is_nil() { TradingMode::Live } else { TradingMode::Paper }
    }
}

/// Writes a paper order before it goes out (rule C9: no order exists that is not in the database).
pub async fn write_order(conn: &mut PgConnection, order: &PaperOrder) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO paper_order (order_id, run_id, run_number, decision_id, intent_id, account_id, period_id, purpose, \
         child_number, attempt, exchange_segment, instrument_id, symbol, expiry, strike, option_type, side, units, \
         lot_size, sent_at, latency_us, mode, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, \
         $14, $15::numeric, $16, $17::order_side, $18, $19, $20, $21, 'paper', $22)",
    )
    .bind(order.order_id)
    .bind(order.run_id)
    .bind(order.run_number)
    .bind(order.decision_id)
    .bind(order.intent_id)
    .bind(order.account_id)
    .bind(order.period_id)
    .bind(order.purpose.as_str())
    .bind(i32::try_from(order.child_number).unwrap_or(i32::MAX))
    .bind(i32::from(order.attempt))
    .bind(&order.contract.segment)
    .bind(i64::try_from(order.contract.instrument_id).unwrap_or(i64::MAX))
    .bind(&order.contract.symbol)
    .bind(jiff_sqlx::Date::from(order.contract.expiry))
    .bind(order.contract.strike.to_string())
    .bind(&order.contract.option)
    .bind(order.side.as_str())
    .bind(i32::try_from(order.units).unwrap_or(i32::MAX))
    .bind(i32::try_from(order.contract.lot_size).unwrap_or(i32::MAX))
    .bind(jiff_sqlx::Timestamp::from(order.sent_at))
    .bind(order.latency_us.max(0))
    .bind(order.trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes a fill (rule C7) or a settlement (rule D8).
pub async fn write_fill(conn: &mut PgConnection, fill: &Fill, trace_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO paper_fill (fill_id, kind, order_id, run_id, decision_id, account_id, period_id, instrument_id, \
         symbol, expiry, strike, option_type, side, units, price, quote_at, spot, filled_at, mode, trace_id) VALUES \
         ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::numeric, $12, $13::order_side, $14, $15::numeric, $16, \
         $17::numeric, $18, 'paper', $19)",
    )
    .bind(fill.fill_id)
    .bind(fill.kind)
    .bind(fill.order_id)
    .bind(fill.run_id)
    .bind(fill.decision_id)
    .bind(fill.account_id)
    .bind(fill.period_id)
    .bind(i64::try_from(fill.instrument_id).unwrap_or(i64::MAX))
    .bind(&fill.symbol)
    .bind(jiff_sqlx::Date::from(fill.expiry))
    .bind(fill.strike.to_string())
    .bind(crate::runs::record::option_name(fill.option))
    .bind(fill.side.as_str())
    .bind(i32::try_from(fill.units).unwrap_or(i32::MAX))
    .bind(fill.price.to_string())
    .bind(fill.quote_at.map(jiff_sqlx::Timestamp::from))
    .bind(fill.spot.map(|spot| spot.to_string()))
    .bind(jiff_sqlx::Timestamp::from(fill.filled_at))
    .bind(trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes the cancel of an order not filled at its fill check (rule C8).
pub async fn write_cancel(
    conn: &mut PgConnection,
    order_id: Uuid,
    at: Timestamp,
    reason: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO paper_cancel (order_id, at, reason) VALUES ($1, $2, $3)")
        .bind(order_id)
        .bind(jiff_sqlx::Timestamp::from(at))
        .bind(reason)
        .execute(conn)
        .await?;
    Ok(())
}

/// Each account's period in use: its newest (rule E9).
pub async fn current_periods(pool: &PgPool) -> Result<HashMap<Uuid, Period>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (account_id) period_id, account_id, number, money::text AS money, started_at \
         FROM paper_period ORDER BY account_id, number DESC",
    )
    .fetch_all(pool)
    .await?;
    let mut periods = HashMap::new();
    for row in rows {
        let period = period_of(&row)?;
        periods.insert(period.account_id, period);
    }
    Ok(periods)
}

/// Every period of an account, newest first.
pub async fn periods_of(pool: &PgPool, account_id: Uuid) -> Result<Vec<Period>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT period_id, account_id, number, money::text AS money, started_at FROM paper_period \
         WHERE account_id = $1 ORDER BY number DESC",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;
    rows.iter().map(period_of).collect()
}

fn period_of(row: &sqlx::postgres::PgRow) -> Result<Period, sqlx::Error> {
    Ok(Period {
        period_id: row.try_get("period_id")?,
        account_id: row.try_get("account_id")?,
        number: row.try_get("number")?,
        money: decimal(row, "money")?,
        started_at: row.try_get::<jiff_sqlx::Timestamp, _>("started_at")?.to_jiff(),
    })
}

/// Adds a period (rule E9): the first one when paper money is set, or a new one. The caller has checked that nothing
/// is open on the account's ledger, and writes the audit entry in the same transaction.
pub async fn add_period(
    conn: &mut PgConnection,
    account_id: Uuid,
    money: Decimal,
    at: Timestamp,
) -> Result<Period, sqlx::Error> {
    let number: i32 = sqlx::query_scalar("SELECT COALESCE(MAX(number), 0) + 1 FROM paper_period WHERE account_id = $1")
        .bind(account_id)
        .fetch_one(&mut *conn)
        .await?;
    let period = Period { period_id: Uuid::new_v4(), account_id, number, money, started_at: at };
    sqlx::query(
        "INSERT INTO paper_period (period_id, account_id, number, money, started_at) VALUES ($1, $2, $3, $4::numeric, $5)",
    )
    .bind(period.period_id)
    .bind(account_id)
    .bind(number)
    .bind(money.to_string())
    .bind(jiff_sqlx::Timestamp::from(at))
    .execute(conn)
    .await?;
    Ok(period)
}

/// Fills, oldest first: of the given runs (all periods), or of one period. Each order fill carries its order's
/// segment and lot size.
pub async fn read_fills(pool: &PgPool, filter: FillFilter<'_>) -> Result<Vec<Fill>, sqlx::Error> {
    let base = "SELECT f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.account_id, f.period_id, \
                f.instrument_id, o.exchange_segment, o.lot_size, f.symbol, f.expiry, f.strike::text AS strike, \
                f.option_type, f.side::text AS side, f.units, f.price::text AS price, f.quote_at, \
                f.spot::text AS spot, f.filled_at \
                FROM paper_fill f LEFT JOIN paper_order o ON o.order_id = f.order_id";
    let rows = match filter {
        FillFilter::Runs(runs) => {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "{base} WHERE f.run_id = ANY($1) ORDER BY f.filled_at, f.created_at"
            )))
            .bind(runs)
            .fetch_all(pool)
            .await?
        }
        FillFilter::Period(period_id) => {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "{base} WHERE f.period_id = $1 ORDER BY f.filled_at, f.created_at"
            )))
            .bind(period_id)
            .fetch_all(pool)
            .await?
        }
    };
    rows.iter().map(fill_of).collect()
}

/// A period's newest fills, newest first, at most `limit` (the Paper trading screen, brief ALG-8 E7).
pub async fn newest_fills(pool: &PgPool, period_id: Uuid, limit: i64) -> Result<Vec<Fill>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT f.fill_id, f.kind, f.order_id, f.run_id, f.decision_id, f.account_id, f.period_id, \
                f.instrument_id, o.exchange_segment, o.lot_size, f.symbol, f.expiry, f.strike::text AS strike, \
                f.option_type, f.side::text AS side, f.units, f.price::text AS price, f.quote_at, \
                f.spot::text AS spot, f.filled_at \
           FROM paper_fill f LEFT JOIN paper_order o ON o.order_id = f.order_id \
          WHERE f.period_id = $1 ORDER BY f.filled_at DESC, f.created_at DESC LIMIT $2",
    )
    .bind(period_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(fill_of).collect()
}

/// Which fills [`read_fills`] reads.
#[derive(Debug, Clone, Copy)]
pub enum FillFilter<'a> {
    Runs(&'a [Uuid]),
    Period(Uuid),
}

fn fill_of(row: &sqlx::postgres::PgRow) -> Result<Fill, sqlx::Error> {
    let text = |name: &str| row.try_get::<String, _>(name);
    let kind = match text("kind")?.as_str() {
        "order" => "order",
        _ => "expiry_settlement",
    };
    let side = if text("side")? == "buy" { OrderSide::Buy } else { OrderSide::Sell };
    let option = if text("option_type")? == "put" { OptionType::Put } else { OptionType::Call };
    let spot: Option<String> = row.try_get("spot")?;
    Ok(Fill {
        fill_id: row.try_get("fill_id")?,
        kind,
        order_id: row.try_get("order_id")?,
        run_id: row.try_get("run_id")?,
        decision_id: row.try_get("decision_id")?,
        account_id: row.try_get("account_id")?,
        period_id: row.try_get("period_id")?,
        segment: row.try_get::<Option<String>, _>("exchange_segment")?.as_deref().and_then(Segment::from_name),
        instrument_id: u64::try_from(row.try_get::<i64, _>("instrument_id")?).unwrap_or_default(),
        symbol: text("symbol")?,
        expiry: row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff(),
        strike: decimal(row, "strike")?,
        option,
        side,
        units: u32::try_from(row.try_get::<i32, _>("units")?).unwrap_or_default(),
        lot_size: row.try_get::<Option<i32>, _>("lot_size")?.and_then(|size| u32::try_from(size).ok()),
        price: decimal(row, "price")?,
        quote_at: row.try_get::<Option<jiff_sqlx::Timestamp>, _>("quote_at")?.map(|at| at.to_jiff()),
        spot: spot.and_then(|spot| spot.parse().ok()),
        filled_at: row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff(),
    })
}

fn decimal(row: &sqlx::postgres::PgRow, name: &str) -> Result<Decimal, sqlx::Error> {
    let text: String = row.try_get(name)?;
    text.parse().map_err(|e: rust_decimal::Error| sqlx::Error::Decode(Box::new(e)))
}

/// One run's line in one contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub run_id: Uuid,
    pub account_id: Uuid,
    pub segment: Option<Segment>,
    pub instrument_id: u64,
    pub symbol: String,
    pub expiry: Date,
    pub strike: Decimal,
    pub option: OptionType,
    pub lot_size: Option<u32>,
    /// Signed units: above zero bought, below zero sold.
    pub units: i64,
    pub average_price: Decimal,
    pub booked: Decimal,
}

impl Line {
    pub fn instrument(&self) -> Option<InstrumentRef> {
        self.segment.map(|segment| InstrumentRef { segment, instrument_id: self.instrument_id })
    }

    pub const fn ledger_line(&self) -> LedgerLine {
        LedgerLine { units: self.units, average_price: self.average_price, booked: self.booked }
    }
}

/// The lines the fills make, one per run and contract, in the order each was first traded.
pub fn lines_from(fills: &[Fill]) -> Vec<Line> {
    let mut lines: BTreeMap<(Uuid, u64), (usize, Line)> = BTreeMap::new();
    for fill in fills {
        let order = lines.len();
        let (_, line) = lines.entry((fill.run_id, fill.instrument_id)).or_insert_with(|| {
            (
                order,
                Line {
                    run_id: fill.run_id,
                    account_id: fill.account_id,
                    segment: fill.segment,
                    instrument_id: fill.instrument_id,
                    symbol: fill.symbol.clone(),
                    expiry: fill.expiry,
                    strike: fill.strike,
                    option: fill.option,
                    lot_size: fill.lot_size,
                    units: 0,
                    average_price: Decimal::ZERO,
                    booked: Decimal::ZERO,
                },
            )
        });
        line.segment = line.segment.or(fill.segment);
        line.lot_size = line.lot_size.or(fill.lot_size);
        let after = line.ledger_line().with_fill(fill.side, fill.units, fill.price);
        line.units = after.units;
        line.average_price = after.average_price;
        line.booked = after.booked;
    }
    let mut ordered: Vec<(usize, Line)> = lines.into_values().collect();
    ordered.sort_by_key(|(order, _)| *order);
    ordered.into_iter().map(|(_, line)| line).collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;

    fn fill(run_id: Uuid, instrument_id: u64, side: OrderSide, units: u32, price: Decimal) -> Fill {
        Fill {
            fill_id: Uuid::new_v4(),
            kind: "order",
            order_id: Some(Uuid::new_v4()),
            run_id,
            decision_id: 5091,
            account_id: Uuid::nil(),
            period_id: Uuid::nil(),
            segment: Some(Segment::NseFo),
            instrument_id,
            symbol: format!("NIFTY{instrument_id}"),
            expiry: date(2026, 12, 29),
            strike: dec!(24250),
            option: OptionType::Call,
            side,
            units,
            lot_size: Some(65),
            price,
            quote_at: None,
            spot: None,
            filled_at: "2026-12-15T04:31:02Z".parse().unwrap(),
        }
    }

    #[test]
    fn e1_lines_are_worked_out_from_the_fills_per_run_and_contract() {
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let fills = [
            fill(one, 61_234, OrderSide::Buy, 1755, dec!(182.40)),
            fill(one, 61_234, OrderSide::Buy, 1755, dec!(182.60)),
            fill(two, 61_234, OrderSide::Sell, 65, dec!(182.00)),
            fill(one, 61_234, OrderSide::Sell, 3510, dec!(190.00)),
        ];
        let lines = lines_from(&fills);
        assert_eq!(lines.len(), 2, "two runs on the same contract keep separate lines");
        assert_eq!(lines[0].run_id, one);
        assert_eq!(lines[0].units, 0);
        assert_eq!(lines[0].booked, dec!(26325), "(190 - 182.50) x 3,510");
        assert_eq!(lines[1].units, -65);
        assert_eq!(lines[1].average_price, dec!(182.00));
    }
}
