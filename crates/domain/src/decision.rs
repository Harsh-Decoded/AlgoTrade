//! What the engine decides for an accepted alert (addendum D.1, C.6; brief ALG-8 B1 and B8). The message reaches every
//! run of its strategy on its instrument that is not stopped; each run decides on its own (its own decision row,
//! [`RunDecision`]), and the alert's own decision sums them up: "trade" when any run starts an operation on it,
//! otherwise why nothing is done.

use crate::run::{IgnoreReason, Operation, RunEvent};

/// The decision for one accepted alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// At least one run starts an operation on the message.
    Trade,
    NoAction(NoActionReason),
}

/// Why nothing is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoActionReason {
    /// The alert's strategy has no strategy run on its instrument that is not stopped, so there is no position to
    /// match.
    NoStrategyRuns,
    /// Every run that got the message had this reason.
    Run(RunNoAction),
    /// The runs that got the message had different reasons; each run's own decision says which.
    RunsDiffer,
    /// The app stopped before deciding, and at the next start-up the message was no longer its strategy's newest or
    /// no longer on time (brief ALG-8 B7, PICK 9): nothing is traded on it, and the next message repeats the side.
    NotDecidedInTime,
}

impl Decision {
    /// The stable action name stored in the database and sent to the UI.
    pub const fn action(self) -> &'static str {
        match self {
            Decision::Trade => "trade",
            Decision::NoAction(_) => "no_action",
        }
    }

    /// The stable reason code stored with the action.
    pub const fn reason(self) -> &'static str {
        match self {
            Decision::Trade => "side_differs",
            Decision::NoAction(NoActionReason::NoStrategyRuns) => "no_strategy_runs",
            Decision::NoAction(NoActionReason::Run(reason)) => reason.as_str(),
            Decision::NoAction(NoActionReason::RunsDiffer) => "runs_differ",
            Decision::NoAction(NoActionReason::NotDecidedInTime) => "not_decided_in_time",
        }
    }
}

/// What a run is waiting for before it can send a paper order (brief ALG-8 A11, PICK 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    MarketData,
    InstrumentList,
    BrokerLogin,
    PaperMoney,
    /// A live run waits for its client account's start-up match with the broker's positions (brief ALG-9 E1).
    BrokerMatch,
}

impl Wait {
    pub const fn as_str(self) -> &'static str {
        match self {
            Wait::MarketData => "waiting_for_market_data",
            Wait::InstrumentList => "waiting_for_instrument_list",
            Wait::BrokerLogin => "waiting_for_broker_login",
            Wait::PaperMoney => "waiting_for_paper_money",
            Wait::BrokerMatch => "waiting_for_broker_match",
        }
    }
}

/// Why one run does nothing on a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunNoAction {
    /// The run already holds the message's side (rules A2, A8).
    SameSide,
    /// The run's orders are out (rules A3, A4).
    OrdersPending,
    RunPaused,
    RunStopped,
    NeedsAttention,
    /// New orders are stopped and the message would open something (Q-10).
    NewOrdersStopped,
    /// The market is closed: the message is kept and matched at the next 09:15 (rule A9).
    MarketClosed,
    /// The start setting is Off and the side began before the run started (brief ALG-8 A6).
    SideBeganBeforeStart,
    /// The run cannot send a paper order yet (brief ALG-8 A11).
    Waiting(Wait),
}

impl RunNoAction {
    /// Every reason.
    pub const ALL: [RunNoAction; 12] = [
        RunNoAction::SameSide,
        RunNoAction::OrdersPending,
        RunNoAction::RunPaused,
        RunNoAction::RunStopped,
        RunNoAction::NeedsAttention,
        RunNoAction::NewOrdersStopped,
        RunNoAction::MarketClosed,
        RunNoAction::SideBeganBeforeStart,
        RunNoAction::Waiting(Wait::MarketData),
        RunNoAction::Waiting(Wait::InstrumentList),
        RunNoAction::Waiting(Wait::BrokerLogin),
        RunNoAction::Waiting(Wait::PaperMoney),
    ];

