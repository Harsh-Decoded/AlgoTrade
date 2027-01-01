//! The pretend exchange behind the Interactive order calls (brief ALG-9 part 9a; addendum G.3): Place Order, Cancel
//! Order, the order book's and trade book's rows of the orders placed here, and the net positions they make, in the
//! shapes of the owner's Interactive document. A test says how orders fill ([`Fills`]) and which fault comes next
//! (a rejection, no answer, a slow cancel, repeated rows, a fill just before a cancel, a trade made elsewhere); prices
//! are the pretend's own made-up touchlines. Every order call is counted, so a paper trading test can check that none
//! came (brief ALG-8 H1). Every market order is rejected, as NSE rejects those of apps (brief ALG-23; decision 0048),
//! so a test in which the app sent one fails. Place Order takes lots, as the document says (UNVERIFIED, Q-24); the
//! order book, the trade book and the positions count in units, as the owner's broker does (his read-only test of
//! 2026-12-23, rule Y8).

use std::collections::BTreeSet;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::dataset::{Contract, Exchange, premium_paise};
use crate::interactive::{PretendKey, query_pairs};
use crate::server::{Call, Failure, Shared, World, error, failed_answer, lock, session_error, success, token};

/// XTS's limit on an order's unique identifier.
const MAX_TAG_CHARS: usize = 20;
/// India's offset from UTC, +05:30: the broker writes its times in IST.
const IST_SECONDS: i32 = 5 * 3600 + 30 * 60;

/// The words a market order is rejected with.
const NO_MARKET_ORDERS: &str = "Algo orders with order type as Market Order are not permitted";

/// How the pretend exchange fills the limit orders placed from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fills {
    /// An order fills in full at once, at the ask (a buy) or the bid (a sell), when that price is as good as its limit;
    /// else it stays open until it is cancelled.
    #[default]
    Full,
    /// Each order fills this many lots at once (at most its quantity), as above; the rest stays open.
    Part(u32),
    /// As `Part`, in units: a number that is not whole lots is a book the app cannot read (rule Y9).
    PartUnits(u32),
    /// Nothing fills: every order stays open.
    Nothing,
    /// Nothing fills and the exchange cancels each order at once.
    Cancel,
    /// The broker takes each order, then its risk check rejects it with these words (such as a margin shortfall).
    Reject(&'static str),
    /// As `Reject` for a sell order that opens a sold position, the one that needs margin; every other order fills in
    /// full.
    RejectShorts(&'static str),
}

/// An order's status in the document's Order Status words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    New,
    PartiallyFilled,
    Filled,
    Cancelled,
    Rejected,
    /// Asked to cancel, not confirmed (a slow cancel).
    PendingCancel,
}

impl Status {
    const fn word(self) -> &'static str {
        match self {
            Status::New => "New",
            Status::PartiallyFilled => "PartiallyFilled",
            Status::Filled => "Filled",
            Status::Cancelled => "Cancelled",
            Status::Rejected => "Rejected",
            Status::PendingCancel => "PendingCancel",
        }
    }

    const fn is_finished(self) -> bool {
        matches!(self, Status::Filled | Status::Cancelled | Status::Rejected)
    }
}

/// An order placed on the pretend exchange, as a test sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedOrder {
    pub app_order_id: u64,
    /// The order's unique identifier as it was sent: a live run's tag.
    pub tag: String,
    pub client: String,
    pub segment: u16,
    pub instrument_id: u64,
    pub buy: bool,
    pub market: bool,
    pub lots: u32,
    /// A limit's price, in paise.
    pub limit_paise: Option<i64>,
    pub status: Status,
    pub filled_units: u32,
    /// The broker's reason for a cancel or rejection; empty when none.
    pub reason: String,
    /// The Place Order body as it came.
    pub body: Value,
    lot_size: u32,
    filled_value_paise: i64,
    placed_at: Timestamp,
    updated_at: Timestamp,
}

impl PlacedOrder {
    /// What was ordered, in units.
    const fn units(&self) -> u32 {
        self.lots * self.lot_size
    }

