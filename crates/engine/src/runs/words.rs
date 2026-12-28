//! What the screens and the alerts say about a run, in words (brief ALG-8 I2, I3; addendum F.7: a position is never
//! shown as held while its orders are pending).

use domain::decision::Wait;
use domain::live::{LiveOrderType, LiveOrders};
use domain::run::{
    Attention, NotPlacedReason, Operation, PauseReason, RunState, RunStatus, SquareOffReason, StopReason,
};
use domain::side::Direction;

use super::record::Contract;

/// Brief ALG-9 B1 to B3 (PICK 95): why a run cannot start live, or be switched to Live, as the form and the New
/// strategy run panel say it.
pub const LIVE_SWITCH_OFF: &str = "Turn on live trading in the header first.";
pub const LIVE_NEEDS_MARKET_DATA: &str = "Live needs Market Data connected with today’s instrument list first.";
pub const LIVE_STARTS_WITH_ONE_LOT: &str = "Live starts with 1 lot (plan p.27); raise it with Modify once it runs.";

pub fn live_needs_login(account_name: &str) -> String {
    format!("Log {account_name} in today before a run on it goes live.")
}

pub fn live_needs_algo(account_name: &str) -> String {
    format!("Set the algo ID for {account_name}’s orders, or mark it not needed, on Client accounts first.")
}

/// A live run's orders on its card and in its confirmations (brief ALG-9 B9, G1): "Limit 1% · not filled in 10 s:
/// 1 try at the new best price, then 1 with 2% room" (the last try's room, brief ALG-23 L4).
pub fn live_orders_short(orders: &LiveOrders) -> String {
    let wait = format!("not filled in {} s", orders.retry_after_secs);
    let last = orders.last_try_room_percent().normalize();
    match orders.order_type {
        LiveOrderType::Market => format!("Market (limit with {last}% room) · {wait}: once more"),
        LiveOrderType::Limit => {
            let room = format!("Limit {}%", orders.limit_room_percent.normalize());
            match orders.retries_at_best {
                0 => format!("{room} · {wait}: once more with {last}% room"),
                1 => format!("{room} · {wait}: 1 try at the new best price, then 1 with {last}% room"),
                tries => format!("{room} · {wait}: {tries} tries at the new best price, then 1 with {last}% room"),
            }
        }
    }
}

/// The New strategy run panel's words for a live run's orders (B9, C4, C6): "Each leg a limit at the best ask (buy)
/// or best bid (sell) with up to 1% room. Not filled in 10 s: cancelled and sent again at the new best price, 1 time,
/// then once more with 2% room".
pub fn live_orders_words(orders: &LiveOrders) -> String {
    let wait = format!("Not filled in {} s", orders.retry_after_secs);
    let last = orders.last_try_room_percent().normalize();
    match orders.order_type {
        LiveOrderType::Market => format!(
            "Each leg a limit at the best ask (buy) or best bid (sell) with {last}% room. {wait}: what is missing goes \
             once more the same way, at the new best price"
        ),
        LiveOrderType::Limit => {
            let room = orders.limit_room_percent.normalize();
            let limit = if room.is_zero() {
                "Each leg a limit at the best ask (buy) or best bid (sell)".to_owned()
            } else {
                format!("Each leg a limit at the best ask (buy) or best bid (sell) with up to {room}% room")
            };
            let then = match orders.retries_at_best {
                0 => format!("cancelled and sent once more at the new best price with {last}% room"),
                1 => {
                    format!("cancelled and sent again at the new best price, 1 time, then once more with {last}% room")
                }
                tries => format!(
                    "cancelled and sent again at the new best price, {tries} times, then once more with {last}% room"
                ),
            };
            format!("{limit}. {wait}: {then}")
        }
    }
}

/// A number of lots with Indian grouping: "1 lot", "77 lots", "1,000 lots".
pub fn lots_words(lots: u64) -> String {
    let count = crate::market_data::words::indian(usize::try_from(lots).unwrap_or(usize::MAX));
    if lots == 1 { format!("{count} lot") } else { format!("{count} lots") }
}

/// "Long" or "Short".
pub const fn direction_words(direction: Direction) -> &'static str {
    match direction {
        Direction::Long => "Long",
        Direction::Short => "Short",
    }
}

/// The run's state in words (rule I2).
pub fn state_words(state: RunState, operation: Option<Operation>) -> String {
    match state {
        RunState::Flat => "Flat".to_owned(),
        RunState::Long => "Long".to_owned(),
        RunState::Short => "Short".to_owned(),
        RunState::EnteringLong => "Entering Long (waiting for fills)".to_owned(),
        RunState::EnteringShort => "Entering Short (waiting for fills)".to_owned(),
        RunState::SquaringOff => "Squaring off (waiting for fills)".to_owned(),
        RunState::Reversing => match operation {
            Some(Operation::Reverse(direction)) => {
                format!("Reversing to {} (waiting for fills)", direction_words(direction))
            }
            _ => "Reversing (waiting for fills)".to_owned(),
        },
        RunState::Rolling => "Rolling to the next expiry (waiting for fills)".to_owned(),
        RunState::NeedsAttention => "Needs attention".to_owned(),
    }
}

