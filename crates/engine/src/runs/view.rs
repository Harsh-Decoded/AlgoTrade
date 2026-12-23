//! One run as Running strategies shows it, with its event log (brief ALG-8 I1, I5), and what Check positions shows
//! (rule F4, PICK 27).

use domain::hedge::hedge_option;
use domain::orders::OptionType;
use domain::side::Direction;
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::cards::{AttentionView, PositionLine, RunCard};
use super::store::{EventLine, LiveOrderLine};
use super::words;
use crate::accounts::words::rupees;
use crate::brokers::paper::Line;
use crate::market_data::words::{indian, ist_hour_minute, ist_time_millis};

/// One run with its newest events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunDetail {
    pub card: RunCard,
    /// Newest first; repeated same-side messages are folded into one line (rule I5).
    pub events: Vec<EventView>,
}

/// One line of a run's event log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EventView {
    /// The newest event the line stands for.
    pub at: Timestamp,
    /// A folded line's oldest event; `None` for a single event.
    pub first_at: Option<Timestamp>,
    pub decision_id: Option<i64>,
    /// A folded line's oldest decision number.
    pub first_decision_id: Option<i64>,
    /// What decided it: `message`, `timer`, `owner`, `start_up` or `match`.
    pub trigger: Option<String>,
    pub event: String,
    pub reason: Option<String>,
    /// `ok`, `note`, `warn` or `error`.
    pub tone: &'static str,
    pub words: String,
    pub detail: Option<String>,
    /// `warn` when the detail itself asks for attention: an opening that went ahead without a margin figure (rule Y2).
    pub detail_tone: Option<&'static str>,
    /// How many events the line stands for.
    pub count: u32,
}

/// The run with its event log, folding runs of "same side, nothing to do" (rule I5, PICK 33), with its live orders
/// among the events (brief ALG-9 G1). Both come newest first; the log keeps the newest `limit` lines.
pub fn detail(card: RunCard, events: &[EventLine], orders: &[LiveOrderLine], limit: i64) -> RunDetail {
    let mut lines = fold(events);
    if !orders.is_empty() {
        // Oldest first, so that lines with the same time keep the order they happened in: an order before its cancel
        // or rejection, and the orders before the events they led to ("Held Long"). Then newest first again.
        let mut merged: Vec<EventView> = orders.iter().rev().flat_map(live_order_views).collect();
        merged.extend(lines.into_iter().rev());
        merged.sort_by_key(|line| line.at);
        merged.reverse();
        merged.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        lines = merged;
    }
    RunDetail { card, events: lines }
}

/// A live order's lines (brief ALG-9 C4 to C8, G1): what was sent, "Sell PE 24300 22 Dec: again at the new best price
/// (try 2 of 3)" with "1 lot, limit 166.20 (best bid 167.90) · broker order 2190767215" and, on the same line, what the
/// broker did with it ("filled at 166.20 at 09:59:14.002, trade 3309200"). A cancel or a rejection gets a line of its
/// own at its time, as the preview shows: "PE limit not filled by its check: cancelled", "PE sale rejected by the
/// broker".
fn live_order_views(order: &LiveOrderLine) -> Vec<EventView> {
    let state = order.state.as_deref().unwrap_or("sent");
    let side = if order.side == "buy" { "Buy" } else { "Sell" };
    let option = if order.option_type == "call" { "CE" } else { "PE" };
    let hedge = if order.purpose == "hedge" { " hedge" } else { "" };
    let contract = format!("{side}{hedge} {option} {} {}", order.strike.normalize(), order.expiry.strftime("%-d %b"));
    let tries = format!("try {} of {}", order.try_number, order.tries_at_most);
    let words = match (order.order_type.as_str(), order.try_number) {
        (_, 1) if order.tries_at_most == 1 => contract,
        (_, 1) => format!("{contract} ({tries})"),
        ("market", _) => format!("{contract}: market order ({tries})"),
        _ => format!("{contract}: again at the new best price ({tries})"),
    };
    let lots = super::words::lots_words(u64::try_from(order.lots).unwrap_or_default());
    let sent = match (order.limit_price, order.best_price) {
        (Some(limit), Some(best)) => {
            let touch = if order.side == "buy" { "best ask" } else { "best bid" };
            format!("{lots}, limit {:.2} ({touch} {:.2})", limit.round_dp(2), best.round_dp(2))
        }
        (Some(limit), None) => format!("{lots}, limit {:.2}", limit.round_dp(2)),
        _ => format!("{lots}, market"),
    };
    let mut parts = vec![sent];
    if let Some(id) = &order.broker_order_id {
        parts.push(format!("broker order {id}"));
    }
    let outcome = outcome_line(order, state, option);
    let tone = match (state, &outcome) {
        ("cancel_sent" | "cancelled", Some(_)) => "warn",
        (_, Some(_)) => "ok",
        ("filled" | "found", None) => "ok",
        ("not_sent" | "not_found", None) => "error",
        ("open" | "part_filled" | "outcome_unknown", None) => "warn",
        _ => "note",
    };
    if outcome.is_none() {
        parts.push(live_state_words(order, state));
    }
    let sent_line = EventView {
        at: order.written_at,
        first_at: None,
        decision_id: Some(order.decision_id),
        first_decision_id: None,
        trigger: order.trigger.clone(),
        event: "live.order".to_owned(),
        reason: Some(if outcome.is_some() { "sent" } else { state }.to_owned()),
        tone,
        words,
        detail: Some(parts.join(" · ")),
        detail_tone: None,
        count: 1,
    };
    let mut lines = vec![sent_line];
    if let Some((tone, words, detail)) = outcome {
        lines.push(EventView {
            at: order.state_at.unwrap_or(order.written_at).max(order.written_at),
            first_at: None,
            decision_id: Some(order.decision_id),
            first_decision_id: None,
            trigger: order.trigger.clone(),
            event: "live.order".to_owned(),
            reason: Some(state.to_owned()),
            tone,
            words,
            detail: Some(detail),
            detail_tone: None,
            count: 1,
        });
    }
    lines
}

