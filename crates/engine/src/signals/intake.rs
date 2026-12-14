//! Intake of one alert request, from bytes to stored outcome (rules C.4, C.5): read the body, check the fields, find
//! the strategy, compare the secret in constant time, apply the same-candle rule, store the records, and hand an
//! accepted alert to the decision worker after the reply (decision 0012: reply first, decide after).

use std::time::Instant;

use domain::alert::{IgnoreReason, check_alert};
use jiff::Timestamp;
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::body::{self, Claimed, MAX_BODY_BYTES, ReadBody};
use super::decisions::DecisionJob;
use super::store::{self, Checked};
use super::strategies::StrategyBook;
use crate::events::{EngineEvent, EventBus};
use crate::platform::config::TradingMode;
use crate::problem::Problem;

/// One request as it arrived.
#[derive(Debug, Clone)]
pub struct Arrival {
    pub received_at: Timestamp,
    pub started: Instant,
    pub trace_id: Uuid,
    pub remote_addr: String,
}

impl Arrival {
    /// Microseconds since the request arrived.
    pub fn elapsed_us(&self) -> i64 {
        i64::try_from(self.started.elapsed().as_micros()).unwrap_or(i64::MAX)
    }
}

/// What intake needs, shared by every request.
#[derive(Debug, Clone)]
pub struct IntakeContext {
    pub pool: PgPool,
    pub strategies: StrategyBook,
    pub mode: TradingMode,
    pub bus: EventBus,
    pub decisions: mpsc::Sender<DecisionJob>,
}

/// The answer to send back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Accepted { alert_id: Uuid, decision_id: i64 },
    Ignored { reason: IgnoreReason, decision_id: Option<i64> },
    Rejected(Problem),
}

/// Why a request is rejected: the receipt reason, the HTTP status and the words for the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rejection {
    reason: String,
    status: u16,
    code: &'static str,
    detail: String,
}

impl Rejection {
    fn new(reason: impl Into<String>, status: u16, code: &'static str, detail: impl Into<String>) -> Self {
        Self { reason: reason.into(), status, code, detail: detail.into() }
    }

    /// Unknown strategy and wrong secret get the same answer, so a guesser learns nothing (rule C.4); the receipt
    /// keeps which one it was.
    fn not_authorised(reason: &str) -> Self {
        Self::new(reason, 401, "signals.not_authorised", "The strategy or its secret code is not recognised.")
    }
}

/// The body as read by the receiver: its bytes, or the fact that it was over the size limit.
#[derive(Debug)]
pub enum Body {
    Read(axum::body::Bytes),
    TooLarge,
}

/// Handles one request whose database is up. An error means the records could not be written: nothing was
/// acknowledged and the caller answers 503.
pub async fn receive(ctx: &IntakeContext, arrival: &Arrival, request: Body) -> Result<Reply, sqlx::Error> {
    let read = match request {
        Body::Read(bytes) => body::read(&bytes, &ctx.strategies.secret_values()),
        Body::TooLarge => {
            let detail = format!("The body is larger than {MAX_BODY_BYTES} bytes.");
            let rejection = Rejection::new("body_too_large", 413, "signals.body_too_large", detail);
            return reject(ctx, arrival, rejection, &Claimed::default(), &body::too_large_body()).await;
        }
    };
    let checked = match check(&read, &ctx.strategies) {
        Ok(alert) => alert,
        Err(rejection) => return reject(ctx, arrival, rejection, &read.claimed, &read.stored).await,
    };

    match store::record_checked(&ctx.pool, &checked, &read, arrival, ctx.mode).await? {
        Checked::Accepted { row, alert_id, decision_id } => {
            tracing::info!(
                event = "alert.received",
                alert_id = %alert_id,
                decision_id,
                strategy = %checked.strategy,
                instrument = %checked.instrument,
                side = %checked.side,
                candle_time = %checked.candle_time,
                handled_us = row.handled_us,
                "Alert accepted"
            );
            ctx.bus.publish(EngineEvent::Receipt { row });
            let job = DecisionJob { alert_id, decision_id, trace_id: arrival.trace_id, received: arrival.started };
            if let Err(e) = ctx.decisions.try_send(job) {
                // The alert is stored; it waits without a decision. Restart recovery comes with the runs brief.
                tracing::error!(event = "decision.not_queued", decision_id, error = %e, "The decision worker cannot take the alert");
            }
            Ok(Reply::Accepted { alert_id, decision_id })
        }
        Checked::Ignored { row, reason } => {
            tracing::info!(
                event = if reason == IgnoreReason::Duplicate { "alert.duplicate" } else { "alert.older_candle" },
                reason = reason.as_str(),
                decision_id = row.decision_id,
                strategy = %checked.strategy,
                instrument = %checked.instrument,
                candle_time = %checked.candle_time,
                handled_us = row.handled_us,
                "Alert ignored"
            );
            let decision_id = row.decision_id;
            ctx.bus.publish(EngineEvent::Receipt { row });
            Ok(Reply::Ignored { reason, decision_id })
        }
    }
}

/// Checks the fields and the secret (rule C.5, constant-time comparison).
fn check(read: &ReadBody, strategies: &StrategyBook) -> Result<domain::alert::Alert, Rejection> {
    let Some(fields) = read.fields.clone() else {
        let detail = "The body must be a JSON object with strategy, instrument, side, candle_time and secret.";
        return Err(Rejection::new("invalid_json", 400, "signals.invalid_json", detail));
    };
    let (alert, secret) = check_alert(fields).map_err(|e| {
        let code =
            if e.reason_code().starts_with("missing_") { "signals.missing_field" } else { "signals.invalid_field" };
        Rejection::new(e.reason_code(), 400, code, format!("{}.", capitalised(&e.to_string())))
    })?;
    let strategy = strategies.find(&alert.strategy).ok_or_else(|| Rejection::not_authorised("unknown_strategy"))?;
    if !secret.matches(strategy.secret.expose()) {
        return Err(Rejection::not_authorised("wrong_secret"));
    }
    Ok(alert)
}

async fn reject(
    ctx: &IntakeContext,
    arrival: &Arrival,
    rejection: Rejection,
    claimed: &Claimed,
    stored_body: &str,
) -> Result<Reply, sqlx::Error> {
    let row = store::record_rejection(&ctx.pool, &rejection.reason, claimed, stored_body, arrival, ctx.mode).await?;
    tracing::warn!(
        event = "alert.rejected",
        reason = %rejection.reason,
        strategy = claimed.strategy.as_deref(),
        instrument = claimed.instrument.as_deref(),
        remote_addr = %arrival.remote_addr,
        handled_us = row.handled_us,
        "Alert rejected"
    );
    ctx.bus.publish(EngineEvent::Receipt { row });
    Ok(Reply::Rejected(Problem::new(rejection.status, rejection.code, rejection.detail, arrival.trace_id)))
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
