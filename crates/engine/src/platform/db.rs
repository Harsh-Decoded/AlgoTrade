//! The PostgreSQL pool, the server version check, migrations (standard 11.1) and the health monitor that drives the
//! Database light and the receiver's refusal while the database is down (decision 0023, picks 2 and 7).

use std::sync::Arc;
use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection, PgPool};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use super::config::{DatabaseSettings, Secret};
use super::own_database::OwnDatabase;
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::health::{DatabaseHealth, Health, RECHECK_INTERVAL};

/// PostgreSQL 18 or later (decision 0008), as `server_version_num`.
pub const MIN_SERVER_VERSION_NUM: i32 = 180_000;
/// How long one health question may take before the database counts as down.
const PING_TIMEOUT: Duration = Duration::from_secs(2);
/// How long work waits for a free connection before giving up (standard 9.4).
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest time one statement may run on the server.
const STATEMENT_TIMEOUT: &str = "5s";
const MAX_CONNECTIONS: u32 = 8;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// The server the engine is connected to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    pub version: String,
    pub address: String,
}

impl ServerInfo {
    /// Such as "PostgreSQL 18.7 on 127.0.0.1:54329".
    pub fn describe(&self) -> String {
        format!("PostgreSQL {} on {}", self.version, self.address)
    }
}

/// Why the database cannot be used. Shown on the start-up check screen, so the words are for the person.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("Not reachable at {address}: {problem}. Check that the database is running, then press Retry.")]
    Unreachable { address: String, problem: String },
    #[error("The database at {address} refused user \"{user}\": {problem}. Check the user and its password.")]
    Refused { address: String, user: String, problem: String },
    #[error("PostgreSQL 18 or later is needed; the server at {address} runs {version}.")]
    TooOld { address: String, version: String },
    #[error("Could not bring the database tables up to date: {0}.")]
    Migrate(String),
}

/// How the engine connects; also used by the health monitor to find out why the database stopped answering.
pub fn connect_options(settings: &DatabaseSettings, password: &Secret) -> PgConnectOptions {
    PgConnectOptions::new()
        .host(&settings.host)
        .port(settings.port)
        .database(&settings.name)
        .username(&settings.user)
        .password(password.expose())
        .application_name("engine")
        .options([("statement_timeout", STATEMENT_TIMEOUT)])
}

/// Checks the server with one direct connection (so a failure carries its real cause, such as "connection
/// refused"), then opens the pool.
pub async fn connect(settings: &DatabaseSettings, password: &Secret) -> Result<(PgPool, ServerInfo), DbError> {
    let address = settings.address();
    let options = connect_options(settings, password);
    let mut first = match tokio::time::timeout(settings.connect_timeout, options.connect()).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => return Err(classify(&e, settings)),
        Err(_) => {
            let problem = format!("no answer within {} s", settings.connect_timeout.as_secs());
            return Err(DbError::Unreachable { address, problem });
        }
    };
    let (version_num, version): (i32, String) =
        sqlx::query_as("SELECT current_setting('server_version_num')::int, current_setting('server_version')")
            .fetch_one(&mut first)
            .await
            .map_err(|e| classify(&e, settings))?;
    let _ = first.close().await;
    if version_num < MIN_SERVER_VERSION_NUM {
        return Err(DbError::TooOld { address, version });
    }
    let pool = PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_lazy_with(options);
    Ok((pool, ServerInfo { version, address }))
}

/// Why a new connection fails right now, in plain words; `None` when it succeeds.
async fn probe(options: &PgConnectOptions) -> Option<String> {
    match tokio::time::timeout(PING_TIMEOUT, options.connect()).await {
        Ok(Ok(conn)) => {
            let _ = conn.close().await;
            None
        }
        Ok(Err(e)) => Some(describe(&e)),
        Err(_) => Some(format!("no answer within {} s", PING_TIMEOUT.as_secs())),
    }
}