    /// The stable reason code stored with the decision.
    pub const fn as_str(self) -> &'static str {
        match self {
            RunNoAction::SameSide => "same_side",
            RunNoAction::OrdersPending => "orders_pending",
            RunNoAction::RunPaused => "run_paused",
            RunNoAction::RunStopped => "run_stopped",
            RunNoAction::NeedsAttention => "needs_attention",
            RunNoAction::NewOrdersStopped => "new_orders_stopped",
            RunNoAction::MarketClosed => "market_closed",
            RunNoAction::SideBeganBeforeStart => "side_began_before_start",
            RunNoAction::Waiting(wait) => wait.as_str(),
        }
    }

    /// The reason a stored reason code names; `None` for a code that is not a run's no-action reason.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == code)
    }
}

/// One run's decision on a message (brief ALG-8 B1): the operation it starts, or why it does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunDecision {
    Trade(Operation),
    NoAction(RunNoAction),
}

impl RunDecision {
    /// The decision a run's answer to a message stands for. `None` for an event that a message never gives.
    pub const fn of_signal(event: RunEvent) -> Option<Self> {
        let decision = match event {
            RunEvent::Started(operation) => RunDecision::Trade(operation),
            RunEvent::SideAlreadyHeld => RunDecision::NoAction(RunNoAction::SameSide),
            RunEvent::MessageKept => RunDecision::NoAction(RunNoAction::MarketClosed),
            RunEvent::MessageIgnored(reason) => RunDecision::NoAction(match reason {
                IgnoreReason::OrdersPending => RunNoAction::OrdersPending,
                IgnoreReason::RunPaused => RunNoAction::RunPaused,
                IgnoreReason::RunStopped => RunNoAction::RunStopped,
                IgnoreReason::NeedsAttention => RunNoAction::NeedsAttention,
                IgnoreReason::NewOrdersStopped => RunNoAction::NewOrdersStopped,
            }),
            _ => return None,
        };
        Some(decision)
    }

    /// The stable action name: the operation, or `no_action`.
    pub const fn action(self) -> &'static str {
        match self {
            RunDecision::Trade(operation) => operation.as_str(),
            RunDecision::NoAction(_) => NO_ACTION,
        }
    }

    /// The stable reason code: why a square-off squares off, `side_differs` for an entry, a reverse or a roll, or why
    /// nothing is done.
    pub const fn reason(self) -> &'static str {
        match self {
            RunDecision::Trade(Operation::SquareOff(reason)) => reason.as_str(),
            RunDecision::Trade(_) => "side_differs",
            RunDecision::NoAction(reason) => reason.as_str(),
        }
    }
}

/// The alert's own decision from its runs' decisions (brief ALG-8 B1, B8).
pub fn sum_up(runs: &[RunDecision]) -> Decision {
    if runs.iter().any(|decision| matches!(decision, RunDecision::Trade(_))) {
        return Decision::Trade;
    }
    let mut reasons = runs.iter().filter_map(|decision| match decision {
        RunDecision::NoAction(reason) => Some(*reason),
        RunDecision::Trade(_) => None,
    });
    let Some(first) = reasons.next() else {
        return decide_without_runs();
    };
    if reasons.all(|reason| reason == first) {
        Decision::NoAction(NoActionReason::Run(first))
    } else {
        Decision::NoAction(NoActionReason::RunsDiffer)
    }
}

/// The alert's own decision from its runs' decisions as stored (each run's action and reason codes), for a message
/// whose runs decided before the app stopped but whose own decision was not stored (brief ALG-8 B7): the runs are not
/// asked again, so nothing is traded twice. A reason code that is not a run's no-action reason counts as differing.
pub fn sum_up_stored(runs: &[(&str, &str)]) -> Decision {
    if runs.iter().any(|(action, _)| *action != NO_ACTION) {
        return Decision::Trade;
    }
    let mut reasons = runs.iter().map(|(_, reason)| RunNoAction::from_code(reason));
    match reasons.next() {
        None => decide_without_runs(),
        Some(Some(first)) if reasons.all(|reason| reason == Some(first)) => {
            Decision::NoAction(NoActionReason::Run(first))
        }
        Some(_) => Decision::NoAction(NoActionReason::RunsDiffer),
    }
}

/// The stored action of a run that does nothing on a message.
const NO_ACTION: &str = "no_action";

