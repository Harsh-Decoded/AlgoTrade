//! `devtool send-alert`: posts a test message to the running app's local receiver (brief ALG-3 step 4; brief ALG-7
//! rule B2), so it goes through the same checks as a TradingView alert. By default it is the DEMO strategy's message
//! for NIFTY on the candle that just ended. Plain HTTP over a loopback socket, so no HTTP client library is needed.

use std::fs;
use std::io::{BufRead, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use domain::market_time::market_time_zone;
use domain::strategy::{CandleLength, candle_end, is_on_candles};
use jiff::{SignedDuration, Timestamp, Unit};

use super::setup::DEV_DIR;

/// The receiver on this PC (brief ALG-7 rule F6): settings.example.toml's [alert_receiver] port.
const DEFAULT_PORT: u16 = 8442;
const DEV_SETTINGS: &str = "settings.toml";
const PATH: &str = "/hooks/tradingview";
/// Remembers the last candle sent, for --same.
const LAST_CANDLE_FILE: &str = "last-candle.txt";
/// A made-up price for side_since_price: the tool trades nothing.
const SINCE_PRICE: f64 = 24180.55;
/// How far back the tool looks for a candle start: one day of minutes.
const LOOK_BACK_MINUTES: i64 = 24 * 60;

/// Which candle the message names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// The candle that just ended: accepted.
    LastEnded,
    /// The candle still running: ignored as "candle not finished" (rule C6).
    Running,
    /// Three candles back: ignored as "late" (rule C7).
    Late,
}

#[derive(Debug)]
struct Options {
    side: String,
    previous: String,
    strategy: String,
    instrument: String,
    version: String,
    candle: Option<String>,
    candle_length: CandleLength,
    pick: Pick,
    same: bool,
    wrong_secret: bool,
    secret_from_input: bool,
    port: u16,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        side: "Long".to_owned(),
        previous: "Flat".to_owned(),
        strategy: "DEMO".to_owned(),
        instrument: "NIFTY".to_owned(),
        version: "dev".to_owned(),
        candle: None,
        candle_length: CandleLength::One,
        pick: Pick::LastEnded,
        same: false,
        wrong_secret: false,
        secret_from_input: false,
        port: receiver_port(),
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--side" => options.side = value()?,
            "--previous" => options.previous = value()?,
            "--strategy" => {
                // A name may hold spaces ("ADC TF"), and `just` hands quoted words over one by one: the words up to
                // the next option make the name.
                let mut name = value()?;
                while let Some(word) = args.as_slice().first().filter(|word| !word.starts_with("--")) {
                    name.push(' ');
                    name.push_str(word);
                    args.next();
                }
                options.strategy = name;
            }
            "--instrument" => options.instrument = value()?,
            "--version" => options.version = value()?,
            "--candle" => options.candle = Some(value()?),
            "--candle-minutes" => {
                let minutes = value()?.parse().map_err(|_| "--candle-minutes needs a number".to_owned())?;
                options.candle_length = CandleLength::from_minutes(minutes)
                    .ok_or_else(|| "--candle-minutes is one of 1, 2, 3, 5, 10, 15, 30 or 60".to_owned())?;
            }
            "--port" => options.port = value()?.parse().map_err(|_| "--port needs a number".to_owned())?,
            "--early" => options.pick = Pick::Running,
            "--late" => options.pick = Pick::Late,
            "--same" => options.same = true,
            "--wrong-secret" => options.wrong_secret = true,
            "--secret" => options.secret_from_input = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    if options.wrong_secret && options.secret_from_input {
        return Err("--wrong-secret and --secret cannot go together".to_owned());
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
        (None, false) => pick_candle(Timestamp::now(), options.candle_length, options.pick)?,
    };
    let secret = if options.wrong_secret {
        super::random_secret()
    } else if options.secret_from_input {
        read_secret()?
    } else {
        super::env_var("APP_DEMO_SECRET")?
    };
    let body = serde_json::json!({
        "strategy": options.strategy,
        "instrument": options.instrument,
        "side": options.side,
        "previous_side": options.previous,
        // the side began on this candle
        "side_since": candle,
        "side_since_price": SINCE_PRICE,
        "candle_time": candle,
        "script_version": options.version,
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
        "Sent {} {} {} (after {}, script {}) for the candle {candle}{}.",
        options.strategy,
        options.instrument,
        options.side,
        options.previous,
        options.version,
        if options.wrong_secret { " with a wrong secret code" } else { "" }
    );
    println!("{status}\n{reply}");
    Ok(())
}

/// The strategy's secret code, pasted after "Copy secret code" on the Strategies screen. Read from the input, not
/// the command line, so it stays out of the shell history and the process list.
fn read_secret() -> Result<String, String> {
    eprint!("Paste the strategy's secret code and press Enter: ");
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| format!("cannot read the secret code: {e}"))?;
    let code = line.trim().to_owned();
    if code.is_empty() {
        return Err("no secret code was given".to_owned());
    }
    Ok(code)
}