    fn average_paise(&self) -> Option<i64> {
        (self.filled_units > 0).then(|| self.filled_value_paise / i64::from(self.filled_units))
    }
}

/// One execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Execution {
    app_order_id: u64,
    trade_number: u64,
    units: u32,
    price_paise: i64,
    at: Timestamp,
}

/// The numbers before a day's first order and trade.
const FIRST_ORDER: u64 = 1_210_500_000;
const FIRST_TRADE: u64 = 3_308_900;

/// The pretend exchange's state.
#[derive(Debug, Default)]
pub(crate) struct Exchanges {
    pub(crate) fills: Fills,
    /// False: a cancel is answered, but the order stays open and is never confirmed cancelled (a slow cancel).
    pub(crate) cancels_confirm: bool,
    /// An order still open when its cancel comes fills in full just before it, and the cancel is refused.
    pub(crate) fill_before_cancel: bool,
    /// The books show each row twice, the second an older copy (out-of-order and repeated rows).
    pub(crate) repeat_rows: bool,
    orders: Vec<PlacedOrder>,
    executions: Vec<Execution>,
    /// Net units by contract and client made elsewhere (a manual trade, another program): never from the app.
    elsewhere: Vec<(String, Contract, i64)>,
    issued_orders: u64,
    issued_trades: u64,
}

impl Exchanges {
    pub(crate) fn new() -> Self {
        Self { cancels_confirm: true, issued_orders: FIRST_ORDER, issued_trades: FIRST_TRADE, ..Self::default() }
    }

    /// A new trading day: both books are empty and the numbers start again. What the orders left held is carried over.
    fn start_day(&mut self, carried: Vec<(String, Contract, i64)>) {
        self.orders.clear();
        self.executions.clear();
        self.elsewhere = carried;
        (self.issued_orders, self.issued_trades) = (FIRST_ORDER, FIRST_TRADE);
    }

    pub(crate) fn orders(&self) -> Vec<PlacedOrder> {
        self.orders.clone()
    }

    pub(crate) fn trade_elsewhere(&mut self, client: &str, contract: Contract, net_units: i64) {
        self.elsewhere.push((client.to_owned(), contract, net_units));
    }

    /// Fills up to `units` more of the order at `price_paise`.
    fn fill(&mut self, index: usize, units: u32, price_paise: i64, at: Timestamp) {
        let order = &mut self.orders[index];
        let units = units.min(order.units() - order.filled_units);
        if units == 0 {
            return;
        }
        self.issued_trades += 1;
        order.filled_units += units;
        order.filled_value_paise += price_paise * i64::from(units);
        order.status = if order.filled_units == order.units() { Status::Filled } else { Status::PartiallyFilled };
        order.updated_at = at;
        self.executions.push(Execution {
            app_order_id: order.app_order_id,
            trade_number: self.issued_trades,
            units,
            price_paise,
            at,
        });
    }
}

/// The best price on the order's side now: the ask for a buy, the bid for a sell, in paise; `None` when nobody is on
/// that side.
fn touch_paise(world: &mut World, contract: &Contract, buy: bool) -> Option<i64> {
    if (buy && !world.asks) || (!buy && !world.bids) {
        return None;
    }
    let spot = world.spot_now(contract.underlying);
    let premium = premium_paise(contract, spot, world.dataset.trading_day);
    Some(if buy { premium + 5 } else { (premium - 5).max(5) })
}

/// Takes a steered failure of `call`, if one is waiting.
fn take_failure(shared: &Shared, call: Call) -> Option<Failure> {
    lock(shared).failures.get_mut(&call).and_then(std::collections::VecDeque::pop_front)
}

/// The client an order call names: a dealer key's must name one of its clients, an investor key's is its own.
fn client_of(pretend: PretendKey, named: Option<&str>) -> Result<String, Response> {
    match (pretend.dealer, named) {
        (true, Some(client)) if pretend.clients.contains(&client) => Ok(client.to_owned()),
        (true, _) => {
            Err(error(400, "e-orders-0001", "clientID is mandatory for a dealer and must be one of its clients"))
        }
        (false, _) => Ok(pretend.clients[0].to_owned()),
    }
}