/// A cancel or a rejection, as a line of its own: its tone, words and detail.
fn outcome_line(order: &LiveOrderLine, state: &str, option: &str) -> Option<(&'static str, String, String)> {
    let kind = if order.order_type == "limit" { "limit" } else { "market order" };
    let limit = order.limit_price.map(|limit| format!("limit {:.2} · ", limit.round_dp(2))).unwrap_or_default();
    let filled = order.fill_price.zip(order.filled_at).map(|(price, at)| {
        let trades = order.trades.as_deref().map(|trades| format!(", trade {trades}")).unwrap_or_default();
        format!(
            "{} of {} filled at {:.2} at {}{trades}",
            order.filled_lots.unwrap_or_default(),
            super::words::lots_words(u64::try_from(order.lots).unwrap_or_default()),
            price.round_dp(2),
            ist_time_millis(at)
        )
    });
    let reason = order.detail.as_deref().filter(|detail| !detail.is_empty());
    match state {
        "cancel_sent" => Some((
            "warn",
            format!("{option} {kind} not filled by its check: cancel sent"),
            format!("{limit}waiting for the broker to confirm the cancel"),
        )),
        // The exchange's own cancel names its reason; the app's cancel at the check does not.
        "cancelled" => Some(match reason {
            Some(reason) => (
                "warn",
                format!("{option} {kind}: the exchange cancelled the rest"),
                format!("{limit}“{reason}”{}", filled.map(|filled| format!(" · {filled}")).unwrap_or_default()),
            ),
            None => (
                "warn",
                format!("{option} {kind} not filled by its check: cancelled"),
                format!(
                    "{limit}the broker confirmed the cancel, {}",
                    filled.unwrap_or_else(|| "nothing filled".to_owned())
                ),
            ),
        }),
        "rejected" => {
            let what = if order.side == "buy" { "purchase" } else { "sale" };
            let id = order.broker_order_id.as_deref().map(|id| format!("broker order {id}: ")).unwrap_or_default();
            Some((
                "error",
                format!("{option} {what} rejected by the broker"),
                format!("{id}{}", reason.map_or_else(|| "no reason given".to_owned(), |reason| format!("“{reason}”"))),
            ))
        }
        _ => None,
    }
}

/// What the broker did with a live order, in words, for the order's own line.
fn live_state_words(order: &LiveOrderLine, state: &str) -> String {
    let filled = order.fill_price.zip(order.filled_at).map(|(price, at)| {
        let trades = order.trades.as_deref().map(|trades| format!(", trade {trades}")).unwrap_or_default();
        format!("filled at {:.2} at {}{trades}", price.round_dp(2), ist_time_millis(at))
    });
    let reason = |text: &str| match order.detail.as_deref().filter(|detail| !detail.is_empty()) {
        Some(detail) => format!("{text}: “{detail}”"),
        None => text.to_owned(),
    };
    match state {
        "filled" => filled.unwrap_or_else(|| "filled".to_owned()),
        "part_filled" => {
            let part = format!("{} of {} lots filled", order.filled_lots.unwrap_or_default(), order.lots);
            filled.map_or(part.clone(), |filled| format!("{part}, {filled}"))
        }
        "open" => "open at the broker".to_owned(),
        "sent" => "sent".to_owned(),
        "answered" => "placed at the broker".to_owned(),
        "not_sent" => reason("not sent"),
        "outcome_unknown" => "no answer: looked up at the broker by its tag".to_owned(),
        "found" => "found at the broker by its tag".to_owned(),
        "not_found" => "not at the broker: never placed".to_owned(),
        other => other.to_owned(),
    }
}

