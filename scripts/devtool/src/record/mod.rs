//! `devtool xts-record`: a short recording of a real XTS Market Data session, made on the owner's PC (brief ALG-5,
//! "What I need" b; known issue K-18). It checks what the XTS documents leave unclear: the exact shape of each answer,
//! the price stream's path and packets, and the time fields.
//!
//! It logs in with the keys the app saved in this computer's key store (only one session is allowed per key, so the
//! app must be closed), reads the index lists, the instrument list and two quotes, subscribes NIFTY 50, SENSEX and
//! four NIFTY options near ATM, records the price stream for a few minutes, then unsubscribes and logs out. Every
//! answer and stream frame is one JSON line in .dev/recordings/, with the session token, user id, key and secret
//! replaced by placeholders before anything is written. The file stays on this computer (git ignores .dev/): exchange
//! prices do not go into the public repository. At the end the recording is read with the app's own readers and a
//! summary says what they made of it.
//!
//! It only reads prices: there is no order call in it, and no live trading exists in this version.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, IsTerminal, Write};
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use domain::instruments::{Exchange, ListInput, ListedOption};
use engine::brokers::ServerAddress;
use engine::brokers::xts::master::{IndexLists, read_index_entry, read_master};
use engine::brokers::xts::quotes::read_list_quotes;
use engine::brokers::xts::{API_PATH, Segment};
use engine::market_data::records::Provider;
use engine::platform::config::Secret;
use engine::platform::keystore::{KeyStore, KeyStoreKind, StoredKeys};

use crate::setup::DEV_DIR;
use session::{Answer, Body, Recording, Session};
use stream::stream;

mod session;
mod stream;

const RECORDINGS_DIR: &str = "recordings";
const BRAND_FILE: &str = "brand/brand.json";
const DEFAULT_MINUTES: f64 = 5.0;
const MAX_MINUTES: f64 = 30.0;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CALL_TIMEOUT: Duration = Duration::from_secs(15);
/// The instrument list is large, like in the app (crates/engine/src/brokers/xts/rest.rs).
const MASTER_TIMEOUT: Duration = Duration::from_secs(180);
/// The login's source, as in the app. UNVERIFIED: the documents show only key and secret.
const LOGIN_SOURCE: &str = "WEBAPI";
const TOUCHLINE: u16 = 1501;
/// Instrument list lines kept in the recording besides the NIFTY and SENSEX rows of their nearest expiry.
const FIRST_LINES: usize = 5;

#[derive(Debug)]
struct Options {
    server: ServerAddress,
    minutes: f64,
    yes: bool,
    pretend: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut server = None;
    let mut minutes = DEFAULT_MINUTES;
    let mut yes = false;
    let mut pretend = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = Some(args.next().ok_or("--server needs the server address")?.clone()),
            "--minutes" => {
                let text = args.next().ok_or("--minutes needs a number")?;
                minutes = text.parse().map_err(|_| format!("--minutes needs a number, not \"{text}\""))?;
            }
            "--yes" => yes = true,
            "--pretend" => pretend = true,
            other => return Err(format!("unknown option \"{other}\". {USAGE}")),
        }
    }
    let server = server.ok_or_else(|| format!("give the server address. {USAGE}"))?;
    let server = ServerAddress::parse(&server).map_err(|e| e.to_string())?;
    if !(minutes > 0.0 && minutes <= MAX_MINUTES) {
        return Err(format!("--minutes must be more than 0 and at most {MAX_MINUTES}"));
    }
    if pretend && (server.is_encrypted() || !is_this_computer(&server)) {
        return Err("--pretend is only for the pretend XTS on this computer (http://127.0.0.1:…)".to_owned());
    }
    Ok(Options { server, minutes, yes, pretend })
}

/// Whether the server is this computer itself (127.0.0.1 or ::1), where the pretend XTS runs: its made-up keys go only
/// there. Plain http:// is allowed to any server (decision 0040), so the scheme alone no longer says so.
fn is_this_computer(server: &ServerAddress) -> bool {
    server.host_and_port().0.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

const USAGE: &str = "Usage: devtool xts-record --server https://your-broker-server [--minutes 5] [--yes]";

pub fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    if !options.yes && !confirmed(&options)? {
        return Err("stopped; nothing was recorded".to_owned());
    }
    let runtime =
        tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| format!("cannot start: {e}"))?;
    runtime.block_on(record(options))
}