/// Place Order (`POST /interactive/orders`): checked as the broker would, taken, then filled as the test says. A
/// delayed answer comes after the order was taken (the app's wait runs out: an unknown outcome it must look up).
pub(crate) async fn place_order(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    let failure = take_failure(&shared, Call::PlaceOrder);
    let answer = {
        let mut world = lock(&shared);
        world.interactive.stats.order_calls += 1;
        if let Some(failed) = failure.as_ref().and_then(failed_answer) {
            return failed;
        }
        let Some(pretend) = world.interactive.session_key(token(&headers)) else {
            return session_error();
        };
        let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        match take_order(&mut world, pretend, request) {
            Ok(answer) => answer,
            Err(refused) => return refused,
        }
    };
    if let Some(Failure::Delay(wait)) = failure {
        tokio::time::sleep(wait).await;
    }
    answer
}

fn take_order(world: &mut World, pretend: PretendKey, request: Value) -> Result<Response, Response> {
    let text = |name: &str| request[name].as_str().unwrap_or_default().to_owned();
    let client = client_of(pretend, request["clientID"].as_str())?;
    let segment = match text("exchangeSegment").as_str() {
        "NSEFO" => Exchange::Nse.fo().1,
        "BSEFO" => Exchange::Bse.fo().1,
        _ => return Err(error(400, "e-orders-0002", "Invalid exchangeSegment")),
    };
    let instrument_id = request["exchangeInstrumentID"].as_u64().unwrap_or_default();
    let Some(contract) = world.contract((segment, instrument_id)) else {
        return Err(error(400, "e-orders-0003", "Instrument not found"));
    };
    let buy = match text("orderSide").to_ascii_uppercase().as_str() {
        "BUY" => true,
        "SELL" => false,
        _ => return Err(error(400, "e-orders-0002", "Invalid orderSide")),
    };
    let market = match text("orderType").to_ascii_uppercase().as_str() {
        "MARKET" => true,
        "LIMIT" => false,
        _ => return Err(error(400, "e-orders-0002", "Invalid orderType")),
    };
    let lots = request["orderQuantity"].as_u64().and_then(|lots| u32::try_from(lots).ok()).unwrap_or_default();
    if lots == 0 {
        return Err(error(400, "e-orders-0002", "Invalid orderQuantity"));
    }
    let limit_paise = (request["limitPrice"].as_f64().unwrap_or_default() * 100.0).round() as i64;
    if !market && limit_paise <= 0 {
        return Err(error(400, "e-orders-0002", "Invalid limitPrice"));
    }
    let tag = text("orderUniqueIdentifier");
    if tag.chars().count() > MAX_TAG_CHARS {
        return Err(error(400, "e-orders-0002", "orderUniqueIdentifier is longer than 20 characters"));
    }
    if text("productType") != "NRML" && text("productType") != "MIS" {
        return Err(error(400, "e-orders-0002", "Invalid productType"));
    }
    let now = (world.time)();
    world.interactive.stats.orders_placed += 1;
    world.exchange.issued_orders += 1;
    let app_order_id = world.exchange.issued_orders;
    world.exchange.orders.push(PlacedOrder {
        app_order_id,
        tag: tag.clone(),
        client: client.clone(),
        segment,
        instrument_id,
        buy,
        market,
        lots,
        limit_paise: (!market).then_some(limit_paise),
        status: Status::New,
        filled_units: 0,
        reason: String::new(),
        body: request,
        lot_size: contract.lot_size,
        filled_value_paise: 0,
        placed_at: now,
        updated_at: now,
    });
    let index = world.exchange.orders.len() - 1;
    let refused = match world.exchange.fills {
        _ if market => Some(NO_MARKET_ORDERS),
        Fills::Reject(words) => Some(words),
        Fills::RejectShorts(words) if !buy && net_units(world, &client, &contract) <= 0 => Some(words),
        _ => None,
    };
    if let Some(words) = refused {
        let order = &mut world.exchange.orders[index];
        order.status = Status::Rejected;
        order.reason = words.to_owned();
    } else if world.exchange.fills == Fills::Cancel {
        let order = &mut world.exchange.orders[index];
        order.status = Status::Cancelled;
        order.reason = "Cancelled by the exchange".to_owned();
    } else {
        let units = match world.exchange.fills {
            Fills::Part(part) => part * contract.lot_size,
            Fills::PartUnits(units) => units,
            Fills::Nothing => 0,
            _ => lots * contract.lot_size,
        };
        match_order(world, index, units);
    }
    Ok(success(
        "s-orders-0001",
        "Request sent",
        json!({ "AppOrderID": app_order_id, "OrderUniqueIdentifier": tag, "ClientID": client }),
    ))
}

