//! Preparing an opening before any order of it goes out (brief ALG-8 C2 to C6, D3, D4; Q-17): the expiry, the strike
//! from live prices once every strike of the instrument streams (checked again on every price update for up to 10
//! seconds), the contracts and child orders, and the broker's margin calculator; for a live run also the broker's net
//! margin available, both within 3 seconds (brief ALG-9 C3, PICK 99). The runs service then measures the margin
//! against the paper ledger or the broker's figure and starts the operation, or does not.

use std::sync::Arc;

use domain::expiry::{ExpiryChoice, expiry_for_new_trade};
use domain::hedge::{hedge_level, hedge_option, hedge_strike};
use domain::instruments::{InstrumentKey, OptionContract, strike_window};
use domain::orders::{ChildOrder, Leg, OrderSide, legs_to_open, plan_orders, split_lots};
use domain::prices::spot_freshness;
use domain::run::NotPlacedReason;
use domain::side::Direction;
use domain::strike::{
    LastTrade, PLAN_STRIKE_WINDOW_PERCENT, StrikeChoice, StrikeQuote, StrikeSettings, atm_strike, choose_strike,
};
use jiff::SignedDuration;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

use super::record::{Contract, Prepared};
use crate::accounts::Accounts;
use crate::brokers::xts::margin::MarginLine;
use crate::brokers::xts::rest::XtsError;
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::clock::Clock;
use crate::instruments::calendar::Calendar;
use crate::market_data::MarketData;
use crate::market_data::prices::PriceBook;

/// Q-17 (brief ALG-8 C4): how long an opening keeps checking for a strike on every price update.
pub const PRICE_WAIT: SignedDuration = SignedDuration::from_secs(10);
/// Brief ALG-9 C3 (PICK 99): a live opening's margin calculator and balance answer together within this long.
const LIVE_MARGIN_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// What the preparation needs from the rest of the engine.
#[derive(Debug, Clone)]
pub struct Markets {
    pub market_data: MarketData,
    pub accounts: Accounts,
    pub calendar: Arc<Calendar>,
    pub clock: Arc<dyn Clock>,
}

/// What is to be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningKind {
    Legs(Direction),
    Hedge(Direction),
}

/// One opening to prepare.
#[derive(Debug, Clone)]
pub struct OpeningRequest {
    pub kind: OpeningKind,
    pub instrument: InstrumentKey,
    pub account_id: Uuid,
    pub lots: u32,
    pub hedge_distance: Decimal,
    /// A live run's opening also reads the broker's net margin available (brief ALG-9 C3).
    pub live: bool,
}

/// What the order intent records (addendum D.1, D.4), whatever the outcome.
#[derive(Debug, Clone, Default)]
pub struct IntentDraft {
    pub intent_id: Uuid,
    pub expiry: Option<ExpiryChoice>,
    pub spot: Option<Decimal>,
    pub strike: Option<Decimal>,
    pub strike_table: Option<Value>,
    pub margin_required: Option<Decimal>,
    pub margin_detail: Option<String>,
    pub planned_orders: Vec<Value>,
}

/// How the preparation ended.
#[derive(Debug, Clone)]
pub enum Opening {
    /// Contracts chosen and priced by the broker's calculator; the margin is checked against the ledger (paper) or the
    /// broker's net margin available read with it (live, brief ALG-9 C3) next.
    Priced { prepared: Box<Prepared>, required: Decimal, broker_available: Option<Decimal>, intent: IntentDraft },
    /// Nothing can be sent (Q-17, addendum C.13): the run keeps what it holds.
    NotPlaced { reason: NotPlacedReason, detail: String, intent: IntentDraft },
    /// The calculator did not answer in 3 seconds, refused, or answered something not understood (rule C6).
    MarginNotChecked { detail: String, intent: IntentDraft },
}

