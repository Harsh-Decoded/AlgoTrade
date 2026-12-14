//! `devtool send-alert`: posts a test alert for the DEMO strategy to the running app (brief ALG-3, step 4). Plain
//! HTTP over a loopback socket, so no HTTP client library is needed.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use jiff::{Timestamp, ToSpan, Unit};

use super::setup::DEV_DIR;

const DEFAULT_PORT: u16 = 8443;
const PATH: &str = "/hooks/tradingview";
/// Remembers the last candle sent, for --same.
const LAST_CANDLE_FILE: &str = "last-candle.txt";

#[derive(Debug)]
struct Options {
    side: String,
    strategy: String,
    instrument: String,
    candle: Option<String>,
    same: bool,
    wrong_secret: bool,
    port: u16,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        side: "Long".to_owned(),
        strategy: "DEMO".to_owned(),
        instrument: "NIFTY".to_owned(),
        candle: None,
        same: false,
        wrong_secret: false,
        port: DEFAULT_PORT,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--side" => options.side = value()?,
            "--strategy" => options.strategy = value()?,
            "--instrument" => options.instrument = value()?,
            "--candle" => options.candle = Some(value()?),
            "--port" => options.port = value()?.parse().map_err(|_| "--port needs a number".to_owned())?,
            "--same" => options.same = true,
            "--wrong-secret" => options.wrong_secret = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

pub fn send(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    let last_file = Path::new(DEV_DIR).join(LAST_CANDLE_FILE);
    let candle = match (&options.candle, options.same) {
        (Some(candle), _) => candle.clone(),
        (None, true) => fs::read_to_string(&last_file)
            .map(|text| text.trim().to_owned())
            .map_err(|_| "no earlier alert to repeat; send one without --same first".to_owned())?,
        (None, false) => last_closed_minute()?,
    };
    let secret = if options.wrong_secret { super::random_secret() } else { super::env_var("APP_DEMO_SECRET")? };
    let body = serde_json::json!({
        "strategy": options.strategy,
        "instrument": options.instrument,
        "side": options.side,
        "candle_time": candle,
        "secret": secret,
    })
    .to_string();
    let _ = fs::write(&last_file, &candle);

    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, options.port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .map_err(|e| format!("cannot reach the app at {address}: {e}. Is it running (just run)?"))?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
    let request = format!(
        "POST {PATH} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let mut response = String::new();
    stream.read_to_string(&mut response).map_err(|e| e.to_string())?;
    let status = response.lines().next().unwrap_or("(no answer)");
    let reply = response.split("\r\n\r\n").nth(1).unwrap_or("");
    println!(
        "Sent {} {} {} for the candle {candle}{}.",
        options.strategy,
        options.instrument,
        options.side,
        if options.wrong_secret { " with a wrong secret" } else { "" }
    );
    println!("{status}\n{reply}");
    Ok(())
}

/// The start of the last finished one-minute candle, in IST with its offset.
fn last_closed_minute() -> Result<String, String> {
    let now = Timestamp::now();
    let minute = now.round(Unit::Minute).map_err(|e| e.to_string())?;
    let minute = if minute > now { minute.checked_sub(1.minute()).map_err(|e| e.to_string())? } else { minute };
    let candle = minute.checked_sub(1.minute()).map_err(|e| e.to_string())?;
    let ist = candle.in_tz("Asia/Kolkata").map_err(|e| e.to_string())?;
    Ok(ist.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}
