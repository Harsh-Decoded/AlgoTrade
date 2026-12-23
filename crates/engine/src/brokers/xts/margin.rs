//! The broker's margin calculator (brief ALG-8 C6, PICK 11; XTS Interactive document "Regular Order Margin", POST
//! /orders/margindetails): what an opening needs before any order of it goes out. Asked on the client account's
//! session; nothing is placed by it. The fields and units are as the document shows them, UNVERIFIED until the
//! owner's first paper day (docs/xts/XTS_INTERACTIVE_NOTES.txt).

use std::time::Duration;

use domain::orders::OrderSide;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Value, json};

use super::Segment;
use super::interactive::decimal;
use super::rest::{XtsError, bad};

/// Rule C6: no answer within 3 seconds means the margin could not be checked.
pub const MARGIN_TIMEOUT: Duration = Duration::from_secs(3);

/// Synthetic futures and hedges are carried overnight, so they are priced as carry-forward orders.
const PRODUCT_TYPE: &str = "NRML";
/// A limit order at the price the paper fill would use, so the calculator counts the premium of a bought option.
const ORDER_TYPE: &str = "LIMIT";
const SESSION_TYPE: &str = "NORMAL";

/// One order of an opening, as the calculator takes it. Both legs of a synthetic future go in one portfolio, so the
/// broker can count the bought leg against the sold one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarginLine {
    pub segment: Segment,
    pub instrument_id: u64,
    pub side: OrderSide,
    /// "Quantity to transact. In terms of Lots" (the document).
    pub lots: u32,
    pub price: Decimal,
}

/// The calculator's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarginAnswer {
    /// "Total margin required (in currency units) to place the order".
    pub required: Decimal,
    /// The broker's own check against the real account's margin. A paper run measures `required` against the paper
    /// ledger instead (rule C6), so `false` is a refusal only when the account's margin is not the reason.
    pub is_valid: bool,
    /// "Margin deficit amount if available margin is insufficient."
    pub shortfall: Decimal,
    /// The broker's words when `is_valid` is false.
    pub error_message: Option<String>,
}

impl MarginAnswer {
    /// Whether the broker refused the orders for a reason other than the real account's margin (an unknown contract,
    /// a closed segment): then the margin could not be checked (rule C6).
    pub fn is_refused(&self) -> bool {
        !self.is_valid && self.shortfall <= Decimal::ZERO
    }
}

/// The request body: `{clientID?, portfolio: [{exchange, exchangeInstrumentId, productType, orderType, orderSide,
/// quantity, price, stopPrice, userID, orderSessionType}]}`. `clientID` is sent for a dealer key only (the document:
/// "Client ID Mandatory in case of Dealer").
pub fn margin_request(dealer_client: Option<&str>, user_id: &str, lines: &[MarginLine]) -> Value {
    let portfolio: Vec<Value> = lines
        .iter()
        .map(|line| {
            json!({
                "exchange": line.segment.code(),
                "exchangeInstrumentId": line.instrument_id,
                "productType": PRODUCT_TYPE,
                "orderType": ORDER_TYPE,
                "orderSide": match line.side { OrderSide::Buy => "BUY", OrderSide::Sell => "SELL" },
                "quantity": line.lots,
                // A number, as in the document's example (rule X4); a Decimal alone would go out as text.
                "price": line.price.to_f64().map_or(json!(0), |price| json!(price)),
                "stopPrice": 0,
                "userID": user_id,
                "orderSessionType": SESSION_TYPE,
            })
        })
        .collect();
    let mut body = json!({ "portfolio": portfolio });
    if let Some(client) = dealer_client {
        body["clientID"] = Value::String(client.to_owned());
    }
    body
}