/// Applies the embedded migrations in order (standard 11.1). Each runs once; a changed migration is refused.
pub async fn migrate(pool: &PgPool) -> Result<(), DbError> {
    MIGRATOR.run(pool).await.map_err(|e| DbError::Migrate(e.to_string()))
}

fn classify(error: &sqlx::Error, settings: &DatabaseSettings) -> DbError {
    let address = settings.address();
    match error.as_database_error().and_then(|e| e.code()).as_deref() {
        // invalid_password, invalid_authorization_specification
        Some("28P01" | "28000") => DbError::Refused { address, user: settings.user.clone(), problem: describe(error) },
        _ => DbError::Unreachable { address, problem: describe(error) },
    }
}

/// A database error in plain words, without internals (standard 9.10).
pub fn describe(error: &sqlx::Error) -> String {
    match error {
        sqlx::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => "connection refused".to_owned(),
        sqlx::Error::Io(e) => e.to_string(),
        sqlx::Error::PoolTimedOut => "no free connection within 2 s".to_owned(),
        sqlx::Error::Database(e) if e.code().as_deref() == Some("3D000") => "the database does not exist".to_owned(),
        sqlx::Error::Database(e) => e.message().to_owned(),
        other => other.to_string(),
    }
}

/// Whether an error means the database could not be reached at all (as opposed to refusing one statement).
pub fn is_connection_error(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Tls(_))
}

/// What the health monitor needs.
#[derive(Debug)]
pub struct HealthMonitor {
    pub pool: PgPool,
    pub options: PgConnectOptions,
    pub server: ServerInfo,
    pub health: watch::Sender<DatabaseHealth>,
    pub receiver_address: String,
    pub bus: EventBus,
    pub clock: Arc<dyn Clock>,
    /// Wakes the monitor for an immediate check ("Retry now", or a failed write).
    pub wake: Arc<Notify>,
    pub stop: watch::Receiver<bool>,
    /// The app's own database, started again when it stops while the app runs (brief ALG-10 rule C7).
    pub own_database: Option<OwnDatabase>,
}

impl HealthMonitor {
    /// Checks the database every [`RECHECK_INTERVAL`], or at once when woken, until stopped. Publishes a Health event only when the
    /// state changes.
    pub fn spawn(mut self) -> JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = tokio::time::sleep(RECHECK_INTERVAL) => {}
                    () = self.wake.notified() => {}
                    _ = self.stop.changed() => break,
                }
                let answer = tokio::time::timeout(PING_TIMEOUT, sqlx::query("SELECT 1").execute(&self.pool)).await;
                let mut problem = match answer {
                    Ok(Ok(_)) => None,
                    Ok(Err(sqlx::Error::Database(e))) => Some(e.message().to_owned()),
                    // The pool only says it timed out; one direct attempt tells the real cause.
                    Ok(Err(_)) | Err(_) => {
                        Some(probe(&self.options).await.unwrap_or_else(|| "the pool is busy".to_owned()))
                    }
                };
                if problem.is_some()
                    && let Some(own) = &self.own_database
                    && own.start_if_stopped().await
                {
                    problem = probe(&self.options).await;
                }
                self.record(problem);
            }
        })
    }

    fn record(&self, problem: Option<String>) {
        let now = self.clock.now();
        let server = self.server.describe();
        let changed = self.health.send_if_modified(|current| match (&problem, current.is_up()) {
            (None, true) | (Some(_), false) => false,
            (None, false) => {
                *current = DatabaseHealth::Up { since: now, server: server.clone() };
                true
            }
            (Some(problem), true) => {
                *current = DatabaseHealth::Down { since: now, problem: problem.clone() };
                true
            }
        });
        if !changed {
            return;
        }
        match &problem {
            None => tracing::info!(event = "db.back", server = %server, "The database answers again"),
            Some(problem) => {
                tracing::error!(event = "db.lost", server = %server, problem = %problem, "The database is not reachable; alerts are refused until it is back");
            }
        }
        let health = Health::new(self.health.borrow().clone(), self.receiver_address.clone());
        self.bus.publish(EngineEvent::Health { health });
    }
}
