//! The app's own PostgreSQL (brief ALG-10 part C; decisions 0008 and 0034). An installed copy carries PostgreSQL and
//! runs a private cluster in its data folder, on 127.0.0.1 only: the app creates it at its first start (rule C3),
//! starts it when it opens (rule C5), starts it again if it stops while the app runs (rule C7) and stops it on Quit
//! (rule C6). The two passwords are random and kept only in the computer's key store (rule C4). `devtool db-up`
//! creates and starts the development cluster with the same [`Cluster`], so both are made the same way.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection};

use super::config::{DatabaseSettings, Secret, is_identifier};
use super::keystore::KeyStore;
use super::paths::AppPaths;

/// PostgreSQL 18 or later (decision 0008).
pub const MIN_MAJOR_VERSION: u32 = 18;
/// The cluster's administrator. The app itself logs in as the settings' user.
pub const ADMIN_USER: &str = "postgres";
/// The key store entry that holds both passwords, so they are saved and removed together.
pub const PASSWORDS_ENTRY: &str = "own-database";
/// How long a start may take (rule C5): a start after a crash first replays the write-ahead log.
pub const START_WAIT: Duration = Duration::from_secs(60);
/// Letters and digits in each random password (rule C4).
const PASSWORD_LEN: usize = 32;
/// How long setting up the app's user and database may wait for the server.
const SETUP_TIMEOUT: Duration = Duration::from_secs(10);
/// pg_ctl's own messages and the server's first words at each start, before its daily log takes over.
const START_LOG: &str = "pg_ctl.log";
/// What initdb said when it created the cluster.
const INITDB_LOG: &str = "initdb.log";
/// Added to the cluster's postgresql.conf when it is created. The log folder is relative to the cluster's folder, so
/// the file holds no path that Windows could misread (rule C9: one file a day, none deleted, decision 0010).
const CLUSTER_SETTINGS: &str = "
# Added when this cluster was created (decision 0034): this computer only, no socket file, and the server's own log
# one file a day in logs/database beside this folder, none deleted (decision 0010).
listen_addresses = '127.0.0.1'
unix_socket_directories = ''
logging_collector = on
log_directory = '../logs/database'
log_filename = 'postgresql-%Y-%m-%d.log'
log_rotation_age = 1d
log_rotation_size = 0
log_truncate_on_rotation = off
";

/// Where the PostgreSQL programs are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Programs {
    /// A folder holding pg_ctl, initdb and postgres: the copy an installed app carries, or PG_BIN.
    InFolder(PathBuf),
    /// Found on PATH (development without PG_BIN).
    OnPath,
}

impl Programs {
    /// PG_BIN when set, otherwise PATH: how development finds PostgreSQL (decision 0021).
    pub fn from_env() -> Self {
        match std::env::var_os("PG_BIN").filter(|dir| !dir.is_empty()) {
            Some(dir) => Programs::InFolder(PathBuf::from(dir)),
            None => Programs::OnPath,
        }
    }

    fn program(&self, name: &str) -> PathBuf {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        match self {
            // On Windows a folder that Rust or Tauri canonicalized starts with \\?\, and initdb and pg_ctl run postgres
            // from their own folder through the command prompt, which cannot take such a path (K-50).
            Programs::InFolder(dir) => dunce::simplified(dir).join(file),
            Programs::OnPath => PathBuf::from(file),
        }
    }

    fn command(&self, name: &str) -> Command {
        let mut command = Command::new(self.program(name));
        command.stdin(Stdio::null());
        hide_console_window(&mut command);
        command
    }
}

/// The desktop app has no console window, so on Windows each PostgreSQL program would open one of its own.
#[cfg(windows)]
fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console_window(_command: &mut Command) {}

