//! The XTS Interactive API's order book and net positions (brief ALG-6 rule C3), read-only, from the "OrderBook And
//! TradeBook" and "Position" pages of the owner's Interactive document: `GET <api>/orders` and
//! `GET <api>/portfolio/positions?dayOrNet=NetWise`, each with `clientID` for a dealer key. Values come as numbers or
//! as numeric text (the document's positions example has both). What the document leaves unclear is marked UNVERIFIED
//! and is checked at the owner's first login. No order call exists here (rule E1).

use jiff::Timestamp;
use jiff::civil::DateTime;
use rust_decimal::Decimal;
use serde_json::Value;

use domain::market_time::ist_timestamp;
use domain::orders::OrderSide;

use super::Segment;
use super::interactive::decimal;
use super::rest::{XtsError, bad};

/// The `dayOrNet` value of the positions call. UNVERIFIED: the request example says `DayWise` (so net is `NetWise`),
/// the code examples `daywise`, and the login answer's list of values `DAY` and `NET`.
pub const NET_POSITIONS: &str = "NetWise";

/// One order of the broker's order book, as the broker reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerOrder {
    /// The broker's order number (`AppOrderID`).
    pub order_id: String,
    /// The exchange segment's name, such as NSEFO.
    pub segment: String,
    pub instrument_id: u64,
    /// `None` for a side the app does not know.
    pub side: Option<OrderSide>,
    /// Such as Market, Limit, StopLimit or StopMarket.
    pub order_type: String,
    /// Such as NRML or MIS.
    pub product: String,
    pub price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub quantity: i64,
    pub filled_quantity: i64,
    /// The average fill price; `None` while nothing is filled.
    pub average_price: Option<Decimal>,
    /// Such as New, PartiallyFilled, Filled, Cancelled, Rejected (the document's Order Status list).
    pub status: String,
    /// When the broker took the order (`OrderGeneratedDateTime`, IST).
    pub placed_at: Option<Timestamp>,
    /// The broker's reason for a cancel or rejection; empty when none.
    pub reason: String,
    /// The order's unique identifier as it was sent (`OrderUniqueIdentifier`): a live run's tag, such as R12-48213
    /// (brief ALG-9 C11), or empty for an order placed elsewhere.
    pub tag: String,
}

/// One net position, as the broker reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerPosition {
    pub segment: String,
    pub instrument_id: u64,
    /// The broker's trading symbol, when it gives one.
    pub symbol: Option<String>,
    pub product: String,
    /// Bought minus sold, in units: positive is long, negative short, zero closed.
    pub net_quantity: i64,
    /// The average buy price; `None` when nothing was bought.
    pub buy_average: Option<Decimal>,
    /// The average sell price; `None` when nothing was sold.
    pub sell_average: Option<Decimal>,
    /// The broker's mark-to-market.
    pub mtm: Option<Decimal>,
}

/// The order book's `result`: a list of orders. An order the app cannot read (no order number or instrument) is left
/// out; how many were left out is returned with the rest, for the log.
pub fn read_order_book(result: &Value) -> Result<(Vec<BrokerOrder>, usize), XtsError> {
    let rows = rows(result, &["orderBook", "OrderBook"]).ok_or_else(|| bad("the order book answer is not a list"))?;
    let mut orders = Vec::new();
    let mut skipped = 0;
    for row in rows {
        match read_order(row) {
            Some(order) => orders.push(order),
            None => skipped += 1,
        }
    }
    Ok((orders, skipped))
}

