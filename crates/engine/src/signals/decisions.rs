//! The decision worker: decides for each accepted alert after the receiver has replied (decision 0012), stores the
//! decision with its audit row, and tells the UI. Alerts are decided one at a time, in the order they were accepted.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::decision::decide_without_runs;
use sqlx::PgPool;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::Instrument;
use uuid::Uuid;

use super::store;
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::platform::config::TradingMode;

/// How many accepted alerts may wait for a decision.
pub const QUEUE_CAPACITY: usize = 1024;
/// Attempts to store one decision before giving up (standard 9.5); the write is idempotent, so retrying is safe.
const ATTEMPTS: u32 = 3;
const FIRST_BACKOFF: Duration = Duration::from_millis(200);

/// An accepted alert waiting for its decision.
#[derive(Debug, Clone)]
pub struct DecisionJob {
    pub alert_id: Uuid,
    pub decision_id: i64,
    pub trace_id: Uuid,
    /// When the alert arrived, for the decision latency.
    pub received: Instant,
}

#[derive(Debug)]
pub struct DecisionWorker {
    pub pool: PgPool,
    pub bus: EventBus,
    pub clock: Arc<dyn Clock>,
    pub mode: TradingMode,
}

impl DecisionWorker {
    /// Starts the worker. It stops once every sender is dropped and the queue is empty, so shutting down never loses a
    /// queued alert.
    pub fn spawn(self) -> (mpsc::Sender<DecisionJob>, JoinHandle<()>) {
        let (sender, mut queue) = mpsc::channel::<DecisionJob>(QUEUE_CAPACITY);
        let task = tokio::spawn(async move {
            while let Some(job) = queue.recv().await {
                let span = tracing::info_span!(
                    "decision",
                    trace_id = %job.trace_id.simple(),
                    decision_id = job.decision_id,
                    alert_id = %job.alert_id
                );
                self.decide(job).instrument(span).await;
            }
        });
        (sender, task)
    }

    async fn decide(&self, job: DecisionJob) {
        // No strategy runs exist in this version, so there is nothing to match (plan page 8 arrives with runs).
        let decision = decide_without_runs();
        let mut backoff = FIRST_BACKOFF;
        for attempt in 1..=ATTEMPTS {
            let decided_at = self.clock.now();
            let latency_us = i64::try_from(job.received.elapsed().as_micros()).unwrap_or(i64::MAX);
            match store::record_decision(&self.pool, &job, decision, decided_at, latency_us, self.mode).await {
                Ok(Some(summary)) => {
                    tracing::info!(
                        event = "decision.recorded",
                        action = decision.action(),
                        reason = decision.reason(),
                        latency_us,
                        "No action: no strategy runs yet"
                    );
                    self.bus.publish(EngineEvent::Decision { decision_id: job.decision_id, decision: summary });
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
