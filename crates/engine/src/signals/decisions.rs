//! The decision worker: decides for each accepted alert after the receiver has replied (decision 0012). The alert's
//! message goes to the strategy runs (brief ALG-8 B1): each run of its strategy on its instrument decides on its own,
//! and the alert's own decision sums them up (B8). It is stored with its audit row and the UI is told. Alerts are
//! decided one at a time, in the order they were accepted.
//!
//! The runs start after the alert receiver (they need Market Data and the client accounts), so the worker decides
//! nothing until they have started: no message is acted on before each run's record is matched with the paper ledger
//! (rule G1). It then decides the messages the app stopped before deciding (rule B7, K-2), then its queue.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::alert::on_time_until;
use domain::decision::{Decision, NoActionReason, sum_up, sum_up_stored};
use jiff::Timestamp;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::Instrument;

use super::store;
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::platform::config::TradingMode;
use crate::runs::store::{self as runs_store, StoredMessage};
use crate::runs::{MessageFacts, Runs};

/// How many accepted alerts may wait for a decision.
pub const QUEUE_CAPACITY: usize = 1024;
/// Attempts to store one decision before giving up (standard 9.5); the write is idempotent, so retrying is safe.
const ATTEMPTS: u32 = 3;
const FIRST_BACKOFF: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub struct DecisionWorker {
    pub pool: PgPool,
    pub bus: EventBus,
    pub clock: Arc<dyn Clock>,
    pub mode: TradingMode,
}

