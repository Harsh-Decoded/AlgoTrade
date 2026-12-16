//! What the screens and the alerts say about a run, in words (brief ALG-8 I2, I3; addendum F.7: a position is never
//! shown as held while its orders are pending).

use domain::decision::Wait;
use domain::run::{
    Attention, NotPlacedReason, Operation, PauseReason, RunState, RunStatus, SquareOffReason, StopReason,
};
use domain::side::Direction;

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
    }
}

/// What a run waits for (rule I2, A11).
pub fn wait_words(wait: Wait, account_name: &str) -> String {
    match wait {
        Wait::MarketData => "Waiting for Market Data".to_owned(),
        Wait::InstrumentList => "Waiting for today’s instrument list".to_owned(),
        Wait::BrokerLogin => format!("Waiting for the broker login ({account_name})"),
        Wait::PaperMoney => format!("Waiting for paper money on {account_name}"),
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

/// Words for a stored event name and reason, for the event log (rule I5).
pub fn event_words(event: &str, reason: Option<&str>) -> String {
    let reason = reason.unwrap_or_default().replace('_', " ");
    match event {
        "run.no_action" => "Same side, nothing to do".to_owned(),
        "run.message_ignored" => format!("Message not followed: {reason}"),
        "run.message_kept" => "Market closed: message kept for 09:15".to_owned(),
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
    use super::lots_words;

    #[test]
    fn lots_are_worded_with_indian_grouping_and_one_lot_is_singular() {
        assert_eq!(lots_words(1), "1 lot");
        assert_eq!(lots_words(77), "77 lots");
        assert_eq!(lots_words(1000), "1,000 lots");
    }
}