/// Decides for an accepted alert whose strategy has no runs on its instrument: there is nothing to match, so nothing
/// is done.
pub const fn decide_without_runs() -> Decision {
    Decision::NoAction(NoActionReason::NoStrategyRuns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::SquareOffReason;
    use crate::side::Direction;

    #[test]
    fn takes_no_action_when_no_strategy_run_exists() {
        let decision = decide_without_runs();
        assert_eq!(decision, Decision::NoAction(NoActionReason::NoStrategyRuns));
        assert_eq!((decision.action(), decision.reason()), ("no_action", "no_strategy_runs"));
        assert_eq!(sum_up(&[]), decision);
    }

    #[test]
    fn b1_b8_the_alert_trades_when_any_run_starts_an_operation_on_it() {
        let runs =
            [RunDecision::NoAction(RunNoAction::SameSide), RunDecision::Trade(Operation::Enter(Direction::Long))];
        assert_eq!(sum_up(&runs), Decision::Trade);
        assert_eq!((Decision::Trade.action(), Decision::Trade.reason()), ("trade", "side_differs"));
    }

    #[test]
    fn b8_without_a_trade_the_alert_gives_the_runs_reason_or_says_they_differ() {
        let same = [RunDecision::NoAction(RunNoAction::RunPaused), RunDecision::NoAction(RunNoAction::RunPaused)];
        assert_eq!(sum_up(&same).reason(), "run_paused");
        let differ = [RunDecision::NoAction(RunNoAction::RunPaused), RunDecision::NoAction(RunNoAction::SameSide)];
        assert_eq!(sum_up(&differ).reason(), "runs_differ");
        let waiting = [RunDecision::NoAction(RunNoAction::Waiting(Wait::BrokerLogin))];
        assert_eq!(sum_up(&waiting).reason(), "waiting_for_broker_login");
    }

    #[test]
    fn b1_each_answer_of_a_run_to_a_message_is_a_run_decision() {
        let started = RunDecision::of_signal(RunEvent::Started(Operation::Reverse(Direction::Short))).unwrap();
        assert_eq!((started.action(), started.reason()), ("reverse_to_short", "side_differs"));
        let flat = RunDecision::of_signal(RunEvent::Started(Operation::SquareOff(SquareOffReason::FlatSignal)));
        assert_eq!(flat.map(RunDecision::reason), Some("flat_signal"));
        let kept = RunDecision::of_signal(RunEvent::MessageKept).unwrap();
        assert_eq!((kept.action(), kept.reason()), ("no_action", "market_closed"));
        let ignored = RunDecision::of_signal(RunEvent::MessageIgnored(IgnoreReason::NewOrdersStopped));
        assert_eq!(ignored.map(RunDecision::reason), Some("new_orders_stopped"));
        assert_eq!(RunDecision::of_signal(RunEvent::Resumed), None);
    }

    #[test]
    fn every_reason_fits_the_stored_reason_pattern() {
        let reasons = RunNoAction::ALL.map(RunNoAction::as_str);
        for reason in reasons.into_iter().chain(["runs_differ", "not_decided_in_time"]) {
            assert!(reason.len() <= 40 && reason.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{reason}");
        }
    }

    #[test]
    fn every_reason_reads_back_from_its_code() {
        for reason in RunNoAction::ALL {
            assert_eq!(RunNoAction::from_code(reason.as_str()), Some(reason));
        }
        assert_eq!(RunNoAction::from_code("side_differs"), None);
    }

    #[test]
    fn b7_a_message_its_runs_decided_before_a_stop_is_summed_up_from_their_stored_decisions() {
        assert_eq!(sum_up_stored(&[("no_action", "same_side"), ("enter_long", "side_differs")]), Decision::Trade);
        let same = sum_up_stored(&[("no_action", "run_paused"), ("no_action", "run_paused")]);
        assert_eq!(same, Decision::NoAction(NoActionReason::Run(RunNoAction::RunPaused)));
        let differ = sum_up_stored(&[("no_action", "run_paused"), ("no_action", "same_side")]);
        assert_eq!(differ.reason(), "runs_differ");
        assert_eq!(sum_up_stored(&[("no_action", "something_else")]).reason(), "runs_differ");
        assert_eq!(sum_up_stored(&[]), decide_without_runs());
        // The stored rows give the same answer as the runs' own decisions did.
        let runs = [RunDecision::NoAction(RunNoAction::Waiting(Wait::PaperMoney))];
        let stored: Vec<(&str, &str)> = runs.iter().map(|run| (run.action(), run.reason())).collect();
        assert_eq!(sum_up_stored(&stored), sum_up(&runs));
    }
}
