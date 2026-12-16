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

use domain::instruments::InstrumentKey;

use crate::accounts::view::BrokerView;
use crate::accounts::{self, Accounts, SessionLogRow};
use crate::alert_address::AlertAddress;
use crate::audit::read::{AuditPage, AuditQuery};
use crate::audit::{self, Actor, AuditEntry};
use crate::clock::Clock;
use crate::dashboard::{self, DashboardSnapshot};
use crate::events::{EngineEvent, EventBus};
use crate::health::{DatabaseHealth, Health};
use crate::instruments::calendar::Calendar;
use crate::instruments::screen::{self, InstrumentDetails, InstrumentsView, ScreenInput};
use crate::market_data::records::{self, LogRow};
use crate::market_data::{MarketData, Published};
use crate::notifications::Notifications;
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::platform::logfile::read::{self as log_read, LivePage, LiveQuery, LogPage, LogQuery};
use crate::platform::logging;
use crate::platform::own_database::OwnDatabase;
use crate::problem::Problem;
use crate::runs::Runs;
use crate::signals::decisions::DecisionTask;
use crate::signals::received::{self, ReceivedDetail, ReceivedPage, ReceivedQuery};
use crate::signals::receiver::ReceiverHandle;
use crate::strategies::Strategies;

/// How long shutdown waits for queued decisions.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// The most connection log lines a screen gets.
const LOG_ROWS: i64 = 500;

/// The "About this copy" details: what to copy when reporting a problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct About {
    pub version: String,
    pub commit: String,
    pub built_at: String,
    pub mode: TradingMode,
    /// Such as "PostgreSQL 18.7 on 127.0.0.1:54329".
    pub database: String,
    /// Such as "127.0.0.1:8442/hooks/tradingview".
    pub alert_receiver: String,
    pub settings_file: PathBuf,
    pub log_folder: PathBuf,
    pub log_file: PathBuf,
    /// The level in use, from the settings file, read at start-up (brief ALG-8c rule F4).
    pub log_level: &'static str,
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
    market_data: MarketData,
    accounts: Accounts,
    strategies: Strategies,
    alert_address: AlertAddress,
    runs: Runs,
    notifications: Notifications,
    /// The app's own database (an installed copy), stopped last at shutdown (brief ALG-10 rule C6).
    own_database: Option<OwnDatabase>,
    running: Mutex<Option<Running>>,
}

/// The parts that stop at shutdown.
#[derive(Debug)]
pub(crate) struct Running {
    pub receiver: ReceiverHandle,
    pub decisions: DecisionTask,
    pub health_task: JoinHandle<()>,
    pub stop_health: watch::Sender<bool>,
    pub market_data_task: JoinHandle<()>,
    pub accounts_task: JoinHandle<()>,
    pub runs_task: JoinHandle<()>,
    pub notices_task: JoinHandle<()>,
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
    pub market_data: MarketData,
    pub accounts: Accounts,
    pub strategies: Strategies,
    pub alert_address: AlertAddress,
    pub runs: Runs,
    pub notifications: Notifications,
    pub own_database: Option<OwnDatabase>,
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
                market_data: parts.market_data,
                accounts: parts.accounts,
                strategies: parts.strategies,
                alert_address: parts.alert_address,
                runs: parts.runs,
                notifications: parts.notifications,
                own_database: parts.own_database,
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

    /// The Market Data connection, the day's list and the picked instruments (brief ALG-5 part 5b).
    pub fn market_data(&self) -> &MarketData {
        &self.inner.market_data
    }

    /// The client accounts, their daily broker login and sessions (brief ALG-6 part 6a).
    pub fn accounts(&self) -> &Accounts {
        &self.inner.accounts
    }

    /// The strategies, their alert rows and script copies (brief ALG-7 part 7a).
    pub fn strategies(&self) -> &Strategies {
        &self.inner.strategies
    }

    /// The alert address on the owner's domain, its certificate and the allowed senders (brief ALG-7 part 7b).
    pub fn alert_address(&self) -> &AlertAddress {
        &self.inner.alert_address
    }

    /// The strategy runs on paper, the paper ledgers and the Stop new orders switch (brief ALG-8 part 8a).
    pub fn runs(&self) -> &Runs {
        &self.inner.runs
    }

    /// The kept alerts, the bell and the test alert (brief ALG-8c rules B1 to B3, F3).
    pub fn notifications(&self) -> &Notifications {
        &self.inner.notifications
    }