/// Fills up to `units` of a new limit order at the touch, when that is as good as the limit.
fn match_order(world: &mut World, index: usize, units: u32) {
    let order = world.exchange.orders[index].clone();
    let Some(contract) = world.contract((order.segment, order.instrument_id)) else {
        return;
    };
    let touch = touch_paise(world, &contract, order.buy);
    let crosses =
        |touch: i64| order.limit_paise.is_some_and(|limit| if order.buy { limit >= touch } else { limit <= touch });
    let now = (world.time)();
    if let Some(price) = touch.filter(|touch| crosses(*touch)) {
        world.exchange.fill(index, units, price, now);
    }
}

/// Cancel Order (`DELETE /interactive/orders?appOrderID=`): an open order is cancelled for what has not filled.
pub(crate) async fn cancel_order(
    State(shared): State<Shared>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let failure = take_failure(&shared, Call::CancelOrder);
    let answer = {
        let mut world = lock(&shared);
        world.interactive.stats.order_calls += 1;
        world.interactive.stats.cancels += 1;
        if let Some(failed) = failure.as_ref().and_then(failed_answer) {
            return failed;
        }
        let Some(pretend) = world.interactive.session_key(token(&headers)) else {
            return session_error();
        };
        let pairs = query_pairs(query.as_deref());
        let client = match client_of(pretend, pairs.get("clientID").map(String::as_str)) {
            Ok(client) => client,
            Err(refused) => return refused,
        };
        let id = pairs.get("appOrderID").and_then(|id| id.parse::<u64>().ok()).unwrap_or_default();
        cancel(&mut world, &client, id)
    };
    if let Some(Failure::Delay(wait)) = failure {
        tokio::time::sleep(wait).await;
    }
    answer
}

fn cancel(world: &mut World, client: &str, id: u64) -> Response {
    let Some(index) = world.exchange.orders.iter().position(|o| o.app_order_id == id && o.client == client) else {
        return error(400, "e-orders-0006", "Order not found");
    };
    let now = (world.time)();
    if world.exchange.fill_before_cancel && !world.exchange.orders[index].status.is_finished() {
        let order = world.exchange.orders[index].clone();
        if let Some(contract) = world.contract((order.segment, order.instrument_id)) {
            let price = touch_paise(world, &contract, order.buy).unwrap_or(order.limit_paise.unwrap_or(5));
            world.exchange.fill(index, order.units(), price, now);
        }
    }
    let order = &mut world.exchange.orders[index];
    if order.status.is_finished() {
        return error(400, "e-orders-0007", &format!("Order is already {}", order.status.word()));
    }
    if world.exchange.cancels_confirm {
        order.status = Status::Cancelled;
        order.reason = "Cancelled by user".to_owned();
    } else {
        order.status = Status::PendingCancel;
    }
    order.updated_at = now;
    success("s-orders-0003", "Request sent", json!({ "AppOrderID": id }))
}

/// "15-12-2026 10:12:45": the document's form of an IST time.
fn ist(at: Timestamp) -> String {
    let india = jiff::tz::Offset::from_seconds(IST_SECONDS).unwrap_or(jiff::tz::Offset::UTC);
    at.to_zoned_datetime(jiff::tz::TimeZone::fixed(india)).strftime("%d-%m-%Y %H:%M:%S").to_string()
}

fn rupees(paise: i64) -> f64 {
    paise as f64 / 100.0
}