/// Why a cluster could not be created, started or stopped, with PostgreSQL's own words where it gave any.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClusterError {
    #[error("cannot run {}: {problem}", program.display())]
    CannotRun { program: PathBuf, problem: String },
    #[error("PostgreSQL {MIN_MAJOR_VERSION} or later is needed; found {0}")]
    TooOld(String),
    #[error("{0}")]
    Create(String),
    #[error("port {0} is in use by another program")]
    PortInUse(u16),
    #[error("{0}")]
    Start(String),
    #[error("{0}")]
    Stop(String),
}

/// One PostgreSQL cluster: its programs, its folder and its port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    programs: Programs,
    data_dir: PathBuf,
    port: u16,
}

impl Cluster {
    pub fn new(programs: Programs, data_dir: PathBuf, port: u16) -> Self {
        Self { programs, data_dir, port }
    }

    /// The cluster's own folder (PostgreSQL's data directory).
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The server's own log folder: logs/database beside the cluster's folder (rule C9).
    pub fn log_dir(&self) -> PathBuf {
        self.data_dir.parent().unwrap_or(&self.data_dir).join("logs").join("database")
    }

    /// Whether the cluster has been created.
    pub fn exists(&self) -> bool {
        self.data_dir.join("PG_VERSION").is_file()
    }

    /// The programs' version line, such as "pg_ctl (PostgreSQL) 18.7"; an older PostgreSQL is refused.
    pub fn check_version(&self) -> Result<String, ClusterError> {
        let mut command = self.programs.command("pg_ctl");
        command.arg("--version");
        let text = self.run(command)?.trim().to_owned();
        let major = text
            .split_whitespace()
            .last()
            .and_then(|version| version.split('.').next())
            .and_then(|major| major.parse::<u32>().ok());
        match major {
            Some(major) if major >= MIN_MAJOR_VERSION => Ok(text),
            _ => Err(ClusterError::TooOld(text)),
        }
    }

    /// Creates the cluster (rule C3): UTF-8 with no locale, password login only (SCRAM), the administrator
    /// [`ADMIN_USER`] with `admin_password`, listening on 127.0.0.1 only, no socket file, the server's log one file a
    /// day. What initdb says goes to initdb.log in the log folder.
    pub fn create(&self, admin_password: &Secret) -> Result<(), ClusterError> {
        let parent = self.data_dir.parent().unwrap_or(&self.data_dir).to_path_buf();
        let log_dir = self.log_dir();
        for dir in [&parent, &log_dir] {
            fs::create_dir_all(dir)
                .map_err(|e| ClusterError::Create(format!("cannot create {}: {e}", dir.display())))?;
        }
        let password_file = parent.join(".initdb-password.tmp");
        write_private(&password_file, admin_password.expose())
            .map_err(|e| ClusterError::Create(format!("cannot write {}: {e}", password_file.display())))?;
        let mut command = self.programs.command("initdb");
        command
            .arg("-D")
            .arg(&self.data_dir)
            .args(["-U", ADMIN_USER, "-A", "scram-sha-256", "-E", "UTF8", "--no-locale"])
            .arg(format!("--pwfile={}", password_file.display()));
        let output = command.output();
        let _ = fs::remove_file(&password_file);
        let output = output.map_err(|e| self.cannot_run("initdb", &e))?;
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let _ = append(&log_dir.join(INITDB_LOG), &said);
        if !output.status.success() {
            return Err(ClusterError::Create(postgres_words(&said).unwrap_or_else(|| exited(&output))));
        }
        let config = self.data_dir.join("postgresql.conf");
        append(&config, CLUSTER_SETTINGS)
            .map_err(|e| ClusterError::Create(format!("cannot add the app's settings to {}: {e}", config.display())))
    }

    /// Whether the server runs (pg_ctl status).
    pub fn is_running(&self) -> Result<bool, ClusterError> {
        let mut command = self.programs.command("pg_ctl");
        command.args(["status", "-D"]).arg(&self.data_dir);
        let output = command.output().map_err(|e| self.cannot_run("pg_ctl", &e))?;
        // 0: running; 3: not running; 4: no cluster in the folder
        Ok(output.status.success())
    }

