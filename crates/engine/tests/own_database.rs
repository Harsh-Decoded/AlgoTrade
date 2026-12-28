//! An installed copy's own database (brief ALG-10 part C) against real PostgreSQL 18 programs, in a data folder whose
//! path holds a space: created at the first start, started, stopped on Quit, started again when it stops while the
//! app runs, and the words of the start-up check screen when it cannot be used. PostgreSQL comes from PG_BIN or PATH,
//! as for `just db-up`; the passwords stay in a memory key store, never the computer's.

mod support;

use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::clock::{Clock, ManualClock};
use engine::platform::config::{self, DatabaseServer, DatabaseSettings, Secret};
use engine::platform::keystore::{KeyStore, KeyStoreKind};
use engine::platform::own_database::{Cluster, OwnDatabase, OwnDatabaseError, PASSWORDS_ENTRY, Programs};
use engine::platform::paths::AppPaths;
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection, PgConnection};
use support::{Build, free_port, monday_at};
use uuid::Uuid;

/// The PostgreSQL folder (holding bin/, lib/ and share/): PG_BIN's parent, or the folder above pg_ctl on PATH. Both are
/// canonical, as an installed copy's folder is: Tauri canonicalizes the app's own path, so on Windows the folder it
/// gives starts with \\?\ (K-50).
fn postgres_dir() -> PathBuf {
    if let Some(bin) = std::env::var_os("PG_BIN").filter(|bin| !bin.is_empty()) {
        let bin = PathBuf::from(bin).canonicalize().expect("PG_BIN names a folder");
        return bin.parent().expect("PG_BIN names a bin folder").to_path_buf();
    }
    let pg_ctl = format!("pg_ctl{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(&pg_ctl))
        .find(|path| path.is_file())
        .and_then(|path| path.canonicalize().ok())
        .and_then(|path| Some(path.parent()?.parent()?.to_path_buf()))
        .expect("these tests need PostgreSQL 18: set PG_BIN to its bin folder or put pg_ctl on PATH, as for just db-up")
}

/// A new data folder whose path holds a space.
fn data_folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("own database {}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn database_settings(port: u16) -> DatabaseSettings {
    DatabaseSettings {
        host: "127.0.0.1".into(),
        port,
        name: "trading".into(),
        user: "trading".into(),
        connect_timeout: Duration::from_secs(5),
        server: DatabaseServer::Own { key_store: KeyStoreKind::Memory },
    }
}

fn cluster(data_dir: &Path, port: u16) -> Cluster {
    Cluster::new(Programs::InFolder(postgres_dir().join("bin")), data_dir.join(OwnDatabase::FOLDER), port)
}

async fn log_in(port: u16, password: &Secret) -> PgConnection {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(port)
        .username("trading")
        .password(password.expose())
        .database("trading")
        .connect()
        .await
        .expect("the app's user logs in to its own database")
}

#[tokio::test]
async fn c3_c5_c6_creates_starts_and_stops_its_own_database_and_keeps_its_records() {
    let dir = data_folder();
    let paths = AppPaths::new(&dir);
    let port = free_port();
    let keys = KeyStore::for_database(KeyStoreKind::Memory, "Engine test");
    let mut own = OwnDatabase::new(&postgres_dir(), &paths, port, keys.clone());
    let settings = database_settings(port);

    // Rules C3 and C4: the first open creates the cluster with random passwords kept in the key store, and starts it.
    let password = own.open(&settings).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(password.expose().len(), 32);
    assert!(paths.data_dir.join("database").join("PG_VERSION").is_file());
    let stored = keys.load_text(PASSWORDS_ENTRY).await.unwrap().expect("both passwords are in the key store");
    assert!(stored.expose().contains(password.expose()));
    let mut conn = log_in(port, &password).await;
    let (user, may_create_databases): (String, bool) =
        sqlx::query_as("SELECT current_user::text, rolcreatedb FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!((user.as_str(), may_create_databases), ("trading", false), "rule C3: no CREATEDB");
    let listening: String =
        sqlx::query_scalar("SELECT current_setting('listen_addresses')").fetch_one(&mut conn).await.unwrap();
    assert_eq!(listening, "127.0.0.1");
    sqlx::raw_sql("CREATE TABLE kept (note text); INSERT INTO kept VALUES ('still here')")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    // Rule C9: the server's own log, one file a day, in logs/database.
    let logs: Vec<String> = std::fs::read_dir(dir.join("logs").join("database"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(logs.iter().any(|name| name.starts_with("postgresql-") && name.ends_with(".log")), "{logs:?}");

    // Rule C6: stopped on Quit; rule C5: started again at the next start, with the records still there.
    own.stop().await;
    assert!(!cluster(&dir, port).is_running().unwrap());
    let again = own.open(&settings).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.expose(), password.expose());
    let mut conn = log_in(port, &again).await;
    let note: String = sqlx::query_scalar("SELECT note FROM kept").fetch_one(&mut conn).await.unwrap();
    assert_eq!(note, "still here");
    conn.close().await.unwrap();
    own.stop().await;

    // Rule C8: a key store without the passwords, a port another program holds, no PostgreSQL in the copy.
    let mut forgotten =
        OwnDatabase::new(&postgres_dir(), &paths, port, KeyStore::for_database(KeyStoreKind::Memory, "Engine test"));
    let error = forgotten.open(&settings).await.unwrap_err();
    assert_eq!(error, OwnDatabaseError::NoPassword(dir.join("database")));
    assert!(error.to_string().contains("has no password for the app's own database"), "{error}");
    let other_program = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = other_program.local_addr().unwrap().port();
    let mut blocked = OwnDatabase::new(&postgres_dir(), &paths, taken, keys.clone());
    let error = blocked.open(&database_settings(taken)).await.unwrap_err();
    assert_eq!(error, OwnDatabaseError::PortInUse { port: taken, settings: paths.settings_file.clone() });
    assert!(error.to_string().starts_with(&format!("Port {taken} is in use by another program.")), "{error}");
    drop(other_program);
    let mut damaged = OwnDatabase::new(&dir.join("no postgresql"), &paths, port, keys);
    let error = damaged.open(&settings).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("This copy has no PostgreSQL in {}. Install the app again.", dir.join("no postgresql").display())
    );

    // The app log of this test process may still be open in one of these folders (Windows keeps open files).
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn c5_c6_c7_an_installed_copy_runs_on_its_own_database_starts_it_again_and_stops_it_on_quit() {
    let dir = data_folder();
    let db_port = free_port();
    let receiver_port = free_port();
    // The first settings, with the memory key store everywhere so the computer's own store is never touched.
    let first = config::first_settings(db_port)
        .replace("key_store = \"system\"", "key_store = \"memory\"")
        .replace("port = 8442", &format!("port = {receiver_port}"));
    std::fs::write(dir.join("settings.toml"), first).unwrap();
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(monday_at(11, 24, 5)));
    let mut options = support::options(&dir, Build::Installed, Some(clock));
    options.postgres = Some(postgres_dir());

    let engine = engine::start(&options).await.unwrap_or_else(|report| panic!("start-up failed: {report:#?}"));
    assert!(engine.about().database.ends_with(&format!("on 127.0.0.1:{db_port}")), "{}", engine.about().database);
    let own = cluster(&dir, db_port);
    assert!(own.is_running().unwrap());

    // Rule C7: the database stopped behind the app's back is started again at the next database check.
    own.stop().unwrap();
    engine.check_database_now();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !own.is_running().unwrap() {
        assert!(Instant::now() < deadline, "the app did not start its own database again");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    // Rule C6: Quit stops the engine, then the database.
    engine.shutdown().await;
    assert!(!own.is_running().unwrap(), "Quit stops the app's own database");
    // The app log of this test process may still be open in one of these folders (Windows keeps open files).
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings of a first start on this database port and alert port, with the memory key store everywhere.
fn write_settings(dir: &Path, db_port: u16, receiver_port: u16) {
    let first = config::first_settings(db_port)
        .replace("key_store = \"system\"", "key_store = \"memory\"")
        .replace("port = 8442", &format!("port = {receiver_port}"));
    std::fs::write(dir.join("settings.toml"), first).unwrap();
}

/// A start-up that gets as far as the alert port, which another program (or the running copy) holds.
async fn fail_on_the_alert_port(options: &engine::EngineOptions) {
    let report = engine::start(options).await.unwrap_err();
    let state = |name| report.checks.iter().find(|check| check.name == name).unwrap().state;
    assert_eq!(state(engine::CheckName::Database), engine::CheckState::Passed, "{report:#?}");
    assert_eq!(state(engine::CheckName::AlertReceiver), engine::CheckState::Failed, "{report:#?}");
}

/// Brief ALG-21 rule S3 (K-73): on 2026-12-23 a second start of the app found the database of the running copy, failed
/// on the taken alert port and stopped that database.
#[tokio::test]
async fn s3_a_failed_start_up_leaves_a_database_running_that_it_did_not_start() {
    let dir = data_folder();
    let port = free_port();
    let keys = KeyStore::for_database(KeyStoreKind::Memory, "Engine test");
    let settings = database_settings(port);
    let running_receiver = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut running_copy = OwnDatabase::new(&postgres_dir(), &AppPaths::new(&dir), port, keys.clone());
    let password = running_copy.open(&settings).await.unwrap_or_else(|e| panic!("{e}"));
    let mut conn = log_in(port, &password).await;

    write_settings(&dir, port, running_receiver.local_addr().unwrap().port());
    let mut options = support::options(&dir, Build::Installed, None);
    options.postgres = Some(postgres_dir());
    options.database_keys = Some(keys);
    fail_on_the_alert_port(&options).await;
    let answer: i32 = sqlx::query_scalar("SELECT 1").fetch_one(&mut conn).await.expect("the running copy goes on");
    assert_eq!(answer, 1);
    conn.close().await.unwrap();

    running_copy.stop().await;
    assert!(!cluster(&dir, port).is_running().unwrap());
    // The app log of this test process may still be open in one of these folders (Windows keeps open files).
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rules C6 and S3: a start-up that starts the database and then fails on a taken alert port stops it again.
#[tokio::test]
async fn s3_c6_a_failed_start_up_stops_the_database_it_started() {
    let dir = data_folder();
    let db_port = free_port();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    write_settings(&dir, db_port, taken.local_addr().unwrap().port());
    let mut options = support::options(&dir, Build::Installed, None);
    options.postgres = Some(postgres_dir());

    fail_on_the_alert_port(&options).await;
    let own = cluster(&dir, db_port);
    assert!(own.exists() && !own.is_running().unwrap(), "the database it started is stopped");
    // The app log of this test process may still be open in one of these folders (Windows keeps open files).
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn c8_a_start_up_without_a_copy_of_postgresql_says_so_on_the_database_line() {
    let dir = data_folder();
    let first = config::first_settings(free_port())
        .replace("key_store = \"system\"", "key_store = \"memory\"")
        .replace("port = 8442", &format!("port = {}", free_port()));
    std::fs::write(dir.join("settings.toml"), first).unwrap();
    let mut options = support::options(&dir, Build::Installed, None);
    let from_source = engine::start(&options).await.unwrap_err();
    let database = from_source.checks.iter().find(|check| check.name == engine::CheckName::Database).unwrap();
    assert!(database.detail.starts_with("database.own_server is true, but this copy runs from the source code"));
    options.postgres = Some(dir.join("postgresql"));
    let damaged = engine::start(&options).await.unwrap_err();
    let database = damaged.checks.iter().find(|check| check.name == engine::CheckName::Database).unwrap();
    assert_eq!(database.state, engine::CheckState::Failed);
    assert!(database.detail.starts_with("This copy has no PostgreSQL in"), "{}", database.detail);
    // The app log of this test process may still be open in one of these folders (Windows keeps open files).
    let _ = std::fs::remove_dir_all(&dir);
}