/// Prepares one opening. Waits at most [`PRICE_WAIT`] for prices plus the calculator's 3 seconds.
pub async fn prepare(markets: &Markets, request: &OpeningRequest) -> Opening {
    let mut intent = IntentDraft { intent_id: Uuid::new_v4(), ..IntentDraft::default() };
    let prices = markets.market_data.prices();
    let deadline = markets.clock.now() + PRICE_WAIT;
    let mut changes = prices.changes();
    let mut published = markets.market_data.watch();
    let chosen = loop {
        match choose(markets, request, &mut intent) {
            Ok(Some(chosen)) => break chosen,
            Ok(None) => {}
            Err(detail) => return Opening::NotPlaced { reason: NotPlacedReason::ContractsMissing, detail, intent },
        }
        // The last strikes of a window can start to stream without a price of their own moving: look again then too.
        let changed = tokio::select! {
            changed = changes.changed() => changed,
            changed = published.changed() => changed,
            () = markets.clock.sleep_until(deadline) => {
                let detail = match strikes_missing(markets, request) {
                    true => format!("{}’s strikes did not all stream within 10 seconds", request.instrument.name),
                    false => "no strike qualified within 10 seconds".to_owned(),
                };
                return Opening::NotPlaced { reason: NotPlacedReason::PricesMissing, detail, intent };
            }
        };
        if changed.is_err() {
            let detail = "the price stream stopped".to_owned();
            return Opening::NotPlaced { reason: NotPlacedReason::PricesMissing, detail, intent };
        }
    };
    let (prepared, lines) = match plan(request, chosen, prices, &mut intent) {
        Ok(planned) => planned,
        Err(detail) => return Opening::NotPlaced { reason: NotPlacedReason::ContractsMissing, detail, intent },
    };
    let margin = if request.live {
        ask_live_margin(markets, request.account_id, &lines).await
    } else {
        ask_margin(markets, request.account_id, &lines).await.map(|required| (required, None))
    };
    match margin {
        Ok((required, broker_available)) => {
            intent.margin_required = Some(required);
            let prepared = with_margin(prepared, required, intent.intent_id);
            Opening::Priced { prepared: Box::new(prepared), required, broker_available, intent }
        }
        Err(detail) => {
            intent.margin_detail = Some(detail.clone());
            Opening::MarginNotChecked { detail, intent }
        }
    }
}

/// Rule P5 (brief ALG-15): a strike is chosen only among all of the window's strikes. The hedge's strike comes from the
/// day's list, whatever streams.
fn strikes_missing(markets: &Markets, request: &OpeningRequest) -> bool {
    matches!(request.kind, OpeningKind::Legs(_))
        && markets.market_data.watch().borrow().window_is_incomplete(&request.instrument)
}

/// Brief ALG-9 C3 (PICK 99): the calculator's margin and the broker's net margin available, asked together; both must
/// answer within 3 seconds.
async fn ask_live_margin(
    markets: &Markets,
    account_id: Uuid,
    lines: &[MarginLine],
) -> Result<(Decimal, Option<Decimal>), String> {
    let sessions = markets.accounts.watch().borrow().sessions.clone();
    let access = sessions.get(&account_id).ok_or("the account has no broker session today")?;
    let both = async { tokio::join!(ask_margin(markets, account_id, lines), access.client.balance(&access.api)) };
    let Ok((required, balance)) = tokio::time::timeout(LIVE_MARGIN_WITHIN, both).await else {
        tracing::warn!(
            event = "margin.not_checked",
            mode = "live",
            "The broker's margin figures did not come within 3 seconds"
        );
        return Err("the broker’s margin figures did not come within 3 seconds".to_owned());
    };
    let required = required?;
    match balance {
        Ok(balance) => {
            tracing::info!(event = "margin.balance_read", mode = "live", available = %balance.net_margin_available, "The broker's net margin available");
            Ok((required, Some(balance.net_margin_available)))
        }
        Err(error) => {
            tracing::warn!(event = "margin.not_checked", mode = "live", error = %error, "The broker's balance could not be read");
            Err(format!("the broker’s net margin available could not be read: {error}"))
        }
    }
}

/// What the broker's calculator says an opening needs at this moment (the New strategy run panel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarginNow {
    Needs {
        required: Decimal,
        strike: Decimal,
        expiry: ExpiryChoice,
        /// A live run's: the broker's net margin available, read with the calculator (brief ALG-9 C3).
        broker_available: Option<Decimal>,
    },
    /// No strike qualifies on the prices of this moment (rule C3).
    NoStrike,
    /// The list cannot give what the opening needs, or the calculator did not answer: why.
    Unknown(String),
}

