//! Integration tests (brief ALG-3 test plan): the real engine, its alert receiver and a throwaway database in the
//! development PostgreSQL. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

use std::path::PathBuf;
use std::time::Duration;

use engine::events::EngineEvent;
use engine::{CheckName, CheckState, Engine, EngineOptions, VersionInfo};
use serde_json::Value;
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

const DEV_PORT: u16 = 54329;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!("{name} is not set. Run `just setup` and `just db-up`, then `just test` (it loads .env).")
    })
}

async fn admin_connection(database: &str) -> PgConnection {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(DEV_PORT)
        .username("trading")
        .password(&env("APP_DB_PASSWORD"))
        .database(database)
        .connect()
        .await
        .expect("the development database answers (just db-up)")
}

/// A started engine on its own database, data folder and port.
struct TestApp {
    engine: Engine,
    port: u16,
    database: String,
    data_dir: PathBuf,
}

impl TestApp {
    async fn start() -> Self {
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin_connection("trading").await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        admin.close().await.unwrap();
        let port = free_port();
        let data_dir = write_settings(&database, DEV_PORT, port);
        let engine =
            engine::start(&options(&data_dir)).await.unwrap_or_else(|report| panic!("start-up failed: {report:#?}"));
        Self { engine, port, database, data_dir }
    }

    async fn db(&self) -> PgConnection {
        admin_connection(&self.database).await
    }