fn segment_name(segment: u16) -> &'static str {
    if segment == Exchange::Bse.fo().1 { "BSEFO" } else { "NSEFO" }
}

/// The order book's rows of the orders placed here for `client`, oldest first (the sample book's rows are added by the
/// caller). With repeated rows, each comes again as an older copy after it.
pub(crate) fn order_rows(world: &World, user_id: &str, client: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    for order in world.exchange.orders.iter().filter(|order| order.client == client) {
        let row = order_row(order, user_id, order.status, order.filled_units, order.updated_at);
        rows.push(row);
        if world.exchange.repeat_rows {
            rows.push(order_row(order, user_id, Status::New, 0, order.placed_at));
        }
    }
    rows
}

fn order_row(order: &PlacedOrder, user_id: &str, status: Status, filled_units: u32, updated: Timestamp) -> Value {
    let average = if filled_units == order.filled_units { order.average_paise().map_or(0.0, rupees) } else { 0.0 };
    json!({
        "LoginID": user_id, "ClientID": order.client, "AppOrderID": order.app_order_id, "OrderReferenceID": "",
        "GeneratedBy": "TWSAPI", "ExchangeOrderID": format!("1400000{}", order.app_order_id),
        "OrderCategoryType": "NORMAL", "ExchangeSegment": segment_name(order.segment),
        "ExchangeInstrumentID": order.instrument_id, "OrderSide": if order.buy { "BUY" } else { "SELL" },
        "OrderType": if order.market { "Market" } else { "Limit" }, "ProductType": "NRML", "TimeInForce": "DAY",
        "OrderPrice": order.limit_paise.map_or(0.0, rupees), "OrderQuantity": order.units(), "OrderStopPrice": 0,
        "OrderStatus": status.word(), "OrderAverageTradedPrice": average,
        "LeavesQuantity": if status.is_finished() { 0 } else { order.units() - filled_units },
        "CumulativeQuantity": filled_units, "OrderDisclosedQuantity": 0,
        "OrderGeneratedDateTime": ist(order.placed_at), "ExchangeTransactTime": ist(updated),
        "LastUpdateDateTime": ist(updated), "OrderExpiryDate": "01-01-1980 00:00:00",
        "CancelRejectReason": if status == order.status { order.reason.as_str() } else { "" },
        "OrderUniqueIdentifier": order.tag, "OrderLegStatus": "SingleOrderLeg", "BoLegDetails": 0,
        "IsSpread": false, "BoEntryOrderId": "", "MessageCode": 9004, "MessageVersion": 4, "TokenID": 0,
        "ApplicationType": 0, "SequenceNumber": 0
    })
}

/// The trade book (`GET /interactive/orders/trades`): every execution of `client`'s orders, oldest first; with
/// repeated rows, each twice.
pub(crate) fn trade_rows(world: &World, user_id: &str, client: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    for execution in &world.exchange.executions {
        let Some(order) =
            world.exchange.orders.iter().find(|o| o.app_order_id == execution.app_order_id && o.client == client)
        else {
            continue;
        };
        let row = json!({
            "LoginID": user_id, "ClientID": order.client, "AppOrderID": order.app_order_id, "OrderReferenceID": "",
            "GeneratedBy": "TWSAPI", "ExchangeOrderID": format!("1400000{}", order.app_order_id),
            "OrderCategoryType": "NORMAL", "ExchangeSegment": segment_name(order.segment),
            "ExchangeInstrumentID": order.instrument_id, "OrderSide": if order.buy { "BUY" } else { "SELL" },
            "OrderType": if order.market { "Market" } else { "Limit" }, "ProductType": "NRML", "TimeInForce": "DAY",
            "OrderPrice": order.limit_paise.map_or(0.0, rupees), "OrderQuantity": order.units(),
            "OrderStatus": order.status.word(), "OrderUniqueIdentifier": order.tag,
            "LastTradedPrice": rupees(execution.price_paise), "LastTradedQuantity": execution.units,
            "LastExecutionTransactTime": ist(execution.at), "ExecutionID": execution.trade_number.to_string(),
            "ExecutionReportIndex": 3, "IsSpread": false, "MessageCode": 9005, "MessageVersion": 4, "TokenID": 0,
            "ApplicationType": 0, "SequenceNumber": 0
        });
        if world.exchange.repeat_rows {
            rows.push(row.clone());
        }
        rows.push(row);
    }
    rows
}