/// One look at the list and the prices, without waiting for the next price update, then the broker's calculator (3
/// seconds at most). Nothing is recorded: no run is changed by it.
pub async fn margin_now(markets: &Markets, request: &OpeningRequest) -> MarginNow {
    let mut intent = IntentDraft::default();
    let chosen = match choose(markets, request, &mut intent) {
        Ok(Some(chosen)) => chosen,
        Ok(None) if strikes_missing(markets, request) => {
            return MarginNow::Unknown(format!("{}’s strikes do not all stream yet", request.instrument.name));
        }
        Ok(None) => return MarginNow::NoStrike,
        Err(detail) => return MarginNow::Unknown(detail),
    };
    let lines = match plan(request, chosen, markets.market_data.prices(), &mut intent) {
        Ok((_, lines)) => lines,
        Err(detail) => return MarginNow::Unknown(detail),
    };
    let (Some(strike), Some(expiry)) = (intent.strike, intent.expiry) else {
        return MarginNow::Unknown("no strike was chosen".to_owned());
    };
    let asked = if request.live {
        ask_live_margin(markets, request.account_id, &lines).await
    } else {
        ask_margin(markets, request.account_id, &lines).await.map(|required| (required, None))
    };
    match asked {
        Ok((required, broker_available)) => MarginNow::Needs { required, strike, expiry, broker_available },
        Err(detail) => MarginNow::Unknown(detail),
    }
}

/// The contracts an opening chose, before the orders are planned.
enum Chosen {
    Legs { call: OptionContract, put: OptionContract, segment: Segment },
    Hedge { contract: OptionContract, segment: Segment },
}

/// One look at the list and the prices: the contracts, `None` to wait for the next price update (or for the strikes
/// that do not stream yet), or `Err` when the list cannot give what the opening needs.
fn choose(markets: &Markets, request: &OpeningRequest, intent: &mut IntentDraft) -> Result<Option<Chosen>, String> {
    let published = markets.market_data.published();
    let now = markets.clock.now();
    let moment = markets.calendar.trading.moment(now);
    let list = published.list.ok_or("today’s instrument list is not in use")?;
    let instrument =
        list.list.get(&request.instrument).ok_or_else(|| format!("{} is not in today’s list", request.instrument))?;
    let expiries: Vec<Date> = instrument.expiries.keys().copied().collect();
    let expiry = expiry_for_new_trade(moment.date, &expiries, &markets.calendar.trading)
        .ok_or("today’s list has no usable expiry")?;
    intent.expiry = Some(expiry);
    let series = instrument.expiries.get(&expiry.expiry).ok_or("today’s list has no usable expiry")?;
    let spot_source = instrument.spot.as_ref().ok_or("the instrument has no spot price in today’s list")?;
    let segment = Segment::fo(request.instrument.exchange);
    let prices = markets.market_data.prices();
    let spot = prices
        .get(&InstrumentRef { segment: Segment::cash(spot_source.exchange), instrument_id: spot_source.instrument_id });
    let Some(spot) = spot.filter(|spot| spot_freshness(&moment, spot.updated_at).is_usable()) else {
        return Ok(None);
    };
    intent.spot = Some(spot.last_price);
    let strikes = series.listed_strikes();
    match request.kind {
        OpeningKind::Legs(_) if strikes_missing(markets, request) => Ok(None),
        OpeningKind::Legs(_) => {
            let Some(atm) = atm_strike(spot.last_price, strikes.iter().copied()) else {
                return Err("the expiry lists no strike".to_owned());
            };
            let window = strike_window(atm, PLAN_STRIKE_WINDOW_PERCENT);
            let trade = |contract: Option<&OptionContract>| -> Option<LastTrade> {
                let touchline = prices.get(&InstrumentRef { segment, instrument_id: contract?.instrument_id })?;
                Some(LastTrade { price: touchline.last_price, at: touchline.last_traded_at? })
            };
            let quotes: Vec<StrikeQuote> = strikes
                .iter()
                .filter(|strike| window.contains(*strike))
                .map(|strike| {
                    let pair = series.strikes.get(strike);
                    StrikeQuote {
                        strike: *strike,
                        call: trade(pair.and_then(|pair| pair.call.as_ref())),
                        put: trade(pair.and_then(|pair| pair.put.as_ref())),
                    }
                })
                .collect();
            let choice = choose_strike(spot.last_price, &quotes, now, &StrikeSettings::default());
            intent.strike_table = Some(strike_table(&choice));
            let Some(strike) = choice.chosen else {
                return Ok(None);
            };
            intent.strike = Some(strike);
            let pair = series.strikes.get(&strike).ok_or("the chosen strike is not listed")?;
            match (&pair.call, &pair.put) {
                (Some(call), Some(put)) => Ok(Some(Chosen::Legs { call: call.clone(), put: put.clone(), segment })),
                _ => Err(format!("the {strike} strike lacks a call or a put")),
            }
        }
        OpeningKind::Hedge(protects) => {
            let level = hedge_level(spot.last_price, protects, request.hedge_distance);
            let option = hedge_option(protects);
            let listed = strikes.iter().copied().filter(|strike| {
                series.strikes.get(strike).is_some_and(|pair| match option {
                    domain::orders::OptionType::Call => pair.call.is_some(),
                    domain::orders::OptionType::Put => pair.put.is_some(),
                })
            });
            let strike =
                hedge_strike(level, spot.last_price, listed).ok_or("the expiry lists no strike for the hedge")?;
            intent.strike = Some(strike);
            intent.strike_table = Some(json!({ "spot": spot.last_price, "level": level, "strike": strike }));
            let pair = series.strikes.get(&strike).ok_or("the hedge strike is not listed")?;
            let contract = match option {
                domain::orders::OptionType::Call => pair.call.clone(),
                domain::orders::OptionType::Put => pair.put.clone(),
            };
            Ok(Some(Chosen::Hedge { contract: contract.ok_or("the hedge contract is not listed")?, segment }))
        }
    }
}

