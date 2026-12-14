//! What the engine decides for an accepted alert (addendum D.1). This version has no strategy runs, so every accepted
//! alert ends in "no action"; the side-matching table (plan page 8) arrives with the strategy runs brief.

/// The decision for one accepted alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    NoAction(NoActionReason),
}

/// Why nothing is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoActionReason {
    /// The alert's strategy has no strategy run on its instrument, so there is no position to match.
    NoStrategyRuns,
}

impl Decision {
    /// The stable action name stored in the database and sent to the UI.
    pub const fn action(self) -> &'static str {
        match self {
            Decision::NoAction(_) => "no_action",
        }
    }

    /// The stable reason code stored with the action.
    pub const fn reason(self) -> &'static str {
        match self {
            Decision::NoAction(NoActionReason::NoStrategyRuns) => "no_strategy_runs",
        }
    }
}

/// Decides for an accepted alert whose strategy has no runs on its instrument: there is nothing to match, so nothing
/// is done.
pub const fn decide_without_runs() -> Decision {
    Decision::NoAction(NoActionReason::NoStrategyRuns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_no_action_when_no_strategy_run_exists() {
        let decision = decide_without_runs();
        assert_eq!(decision, Decision::NoAction(NoActionReason::NoStrategyRuns));
        assert_eq!((decision.action(), decision.reason()), ("no_action", "no_strategy_runs"));
    }
}
