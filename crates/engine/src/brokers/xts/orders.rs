//! The XTS Interactive API's order calls for live runs (brief ALG-9 C2, C5, C7, C8, C10; decision 0037), from the
//! owner's Interactive document: Place Order (`POST <api>/orders`), Cancel Order (`DELETE <api>/orders?appOrderID=`)
//! and the Trade Book (`GET <api>/orders/trades`); the order book read is in `book`. Only the live order route calls
//! them, only for a run the owner made Live (rule A5), and a development build only on the pretend XTS (rule C12).
//!
//! What the document leaves unclear is marked UNVERIFIED and is settled by the broker's answers and the owner's first
//! live day: the quantity is sent in lots ("Quantity to transact. In terms of Lots", Q-24), while the owner's broker
//! gives the books' quantities in units (rule Y8); the order type is written as in the request example
//! (`LIMIT`, `MARKET`; the login's list of values writes `Limit`, `Market`); the algo ID and category go as `algoID`
//! and `algoCategory`, which only the code examples show.

use std::time::Duration;

use jiff::Timestamp;
use reqwest::Method;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Value, json};

use domain::live::TryKind;
use domain::orders::OrderSide;

use super::book::{Unread, broker_time, instrument_id, read_rows};
use super::interactive::{ApiSession, InteractiveClient, ReadKind, decimal};
use super::rest::{Call, XtsError, bad, send, session};

/// C8 (PICK 103): a Place Order or Cancel Order without an answer in this long has an unknown outcome; it is never sent
/// again (addendum C.9).
pub const ORDER_CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// XTS's limit on an order's unique identifier.
pub const MAX_TAG_CHARS: usize = 20;
/// C2 (PICK 98): live orders carry the position overnight (plan p.17), so they are NRML, valid for the day.
const PRODUCT: &str = "NRML";
const VALIDITY: &str = "DAY";

/// One live order as the broker is asked to place it (C2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderRequest {
    /// `NSEFO` or `BSEFO`.
    pub segment: String,
    pub instrument_id: u64,
    pub side: OrderSide,
    pub kind: TryKind,
    /// Whole lots (UNVERIFIED unit, see the module's note).
    pub lots: u32,
    /// A limit's price (C4); `None` for a market order.
    pub limit_price: Option<Decimal>,
    /// The order's tag, sent as its unique identifier (C11, at most 20 characters).
    pub tag: String,
    /// The account's algo ID and category, when set (D1).
    pub algo_id: Option<String>,
    pub algo_category: Option<String>,
}

/// The Place Order body (C2). It carries no token or key, so it is stored with the order as it was sent.
pub fn order_body(request: &OrderRequest, dealer_client: Option<&str>) -> Value {
    let mut body = json!({
        "exchangeSegment": request.segment,
        "exchangeInstrumentID": request.instrument_id,
        "productType": PRODUCT,
        "orderType": match request.kind {
            TryKind::Limit => "LIMIT",
            TryKind::Market => "MARKET",
        },
        "orderSide": match request.side {
            OrderSide::Buy => "BUY",
            OrderSide::Sell => "SELL",
        },
        "timeInForce": VALIDITY,
        "disclosedQuantity": 0,
        "orderQuantity": request.lots,
        // A number, as in the document's example; a price has two decimal places, which a double keeps exactly
        // enough to be written back the same.
        "limitPrice": request.limit_price.and_then(|price| price.to_f64()).map_or(json!(0), |price| json!(price)),
        "stopPrice": 0,
        "orderUniqueIdentifier": request.tag,
    });
    if let Some(client) = dealer_client {
        body["clientID"] = json!(client);
    }
    if let Some(algo_id) = &request.algo_id {
        body["algoID"] = json!(algo_id);
        if let Some(category) = &request.algo_category {
            body["algoCategory"] = json!(category);
        }
    }
    body
}