/// The candle a message names, by its start in IST with its offset, from the strategy's candles (rule C5): the one
/// that just ended, the one still running, or three candles back.
fn pick_candle(now: Timestamp, length: CandleLength, pick: Pick) -> Result<String, String> {
    let minute = now
        .round(jiff::TimestampRound::new().smallest(Unit::Minute).mode(jiff::RoundMode::Trunc))
        .map_err(|e| e.to_string())?;
    let mut starts = (0..=LOOK_BACK_MINUTES)
        .filter_map(|back| minute.checked_sub(SignedDuration::from_mins(back)).ok())
        .filter(|start| is_on_candles(*start, length));
    let ended = |start: &Timestamp| candle_end(*start, length) <= now;
    let candle = match pick {
        Pick::LastEnded => starts.find(ended),
        Pick::Running => starts.find(|start| !ended(start)),
        Pick::Late => starts.filter(ended).nth(2),
    };
    let candle = candle.ok_or_else(|| "no candle of that length in the last day".to_owned())?;
    Ok(candle.to_zoned_datetime(market_time_zone()).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

/// The receiver's port: [alert_receiver] port in the development settings that `just run` reads, so a file written
/// before the receiver moved to 8442 still works; the example's port when the file has none.
fn receiver_port() -> u16 {
    fs::read_to_string(Path::new(DEV_DIR).join(DEV_SETTINGS))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|settings| settings.get("alert_receiver")?.get("port")?.as_integer())
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or(DEFAULT_PORT)
}

#[cfg(test)]
mod tests {
    use domain::market_time::ist_timestamp;
    use jiff::civil::{date, time};

    use super::*;

    fn ist(hour: i8, minute: i8, second: i8) -> Timestamp {
        ist_timestamp(date(2026, 12, 14), time(hour, minute, second, 0))
    }

    #[test]
    fn picks_the_candle_that_just_ended_the_running_one_or_one_three_back() {
        let now = ist(11, 24, 5);
        assert_eq!(pick_candle(now, CandleLength::One, Pick::LastEnded).unwrap(), "2026-12-14T11:23:00+05:30");
        assert_eq!(pick_candle(now, CandleLength::One, Pick::Running).unwrap(), "2026-12-14T11:24:00+05:30");
        assert_eq!(pick_candle(now, CandleLength::One, Pick::Late).unwrap(), "2026-12-14T11:21:00+05:30");
        // 5-minute candles start at 09:15, 09:20, ... so the last one ended at 11:20 began at 11:15.
        assert_eq!(pick_candle(now, CandleLength::Five, Pick::LastEnded).unwrap(), "2026-12-14T11:15:00+05:30");
        assert_eq!(pick_candle(now, CandleLength::Five, Pick::Running).unwrap(), "2026-12-14T11:20:00+05:30");
    }

    #[test]
    fn reads_the_options_and_refuses_unknown_ones() {
        let args = |text: &str| text.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let options = parse(&args("--strategy TREND --previous Short --late --candle-minutes 5 --secret")).unwrap();
        assert_eq!((options.strategy.as_str(), options.previous.as_str()), ("TREND", "Short"));
        assert_eq!(
            (options.pick, options.candle_length, options.secret_from_input),
            (Pick::Late, CandleLength::Five, true)
        );
        let spaced = parse(&args("--strategy ADC TF --instrument NIFTY")).unwrap();
        assert_eq!((spaced.strategy.as_str(), spaced.instrument.as_str()), ("ADC TF", "NIFTY"));
        assert!(parse(&args("--candle-minutes 4")).is_err());
        assert!(parse(&args("--wrong-secret --secret")).is_err());
        assert!(parse(&args("--loud")).is_err());
    }
}
