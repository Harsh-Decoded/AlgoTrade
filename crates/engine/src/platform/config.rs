//! Settings, typed and checked at start-up (standard 14.2): a missing or wrong value stops start-up with a message that
//! names the key. Plain settings live in `settings.toml` in the data folder; secrets come only from environment
//! variables or the computer's key store, never from the file (standard 10.2). Every key is documented in
//! `config/settings.example.toml`, which is also an installed copy's first settings file (brief ALG-10 rule C2).

use std::fmt;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use domain::alert_address::LETS_ENCRYPT_DIRECTORY;

use super::keystore::KeyStoreKind;

/// The database password (secret) when the database is not the app's own (development).
pub const DB_PASSWORD_VAR: &str = "APP_DB_PASSWORD";
/// The documented settings: every key with its default. An installed copy's first settings file is written from it.
pub const EXAMPLE_SETTINGS: &str = include_str!("../../../../config/settings.example.toml");
/// The first port tried for an installed copy's own database (brief ALG-10 rule C2); 54329 stays the development
/// database's, so both can run on one computer.
pub const OWN_SERVER_FIRST_PORT: u16 = 54330;
/// How many ports from [`OWN_SERVER_FIRST_PORT`] are tried.
const OWN_SERVER_PORTS: u16 = 100;
/// The secret code of the DEMO strategy used to try the alert path in development builds (decision 0023, pick 3;
/// brief ALG-7 rule A13).
pub const DEMO_SECRET_VAR: &str = "APP_DEMO_SECRET";
/// The shortest DEMO secret accepted; `just setup` writes 32 random hexadecimal characters.
pub const MIN_SECRET_LEN: usize = 16;

/// A secret value from the environment. `Debug` never shows it.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself, for the one place that needs it (a connection or a comparison).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Paper or live: a strategy run's mode (brief ALG-9 B1, decision 0037), and the mode the app's own lines carry. The
/// settings file says paper and nothing else: a run is made live only by the owner on its screens, behind the header's
/// Live switch (rule A5, decision 0016), so no setting here can send a live order (standard 14.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradingMode {
    #[default]
    Paper,
    Live,
}

impl TradingMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            TradingMode::Paper => "paper",
            TradingMode::Live => "live",
        }
    }

    /// A stored or sent mode (`paper` or `live`).
    pub fn parse(text: &str) -> Option<Self> {
        [TradingMode::Paper, TradingMode::Live].into_iter().find(|mode| mode.as_str() == text)
    }

    pub const fn is_live(self) -> bool {
        matches!(self, TradingMode::Live)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [LogLevel::Trace, LogLevel::Debug, LogLevel::Info, LogLevel::Warn, LogLevel::Error]
            .into_iter()
            .find(|level| level.as_str() == text)
    }
}

/// The checked settings.
#[derive(Debug, Clone)]
pub struct Settings {
    pub mode: TradingMode,
    pub log_level: LogLevel,
    pub database: DatabaseSettings,
    pub receiver: ReceiverSettings,
    /// Rule A13 (brief ALG-7): the DEMO strategy's secret code, from the environment; used only by development builds.
    pub demo_secret: Option<Secret>,
    pub market_data: MarketDataSettings,
    pub accounts: AccountsSettings,
    pub strategies: StrategiesSettings,
    pub alert_address: AlertAddressSettings,
}

/// Alert address settings (brief ALG-7 part 7b). The domain, the port on this PC and the allowed senders are set on the
/// TradingView alerts screen, not here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertAddressSettings {
    /// Where the Let's Encrypt account key and each certificate's private key are kept (rule F8).
    pub key_store: KeyStoreKind,
    /// The certificate authority's directory: Let's Encrypt, or the pretend one in development and tests.
    pub acme_directory: String,
}

/// Whether a certificate authority's directory may be used: an https:// address, or plain http:// only on this
/// computer (the pretend certificate authority of the tests and of development).
pub fn acme_directory_allowed(directory: &str) -> bool {
    let Ok(url) = url::Url::parse(directory) else {
        return false;
    };
    let on_this_computer = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    url.scheme() == "https" || (url.scheme() == "http" && on_this_computer)
}

/// Strategy settings (brief ALG-7). The strategies themselves are entered on the Strategies screen, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrategiesSettings {
    /// Where each strategy's secret code is kept (rule A10).
    pub key_store: KeyStoreKind,
}