/// The event log's lines, newest first.
fn fold(events: &[EventLine]) -> Vec<EventView> {
    let mut lines: Vec<EventView> = Vec::with_capacity(events.len());
    for event in events {
        if let Some(last) = lines.last_mut()
            && folds_into(last, event)
        {
            last.count += 1;
            last.first_at = Some(event.at);
            last.first_decision_id = event.decision_id;
            last.words = folded_words(event, last);
            continue;
        }
        lines.push(view_of(event));
    }
    lines
}

fn is_same_side(event: &EventLine) -> bool {
    event.event == "run.no_action" && event.reason.as_deref() == Some("same_side")
}

fn folds_into(line: &EventView, event: &EventLine) -> bool {
    line.event == "run.no_action"
        && line.reason.as_deref() == Some("same_side")
        && is_same_side(event)
        && line.trigger == event.trigger
        && line.words.starts_with(side_title(&event.details))
}

fn side_title(details: &Value) -> &'static str {
    match details.get("side").and_then(Value::as_str) {
        Some("long") => "Long",
        Some("short") => "Short",
        Some("flat") => "Flat",
        _ => "Same side",
    }
}

/// Such as "Long, 129 messages from 09:16 to 11:24".
fn folded_words(oldest: &EventLine, line: &EventView) -> String {
    format!(
        "{}, {} messages from {} to {}",
        side_title(&oldest.details),
        indian(usize::try_from(line.count).unwrap_or(usize::MAX)),
        ist_hour_minute(oldest.at),
        ist_hour_minute(line.at)
    )
}

fn view_of(event: &EventLine) -> EventView {
    let same_side = is_same_side(event);
    let words = if same_side {
        format!("{}: nothing to do", side_title(&event.details))
    } else {
        words::event_words(&event.event, event.reason.as_deref())
    };
    let detail = if same_side {
        Some(format!("holds {}: nothing to do", held_words(&event.state_after)))
    } else {
        detail_of(&event.details)
    };
    EventView {
        at: event.at,
        first_at: None,
        decision_id: event.decision_id,
        first_decision_id: None,
        trigger: event.trigger.clone(),
        event: event.event.clone(),
        reason: event.reason.clone(),
        tone: tone_of(&event.event, event.reason.as_deref()),
        words,
        detail,
        detail_tone: event.details.get("margin_not_known").map(|_| "warn"),
        count: 1,
    }
}

fn held_words(state: &str) -> &'static str {
    match state {
        "long" => "Long",
        "short" => "Short",
        _ => "nothing",
    }
}

/// The line's colour: what filled or held in green, what went wrong in red, what was left undone in amber.
pub(crate) fn tone_of(event: &str, reason: Option<&str>) -> &'static str {
    match event {
        "run.held_long" | "run.held_short" | "run.flat" | "run.hedge_held" | "run.hedge_sold" | "run.step_filled"
        | "run.position_taken" | "run.restarted" | "run.started" | "run.resumed" | "run.matched" => "ok",
        "run.step_failed"
        | "run.needs_attention"
        | "run.not_placed"
        | "run.margin_refused"
        | "run.signals_late"
        | "run.closing_lone_leg"
        | "run.settled_at_expiry" => "error",
        "run.paused"
            if reason != Some("by_owner") && reason != Some("modifying") && reason != Some("positions_checked") =>
        {
            "error"
        }
        "run.stopped" if reason == Some("max_loss") => "error",
        "run.squaring_off" if matches!(reason, Some("signals_missing" | "max_loss" | "leg_failed")) => "error",
        "run.waiting"
        | "run.preparation_dropped"
        | "run.new_orders_stopped"
        | "run.hedge_sale_queued"
        | "run.lot_size_changed"
        | "run.paused"
        | "run.side_began_before_start" => "warn",
        _ => "note",
    }
}

