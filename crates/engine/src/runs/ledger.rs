//! The paper ledger as the runs service keeps it in memory (brief ALG-8 E1 to E9): every run's line in every contract
//! it traded, worked out from the fills by average cost, and what each paper period booked. It is read from the fills
//! at start-up and updated with each fill, so it never holds anything the database does not; the minute match reads
//! the fills again (rule G2).

use std::collections::{BTreeMap, HashMap};

use domain::orders::OrderSide;
use domain::risk::{OpenLine, OpenProfitLoss, open_profit_loss};
use jiff::Timestamp;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::brokers::paper::{Fill, Line};
use crate::market_data::prices::PriceBook;

/// Every run's lines and every period's booked profit/loss.
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    /// By run and contract; `order` keeps the order in which each line was first traded.
    lines: BTreeMap<(Uuid, u64), (u64, Line)>,
    next_order: u64,
    period_booked: HashMap<Uuid, Decimal>,
}

impl Ledger {
    pub fn from_fills(fills: &[Fill]) -> Self {
        let mut ledger = Self::default();
        for fill in fills {
            ledger.apply(fill);
        }
        ledger
    }

    /// Adds one fill: the line's units, average price and booked profit/loss change (domain `LedgerLine`).
    pub fn apply(&mut self, fill: &Fill) {
        let next_order = &mut self.next_order;
        let (_, line) = self.lines.entry((fill.run_id, fill.instrument_id)).or_insert_with(|| {
            let order = *next_order;
            *next_order += 1;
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
        let booked_now = after.booked - line.booked;
        line.units = after.units;
        line.average_price = after.average_price;
        line.booked = after.booked;
        *self.period_booked.entry(fill.period_id).or_default() += booked_now;
    }

    /// The run's lines, open or not, in the order they were first traded.
    pub fn lines_of(&self, run_id: Uuid) -> Vec<&Line> {
        let mut lines: Vec<&(u64, Line)> =
            self.lines.range((run_id, 0)..=(run_id, u64::MAX)).map(|(_, entry)| entry).collect();
        lines.sort_by_key(|(order, _)| *order);
        lines.into_iter().map(|(_, line)| line).collect()
    }

    /// The run's open lines.
    pub fn open_lines_of(&self, run_id: Uuid) -> Vec<&Line> {
        self.lines_of(run_id).into_iter().filter(|line| line.units != 0).collect()
    }

    /// The run's open line in one contract, if any.
    pub fn open_line(&self, run_id: Uuid, instrument_id: u64) -> Option<&Line> {
        self.lines.get(&(run_id, instrument_id)).map(|(_, line)| line).filter(|line| line.units != 0)
    }

    /// What the run's closed lines booked, every period counted (its profit/loss since start, rule E1).
    pub fn booked_of_run(&self, run_id: Uuid) -> Decimal {
        self.lines_of(run_id).iter().map(|line| line.booked).sum()
    }

    /// What a period booked (rule E7).
    pub fn booked_of_period(&self, period_id: Uuid) -> Decimal {
        self.period_booked.get(&period_id).copied().unwrap_or_default()
    }

    /// Every open line on an account, every run counted.
    pub fn open_lines_of_account(&self, account_id: Uuid) -> Vec<&Line> {
        self.lines
            .values()
            .map(|(_, line)| line)
            .filter(|line| line.account_id == account_id && line.units != 0)
            .collect()
    }
}

/// The last traded price of a line's contract, when Market Data can give one (PICK 21): none while the Data light is
/// red or before the contract has had a price.
pub fn last_price(line: &Line, prices: &PriceBook, data_down: bool) -> Option<Decimal> {
    if data_down {
        return None;
    }
    let touchline = prices.get(&line.instrument()?)?;
    (touchline.last_price > Decimal::ZERO).then_some(touchline.last_price)
}

/// The last price Market Data gave for a line's contract and the exchange time of that update, also while the Data
/// light is red: Positions and the run card show it as "last seen" next to an unknown P&L (brief ALG-8b B2, K-39).
pub fn last_seen(line: &Line, prices: &PriceBook) -> Option<(Decimal, Option<Timestamp>)> {
    let touchline = prices.get(&line.instrument()?)?;
    (touchline.last_price > Decimal::ZERO)
        .then_some((touchline.last_price, touchline.updated_at.or(touchline.last_traded_at)))
}

/// The open profit/loss of some lines at their last prices (rule E1): unknown as soon as one has no price (rule E6).
pub fn open_profit_loss_of(lines: &[&Line], prices: &PriceBook, data_down: bool) -> OpenProfitLoss {
    let open: Vec<OpenLine> = lines
        .iter()
        .map(|line| OpenLine {
            side: if line.units > 0 { OrderSide::Buy } else { OrderSide::Sell },
            units: u32::try_from(line.units.unsigned_abs()).unwrap_or(u32::MAX),
            average_price: line.average_price,
            last_price: last_price(line, prices, data_down),
        })
        .collect();
    open_profit_loss(&open)
}

#[cfg(test)]
mod tests {
    use domain::orders::OptionType;
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::brokers::xts::Segment;

    fn fill(run_id: Uuid, period_id: Uuid, instrument_id: u64, side: OrderSide, units: u32, price: Decimal) -> Fill {
        Fill {
            fill_id: Uuid::new_v4(),
            kind: "order",
            order_id: Some(Uuid::new_v4()),
            run_id,
            decision_id: 5091,
            account_id: Uuid::nil(),
            period_id,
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
    fn e1_e7_booked_profit_counts_per_run_and_per_period() {
        let (run, other, period) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let ledger = Ledger::from_fills(&[
            fill(run, period, 1, OrderSide::Buy, 130, dec!(100)),
            fill(other, period, 1, OrderSide::Sell, 65, dec!(101)),
            fill(run, period, 1, OrderSide::Sell, 130, dec!(110)),
            fill(run, period, 2, OrderSide::Sell, 65, dec!(50)),
        ]);
        assert_eq!(ledger.booked_of_run(run), dec!(1300));
        assert_eq!(ledger.booked_of_run(other), Decimal::ZERO);
        assert_eq!(ledger.booked_of_period(period), dec!(1300));
        assert_eq!(ledger.open_lines_of(run).len(), 1, "the closed line is not open");
        assert_eq!(ledger.open_lines_of(run)[0].units, -65);
        assert_eq!(ledger.open_lines_of_account(Uuid::nil()).len(), 2);
        assert!(ledger.open_line(run, 1).is_none());
    }

    #[test]
    fn e6_open_profit_is_unknown_while_a_line_has_no_price() {
        let (run, period) = (Uuid::new_v4(), Uuid::new_v4());
        let ledger = Ledger::from_fills(&[fill(run, period, 1, OrderSide::Buy, 65, dec!(100))]);
        let prices = PriceBook::new();
        assert_eq!(open_profit_loss_of(&ledger.open_lines_of(run), &prices, false), OpenProfitLoss::Unknown);
        assert_eq!(open_profit_loss_of(&[], &prices, false), OpenProfitLoss::Known(Decimal::ZERO));
    }
}