    /// Starts the server on the cluster's port and waits until it accepts connections. A port another program holds
    /// is refused before starting.
    pub fn start(&self, wait: Duration) -> Result<(), ClusterError> {
        if !port_is_free(self.port) {
            return Err(ClusterError::PortInUse(self.port));
        }
        let log_dir = self.log_dir();
        fs::create_dir_all(&log_dir)
            .map_err(|e| ClusterError::Start(format!("cannot create {}: {e}", log_dir.display())))?;
        let start_log = log_dir.join(START_LOG);
        let before = fs::metadata(&start_log).map(|meta| meta.len()).unwrap_or(0);
        let mut command = self.programs.command("pg_ctl");
        command
            .args(["start", "-w", "-t"])
            .arg(wait.as_secs().max(1).to_string())
            .arg("-D")
            .arg(&self.data_dir)
            .arg("-l")
            .arg(&start_log)
            .arg("-o")
            .arg(format!("-p {}", self.port))
            // The server takes over these handles; on Windows a pipe would keep this call waiting until it stops.
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let status = command.status().map_err(|e| self.cannot_run("pg_ctl", &e))?;
        if status.success() {
            return Ok(());
        }
        let said = read_from(&start_log, before).and_then(|text| postgres_words(&text));
        Err(ClusterError::Start(said.unwrap_or_else(|| format!("pg_ctl stopped with {status}"))))
    }

    /// Stops the server: open transactions are rolled back, nothing committed is lost (rule C6). Not running is
    /// not an error.
    pub fn stop(&self) -> Result<(), ClusterError> {
        if !self.is_running()? {
            return Ok(());
        }
        let mut command = self.programs.command("pg_ctl");
        command.args(["stop", "-w", "-t", "60", "-m", "fast", "-D"]).arg(&self.data_dir);
        let output = command.output().map_err(|e| self.cannot_run("pg_ctl", &e))?;
        if output.status.success() {
            return Ok(());
        }
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        Err(ClusterError::Stop(postgres_words(&said).unwrap_or_else(|| exited(&output))))
    }

    fn run(&self, mut command: Command) -> Result<String, ClusterError> {
        let program = PathBuf::from(command.get_program());
        let output = command
            .output()
            .map_err(|e| ClusterError::CannotRun { program: program.clone(), problem: e.to_string() })?;
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        if output.status.success() {
            Ok(said)
        } else {
            Err(ClusterError::CannotRun { program, problem: postgres_words(&said).unwrap_or_else(|| exited(&output)) })
        }
    }

    fn cannot_run(&self, name: &str, error: &std::io::Error) -> ClusterError {
        ClusterError::CannotRun { program: self.programs.program(name), problem: error.to_string() }
    }
}

/// Whether nothing listens on 127.0.0.1:`port`.
pub fn port_is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// What the app's database user may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserRights {
    /// Owns its database and nothing more: an installed copy (rule C3; K-1's owner and user split stays open).
    OwnDatabase,
    /// May also create databases: development, so the tests can make a throwaway database per run (decision 0021).
    CreateDatabases,
}

/// The app's database, its user and that user's password.
#[derive(Debug, Clone, Copy)]
pub struct AppDatabase<'a> {
    pub name: &'a str,
    pub user: &'a str,
    pub password: &'a Secret,
    pub rights: UserRights,
}

/// What [`ensure_app_database`] had to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Made {
    pub user: bool,
    pub database: bool,
}

