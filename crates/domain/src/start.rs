//! The start setting (plan p.23 "If the strategy is already Long or Short at start", decision 6; brief ALG-8 A6, known
//! issue K-12, PICK 3).
//!
//! On (the plan's default): the first message's side is entered at once (rule A5). Off: a Long or Short that began
//! before the run started is not entered; the run waits for a side that begins at or after its start. A side counts
//! as begun when its `side_since` candle ends. After the first side it follows, the run follows every message. The
//! setting applies at every start (a new run, and the restart after Modify), not to Resume.

use jiff::Timestamp;

use crate::strategy::{CandleLength, candle_end};

/// The run setting "If the strategy is already Long or Short at start".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartSetting {
    /// On: the side the strategy is already in is entered at the first message.
    EnterAtOnce,
    /// Off: the run waits for a side that begins after it started.
    WaitForNewSide,
}

impl StartSetting {
    /// The stable name stored with the run's settings.
    pub const fn as_str(self) -> &'static str {
        match self {
            StartSetting::EnterAtOnce => "enter_at_once",
            StartSetting::WaitForNewSide => "wait_for_new_side",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [StartSetting::EnterAtOnce, StartSetting::WaitForNewSide].into_iter().find(|setting| setting.as_str() == text)
    }
}

/// Which messages a run follows since it (re)started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartGate {
    /// Every message.
    Open,
    /// Only a side that began at or after this time; the first such side opens the gate.
    WaitsForSideBegunFrom(Timestamp),
}

impl StartGate {
    /// The gate of a run that starts at `started_at` with `setting`.
    pub const fn at_start(setting: StartSetting, started_at: Timestamp) -> Self {
        match setting {
            StartSetting::EnterAtOnce => StartGate::Open,
            StartSetting::WaitForNewSide => StartGate::WaitsForSideBegunFrom(started_at),
        }
    }

    /// Whether a message whose side began at `side_begun_at` is followed.
    pub fn admits(self, side_begun_at: Timestamp) -> bool {
        match self {
            StartGate::Open => true,
            StartGate::WaitsForSideBegunFrom(started_at) => side_begun_at >= started_at,
        }
    }
}

/// When a side began, for the start setting: the end of the candle its `side_since` names (PICK 3).
pub fn side_begun_at(side_since: Timestamp, candle: CandleLength) -> Timestamp {
    candle_end(side_since, candle)
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;
    use crate::market_time::ist_timestamp;

    fn at(hour: i8, minute: i8) -> Timestamp {
        ist_timestamp(date(2026, 12, 14), time(hour, minute, 0, 0))
    }

    #[test]
    fn a6_with_the_start_setting_on_the_first_side_is_entered_at_once() {
        let gate = StartGate::at_start(StartSetting::EnterAtOnce, at(10, 30));
        assert_eq!(gate, StartGate::Open);
        assert!(gate.admits(side_begun_at(at(9, 42), CandleLength::One)));
    }

    #[test]
    fn a6_pick_3_with_the_start_setting_off_a_side_that_began_before_the_start_is_not_entered() {
        // The brief's example: run started at 10:30; Long since 09:42 is not entered; Short since the 10:52 candle (it
        // ends 10:53) is entered.
        let gate = StartGate::at_start(StartSetting::WaitForNewSide, at(10, 30));
        assert!(!gate.admits(side_begun_at(at(9, 42), CandleLength::One)));
        assert!(gate.admits(side_begun_at(at(10, 52), CandleLength::One)));
    }

    #[test]
    fn pick_3_a_side_counts_as_begun_when_its_side_since_candle_ends() {
        let gate = StartGate::at_start(StartSetting::WaitForNewSide, at(10, 30));
        // A 5-minute candle starting 10:25 ends at 10:30: begun at the start counts as begun after it.
        assert!(gate.admits(side_begun_at(at(10, 25), CandleLength::Five)));
        assert!(!gate.admits(side_begun_at(at(10, 24), CandleLength::One)));
    }

    #[test]
    fn the_start_setting_names_are_stable() {
        for setting in [StartSetting::EnterAtOnce, StartSetting::WaitForNewSide] {
            assert_eq!(StartSetting::parse(setting.as_str()), Some(setting));
        }
        assert_eq!(StartSetting::parse("on"), None);
    }
}