/// The event's details in words: the fills, the margin check, or the detail the engine wrote.
pub(crate) fn detail_of(details: &Value) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(fills) = details.get("fills").and_then(Value::as_array) {
        parts.extend(fills.iter().filter_map(fill_words));
    }
    let money = |name: &str| details.get(name).and_then(decimal_of);
    if let (Some(required), Some(available)) = (money("margin_required"), money("margin_available")) {
        let freed = money("margin_freed").unwrap_or_default();
        let mut text = format!("margin {} needed, {} available", rupees(required), rupees(available + freed));
        if let Some(missing) = money("missing") {
            text.push_str(&format!(", {} missing", rupees(missing)));
        }
        parts.push(text);
    }
    if let Some(why) = details.get("margin_not_known").and_then(Value::as_str) {
        parts.push(format!("margin not known, {why}"));
    }
    if let Some(detail) = details.get("detail").and_then(Value::as_str).filter(|detail| !detail.is_empty()) {
        parts.push(detail.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Such as "Bought NIFTY 15 Dec 24250 CE: 77 lots in 3 orders at 131.10".
fn fill_words(fill: &Value) -> Option<String> {
    let contract = fill.get("contract")?.as_str()?;
    let side = if fill.get("side")?.as_str()? == "buy" { "Bought" } else { "Sold" };
    let units = usize::try_from(fill.get("units")?.as_u64()?).ok()?;
    let quantity = match fill.get("lots").and_then(Value::as_u64) {
        Some(lots) => super::words::lots_words(lots),
        None => format!("{} units", indian(units)),
    };
    let orders = fill.get("orders").and_then(Value::as_u64).unwrap_or(1);
    let in_orders = if orders > 1 { format!(" in {orders} orders") } else { String::new() };
    let price = fill.get("price").and_then(decimal_of)?;
    Some(format!("{side} {contract}: {quantity}{in_orders} at {:.2}", price.round_dp(2)))
}

/// Decimals are stored as JSON strings (rust_decimal), sometimes as numbers.
fn decimal_of(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(text) => text.parse().ok(),
        Value::Number(number) => number.to_string().parse().ok(),
        _ => None,
    }
}

/// What Check positions shows (rule F4, PICK 27).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PositionsCheck {
    pub run_id: Uuid,
    pub label: String,
    pub mode: &'static str,
    pub strategy_name: String,
    pub instrument: String,
    pub account_name: String,
    pub lots: u32,
    pub attention: Option<AttentionView>,
    /// What the run's record says, in words.
    pub record: String,
    /// What the paper ledger holds for the run.
    pub lines: Vec<PositionLine>,
    /// `nothing`, `whole_position` or `other`.
    pub ledger_holds: &'static str,
    /// What taking it gives the run, such as "Long, 77 lots in 22 Dec 24350, with its hedge"; `None` when it cannot be
    /// taken.
    pub take_words: Option<String>,
    /// Why it cannot be taken, when it cannot.
    pub cannot_take: Option<String>,
    pub can_take: bool,
    pub can_square_off: bool,
    /// The run is stopped: it stays stopped after either action.
    pub is_stopped: bool,
    /// A live run's contracts at the broker beside what it holds (brief ALG-9 E5); what can be taken or squared off is
    /// then the broker's.
    pub broker: Option<super::broker::BrokerCheck>,
}

/// What a run's open ledger lines are (rule F4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holding<'a> {
    Nothing,
    /// Both legs with the same strike, expiry and quantity in whole lots, and maybe a bought hedge of the same
    /// quantity on the side that protects them.
    Whole {
        direction: Direction,
        call: &'a Line,
        put: &'a Line,
        hedge: Option<&'a Line>,
    },
    Other,
}

impl Holding<'_> {
    pub const fn name(&self) -> &'static str {
        match self {
            Holding::Nothing => "nothing",
            Holding::Whole { .. } => "whole_position",
            Holding::Other => "other",
        }
    }
}

/// Works out whether the lines are nothing, a whole position or something else.
pub fn classify<'a>(lines: &[&'a Line]) -> Holding<'a> {
    let open: Vec<&Line> = lines.iter().copied().filter(|line| line.units != 0).collect();
    if open.is_empty() {
        return Holding::Nothing;
    }
    if open.len() > 3 {
        return Holding::Other;
    }
    for call in open.iter().copied().filter(|line| line.option == OptionType::Call) {
        let is_whole_lots =
            call.lot_size.is_some_and(|size| size > 0 && call.units.unsigned_abs() % u64::from(size) == 0);
        if !is_whole_lots {
            continue;
        }
        let pair = open.iter().copied().find(|put| {
            put.option == OptionType::Put
                && put.expiry == call.expiry
                && put.strike == call.strike
                && put.units == -call.units
        });
        let Some(put) = pair else { continue };
        let direction = if call.units > 0 { Direction::Long } else { Direction::Short };
        let rest: Vec<&Line> = open
            .iter()
            .copied()
            .filter(|line| line.instrument_id != call.instrument_id && line.instrument_id != put.instrument_id)
            .collect();
        match rest.as_slice() {
            [] => return Holding::Whole { direction, call, put, hedge: None },
            [hedge] if hedge.units == call.units.abs() && hedge.option == hedge_option(direction) => {
                return Holding::Whole { direction, call, put, hedge: Some(hedge) };
            }
            _ => {}
        }
    }
    Holding::Other
}

