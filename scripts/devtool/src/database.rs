//! `devtool db-up` / `db-down`: the project-local development PostgreSQL (decision 0021; decision 0023, pick 5).
//! PostgreSQL 18 comes from PG_BIN or PATH; the cluster lives in .dev/postgres and listens on 127.0.0.1:54329 only.
//! It is created and started by the engine's own-database code, so it is made as an installed copy's is (brief
//! ALG-10 rule C3); only its user may also create databases, for the tests.

use std::path::Path;
use std::time::Duration;

use engine::platform::config::Secret;
use engine::platform::own_database::{self, AppDatabase, Cluster, Programs, UserRights};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection};

use super::setup::DEV_DIR;

const PORT: u16 = 54329;
const APP_DATABASE: &str = "trading";
const APP_USER: &str = "trading";

fn cluster() -> Cluster {
    Cluster::new(Programs::from_env(), Path::new(DEV_DIR).join("postgres").join("data"), PORT)
}

pub fn up() -> Result<(), String> {
    let password = Secret::new(super::env_var("APP_DB_PASSWORD")?);
    if !password.expose().chars().all(|c| c.is_ascii_alphanumeric()) {
        // The password goes into a CREATE ROLE statement, which takes no parameters.
        return Err("APP_DB_PASSWORD may hold only letters and digits for the dev database".to_owned());
    }
    let cluster = cluster();
    cluster.check_version().map_err(|e| with_hint(&e.to_string()))?;
    if !cluster.exists() {
        cluster.create(&password).map_err(|e| format!("cannot create the dev database cluster: {e}"))?;
        println!("Created the dev database cluster in {}.", cluster.data_dir().display());
    }
    if cluster.is_running().map_err(|e| e.to_string())? {
        println!("The dev database is already running on 127.0.0.1:{PORT}.");
    } else {
        cluster.start(own_database::START_WAIT).map_err(|e| {
            format!("cannot start the dev database: {e}\nSee {} for the server's own messages.", log_dir(&cluster))
        })?;
        println!("Started the dev database on 127.0.0.1:{PORT}.");
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    // The same password for the administrator and the app's user, both from .env (development only).
    let app =
        AppDatabase { name: APP_DATABASE, user: APP_USER, password: &password, rights: UserRights::CreateDatabases };
    let made = runtime.block_on(own_database::ensure_app_database(PORT, &password, &app))?;
    if made.user {
        println!("Created the database user {APP_USER}.");
    }
    if made.database {
        println!("Created the database {APP_DATABASE}.");
    }
    println!("The dev database is ready: {APP_DATABASE} on 127.0.0.1:{PORT}, user {APP_USER}.");
    Ok(())
}

fn log_dir(cluster: &Cluster) -> String {
    cluster.log_dir().display().to_string()
}

fn with_hint(problem: &str) -> String {
    format!("{problem}. Install PostgreSQL {} or set PG_BIN to its bin folder.", own_database::MIN_MAJOR_VERSION)
}

/// `devtool test-db create` prints the name of a new empty database for one test run; `devtool test-db drop NAME`
/// removes it. Only names of this form are accepted, so the dev database itself can never be dropped here.
pub fn test_db(args: &[String]) -> Result<(), String> {
    let password = super::env_var("APP_DB_PASSWORD")?;
    let (statement, created) = match args {
        [action] if action == "create" => {
            let name = format!("{TEST_DATABASE_PREFIX}{}", super::random_secret());
            (format!("CREATE DATABASE {name}"), Some(name))
        }
        [action, name] if action == "drop" && is_test_database(name) => {
            (format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"), None)
        }
        [action, name] if action == "drop" => {
            return Err(format!("{name} is not a test database name ({TEST_DATABASE_PREFIX} and 32 hex digits)"));
        }
        _ => return Err("usage: devtool test-db create | test-db drop NAME".to_owned()),
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let options = PgConnectOptions::new()
            .host("127.0.0.1")
            .port(PORT)
            .username(APP_USER)
            .password(&password)
            .database(APP_DATABASE);
        let mut conn = tokio::time::timeout(Duration::from_secs(10), options.connect())
            .await
            .map_err(|_| "the dev database did not answer within 10 s".to_owned())?
            .map_err(|e| format!("cannot connect to the dev database (just db-up): {e}"))?;
        // The name is generated here or checked by is_test_database, so it is safe in the statement.
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement)).execute(&mut conn).await.map_err(|e| e.to_string())?;
        conn.close().await.map_err(|e| e.to_string())
    })?;
    if let Some(name) = created {
        println!("{name}");
    }
    Ok(())
}

/// Throwaway databases of the end-to-end test.
const TEST_DATABASE_PREFIX: &str = "trading_e2e_";

fn is_test_database(name: &str) -> bool {
    name.strip_prefix(TEST_DATABASE_PREFIX)
        .is_some_and(|rest| rest.len() == 32 && rest.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')))
}

pub fn down() -> Result<(), String> {
    let cluster = cluster();
    if !cluster.exists() || !cluster.is_running().map_err(|e| e.to_string())? {
        println!("The dev database is not running.");
        return Ok(());
    }
    cluster.stop().map_err(|e| format!("cannot stop the dev database: {e}"))?;
    println!("Stopped the dev database.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_test_database_names_may_be_dropped() {
        assert!(is_test_database("trading_e2e_0123456789abcdef0123456789abcdef"));
        for name in
            ["trading", "trading_e2e_", "trading_e2e_0123", "trading_e2e_0123456789ABCDEF0123456789ABCDEF", "postgres"]
        {
            assert!(!is_test_database(name), "{name}");
        }
        assert!(!is_test_database("trading_e2e_0123456789abcdef0123456789abcdef; DROP DATABASE trading"));
    }
}
