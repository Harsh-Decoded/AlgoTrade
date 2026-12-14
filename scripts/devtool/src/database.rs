//! `devtool db-up` / `db-down`: the project-local development PostgreSQL (decision 0021; decision 0023, pick 5).
//! PostgreSQL 18 comes from PG_BIN or PATH; the cluster lives in .dev/postgres and listens on 127.0.0.1:54329 only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection};

use super::setup::DEV_DIR;

const PORT: u16 = 54329;
const APP_DATABASE: &str = "trading";
const APP_USER: &str = "trading";
const MIN_MAJOR_VERSION: u32 = 18;

fn cluster_dir() -> PathBuf {
    Path::new(DEV_DIR).join("postgres")
}

fn data_dir() -> PathBuf {
    cluster_dir().join("data")
}

pub fn up() -> Result<(), String> {
    let password = super::env_var("APP_DB_PASSWORD")?;
    if !password.chars().all(|c| c.is_ascii_alphanumeric()) {
        // The password goes into a CREATE ROLE statement, which takes no parameters.
        return Err("APP_DB_PASSWORD may hold only letters and digits for the dev database".to_owned());
    }
    check_version()?;
    if !data_dir().join("PG_VERSION").exists() {
        create_cluster(&password)?;
    }
    if is_running()? {
        println!("The dev database is already running on 127.0.0.1:{PORT}.");
    } else {
        let log = cluster_dir().join("server.log");
        run(pg_tool("pg_ctl").args(["start", "-w", "-t", "30", "-D"]).arg(data_dir()).arg("-l").arg(&log))
            .map_err(|e| format!("{e}\nSee {} for the server's own messages.", log.display()))?;
        println!("Started the dev database on 127.0.0.1:{PORT}.");
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(create_app_database(&password))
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
    if !data_dir().join("PG_VERSION").exists() || !is_running()? {
        println!("The dev database is not running.");
        return Ok(());
    }
    run(pg_tool("pg_ctl").args(["stop", "-w", "-m", "fast", "-D"]).arg(data_dir()))?;
    println!("Stopped the dev database.");
    Ok(())
}

/// A PostgreSQL program from PG_BIN when set, otherwise from PATH.
fn pg_tool(name: &str) -> Command {
    let program = match std::env::var_os("PG_BIN") {
        Some(dir) => PathBuf::from(dir).join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        None => PathBuf::from(name),
    };
    Command::new(program)
}

fn run(command: &mut Command) -> Result<String, String> {
    let shown = format!("{command:?}");
    let output = command.output().map_err(|e| {
        format!("cannot run {shown}: {e}. Install PostgreSQL {MIN_MAJOR_VERSION} or set PG_BIN to its bin folder.")
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{shown} failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn check_version() -> Result<(), String> {
    // "pg_ctl (PostgreSQL) 18.7"
    let text = run(pg_tool("pg_ctl").arg("--version"))?;
    let major = text
        .split_whitespace()
        .last()
        .and_then(|version| version.split('.').next())
        .and_then(|major| major.parse::<u32>().ok())
        .ok_or_else(|| format!("cannot read the PostgreSQL version from {text:?}"))?;
    if major < MIN_MAJOR_VERSION {
        return Err(format!("PostgreSQL {MIN_MAJOR_VERSION} or later is needed; found {}", text.trim()));
    }
    Ok(())
}

fn create_cluster(password: &str) -> Result<(), String> {
    fs::create_dir_all(cluster_dir()).map_err(|e| e.to_string())?;
    let password_file = cluster_dir().join("initdb-password.tmp");
    fs::write(&password_file, password).map_err(|e| e.to_string())?;
    let created = run(pg_tool("initdb")
        .arg("-D")
        .arg(data_dir())
        .args(["-U", "postgres", "-A", "scram-sha-256", "-E", "UTF8", "--no-locale"])
        .arg(format!("--pwfile={}", password_file.display())));
    let _ = fs::remove_file(&password_file);
    created?;
    // Loopback only, on the project port, without a Unix socket folder (none is writable everywhere).
    let settings = format!(
        "\n# Development cluster settings written by devtool db-up\nport = {PORT}\nlisten_addresses = '127.0.0.1'\nunix_socket_directories = ''\n"
    );
    let config = data_dir().join("postgresql.conf");
    let mut text = fs::read_to_string(&config).map_err(|e| e.to_string())?;
    text.push_str(&settings);
    fs::write(&config, text).map_err(|e| e.to_string())?;
    println!("Created the dev database cluster in {}.", data_dir().display());
    Ok(())
}

fn is_running() -> Result<bool, String> {
    // pg_ctl status exits 0 when running and 3 when not.
    let output = pg_tool("pg_ctl")
        .args(["status", "-D"])
        .arg(data_dir())
        .output()
        .map_err(|e| format!("cannot run pg_ctl: {e}"))?;
    Ok(output.status.success())
}

/// Creates the app's user and database when missing. The user may create databases so the integration tests can
/// make a throwaway database per run (development only).
async fn create_app_database(password: &str) -> Result<(), String> {
    let options = PgConnectOptions::new()
        .host("127.0.0.1")
        .port(PORT)
        .username("postgres")
        .password(password)
        .database("postgres");
    let mut conn = tokio::time::timeout(Duration::from_secs(10), options.connect())
        .await
        .map_err(|_| "the dev database did not answer within 10 s".to_owned())?
        .map_err(|e| format!("cannot connect to the dev database as postgres: {e}"))?;
    let has_user: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
        .bind(APP_USER)
        .fetch_one(&mut conn)
        .await
        .map_err(|e| e.to_string())?;
    if !has_user {
        // CREATE ROLE takes no bind parameters; `up` has checked that the password holds only letters and digits.
        let statement = format!("CREATE ROLE {APP_USER} LOGIN CREATEDB PASSWORD '{password}'");
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement)).execute(&mut conn).await.map_err(|e| e.to_string())?;
        println!("Created the database user {APP_USER}.");
    }
    let has_database: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(APP_DATABASE)
        .fetch_one(&mut conn)
        .await
        .map_err(|e| e.to_string())?;
    if !has_database {
        sqlx::raw_sql("CREATE DATABASE trading OWNER trading").execute(&mut conn).await.map_err(|e| e.to_string())?;
        println!("Created the database {APP_DATABASE}.");
    }
    conn.close().await.map_err(|e| e.to_string())?;
    println!("The dev database is ready: {APP_DATABASE} on 127.0.0.1:{PORT}, user {APP_USER}.");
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
