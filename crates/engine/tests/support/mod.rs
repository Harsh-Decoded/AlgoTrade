//! What the engine's integration tests share (brief ALG-3 and ALG-7 test plans): a started engine on its own
//! throwaway database, data folder and receiver port, with a test clock (and, for the alert address, the pretend
//! certificate authority's directory); messages as TradingView sends them; an instrument list as if Market Data had
//! downloaded it. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

// Each test file is its own crate and uses part of these helpers, so the rest is unused there.
#![allow(dead_code)]

pub mod days;
pub mod live;
pub mod paper;

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use domain::alert_address::LETS_ENCRYPT_DIRECTORY;
use domain::market_time::ist_timestamp;
use engine::alert_address::checks::Lookup;
use engine::clock::{Clock, ManualClock};
use engine::events::EngineEvent;
use engine::reporting::chain::{ChainStep, DecisionChain};
use engine::strategies::{SettingsForm, StrategyForm};
use engine::{Engine, EngineOptions, VersionInfo};
use jiff::Timestamp;
use jiff::civil::{Date, date, time};
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::broadcast;
use uuid::Uuid;

pub const DEV_PORT: u16 = 54329;
/// How long a test waits for something that happens after a reply (a decision, a notice).
pub const WAIT: Duration = Duration::from_secs(5);

/// Monday 14 Dec 2026, a trading day in the 2026 calendar file.
pub fn monday() -> Date {
    date(2026, 12, 14)
}

/// A moment of Monday, IST.
pub fn monday_at(hour: i8, minute: i8, second: i8) -> Timestamp {
    ist_timestamp(monday(), time(hour, minute, second, 0))
}

/// A moment of `day`, IST.
pub fn ist(day: Date, hour: i8, minute: i8, second: i8) -> Timestamp {
    ist_timestamp(day, time(hour, minute, second, 0))
}

/// A candle of Monday as messages write it, by its start ("11:23" is 2026-12-14T11:23:00+05:30).
pub fn candle(start: &str) -> String {
    format!("2026-12-14T{start}:00+05:30")
}

pub fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!("{name} is not set. Run `just setup` and `just db-up`, then `just test` (it loads .env).")
    })
}

pub async fn admin_connection(database: &str) -> PgConnection {
    try_admin_connection(database).await.expect("the development database answers (just db-up)")
}

/// [`admin_connection`], or why it cannot connect (for a failed test's message, which must not fail itself).
pub async fn try_admin_connection(database: &str) -> Result<PgConnection, sqlx::Error> {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(DEV_PORT)
        .username("trading")
        .password(&env("APP_DB_PASSWORD"))
        .database(database)
        .connect()
        .await
}

/// Which build the test engine says it is: the DEMO strategy is made only in a development build (rule A13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    Development,
    Installed,
}

impl Build {
    const fn environment(self) -> &'static str {
        match self {
            Build::Development => "dev",
            Build::Installed => "prod",
        }
    }
}

/// A started engine on its own database, data folder and port, on a test clock.
pub struct TestApp {
    pub engine: Engine,
    pub port: u16,
    pub database: String,
    pub data_dir: PathBuf,
    pub clock: Arc<ManualClock>,
    pub build: Build,
}

impl TestApp {
    /// A development build at 11:24:05 IST on Monday, just after the 11:23 candle closed.
    pub async fn start() -> Self {
        Self::start_with(Build::Development, monday_at(11, 24, 5)).await
    }

    pub async fn start_with(build: Build, at: Timestamp) -> Self {
        Self::start_on(build, at, None).await
    }

    /// A development build at 11:24:05 IST on Monday that gets certificates from `acme_directory` (the pretend
    /// certificate authority's).
    pub async fn start_with_acme(acme_directory: &str) -> Self {
        Self::start_on(Build::Development, monday_at(11, 24, 5), Some(acme_directory)).await
    }