/// The running worker, as the engine keeps it for shutdown.
#[derive(Debug)]
pub struct DecisionTask {
    close: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl DecisionTask {
    /// Closes the queue (the receivers have stopped, so nothing more is accepted) and waits at most `wait` for what
    /// it holds to be decided (standard 9.8). `false` when the wait ran out: the rest is decided at the next start-up
    /// (rule B7).
    pub async fn drain(self, wait: Duration) -> bool {
        let _ = self.close.send(());
        tokio::time::timeout(wait, self.task).await.is_ok()
    }
}

impl DecisionWorker {
    /// Starts the worker; `runs` gives it the strategy runs once they have started. If they never start (start-up
    /// failed), queued messages are left without a decision for the next start-up (rule B7). The worker stops once
    /// its queue is closed ([`DecisionTask::drain`], or the task's handle dropped) and empty, so shutting down never
    /// loses a queued alert. Closing does not wait for every sender to go: the alert address keeps a copy of the
    /// receiver's state, and so a sender, for as long as the engine lives.
    pub fn spawn(self, runs: oneshot::Receiver<Runs>) -> (mpsc::Sender<MessageFacts>, DecisionTask) {
        // Every message accepted from now on comes through the queue; older ones without a decision are recovered.
        let started_at = self.clock.now();
        let (sender, mut queue) = mpsc::channel::<MessageFacts>(QUEUE_CAPACITY);
        let (close, mut closing) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let runs = runs.await.ok();
            match &runs {
                Some(runs) => self.recover(runs, started_at).await,
                None => tracing::warn!(
                    event = "decision.runs_missing",
                    "The strategy runs did not start; accepted messages wait without a decision"
                ),
            }
            let mut open = true;
            loop {
                let message = tokio::select! {
                    message = queue.recv() => message,
                    _ = &mut closing, if open => {
                        // Messages already queued are still received, then `recv` ends the loop.
                        queue.close();
                        open = false;
                        continue;
                    }
                };
                let Some(message) = message else { break };
                let span = message_span(&message);
                match &runs {
                    Some(runs) => self.decide(runs, message).instrument(span).await,
                    None => span.in_scope(|| {
                        tracing::warn!(event = "decision.left_undecided", "No strategy runs to decide this message");
                    }),
                }
            }
        });
        (sender, DecisionTask { close, task })
    }

    /// Rule B1: the runs' decisions on the message, summed up (B8). A message the runs did not answer waits without a
    /// decision; the next start-up sums it up from the runs' stored decisions.
    async fn decide(&self, runs: &Runs, message: MessageFacts) {
        let Some(decisions) = runs.decide(message.clone()).await else {
            tracing::error!(
                event = "decision.runs_silent",
                "The strategy runs did not answer; the message waits without a decision until the next start-up"
            );
            return;
        };
        self.record(&message, sum_up(&decisions)).await;
    }

    /// Rule B7 (K-2): the messages received before `before` that the app stopped before deciding, oldest first.
    async fn recover(&self, runs: &Runs, before: Timestamp) {
        let messages = match runs_store::undecided_messages(&self.pool, before).await {
            Ok(messages) => messages,
            Err(e) => {
                tracing::error!(
                    event = "decision.recovery_failed",
                    error = %e,
                    "Could not read the messages left without a decision; they wait until the next start-up"
                );
                return;
            }
        };
        if !messages.is_empty() {
            tracing::info!(
                event = "decision.recovering",
                messages = messages.len(),
                "Deciding messages left by a stop"
            );
        }
        for stored in &messages {
            let message = recovered_facts(stored, self.clock.now());
            let span = message_span(&message);
            async {
                match self.recovered_decision(&message).await {
                    Ok(Some(decision)) => self.record(&message, decision).await,
                    Ok(None) => self.decide(runs, message).await,
                    Err(e) => tracing::error!(
                        event = "decision.recovery_failed",
                        error = %e,
                        "Could not check the message left without a decision; it waits until the next start-up"
                    ),
                }
            }
            .instrument(span)
            .await;
        }
    }

    /// Rule B7: what a message left by a stop ends with without asking the runs, or `None` when the runs decide it now
    /// (it is still its strategy and instrument's newest and still on time, ALG-7 C7). A message some runs decided
    /// before the stop is summed up from their stored decisions, so nothing is traded on it twice.
    async fn recovered_decision(&self, message: &MessageFacts) -> Result<Option<Decision>, sqlx::Error> {
        let stored = runs_store::run_decisions_on(&self.pool, message.decision_id).await?;
        if !stored.is_empty() {
            let rows: Vec<(&str, &str)> =
                stored.iter().map(|(action, reason)| (action.as_str(), reason.as_str())).collect();
            return Ok(Some(sum_up_stored(&rows)));
        }
        let newest = !runs_store::has_newer_message(&self.pool, message.alert_row_id, message.candle_time).await?;
        let on_time = runs_store::strategy_candle(&self.pool, message.alert_row_id)
            .await?
            .is_some_and(|candle| self.clock.now() <= on_time_until(message.candle_time, candle));
        if newest && on_time {
            return Ok(None);
        }
        tracing::info!(event = "decision.not_decided_in_time", newest, on_time, "Nothing is traded on the message");
        Ok(Some(Decision::NoAction(NoActionReason::NotDecidedInTime)))
    }

    /// Stores the alert's decision with its audit row and tells the UI.
    async fn record(&self, message: &MessageFacts, decision: Decision) {
        let mut backoff = FIRST_BACKOFF;
        for attempt in 1..=ATTEMPTS {
            let decided_at = self.clock.now();
            let latency_us = i64::try_from(message.received.elapsed().as_micros()).unwrap_or(i64::MAX);
            match store::record_decision(&self.pool, message, decision, decided_at, latency_us, self.mode).await {
                Ok(Some(summary)) => {
                    tracing::info!(
                        event = "decision.recorded",
                        action = decision.action(),
                        reason = decision.reason(),
                        latency_us,
                        "Decision recorded"
                    );
                    self.bus.publish(EngineEvent::Decision { decision_id: message.decision_id, decision: summary });
                    return;
                }
                Ok(None) => {
                    tracing::debug!(event = "decision.exists", "This alert already has a decision");
                    return;
                }
                Err(e) if attempt < ATTEMPTS => {
                    tracing::warn!(event = "decision.retry", attempt, error = %e, "Could not store the decision; trying again");
                    tokio::time::sleep(backoff).await;
                    backoff *= 2;
                }
                Err(e) => {
                    tracing::error!(event = "decision.failed", attempts = ATTEMPTS, error = %e, "Could not store the decision; the alert waits without one");
                }
            }
        }
    }
}

fn message_span(message: &MessageFacts) -> tracing::Span {
    tracing::info_span!(
        "decision",
        trace_id = %message.trace_id.simple(),
        decision_id = message.decision_id,
        alert_id = %message.alert_id
    )
}

/// A stored message as the runs take it. Its arrival is placed back on the monotonic clock by the time since it was
/// received, so each decision's latency counts from the message's arrival, the stop included.
fn recovered_facts(stored: &StoredMessage, now: Timestamp) -> MessageFacts {
    let waited = Duration::try_from(now.duration_since(stored.received_at)).unwrap_or_default();
    MessageFacts {
        alert_id: stored.alert_id,
        decision_id: stored.decision_id,
        trace_id: stored.trace_id,
        alert_row_id: stored.alert_row_id,
        side: stored.side,
        side_since: stored.side_since,
        side_since_price: stored.side_since_price,
        candle_time: stored.candle_time,
        received_at: stored.received_at,
        received: Instant::now().checked_sub(waited).unwrap_or_else(Instant::now),
    }
}