    /// The records screens' reads: Orders, Trades, Trade history and the roll log (brief ALG-8b).
    pub fn reporting(&self) -> crate::reporting::Reporting {
        crate::reporting::Reporting::new(
            self.inner.pool.clone(),
            Arc::clone(&self.inner.clock),
            Arc::clone(&self.inner.calendar),
            self.inner.runs.clone(),
        )
    }

    /// The time on the engine's clock.
    pub fn now(&self) -> jiff::Timestamp {
        self.inner.clock.now()
    }

    /// The Instruments screen (brief ALG-5 part 5b). Asks for fresh spot prices in the background, at most once a
    /// minute.
    pub fn instruments(&self) -> InstrumentsView {
        let market_data = &self.inner.market_data;
        market_data.refresh_spots();
        let published = market_data.published();
        screen::instruments_view(&self.screen_input(&published))
    }

    /// One instrument's details panel; a problem (code `instruments.not_listed`) when today's list does not hold it.
    pub fn instrument_details(&self, key: &InstrumentKey) -> Result<InstrumentDetails, Problem> {
        let published = self.inner.market_data.published();
        screen::instrument_details(&self.screen_input(&published), key).ok_or_else(|| {
            Problem::new(
                404,
                "instruments.not_listed",
                format!("{key} is not in today's instrument list."),
                Uuid::new_v4(),
            )
        })
    }

    fn screen_input<'a>(&'a self, published: &'a Published) -> ScreenInput<'a> {
        ScreenInput {
            published,
            prices: self.inner.market_data.prices(),
            calendar: &self.inner.calendar,
            now: self.inner.clock.now(),
        }
    }