    async fn start_on(build: Build, at: Timestamp, acme_directory: Option<&str>) -> Self {
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin_connection("trading").await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        admin.close().await.unwrap();
        let port = free_port();
        let data_dir = write_settings_with(&database, DEV_PORT, port, acme_directory);
        let clock = Arc::new(ManualClock::new(at));
        let engine = start_engine(&data_dir, build, &clock).await;
        Self { engine, port, database, data_dir, clock, build }
    }

    /// Stops the engine and starts it again on the same database, settings and clock. The memory key store forgets
    /// every secret code, as the system store would if its entries were taken out.
    pub async fn restart(self) -> Self {
        self.restart_with(|| ()).await.0
    }

    /// Like [`TestApp::restart`], doing `meanwhile` while the engine is stopped (such as another program taking a
    /// port); returns what it returns.
    pub async fn restart_with<T>(self, meanwhile: impl FnOnce() -> T) -> (Self, T) {
        self.engine.shutdown().await;
        let kept = meanwhile();
        let engine = start_engine(&self.data_dir, self.build, &self.clock).await;
        (Self { engine, ..self }, kept)
    }

    pub async fn db(&self) -> PgConnection {
        admin_connection(&self.database).await
    }

    pub async fn stop(self) {
        self.engine.shutdown().await;
        let mut admin = admin_connection("trading").await;
        drop_database(&mut admin, &self.database).await;
        // The tests of one process share the first one's app log, and a later test that fails prints it: that one stays.
        let shares_its_log = engine::platform::logging::folder().is_some_and(|logs| logs.starts_with(&self.data_dir));
        if !shares_its_log {
            let _ = std::fs::remove_dir_all(&self.data_dir);
        }
    }

    /// Moves the test clock.
    pub fn set_clock(&self, at: Timestamp) {
        self.clock.set(at);
    }

    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// Posts a message; returns the status and the JSON reply.
    pub async fn post(&self, body: &Value) -> (u16, Value) {
        post_bytes(self.port, body.to_string().as_bytes()).await
    }

    pub async fn post_bytes(&self, body: &[u8]) -> (u16, Value) {
        post_bytes(self.port, body).await
    }

    /// The DEMO strategy's id (rule A13).
    pub async fn demo_id(&self) -> Uuid {
        sqlx::query_scalar("SELECT strategy_id FROM strategy WHERE development")
            .fetch_one(&mut self.db().await)
            .await
            .expect("the development build made the DEMO strategy")
    }

    /// An instrument list for `day`, as if Market Data had downloaded it: NIFTY, BANKNIFTY and M&M on NSE, SENSEX on
    /// BSE, with NIFTY picked.
    pub async fn seed_list(&self, day: Date) {
        let mut db = self.db().await;
        let download_id = Uuid::new_v4();
        let at = ist_timestamp(day, time(8, 31, 0, 0));
        sqlx::query(
            "INSERT INTO instrument_list_download (download_id, trading_day, started_at, finished_at, outcome, reason, \
                    detail, contracts, skipped_rows, file_name, file_sha256, file_bytes, trace_id) \
             VALUES ($1, $2, $3, $3, 'in_use', 'in_use', 'Test list', 4, 0, $4, $5, 1, $6)",
        )
        .bind(download_id)
        .bind(jiff_sqlx::Date::from(day))
        .bind(jiff_sqlx::Timestamp::from(at))
        .bind(format!("{day}_xts.txt.gz"))
        .bind("0".repeat(64))
        .bind(Uuid::new_v4())
        .execute(&mut db)
        .await
        .unwrap();
        for (exchange, name, kind) in [
            ("NSE", "NIFTY", "index"),
            ("NSE", "BANKNIFTY", "index"),
            ("BSE", "SENSEX", "index"),
            ("NSE", "M&M", "stock"),
        ] {
            sqlx::query(
                "INSERT INTO instrument_day (trading_day, exchange, name, download_id, kind, expiries) \
                 VALUES ($1, $2, $3, $4, $5::underlying_kind, '[]'::jsonb)",
            )
            .bind(jiff_sqlx::Date::from(day))
            .bind(exchange)
            .bind(name)
            .bind(download_id)
            .bind(kind)
            .execute(&mut db)
            .await
            .unwrap();
        }
        sqlx::query("INSERT INTO instrument_pick (pick_id, exchange, name, picked_at) VALUES ($1, 'NSE', 'NIFTY', $2)")
            .bind(Uuid::new_v4())
            .bind(jiff_sqlx::Timestamp::from(at))
            .execute(&mut db)
            .await
            .unwrap();
    }