fn confirmed(options: &Options) -> Result<bool, String> {
    if !std::io::stdin().is_terminal() {
        return Err("no terminal to ask in; add --yes to go on without asking".to_owned());
    }
    println!(
        "This logs in to {} with your Market Data key and records {} of answers and prices into {DEV_DIR}/{RECORDINGS_DIR}/.",
        options.server,
        minutes_words(options.minutes)
    );
    if !options.server.is_encrypted() {
        println!(
            "Not encrypted: the address starts with http://, so the key, the secret, the session and every price go \
             over the network as plain text."
        );
    }
    println!("Only one session is allowed per key: close the app first, or its session ends.");
    println!("The key, secret and session token are never written. Nothing is ordered.");
    print!("Go on? Type yes: ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer).map_err(|e| e.to_string())?;
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

fn minutes_words(minutes: f64) -> String {
    let seconds = (minutes * 60.0).round();
    if seconds < 120.0 { format!("{seconds} seconds") } else { format!("{} minutes", (seconds / 60.0).round()) }
}

/// The keys the app saved (the pretend XTS's made-up ones with --pretend).
async fn keys(options: &Options) -> Result<StoredKeys, String> {
    if options.pretend {
        return Ok(StoredKeys { key: Secret::new(fake_xts::KEY), secret: Secret::new(fake_xts::SECRET) });
    }
    let brand: Value = serde_json::from_str(
        &fs::read_to_string(BRAND_FILE)
            .map_err(|e| format!("cannot read {BRAND_FILE}: {e}; run from the repository root"))?,
    )
    .map_err(|e| format!("{BRAND_FILE} is not JSON: {e}"))?;
    let product = brand.get("product").and_then(Value::as_str).ok_or(format!("{BRAND_FILE} has no product"))?;
    match KeyStore::new(KeyStoreKind::System, product).load(Provider::Xts.as_str()).await {
        Ok(Some(keys)) => Ok(keys),
        Ok(None) => Err("no Market Data keys in this computer's key store. Set up Market Data in the app first \
             (just run, then Connections > Market Data), quit the app, and run this again."
            .to_owned()),
        Err(e) => Err(format!("could not read the key store: {e}")),
    }
}
async fn record(options: Options) -> Result<(), String> {
    let keys = keys(&options).await?;
    let tls = engine::platform::tls::client_config().map_err(|e| format!("cannot set up TLS: {e}"))?;
    let http = reqwest::Client::builder()
        .tls_backend_preconfigured((*tls).clone())
        .connect_timeout(CONNECT_TIMEOUT)
        // direct, like the app (known issue K-16)
        .no_proxy()
        .https_only(options.server.is_encrypted())
        .build()
        .map_err(|e| format!("cannot set up the HTTP client: {e}"))?;
    let mut recording = Recording::create()?;
    recording.redact(keys.key.expose(), "<key>");
    recording.redact(keys.secret.expose(), "<secret>");
    let mut s = Session { http, server: options.server.clone(), tls, recording, token: None, summary: Vec::new() };
    s.write(&json!({
        "kind": "meta", "at": Timestamp::now(), "tool": "devtool xts-record", "version": env!("CARGO_PKG_VERSION"),
        "encrypted": options.server.is_encrypted(), "minutes": options.minutes,
    }));
    println!("Recording to {} …", s.recording.path.display());

    let logged_in = login(&mut s, &keys).await;
    drop(keys);
    if let Some(user_id) = logged_in {
        read_and_stream(&mut s, &user_id, options.minutes).await;
        let logout = s.call("logout", Method::DELETE, "/auth/logout", None, CALL_TIMEOUT).await;
        s.say(format!("Logout: HTTP {}", logout.status));
    }
    let summary = s.summary.clone();
    s.write(&json!({ "kind": "summary", "at": Timestamp::now(), "lines": summary }));
    let (path, lines) = s.recording.finish()?;
    println!("Saved {} ({lines} lines). It stays on this computer; share it only with the developer.", path.display());
    Ok(())
}

/// Logs in; gives the user id the stream needs. The token and user id are redacted before the answer is written.
async fn login(s: &mut Session, keys: &StoredKeys) -> Option<String> {
    let body = json!({ "appKey": keys.key.expose(), "secretKey": keys.secret.expose(), "source": LOGIN_SOURCE });
    // the answer holds the token: it is read first, so the line written has it redacted
    let url = s.server.join(&format!("{API_PATH}/auth/login"));
    let answer = Answer::of(s.http.post(url).timeout(CALL_TIMEOUT).json(&body)).await;
    let result = answer.result().cloned();
    let text = |field: &str| result.as_ref().and_then(|r| r.get(field)).and_then(Value::as_str).map(str::to_owned);
    let token = text("token").filter(|t| !t.is_empty());
    let user_id = text("userID").unwrap_or_default();
    if let Some(token) = &token {
        s.recording.redact(token, "<token>");
    }
    s.recording.redact(&user_id, "<user>");
    let line = json!({
        "kind": "rest", "at": Timestamp::now(), "name": "login", "method": "POST", "path": "/auth/login",
        "request": body, "status": answer.status, "ms": answer.ms, "body": answer.body,
    });
    s.write(&line);
    let Some(token) = token else {
        s.say(format!("Login: refused or unreadable (HTTP {}); see the recording's login line", answer.status));
        return None;
    };
    s.token = Some(Secret::new(token));
    let expiry = text("application_expiry_date").unwrap_or_else(|| "not given".to_owned());
    s.say(format!(
        "Login: ok in {} ms (token received, user id {}, app version {}, API access ends {expiry})",
        answer.ms,
        if user_id.is_empty() { "missing" } else { "received" },
        text("appVersion").unwrap_or_else(|| "not given".to_owned()),
    ));
    Some(user_id)
}

async fn read_and_stream(s: &mut Session, user_id: &str, minutes: f64) {
    let config = s.call("client_config", Method::GET, "/config/clientConfig", None, CALL_TIMEOUT).await;
    s.say(format!("Client config: HTTP {}", config.status));

    let indices = index_lists(s).await;
    let nifty = indices.find(Exchange::Nse, "NIFTY 50");
    let sensex = indices.find(Exchange::Bse, "SENSEX");
    let spots: Vec<(Segment, u64)> = [(Segment::NseCash, &nifty), (Segment::BseCash, &sensex)]
        .into_iter()
        .filter_map(|(segment, spot)| spot.as_ref().map(|spot| (segment, spot.instrument_id)))
        .collect();

    let list = instrument_list(s, &indices).await;
    let nifty_spot = quotes(s, &spots).await;
    let options = list.as_ref().map(|list| near_atm(list, nifty_spot)).unwrap_or_default();
    let mut instruments: Vec<Value> = spots.iter().map(|(segment, id)| instrument(*segment, *id)).collect();
    instruments.extend(options.iter().map(|o| instrument(Segment::NseFo, o.contract.instrument_id)));

    if instruments.is_empty() {
        s.say("Subscription: nothing to subscribe (no index ids)".to_owned());
        return;
    }
    let body = json!({ "instruments": instruments, "xtsMessageCode": TOUCHLINE });
    let subscribed =
        s.call("subscribe", Method::POST, "/instruments/subscription", Some(body.clone()), CALL_TIMEOUT).await;
    let remaining = subscribed
        .result()
        .and_then(|r| r.get("Remaining_Subscription_Count").or_else(|| r.get("RemainingSubscriptionCount")))
        .cloned();
    let read = subscribed.result().and_then(|r| r.get("listQuotes")).map(read_list_quotes).unwrap_or_default();
    s.say(format!(
        "Subscription: HTTP {}, {} instruments asked, {} quotes read of {}, remaining subscriptions: {}",
        subscribed.status,
        instruments.len(),
        read.iter().filter(|r| r.is_ok()).count(),
        read.len(),
        remaining.map_or_else(|| "not given".to_owned(), |v| v.to_string()),
    ));

    stream(s, user_id, minutes).await;

    let unsubscribed = s.call("unsubscribe", Method::PUT, "/instruments/subscription", Some(body), CALL_TIMEOUT).await;
    s.say(format!("Unsubscribe: HTTP {}", unsubscribed.status));
}

fn instrument(segment: Segment, id: u64) -> Value {
    json!({ "exchangeSegment": segment.code(), "exchangeInstrumentID": id })
}

async fn index_lists(s: &mut Session) -> IndexLists {
    let mut lists = IndexLists::default();
    for (segment, exchange) in [(Segment::NseCash, Exchange::Nse), (Segment::BseCash, Exchange::Bse)] {
        let path = format!("/instruments/indexlist?exchangeSegment={}", segment.code());
        let answer = s.call("index_list", Method::GET, &path, None, CALL_TIMEOUT).await;
        let texts: Vec<String> = answer
            .result()
            .and_then(|r| r.get("indexList"))
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        let entries: Vec<_> = texts.iter().filter_map(|t| read_index_entry(t)).collect();
        let wanted = if exchange == Exchange::Nse { "NIFTY 50" } else { "SENSEX" };
        s.say(format!(
            "Index list {}: HTTP {}, {} entries, {} read; {wanted}: {}",
            segment.name(),
            answer.status,
            texts.len(),
            entries.len(),
            entries
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(wanted))
                .map_or("not found".to_owned(), |e| e.instrument_id.to_string()),
        ));
        match exchange {
            Exchange::Nse => lists.nse = entries,
            Exchange::Bse => lists.bse = entries,
        }
    }
    lists
}

/// Downloads the instrument list, keeps a sample of it, and reads it with the app's reader.
async fn instrument_list(s: &mut Session, indices: &IndexLists) -> Option<ListInput> {
    let names: Vec<&str> = Segment::ALL.iter().map(|segment| segment.name()).collect();
    let body = json!({ "exchangeSegmentList": names });
    let answer =
        s.call_keeping("master", Method::POST, "/instruments/master", Some(body), MASTER_TIMEOUT, Body::Sample).await;
    let Some(text) = answer.result().and_then(Value::as_str).map(str::to_owned) else {
        s.say(format!("Instrument list: HTTP {}, no list text in the answer", answer.status));
        return None;
    };
    let input = read_master(&text, indices);
    let sample = sample_lines(&text, &input);
    s.write(&json!({ "kind": "master_sample", "at": Timestamp::now(), "lines_in_list": text.lines().count(), "lines": sample }));
    let bad: u32 = input.bad_rows.values().sum::<u32>() + input.unattributed_bad_rows;
    s.say(format!(
        "Instrument list: HTTP {} in {:.1} s, {} lines, {} option contracts read, {bad} rows skipped",
        answer.status,
        answer.ms as f64 / 1000.0,
        text.lines().count(),
        input.options.len(),
    ));
    for (exchange, name) in [(Exchange::Nse, "NIFTY"), (Exchange::Bse, "SENSEX")] {
        let line = describe_instrument(&input, exchange, name);
        s.say(line);
    }
    Some(input)
}

/// The first lines, and every line of NIFTY's and SENSEX's nearest expiry (their contract ids, from the reader).
fn sample_lines(text: &str, input: &ListInput) -> Vec<String> {
    let mut ids = std::collections::HashSet::new();
    for (exchange, name) in [(Exchange::Nse, "NIFTY"), (Exchange::Bse, "SENSEX")] {
        let rows: Vec<&ListedOption> = rows_of(input, exchange, name);
        if let Some(nearest) = rows.iter().map(|o| o.contract.expiry).min() {
            ids.extend(
                rows.iter().filter(|o| o.contract.expiry == nearest).map(|o| o.contract.instrument_id.to_string()),
            );
        }
    }
    text.lines()
        .enumerate()
        .filter(|(i, line)| *i < FIRST_LINES || line.split('|').nth(1).is_some_and(|id| ids.contains(id.trim())))
        .map(|(_, line)| line.to_owned())
        .collect()
}

fn rows_of<'a>(input: &'a ListInput, exchange: Exchange, name: &str) -> Vec<&'a ListedOption> {
    input.options.iter().filter(|o| o.instrument.exchange == exchange && o.instrument.name == name).collect()
}