fn read_order(row: &Value) -> Option<BrokerOrder> {
    let order_id = text_or_number(row.get("AppOrderID")?).filter(|id| !id.is_empty() && id != "0")?;
    let filled_quantity = quantity(row, "CumulativeQuantity").unwrap_or(0);
    let price = |name: &str| row.get(name).and_then(decimal).filter(|price| !price.is_zero());
    Some(BrokerOrder {
        order_id,
        segment: segment(row.get("ExchangeSegment")?)?,
        instrument_id: id(row.get("ExchangeInstrumentID")?)?,
        side: text(row, "OrderSide").and_then(|side| match side.to_uppercase().as_str() {
            "BUY" => Some(OrderSide::Buy),
            "SELL" => Some(OrderSide::Sell),
            _ => None,
        }),
        order_type: text(row, "OrderType").unwrap_or_default(),
        product: text(row, "ProductType").unwrap_or_default(),
        price: price("OrderPrice"),
        stop_price: price("OrderStopPrice"),
        quantity: quantity(row, "OrderQuantity").unwrap_or(0),
        filled_quantity,
        // The document's example gives an average price for an order with nothing filled, so it counts only once
        // something is filled.
        average_price: price("OrderAverageTradedPrice").filter(|_| filled_quantity > 0),
        status: text(row, "OrderStatus").unwrap_or_default(),
        placed_at: text(row, "OrderGeneratedDateTime").as_deref().and_then(broker_time),
        reason: text(row, "CancelRejectReason").unwrap_or_default(),
        tag: text(row, "OrderUniqueIdentifier").unwrap_or_default(),
    })
}

/// The positions call's `result`: a list of positions (the document), or `{positionList: [...]}` (UNVERIFIED: older
/// servers). A position the app cannot read is left out and counted, as in the order book.
pub fn read_positions(result: &Value) -> Result<(Vec<BrokerPosition>, usize), XtsError> {
    let rows =
        rows(result, &["positionList", "PositionList"]).ok_or_else(|| bad("the positions answer is not a list"))?;
    let mut positions = Vec::new();
    let mut skipped = 0;
    for row in rows {
        match read_position(row) {
            Some(position) => positions.push(position),
            None => skipped += 1,
        }
    }
    Ok((positions, skipped))
}

fn read_position(row: &Value) -> Option<BrokerPosition> {
    let bought = quantity(row, "OpenBuyQuantity");
    let sold = quantity(row, "OpenSellQuantity");
    // "Quantity" is the net outstanding quantity; without it, bought minus sold.
    let net_quantity = quantity(row, "Quantity").or_else(|| Some(bought? - sold?))?;
    let average = |name: &str, units: Option<i64>| {
        let price = row.get(name).and_then(decimal).filter(|price| !price.is_zero());
        match units {
            Some(units) => price.filter(|_| units > 0),
            None => price,
        }
    };
    Some(BrokerPosition {
        segment: segment(row.get("ExchangeSegment")?)?,
        instrument_id: id(row.get("ExchangeInstrumentID")?)?,
        symbol: text(row, "TradingSymbol").filter(|symbol| !symbol.is_empty()),
        product: text(row, "ProductType").unwrap_or_default(),
        net_quantity,
        buy_average: average("BuyAveragePrice", bought),
        sell_average: average("SellAveragePrice", sold),
        mtm: row.get("MTM").and_then(decimal),
    })
}

/// The rows of a list answer: the list itself, or the list inside one of `names`.
fn rows<'a>(result: &'a Value, names: &[&str]) -> Option<&'a Vec<Value>> {
    match result {
        Value::Array(rows) => Some(rows),
        Value::Object(object) => names.iter().find_map(|name| object.get(*name)).and_then(Value::as_array),
        _ => None,
    }
}

fn text(row: &Value, name: &str) -> Option<String> {
    row.get(name).and_then(text_or_number).map(|text| text.chars().filter(|c| !c.is_control()).take(200).collect())
}