/// What became of a Place Order (C7, C8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceOutcome {
    /// The broker took it: its order number (`AppOrderID`). Placing is asynchronous: the order book says what follows.
    Placed { broker_order_id: String },
    /// The broker refused it with these words: it is never sent again (C7).
    Rejected { reason: String },
    /// The session ended (C13).
    SessionEnded { reason: String },
    /// No answer in time, the connection broke, or an answer the app cannot read: the order may or may not be at the
    /// broker, so it is looked up by its tag and never sent again (C8).
    Unknown { reason: String },
}

/// What became of a Cancel Order. Whatever it says, the order book decides what the order did (C8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelOutcome {
    Sent,
    Refused { reason: String },
    SessionEnded { reason: String },
    Unknown { reason: String },
}

/// One execution in the broker's trade book (C5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerTrade {
    /// The order's number (`AppOrderID`).
    pub broker_order_id: String,
    /// The broker's trade number (`ExecutionID`).
    pub trade_number: String,
    /// The order's tag as sent (`OrderUniqueIdentifier`); empty for an order placed elsewhere.
    pub tag: String,
    pub segment: String,
    pub instrument_id: u64,
    pub side: Option<OrderSide>,
    /// This execution's quantity (`LastTradedQuantity`), in units (rule Y8).
    pub quantity: i64,
    /// This execution's price (`LastTradedPrice`).
    pub price: Decimal,
    /// The exchange's time of the execution (`LastExecutionTransactTime`, IST).
    pub at: Option<Timestamp>,
}

impl InteractiveClient {
    /// Place Order (C2): one try, within 5 seconds (C8).
    pub async fn place_order(&self, api_session: &ApiSession, request: &OrderRequest) -> PlaceOutcome {
        let body = order_body(request, api_session.dealer_client.as_deref());
        let call = Call {
            method: Method::POST,
            url: api_session.api.join("/orders"),
            token: Some(&api_session.token),
            body: Some(body),
            timeout: ORDER_CALL_TIMEOUT,
        };
        match send(self.http(), call).await.map_err(session) {
            Ok(result) => match read_placed(&result) {
                Ok(broker_order_id) => PlaceOutcome::Placed { broker_order_id },
                Err(e) => PlaceOutcome::Unknown { reason: e.to_string() },
            },
            Err(XtsError::SessionEnded { description, .. }) => PlaceOutcome::SessionEnded { reason: description },
            // A refusal the broker gave for the order itself; a server error may come after it took the order.
            Err(XtsError::Refused { status, description, .. }) if status < 500 => {
                PlaceOutcome::Rejected { reason: description }
            }
            // XTS's own limit: the order was not taken (the app keeps under it, C10), and it is not sent again.
            Err(XtsError::TooManyRequests) => PlaceOutcome::Rejected { reason: XtsError::TooManyRequests.to_string() },
            Err(e) => PlaceOutcome::Unknown { reason: e.to_string() },
        }
    }

    /// Cancel Order (C6): one try, within 5 seconds. `tag` goes with it, as the document's parameter list asks
    /// (UNVERIFIED: its examples send only the order number).
    pub async fn cancel_order(&self, api_session: &ApiSession, broker_order_id: &str, tag: &str) -> CancelOutcome {
        let mut url = api_session.api.join("/orders");
        url.query_pairs_mut().append_pair("appOrderID", broker_order_id).append_pair("orderUniqueIdentifier", tag);
        if let Some(client) = api_session.dealer_client.as_deref() {
            url.query_pairs_mut().append_pair("clientID", client);
        }
        let call = Call {
            method: Method::DELETE,
            url,
            token: Some(&api_session.token),
            body: None,
            timeout: ORDER_CALL_TIMEOUT,
        };
        match send(self.http(), call).await.map_err(session) {
            Ok(_) => CancelOutcome::Sent,
            Err(XtsError::SessionEnded { description, .. }) => CancelOutcome::SessionEnded { reason: description },
            Err(XtsError::Refused { status, description, .. }) if status < 500 => {
                CancelOutcome::Refused { reason: description }
            }
            Err(e) => CancelOutcome::Unknown { reason: e.to_string() },
        }
    }

