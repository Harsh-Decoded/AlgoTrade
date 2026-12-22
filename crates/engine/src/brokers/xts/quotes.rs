//! Reading XTS price messages (rules P1 and P2): the touchline of an instrument, from a quote answer, a subscription
//! answer or the price stream. The documents show two shapes, the fields at the top or inside "Touchline", and the
//! instrument id as a number or as text; both are read.

use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::date;
use rust_decimal::Decimal;
use serde_json::Value;

use super::{InstrumentRef, Segment};
use domain::instruments::Exchange;
use domain::market_time::ist_timestamp;

/// The last trade of one instrument as XTS reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touchline {
    pub instrument: InstrumentRef,
    /// The last traded price (LTP).
    pub last_price: Decimal,
    /// When the exchange says the last trade happened.
    pub last_traded_at: Option<Timestamp>,
    /// The exchange time of this update.
    pub updated_at: Option<Timestamp>,
    /// The previous close, for the change shown next to a price.
    pub close: Option<Decimal>,
    /// The best bid (`BidInfo`), when the message has a price on that side (brief ALG-8 C7: a paper sell fills here).
    pub bid: Option<Decimal>,
    /// The best ask (`AskInfo`), when the message has a price on that side (a paper buy fills here).
    pub ask: Option<Decimal>,
}

/// XTS times are whole seconds since midnight IST on 1 January of a year that depends on the exchange. NSE counts from
/// 1980 (worked out from the documents' examples: RELIANCE's quote 1205682353 is Fri 16 Mar 2018 at 15:45:53 IST, just
/// after the close; the subscription answer's 1453476469 is Wed 21 Jan 2026 at 15:27:49 IST; confirmed by the owner's
/// probe of 2026-12-22). BSE counts from 1970 on the owner's broker: SENSEX read from 1980 ran exactly ten years ahead
/// (2026-12-22, decision 0044). UNVERIFIED: that BSE options count like the SENSEX index.
pub fn xts_time(exchange: Exchange, seconds: i64) -> Option<Timestamp> {
    if seconds <= 0 {
        return None;
    }
    let first_year = match exchange {
        Exchange::Nse => 1980,
        Exchange::Bse => 1970,
    };
    let start = ist_timestamp(date(first_year, 1, 1), jiff::civil::Time::midnight());
    start.checked_add(jiff::SignedDuration::from_secs(seconds)).ok()
}

/// Reads one touchline message: an object, or a JSON text holding one (the subscription answer lists texts).
pub fn read_touchline(message: &Value) -> Result<Touchline, String> {
    let parsed;
    let message = match message {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).map_err(|e| format!("not JSON: {e}"))?;
            &parsed
        }
        other => other,
    };
    let segment = number(message, "ExchangeSegment")
        .and_then(|code| u16::try_from(code).ok())
        .and_then(Segment::from_code)
        .ok_or("no known ExchangeSegment")?;
    let instrument_id = number(message, "ExchangeInstrumentID")
        .and_then(|id| u64::try_from(id).ok())
        .ok_or("no ExchangeInstrumentID")?;
    let touchline = message.get("Touchline").filter(|t| t.is_object()).unwrap_or(message);
    let last_price = decimal(touchline, "LastTradedPrice").ok_or("no LastTradedPrice")?;
    let updated_at = number(message, "ExchangeTimeStamp").or_else(|| number(touchline, "LastUpdateTime"));
    let time = |seconds: i64| xts_time(segment.exchange(), seconds);
    Ok(Touchline {
        instrument: InstrumentRef { segment, instrument_id },
        last_price,
        last_traded_at: number(touchline, "LastTradedTime").and_then(time),
        updated_at: updated_at.and_then(time),
        close: decimal(touchline, "Close").filter(|close| !close.is_zero()),
        bid: best_price(touchline, "BidInfo"),
        ask: best_price(touchline, "AskInfo"),
    })
}