/// Client account settings (brief ALG-6). The accounts themselves, their servers and keys are entered on the Client
/// accounts screen, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountsSettings {
    /// Where each account's key, secret and day's session are kept (rules A4 and B4).
    pub key_store: KeyStoreKind,
}

/// Market Data settings (brief ALG-5). The provider, server and keys are entered on the Market Data screen, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarketDataSettings {
    /// Where the key and secret are kept (rule K2).
    pub key_store: KeyStoreKind,
}

#[derive(Debug, Clone)]
pub struct DatabaseSettings {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub user: String,
    pub connect_timeout: Duration,
    pub server: DatabaseServer,
}

/// Who runs the database server (brief ALG-10 rule C1).
#[derive(Debug, Clone)]
pub enum DatabaseServer {
    /// Started by someone else, such as the development database of "just db-up"; the password comes from
    /// APP_DB_PASSWORD.
    External { password: Secret },
    /// The app's own server in its data folder (an installed copy, decision 0034): the app creates, starts and stops
    /// it, and its passwords are in this key store (rule C4).
    Own { key_store: KeyStoreKind },
}

impl DatabaseSettings {
    /// Such as "127.0.0.1:54329".
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiverSettings {
    pub address: SocketAddr,
}

impl ReceiverSettings {
    /// The only path the receiver answers.
    pub const PATH: &'static str = "/hooks/tradingview";

    /// Such as "127.0.0.1:8442/hooks/tradingview".
    pub fn display(&self) -> String {
        format!("{}{}", self.address, Self::PATH)
    }
}

/// Why the settings cannot be used. Shown on the start-up check screen, so the words are for the person.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("No settings file at {}.", .0.display())]
    Missing(PathBuf),
    #[error("Cannot read {}: {source}.", path.display())]
    Unreadable { path: PathBuf, source: std::io::Error },
    #[error("{} has problems: {}.", path.display(), problems.join("; "))]
    Invalid { path: PathBuf, problems: Vec<String> },
}

/// Reads and checks the settings file; `env` looks up environment variables (a parameter so tests need not change
/// the process environment).
pub fn load(path: &Path, env: &dyn Fn(&str) -> Option<String>) -> Result<Settings, SettingsError> {
    let text = std::fs::read_to_string(path).map_err(|source| match source.kind() {
        std::io::ErrorKind::NotFound => SettingsError::Missing(path.to_path_buf()),
        _ => SettingsError::Unreadable { path: path.to_path_buf(), source },
    })?;
    parse(&text, env).map_err(|problems| SettingsError::Invalid { path: path.to_path_buf(), problems })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    trading: TradingFile,
    logging: LoggingFile,
    database: DatabaseFile,
    alert_receiver: ReceiverFile,
    /// Optional, so settings files written before Market Data existed still load.
    #[serde(default)]
    market_data: KeyStoreFile,
    /// Optional, so settings files written before client accounts existed still load.
    #[serde(default)]
    accounts: KeyStoreFile,
    /// Optional, so settings files written before strategies existed still load.
    #[serde(default)]
    strategies: KeyStoreFile,
    /// Optional, so settings files written before the alert address existed still load.
    #[serde(default)]
    alert_address: AlertAddressFile,
}

/// `[alert_address]`: its key store and the certificate authority.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AlertAddressFile {
    #[serde(default = "default_key_store")]
    key_store: String,
    #[serde(default = "default_acme_directory")]
    acme_directory: String,
}

impl Default for AlertAddressFile {
    fn default() -> Self {
        Self { key_store: default_key_store(), acme_directory: default_acme_directory() }
    }
}

fn default_acme_directory() -> String {
    LETS_ENCRYPT_DIRECTORY.to_owned()
}

/// A section that only chooses a key store: `[market_data]`, `[accounts]` and `[strategies]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyStoreFile {
    #[serde(default = "default_key_store")]
    key_store: String,
}

impl Default for KeyStoreFile {
    fn default() -> Self {
        Self { key_store: default_key_store() }
    }
}