fn text_or_number(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A whole quantity, as a number or as text.
fn quantity(row: &Value, name: &str) -> Option<i64> {
    let amount = row.get(name).and_then(decimal)?;
    (amount.fract().is_zero()).then(|| i64::try_from(amount).ok()).flatten()
}

fn id(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// The segment's name, such as NSEFO; a segment given by its number (UNVERIFIED: some answers may) is named too.
fn segment(value: &Value) -> Option<String> {
    let name = match value {
        Value::Number(number) => Segment::from_code(u16::try_from(number.as_u64()?).ok()?)?.name().to_owned(),
        Value::String(text) => text.trim().to_uppercase(),
        _ => return None,
    };
    (!name.is_empty()).then_some(name)
}

/// The broker's times are IST: "14-05-2021 11:17:29" in the document. ISO 8601 is read too, and a time with an
/// offset as given. The document's "01-01-1980 00:00:00" (no date set) means none.
pub fn broker_time(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    if let Ok(at) = text.parse::<Timestamp>() {
        return Some(at);
    }
    let civil = DateTime::strptime("%d-%m-%Y %H:%M:%S", text).ok().or_else(|| text.parse::<DateTime>().ok())?;
    (civil.year() >= 2000).then(|| ist_timestamp(civil.date(), civil.time()))
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};
    use rust_decimal_macros::dec;
    use serde_json::json;

    use super::*;

    /// The document's order book example, whole.
    fn documents_order() -> Value {
        json!({
            "LoginID": "SYMP1", "ClientID": "SYMP1", "AppOrderID": 648468730, "OrderReferenceID": "",
            "GeneratedBy": "TWSAPI", "ExchangeOrderID": "1005239196374108", "OrderCategoryType": "NORMAL",
            "ExchangeSegment": "NSECM", "ExchangeInstrumentID": 16921, "OrderSide": "BUY", "OrderType": "Limit",
            "ProductType": "NRML", "TimeInForce": "DAY", "OrderPrice": 254.55, "OrderQuantity": 15,
            "OrderStopPrice": 0, "OrderStatus": "New", "OrderAverageTradedPrice": 250.4, "LeavesQuantity": 1,
            "CumulativeQuantity": 0, "OrderDisclosedQuantity": 0, "OrderGeneratedDateTime": "14-05-2021 11:17:29",
            "ExchangeTransactTime": "14-05-2021 11:17:30", "LastUpdateDateTime": "14-05-2021 11:17:29",
            "OrderExpiryDate": "01-01-1980 00:00:00", "CancelRejectReason": "", "OrderUniqueIdentifier": "123abc",
            "OrderLegStatus": "SingleOrderLeg", "BoLegDetails": 0, "IsSpread": false, "BoEntryOrderId": "",
            "MessageCode": 9004, "MessageVersion": 4, "TokenID": 0, "ApplicationType": 0, "SequenceNumber": 0
        })
    }

    #[test]
    fn c3_reads_the_documents_order_book_answer() {
        let (orders, skipped) = read_order_book(&json!([documents_order()])).unwrap();
        assert_eq!(skipped, 0);
        let order = &orders[0];
        assert_eq!(
            (order.order_id.as_str(), order.segment.as_str(), order.instrument_id),
            ("648468730", "NSECM", 16921)
        );
        assert_eq!(
            (order.side, order.order_type.as_str(), order.product.as_str()),
            (Some(OrderSide::Buy), "Limit", "NRML")
        );
        assert_eq!((order.price, order.stop_price), (Some(dec!(254.55)), None));
        assert_eq!((order.quantity, order.filled_quantity), (15, 0));
        assert_eq!(order.average_price, None, "nothing filled, so no average price");
        assert_eq!(order.status, "New");
        assert_eq!(order.placed_at, Some(ist_timestamp(date(2021, 5, 14), time(11, 17, 29, 0))), "the time is IST");
    }

    #[test]
    fn c3_reads_a_filled_market_order_written_as_text() {
        let order = json!({
            "AppOrderID": "1210483328", "ExchangeSegment": "NSEFO", "ExchangeInstrumentID": "35234",
            "OrderSide": "SELL", "OrderType": "Market", "ProductType": "NRML", "OrderPrice": "0",
            "OrderQuantity": "65", "CumulativeQuantity": "65", "OrderAverageTradedPrice": "201.70",
            "OrderStatus": "Filled", "OrderGeneratedDateTime": "2026-12-15T10:12:45", "CancelRejectReason": ""
        });
        let (orders, _) = read_order_book(&json!([order])).unwrap();
        let order = &orders[0];
        assert_eq!((order.side, order.price, order.average_price), (Some(OrderSide::Sell), None, Some(dec!(201.70))));
        assert_eq!((order.quantity, order.filled_quantity, order.instrument_id), (65, 65, 35234));
        assert_eq!(order.placed_at, Some(ist_timestamp(date(2026, 12, 15), time(10, 12, 45, 0))));
    }

    #[test]
    fn c3_an_order_without_number_or_instrument_is_left_out_and_counted() {
        let mut no_number = documents_order();
        no_number["AppOrderID"] = json!(0);
        let mut no_instrument = documents_order();
        no_instrument.as_object_mut().unwrap().remove("ExchangeInstrumentID");
        let (orders, skipped) = read_order_book(&json!([documents_order(), no_number, no_instrument])).unwrap();
        assert_eq!((orders.len(), skipped), (1, 2));
        assert_eq!(read_order_book(&json!([])).unwrap().0, [], "no orders today");
        assert!(read_order_book(&json!("x")).is_err());
    }

    #[test]
    fn c3_reads_the_documents_positions_answer() {
        let result = json!([{
            "AccountID": "SYMP1", "TradingSymbol": "ACC", "ExchangeSegment": "NSECM", "ExchangeInstrumentID": 22,
            "ProductType": "CNC", "Marketlot": 1, "Multiplier": 1, "BuyAveragePrice": 41.78, "SellAveragePrice": 41.63,
            "OpenBuyQuantity": 10, "OpenSellQuantity": 0, "Quantity": 10, "BuyAmount": 1671, "SellAmount": 2498,
            "NetAmount": 827, "UnrealizedMTM": 0, "RealizedMTM": 0, "MTM": 0, "BEP": 0,
            "SumOfTradedQuantityAndPriceBuy": 1671, "SumOfTradedQuantityAndPriceSell": 2498,
            "statisticsLevel": "ParentLevel", "isInterOpPosition": "true",
            "childPositions": { "AccountID": "SYMP1", "Quantity": "10" },
            "MessageCode": 9002, "MessageVersion": 1, "TokenID": 0, "ApplicationType": 0, "SequenceNumber": 0
        }]);
        let (positions, skipped) = read_positions(&result).unwrap();
        assert_eq!(skipped, 0);
        let position = &positions[0];
        assert_eq!(
            (position.segment.as_str(), position.instrument_id, position.symbol.as_deref()),
            ("NSECM", 22, Some("ACC"))
        );
        assert_eq!((position.product.as_str(), position.net_quantity), ("CNC", 10));
        assert_eq!(position.buy_average, Some(dec!(41.78)));
        assert_eq!(position.sell_average, None, "nothing sold: the document's 41.63 is not an average of anything");
        assert_eq!(position.mtm, Some(dec!(0)));
    }

    #[test]
    fn c3_reads_a_position_list_short_positions_and_text_values() {
        let short = json!({
            "ExchangeSegment": "NSEFO", "ExchangeInstrumentID": "35235", "ProductType": "NRML",
            "OpenBuyQuantity": "0", "OpenSellQuantity": "65", "SellAveragePrice": "201.70", "BuyAveragePrice": "0",
            "MTM": "429.00"
        });
        let (positions, _) = read_positions(&json!({ "positionList": [short] })).unwrap();
        let position = &positions[0];
        assert_eq!(position.net_quantity, -65, "without Quantity: bought minus sold");
        assert_eq!((position.buy_average, position.sell_average), (None, Some(dec!(201.70))));
        assert_eq!((position.mtm, position.symbol.clone()), (Some(dec!(429.00)), None));
    }

    #[test]
    fn c3_a_segment_given_by_its_number_is_named() {
        let row = json!({ "ExchangeSegment": 2, "ExchangeInstrumentID": 35001, "Quantity": 0 });
        assert_eq!(read_positions(&json!([row])).unwrap().0[0].segment, "NSEFO");
    }

    #[test]
    fn broker_times_are_ist_unless_they_carry_an_offset() {
        assert_eq!(broker_time("15-12-2026 09:41:03"), Some(ist_timestamp(date(2026, 12, 15), time(9, 41, 3, 0))));
        assert_eq!(broker_time("2026-12-15T04:11:03Z"), Some(ist_timestamp(date(2026, 12, 15), time(9, 41, 3, 0))));
        assert_eq!(broker_time("01-01-1980 00:00:00"), None, "the document's empty date");
        assert_eq!(broker_time("soon"), None);
    }
}