/// The price of the touchline's `BidInfo` or `AskInfo` (Market Data document, message 1501 and the 1502 example). A
/// price of zero is the documents' way of saying nobody bids or asks, so it counts as none.
fn best_price(touchline: &Value, side: &str) -> Option<Decimal> {
    touchline.get(side).and_then(|info| decimal(info, "Price")).filter(|price| *price > Decimal::ZERO)
}

/// The quotes of an answer's `listQuotes`: a list of texts or objects, or a single object.
pub fn read_list_quotes(list: &Value) -> Vec<Result<Touchline, String>> {
    match list {
        Value::Array(items) => items.iter().map(read_touchline).collect(),
        Value::Null => Vec::new(),
        single => vec![read_touchline(single)],
    }
}

/// A whole number that may be written as a number or as text.
fn number(value: &Value, field: &str) -> Option<i64> {
    match value.get(field)? {
        Value::Number(n) => n.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A price, read through its text so no binary rounding is involved (standard 5.14).
fn decimal(value: &Value, field: &str) -> Option<Decimal> {
    match value.get(field)? {
        Value::Number(n) => Decimal::from_str(&n.to_string()).ok(),
        Value::String(text) => Decimal::from_str(text.trim()).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;
    use serde_json::json;

    use super::*;

    fn ist(text: &str) -> Timestamp {
        let local: jiff::civil::DateTime = text.parse().unwrap();
        ist_timestamp(local.date(), local.time())
    }

    #[test]
    fn nse_times_count_seconds_from_1980_in_ist() {
        let nse = |seconds| xts_time(Exchange::Nse, seconds);
        assert_eq!(nse(1205682353), Some(ist("2018-03-16T15:45:53")), "the documents' RELIANCE quote");
        assert_eq!(nse(1453476469), Some(ist("2026-01-21T15:27:49")), "the documents' subscription answer");
        assert_eq!(nse(0), None);
    }

    /// Rules P6 and P7 on the owner's broker (decision 0044): the same moment is 315,532,800 s, exactly ten years, more
    /// in a BSE message than in an NSE one.
    #[test]
    fn k_63_bse_times_count_seconds_from_1970_in_ist() {
        const TEN_YEARS_SECS: i64 = 315_532_800;
        let at = ist("2026-12-22T11:47:05");
        let nse_seconds = 1_482_407_225;
        assert_eq!(xts_time(Exchange::Nse, nse_seconds), Some(at));
        assert_eq!(xts_time(Exchange::Bse, nse_seconds + TEN_YEARS_SECS), Some(at));
        let message = |segment: u16, id: u64, seconds: i64| {
            json!({ "ExchangeSegment": segment, "ExchangeInstrumentID": id, "LastTradedPrice": 100,
                    "LastTradedTime": seconds, "LastUpdateTime": seconds })
        };
        for (segment, id, seconds) in [
            (1, 26000, nse_seconds),
            (2, 48225, nse_seconds),
            (11, 26065, nse_seconds + TEN_YEARS_SECS),
            (12, 1_144_001, nse_seconds + TEN_YEARS_SECS),
        ] {
            let touchline = read_touchline(&message(segment, id, seconds)).unwrap();
            assert_eq!((touchline.updated_at, touchline.last_traded_at), (Some(at), Some(at)), "segment {segment}");
        }
    }

    #[test]
    fn reads_the_flat_shape_of_the_subscription_answer_with_the_id_as_text() {
        // The documents' subscription answer, as text.
        let text = Value::String(
            r#"{"MessageCode":1501,"ExchangeSegment":1,"ExchangeInstrumentID":"22","LastTradedPrice":1723,"LastTradedQunatity":15,"LastTradedTime":1453476469,"LastUpdateTime":1453476469,"PercentChange":1.54,"Open":1696.8,"High":1724,"Low":1673.1,"Close":1696.8}"#
                .to_owned(),
        );
        let touchline = read_touchline(&text).unwrap();
        assert_eq!(touchline.instrument, InstrumentRef { segment: Segment::NseCash, instrument_id: 22 });
        assert_eq!(touchline.last_price, dec!(1723));
        assert_eq!(touchline.close, Some(dec!(1696.8)));
        assert_eq!(touchline.last_traded_at, xts_time(Exchange::Nse, 1453476469));
        assert_eq!(touchline.updated_at, xts_time(Exchange::Nse, 1453476469));
    }

    #[test]
    fn alg8_c7_reads_the_best_bid_and_ask_and_takes_a_zero_price_as_none() {
        // The documents' subscription answer (flat shape, as text) and quote answer (nested): BidInfo and AskInfo.
        let flat = Value::String(
            r#"{"MessageCode":1501,"ExchangeSegment":1,"ExchangeInstrumentID":"22","LastTradedPrice":1723,"LastUpdateTime":1453476469,"AskInfo":{"Size":1,"Price":1723.5,"TotalOrders":1},"BidInfo":{"Size":271,"Price":1723,"TotalOrders":3}}"#
                .to_owned(),
        );
        let touchline = read_touchline(&flat).unwrap();
        assert_eq!((touchline.bid, touchline.ask), (Some(dec!(1723)), Some(dec!(1723.5))));
        let nested = json!({
            "MessageCode": 1502, "ExchangeSegment": 1, "ExchangeInstrumentID": 2885, "ExchangeTimeStamp": 1205682353,
            "Touchline": { "BidInfo": { "Size": 0, "Price": 0 }, "AskInfo": { "Size": 14916, "Price": 900.05 },
                           "LastTradedPrice": 900.05, "LastUpdateTime": 1205682353 }
        });
        let touchline = read_touchline(&nested).unwrap();
        assert_eq!((touchline.bid, touchline.ask), (None, Some(dec!(900.05))), "nobody bids: price 0");
        let without = json!({ "ExchangeSegment": 2, "ExchangeInstrumentID": 48225, "LastTradedPrice": 136.45 });
        let touchline = read_touchline(&without).unwrap();
        assert_eq!((touchline.bid, touchline.ask), (None, None));
    }

    #[test]
    fn reads_the_nested_shape_of_the_quote_answer() {
        // The documents' quote answer for RELIANCE (2885).
        let quote = json!({
            "MessageCode": 1502, "ExchangeSegment": 1, "ExchangeInstrumentID": 2885, "ExchangeTimeStamp": 1205682353,
            "Touchline": { "LastTradedPrice": 900.05, "LastTradedTime": 1205682353, "LastUpdateTime": 1205682353,
                           "Close": 900.05 }
        });
        let touchline = read_touchline(&quote).unwrap();
        assert_eq!(touchline.instrument.instrument_id, 2885);
        assert_eq!(touchline.last_price, dec!(900.05), "read exactly, without float rounding");
        assert_eq!(touchline.updated_at, xts_time(Exchange::Nse, 1205682353));
    }

    #[test]
    fn a_message_without_a_price_or_a_known_segment_is_an_error() {
        assert!(read_touchline(&json!({"ExchangeSegment": 1, "ExchangeInstrumentID": 22})).is_err());
        assert!(
            read_touchline(&json!({"ExchangeSegment": 3, "ExchangeInstrumentID": 22, "LastTradedPrice": 1})).is_err()
        );
        assert!(read_touchline(&Value::String("not json".to_owned())).is_err());
    }

    #[test]
    fn list_quotes_may_be_a_list_or_one_object() {
        let one = json!({"ExchangeSegment": 2, "ExchangeInstrumentID": 48225, "LastTradedPrice": 120.5});
        assert_eq!(read_list_quotes(&one).len(), 1);
        assert_eq!(read_list_quotes(&json!([one, one])).len(), 2);
        assert!(read_list_quotes(&Value::Null).is_empty());
    }
}