/// The candidate table as stored with the order intent (addendum D.4).
fn strike_table(choice: &StrikeChoice) -> Value {
    let trade = |trade: Option<LastTrade>| trade.map(|trade| json!({ "price": trade.price, "at": trade.at }));
    json!({
        "spot": choice.spot,
        "atm": choice.atm,
        "chosen": choice.chosen,
        "rows": choice.rows.iter().map(|row| json!({
            "strike": row.strike,
            "call": trade(row.call),
            "put": trade(row.put),
            "difference": row.difference,
            "verdict": row.verdict.as_str(),
        })).collect::<Vec<_>>(),
    })
}

/// The orders of the chosen contracts and the calculator's lines.
fn plan(
    request: &OpeningRequest,
    chosen: Chosen,
    prices: &PriceBook,
    intent: &mut IntentDraft,
) -> Result<(Prepared, Vec<MarginLine>), String> {
    let price = |segment: Segment, contract: &OptionContract, side: OrderSide| -> Decimal {
        let touchline = prices.get(&InstrumentRef { segment, instrument_id: contract.instrument_id });
        touchline.map_or(Decimal::ZERO, |t| match side {
            OrderSide::Buy => t.ask.unwrap_or(t.last_price),
            OrderSide::Sell => t.bid.unwrap_or(t.last_price),
        })
    };
    match chosen {
        Chosen::Legs { call, put, segment } => {
            let OpeningKind::Legs(direction) = request.kind else {
                return Err("the opening is not a position".to_owned());
            };
            if call.size != put.size {
                return Err("the call and the put have different lot sizes".to_owned());
            }
            let children = plan_orders(legs_to_open(direction), request.lots, call.size).map_err(|e| e.to_string())?;
            let units = call.size.units(request.lots).map_err(|e| e.to_string())?;
            intent.planned_orders = children.iter().map(child_json).collect();
            let lines = legs_to_open(direction)
                .into_iter()
                .map(|leg| {
                    let contract = if leg.option == domain::orders::OptionType::Call { &call } else { &put };
                    MarginLine {
                        segment,
                        instrument_id: contract.instrument_id,
                        side: leg.side,
                        lots: request.lots,
                        price: price(segment, contract, leg.side),
                    }
                })
                .collect();
            let prepared = Prepared::Legs {
                call: Contract::of(&call, segment),
                put: Contract::of(&put, segment),
                lots: request.lots,
                units,
                margin: Decimal::ZERO,
                intent_id: intent.intent_id,
            };
            Ok((prepared, lines))
        }
        Chosen::Hedge { contract, segment } => {
            let largest = contract.size.largest_child_lots().map_err(|e| e.to_string())?;
            let units = contract.size.units(request.lots).map_err(|e| e.to_string())?;
            let leg = Leg { option: contract.option, side: OrderSide::Buy };
            intent.planned_orders =
                hedge_children(leg, request.lots, largest, contract.size.lot_size).iter().map(child_json).collect();
            let lines = vec![MarginLine {
                segment,
                instrument_id: contract.instrument_id,
                side: OrderSide::Buy,
                lots: request.lots,
                price: price(segment, &contract, OrderSide::Buy),
            }];
            let prepared = Prepared::Hedge {
                contract: Contract::of(&contract, segment),
                lots: request.lots,
                units,
                margin: Decimal::ZERO,
                intent_id: intent.intent_id,
            };
            Ok((prepared, lines))
        }
    }
}

