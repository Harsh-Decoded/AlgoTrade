//! The audit log (standard 8.1, addendum D.3): append-only rows in `audit_event`. Each entry is written in the same
//! transaction as the change it records, so a change without its audit row cannot exist; if the audit write fails the
//! change does not happen (decision 0010). [`read`] gives the Audit log tab its pages (brief ALG-8c rule E1).

pub mod read;

use jiff::Timestamp;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::platform::config::TradingMode;

/// Who caused an audited event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    /// The engine itself (start, stop, timers).
    System,
    /// A request to the alert receiver.
    Tradingview,
    /// The person using the app.
    Operator,
}

impl Actor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Actor::System => "system",
            Actor::Tradingview => "tradingview",
            Actor::Operator => "operator",
        }
    }
}

/// One audit row. `event` is a stable name such as `alert.received` (standard 8.2: event names are a contract).
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub at: Timestamp,
    pub actor: Actor,
    pub event: &'static str,
    pub mode: TradingMode,
    pub alert_id: Option<Uuid>,
    pub decision_id: Option<i64>,
    pub trace_id: Uuid,
    /// Event details; never a secret (callers pass checked, redacted values only).
    pub details: Value,
}

/// Who and why, for the audit entries of one change: its entries share the time, actor, mode and trace id.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub at: Timestamp,
    pub actor: Actor,
    pub mode: TradingMode,
    pub trace_id: Uuid,
}

/// One audit entry to write with a change: its event name and details.
pub type Audit = (&'static str, Value);

impl Change {
    /// The change's audit row for one event.
    pub fn entry(&self, event: &'static str, details: Value) -> AuditEntry {
        AuditEntry {
            at: self.at,
            actor: self.actor,
            event,
            mode: self.mode,
            alert_id: None,
            decision_id: None,
            trace_id: self.trace_id,
            details,
        }
    }
}

/// Writes a change's audit rows on the given connection or transaction (the change's own, so they stand or fall
/// together).
pub async fn record_all(conn: &mut PgConnection, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    for (event, details) in audits {
        record(conn, &change.entry(event, details.clone())).await?;
    }
    Ok(())
}

/// Writes one audit row on the given connection or transaction.
pub async fn record(conn: &mut PgConnection, entry: &AuditEntry) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_event (at, actor, event, mode, alert_id, decision_id, trace_id, details) \
         VALUES ($1, $2::audit_actor, $3, $4::trading_mode, $5, $6, $7, $8)",
    )
    .bind(jiff_sqlx::Timestamp::from(entry.at))
    .bind(entry.actor.as_str())
    .bind(entry.event)
    .bind(entry.mode.as_str())
    .bind(entry.alert_id)
    .bind(entry.decision_id)
    .bind(entry.trace_id)
    .bind(&entry.details)
    .execute(conn)
    .await?;
    Ok(())
}