/// Makes sure the app's user and database exist, as the administrator on 127.0.0.1:`port`.
pub async fn ensure_app_database(port: u16, admin_password: &Secret, app: &AppDatabase<'_>) -> Result<Made, String> {
    if !is_identifier(app.name) || !is_identifier(app.user) {
        return Err(format!("{:?} and {:?} must be lower-case names", app.name, app.user));
    }
    if !app.password.expose().chars().all(|c| c.is_ascii_alphanumeric()) || app.password.expose().is_empty() {
        // CREATE ROLE takes no bind parameters, so the password may hold only letters and digits.
        return Err("the database password may hold only letters and digits".to_owned());
    }
    let options = PgConnectOptions::new()
        .host("127.0.0.1")
        .port(port)
        .username(ADMIN_USER)
        .password(admin_password.expose())
        .database("postgres")
        .application_name("setup");
    let mut conn = tokio::time::timeout(SETUP_TIMEOUT, options.connect())
        .await
        .map_err(|_| format!("no answer on 127.0.0.1:{port} within {} s", SETUP_TIMEOUT.as_secs()))?
        .map_err(|e| format!("cannot log in as {ADMIN_USER}: {}", super::db::describe(&e)))?;
    let result = make_user_and_database(&mut conn, app).await;
    let _ = conn.close().await;
    result
}

async fn make_user_and_database(conn: &mut sqlx::PgConnection, app: &AppDatabase<'_>) -> Result<Made, String> {
    let mut made = Made::default();
    // A failed statement would otherwise be written to the server's log, password and all.
    sqlx::raw_sql("SET log_min_error_statement = 'panic'").execute(&mut *conn).await.map_err(|e| e.to_string())?;
    let has_user: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
        .bind(app.user)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| e.to_string())?;
    if !has_user {
        let rights = match app.rights {
            UserRights::OwnDatabase => "",
            UserRights::CreateDatabases => " CREATEDB",
        };
        // The name is checked by is_identifier and the password holds only letters and digits (checked above).
        let statement = format!("CREATE ROLE {} LOGIN{rights} PASSWORD '{}'", app.user, app.password.expose());
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement)).execute(&mut *conn).await.map_err(|e| e.to_string())?;
        made.user = true;
    }
    let has_database: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(app.name)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| e.to_string())?;
    if !has_database {
        let statement = format!("CREATE DATABASE {} OWNER {}", app.name, app.user);
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement)).execute(&mut *conn).await.map_err(|e| e.to_string())?;
        made.database = true;
    }
    Ok(made)
}

/// Why the app's own database cannot be used. Shown on the start-up check screen's Database line (rule C8), so
/// the words are for the person.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OwnDatabaseError {
    #[error("This copy has no PostgreSQL in {}. Install the app again.", .0.display())]
    NoPostgres(PathBuf),
    #[error(
        "database.own_server is true, but this copy runs from the source code and carries no PostgreSQL: set it to \
         false in {}, start the development database (just db-up), then press Retry.",
        .0.display()
    )]
    NotInstalled(PathBuf),
    #[error(
        "The key store could not be used for the app's own database ({0}). Unlock it (on Linux, the login keyring), \
         then press Retry."
    )]
    KeyStore(String),
    #[error(
        "The key store has no password for the app's own database in {}. Unlock the key store (on Linux, the login \
         keyring) and press Retry. If its entry was removed, this database cannot be opened again: to start with a \
         new, empty one, move that folder elsewhere (keep it), then press Retry.",
        .0.display()
    )]
    NoPassword(PathBuf),
    #[error("The app's own database could not be created: {problem}. See {}.", log.display())]
    Create { problem: String, log: PathBuf },
    #[error("Port {port} is in use by another program. Set another port under [database] in {}, then press Retry.", settings.display())]
    PortInUse { port: u16, settings: PathBuf },
    #[error("The app's own database did not start: {problem}. See {}.", log.display())]
    Start { problem: String, log: PathBuf },
    #[error("The app's user and database could not be set up in its own database: {0}.")]
    Setup(String),
}

/// Both passwords, kept as one key store entry (rule C4).
#[derive(Serialize, Deserialize)]
struct Passwords {
    admin: String,
    app: String,
}

impl Passwords {
    fn new() -> Self {
        let random = || Alphanumeric.sample_string(&mut rand::rng(), PASSWORD_LEN);
        Self { admin: random(), app: random() }
    }
}