/// The child orders of one leg: full-size children first (rule C1).
pub fn hedge_children(leg: Leg, lots: u32, largest: u32, lot_size: u32) -> Vec<ChildOrder> {
    (1..)
        .zip(split_lots(lots, largest))
        .map(|(number, child_lots)| ChildOrder {
            leg,
            number,
            lots: child_lots,
            units: child_lots.saturating_mul(lot_size),
        })
        .collect()
}

fn child_json(child: &ChildOrder) -> Value {
    json!({
        "option": child.leg.option.as_str(),
        "side": child.leg.side.as_str(),
        "child": child.number,
        "lots": child.lots,
        "units": child.units,
    })
}

fn with_margin(prepared: Prepared, required: Decimal, intent_id: Uuid) -> Prepared {
    match prepared {
        Prepared::Legs { call, put, lots, units, .. } => {
            Prepared::Legs { call, put, lots, units, margin: required, intent_id }
        }
        Prepared::Hedge { contract, lots, units, .. } => {
            Prepared::Hedge { contract, lots, units, margin: required, intent_id }
        }
    }
}

/// The broker's margin calculator on the account's session (rule C6, PICK 11). `Err` says why the margin could not be
/// checked.
async fn ask_margin(markets: &Markets, account_id: Uuid, lines: &[MarginLine]) -> Result<Decimal, String> {
    let sessions = markets.accounts.watch().borrow().sessions.clone();
    let access = sessions.get(&account_id).ok_or("the account has no broker session today")?;
    let started = std::time::Instant::now();
    let answer = access.client.margin_required(&access.api, &access.user_id, lines).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match answer {
        Ok(answer) if answer.is_refused() => {
            let words = answer.error_message.unwrap_or_else(|| "it gave no reason".to_owned());
            tracing::warn!(event = "margin.not_checked", duration_ms, reason = "refused", error = %words, "The broker refused the margin check");
            Err(format!("the broker refused the margin check: {words}"))
        }
        Ok(answer) => {
            tracing::info!(event = "margin.checked", duration_ms, required = %answer.required, "The broker's margin calculator answered");
            Ok(answer.required)
        }
        Err(error) => {
            let status = if let XtsError::Refused { status, .. } = &error { Some(*status) } else { None };
            tracing::warn!(event = "margin.not_checked", duration_ms, reason = error.code(), status, error = %error, "The broker's margin calculator gave no margin");
            Err(no_margin_words(&error))
        }
    }
}

/// Rule X5: why the calculator gave no margin, as the run's banner, the alert and the records say it.
fn no_margin_words(error: &XtsError) -> String {
    match error {
        XtsError::Refused { .. } | XtsError::SessionEnded { .. } => {
            format!("the broker refused the margin check: {error}")
        }
        XtsError::TooManyRequests => "the broker refused the margin check: too many requests".to_owned(),
        XtsError::Timeout { secs } => format!("the broker’s margin calculator did not answer within {secs} seconds"),
        XtsError::Unreachable(cause) => format!("the broker’s margin calculator could not be reached: {cause}"),
        XtsError::BadAnswer(problem) => {
            format!("the broker’s margin calculator gave an answer this app cannot read: {problem}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x5_the_words_say_what_happened_to_the_margin_check() {
        let words = |error: XtsError| no_margin_words(&error);
        let refused = XtsError::Refused {
            status: 400,
            code: "e-calculatemargin-0003".to_owned(),
            description: "Request Failed".to_owned(),
        };
        assert_eq!(words(refused), "the broker refused the margin check: Request Failed (e-calculatemargin-0003)");
        assert_eq!(words(XtsError::TooManyRequests), "the broker refused the margin check: too many requests");
        let ended =
            XtsError::SessionEnded { code: "e-session-0007".to_owned(), description: "Invalid Token".to_owned() };
        assert_eq!(
            words(ended),
            "the broker refused the margin check: the session is no longer valid: Invalid Token (e-session-0007)"
        );
        assert_eq!(
            words(XtsError::Timeout { secs: 3 }),
            "the broker’s margin calculator did not answer within 3 seconds"
        );
        assert_eq!(
            words(XtsError::Unreachable("Connection refused".to_owned())),
            "the broker’s margin calculator could not be reached: Connection refused"
        );
        assert_eq!(
            words(XtsError::BadAnswer("the margin answer has no IsValid".to_owned())),
            "the broker’s margin calculator gave an answer this app cannot read: the margin answer has no IsValid"
        );
    }
}
