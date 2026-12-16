//! Events the engine pushes to the UI as they happen (brief ALG-3: the Dashboard shows an alert within a second).
//! Rows use the same shapes as the Dashboard snapshot, so the UI merges both the same way.

use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::accounts::{AccountsStatus, ReadKind, SessionLogRow};
use crate::alert_address::view::AlertAddressStatus;
use crate::health::Health;
use crate::market_data::{LogRow, MarketDataStatus};
use crate::runs::Published as RunsPublished;

/// How a receipt ended (decision 0023, pick 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    Ignored,
    Rejected,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Accepted => "accepted",
            Outcome::Ignored => "ignored",
            Outcome::Rejected => "rejected",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Outcome::Accepted, Outcome::Ignored, Outcome::Rejected].into_iter().find(|o| o.as_str() == text)
    }
}

/// One request to the alert receiver, as the Dashboard lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReceiptRow {
    pub receipt_id: Uuid,
    pub received_at: Timestamp,
    pub outcome: Outcome,
    /// `accepted`; ignored: `duplicate`, `older_candle`, `not_on_candles`, `candle_not_finished`, `late`; rejected:
    /// `unknown_strategy`, `retired_strategy`, `wrong_secret`, `no_secret_code`, `side_not_sent`, `not_mapped`,
    /// `invalid_json`, `body_too_large`, `missing_<field>` or `invalid_<field>`.
    pub reason: String,
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub side: Option<String>,
    pub candle_time: Option<Timestamp>,
    /// Accepted: this alert's decision id. Ignored as duplicate: the decision id of the alert it repeats.
    pub decision_id: Option<i64>,
    pub handled_us: i64,
    /// The decision, once recorded (accepted receipts only).
    pub decision: Option<DecisionSummary>,
}

/// What was decided for an accepted alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionSummary {
    pub action: String,
    pub reason: String,
    pub decided_at: Timestamp,
    pub latency_us: i64,
    /// Each strategy run's own decision on the message, in the order they decided (brief ALG-8 B1), so the screens
    /// name the runs.
    pub runs: Vec<RunDecisionLine>,
}

/// One strategy run's decision on a message: the run's state before it, the operation it started or `no_action`,
/// and why (the stored `run_decision` row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunDecisionLine {
    pub run_id: Uuid,
    pub label: String,
    /// Such as `long` or `flat`.
    pub held: String,
    /// Such as `enter_long` or `no_action`.
    pub action: String,
    /// Such as `side_differs` or `same_side`.
    pub reason: String,
    /// What became of the operation it started, from its order intents (brief ALG-8 B8: Traded when any run sent
    /// orders): `placed` when orders went out, otherwise `not_placed`, `margin_short` or `margin_not_checked`; `None`
    /// for no action and while the orders are being prepared.
    pub outcome: Option<String>,
    /// For `margin_short`: the money missing (the margin needed, less the money available and the margin the old
    /// legs free).
    pub missing: Option<Decimal>,
    /// For `not_placed` and `margin_not_checked`: why, such as "no strike qualified within 10 seconds".
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEvent {
    /// A request reached the alert receiver's checks and its receipt was stored.
    Receipt { row: ReceiptRow },
    /// The decision for an accepted alert was stored.
    Decision { decision_id: i64, decision: DecisionSummary },
    /// Database or receiver health changed.
    Health { health: Health },
    /// An alert was answered with 503 because the database is down; it is in the app log only.
    AlertRefused {
        received_at: Timestamp,
        #[serde(with = "uuid::serde::simple")]
        trace_id: Uuid,
    },
    /// The Market Data connection, list, picks or Data light changed (brief ALG-5).
    MarketData { status: Box<MarketDataStatus> },
    /// A new line of the Market Data connection log.
    MarketDataLog { row: LogRow },
    /// Today's instrument list, the picks or the spot prices changed: the Instruments screen reads them again.
    Instruments,
    /// The client accounts, the login under way or the Broker light changed (brief ALG-6).
    Accounts { status: Box<AccountsStatus> },
    /// A new line of the broker session log (brief ALG-6 rule C6).
    AccountsLog { row: SessionLogRow },
    /// A read of a client account at the broker ended (brief ALG-6 rules C2 and C3): the Interactive API screen reads
    /// the account's view again; a margin read or a failure shows in the status bar.
    BrokerRead {
        account_id: Uuid,
        account_name: String,
        read: ReadKind,
        at: Timestamp,
        /// A margin read's available margin.
        margin_available: Option<Decimal>,
        /// Why the read failed, in words; `None` when it worked.
        failed: Option<String>,
        /// When a failed read is tried again.
        next_try_at: Option<Timestamp>,
    },
    /// An in-app alert (brief ALG-5: rules K4, K7, L7 and L8; brief ALG-6 rule D2; brief ALG-7 rules C4 and E4).
    Notice {
        /// `warning` or `error`.
        level: &'static str,
        title: String,
        text: String,
        at: Timestamp,
        /// A page of the app that deals with it, shown as the alert's button.
        link: Option<NoticeLink>,
    },
    /// A strategy, its alert rows or its script copies changed (brief ALG-7): the Strategies screen reads its view
    /// again.
    Strategies,
    /// The alert address, its certificate or the TradingView light changed (brief ALG-7 part 7b): the TradingView
    /// alerts screen reads its Setup tab again.
    AlertAddress { status: Box<AlertAddressStatus> },
    /// The strategy runs, their paper ledgers, the schedule or the Stop new orders switch changed (brief ALG-8): the
    /// whole published state, as `runs_snapshot` gives it.
    Runs { runs: Box<RunsPublished> },
    /// A paper order, fill or cancel, an order intent or a trade mark was written (brief ALG-8b A5): Orders, Trades and
    /// Trade history read again. Price ticks do not send it; Positions follows `Runs`.
    Records,
    /// The test alert asked for on Settings (brief ALG-8c F3, PICK 72): shown and sent to the desktop like an alert (a
    /// warning), and kept marked as a test.
    TestNotice { title: String, text: String, at: Timestamp },
    /// An alert was kept in the database (brief ALG-8c B1): the bell and the Alerts tab read again.
    NoticeKept { notice_id: i64 },
}

/// The button of an in-app alert: its words and the app page it opens, such as "/strategies?strategy=...".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoticeLink {
    pub label: String,
    pub href: String,
}

/// Fans engine events out to every listener (the desktop shell forwards them to the window). A slow listener loses
/// the oldest events rather than holding up the engine; the UI then reloads the snapshot.
#[derive(Debug, Clone)]
pub struct EventBus {
    sender: broadcast::Sender<EngineEvent>,
}

impl EventBus {
    const CAPACITY: usize = 256;

    pub fn new() -> Self {
        Self { sender: broadcast::channel(Self::CAPACITY).0 }
    }

    pub fn publish(&self, event: EngineEvent) {
        // No listener yet (window not open) is fine: the snapshot covers what was missed.
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.sender.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}