fn describe_instrument(input: &ListInput, exchange: Exchange, name: &str) -> String {
    let rows = rows_of(input, exchange, name);
    let mut expiries: BTreeMap<Date, Vec<&ListedOption>> = BTreeMap::new();
    for row in &rows {
        expiries.entry(row.contract.expiry).or_default().push(row);
    }
    let Some((nearest, contracts)) = expiries.iter().next() else {
        return format!("  {name}: no option contracts read");
    };
    let size = contracts[0].contract.size;
    let mut strikes: Vec<Decimal> = contracts.iter().map(|c| c.contract.strike).collect();
    strikes.sort();
    strikes.dedup();
    let gaps: Vec<Decimal> = strikes.windows(2).map(|w| w[1] - w[0]).collect();
    let smallest_gap = gaps.iter().min().map_or("none".to_owned(), ToString::to_string);
    format!(
        "  {name}: {} expiries, nearest {nearest} ({} contracts, {} strikes, smallest strike gap {smallest_gap}), lot size {}, freeze quantity {}, spot {}",
        expiries.len(),
        contracts.len(),
        strikes.len(),
        size.lot_size,
        size.freeze_quantity,
        contracts[0]
            .spot
            .as_ref()
            .map_or("not found".to_owned(), |spot| format!("{} ({})", spot.name, spot.instrument_id)),
    )
}