    /// The Market Data connection log since the start of the market day (midnight IST), newest first.
    pub async fn market_data_log(&self) -> Result<Vec<LogRow>, Problem> {
        let since = crate::clock::start_of_market_day(self.inner.clock.now());
        records::read_log(&self.inner.pool, since, LOG_ROWS).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "market_data.log_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the connection log");
            Problem::new(503, "market_data.log_unavailable", format!("Could not read the connection log: {}.", db::describe(&e)), trace_id)
        })
    }

    /// Today's broker session log (brief ALG-6 rule C6) for every account, newest first.
    pub async fn accounts_log(&self) -> Result<Vec<SessionLogRow>, Problem> {
        let since = crate::clock::start_of_market_day(self.inner.clock.now());
        accounts::records::read_log(&self.inner.pool, since, LOG_ROWS).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "client_account.log_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the session log");
            Problem::new(503, "accounts.log_unavailable", format!("Could not read the session log: {}.", db::describe(&e)), trace_id)
        })
    }

    /// The Interactive API screen's view of one account (brief ALG-6 part 6b, rules C1-C5): its last session check,
    /// margin, order book and positions at the broker, each contract named from the day's instrument list. Reading
    /// only: the screen keeps the reads going with [`Accounts::keep_reading`].
    pub fn broker_view(&self, account_id: Uuid) -> Result<BrokerView, Problem> {
        let snapshot = self.inner.accounts.reads(account_id).ok_or_else(|| {
            Problem::new(404, "accounts.not_found", "That client account does not exist.", Uuid::new_v4())
        })?;
        let published = self.inner.market_data.published();
        let contracts = published.list.as_deref().map(crate::instruments::daily::DayList::contracts);
        Ok(accounts::view::broker_view(account_id, &snapshot, contracts))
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

    /// The TradingView alerts screen's Received tab: today's messages that pass the filter and the search.
    pub async fn received(&self, query: &ReceivedQuery) -> Result<ReceivedPage, Problem> {
        received::page(&self.inner.pool, self.inner.clock.now(), query).await.map_err(|e| self.received_unavailable(&e))
    }

    /// One received message with the checks it went through.
    pub async fn received_detail(&self, receipt_id: Uuid) -> Result<ReceivedDetail, Problem> {
        match received::detail(&self.inner.pool, receipt_id).await {
            Ok(Some(detail)) => Ok(detail),
            Ok(None) => {
                let detail = "That message is not in the records.";
                Err(Problem::new(404, "received.not_found", detail, Uuid::new_v4()))
            }
            Err(e) => Err(self.received_unavailable(&e)),
        }
    }

    /// The Audit log tab (brief ALG-8c rule E1): one IST day (today when none is asked) or all days.
    pub async fn audit_log(&self, query: &AuditQuery) -> Result<AuditPage, Problem> {
        let started = std::time::Instant::now();
        let (day, range) = if query.all_days {
            (None, None)
        } else {
            let day = query.day.unwrap_or_else(|| accounts::words::ist_date(self.inner.clock.now()));
            (Some(day), Some(crate::reporting::day_bounds(day, day)))
        };
        let page = audit::read::page(&self.inner.pool, query, day, range).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "audit.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the audit log");
            Problem::new(503, "audit.unavailable", format!("Could not read the audit log: {}.", db::describe(&e)), trace_id)
        })?;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::debug!(event = "audit.read", rows = page.rows.len(), duration_ms, "Audit log read");
        Ok(page)
    }

    /// The App log tab (brief ALG-8c rule D1): a page of one day's log file, read from its end.
    pub async fn app_log(&self, query: LogQuery) -> Result<LogPage, Problem> {
        let started = std::time::Instant::now();
        let folder = self.log_folder();
        let page = tokio::task::spawn_blocking(move || log_read::page(&folder, &query))
            .await
            .map_err(|e| log_unreadable(&std::io::Error::other(e)))?
            .map_err(|e| log_unreadable(&e))?;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::debug!(event = "app_log.read", lines = page.lines.len(), duration_ms, "App log read");
        Ok(page)
    }

    /// The Live log (brief ALG-8c rule D2): the lines written since the drawer last looked. Asked every second while
    /// the drawer is open, so its own reads are logged at TRACE: at DEBUG they would fill the log it shows.
    pub async fn live_log(&self, query: LiveQuery) -> Result<LivePage, Problem> {
        let started = std::time::Instant::now();
        let folder = self.log_folder();
        let page = tokio::task::spawn_blocking(move || log_read::live(&folder, &query))
            .await
            .map_err(|e| log_unreadable(&std::io::Error::other(e)))?
            .map_err(|e| log_unreadable(&e))?;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::trace!(event = "live_log.read", lines = page.lines.len(), duration_ms, "Live log read");
        Ok(page)
    }

    /// Where the app log is written.
    fn log_folder(&self) -> PathBuf {
        logging::folder().unwrap_or_else(|| self.inner.about.log_folder.clone())
    }

    fn received_unavailable(&self, e: &sqlx::Error) -> Problem {
        let trace_id = Uuid::new_v4();
        tracing::warn!(event = "received.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the received alerts");
        if db::is_connection_error(e) {
            self.check_database_now();
        }
        Problem::new(
            503,
            "received.unavailable",
            format!("Could not read the received alerts: {}.", db::describe(e)),
            trace_id,
        )
    }

    /// Stops in order: no new alerts, queued decisions finished, the strategy runs saved, the last alerts kept,
    /// `app.stop` audited, connections closed (standard 9.8). Calling it again does nothing.
    pub async fn shutdown(&self) {
        let Some(running) = self.inner.running.lock().await.take() else {
            return;
        };
        running.receiver.stop().await;
        // The internet listener holds the decision queue too (brief ALG-7 part 7b).
        self.inner.alert_address.stop().await;
        // Nothing more can be accepted, so the decision queue closes and the worker ends once it is empty. The runs
        // decide the queued messages, so they stop after it; they read prices and sessions, so before those.
        if !running.decisions.drain(DRAIN_TIMEOUT).await {
            tracing::warn!(event = "decision.drain_timeout", "Decisions still queued after 5 s were left undecided");
        }
        self.inner.runs.stop().await;
        let mut runs_task = running.runs_task;
        if tokio::time::timeout(DRAIN_TIMEOUT, &mut runs_task).await.is_err() {
            runs_task.abort();
        }
        self.inner.market_data.stop().await;
        let mut market_data_task = running.market_data_task;
        if tokio::time::timeout(DRAIN_TIMEOUT, &mut market_data_task).await.is_err() {
            market_data_task.abort();
        }
        self.inner.accounts.stop().await;
        let mut accounts_task = running.accounts_task;
        if tokio::time::timeout(DRAIN_TIMEOUT, &mut accounts_task).await.is_err() {
            accounts_task.abort();
        }
        // Every service that raises alerts has stopped: the alerts they raised while stopping are kept now.
        self.inner.notifications.stop();
        let mut notices_task = running.notices_task;
        if tokio::time::timeout(DRAIN_TIMEOUT, &mut notices_task).await.is_err() {
            notices_task.abort();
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
        // Brief ALG-10 rule C6: Quit stops the app's own database once nothing uses it.
        if let Some(own_database) = &self.inner.own_database {
            own_database.stop().await;
        }
        tracing::info!(event = "app.stop", trace_id = %trace_id.simple(), "Stopped");
    }
}

fn log_unreadable(e: &std::io::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "app_log.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the app log");
    Problem::new(503, "app_log.unavailable", format!("Could not read the app log: {e}."), trace_id)
}
