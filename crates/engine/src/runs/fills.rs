//! The Paper trading screen's simulated fills (plan p.22; brief ALG-8 E7): one client account's paper period, newest
//! first, each leg's child orders on one line (rule C1), with the best price each filled at (rule C7) and the decision
//! number that sent it (addendum D.1).

use domain::orders::{OptionType, OrderSide};
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use super::cards::Published;
use crate::brokers::paper::Fill;

/// The most fills the page reads; older ones stay in the database.
pub const FILL_LIMIT: i64 = 1000;

/// The simulated fills of one account's paper period in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FillsPage {
    pub account_id: Uuid,
    /// The period shown; `None` before the account has paper money.
    pub period: Option<i32>,
    /// Newest first.
    pub rows: Vec<FillRow>,
    /// The period has older fills than the page shows.
    pub more: bool,
}

/// One line: a leg (or a hedge, or a settlement) of one decision, however many orders it took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FillRow {
    /// When its first fill came.
    pub at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
    /// Such as "NIFTY 22 Dec 23500 PE".
    pub contract: String,
    /// `bought` or `sold`.
    pub side: &'static str,
    pub units: u32,
    /// `None` when the lot size is not known (a settlement has no order).
    pub lots: Option<u32>,
    /// Each order's lots, in the order sent, when the line took more than one order (rule C1).
    pub order_lots: Vec<u32>,
    /// The units-weighted price of its fills, to the paisa.
    pub price: Decimal,
    /// `ask` (a buy), `bid` (a sell) or `expiry` (settled at expiry, rule D8).
    pub from: &'static str,
    pub decision_id: i64,
}

/// The page from the period's newest fills, newest first (at most [`FILL_LIMIT`] + 1, to tell whether there are more).
pub fn page(account_id: Uuid, period: Option<i32>, newest_first: &[Fill], runs: &Published) -> FillsPage {
    let limit = usize::try_from(FILL_LIMIT).unwrap_or(usize::MAX);
    let more = newest_first.len() > limit;
    let mut rows: Vec<FillRow> = Vec::new();
    let mut group: Vec<&Fill> = Vec::new();
    for fill in newest_first.iter().take(limit) {
        if group.first().is_some_and(|first| !same_line(first, fill)) {
            rows.push(row_of(&group, runs));
            group.clear();
        }
        group.push(fill);
    }
    if !group.is_empty() {
        rows.push(row_of(&group, runs));
    }
    FillsPage { account_id, period, rows, more }
}

fn same_line(a: &Fill, b: &Fill) -> bool {
    a.decision_id == b.decision_id
        && a.run_id == b.run_id
        && a.instrument_id == b.instrument_id
        && a.side == b.side
        && a.kind == b.kind
}

/// One line from its fills, newest first.
fn row_of(newest_first: &[&Fill], runs: &Published) -> FillRow {
    let oldest = newest_first[newest_first.len() - 1];
    let card = runs.runs.iter().find(|card| card.run_id == oldest.run_id);
    let instrument = card.map_or(oldest.symbol.as_str(), |card| card.instrument.as_str());
    let units: u32 = newest_first.iter().map(|fill| fill.units).sum();
    let lots_of = |fill: &Fill| {
        fill.lot_size.filter(|size| *size > 0 && fill.units.is_multiple_of(*size)).map(|size| fill.units / size)
    };
    let order_lots: Option<Vec<u32>> = newest_first.iter().rev().map(|fill| lots_of(fill)).collect();
    let lots = order_lots.as_ref().map(|each| each.iter().sum());
    let cost: Decimal = newest_first.iter().map(|fill| fill.price * Decimal::from(fill.units)).sum();
    let price = if units == 0 { oldest.price } else { (cost / Decimal::from(units)).round_dp(2) };
    let from = match (oldest.kind, oldest.side) {
        ("order", OrderSide::Buy) => "ask",
        ("order", OrderSide::Sell) => "bid",
        _ => "expiry",
    };
    FillRow {
        at: oldest.filled_at,
        run_id: oldest.run_id,
        run_label: card.map_or_else(|| format!("Run {}", oldest.run_id.simple()), |card| card.label.clone()),
        contract: format!(
            "{instrument} {} {} {}",
            oldest.expiry.strftime("%-d %b"),
            oldest.strike.normalize(),
            match oldest.option {
                OptionType::Call => "CE",
                OptionType::Put => "PE",
            }
        ),
        side: match oldest.side {
            OrderSide::Buy => "bought",
            OrderSide::Sell => "sold",
        },
        units,
        lots,
        order_lots: order_lots.filter(|each| each.len() > 1).unwrap_or_default(),
        price,
        from,
        decision_id: oldest.decision_id,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;

    fn fill(decision_id: i64, instrument_id: u64, side: OrderSide, units: u32, price: Decimal, second: i64) -> Fill {
        Fill {
            fill_id: Uuid::new_v4(),
            kind: "order",
            order_id: Some(Uuid::new_v4()),
            run_id: Uuid::nil(),
            decision_id,
            account_id: Uuid::nil(),
            period_id: Uuid::nil(),
            segment: None,
            instrument_id,
            symbol: "NIFTY".to_owned(),
            expiry: date(2026, 12, 22),
            strike: dec!(24300),
            option: if instrument_id == 1 { OptionType::Call } else { OptionType::Put },
            side,
            units,
            lot_size: Some(65),
            price,
            quote_at: None,
            spot: None,
            filled_at: Timestamp::from_second(1_765_772_100 + second).unwrap(),
        }
    }

    /// One fills line as the screen shows it: contract, side, lots, each order's lots, price, where the price came from.
    type Line<'a> = (&'a str, &'a str, Option<u32>, Vec<u32>, Decimal, &'a str);

    #[test]
    fn c1_a_legs_child_orders_make_one_line_with_each_orders_lots_and_the_weighted_price() {
        // Newest first: the sold call's two orders, then the bought put's two orders (sent first).
        let fills = [
            fill(5092, 1, OrderSide::Sell, 1235, dec!(196.00), 4),
            fill(5092, 1, OrderSide::Sell, 1755, dec!(196.05), 3),
            fill(5092, 2, OrderSide::Buy, 1235, dec!(194.50), 2),
            fill(5092, 2, OrderSide::Buy, 1755, dec!(194.50), 1),
        ];
        let page = page(Uuid::nil(), Some(1), &fills, &Published::default());
        assert!(!page.more);
        let lines: Vec<Line> = page
            .rows
            .iter()
            .map(|row| (row.contract.as_str(), row.side, row.lots, row.order_lots.clone(), row.price, row.from))
            .collect();
        assert_eq!(
            lines,
            [
                ("NIFTY 22 Dec 24300 CE", "sold", Some(46), vec![27, 19], dec!(196.03), "bid"),
                ("NIFTY 22 Dec 24300 PE", "bought", Some(46), vec![27, 19], dec!(194.50), "ask"),
            ]
        );
        assert_eq!(page.rows[1].at, fills[3].filled_at, "a line shows when its first order filled");
    }

    #[test]
    fn a_single_order_line_lists_no_child_orders_and_an_unknown_run_is_named_by_its_id() {
        let fills = [fill(4988, 2, OrderSide::Buy, 2990, dec!(21.30), 0)];
        let page = page(Uuid::nil(), Some(1), &fills, &Published::default());
        assert_eq!((page.rows[0].lots, page.rows[0].order_lots.len()), (Some(46), 0));
        assert!(page.rows[0].run_label.starts_with("Run "));
    }
}