/// The app's own database as the engine runs it: the cluster in the data folder and its passwords in the key
/// store. Cheap to clone.
#[derive(Debug, Clone)]
pub struct OwnDatabase {
    cluster: Cluster,
    postgres_dir: PathBuf,
    keys: KeyStore,
    settings_file: PathBuf,
    /// Whether [`OwnDatabase::open`] started the database, rather than finding it running.
    started_here: bool,
}

impl OwnDatabase {
    /// The data folder's subfolder that holds the cluster (rule C3).
    pub const FOLDER: &'static str = "database";

    /// `postgres_dir` is the PostgreSQL an installed copy carries (the folder holding bin/, lib/ and share/).
    pub fn new(postgres_dir: &Path, paths: &AppPaths, port: u16, keys: KeyStore) -> Self {
        let programs = Programs::InFolder(postgres_dir.join("bin"));
        Self {
            cluster: Cluster::new(programs, paths.data_dir.join(Self::FOLDER), port),
            postgres_dir: postgres_dir.to_path_buf(),
            keys,
            settings_file: paths.settings_file.clone(),
            started_here: false,
        }
    }

    /// The cluster's folder.
    pub fn folder(&self) -> &Path {
        self.cluster.data_dir()
    }

    /// Rules C3 to C5: creates the database when its folder is missing, starts it when it is not running and makes
    /// sure the app's user and database exist. Returns the app user's password.
    pub async fn open(&mut self, database: &DatabaseSettings) -> Result<Secret, OwnDatabaseError> {
        if !self.postgres_dir.join("bin").join(format!("pg_ctl{}", std::env::consts::EXE_SUFFIX)).is_file() {
            return Err(OwnDatabaseError::NoPostgres(self.postgres_dir.clone()));
        }
        let passwords = self.passwords().await?;
        let cluster = self.cluster.clone();
        let running = blocking(move || cluster.is_running()).await.map_err(|e| self.start_error(e))?;
        if running {
            tracing::info!(event = "db.own_running", folder = %self.folder().display(), port = self.cluster.port(), "The app's own database was already running");
        } else {
            self.start().await?;
            self.started_here = true;
        }
        let app = AppDatabase {
            name: &database.name,
            user: &database.user,
            password: &Secret::new(passwords.app.clone()),
            rights: UserRights::OwnDatabase,
        };
        let made = match ensure_app_database(self.cluster.port(), &Secret::new(passwords.admin), &app).await {
            Ok(made) => made,
            Err(problem) => {
                self.stop_if_started_here().await;
                return Err(OwnDatabaseError::Setup(problem));
            }
        };
        if made.user || made.database {
            tracing::info!(event = "db.own_prepared", user = %database.user, database = %database.name, made_user = made.user, made_database = made.database, "Made the app's user and database in its own database");
        }
        Ok(Secret::new(passwords.app))
    }

    /// The passwords from the key store; the first time, new ones are kept there before the cluster is created, so
    /// there is never a database without its passwords (rule C4).
    async fn passwords(&self) -> Result<Passwords, OwnDatabaseError> {
        let stored =
            self.keys.load_text(PASSWORDS_ENTRY).await.map_err(|e| OwnDatabaseError::KeyStore(e.to_string()))?;
        let stored = match stored {
            Some(text) => Some(
                serde_json::from_str::<Passwords>(text.expose())
                    .map_err(|_| OwnDatabaseError::KeyStore("its entry is not in the expected form".to_owned()))?,
            ),
            None => None,
        };
        if self.cluster.exists() {
            return stored.ok_or_else(|| OwnDatabaseError::NoPassword(self.folder().to_path_buf()));
        }
        let again = stored.is_some();
        let passwords = match stored {
            Some(passwords) => passwords,
            None => {
                let passwords = Passwords::new();
                let text = serde_json::to_string(&passwords).map_err(|e| OwnDatabaseError::KeyStore(e.to_string()))?;
                self.keys
                    .save_text(PASSWORDS_ENTRY, &Secret::new(text))
                    .await
                    .map_err(|e| OwnDatabaseError::KeyStore(e.to_string()))?;
                passwords
            }
        };
        self.create(&passwords, again).await?;
        Ok(passwords)
    }