    /// The account's trade book (C5): today's executions, with how many could not be read. One try, in its turn.
    pub async fn trade_book(&self, api_session: &ApiSession) -> Result<(Vec<BrokerTrade>, Unread), XtsError> {
        let result = self.read(api_session, ReadKind::TradeBook, "/orders/trades", &[]).await?;
        read_trade_book(&result)
    }
}

/// The Place Order answer's `result`: `{AppOrderID, OrderUniqueIdentifier, ClientID}`.
pub fn read_placed(result: &Value) -> Result<String, XtsError> {
    result
        .get("AppOrderID")
        .and_then(id_text)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| bad("the Place Order answer has no order number"))
}

/// The trade book's `result`: a list of executions. A row the app cannot read (no order or trade number, or no
/// quantity or price) is left out and counted.
pub fn read_trade_book(result: &Value) -> Result<(Vec<BrokerTrade>, Unread), XtsError> {
    let rows = match result {
        Value::Array(rows) => rows,
        Value::Object(_) => ["tradeBook", "TradeBook"]
            .iter()
            .find_map(|name| result.get(*name).and_then(Value::as_array))
            .ok_or_else(|| bad("the trade book answer is not a list"))?,
        Value::Null => return Ok((Vec::new(), Unread::default())),
        _ => return Err(bad("the trade book answer is not a list")),
    };
    Ok(read_rows(rows, read_trade))
}

fn read_trade(row: &Value) -> Result<BrokerTrade, &'static str> {
    let text = |name: &str| row.get(name).and_then(id_text);
    let numbered = |name: &'static str| text(name).filter(|id| !id.is_empty()).ok_or(name);
    let quantity = row.get("LastTradedQuantity").and_then(whole).filter(|units| *units > 0);
    let price = row.get("LastTradedPrice").and_then(decimal).filter(|price| *price >= Decimal::ZERO);
    Ok(BrokerTrade {
        broker_order_id: numbered("AppOrderID")?,
        trade_number: numbered("ExecutionID")?,
        tag: text("OrderUniqueIdentifier").unwrap_or_default(),
        segment: text("ExchangeSegment").unwrap_or_default(),
        instrument_id: instrument_id(row).unwrap_or_default(),
        side: match text("OrderSide").as_deref().map(str::to_ascii_uppercase).as_deref() {
            Some("BUY") => Some(OrderSide::Buy),
            Some("SELL") => Some(OrderSide::Sell),
            _ => None,
        },
        quantity: quantity.ok_or("LastTradedQuantity")?,
        price: price.ok_or("LastTradedPrice")?,
        at: text("LastExecutionTransactTime").as_deref().and_then(broker_time),
    })
}