/// The answer's `result`: `{brokerageDeatils: {IsValid, MarginRequired, MarginAvailable, MarginShortfall,
/// ErrorMessage}}` (the document's spelling; the corrected spelling is read too).
pub fn read_margin(result: &Value) -> Result<MarginAnswer, XtsError> {
    let details = result
        .get("brokerageDeatils")
        .or_else(|| result.get("brokerageDetails"))
        .ok_or_else(|| bad("the margin answer has no brokerageDeatils"))?;
    let required = details
        .get("MarginRequired")
        .and_then(decimal)
        .filter(|required| *required >= Decimal::ZERO)
        .ok_or_else(|| bad("the margin answer has no MarginRequired"))?;
    let is_valid = match details.get("IsValid") {
        Some(Value::Bool(valid)) => *valid,
        Some(Value::String(text)) if text.eq_ignore_ascii_case("true") => true,
        Some(Value::String(text)) if text.eq_ignore_ascii_case("false") => false,
        _ => return Err(bad("the margin answer has no IsValid")),
    };
    let shortfall = details.get("MarginShortfall").and_then(decimal).unwrap_or(Decimal::ZERO);
    let error_message = details
        .get("ErrorMessage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.chars().take(200).collect());
    Ok(MarginAnswer { required, is_valid, shortfall, error_message })
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    #[test]
    fn c6_the_request_puts_both_legs_in_one_portfolio_in_lots() {
        let lines = [
            MarginLine {
                segment: Segment::NseFo,
                instrument_id: 61_234,
                side: OrderSide::Buy,
                lots: 77,
                price: dec!(182.40),
            },
            MarginLine {
                segment: Segment::NseFo,
                instrument_id: 61_235,
                side: OrderSide::Sell,
                lots: 77,
                price: dec!(158.05),
            },
        ];
        let body = margin_request(None, "SMIT01", &lines);
        assert!(body.get("clientID").is_none(), "an investor key names no client");
        let portfolio = body["portfolio"].as_array().unwrap();
        assert_eq!(portfolio.len(), 2);
        assert_eq!(portfolio[0]["exchange"], 2);
        assert_eq!(portfolio[0]["exchangeInstrumentId"], 61_234);
        assert_eq!(portfolio[0]["orderSide"], "BUY");
        assert_eq!(portfolio[1]["orderSide"], "SELL");
        assert_eq!(portfolio[0]["quantity"], 77);
        assert_eq!(portfolio[0]["productType"], "NRML");
        assert_eq!(portfolio[0]["userID"], "SMIT01");
        let dealer = margin_request(Some("CLIENT04"), "DEALER1", &lines);
        assert_eq!(dealer["clientID"], "CLIENT04");
    }

    #[test]
    fn x4_every_field_of_the_request_has_the_type_of_the_documents_example() {
        let document = json!({
            "clientID": "SYMP",
            "portfolio": [{
                "exchange": 1, "exchangeInstrumentId": 2885, "productType": "NRML", "orderType": "LIMIT",
                "orderSide": "BUY", "quantity": 1, "price": 1200, "stopPrice": 1180, "userID": "SYMP",
                "orderSessionType": "NORMAL",
            }],
        });
        let line = MarginLine {
            segment: Segment::NseCash,
            instrument_id: 2885,
            side: OrderSide::Buy,
            lots: 1,
            price: dec!(182.40),
        };
        let body = margin_request(Some("SYMP"), "SYMP", &[line]);
        let types = |line: &Value| -> Vec<(String, bool)> {
            line.as_object().unwrap().iter().map(|(name, value)| (name.clone(), value.is_number())).collect()
        };
        assert_eq!(types(&body["portfolio"][0]), types(&document["portfolio"][0]));
        assert_eq!(body["portfolio"][0]["price"], json!(182.4));
    }

    #[test]
    fn c6_reads_the_documents_answer() {
        let result = json!({ "brokerageDeatils": { "IsValid": true, "MarginRequired": 150,
            "MarginAvailable": 9816624.5775, "MarginShortfall": 0, "ErrorMessage": "" } });
        let answer = read_margin(&result).unwrap();
        assert_eq!(answer.required, dec!(150));
        assert!(answer.is_valid && !answer.is_refused());
        assert_eq!(answer.error_message, None);
    }

    #[test]
    fn c6_a_shortfall_at_the_real_account_is_not_a_refusal_on_paper() {
        let short = json!({ "brokerageDeatils": { "IsValid": false, "MarginRequired": 7140600,
            "MarginAvailable": 1000, "MarginShortfall": 7139600, "ErrorMessage": "Insufficient margin" } });
        let answer = read_margin(&short).unwrap();
        assert_eq!(answer.required, dec!(7140600));
        assert!(!answer.is_refused(), "paper measures the requirement against the paper ledger");
        let refused = json!({ "brokerageDeatils": { "IsValid": false, "MarginRequired": 0,
            "MarginShortfall": 0, "ErrorMessage": "Invalid instrument" } });
        let answer = read_margin(&refused).unwrap();
        assert!(answer.is_refused());
        assert_eq!(answer.error_message.as_deref(), Some("Invalid instrument"));
    }

    #[test]
    fn c6_an_answer_without_the_figures_is_not_understood() {
        assert!(read_margin(&json!({})).is_err());
        assert!(read_margin(&json!({ "brokerageDeatils": { "IsValid": true } })).is_err());
        assert!(read_margin(&json!({ "brokerageDeatils": { "MarginRequired": -5, "IsValid": true } })).is_err());
    }
}