    /// Adds a strategy with an alert row for NIFTY (NSE) and returns its id and secret code. Needs [`seed_list`].
    pub async fn strategy_with_nifty(&self, form: StrategyForm) -> (Uuid, String) {
        let strategies = self.engine.strategies();
        let strategy_id = strategies.add(form).await.unwrap_or_else(|problem| panic!("{problem:?}"));
        strategies.add_alert(strategy_id, "NSE", "NIFTY").await.unwrap_or_else(|problem| panic!("{problem:?}"));
        let code = strategies.secret_code(strategy_id).await.unwrap_or_else(|problem| panic!("{problem:?}"));
        (strategy_id, code.expose().to_owned())
    }
}

async fn start_engine(data_dir: &std::path::Path, build: Build, clock: &Arc<ManualClock>) -> Engine {
    let clock: Arc<dyn Clock> = clock.clone();
    engine::start(&options(data_dir, build, Some(clock)))
        .await
        .unwrap_or_else(|report| panic!("start-up failed: {report:#?}"))
}

pub fn options(data_dir: &std::path::Path, build: Build, clock: Option<Arc<dyn Clock>>) -> EngineOptions {
    EngineOptions {
        data_dir: data_dir.to_path_buf(),
        version: VersionInfo {
            version: "0.1.0".into(),
            commit: "test".into(),
            built_at: "2026-12-14T06:40:00Z".into(),
            environment: build.environment(),
        },
        product: "Engine test".into(),
        clock,
        lookup: Some(test_lookup()),
        postgres: None,
        database_keys: None,
    }
}

/// The router's public address in tests (a documentation address, RFC 5737).
pub const PUBLIC_ADDRESS: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 24);

/// The alert domain's lookup in tests: every name points to [`PUBLIC_ADDRESS`], and nothing asks the internet.
pub fn test_lookup() -> Lookup {
    Lookup::new(|_| Box::pin(async { Ok(vec![IpAddr::V4(PUBLIC_ADDRESS)]) }))
}

/// A strategy form: 1-minute candles, every side, the ADC TF times (90 s and 5 min).
pub fn one_minute_form(name: &str) -> StrategyForm {
    StrategyForm {
        preset: "other".into(),
        name: name.into(),
        settings: SettingsForm {
            candle_minutes: 1,
            sends_long: true,
            sends_short: true,
            sends_flat: true,
            alert_after_secs: 90,
            square_off_after_secs: 300,
        },
    }
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

pub fn write_settings(database: &str, db_port: u16, receiver_port: u16) -> PathBuf {
    write_settings_with(database, db_port, receiver_port, None)
}

/// The example settings with the test's database and receiver port, the memory key store everywhere and, when given,
/// another certificate authority.
pub fn write_settings_with(database: &str, db_port: u16, receiver_port: u16, acme_directory: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("engine-test-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let example = include_str!("../../../../config/settings.example.toml");
    let mut text = example
        .replace("name = \"trading\"", &format!("name = \"{database}\""))
        .replace("port = 54329", &format!("port = {db_port}"))
        .replace("port = 8442", &format!("port = {receiver_port}"))
        // no system key store in a test run (every store); Market Data and accounts are not set up in these tests
        .replace("key_store = \"system\"", "key_store = \"memory\"");
    if let Some(directory) = acme_directory {
        text = text.replace(LETS_ENCRYPT_DIRECTORY, directory);
    }
    std::fs::write(dir.join("settings.toml"), text).unwrap();
    dir
}

/// A message as TradingView sends it (brief ALG-7 rule B2) on a candle of Monday ("11:23"): held since that candle's
/// start, after Flat, at 24,180.55, from script version v1. Tests change fields as they need.
pub fn message(strategy: &str, instrument: &str, side: &str, candle_start: &str, secret: &str) -> Value {
    json!({
        "strategy": strategy,
        "instrument": instrument,
        "side": side,
        "previous_side": "Flat",
        "side_since": candle(candle_start),
        "side_since_price": 24180.55,
        "candle_time": candle(candle_start),
        "script_version": "v1",
        "secret": secret,
    })
}

/// Posts a body to the receiver; returns the status and the JSON reply.
pub async fn post_bytes(port: u16, body: &[u8]) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /hooks/tradingview HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let text = String::from_utf8(response).unwrap();
    let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
    let reply = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(reply).unwrap_or(Value::Null))
}