    async fn create(&self, passwords: &Passwords, again: bool) -> Result<(), OwnDatabaseError> {
        let started = Instant::now();
        let cluster = self.cluster.clone();
        let admin = Secret::new(passwords.admin.clone());
        blocking(move || cluster.create(&admin)).await.map_err(|e| OwnDatabaseError::Create {
            problem: e.to_string(),
            log: self.cluster.log_dir().join(INITDB_LOG),
        })?;
        let duration_ms = elapsed_ms(started);
        if again {
            tracing::warn!(event = "db.own_created", folder = %self.folder().display(), duration_ms, again, "The app's own database folder was missing, so a new, empty database was created (the records went with the folder)");
        } else {
            tracing::info!(event = "db.own_created", folder = %self.folder().display(), duration_ms, again, "Created the app's own database");
        }
        Ok(())
    }

    async fn start(&self) -> Result<(), OwnDatabaseError> {
        let started = Instant::now();
        let cluster = self.cluster.clone();
        blocking(move || cluster.start(START_WAIT)).await.map_err(|e| self.start_error(e))?;
        tracing::info!(event = "db.own_started", folder = %self.folder().display(), port = self.cluster.port(), duration_ms = elapsed_ms(started), "Started the app's own database");
        Ok(())
    }

    fn start_error(&self, error: ClusterError) -> OwnDatabaseError {
        match error {
            ClusterError::PortInUse(port) => OwnDatabaseError::PortInUse { port, settings: self.settings_file.clone() },
            other => OwnDatabaseError::Start { problem: other.to_string(), log: self.cluster.log_dir() },
        }
    }

    /// Rule C7: starts the database again when it stopped while the app runs; the health monitor calls this when
    /// the database stops answering. Returns whether it was started again.
    pub async fn start_if_stopped(&self) -> bool {
        let cluster = self.cluster.clone();
        match blocking(move || cluster.is_running()).await {
            Ok(true) => false,
            Ok(false) => match self.start().await {
                Ok(()) => {
                    tracing::warn!(event = "db.own_restarted", folder = %self.folder().display(), port = self.cluster.port(), "The app's own database had stopped; started it again");
                    true
                }
                Err(e) => {
                    tracing::error!(event = "db.own_restart_failed", folder = %self.folder().display(), problem = %e, "The app's own database had stopped and could not be started again");
                    false
                }
            },
            Err(e) => {
                tracing::error!(event = "db.own_status_failed", problem = %e, "Could not tell whether the app's own database runs");
                false
            }
        }
    }

    /// Rules C6 and S3 (K-73): after a start-up that failed later on, stops the database if that start-up started it. A
    /// database that was already running is left alone: another copy of the app may be working on it.
    pub async fn stop_if_started_here(&self) {
        if self.started_here {
            self.stop().await;
        } else {
            tracing::info!(event = "db.own_left_running", folder = %self.folder().display(), port = self.cluster.port(), "Left the app's own database running: it already ran before this start-up");
        }
    }

    /// Rule C6: stops the database after the engine has stopped (Quit).
    pub async fn stop(&self) {
        let started = Instant::now();
        let cluster = self.cluster.clone();
        match blocking(move || cluster.stop()).await {
            Ok(()) => {
                tracing::info!(event = "db.own_stopped", folder = %self.folder().display(), duration_ms = elapsed_ms(started), "Stopped the app's own database");
            }
            Err(e) => {
                tracing::error!(event = "db.own_stop_failed", folder = %self.folder().display(), problem = %e, "Could not stop the app's own database");
            }
        }
    }
}

/// Runs a cluster call off the async workers: the PostgreSQL programs answer when they are done.
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, ClusterError> + Send + 'static,
) -> Result<T, ClusterError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| ClusterError::Start(e.to_string()))?
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A file only this user can read, written new: the administrator's password for initdb.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let _ = fs::remove_file(path);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

