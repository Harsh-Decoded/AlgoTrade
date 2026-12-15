//! Developer commands behind the justfile (decisions 0021, 0023). One Rust tool instead of shell scripts, so the
//! same commands work on Windows and Linux (standard 19.1). Run from the repository root:
//!
//!   devtool setup                  write .env (random secrets) and .dev/settings.toml when missing
//!   devtool db-up                  create (first time) and start the dev PostgreSQL in .dev/postgres
//!   devtool db-down                stop the dev PostgreSQL
//!   devtool send-alert [options]   post a test message to the running app's local receiver (DEMO strategy by
//!                                  default; --secret reads another strategy's secret code from the input)
//!   devtool test-db create|drop    a throwaway database for one end-to-end test run
//!   devtool icons                  make the app icons from brand/mark.svg
//!   devtool xts-record --server URL [--minutes 5]
//!                                  record a short XTS Market Data session on the owner's PC (record/)
//!
//! It never touches live trading: there is no live mode and no order call. Only xts-record leaves this computer: it
//! reads prices from the Market Data server named on its command line.

mod alert;
mod database;
mod icons;
mod record;
mod setup;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("setup") => setup::run(),
        Some("db-up") => database::up(),
        Some("db-down") => database::down(),
        Some("send-alert") => alert::send(&args[1..]),
        Some("test-db") => database::test_db(&args[1..]),
        Some("icons") => icons::run(),
        Some("xts-record") => record::run(&args[1..]),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("devtool: {message}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "usage: devtool <setup | db-up | db-down | send-alert [--strategy NAME] [--instrument CODE] \
[--side long|short|flat] [--previous long|short|flat] [--version V] [--candle-minutes N] [--early | --late | --same | \
--candle <RFC 3339 time>] [--secret | --wrong-secret] [--port N] | test-db create | test-db drop NAME | icons | \
xts-record --server URL [--minutes N] [--yes]>";

/// Reads an environment variable that `just` loads from .env.
fn env_var(name: &str) -> Result<String, String> {
    std::env::var(name).ok().filter(|value| !value.is_empty()).ok_or_else(|| {
        format!("{name} is not set. Run \"just setup\" first (it writes .env), then use the just commands.")
    })
}

/// A random secret of 32 hexadecimal characters (122 random bits from the operating system).
fn random_secret() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