/// Asks for the NIFTY 50 and SENSEX quotes; gives NIFTY 50's last price.
async fn quotes(s: &mut Session, spots: &[(Segment, u64)]) -> Option<Decimal> {
    if spots.is_empty() {
        s.say("Quotes: no index ids to ask for".to_owned());
        return None;
    }
    let instruments: Vec<Value> = spots.iter().map(|(segment, id)| instrument(*segment, *id)).collect();
    let body = json!({ "instruments": instruments, "xtsMessageCode": TOUCHLINE, "publishFormat": "JSON" });
    let answer = s.call("quotes", Method::POST, "/instruments/quotes", Some(body), CALL_TIMEOUT).await;
    let read = answer.result().and_then(|r| r.get("listQuotes")).map(read_list_quotes).unwrap_or_default();
    let ok: Vec<_> = read.iter().filter_map(|r| r.as_ref().ok()).collect();
    let first_error = read.iter().find_map(|r| r.as_ref().err()).cloned();
    s.say(format!(
        "Quotes: HTTP {}, {} of {} read{}",
        answer.status,
        ok.len(),
        read.len(),
        first_error.map_or(String::new(), |e| format!(" (first problem: {e})")),
    ));
    for quote in &ok {
        let line = format!(
            "  {} {}: last price {}, updated {}, last trade {}, close {}",
            quote.instrument.segment.name(),
            quote.instrument.instrument_id,
            quote.last_price,
            ist(quote.updated_at),
            ist(quote.last_traded_at),
            quote.close.map_or("none".to_owned(), |c| c.to_string()),
        );
        s.say(line);
    }
    let nifty = spots.first().map(|(_, id)| *id);
    ok.iter()
        .find(|q| Some(q.instrument.instrument_id) == nifty && q.instrument.segment == Segment::NseCash)
        .map(|q| q.last_price)
}

