//! Connection health shown in the header lights, the Dashboard signal row and the status bar (decision 0023, pick 7).

use std::time::Duration;

use jiff::Timestamp;
use serde::Serialize;

/// How often the engine asks the database whether it answers. The lost-database banner counts down to the next check.
pub const RECHECK_INTERVAL: Duration = Duration::from_secs(5);

/// Whether the database answers. The alert receiver refuses alerts while it does not (decision 0023, pick 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DatabaseHealth {
    Up {
        since: Timestamp,
        /// Such as "PostgreSQL 18.7 on 127.0.0.1:54329".
        server: String,
    },
    Down {
        since: Timestamp,
        /// Plain words for the person, such as "connection refused".
        problem: String,
    },
}

impl DatabaseHealth {
    pub fn is_up(&self) -> bool {
        matches!(self, DatabaseHealth::Up { .. })
    }
}

/// What the alert receiver does with alerts right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverState {
    Listening,
    /// The database is down, so alerts are answered with 503 and written to the app log only.
    Refusing,
}

/// The health snapshot sent to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Health {
    pub database: DatabaseHealth,
    pub receiver: ReceiverState,
    /// Such as "127.0.0.1:8442/hooks/tradingview".
    pub receiver_address: String,
    /// Seconds between database checks ([`RECHECK_INTERVAL`]).
    pub recheck_secs: u64,
}

impl Health {
    pub fn new(database: DatabaseHealth, receiver_address: String) -> Self {
        let receiver = if database.is_up() { ReceiverState::Listening } else { ReceiverState::Refusing };
        Self { database, receiver, receiver_address, recheck_secs: RECHECK_INTERVAL.as_secs() }
    }
}
