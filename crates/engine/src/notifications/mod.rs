//! Alerts to the person using the app (decision 0011; brief ALG-8c rules B1 to B3 and F3; addendum E). The engine's
//! services raise them as [`EngineEvent::Notice`] events, which the window shows as pop-ups and the desktop shell sends
//! to the desktop. This module keeps each one in the database as it is raised, following the same events without
//! holding anything up ([`keeper`]), reads them back for the bell and the Alerts tab ([`store`]), and raises the test
//! alert of Settings. Nothing here changes when or how the app trades or alerts.

pub mod keeper;
pub mod store;

use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::{Mutex, broadcast, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub use store::{AlertCounts, AlertsPage, AlertsQuery, BellSummary, KeptAlert};

use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::problem::Problem;

/// Rule F3 (PICK 72): the test alert comes this long after "Try an alert", time to put another window in front.
pub const TEST_ALERT_DELAY: SignedDuration = SignedDuration::from_secs(5);
/// The test alert's words (the approved Settings preview).
pub const TEST_ALERT_TITLE: &str = "Test alert";
pub const TEST_ALERT_TEXT: &str =
    "This is how an alert reaches you: a pop-up here, the bell, and the desktop while this window is not in front.";

/// What the alert keeper and the reads need.
#[derive(Debug, Clone)]
pub struct NotificationsDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub bus: EventBus,
    pub mode: TradingMode,
}

/// The kept alerts and the test alert. Cheap to clone; every clone is the same.
#[derive(Debug, Clone)]
pub struct Notifications {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    deps: NotificationsDeps,
    stop: watch::Sender<bool>,
    /// When the asked-for test alert comes; `None` when none is on its way (one at a time).
    test_due: Mutex<Option<Timestamp>>,
}

/// "Try an alert": when the test alert comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TestAlert {
    pub comes_at: Timestamp,
}

impl Notifications {
    /// Starts keeping alerts. `events` was subscribed as soon as the event bus was made, so the alerts raised while
    /// the engine started are kept too.
    pub fn start(deps: NotificationsDeps, events: broadcast::Receiver<EngineEvent>) -> (Self, JoinHandle<()>) {
        let (stop, stopped) = watch::channel(false);
        let task =
            keeper::Keeper { pool: deps.pool.clone(), bus: deps.bus.clone(), mode: deps.mode, events, stopped }.spawn();
        (Self { inner: Arc::new(Inner { deps, stop, test_due: Mutex::new(None) }) }, task)
    }

    /// Keeps what is already raised, then stops (shutdown, after every service that raises alerts has stopped).
    pub fn stop(&self) {
        let _ = self.inner.stop.send(true);
    }

    /// The bell (rule B2, PICK 62): the newest alerts and how many came after `seen_through`, the newest alert this
    /// PC has shown in the bell's list.
    pub async fn bell(&self, seen_through: Option<i64>) -> Result<BellSummary, Problem> {
        let started = Instant::now();
        let bell = store::bell(&self.inner.deps.pool, seen_through).await.map_err(|e| unreadable(&e))?;
        log_read("bell", started, bell.newest.len());
        Ok(bell)
    }

    /// The Alerts tab (rule B3, PICK 63).
    pub async fn alerts(&self, query: &AlertsQuery) -> Result<AlertsPage, Problem> {
        let started = Instant::now();
        let page = store::page(&self.inner.deps.pool, query).await.map_err(|e| unreadable(&e))?;
        log_read("alerts", started, page.rows.len());
        Ok(page)
    }

    /// "Try an alert" (rule F3, PICK 72): a test alert, a warning, raised [`TEST_ALERT_DELAY`] from now and kept
    /// marked as a test. Asked again while one is on its way, it answers when that one comes.
    pub async fn try_alert(&self) -> TestAlert {
        let mut due = self.inner.test_due.lock().await;
        if let Some(comes_at) = *due {
            return TestAlert { comes_at };
        }
        let now = self.inner.deps.clock.now();
        let comes_at = now.checked_add(TEST_ALERT_DELAY).unwrap_or(now);
        *due = Some(comes_at);
        let trace_id = Uuid::new_v4();
        tracing::info!(event = "notice.test_asked", trace_id = %trace_id.simple(), comes_at = %comes_at, "Test alert asked for");
        let notifications = self.clone();
        // Ends by itself once the alert is raised, at most the delay later (standard 5.25).
        tokio::spawn(async move { notifications.raise_test(comes_at, trace_id).await });
        TestAlert { comes_at }
    }

    async fn raise_test(&self, comes_at: Timestamp, trace_id: Uuid) {
        let deps = &self.inner.deps;
        // The engine's clock decides when, so tests move it; the wait never outlasts the delay on the real clock.
        let delay = Duration::try_from(TEST_ALERT_DELAY).unwrap_or_default();
        let _ = tokio::time::timeout(delay, deps.clock.sleep_until(comes_at)).await;
        *self.inner.test_due.lock().await = None;
        let at = deps.clock.now();
        tracing::info!(event = "notice.test_raised", trace_id = %trace_id.simple(), "Test alert raised");
        deps.bus.publish(EngineEvent::TestNotice {
            title: TEST_ALERT_TITLE.to_owned(),
            text: TEST_ALERT_TEXT.to_owned(),
            at,
        });
    }
}

fn log_read(read: &'static str, started: Instant, rows: usize) {
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::debug!(event = "alerts.read", read, rows, duration_ms, "Alerts read");
}

fn unreadable(e: &sqlx::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "alerts.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the kept alerts");
    Problem::new(503, "alerts.unavailable", format!("Could not read the alerts: {}.", db::describe(e)), trace_id)
}