fn default_key_store() -> String {
    KeyStoreKind::System.as_str().to_owned()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TradingFile {
    mode: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoggingFile {
    level: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DatabaseFile {
    host: String,
    port: u16,
    name: String,
    user: String,
    connect_timeout_secs: u64,
    /// Optional, so settings files written before installers existed still load.
    #[serde(default)]
    own_server: bool,
    #[serde(default = "default_key_store")]
    key_store: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiverFile {
    host: String,
    port: u16,
}

/// Parses and checks settings text; returns every problem found, each naming its key.
pub fn parse(text: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<Settings, Vec<String>> {
    let file: SettingsFile = toml::from_str(text).map_err(|e| vec![e.message().to_owned()])?;
    let mut problems = Vec::new();

    let mode = match file.trading.mode.as_str() {
        "paper" => Some(TradingMode::Paper),
        _ => {
            // A5 (brief ALG-9): a run goes live only on the owner's screens, never from this file.
            problems.push(
                "trading.mode must be \"paper\" (live trading is turned on in the app's header, never here)".to_owned(),
            );
            None
        }
    };
    let log_level = LogLevel::parse(&file.logging.level);
    if log_level.is_none() {
        problems.push("logging.level must be trace, debug, info, warn or error".to_owned());
    }

    let db = &file.database;
    if db.host.trim().is_empty() {
        problems.push("database.host is empty".to_owned());
    }
    if db.port == 0 {
        problems.push("database.port must be between 1 and 65535".to_owned());
    }
    for (key, value) in [("database.name", &db.name), ("database.user", &db.user)] {
        if !is_identifier(value) {
            problems.push(format!("{key} must be 1 to 63 lower-case letters, digits or '_', starting with a letter"));
        }
    }
    if !(1..=60).contains(&db.connect_timeout_secs) {
        problems.push("database.connect_timeout_secs must be between 1 and 60".to_owned());
    }
    let server = database_server(db, env, &mut problems);

    let receiver_ip = match file.alert_receiver.host.parse::<IpAddr>() {
        Ok(ip) if ip.is_loopback() => Some(ip),
        _ => {
            problems
                .push("alert_receiver.host must be a loopback address such as 127.0.0.1 in this version".to_owned());
            None
        }
    };
    if file.alert_receiver.port < 1024 {
        problems.push("alert_receiver.port must be between 1024 and 65535".to_owned());
    }

    let key_store = KeyStoreKind::parse(&file.market_data.key_store);
    if key_store.is_none() {
        problems.push("market_data.key_store must be \"system\" or \"memory\"".to_owned());
    }
    let accounts_key_store = KeyStoreKind::parse(&file.accounts.key_store);
    if accounts_key_store.is_none() {
        problems.push("accounts.key_store must be \"system\" or \"memory\"".to_owned());
    }
    let strategies_key_store = KeyStoreKind::parse(&file.strategies.key_store);
    if strategies_key_store.is_none() {
        problems.push("strategies.key_store must be \"system\" or \"memory\"".to_owned());
    }
    let address_key_store = KeyStoreKind::parse(&file.alert_address.key_store);
    if address_key_store.is_none() {
        problems.push("alert_address.key_store must be \"system\" or \"memory\"".to_owned());
    }
    let acme_directory = file.alert_address.acme_directory.trim().to_owned();
    if !acme_directory_allowed(&acme_directory) {
        problems.push(
            "alert_address.acme_directory must be an https:// address (plain http:// only on this computer)".to_owned(),
        );
    }

    let mut demo_secret = None;
    if let Some(secret) = env(DEMO_SECRET_VAR).filter(|s| !s.is_empty()) {
        if secret.chars().count() < MIN_SECRET_LEN {
            problems.push(format!(
                "the environment variable {DEMO_SECRET_VAR} must be at least {MIN_SECRET_LEN} characters"
            ));
        } else {
            demo_secret = Some(Secret::new(secret));
        }
    }

    let key_stores = key_store.zip(accounts_key_store).zip(strategies_key_store).zip(address_key_store);
    match (mode, log_level, server, receiver_ip, key_stores) {
        (
            Some(mode),
            Some(log_level),
            Some(server),
            Some(ip),
            Some((((key_store, accounts_key_store), strategies_key_store), address_key_store)),
        ) if problems.is_empty() => Ok(Settings {
            mode,
            log_level,
            database: DatabaseSettings {
                host: db.host.trim().to_owned(),
                port: db.port,
                name: db.name.clone(),
                user: db.user.clone(),
                connect_timeout: Duration::from_secs(db.connect_timeout_secs),
                server,
            },
            receiver: ReceiverSettings { address: SocketAddr::new(ip, file.alert_receiver.port) },
            demo_secret,
            market_data: MarketDataSettings { key_store },
            accounts: AccountsSettings { key_store: accounts_key_store },
            strategies: StrategiesSettings { key_store: strategies_key_store },
            alert_address: AlertAddressSettings { key_store: address_key_store, acme_directory },
        }),
        _ => Err(problems),
    }
}

/// Brief ALG-10 rule C1: the app's own server (its passwords in the key store) or one started by someone else (its
/// password from APP_DB_PASSWORD).
fn database_server(
    db: &DatabaseFile,
    env: &dyn Fn(&str) -> Option<String>,
    problems: &mut Vec<String>,
) -> Option<DatabaseServer> {
    let key_store = KeyStoreKind::parse(&db.key_store);
    if key_store.is_none() {
        problems.push("database.key_store must be \"system\" or \"memory\"".to_owned());
    }
    if db.own_server {
        if db.host.trim() != Ipv4Addr::LOCALHOST.to_string() {
            problems.push("database.host must be 127.0.0.1 when database.own_server is true".to_owned());
        }
        return key_store.map(|key_store| DatabaseServer::Own { key_store });
    }
    let Some(password) = env(DB_PASSWORD_VAR).filter(|p| !p.is_empty()) else {
        problems.push(format!("the environment variable {DB_PASSWORD_VAR} (database password) is not set"));
        return None;
    };
    Some(DatabaseServer::External { password: Secret::new(password) })
}

/// Brief ALG-10 rule C2: an installed copy's first settings, the documented defaults with the app's own database on
/// `port`.
pub fn first_settings(port: u16) -> String {
    let header = "# Written by the app at its first start from the documented defaults, with its own database (decision \
                  0034).\n# Change it only while the app is closed; every key is explained below.\n\n";
    let text = EXAMPLE_SETTINGS.replacen("own_server = false", "own_server = true", 1).replacen(
        "port = 54329",
        &format!("port = {port}"),
        1,
    );
    format!("{header}{text}")
}

/// Rule C2: writes the first settings file when there is none, with the own database on the first free port from
/// [`OWN_SERVER_FIRST_PORT`], and returns that port. An existing settings file is never overwritten.
pub fn write_first_settings(path: &Path, port_is_free: &dyn Fn(u16) -> bool) -> Result<Option<u16>, String> {
    if path.exists() {
        return Ok(None);
    }
    let last = OWN_SERVER_FIRST_PORT + (OWN_SERVER_PORTS - 1);
    let port = (OWN_SERVER_FIRST_PORT..=last)
        .find(|port| port_is_free(*port))
        .ok_or_else(|| format!("No free port for the app's own database between {OWN_SERVER_FIRST_PORT} and {last}. Close a program that uses them, then press Retry."))?;
    let cannot = |e: std::io::Error| format!("Cannot write the first settings file {}: {e}.", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(cannot)?;
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(first_settings(port).as_bytes()).map_err(cannot).map(|()| Some(port)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(e) => Err(cannot(e)),
    }
}

/// A PostgreSQL name we create ourselves: lower case, so it never needs quoting.
pub(crate) fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && text.len() <= 63
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = EXAMPLE_SETTINGS;

    fn password(settings: &Settings) -> &str {
        match &settings.database.server {
            DatabaseServer::External { password } => password.expose(),
            DatabaseServer::Own { .. } => panic!("the example uses a database started by someone else"),
        }
    }

    fn env_with(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn reads_the_documented_example_settings() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw"), (DEMO_SECRET_VAR, "fake-demo-secret-for-tests")]);
        let settings = parse(EXAMPLE, &env).unwrap();
        assert_eq!(settings.mode, TradingMode::Paper);
        assert_eq!(settings.database.address(), "127.0.0.1:54329");
        assert_eq!(settings.receiver.display(), "127.0.0.1:8442/hooks/tradingview");
        assert!(settings.demo_secret.is_some());
        assert_eq!(settings.strategies.key_store, KeyStoreKind::System);
        assert_eq!(password(&settings), "pw");
    }

    #[test]
    fn c1_the_own_server_needs_no_password_variable_and_keeps_its_passwords_in_the_key_store() {
        let own = EXAMPLE.replace("own_server = false", "own_server = true");
        let settings = parse(&own, &env_with(&[])).unwrap();
        assert!(matches!(settings.database.server, DatabaseServer::Own { key_store: KeyStoreKind::System }));
        let memory = own.replacen("key_store = \"system\"", "key_store = \"memory\"", 1);
        let settings = parse(&memory, &env_with(&[])).unwrap();
        assert!(matches!(settings.database.server, DatabaseServer::Own { key_store: KeyStoreKind::Memory }));
        let elsewhere = own.replacen("host = \"127.0.0.1\"", "host = \"db.example\"", 1);
        assert!(parse(&elsewhere, &env_with(&[])).unwrap_err()[0].contains("database.host"));
        let file = own.replacen("key_store = \"system\"", "key_store = \"file\"", 1);
        assert!(parse(&file, &env_with(&[])).unwrap_err()[0].contains("database.key_store"));
        let without = EXAMPLE.replace("own_server = false\n", "").replacen("key_store = \"system\"\n", "", 1);
        let older = parse(&without, &env_with(&[(DB_PASSWORD_VAR, "pw")])).unwrap();
        assert_eq!(password(&older), "pw", "older files still load, with the password variable");
    }

    #[test]
    fn c2_the_first_settings_are_the_documented_defaults_with_the_own_database_on_the_given_port() {
        let settings = parse(&first_settings(54331), &env_with(&[])).unwrap();
        assert!(matches!(settings.database.server, DatabaseServer::Own { key_store: KeyStoreKind::System }));
        assert_eq!(settings.database.address(), "127.0.0.1:54331");
        assert_eq!((settings.mode, settings.log_level), (TradingMode::Paper, LogLevel::Info));
        assert_eq!(settings.receiver.display(), "127.0.0.1:8442/hooks/tradingview");
        assert_eq!(settings.accounts.key_store, KeyStoreKind::System);
    }

    #[test]
    fn c2_the_first_settings_file_takes_the_first_free_port_from_54330_and_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("first settings {}", uuid::Uuid::new_v4().simple()));
        let path = dir.join("settings.toml");
        let taken = |port: u16| port > 54331;
        assert_eq!(write_first_settings(&path, &taken), Ok(Some(54332)));
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("port = 54332") && written.contains("own_server = true"), "{written}");
        std::fs::write(&path, "kept").unwrap();
        assert_eq!(write_first_settings(&path, &|_| true), Ok(None));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept", "an existing file is never overwritten");
        let none_free = write_first_settings(&dir.join("other.toml"), &|_| false).unwrap_err();
        assert!(none_free.contains("54330") && none_free.contains("54429"), "{none_free}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_every_wrong_key() {
        let text = EXAMPLE
            .replace("mode = \"paper\"", "mode = \"live\"")
            .replace("host = \"127.0.0.1\"\nport = 8442", "host = \"0.0.0.0\"\nport = 80");
        let problems = parse(&text, &env_with(&[])).unwrap_err();
        let joined = problems.join("\n");
        for key in ["trading.mode", DB_PASSWORD_VAR, "alert_receiver.host", "alert_receiver.port"] {
            assert!(joined.contains(key), "{key} not named in:\n{joined}");
        }
    }

    #[test]
    fn refuses_unknown_keys_so_typos_are_caught() {
        let text = EXAMPLE.replace("connect_timeout_secs", "connect_timeout_sec");
        let problems = parse(&text, &env_with(&[(DB_PASSWORD_VAR, "pw")])).unwrap_err();
        assert!(problems[0].contains("connect_timeout_sec"), "{problems:?}");
    }

    #[test]
    fn k2_the_key_store_defaults_to_the_system_store_and_accepts_memory() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw")]);
        assert_eq!(parse(EXAMPLE, &env).unwrap().market_data.key_store, KeyStoreKind::System);
        let without = EXAMPLE.split("[market_data]").next().unwrap();
        assert_eq!(parse(without, &env).unwrap().market_data.key_store, KeyStoreKind::System, "older files still load");
        let (before, after) = EXAMPLE.split_once("[market_data]").unwrap();
        let memory =
            format!("{before}[market_data]{}", after.replacen("key_store = \"system\"", "key_store = \"memory\"", 1));
        assert_eq!(parse(&memory, &env).unwrap().market_data.key_store, KeyStoreKind::Memory);
        let file =
            format!("{before}[market_data]{}", after.replacen("key_store = \"system\"", "key_store = \"file\"", 1));
        assert!(parse(&file, &env).unwrap_err()[0].contains("market_data.key_store"));
    }

    #[test]
    fn a4_the_accounts_key_store_defaults_to_the_system_store_and_is_chosen_apart() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw")]);
        assert_eq!(parse(EXAMPLE, &env).unwrap().accounts.key_store, KeyStoreKind::System);
        let without = EXAMPLE.split("[accounts]").next().unwrap();
        assert_eq!(parse(without, &env).unwrap().accounts.key_store, KeyStoreKind::System, "older files still load");
        let (before, after) = EXAMPLE.split_once("[accounts]").unwrap();
        let memory = format!("{before}[accounts]{}", after.replace("key_store = \"system\"", "key_store = \"memory\""));
        let settings = parse(&memory, &env).unwrap();
        assert_eq!(
            (settings.accounts.key_store, settings.market_data.key_store),
            (KeyStoreKind::Memory, KeyStoreKind::System)
        );
        let file = format!("{before}[accounts]{}", after.replace("key_store = \"system\"", "key_store = \"file\""));
        assert!(parse(&file, &env).unwrap_err()[0].contains("accounts.key_store"));
    }

    #[test]
    fn a10_the_strategies_key_store_defaults_to_the_system_store_and_is_chosen_apart() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw")]);
        let without = EXAMPLE.split("[strategies]").next().unwrap();
        assert_eq!(parse(without, &env).unwrap().strategies.key_store, KeyStoreKind::System, "older files still load");
        let (before, after) = EXAMPLE.split_once("[strategies]").unwrap();
        let memory =
            format!("{before}[strategies]{}", after.replace("key_store = \"system\"", "key_store = \"memory\""));
        let settings = parse(&memory, &env).unwrap();
        assert_eq!(
            (settings.strategies.key_store, settings.accounts.key_store),
            (KeyStoreKind::Memory, KeyStoreKind::System)
        );
        let file = format!("{before}[strategies]{}", after.replace("key_store = \"system\"", "key_store = \"file\""));
        assert!(parse(&file, &env).unwrap_err()[0].contains("strategies.key_store"));
    }

    #[test]
    fn f8_the_alert_address_key_store_and_certificate_authority_default_to_the_system_store_and_lets_encrypt() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw")]);
        let settings = parse(EXAMPLE, &env).unwrap();
        assert_eq!(settings.alert_address.key_store, KeyStoreKind::System);
        assert_eq!(settings.alert_address.acme_directory, LETS_ENCRYPT_DIRECTORY);
        let without = EXAMPLE.split("[alert_address]").next().unwrap();
        let older = parse(without, &env).unwrap();
        assert_eq!(
            older.alert_address,
            AlertAddressSettings { key_store: KeyStoreKind::System, acme_directory: LETS_ENCRYPT_DIRECTORY.to_owned() },
            "older files still load"
        );
        let (before, after) = EXAMPLE.split_once("[alert_address]").unwrap();
        let pretend = format!(
            "{before}[alert_address]{}",
            after
                .replace("key_store = \"system\"", "key_store = \"memory\"")
                .replace(LETS_ENCRYPT_DIRECTORY, "http://127.0.0.1:14000/directory")
        );
        let settings = parse(&pretend, &env).unwrap();
        assert_eq!(settings.alert_address.key_store, KeyStoreKind::Memory);
        assert_eq!(settings.alert_address.acme_directory, "http://127.0.0.1:14000/directory");
        assert_eq!(settings.strategies.key_store, KeyStoreKind::System, "chosen apart");
        for directory in ["http://acme.example/directory", "ftp://127.0.0.1/directory", "not an address"] {
            let bad = format!("{before}[alert_address]{}", after.replace(LETS_ENCRYPT_DIRECTORY, directory));
            assert!(parse(&bad, &env).unwrap_err()[0].contains("alert_address.acme_directory"), "{directory}");
        }
    }

    #[test]
    fn refuses_a_short_demo_secret() {
        let problems = parse(EXAMPLE, &env_with(&[(DB_PASSWORD_VAR, "pw"), (DEMO_SECRET_VAR, "short")])).unwrap_err();
        assert!(problems[0].contains(DEMO_SECRET_VAR), "{problems:?}");
    }

    #[test]
    fn never_shows_a_secret_in_debug_output() {
        let env = env_with(&[(DB_PASSWORD_VAR, "pw-value-1"), (DEMO_SECRET_VAR, "demo-secret-value-0123456789")]);
        let shown = format!("{:?}", parse(EXAMPLE, &env).unwrap());
        assert!(!shown.contains("pw-value-1") && !shown.contains("demo-secret-value"), "{shown}");
    }
}
