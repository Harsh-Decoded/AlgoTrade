//! What the Interactive API screen shows of an account at the broker (brief ALG-6 part 6b, rules C1-C5): the last
//! session check, the margin, the order book and the net positions as the broker reports them, read-only, with each
//! contract named from the day's instrument list. Until step 5 places orders, every order and position shows as not
//! placed by the app (rule C4). Times are UTC; the screen shows them in IST. Amounts are the broker's, as decimals.

use std::cmp::Reverse;

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use domain::instruments::{ContractIndex, ContractName};
use domain::orders::OrderSide;

use super::reads::{LastCheck, Read, ReadFailure, ReadKind};
use crate::brokers::xts::Segment;
use crate::brokers::xts::book::{BrokerOrder, BrokerPosition};
use crate::brokers::xts::interactive::Balance;

/// One account's reads as the service publishes them, for [`broker_view`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadsSnapshot {
    pub margin: Option<Read<Balance>>,
    pub last_margin: Option<Read<Balance>>,
    pub orders: Option<Read<Vec<BrokerOrder>>>,
    pub positions: Option<Read<Vec<BrokerPosition>>>,
    pub last_check: Option<LastCheck>,
    pub failures: Vec<(ReadKind, ReadFailure)>,
    pub running: Vec<ReadKind>,
}

/// The Interactive API screen's view of one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokerView {
    pub account_id: Uuid,
    /// The latest session check (rule B6).
    pub last_check: Option<LastCheck>,
    /// This session's latest margin (rule C2); `None` before the first read or without a session.
    pub margin: Option<MarginView>,
    /// The latest margin of any session, for the logged-out card; no check uses it.
    pub last_margin: Option<MarginView>,
    pub orders: Option<OrdersView>,
    pub positions: Option<PositionsView>,
    /// The latest read that failed, when the last read of some kind failed: the screen keeps the last values.
    pub refresh_failed: Option<RefreshFailed>,
    /// What is being read now.
    pub reading: Vec<ReadKind>,
    /// Whether the day's instrument list is there to name the contracts.
    pub contracts_named: bool,
}

/// The broker's balance answer (rule C2): available margin is "net margin available".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarginView {
    pub read_at: Timestamp,
    pub available: Decimal,
    pub cash_available: Decimal,
    pub collateral: Decimal,
    pub margin_used: Decimal,
    /// The broker's mark-to-market.
    pub mtm: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrdersView {
    pub read_at: Timestamp,
    /// Newest first.
    pub rows: Vec<OrderRow>,
}

/// One order of the broker's order book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrderRow {
    pub order_id: String,
    pub placed_at: Option<Timestamp>,
    /// The option, when the day's list holds it.
    pub contract: Option<ContractView>,
    /// The exchange segment as the broker names it, such as NSEFO, and the broker's instrument id: shown when the
    /// day's list does not name the contract.
    pub segment: String,
    pub instrument_id: u64,
    /// `buy`, `sell`, or `None` for a side the app does not know.
    pub side: Option<&'static str>,
    pub order_type: String,
    pub price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub quantity: i64,
    pub filled_quantity: i64,
    pub average_price: Option<Decimal>,
    pub status: String,
    pub reason: String,
    /// Rule C4: placed by one of the app's strategy runs (by its tag, brief ALG-9 G3).
    pub from_app: bool,
    /// The live run that placed it, from its tag "R12-48213" (brief ALG-9 C11, G3).
    pub run_number: Option<i32>,
    /// That tag, shown beside the run's name (E4); `None` for an order placed elsewhere.
    pub run_tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PositionsView {
    pub read_at: Timestamp,
    /// As the broker lists them.
    pub rows: Vec<PositionRow>,
    /// The sum of the rows' MTM, when every row has one.
    pub total_mtm: Option<Decimal>,
}

/// One net position at the broker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PositionRow {
    pub contract: Option<ContractView>,
    pub symbol: Option<String>,
    pub segment: String,
    pub instrument_id: u64,
    pub product: String,
    pub net_quantity: i64,
    pub buy_average: Option<Decimal>,
    pub sell_average: Option<Decimal>,
    pub mtm: Option<Decimal>,
    /// Rule C4: the broker's positions are net per contract for the whole account, so a row names no run; the screen
    /// names the live runs holding the contract from the runs' match with the broker (brief ALG-9 E4, G3).
    pub from_app: bool,
}

/// An option named from the day's list: NIFTY 22 Dec 2026 24300 PE, lot size 65.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractView {
    pub instrument: String,
    pub exchange: &'static str,
    pub expiry: Date,
    pub strike: Decimal,
    /// `CE` or `PE`.
    pub option: &'static str,
    pub lot_size: u32,
}