/// The run's status in words, as the header and the list show it.
pub fn status_words(status: RunStatus) -> String {
    match status {
        RunStatus::Following => "Following".to_owned(),
        RunStatus::Paused(reason) => format!("Paused: {}", pause_words(reason)),
        RunStatus::Stopped(StopReason::ByOwner) => "Stopped by you".to_owned(),
        RunStatus::Stopped(StopReason::MaxLoss) => "Stopped: max loss reached".to_owned(),
    }
}

pub const fn pause_words(reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::ByOwner => "by you",
        PauseReason::OrderFailed => "an order failed",
        PauseReason::MarginShort => "margin short",
        PauseReason::MarginNotChecked => "margin could not be checked",
        PauseReason::SignalsMissing => "signals missing",
        PauseReason::PositionsChecked => "positions checked, waiting for Resume",
        PauseReason::Modifying => "modifying (squaring off first)",
    }
}

/// Why a run needs attention, in words (rule F4).
pub const fn attention_words(attention: Attention) -> &'static str {
    match attention {
        Attention::SquareOffNotConfirmed => "A square-off did not fill in full.",
        Attention::LoneLegNotClosed => "The bought leg of a failed entry could not be squared off.",
        Attention::HedgeNotConfirmed => "A hedge order did not fill in full.",
        Attention::OrdersUnclear => "It is not clear what the orders of an entry filled.",
        Attention::UnexpectedReport => "An order report did not fit what the run was doing.",
        Attention::OrdersOutAtRestart => "Orders were out when the app stopped.",
        Attention::RecordNotMatched => "The run’s record and the paper ledger differ.",
        Attention::SettledAtExpiry => "A line was still open at its expiry and was settled at its intrinsic value.",
        Attention::LeftToSettlement => "A live leg was still open at 15:30 on its expiry day: the exchange settles it.",
        Attention::BrokerDiffers => "The broker’s positions differ from what the live runs hold.",
        Attention::SessionEnded => "The broker session ended while the run’s orders were out.",
    }
}

/// What a run waits for (rule I2, A11).
pub fn wait_words(wait: Wait, account_name: &str) -> String {
    match wait {
        Wait::MarketData => "Waiting for Market Data".to_owned(),
        Wait::InstrumentList => "Waiting for today’s instrument list".to_owned(),
        Wait::BrokerLogin => format!("Waiting for the broker login ({account_name})"),
        Wait::PaperMoney => format!("Waiting for paper money on {account_name}"),
        Wait::BrokerMatch => format!("Waiting for the match with the broker’s positions ({account_name})"),
    }
}

/// An operation in words, for the event log and the alerts.
pub fn operation_words(operation: Operation) -> String {
    match operation {
        Operation::Enter(direction) => format!("Enter {}", direction_words(direction)),
        Operation::Reverse(direction) => format!("Reverse to {}", direction_words(direction)),
        Operation::SquareOff(reason) => format!("Square off ({})", square_off_words(reason)),
        Operation::Roll(direction) => format!("Roll {} to the next expiry", direction_words(direction)),
        Operation::BuyHedge => "Buy the hedge".to_owned(),
        Operation::SellHedge => "Sell the hedge".to_owned(),
    }
}

pub const fn square_off_words(reason: SquareOffReason) -> &'static str {
    match reason {
        SquareOffReason::FlatSignal => "Flat message",
        SquareOffReason::OppositeSignal => "opposite side while new orders are stopped",
        SquareOffReason::SignalsMissing => "signals missing",
        SquareOffReason::MaxLoss => "max loss reached",
        SquareOffReason::ByOwner => "by you",
        SquareOffReason::NewOrdersStopped => "roll time while rolls are stopped",
        SquareOffReason::LegFailed => "a leg failed",
        SquareOffReason::Modify => "Modify",
    }
}

pub const fn not_placed_words(reason: NotPlacedReason) -> &'static str {
    match reason {
        NotPlacedReason::PricesMissing => "no fresh prices within 10 seconds",
        NotPlacedReason::ContractsMissing => "today’s instrument list cannot give the contracts",
    }
}

/// Why no order goes out in a contract from 15:30 on its expiry day (brief ALG-24 N6).
pub fn stopped_trading(contract: &Contract) -> String {
    format!("{} stopped trading at 15:30 on its expiry day", contract.symbol)
}