/// The net positions the orders placed here and the trades made elsewhere give `client`, in units, by contract.
pub(crate) fn own_positions(world: &World, client: &str) -> Vec<(Contract, i64, i64, i64)> {
    // contract, bought units, sold units, buy value in paise
    let mut lines: Vec<(Contract, i64, i64, i64)> = Vec::new();
    let mut add = |contract: Contract, bought: i64, sold: i64, value: i64| match lines
        .iter_mut()
        .find(|line| line.0.segment == contract.segment && line.0.id == contract.id)
    {
        Some(line) => {
            line.1 += bought;
            line.2 += sold;
            line.3 += value;
        }
        None => lines.push((contract, bought, sold, value)),
    };
    for execution in &world.exchange.executions {
        let Some(order) =
            world.exchange.orders.iter().find(|o| o.app_order_id == execution.app_order_id && o.client == client)
        else {
            continue;
        };
        let Some(contract) = world.contract((order.segment, order.instrument_id)) else {
            continue;
        };
        let units = i64::from(execution.units);
        let value = units * execution.price_paise;
        if order.buy { add(contract, units, 0, value) } else { add(contract, 0, units, value) }
    }
    for (owner, contract, net) in &world.exchange.elsewhere {
        if owner == client {
            if *net >= 0 { add(*contract, *net, 0, 0) } else { add(*contract, 0, -net, 0) }
        }
    }
    lines
}

/// A new trading day at the broker (see [`Exchanges::start_day`]): each client's net positions are carried over.
pub(crate) fn new_trading_day(world: &mut World) {
    let traded = world.exchange.orders.iter().map(|order| &order.client);
    let clients: BTreeSet<String> =
        traded.chain(world.exchange.elsewhere.iter().map(|(client, ..)| client)).cloned().collect();
    let carried = clients
        .iter()
        .flat_map(|client| {
            own_positions(world, client)
                .into_iter()
                .filter(|(_, bought, sold, _)| bought != sold)
                .map(|(contract, bought, sold, _)| (client.clone(), contract, bought - sold))
        })
        .collect();
    world.exchange.start_day(carried);
}

/// What `client` holds of `contract`, in units; negative when sold.
fn net_units(world: &World, client: &str, contract: &Contract) -> i64 {
    let held =
        own_positions(world, client).into_iter().find(|(c, ..)| (c.segment, c.id) == (contract.segment, contract.id));
    held.map_or(0, |(_, bought, sold, _)| bought - sold)
}

/// A positions row in the document's shape.
pub(crate) fn position_row(client: &str, contract: &Contract, bought: i64, sold: i64, buy_value_paise: i64) -> Value {
    let buy_average = if bought > 0 { buy_value_paise as f64 / 100.0 / bought as f64 } else { 0.0 };
    json!({
        "AccountID": client, "TradingSymbol": format!("PRETEND{}{}", contract.id, if contract.is_call { "CE" } else { "PE" }),
        "ExchangeSegment": segment_name(contract.segment), "ExchangeInstrumentID": contract.id, "ProductType": "NRML",
        "Marketlot": contract.lot_size, "Multiplier": 1, "BuyAveragePrice": buy_average, "SellAveragePrice": 0,
        "OpenBuyQuantity": bought, "OpenSellQuantity": sold, "Quantity": bought - sold, "MTM": 0, "UnrealizedMTM": 0,
        "RealizedMTM": 0, "statisticsLevel": "ParentLevel", "isInterOpPosition": "false", "MessageCode": 9002,
        "MessageVersion": 1, "TokenID": 0, "ApplicationType": 0, "SequenceNumber": 0
    })
}

/// How long a test may want an order call's answer held back: longer than the app's wait for it (5 seconds).
pub const NO_ANSWER: Duration = Duration::from_secs(6);
