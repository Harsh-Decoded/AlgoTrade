//! Start-up (brief ALG-3; decision 0023, pick 1). Runs each check in turn (log folder, settings, database, alert
//! receiver) and returns either the running engine or a report for the start-up check screen. Nothing listens for
//! alerts until every check has passed (standard 9.9). The built-in trading calendar (brief ALG-5) is read with the
//! settings; it fails only in a broken build. An installed copy writes its first settings and creates and starts its
//! own database here (brief ALG-10 part C).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::json;
use tokio::sync::{Notify, oneshot, watch};
use tracing::Instrument;
use uuid::Uuid;

use super::config::{self, DatabaseServer, LogLevel, Secret, Settings};
use super::db::{self, HealthMonitor};
use super::keystore::KeyStore;
use super::logging::{self, LogIdentity};
use super::own_database::{self, OwnDatabase, OwnDatabaseError};
use super::paths::AppPaths;
use super::tls;
use crate::accounts::{Accounts, AccountsDeps};
use crate::alert_address::checks::Lookup;
use crate::alert_address::{AlertAddress, AlertAddressDeps};
use crate::audit::{self, Actor, AuditEntry};
use crate::clock::{Clock, SystemClock};
use crate::engine::{About, Engine, Parts, Running};
use crate::events::EventBus;
use crate::health::DatabaseHealth;
use crate::instruments::calendar::Calendar;
use crate::market_data::{MarketData, MarketDataDeps};
use crate::notifications::{Notifications, NotificationsDeps};
use crate::runs::{Runs, RunsDeps};
use crate::signals::decisions::DecisionWorker;
use crate::signals::intake::{IntakeContext, NoticeGates};
use crate::signals::receiver::{self, ReceiverState};
use crate::strategies::{Strategies, StrategiesDeps};

/// How long a failed start-up waits for the services it started to stop.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Version details shown in "About this copy" and written on every log line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VersionInfo {
    pub version: String,
    /// Short commit hash, or "unknown".
    pub commit: String,
    /// Build time, RFC 3339.
    pub built_at: String,
    /// "dev" or "prod".
    pub environment: &'static str,
}

/// What the desktop shell gives the engine.
#[derive(Debug, Clone)]
pub struct EngineOptions {
    /// The data folder: settings.toml and logs/ live here.
    pub data_dir: PathBuf,
    pub version: VersionInfo,
    /// The product's name from the brand file, for the key store entry ("AlgoTrade Market Data"); the engine itself
    /// holds no brand (decision 0022).
    pub product: String,
    /// The clock the engine reads. `None` (the desktop app) is the computer's clock; tests give a clock they move.
    pub clock: Option<Arc<dyn Clock>>,
    /// How the alert domain is looked up (rule F7). `None` (the desktop app) is the computer's resolver; tests give
    /// fixed answers, so they never ask the internet.
    pub lookup: Option<Lookup>,
    /// The PostgreSQL an installed copy carries: the folder holding its bin/, lib/ and share/ (brief ALG-10 rule
    /// C1). With it, a missing settings file is written from the defaults with the app's own database (rule C2).
    /// `None` when run from the source code: the settings file must exist and the database is "just db-up"'s.
    pub postgres: Option<PathBuf>,
    /// Where the app's own database keeps its passwords. `None` (the desktop app) is the key store the settings name;
    /// tests give a memory store that two start-ups share, as they share the computer's.
    pub database_keys: Option<KeyStore>,
}

/// The build environment in which the DEMO strategy may be made (brief ALG-7 rule A13).
const DEVELOPMENT_BUILD: &str = "dev";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckName {
    Settings,
    LogFolder,
    Database,
    AlertReceiver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub name: CheckName,
    pub state: CheckState,
    /// What was checked, or what is wrong and what to do, in plain words.
    pub detail: String,
}

/// Why start-up stopped, for the start-up check screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartupReport {
    /// Written as 32 hex digits, as on the log lines.
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
    /// In screen order: settings, log folder, database, alert receiver.
    pub checks: Vec<Check>,
    pub settings_file: PathBuf,
    pub log_folder: PathBuf,
    /// Today's log file, when the log folder works.
    pub log_file: Option<PathBuf>,
}