/// The latest failed read, for "Could not refresh at 11:24:40 IST: ...".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefreshFailed {
    pub at: Timestamp,
    pub reason: String,
    /// The earliest retry of the kinds whose last read failed.
    pub next_try_at: Timestamp,
    /// The kinds whose last read failed.
    pub kinds: Vec<ReadKind>,
}

/// The screen's view of an account from its reads, naming contracts from `contracts` (the day's list, if there is
/// one).
pub fn broker_view(account_id: Uuid, snapshot: &ReadsSnapshot, contracts: Option<&ContractIndex>) -> BrokerView {
    let contract = |segment: &str, instrument_id: u64| {
        let segment =
            Segment::from_name(segment).filter(|segment| matches!(segment, Segment::NseFo | Segment::BseFo))?;
        contracts?.get(segment.exchange(), instrument_id).map(contract_view)
    };
    let orders = snapshot.orders.as_ref().map(|read| {
        let mut rows: Vec<OrderRow> =
            read.value.iter().map(|order| order_row(order, contract(&order.segment, order.instrument_id))).collect();
        rows.sort_by_key(|row| (Reverse(row.placed_at), Reverse(order_number(&row.order_id))));
        OrdersView { read_at: read.at, rows }
    });
    let positions = snapshot.positions.as_ref().map(|read| {
        let rows: Vec<PositionRow> = read
            .value
            .iter()
            .map(|position| position_row(position, contract(&position.segment, position.instrument_id)))
            .collect();
        let total_mtm = rows.iter().map(|row| row.mtm).sum::<Option<Decimal>>();
        PositionsView { read_at: read.at, rows, total_mtm }
    });
    BrokerView {
        account_id,
        last_check: snapshot.last_check.clone(),
        margin: snapshot.margin.as_ref().map(margin_view),
        last_margin: snapshot.last_margin.as_ref().map(margin_view),
        orders,
        positions,
        refresh_failed: refresh_failed(&snapshot.failures),
        reading: snapshot.running.clone(),
        contracts_named: contracts.is_some_and(|contracts| !contracts.is_empty()),
    }
}

fn margin_view(read: &Read<Balance>) -> MarginView {
    let balance = &read.value;
    MarginView {
        read_at: read.at,
        available: balance.net_margin_available,
        cash_available: balance.cash_available,
        collateral: balance.collateral,
        margin_used: balance.margin_used,
        mtm: balance.mtm,
    }
}

fn contract_view(name: &ContractName) -> ContractView {
    ContractView {
        instrument: name.instrument.name.clone(),
        exchange: name.instrument.exchange.as_str(),
        expiry: name.expiry,
        strike: name.strike,
        option: name.option.as_str(),
        lot_size: name.lot_size,
    }
}

fn order_row(order: &BrokerOrder, contract: Option<ContractView>) -> OrderRow {
    OrderRow {
        order_id: order.order_id.clone(),
        placed_at: order.placed_at,
        contract,
        segment: order.segment.clone(),
        instrument_id: order.instrument_id,
        side: order.side.map(|side| match side {
            OrderSide::Buy => "buy",
            OrderSide::Sell => "sell",
        }),
        order_type: order.order_type.clone(),
        price: order.price,
        stop_price: order.stop_price,
        quantity: order.quantity,
        filled_quantity: order.filled_quantity,
        average_price: order.average_price,
        status: order.status.clone(),
        reason: order.reason.clone(),
        from_app: run_of_tag(&order.tag).is_some(),
        run_number: run_of_tag(&order.tag),
        run_tag: run_of_tag(&order.tag).map(|_| order.tag.clone()),
    }
}

/// The run number in a live order's tag, "R12-48213" (brief ALG-9 C11); `None` for an order placed elsewhere.
pub fn run_of_tag(tag: &str) -> Option<i32> {
    let (run, order) = tag.strip_prefix('R')?.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    (digits(run) && digits(order)).then(|| run.parse().ok()).flatten()
}

fn position_row(position: &BrokerPosition, contract: Option<ContractView>) -> PositionRow {
    PositionRow {
        contract,
        symbol: position.symbol.clone(),
        segment: position.segment.clone(),
        instrument_id: position.instrument_id,
        product: position.product.clone(),
        net_quantity: position.net_quantity,
        buy_average: position.buy_average,
        sell_average: position.sell_average,
        mtm: position.mtm,
        from_app: false,
    }
}