#[cfg(test)]
mod tests {
    use domain::orders::OptionType;
    use jiff::civil::date;
    use rust_decimal_macros::dec;
    use serde_json::json;

    use super::*;

    fn line(instrument_id: u64, option: OptionType, strike: Decimal, units: i64) -> Line {
        Line {
            run_id: Uuid::nil(),
            account_id: Uuid::nil(),
            segment: None,
            instrument_id,
            symbol: format!("NIFTY{instrument_id}"),
            expiry: date(2026, 12, 22),
            strike,
            option,
            lot_size: Some(65),
            units,
            average_price: dec!(100),
            booked: Decimal::ZERO,
        }
    }

    #[test]
    fn f4_a_bought_call_and_a_sold_put_on_one_strike_are_a_whole_long() {
        let call = line(1, OptionType::Call, dec!(24350), 5005);
        let put = line(2, OptionType::Put, dec!(24350), -5005);
        let lines = [&call, &put];
        assert!(matches!(classify(&lines), Holding::Whole { direction: Direction::Long, hedge: None, .. }));
    }

    #[test]
    fn f4_a_short_with_its_bought_call_hedge_is_whole() {
        let call = line(1, OptionType::Call, dec!(24350), -5005);
        let put = line(2, OptionType::Put, dec!(24350), 5005);
        let hedge = line(3, OptionType::Call, dec!(25100), 5005);
        let lines = [&call, &put, &hedge];
        assert!(matches!(classify(&lines), Holding::Whole { direction: Direction::Short, hedge: Some(_), .. }));
    }

    #[test]
    fn f4_a_lone_leg_legs_on_two_strikes_or_a_hedge_on_the_wrong_side_are_not_whole() {
        let call = line(1, OptionType::Call, dec!(24350), 5005);
        assert_eq!(classify(&[&call]), Holding::Other);
        let put = line(2, OptionType::Put, dec!(24300), -5005);
        assert_eq!(classify(&[&call, &put]), Holding::Other);
        let put = line(2, OptionType::Put, dec!(24350), -5005);
        let wrong_hedge = line(3, OptionType::Call, dec!(25100), 5005);
        assert_eq!(classify(&[&call, &put, &wrong_hedge]), Holding::Other);
        let short_hedge = line(3, OptionType::Put, dec!(23600), 4940);
        assert_eq!(classify(&[&call, &put, &short_hedge]), Holding::Other);
        assert_eq!(classify(&[]), Holding::Nothing);
    }

    fn event(minute: i8, decision_id: i64, event: &str, reason: Option<&str>, details: Value) -> EventLine {
        EventLine {
            at: domain::market_time::ist_timestamp(date(2026, 12, 15), jiff::civil::time(11, minute, 1, 0)),
            decision_id: Some(decision_id),
            trigger: Some("message".to_owned()),
            event: event.to_owned(),
            reason: reason.map(str::to_owned),
            state_after: "long".to_owned(),
            details,
        }
    }

    #[test]
    fn i5_repeated_same_side_messages_fold_into_one_line() {
        let long = || json!({ "side": "long" });
        let events = [
            event(24, 5252, "run.no_action", Some("same_side"), long()),
            event(23, 5251, "run.no_action", Some("same_side"), long()),
            event(22, 5250, "run.no_action", Some("same_side"), long()),
            event(
                16,
                5098,
                "run.hedge_sold",
                None,
                json!({ "fills": [{ "contract": "NIFTY 22 Dec 23500 PE", "side": "sell", "units": 5005, "lots": 77, "orders": 3, "price": "17.55" }] }),
            ),
            event(15, 5091, "run.no_action", Some("same_side"), long()),
        ];
        let lines = fold(&events);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].count, 3);
        assert_eq!(lines[0].words, "Long, 3 messages from 11:22 to 11:24");
        assert_eq!((lines[0].first_decision_id, lines[0].decision_id), (Some(5250), Some(5252)));
        assert_eq!(lines[1].detail.as_deref(), Some("Sold NIFTY 22 Dec 23500 PE: 77 lots in 3 orders at 17.55"));
        assert_eq!(lines[1].tone, "ok");
        assert_eq!(lines[2].words, "Long: nothing to do");
    }
}