impl StartupReport {
    fn new(trace_id: Uuid, paths: &AppPaths) -> Self {
        let pending = |name| Check { name, state: CheckState::Skipped, detail: "Not checked.".to_owned() };
        Self {
            trace_id,
            checks: [CheckName::Settings, CheckName::LogFolder, CheckName::Database, CheckName::AlertReceiver]
                .into_iter()
                .map(pending)
                .collect(),
            settings_file: paths.settings_file.clone(),
            log_folder: paths.log_dir.clone(),
            log_file: None,
        }
    }

    fn set(&mut self, name: CheckName, state: CheckState, detail: impl Into<String>) {
        if let Some(check) = self.checks.iter_mut().find(|c| c.name == name) {
            check.state = state;
            check.detail = detail.into();
        }
    }

    /// The checks that failed, for the log line.
    fn failures(&self) -> String {
        self.checks
            .iter()
            .filter(|c| c.state == CheckState::Failed)
            .map(|c| c.detail.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Starts the engine, or explains why it cannot. Safe to call again after a failure (the Retry button).
#[allow(clippy::result_large_err)] // the report comes back once per start; Windows' larger paths take it past 128 bytes
pub async fn start(options: &EngineOptions) -> Result<Engine, StartupReport> {
    let trace_id = Uuid::new_v4();
    let paths = AppPaths::new(&options.data_dir);
    let mut report = StartupReport::new(trace_id, &paths);
    let identity = LogIdentity {
        service: "app",
        version: format!("{}+{}", options.version.version, options.version.commit),
        environment: options.version.environment,
        mode: config::TradingMode::Paper.as_str(),
    };
    match logging::init(&paths.log_dir, LogLevel::Info, identity) {
        Ok(file) => {
            report.set(CheckName::LogFolder, CheckState::Passed, paths.log_dir.display().to_string());
            report.log_file = Some(file);
        }
        Err(e) => report.set(CheckName::LogFolder, CheckState::Failed, e.to_string()),
    }
    let span = tracing::info_span!("startup", trace_id = %trace_id.simple());
    let result = run_checks(options, &paths, &mut report).instrument(span.clone()).await;
    if result.is_err() {
        span.in_scope(|| {
            tracing::error!(event = "app.start_failed", problems = %report.failures(), "Start-up stopped: a check failed");
        });
    }
    result.map_err(|()| report)
}

async fn run_checks(options: &EngineOptions, paths: &AppPaths, report: &mut StartupReport) -> Result<Engine, ()> {
    tracing::info!(event = "app.starting", version = %options.version.version, commit = %options.version.commit, data_dir = %paths.data_dir.display(), "Starting");
    let first_settings = match &options.postgres {
        Some(_) => config::write_first_settings(&paths.settings_file, &own_database::port_is_free),
        None => Ok(None),
    };
    let loaded = match first_settings {
        Ok(written) => {
            if let Some(port) = written {
                tracing::info!(event = "config.first_written", settings_file = %paths.settings_file.display(), database_port = port, "Wrote the first settings file from the documented defaults, with the app's own database");
            }
            config::load(&paths.settings_file, &|name| std::env::var(name).ok()).map_err(|e| e.to_string())
        }
        Err(problem) => Err(problem),
    };
    let settings = match loaded {
        Ok(settings) => {
            logging::set_level(settings.log_level);
            report.set(CheckName::Settings, CheckState::Passed, paths.settings_file.display().to_string());
            tracing::info!(
                event = "config.loaded",
                settings_file = %paths.settings_file.display(),
                mode = settings.mode.as_str(),
                log_level = settings.log_level.as_str(),
                database = %settings.database.address(),
                alert_receiver = %settings.receiver.display(),
                demo_secret = settings.demo_secret.is_some(),
                "Settings loaded"
            );
            Some(settings)
        }
        Err(problem) => {
            report.set(CheckName::Settings, CheckState::Failed, problem);
            None
        }
    };
    let calendar = settings.as_ref().and_then(|_| load_calendar(report));
    let (Some(settings), Some(calendar)) = (settings.filter(|_| report.log_file.is_some()), calendar) else {
        let waits_for = if report.log_file.is_none() { "the log folder" } else { "the settings" };
        report.set(CheckName::Database, CheckState::Skipped, format!("Not checked yet: it waits for {waits_for}."));
        report.set(
            CheckName::AlertReceiver,
            CheckState::Skipped,
            format!("Not checked yet: it waits for {waits_for}."),
        );
        return Err(());
    };
    let log_file = report.log_file.clone().unwrap_or_default();
    let (password, own_database) = match database_login(options, paths, &settings).await {
        Ok(login) => login,
        Err(e) => {
            report.set(CheckName::Database, CheckState::Failed, e.to_string());
            report.set(CheckName::AlertReceiver, CheckState::Skipped, "Not checked yet: it waits for the database.");
            return Err(());
        }
    };
    let loaded = Loaded { settings, calendar, password, own_database: own_database.clone() };
    let started = open(options, paths, loaded, log_file, report).await;
    // Rule C6: nothing of the app runs while it is closed, so a start-up that failed later on stops the database
    // it started; Retry starts it again. Rule S3: a database that already ran is not its to stop.
    if started.is_err()
        && let Some(own_database) = own_database
    {
        own_database.stop_if_started_here().await;
    }
    started
}

/// The database password, and the app's own database when the settings choose it (brief ALG-10 rule C5): created
/// the first time and started before the engine connects.
async fn database_login(
    options: &EngineOptions,
    paths: &AppPaths,
    settings: &Settings,
) -> Result<(Secret, Option<OwnDatabase>), OwnDatabaseError> {
    match &settings.database.server {
        DatabaseServer::External { password } => Ok((password.clone(), None)),
        DatabaseServer::Own { key_store } => {
            let Some(postgres) = &options.postgres else {
                return Err(OwnDatabaseError::NotInstalled(paths.settings_file.clone()));
            };
            let keys = options.database_keys.clone();
            let keys = keys.unwrap_or_else(|| KeyStore::for_database(*key_store, &options.product));
            let mut own_database = OwnDatabase::new(postgres, paths, settings.database.port, keys);
            let password = own_database.open(&settings.database).await?;
            Ok((password, Some(own_database)))
        }
    }
}

/// The built-in trading calendar. A failure means this copy of the app is damaged; it is shown on the settings line.
fn load_calendar(report: &mut StartupReport) -> Option<Calendar> {
    match Calendar::built_in() {
        Ok(calendar) => Some(calendar),
        Err(e) => {
            report.set(
                CheckName::Settings,
                CheckState::Failed,
                format!("The built-in trading calendar cannot be used ({e}). This copy is damaged: install it again."),
            );
            None
        }
    }
}

/// What start-up read before opening the database, and how it logs in.
struct Loaded {
    settings: Settings,
    calendar: Calendar,
    password: Secret,
    own_database: Option<OwnDatabase>,
}

async fn open(
    options: &EngineOptions,
    paths: &AppPaths,
    loaded: Loaded,
    log_file: PathBuf,
    report: &mut StartupReport,
) -> Result<Engine, ()> {
    let Loaded { settings, calendar, password, own_database } = loaded;
    let waits = "Not checked yet: it waits for the database.";
    let (pool, server) = match db::connect(&settings.database, &password).await {
        Ok(connected) => connected,
        Err(e) => {
            report.set(CheckName::Database, CheckState::Failed, e.to_string());
            report.set(CheckName::AlertReceiver, CheckState::Skipped, waits);
            return Err(());
        }
    };
    if let Err(e) = db::migrate(&pool).await {
        pool.close().await;
        report.set(CheckName::Database, CheckState::Failed, e.to_string());
        report.set(CheckName::AlertReceiver, CheckState::Skipped, waits);
        return Err(());
    }
    tracing::info!(event = "db.migrated", server = %server.describe(), "Database tables are up to date");
    // Rule C8: the Database line names the app's own database and its folder.
    let database_line = match &own_database {
        Some(own) => format!("{}, the app's own database in {}", server.describe(), own.folder().display()),
        None => server.describe(),
    };
    let listener = match receiver::bind(&settings.receiver).await {
        Ok(listener) => listener,
        Err(e) => {
            pool.close().await;
            report.set(CheckName::Database, CheckState::Passed, database_line.clone());
            report.set(CheckName::AlertReceiver, CheckState::Failed, e.to_string());
            return Err(());
        }
    };

    let clock: Arc<dyn Clock> = options.clock.clone().unwrap_or_else(|| Arc::new(SystemClock));
    let started_at = clock.now();
    calendar.log_status(calendar.trading.moment(started_at).date);
    let calendar = Arc::new(calendar);
    let demo = demo_secret(options, &settings);
    let start_entry = AuditEntry {
        at: started_at,
        actor: Actor::System,
        event: "app.start",
        mode: settings.mode,
        alert_id: None,
        decision_id: None,
        trace_id: report.trace_id,
        details: json!({
            "version": options.version.version,
            "commit": options.version.commit,
            "environment": options.version.environment,
            "alert_receiver": settings.receiver.display(),
            "demo_strategy": demo.is_some(),
        }),
    };
    let audited = match pool.acquire().await {
        Ok(mut conn) => audit::record(&mut conn, &start_entry).await,
        Err(e) => Err(e),
    };
    if let Err(e) = audited {
        pool.close().await;
        let detail = format!("Connected, but the audit log cannot be written: {}.", db::describe(&e));
        report.set(CheckName::Database, CheckState::Failed, detail);
        report.set(CheckName::AlertReceiver, CheckState::Skipped, waits);
        return Err(());
    }

    let bus = EventBus::new();
    // Brief ALG-8c B1: alerts are kept from the first one raised; the keeper starts once start-up has passed.
    let notice_events = bus.subscribe();
    let receiver_address = settings.receiver.display();
    let (health_sender, health) = watch::channel(DatabaseHealth::Up { since: started_at, server: server.describe() });
    let wake_health = Arc::new(Notify::new());
    let (stop_health, stop_receiver) = watch::channel(false);
    let health_task = HealthMonitor {
        pool: pool.clone(),
        options: db::connect_options(&settings.database, &password),
        server: server.clone(),
        health: health_sender,
        receiver_address: receiver_address.clone(),
        bus: bus.clone(),
        clock: clock.clone(),
        wake: wake_health.clone(),
        stop: stop_receiver,
        own_database: own_database.clone(),
    }
    .spawn();
    // The worker decides nothing until the strategy runs have started (brief ALG-8 G1); they start last.
    let (runs_link, runs_started) = oneshot::channel();
    let (decision_queue, decisions) =
        DecisionWorker { pool: pool.clone(), bus: bus.clone(), clock: clock.clone(), mode: settings.mode }
            .spawn(runs_started);
    let strategies = Strategies::start(StrategiesDeps {
        pool: pool.clone(),
        clock: clock.clone(),
        calendar: Arc::clone(&calendar),
        keys: KeyStore::for_strategies(settings.strategies.key_store, &options.product),
        bus: bus.clone(),
        mode: settings.mode,
        demo,
        receiver: receiver_address.clone(),
    })
    .await;
    let strategies = match strategies {
        Ok(strategies) => strategies,
        Err(e) => {
            let _ = stop_health.send(true);
            pool.close().await;
            let detail = format!("Connected, but the strategies cannot be read: {}.", db::describe(&e));
            report.set(CheckName::Database, CheckState::Failed, detail);
            report.set(CheckName::AlertReceiver, CheckState::Skipped, waits);
            return Err(());
        }
    };
    let intake = Arc::new(IntakeContext {
        pool: pool.clone(),
        strategies: strategies.book(),
        mode: settings.mode,
        bus: bus.clone(),
        decisions: decision_queue,
        notices: Arc::new(Mutex::new(NoticeGates::default())),
    });
    let state =
        ReceiverState { intake, health: health.clone(), wake_health: wake_health.clone(), clock: clock.clone() };
    // The internet listener of the alert address answers through the same route (brief ALG-7 part 7b).
    let internet_state = state.clone();
    let receiver = match receiver::serve(listener, state) {
        Ok(handle) => handle,
        Err(e) => {
            let _ = stop_health.send(true);
            pool.close().await;
            report.set(CheckName::Database, CheckState::Passed, database_line.clone());
            report.set(CheckName::AlertReceiver, CheckState::Failed, format!("Cannot start the alert receiver: {e}."));
            return Err(());
        }
    };
    report.set(CheckName::Database, CheckState::Passed, database_line);
    report.set(CheckName::AlertReceiver, CheckState::Passed, receiver_address.clone());
    tracing::info!(
        event = "app.start",
        mode = settings.mode.as_str(),
        database = %server.describe(),
        alert_receiver = %receiver_address,
        local_addr = %receiver.local_addr,
        "Started in PAPER mode"
    );

    let about = About {
        version: options.version.version.clone(),
        commit: options.version.commit.clone(),
        built_at: options.version.built_at.clone(),
        mode: settings.mode,
        database: server.describe(),
        alert_receiver: receiver_address,
        settings_file: paths.settings_file.clone(),
        log_folder: paths.log_dir.clone(),
        log_file,
        log_level: settings.log_level.as_str(),
    };
    let tls = tls::client_config().map_err(|e| {
        tracing::error!(event = "market_data.no_certificates", error = %e, "The system's certificates cannot be used, so Market Data, the broker logins and Let's Encrypt stay off");
        e.to_string()
    });
    let alert_address = AlertAddress::start(AlertAddressDeps {
        pool: pool.clone(),
        clock: clock.clone(),
        calendar: Arc::clone(&calendar),
        keys: KeyStore::for_alert_address(settings.alert_address.key_store, &options.product),
        bus: bus.clone(),
        mode: settings.mode,
        tls: tls.clone(),
        acme_directory: settings.alert_address.acme_directory.clone(),
        receiver: internet_state,
        local_receiver: settings.receiver.address,
        strategies: strategies.clone(),
        lookup: options.lookup.clone().unwrap_or_else(Lookup::system),
    })
    .await;
    let alert_address = match alert_address {
        Ok(alert_address) => alert_address,
        Err(e) => {
            receiver.stop().await;
            let _ = stop_health.send(true);
            pool.close().await;
            let detail = format!("Connected, but the alert address cannot be read: {}.", db::describe(&e));
            report.set(CheckName::Database, CheckState::Failed, detail);
            return Err(());
        }
    };
    let (accounts, accounts_task) = Accounts::start(AccountsDeps {
        pool: pool.clone(),
        clock: clock.clone(),
        calendar: Arc::clone(&calendar),
        keys: KeyStore::for_accounts(settings.accounts.key_store, &options.product),
        tls: tls.clone(),
        bus: bus.clone(),
        mode: settings.mode,
        product: options.product.clone(),
    });
    let (market_data, market_data_task) = MarketData::start(MarketDataDeps {
        pool: pool.clone(),
        clock: clock.clone(),
        calendar: Arc::clone(&calendar),
        keys: KeyStore::new(settings.market_data.key_store, &options.product),
        tls,
        bus: bus.clone(),
        mode: settings.mode,
        list_dir: paths.list_dir.clone(),
    });
    let started = Runs::start(RunsDeps {
        pool: pool.clone(),
        clock: clock.clone(),
        calendar: Arc::clone(&calendar),
        bus: bus.clone(),
        mode: settings.mode,
        market_data: market_data.clone(),
        accounts: accounts.clone(),
    })
    .await;
    let (runs, runs_task) = match started {
        Ok(started) => started,
        Err(e) => {
            receiver.stop().await;
            alert_address.stop().await;
            market_data.stop().await;
            accounts.stop().await;
            let stopped = async { tokio::join!(market_data_task, accounts_task) };
            let _ = tokio::time::timeout(STOP_WAIT, stopped).await;
            let _ = stop_health.send(true);
            pool.close().await;
            let detail = format!("Connected, but the strategy runs cannot be read: {}.", db::describe(&e));
            report.set(CheckName::Database, CheckState::Failed, detail);
            return Err(());
        }
    };
    if runs_link.send(runs.clone()).is_err() {
        tracing::error!(event = "decision.worker_gone", "The decision worker stopped before the strategy runs started");
    }
    let (notifications, notices_task) = Notifications::start(
        NotificationsDeps { pool: pool.clone(), clock: clock.clone(), bus: bus.clone(), mode: settings.mode },
        notice_events,
    );
    let running = Running {
        receiver,
        decisions,
        health_task,
        stop_health,
        market_data_task,
        accounts_task,
        runs_task,
        notices_task,
    };
    Ok(Engine::assemble(Parts {
        pool,
        mode: settings.mode,
        clock,
        bus,
        health,
        wake_health,
        about,
        calendar,
        market_data,
        accounts,
        strategies,
        alert_address,
        runs,
        notifications,
        own_database,
        running,
    }))
}

/// Rule A13: APP_DEMO_SECRET makes the DEMO strategy only in a development build; an installed copy ignores it and
/// says so in the log.
fn demo_secret(options: &EngineOptions, settings: &Settings) -> Option<config::Secret> {
    let secret = settings.demo_secret.clone()?;
    if options.version.environment == DEVELOPMENT_BUILD {
        return Some(secret);
    }
    tracing::warn!(
        event = "strategy.demo_ignored",
        environment = options.version.environment,
        "APP_DEMO_SECRET is set, but this is not a development build, so no DEMO strategy is made"
    );
    None
}