    async fn stop(self) {
        self.engine.shutdown().await;
        let mut admin = admin_connection("trading").await;
        drop_database(&mut admin, &self.database).await;
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

fn options(data_dir: &std::path::Path) -> EngineOptions {
    EngineOptions {
        data_dir: data_dir.to_path_buf(),
        version: VersionInfo {
            version: "0.1.0".into(),
            commit: "test".into(),
            built_at: "2026-12-14T06:40:00Z".into(),
            environment: "test",
        },
        product: "Engine test".into(),
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn write_settings(database: &str, db_port: u16, receiver_port: u16) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("engine-test-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let example = include_str!("../../../config/settings.example.toml");
    let text = example
        .replace("name = \"trading\"", &format!("name = \"{database}\""))
        .replace("port = 54329", &format!("port = {db_port}"))
        .replace("port = 8443", &format!("port = {receiver_port}"))
        // no system key store in a test run (both stores); Market Data and accounts are not set up in these tests
        .replace("key_store = \"system\"", "key_store = \"memory\"");
    std::fs::write(dir.join("settings.toml"), text).unwrap();
    dir
}

fn alert_body(side: &str, candle_time: &str, secret: &str) -> String {
    serde_json::json!({
        "strategy": "DEMO",
        "instrument": "NIFTY",
        "side": side,
        "candle_time": candle_time,
        "secret": secret,
    })
    .to_string()
}

/// Posts a body to the receiver; returns the status and the JSON reply.
async fn post(port: u16, body: &[u8]) -> (u16, Value) {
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

async fn wait_for_decision(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>, decision_id: i64) {
    let waiting = async {
        loop {
            if let Ok(EngineEvent::Decision { decision_id: id, .. }) = events.recv().await
                && id == decision_id
            {
                return;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(2), waiting).await.expect("the decision arrives within 2 s");
}

/// Drops a test database. An autovacuum worker that just started on it cannot be stopped by the test role ("permission
/// denied to terminate process"); it finishes within moments on these small databases, so the drop is tried again.
async fn drop_database(admin: &mut PgConnection, database: &str) {
    let drop = format!("DROP DATABASE {database} WITH (FORCE)");
    for attempt in 1..=20 {
        match sqlx::raw_sql(sqlx::AssertSqlSafe(drop.clone())).execute(&mut *admin).await {
            Ok(_) => return,
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42501") && attempt < 20 => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(e) => panic!("cannot drop the test database {database}: {e}"),
        }
    }
}

#[tokio::test]
async fn accepts_an_alert_and_links_alert_decision_and_audit_by_one_decision_id() {
    let app = TestApp::start().await;
    let mut events = app.engine.subscribe();

    let body = alert_body("Long", "2026-12-14T11:23:00+05:30", &env("APP_DEMO_SECRET"));
    let (status, reply) = post(app.port, body.as_bytes()).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["result"], "accepted");
    let decision_id = reply["decision_id"].as_i64().unwrap();
    wait_for_decision(&mut events, decision_id).await;

    let mut db = app.db().await;
    let (alert_trace, side): (Uuid, String) =
        sqlx::query_as("SELECT trace_id, side::text FROM alert WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!(side, "long");
    let (action, reason, decision_trace): (String, String, Uuid) =
        sqlx::query_as("SELECT action::text, reason, trace_id FROM decision WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!((action.as_str(), reason.as_str()), ("no_action", "no_strategy_runs"));
    assert_eq!(decision_trace, alert_trace);
    let audited: Vec<String> =
        sqlx::query_scalar("SELECT event FROM audit_event WHERE decision_id = $1 ORDER BY audit_id")
            .bind(decision_id)
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(audited, ["alert.received", "decision.recorded"]);
    let outcome: String = sqlx::query_scalar("SELECT outcome::text FROM alert_receipt WHERE decision_id = $1")
        .bind(decision_id)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(outcome, "accepted");

    let snapshot = app.engine.dashboard().await.unwrap();
    let row = &snapshot.receipts[0];
    assert_eq!(row.decision_id, Some(decision_id));
    assert_eq!(row.decision.as_ref().unwrap().reason, "no_strategy_runs");
    assert_eq!(snapshot.counts.accepted, 1);
    app.stop().await;
}

#[tokio::test]
async fn ignores_the_same_alert_again_and_an_older_candle() {
    let app = TestApp::start().await;
    let secret = env("APP_DEMO_SECRET");
    let (_, first) = post(app.port, alert_body("Long", "2026-12-14T11:23:00+05:30", &secret).as_bytes()).await;
    // Same candle written in UTC: still the same key (rule C.4).
    let (status, again) = post(app.port, alert_body("Long", "2026-12-14T05:53:00Z", &secret).as_bytes()).await;
    assert_eq!(status, 200);
    assert_eq!(again["result"], "ignored");
    assert_eq!(again["reason"], "duplicate");
    assert_eq!(again["decision_id"], first["decision_id"]);
    let (_, older) = post(app.port, alert_body("Short", "2026-12-14T11:22:00+05:30", &secret).as_bytes()).await;
    assert_eq!(older["reason"], "older_candle");

    let mut db = app.db().await;
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 1, "the duplicate and the older candle are not stored as alerts");
    let reasons: Vec<String> =
        sqlx::query_scalar("SELECT reason FROM alert_receipt ORDER BY received_at").fetch_all(&mut db).await.unwrap();
    assert_eq!(reasons, ["accepted", "duplicate", "older_candle"]);
    app.stop().await;
}

#[tokio::test]
async fn rejects_a_wrong_secret_or_unknown_strategy_alike_and_keeps_no_secret() {
    let app = TestApp::start().await;
    let wrong = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";
    let (status, reply) = post(app.port, alert_body("Long", "2026-12-14T11:23:00+05:30", wrong).as_bytes()).await;
    assert_eq!(status, 401);
    assert_eq!(reply["code"], "signals.not_authorised");
    let unknown = alert_body("Long", "2026-12-14T11:23:00+05:30", &env("APP_DEMO_SECRET")).replace("DEMO", "OTHER");
    let (status, other) = post(app.port, unknown.as_bytes()).await;
    assert_eq!(status, 401);
    assert_eq!(other["detail"], reply["detail"], "an unknown strategy looks the same as a wrong secret");

    let mut db = app.db().await;
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 0);
    let receipts: Vec<(String, String)> =
        sqlx::query_as("SELECT reason, body FROM alert_receipt ORDER BY received_at").fetch_all(&mut db).await.unwrap();
    assert_eq!(receipts[0].0, "wrong_secret");
    assert_eq!(receipts[1].0, "unknown_strategy");
    let everything: String = sqlx::query_scalar(
        "SELECT string_agg(r.body || coalesce(a.details::text, ''), ' ') FROM alert_receipt r LEFT JOIN audit_event a ON a.trace_id = r.trace_id",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    for secret in [wrong.to_owned(), env("APP_DEMO_SECRET")] {
        assert!(!everything.contains(&secret), "a secret was stored: {everything}");
    }
    let rejected: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_event WHERE event = 'alert.rejected'")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(rejected, 2);
    app.stop().await;
}

#[tokio::test]
async fn rejects_a_body_that_is_not_json_or_too_large_and_keeps_a_receipt() {
    let app = TestApp::start().await;
    let (status, reply) = post(app.port, b"side=Long").await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.invalid_json")));
    let (status, _) = post(app.port, &vec![b'x'; 5000]).await;
    assert_eq!(status, 413);
    let (status, reply) = post(
        app.port,
        br#"{"strategy":"DEMO","instrument":"NIFTY","candle_time":"2026-12-14T11:23:00+05:30","secret":"x"}"#,
    )
    .await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.missing_field")));

    let mut db = app.db().await;
    let receipts: Vec<(String, String)> =
        sqlx::query_as("SELECT reason, body FROM alert_receipt ORDER BY received_at").fetch_all(&mut db).await.unwrap();
    assert_eq!(receipts[0], ("invalid_json".to_owned(), "[not JSON, 9 bytes]".to_owned()));
    assert_eq!(receipts[1].0, "body_too_large");
    assert_eq!(receipts[2].0, "missing_side");
    app.stop().await;
}

#[tokio::test]
async fn refuses_to_change_or_delete_any_record() {
    let app = TestApp::start().await;
    post(app.port, alert_body("Long", "2026-12-14T11:23:00+05:30", &env("APP_DEMO_SECRET")).as_bytes()).await;
    let mut db = app.db().await;
    for statement in [
        "UPDATE alert SET side = 'short'",
        "DELETE FROM alert_receipt",
        "UPDATE audit_event SET event = 'x.y'",
        "TRUNCATE decision CASCADE",
        "TRUNCATE audit_event",
    ] {
        let error = sqlx::raw_sql(statement).execute(&mut db).await.expect_err(statement);
        assert!(error.to_string().contains("retention period"), "{statement}: {error}");
    }
    app.stop().await;
}

#[tokio::test]
async fn reports_each_check_when_the_database_is_not_reachable() {
    let data_dir = write_settings("trading", free_port(), free_port());
    let report = engine::start(&options(&data_dir)).await.expect_err("no database listens on that port");
    let state = |name| report.checks.iter().find(|c| c.name == name).unwrap().clone();
    assert_eq!(state(CheckName::Settings).state, CheckState::Passed);
    assert_eq!(state(CheckName::LogFolder).state, CheckState::Passed);
    let database = state(CheckName::Database);
    assert_eq!(database.state, CheckState::Failed);
    assert!(database.detail.contains("connection refused"), "{}", database.detail);
    assert_eq!(state(CheckName::AlertReceiver).state, CheckState::Skipped);
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn reports_a_missing_settings_file() {
    let data_dir = std::env::temp_dir().join(format!("engine-test-{}", Uuid::new_v4().simple()));
    let report = engine::start(&options(&data_dir)).await.expect_err("there is no settings file");
    assert_eq!(report.checks[0].name, CheckName::Settings);
    assert_eq!(report.checks[0].state, CheckState::Failed);
    assert!(report.checks[0].detail.starts_with("No settings file at"), "{}", report.checks[0].detail);
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn the_started_engine_runs_on_the_built_in_trading_calendar() {
    let app = TestApp::start().await;
    let calendar = app.engine.calendar();
    assert_eq!(calendar.years.iter().map(|year| year.year).collect::<Vec<_>>(), [2026]);
    let christmas = jiff::civil::date(2026, 12, 25);
    assert_eq!(calendar.holiday(christmas).map(|holiday| holiday.name.as_str()), Some("Christmas"));
    app.stop().await;
}
