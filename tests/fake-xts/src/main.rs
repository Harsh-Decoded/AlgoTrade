//! `just fake-xts`: the pretend XTS server for development, on 127.0.0.1:18080 unless `--port` says otherwise: Market
//! Data with made-up NIFTY, SENSEX, BANKNIFTY and RELIANCE contracts whose prices move every second (`--tick-ms` to
//! change), and the Interactive login with made-up users. Made-up data only; it never connects anywhere.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use fake_xts::{Book, DEALER, Dataset, FakeXts, INVESTOR, KEY, ONE_CLIENT_DEALER, PASSWORD, SECRET};
use jiff::Timestamp;
use jiff::tz::TimeZone;

const USAGE: &str = "usage: fake-xts [--port N] [--tick-ms N] [--auto-login] [--empty-book]";

/// The options: port, price tick, whether the login page logs in by itself (end-to-end tests) and whether the order
/// book and positions are empty.
struct Options {
    port: u16,
    tick_ms: u64,
    auto_login: bool,
    empty_book: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let Options { port, tick_ms, auto_login, empty_book } = match options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("fake-xts: {message}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let today = Timestamp::now().to_zoned_datetime(TimeZone::get("Asia/Kolkata").unwrap_or(TimeZone::UTC)).date();
    let mut fake = match FakeXts::start_on(SocketAddr::from(([127, 0, 0, 1], port)), Dataset::standard(today)).await {
        Ok(fake) => fake,
        Err(e) => {
            eprintln!("fake-xts: cannot listen on 127.0.0.1:{port}: {e}");
            return ExitCode::FAILURE;
        }
    };
    fake.start_ticker(Duration::from_millis(tick_ms));
    if auto_login {
        fake.set_auto_login(Some(INVESTOR.user_id));
    }
    if empty_book {
        fake.set_book(Book::Empty);
    }
    println!("Pretend XTS (Market Data and Interactive login) on {}, list for {today}.", fake.server_address());
    println!(
        "In the app: Connections > Market Data, server {}, API key {KEY}, secret {SECRET}.",
        fake.server_address()
    );
    println!(
        "Client accounts: server {}, API key {}, secret {} (investor key), {} and {} (dealer key), or {} and {} (dealer \
         key with one client).",
        fake.server_address(),
        INVESTOR.key,
        INVESTOR.secret,
        DEALER.key,
        DEALER.secret,
        ONE_CLIENT_DEALER.key,
        ONE_CLIENT_DEALER.secret
    );
    println!("Log in with \"Key and secret\", or on the broker's page:");
    println!(
        "on the pretend login page, user {} (or {} or {}), password {PASSWORD}, any 6-digit TOTP.",
        INVESTOR.user_id, DEALER.user_id, ONE_CLIENT_DEALER.user_id
    );
    if auto_login {
        println!("The login page logs in by itself as {} (--auto-login).", INVESTOR.user_id);
    }
    if empty_book {
        println!("The order book and positions are empty (--empty-book).");
    } else {
        println!("The order book and positions hold made-up NIFTY orders, none placed by the app.");
    }
    println!("Subscriptions keep the broker's limits: at most 100 instruments per request, requests 10 s apart.");
    println!("Made-up prices and users only. Press Ctrl+C to stop.");
    std::future::pending::<()>().await;
    ExitCode::SUCCESS
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options { port: 18080, tick_ms: 1000, auto_login: false, empty_book: false };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a number"));
        match arg.as_str() {
            "--port" => options.port = value()?.parse().map_err(|_| "--port needs a port number".to_owned())?,
            "--tick-ms" => options.tick_ms = value()?.parse().map_err(|_| "--tick-ms needs milliseconds".to_owned())?,
            "--auto-login" => options.auto_login = true,
            "--empty-book" => options.empty_book = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}