fn ist(at: Option<Timestamp>) -> String {
    at.and_then(|t| t.in_tz("Asia/Kolkata").ok())
        .map_or("none".to_owned(), |z| z.strftime("%Y-%m-%d %H:%M:%S IST").to_string())
}

/// NIFTY's call and put at the two strikes nearest spot, nearest expiry; the middle strikes without a spot price.
fn near_atm(list: &ListInput, spot: Option<Decimal>) -> Vec<ListedOption> {
    let rows = rows_of(list, Exchange::Nse, "NIFTY");
    let Some(nearest) = rows.iter().map(|o| o.contract.expiry).min() else { return Vec::new() };
    let mut strikes: Vec<Decimal> =
        rows.iter().filter(|o| o.contract.expiry == nearest).map(|o| o.contract.strike).collect();
    strikes.sort();
    strikes.dedup();
    let centre = spot.unwrap_or_else(|| strikes.get(strikes.len() / 2).copied().unwrap_or_default());
    strikes.sort_by_key(|k| (*k - centre).abs());
    let chosen: Vec<Decimal> = strikes.into_iter().take(2).collect();
    rows.into_iter().filter(|o| o.contract.expiry == nearest && chosen.contains(&o.contract.strike)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn needs_a_server_and_accepts_the_minutes() {
        assert!(parse(&[]).unwrap_err().contains("give the server address"));
        let options = parse(&args("--server https://xts.example.com --minutes 2.5 --yes")).unwrap();
        assert_eq!(options.minutes, 2.5);
        assert!(options.yes && !options.pretend);
        assert!(parse(&args("--server https://xts.example.com --minutes 0")).is_err());
        assert!(parse(&args("--server https://xts.example.com --minutes 31")).is_err());
        let plain = parse(&args("--server http://203.0.113.25:3000")).unwrap();
        assert_eq!(plain.server.to_string(), "http://203.0.113.25:3000", "plain http to any server (decision 0040)");
    }

    #[test]
    fn the_pretend_keys_only_go_to_this_computer() {
        assert!(parse(&args("--server http://127.0.0.1:18080 --pretend")).unwrap().pretend);
        assert!(parse(&args("--server http://[::1]:18080 --pretend")).unwrap().pretend);
        for elsewhere in
            ["https://xts.example.com", "http://xts.example.com", "http://203.0.113.25:3000", "http://localhost:18080"]
        {
            assert!(parse(&args(&format!("--server {elsewhere} --pretend"))).is_err(), "{elsewhere}");
        }
    }

    #[test]
    fn says_short_recordings_in_seconds() {
        assert_eq!(minutes_words(0.5), "30 seconds");
        assert_eq!(minutes_words(5.0), "5 minutes");
    }
}