/// Words for a stored event name and reason, for the event log (rule I5).
pub fn event_words(event: &str, reason: Option<&str>) -> String {
    let reason = reason.unwrap_or_default().replace('_', " ");
    match event {
        "run.no_action" => "Same side, nothing to do".to_owned(),
        "run.message_ignored" => format!("Message not followed: {reason}"),
        "run.message_kept" => "Message kept for 09:15".to_owned(),
        "run.entering_long" => "Entering Long".to_owned(),
        "run.entering_short" => "Entering Short".to_owned(),
        "run.reversing_to_long" => "Reversing to Long".to_owned(),
        "run.reversing_to_short" => "Reversing to Short".to_owned(),
        "run.squaring_off" => format!("Squaring off: {reason}"),
        "run.rolling" => "Rolling to the next expiry".to_owned(),
        "run.buying_hedge" => "Buying the hedge".to_owned(),
        "run.selling_hedge" => "Selling the hedge".to_owned(),
        "run.step_filled" => format!("Filled: {reason}"),
        "run.held_long" => "Holds Long".to_owned(),
        "run.held_short" => "Holds Short".to_owned(),
        "run.flat" => "Flat".to_owned(),
        "run.hedge_held" => "Hedge bought".to_owned(),
        "run.hedge_sold" => "Hedge sold".to_owned(),
        "run.step_failed" => format!("Step failed: {reason}"),
        "run.closing_lone_leg" => "Entry failed: squaring off the bought leg".to_owned(),
        "run.hedge_sale_queued" => "Hedge sale queued after the orders under way".to_owned(),
        "run.new_orders_stopped" => "New orders stopped: the opening steps were dropped".to_owned(),
        "run.paused" => format!("Paused: {reason}"),
        "run.resumed" => "Resumed".to_owned(),
        "run.stopped" => format!("Stopped: {reason}"),
        "run.needs_attention" => format!("Needs attention: {reason}"),
        "run.not_placed" => format!("Not placed: {reason}"),
        "run.margin_refused" => format!("Margin check: {reason}"),
        "run.position_taken" => "Check positions: the ledger’s position taken as the record".to_owned(),
        "run.restarted" => "Started again with the new settings".to_owned(),
        "run.started" => "Run started".to_owned(),
        "run.modified" => "Settings changed".to_owned(),
        "run.waiting" => format!("Message not followed: {reason}"),
        "run.side_began_before_start" => "Not entered: the side began before this run started".to_owned(),
        "run.preparing" => "Choosing the strike and checking the margin".to_owned(),
        "run.preparation_dropped" => format!("Opening dropped: {reason}"),
        "run.signals_late" => "Signals late".to_owned(),
        "run.lot_size_changed" => "The lot size changed: the run keeps its lots, the units change".to_owned(),
        "run.settled_at_expiry" => "A line open at its expiry was settled at its intrinsic value".to_owned(),
        "run.matched" => "Record matched with the paper ledger".to_owned(),
        "order.filled" => "Order filled".to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn lots_are_worded_with_indian_grouping_and_one_lot_is_singular() {
        assert_eq!(lots_words(1), "1 lot");
        assert_eq!(lots_words(77), "77 lots");
        assert_eq!(lots_words(1000), "1,000 lots");
    }

    #[test]
    fn b9_g1_a_live_runs_orders_are_worded_as_the_previews_show_them() {
        let defaults = LiveOrders::default();
        assert_eq!(
            live_orders_short(&defaults),
            "Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room"
        );
        assert_eq!(
            live_orders_words(&defaults),
            "Each leg a limit at the best ask (buy) or best bid (sell) with up to 1% room. Not filled in 10 s: \
             cancelled and sent again at the new best price, 1 time, then once more with 2% room"
        );
        let two = LiveOrders { retries_at_best: 2, retry_after_secs: 15, ..defaults };
        assert_eq!(
            live_orders_short(&two),
            "Limit 1% · not filled in 15 s: 2 tries at the new best price, then 1 with 2% room"
        );
        let none = LiveOrders { retries_at_best: 0, limit_room_percent: Decimal::ZERO, ..defaults };
        assert_eq!(live_orders_short(&none), "Limit 0% · not filled in 10 s: once more with 2% room");
        assert_eq!(
            live_orders_words(&none),
            "Each leg a limit at the best ask (buy) or best bid (sell). Not filled in 10 s: cancelled and sent once more at \
             the new best price with 2% room"
        );
        // ALG-23 L2: the last try's room is the run's own when that is larger.
        let wide = LiveOrders { limit_room_percent: Decimal::from(3), ..defaults };
        assert_eq!(
            live_orders_short(&wide),
            "Limit 3% · not filled in 10 s: 1 try at the new best price, then 1 with 3% room"
        );
        let market = LiveOrders { order_type: LiveOrderType::Market, ..defaults };
        assert_eq!(live_orders_short(&market), "Market (limit with 2% room) · not filled in 10 s: once more");
        assert_eq!(
            live_orders_words(&market),
            "Each leg a limit at the best ask (buy) or best bid (sell) with 2% room. Not filled in 10 s: what is \
             missing goes once more the same way, at the new best price"
        );
    }
}