/// An id given as a number or as text.
fn id_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A whole quantity, as a number or as text.
fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    fn request() -> OrderRequest {
        OrderRequest {
            segment: "NSEFO".to_owned(),
            instrument_id: 35_234,
            side: OrderSide::Buy,
            kind: TryKind::Limit,
            lots: 1,
            limit_price: Some(dec!(184.30)),
            tag: "R12-48213".to_owned(),
            algo_id: None,
            algo_category: None,
        }
    }

    #[test]
    fn c2_a_limit_buy_goes_as_the_documents_place_order_body() {
        let body = order_body(&request(), None);
        assert_eq!(
            body,
            json!({
                "exchangeSegment": "NSEFO", "exchangeInstrumentID": 35_234, "productType": "NRML",
                "orderType": "LIMIT", "orderSide": "BUY", "timeInForce": "DAY", "disclosedQuantity": 0,
                "orderQuantity": 1, "limitPrice": 184.3, "stopPrice": 0, "orderUniqueIdentifier": "R12-48213"
            })
        );
    }

    #[test]
    fn c2_a_market_sell_for_a_dealers_client_with_an_algo_id_carries_them_and_no_price() {
        let request = OrderRequest {
            side: OrderSide::Sell,
            kind: TryKind::Market,
            lots: 27,
            limit_price: None,
            algo_id: Some("21001".to_owned()),
            algo_category: Some("211".to_owned()),
            ..request()
        };
        let body = order_body(&request, Some("PRETEND02"));
        assert_eq!(body["orderType"], "MARKET");
        assert_eq!(body["orderSide"], "SELL");
        assert_eq!(body["orderQuantity"], 27);
        assert_eq!(body["limitPrice"], 0);
        assert_eq!(body["clientID"], "PRETEND02");
        assert_eq!((body["algoID"].as_str(), body["algoCategory"].as_str()), (Some("21001"), Some("211")));
        assert!(body.get("token").is_none() && body.get("Authorization").is_none(), "no token is stored");
    }

    #[test]
    fn c5_reads_the_documents_place_order_answer_and_trade_book() {
        let placed = json!({ "AppOrderID": 2_190_766_863_u64, "OrderUniqueIdentifier": "123abc", "ClientID": "SYMP1" });
        assert_eq!(read_placed(&placed).unwrap(), "2190766863");
        assert!(read_placed(&json!({})).is_err());
        let book = json!([{
            "LoginID": "SYMP", "ClientID": "SYMP", "AppOrderID": 648_468_731, "OrderReferenceID": "",
            "GeneratedBy": "TWSAPI", "ExchangeOrderID": "1005239196374109", "OrderCategoryType": "NORMAL",
            "ExchangeSegment": "NSECM", "ExchangeInstrumentID": "16921", "OrderSide": "BUY", "OrderType": "Limit",
            "ProductType": "NRML", "TimeInForce": "DAY", "OrderPrice": 254.55, "OrderQuantity": 1, "OrderStopPrice": 0,
            "OrderStatus": "Filled", "OrderAverageTradedPrice": 254.55, "LeavesQuantity": 0, "CumulativeQuantity": 1,
            "OrderDisclosedQuantity": 0, "OrderGeneratedDateTime": "14-05-2021 11:17:29",
            "ExchangeTransactTime": "14-05-2021 11:17:30", "LastUpdateDateTime": "14-05-2021 11:17:29",
            "OrderUniqueIdentifier": "123abc", "OrderLegStatus": "SingleOrderLeg", "LastTradedPrice": 254.55,
            "LastTradedQuantity": 1, "LastExecutionTransactTime": "14-05-2021 11:17:29", "ExecutionID": "3308927",
            "ExecutionReportIndex": 3, "IsSpread": false, "MessageCode": 9005, "MessageVersion": 4, "TokenID": 0,
            "ApplicationType": 0, "SequenceNumber": 0
        }]);
        let (trades, unread) = read_trade_book(&book).unwrap();
        assert_eq!(unread, Unread::default());
        let trade = &trades[0];
        assert_eq!((trade.broker_order_id.as_str(), trade.trade_number.as_str()), ("648468731", "3308927"));
        assert_eq!((trade.tag.as_str(), trade.instrument_id, trade.side), ("123abc", 16921, Some(OrderSide::Buy)));
        assert_eq!((trade.quantity, trade.price), (1, dec!(254.55)));
        assert_eq!(trade.at, Some("2021-05-14T05:47:29Z".parse().unwrap()), "IST");
    }

    #[test]
    fn c5_an_execution_without_its_numbers_is_left_out_and_counted_and_an_empty_book_is_nothing() {
        let book = json!([
            { "AppOrderID": 1, "LastTradedQuantity": 1, "LastTradedPrice": 10 },
            { "ExecutionID": "9", "LastTradedQuantity": 1, "LastTradedPrice": 10 },
            { "AppOrderID": "7", "ExecutionID": "9", "LastTradedQuantity": "2", "LastTradedPrice": "10.50",
              "ExchangeInstrumentId": "35234" }
        ]);
        let (trades, unread) = read_trade_book(&book).unwrap();
        assert_eq!((trades.len(), unread.rows), (1, 2));
        assert_eq!(unread.field_names(), "AppOrderID, ExecutionID", "rule X3");
        assert_eq!((trades[0].quantity, trades[0].price), (2, dec!(10.50)));
        assert_eq!(trades[0].instrument_id, 35234, "rule X1: either name of the contract number");
        assert_eq!(read_trade_book(&Value::Null).unwrap().0.len(), 0);
        assert!(read_trade_book(&json!("no")).is_err());
    }
}
