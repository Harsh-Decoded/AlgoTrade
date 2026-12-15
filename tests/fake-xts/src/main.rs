//! `just fake-xts`: the pretend XTS Market Data server for development, on 127.0.0.1:18080 unless `--port` says
//! otherwise, with made-up NIFTY, SENSEX, BANKNIFTY and RELIANCE contracts whose prices move every second
//! (`--tick-ms` to change). Made-up data only; it never connects anywhere.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use fake_xts::{Dataset, FakeXts, KEY, SECRET};
use jiff::Timestamp;
use jiff::tz::TimeZone;

const USAGE: &str = "usage: fake-xts [--port N] [--tick-ms N]";

#[tokio::main]
async fn main() -> ExitCode {
    let (port, tick_ms) = match options(std::env::args().skip(1)) {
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
    println!("Pretend XTS Market Data on {}, list for {today}.", fake.server_address());
    println!(
        "In the app: Connections > Market Data, server {}, API key {KEY}, secret {SECRET}.",
        fake.server_address()
    );
    println!("Made-up prices only. Press Ctrl+C to stop.");
    std::future::pending::<()>().await;
    ExitCode::SUCCESS
}

fn options(mut args: impl Iterator<Item = String>) -> Result<(u16, u64), String> {
    let (mut port, mut tick_ms) = (18080, 1000);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a number"));
        match arg.as_str() {
            "--port" => port = value()?.parse().map_err(|_| "--port needs a port number".to_owned())?,
            "--tick-ms" => tick_ms = value()?.parse().map_err(|_| "--tick-ms needs milliseconds".to_owned())?,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok((port, tick_ms))
}