pub async fn wait_for_decision(events: &mut broadcast::Receiver<EngineEvent>, decision_id: i64) {
    let waiting = async {
        loop {
            if let Ok(EngineEvent::Decision { decision_id: id, .. }) = events.recv().await
                && id == decision_id
            {
                return;
            }
        }
    };
    tokio::time::timeout(WAIT, waiting).await.expect("the decision arrives in time");
}

/// A notice as the window gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenNotice {
    /// `warning` or `error`.
    pub level: &'static str,
    pub title: String,
    pub text: String,
    pub link: Option<(String, String)>,
}

/// The next notice whose title holds `title`, waiting at most [`WAIT`].
pub async fn wait_for_notice(events: &mut broadcast::Receiver<EngineEvent>, title: &str) -> SeenNotice {
    let waiting = async {
        loop {
            if let Ok(EngineEvent::Notice { level, title: seen, text, link, .. }) = events.recv().await
                && seen.contains(title)
            {
                return SeenNotice { level, title: seen, text, link: link.map(|link| (link.label, link.href)) };
            }
        }
    };
    tokio::time::timeout(WAIT, waiting).await.unwrap_or_else(|_| panic!("no notice titled {title:?} came"))
}

/// The notices already sent whose title holds `title`, after giving spawned notices a moment to arrive.
pub async fn notices_so_far(events: &mut broadcast::Receiver<EngineEvent>, title: &str) -> Vec<SeenNotice> {
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::Notice { level, title: text_title, text, link, .. } = event
            && text_title.contains(title)
        {
            seen.push(SeenNotice { level, title: text_title, text, link: link.map(|link| (link.label, link.href)) });
        }
    }
    seen
}

/// A decision's chain in short words, one per step, for comparing with what the Event log should show (brief ALG-8c
/// rule C2).
pub fn chain_steps(chain: &DecisionChain) -> Vec<String> {
    chain
        .steps
        .iter()
        .map(|step| match step {
            ChainStep::Message(step) => format!("message {}", step.message.side),
            ChainStep::Decided(step) => format!("decided {} {} {}", step.trigger, step.asked, step.action),
            ChainStep::Plan(step) => format!("plan {} {}", step.step, step.outcome),
            ChainStep::Orders(step) => format!("orders {} x{}", step.what_for, step.rows.len()),
            ChainStep::Changed(step) => format!("changed {}", step.event),
            ChainStep::Alert(step) => format!("alert {}", step.title),
        })
        .collect()
}

/// Drops a test database. An autovacuum worker that just started on it cannot be stopped by the test role ("permission
/// denied to terminate process"); it finishes within moments on these small databases, so the drop is tried again.
pub async fn drop_database(admin: &mut PgConnection, database: &str) {
    let drop = format!("DROP DATABASE {database} WITH (FORCE)");
    for attempt in 1..=20 {
        match sqlx::raw_sql(sqlx::AssertSqlSafe(drop.clone())).execute(&mut *admin).await {
            Ok(_) => return,
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42501") && attempt < 20 => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => panic!("cannot drop the test database {database}: {e}"),
        }
    }
}
