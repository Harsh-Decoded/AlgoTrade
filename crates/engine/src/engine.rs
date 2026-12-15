//! The running engine: the handle the desktop shell holds after a successful start.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::{Mutex, Notify, broadcast, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::audit::{self, Actor, AuditEntry};
use crate::clock::Clock;
use crate::dashboard::{self, DashboardSnapshot};
use crate::events::{EngineEvent, EventBus};
use crate::health::{DatabaseHealth, Health};
use crate::instruments::calendar::Calendar;
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::problem::Problem;
use crate::signals::receiver::ReceiverHandle;

/// How long shutdown waits for queued decisions.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// The "About this copy" details: what to copy when reporting a problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct About {
    pub version: String,
    pub commit: String,
    pub built_at: String,
    pub mode: TradingMode,
    /// Such as "PostgreSQL 18.7 on 127.0.0.1:54329".
    pub database: String,
    /// Such as "127.0.0.1:8443/hooks/tradingview".
    pub alert_receiver: String,
    pub settings_file: PathBuf,
    pub log_folder: PathBuf,
    pub log_file: PathBuf,
}

/// A started engine. Cheap to clone; every clone is the same engine.
#[derive(Debug, Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    pool: PgPool,
    mode: TradingMode,
    clock: Arc<dyn Clock>,
    bus: EventBus,
    health: watch::Receiver<DatabaseHealth>,
    wake_health: Arc<Notify>,
    about: About,
    calendar: Arc<Calendar>,
    running: Mutex<Option<Running>>,
}

/// The parts that stop at shutdown.
#[derive(Debug)]
pub(crate) struct Running {
    pub receiver: ReceiverHandle,
    pub decision_task: JoinHandle<()>,
    pub health_task: JoinHandle<()>,
    pub stop_health: watch::Sender<bool>,
}

/// Everything a started engine is made of; built by start-up.
#[derive(Debug)]
pub(crate) struct Parts {
    pub pool: PgPool,
    pub mode: TradingMode,
    pub clock: Arc<dyn Clock>,
    pub bus: EventBus,
    pub health: watch::Receiver<DatabaseHealth>,
    pub wake_health: Arc<Notify>,
    pub about: About,
    pub calendar: Arc<Calendar>,
    pub running: Running,
}

impl Engine {
    pub(crate) fn assemble(parts: Parts) -> Self {
        Self {
            inner: Arc::new(Inner {
                pool: parts.pool,
                mode: parts.mode,
                clock: parts.clock,
                bus: parts.bus,
                health: parts.health,
                wake_health: parts.wake_health,
                about: parts.about,
                calendar: parts.calendar,
                running: Mutex::new(Some(parts.running)),
            }),
        }
    }

    /// Events as they happen, for the window.
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.bus.subscribe()
    }

    pub fn health(&self) -> Health {
        Health::new(self.inner.health.borrow().clone(), self.inner.about.alert_receiver.clone())
    }

    pub fn about(&self) -> About {
        self.inner.about.clone()
    }

    pub fn mode(&self) -> TradingMode {
        self.inner.mode
    }

    /// The trading calendar the engine runs on (brief ALG-5, rules C1-C5).
    pub fn calendar(&self) -> &Calendar {
        &self.inner.calendar
    }

    /// Checks the database at once instead of at the next 5-second tick ("Retry now" on the banner).
    pub fn check_database_now(&self) {
        self.inner.wake_health.notify_one();
    }

    /// The Dashboard's data. Fails with a problem (code `dashboard.unavailable`) while the database is down.
    pub async fn dashboard(&self) -> Result<DashboardSnapshot, Problem> {
        dashboard::snapshot(&self.inner.pool, self.inner.clock.now(), self.health()).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "dashboard.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the Dashboard data");
            if db::is_connection_error(&e) {
                self.check_database_now();
            }
            Problem::new(503, "dashboard.unavailable", format!("Could not read the Dashboard data: {}.", db::describe(&e)), trace_id)
        })
    }

    /// Stops in order: no new alerts, queued decisions finished, `app.stop` audited, connections closed (standard
    /// 9.8). Calling it again does nothing.
    pub async fn shutdown(&self) {
        let Some(running) = self.inner.running.lock().await.take() else {
            return;
        };
        running.receiver.stop().await;
        // The receiver held the last sender of the decision queue, so the worker ends once the queue is empty.
        if tokio::time::timeout(DRAIN_TIMEOUT, running.decision_task).await.is_err() {
            tracing::warn!(event = "decision.drain_timeout", "Decisions still queued after 5 s were left undecided");
        }
        let trace_id = Uuid::new_v4();
        let entry = AuditEntry {
            at: self.inner.clock.now(),
            actor: Actor::System,
            event: "app.stop",
            mode: self.inner.mode,
            alert_id: None,
            decision_id: None,
            trace_id,
            details: json!({ "version": self.inner.about.version }),
        };
        let audited = match self.inner.pool.acquire().await {
            Ok(mut conn) => audit::record(&mut conn, &entry).await,
            Err(e) => Err(e),
        };
        if let Err(e) = audited {
            tracing::error!(event = "audit.write_failed", trace_id = %trace_id.simple(), error = %e, "Could not audit the stop");
        }
        let _ = running.stop_health.send(true);
        let _ = running.health_task.await;
        self.inner.pool.close().await;
        tracing::info!(event = "app.stop", trace_id = %trace_id.simple(), "Stopped");
    }
}