fn append(path: &Path, text: &str) -> std::io::Result<()> {
    fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(text.as_bytes())
}

/// What a file holds after its first `from` bytes: the lines a start added to the start log.
fn read_from(path: &Path, from: u64) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// PostgreSQL's own words for a failure: its last FATAL or error line, otherwise its last line.
fn postgres_words(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let line = lines
        .iter()
        .rev()
        .find_map(|line| line.split_once("FATAL:").map(|(_, words)| words.trim()))
        .or_else(|| lines.iter().rev().find_map(|line| line.split_once("error:").map(|(_, words)| words.trim())))
        .or_else(|| lines.last().copied())?;
    Some(line.chars().take(300).collect())
}

fn exited(output: &Output) -> String {
    format!("stopped with {}", output.status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c8_takes_postgres_own_words_for_a_failure() {
        let start_log = "2026-12-16 10:00:00 IST [12] LOG:  could not bind IPv4 address \"127.0.0.1\": Address already in use\n\
                         2026-12-16 10:00:00 IST [12] HINT:  Is another postmaster already running on port 54330?\n\
                         2026-12-16 10:00:00 IST [12] FATAL:  could not create any TCP/IP sockets\n\
                         2026-12-16 10:00:00 IST [12] LOG:  database system is shut down\n";
        assert_eq!(postgres_words(start_log).as_deref(), Some("could not create any TCP/IP sockets"));
        let initdb = "The files belonging to this database system will be owned by user \"op\".\n\
                      initdb: error: could not create directory \"/x/database\": Permission denied\n";
        assert_eq!(
            postgres_words(initdb).as_deref(),
            Some("could not create directory \"/x/database\": Permission denied")
        );
        assert_eq!(postgres_words("pg_ctl: no server running\n").as_deref(), Some("pg_ctl: no server running"));
        assert_eq!(postgres_words(" \n"), None);
    }

    #[test]
    fn c4_new_passwords_are_32_random_letters_and_digits() {
        let (first, second) = (Passwords::new(), Passwords::new());
        for password in [&first.admin, &first.app, &second.admin] {
            assert_eq!(password.len(), PASSWORD_LEN);
            assert!(password.chars().all(|c| c.is_ascii_alphanumeric()), "{password}");
        }
        assert_ne!(first.admin, first.app);
        assert_ne!(first.admin, second.admin);
    }

    #[test]
    fn c9_the_server_log_folder_is_logs_database_beside_the_cluster() {
        let cluster = Cluster::new(Programs::OnPath, PathBuf::from("data folder").join("database"), 54330);
        assert_eq!(cluster.log_dir(), PathBuf::from("data folder").join("logs").join("database"));
        assert!(CLUSTER_SETTINGS.contains("log_directory = '../logs/database'"));
    }

    #[test]
    fn programs_are_found_in_their_folder_or_on_path() {
        let suffix = std::env::consts::EXE_SUFFIX;
        let folder = Programs::InFolder(PathBuf::from("pg").join("bin"));
        assert_eq!(folder.program("pg_ctl"), PathBuf::from("pg").join("bin").join(format!("pg_ctl{suffix}")));
        assert_eq!(Programs::OnPath.program("initdb"), PathBuf::from(format!("initdb{suffix}")));
    }

    /// K-50: initdb and pg_ctl run postgres through the command prompt, which cannot take a \\?\ path.
    #[cfg(windows)]
    #[test]
    fn k50_programs_in_a_canonical_windows_folder_run_from_its_plain_path() {
        let folder = Programs::InFolder(PathBuf::from(r"\\?\C:\Users\me\AppData\Local\App\postgresql\bin"));
        assert_eq!(folder.program("initdb"), PathBuf::from(r"C:\Users\me\AppData\Local\App\postgresql\bin\initdb.exe"));
    }

    #[test]
    fn c2_a_port_in_use_is_not_free() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!port_is_free(port));
        drop(listener);
    }
}