/// The broker's order numbers are numbers; one that is not sorts first among orders of the same time.
fn order_number(order_id: &str) -> u64 {
    order_id.parse().unwrap_or(0)
}

fn refresh_failed(failures: &[(ReadKind, ReadFailure)]) -> Option<RefreshFailed> {
    let latest = failures.iter().max_by_key(|(_, failure)| failure.at)?;
    Some(RefreshFailed {
        at: latest.1.at,
        reason: latest.1.reason.clone(),
        next_try_at: failures.iter().map(|(_, failure)| failure.next_try_at).min().unwrap_or(latest.1.next_try_at),
        kinds: failures.iter().map(|(kind, _)| *kind).collect(),
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use domain::instruments::{
        Exchange, InstrumentKey, ListInput, ListedOption, OptionContract, SpotSource, UnderlyingKind, build_list,
    };
    use domain::orders::{ContractSize, OptionType};

    use super::*;
    use crate::accounts::reads::CheckResult;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// NIFTY 22 Dec 2026 24300 CE and PE, ids 35234 and 35235, in a list for Tue 15 Dec 2026.
    fn contracts() -> ContractIndex {
        let nifty = InstrumentKey::new(Exchange::Nse, "NIFTY");
        let spot = SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() };
        let row = |instrument_id, option| ListedOption {
            instrument: nifty.clone(),
            kind: UnderlyingKind::Index,
            spot: Some(spot.clone()),
            contract: OptionContract {
                instrument_id,
                symbol: format!("NIFTY24300{instrument_id}"),
                expiry: date(2026, 12, 22),
                strike: dec!(24300),
                option,
                size: ContractSize { lot_size: 65, freeze_quantity: 1801 },
                tick_size: dec!(0.05),
            },
        };
        let options = vec![row(35234, OptionType::Call), row(35235, OptionType::Put)];
        ContractIndex::new(&build_list(date(2026, 12, 15), ListInput { options, ..ListInput::default() }).unwrap())
    }

    fn order(order_id: &str, instrument_id: u64, placed_at: &str) -> BrokerOrder {
        BrokerOrder {
            order_id: order_id.to_owned(),
            segment: "NSEFO".to_owned(),
            instrument_id,
            side: Some(OrderSide::Buy),
            order_type: "Market".to_owned(),
            product: "NRML".to_owned(),
            price: None,
            stop_price: None,
            quantity: 65,
            filled_quantity: 65,
            average_price: Some(dec!(164.90)),
            status: "Filled".to_owned(),
            placed_at: Some(at(placed_at)),
            reason: String::new(),
            tag: String::new(),
        }
    }

    fn position(instrument_id: u64, net_quantity: i64, mtm: Option<Decimal>) -> BrokerPosition {
        BrokerPosition {
            segment: "NSEFO".to_owned(),
            instrument_id,
            symbol: None,
            product: "NRML".to_owned(),
            net_quantity,
            buy_average: Some(dec!(164.90)),
            sell_average: None,
            mtm,
        }
    }

    fn balance() -> Balance {
        Balance {
            cash_available: dec!(500000.00),
            collateral: dec!(200000.00),
            margin_used: dec!(125000.50),
            net_margin_available: dec!(574999.50),
            mtm: Some(dec!(848.25)),
            realized_mtm: None,
            unrealized_mtm: None,
        }
    }

    #[test]
    fn c2_the_available_margin_is_the_brokers_net_margin_available() {
        let snapshot = ReadsSnapshot {
            margin: Some(Read { at: at("2026-12-15T05:54:25Z"), value: balance() }),
            ..ReadsSnapshot::default()
        };
        let margin = broker_view(Uuid::nil(), &snapshot, None).margin.unwrap();
        assert_eq!(margin.available, dec!(574999.50));
        assert_eq!(margin.cash_available + margin.collateral - margin.margin_used, margin.available);
    }

    #[test]
    fn c3_orders_are_named_from_the_days_list_newest_first() {
        let read = Read {
            at: at("2026-12-15T05:54:30Z"),
            value: vec![
                order("1210471190", 35234, "2026-12-15T04:11:03Z"),
                order("1210483327", 35234, "2026-12-15T04:42:44Z"),
                order("1210483328", 35235, "2026-12-15T04:42:45Z"),
                order("1210483329", 99999, "2026-12-15T04:42:45Z"),
            ],
        };
        let snapshot = ReadsSnapshot { orders: Some(read), ..ReadsSnapshot::default() };
        let contracts = contracts();
        let view = broker_view(Uuid::nil(), &snapshot, Some(&contracts));
        let rows = view.orders.unwrap().rows;
        let ids: Vec<&str> = rows.iter().map(|row| row.order_id.as_str()).collect();
        assert_eq!(ids, ["1210483329", "1210483328", "1210483327", "1210471190"]);
        let put = rows[1].contract.as_ref().unwrap();
        assert_eq!(
            (put.instrument.as_str(), put.expiry, put.strike, put.option),
            ("NIFTY", date(2026, 12, 22), dec!(24300), "PE")
        );
        assert_eq!(put.lot_size, 65);
        assert!(rows[0].contract.is_none(), "an id the day's list does not hold keeps the broker's segment and id");
        assert!(view.contracts_named);
    }

    #[test]
    fn g3_an_order_names_the_live_run_from_its_tag_and_any_other_is_not_from_the_app() {
        let mut tagged = order("2", 35234, "2026-12-15T04:12:03Z");
        tagged.tag = "R12-48213".to_owned();
        let snapshot = ReadsSnapshot {
            orders: Some(Read {
                at: at("2026-12-15T05:54:30Z"),
                value: vec![order("1", 35234, "2026-12-15T04:11:03Z"), tagged],
            }),
            positions: Some(Read { at: at("2026-12-15T05:54:30Z"), value: vec![position(35234, 65, None)] }),
            ..ReadsSnapshot::default()
        };
        let view = broker_view(Uuid::nil(), &snapshot, None);
        let orders = view.orders.unwrap();
        let row = |id: &str| orders.rows.iter().find(|row| row.order_id == id).unwrap();
        assert_eq!((row("2").from_app, row("2").run_number), (true, Some(12)));
        assert_eq!(row("2").run_tag.as_deref(), Some("R12-48213"));
        assert_eq!((row("1").from_app, row("1").run_number, row("1").run_tag.as_deref()), (false, None, None));
        assert!(!view.positions.unwrap().rows[0].from_app, "positions are net for the account: no run on the row");
        for other in ["", "R12", "R-1", "X12-1", "R12-", "R1a-2", "manual"] {
            assert_eq!(run_of_tag(other), None, "{other}");
        }
    }

    #[test]
    fn c3_positions_total_the_brokers_mtm_when_every_row_has_one() {
        let read = |rows| ReadsSnapshot {
            positions: Some(Read { at: at("2026-12-15T05:54:30Z"), value: rows }),
            ..ReadsSnapshot::default()
        };
        let two = read(vec![position(35234, 65, Some(dec!(419.25))), position(35235, -65, Some(dec!(429.00)))]);
        assert_eq!(broker_view(Uuid::nil(), &two, None).positions.unwrap().total_mtm, Some(dec!(848.25)));
        let unknown = read(vec![position(35234, 65, Some(dec!(419.25))), position(35235, -65, None)]);
        assert_eq!(broker_view(Uuid::nil(), &unknown, None).positions.unwrap().total_mtm, None);
        assert_eq!(broker_view(Uuid::nil(), &read(Vec::new()), None).positions.unwrap().total_mtm, Some(dec!(0)));
    }

    #[test]
    fn c2_a_failed_read_shows_the_latest_failure_and_the_earliest_retry() {
        let failure = |at_text: &str, next: &str, reason: &str| ReadFailure {
            at: at(at_text),
            reason: reason.to_owned(),
            attempts: 1,
            next_try_at: at(next),
        };
        let snapshot = ReadsSnapshot {
            failures: vec![
                (
                    ReadKind::Margin,
                    failure("2026-12-15T05:54:40Z", "2026-12-15T05:54:55Z", "the broker did not answer within 10 s"),
                ),
                (ReadKind::Orders, failure("2026-12-15T05:54:30Z", "2026-12-15T05:54:45Z", "older")),
            ],
            last_check: Some(LastCheck { at: at("2026-12-15T05:54:14Z"), result: CheckResult::Valid }),
            ..ReadsSnapshot::default()
        };
        let failed = broker_view(Uuid::nil(), &snapshot, None).refresh_failed.unwrap();
        assert_eq!(
            (failed.at, failed.reason.as_str()),
            (at("2026-12-15T05:54:40Z"), "the broker did not answer within 10 s")
        );
        assert_eq!(failed.next_try_at, at("2026-12-15T05:54:45Z"));
        assert_eq!(failed.kinds, [ReadKind::Margin, ReadKind::Orders]);
        assert!(broker_view(Uuid::nil(), &ReadsSnapshot::default(), None).refresh_failed.is_none());
    }
}
