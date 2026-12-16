//! How the records screens name what an order was for and why a trade ended (brief ALG-8b C1, E4), in the plan's
//! words (addendum C.1).

use domain::orders::OptionType;
use domain::run::SquareOffReason;
use domain::side::Direction;
use domain::trades::ExitReason;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::runs::record::{parse_direction, parse_square_off_reason};
use crate::runs::words::{direction_words, square_off_words};

/// "NIFTY 22 Dec 24300 CE".
pub fn contract(instrument: &str, expiry: Date, strike: Decimal, option: OptionType) -> String {
    let option = match option {
        OptionType::Call => "CE",
        OptionType::Put => "PE",
    };
    format!("{instrument} {} {} {option}", day_month(expiry), strike.normalize())
}

/// "22 Dec".
pub fn day_month(date: Date) -> String {
    date.strftime("%-d %b").to_string()
}

/// "09:16" in IST.
pub fn ist_minute(at: Timestamp) -> String {
    at.to_zoned_datetime(domain::market_time::market_time_zone()).strftime("%H:%M").to_string()
}

/// What an order was for (rule C1), from its order intent's operation and step and why a square-off happened: "Reverse
/// to Short: close the Long", "Roll: open 22 Dec", "Hedge sale at 09:16", "Lone leg squared off", "Check positions:
/// squared off".
pub fn order_for(
    operation: &str,
    step: &str,
    square_off_reason: Option<&str>,
    expiry: Date,
    sent_at: Timestamp,
) -> String {
    let reverse_to = operation.strip_prefix("reverse_to_").and_then(parse_direction);
    let enter = operation.strip_prefix("enter_").and_then(parse_direction);
    match (step, operation) {
        ("close_lone_leg", _) => "Lone leg squared off".to_owned(),
        ("close_leftovers", _) => "Check positions: squared off".to_owned(),
        ("sell_hedge", "sell_hedge") => format!("Hedge sale at {}", ist_minute(sent_at)),
        ("buy_hedge", _) => format!("Hedge buy at {}", ist_minute(sent_at)),
        ("open_legs", "roll") => format!("Roll: open {}", day_month(expiry)),
        ("close_legs", "roll") => format!("Roll: close {}", day_month(expiry)),
        ("open_legs", _) if reverse_to.is_some() => {
            let to = reverse_to.unwrap_or(Direction::Long);
            format!("Reverse to {}: open the {}", direction_words(to), direction_words(to))
        }
        ("close_legs", _) if reverse_to.is_some() => {
            let to = reverse_to.unwrap_or(Direction::Long);
            format!("Reverse to {}: close the {}", direction_words(to), direction_words(to.opposite()))
        }
        ("open_legs", _) if enter.is_some() => format!("Enter {}", direction_words(enter.unwrap_or(Direction::Long))),
        (_, "square_off") => {
            let reason = square_off_reason.and_then(parse_square_off_reason).map_or("squared off", square_off_words);
            match step {
                "sell_hedge" => format!("Square off ({reason}): sell the hedge"),
                _ => format!("Square off: {reason}"),
            }
        }
        ("sell_hedge", _) => "Sell the hedge".to_owned(),
        _ => operation.replace('_', " "),
    }
}

/// Why a trade ended, in words (rule E4): "Flat message", "Reversed to Short", "Max loss", "Entry failed".
pub fn exit_words(reason: ExitReason, direction: Direction) -> String {
    match reason {
        ExitReason::SquaredOff(SquareOffReason::FlatSignal) => "Flat message".to_owned(),
        ExitReason::SquaredOff(SquareOffReason::OppositeSignal) => {
            "Opposite side while new orders were stopped".to_owned()
        }
        ExitReason::SquaredOff(SquareOffReason::SignalsMissing) => "Signals missing".to_owned(),
        ExitReason::SquaredOff(SquareOffReason::MaxLoss) => "Max loss".to_owned(),
        ExitReason::SquaredOff(SquareOffReason::ByOwner) => "Stop & square off".to_owned(),
        ExitReason::SquaredOff(SquareOffReason::NewOrdersStopped) | ExitReason::RollsStopped => {
            "Roll time while rolls were stopped".to_owned()
        }
        ExitReason::SquaredOff(SquareOffReason::LegFailed) => "A leg failed".to_owned(),
        ExitReason::SquaredOff(SquareOffReason::Modify) => "Modify".to_owned(),
        ExitReason::Reversed => format!("Reversed to {}", direction_words(direction.opposite())),
        ExitReason::EntryFailed => "Entry failed".to_owned(),
        ExitReason::CheckPositions => "Check positions".to_owned(),
        ExitReason::SettledAtExpiry => "Settled at expiry".to_owned(),
        ExitReason::RollNotCompleted => "Roll not completed".to_owned(),
        ExitReason::Unclear => "Squared off".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn c1_each_order_says_what_it_was_for() {
        let at: Timestamp = "2026-12-15T03:46:00.230Z".parse().unwrap();
        let expiry = date(2026, 12, 22);
        assert_eq!(order_for("reverse_to_short", "close_legs", None, expiry, at), "Reverse to Short: close the Long");
        assert_eq!(order_for("reverse_to_short", "open_legs", None, expiry, at), "Reverse to Short: open the Short");
        assert_eq!(order_for("roll", "open_legs", None, expiry, at), "Roll: open 22 Dec");
        assert_eq!(order_for("sell_hedge", "sell_hedge", None, expiry, at), "Hedge sale at 09:16");
        assert_eq!(order_for("enter_long", "close_lone_leg", None, expiry, at), "Lone leg squared off");
        assert_eq!(order_for("square_off", "close_leftovers", None, expiry, at), "Check positions: squared off");
        assert_eq!(order_for("enter_short", "open_legs", None, expiry, at), "Enter Short");
        assert_eq!(order_for("square_off", "close_legs", Some("flat_signal"), expiry, at), "Square off: Flat message");
        assert_eq!(
            order_for("square_off", "sell_hedge", Some("max_loss"), expiry, at),
            "Square off (max loss reached): sell the hedge"
        );
    }

    #[test]
    fn e4_why_a_trade_ended() {
        assert_eq!(exit_words(ExitReason::Reversed, Direction::Long), "Reversed to Short");
        assert_eq!(exit_words(ExitReason::SquaredOff(SquareOffReason::FlatSignal), Direction::Short), "Flat message");
        assert_eq!(exit_words(ExitReason::RollsStopped, Direction::Long), "Roll time while rolls were stopped");
        assert_eq!(exit_words(ExitReason::EntryFailed, Direction::Short), "Entry failed");
    }
}
