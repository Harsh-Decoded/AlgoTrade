//! The price stream part of the recording: Engine.IO 3 over a WebSocket, every frame written as it arrives.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use jiff::Timestamp;
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::{self, Message};

use engine::brokers::xts::API_PATH;
use engine::brokers::xts::quotes::read_touchline;
use engine::brokers::xts::socket::TOUCHLINE_EVENT;

use super::CONNECT_TIMEOUT;
use super::session::Session;

/// The stream paths the documents and XTS's own client show, the app's first (crates/engine/src/brokers/xts/socket.rs).
fn stream_paths() -> [String; 3] {
    [format!("{API_PATH}/socket.io/"), format!("{API_PATH}/socketio/"), "/socket.io/".to_owned()]
}
const DEFAULT_PING_INTERVAL: Duration = Duration::from_secs(25);
/// Bytes of a binary frame kept, in hexadecimal.
const BINARY_BYTES_KEPT: usize = 64;

/// What the stream sent, for the summary.
#[derive(Default)]
struct StreamStats {
    frames: u64,
    binary: u64,
    events: BTreeMap<String, u64>,
    touchlines_read: u64,
    touchlines_unreadable: u64,
    first_problem: Option<String>,
    /// Exchange time minus this PC's receive time, in seconds, per readable touchline.
    offsets: Vec<f64>,
    open: Option<String>,
}

pub(super) async fn stream(s: &mut Session, user_id: &str, minutes: f64) {
    let Some(token) = s.token.clone() else { return };
    let until = Instant::now() + Duration::from_secs_f64(minutes * 60.0);
    for full in stream_paths() {
        let mut url = s.server.join(&full);
        let _ = url.set_scheme(if s.server.is_encrypted() { "wss" } else { "ws" });
        url.query_pairs_mut()
            .append_pair("token", token.expose())
            .append_pair("userID", user_id)
            .append_pair("publishFormat", "JSON")
            .append_pair("broadcastMode", "Full")
            .append_pair("EIO", "3")
            .append_pair("transport", "websocket");
        println!("Stream: trying {full} …");
        match connect_and_record(s, &url, until).await {
            Ok(stats) => {
                s.write(
                    &json!({ "kind": "stream_attempt", "at": Timestamp::now(), "path": full, "result": "connected" }),
                );
                summarize_stream(s, &full, &stats);
                return;
            }
            Err(problem) => {
                s.write(&json!({ "kind": "stream_attempt", "at": Timestamp::now(), "path": full, "result": problem }));
                s.say(format!("Stream on {full}: {problem}"));
            }
        }
    }
}

async fn connect_and_record(s: &mut Session, url: &url::Url, until: Instant) -> Result<StreamStats, String> {
    let (host, port) = s.server.host_and_port();
    let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| "no connection within 10 s".to_owned())?
        .map_err(|e| format!("could not connect: {e}"))?;
    if !s.server.is_encrypted() {
        return websocket(s, url, tcp, until).await;
    }
    let name = ServerName::try_from(host).map_err(|_| "the server name is not valid".to_owned())?;
    let tls = timeout(CONNECT_TIMEOUT, TlsConnector::from(s.tls.clone()).connect(name, tcp))
        .await
        .map_err(|_| "no TLS handshake within 10 s".to_owned())?
        .map_err(|e| format!("TLS failed: {e}"))?;
    websocket(s, url, tls, until).await
}

async fn websocket<S>(s: &mut Session, url: &url::Url, stream: S, until: Instant) -> Result<StreamStats, String>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (mut ws, _) = match timeout(CONNECT_TIMEOUT, tokio_tungstenite::client_async(url.as_str(), stream)).await {
        Err(_) => return Err("no WebSocket answer within 10 s".to_owned()),
        Ok(Err(tungstenite::Error::Http(response))) => {
            return Err(format!("the server answered HTTP {}", response.status().as_u16()));
        }
        Ok(Err(e)) => return Err(format!("the WebSocket handshake failed: {e}")),
        Ok(Ok(connected)) => connected,
    };
    let mut stats = StreamStats::default();
    let mut ping_every = DEFAULT_PING_INTERVAL;
    let mut next_ping = tokio::time::Instant::now() + ping_every;
    let deadline = tokio::time::Instant::from_std(until);
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => {
                let _ = ws.close(None).await;
                return Ok(stats);
            }
            () = tokio::time::sleep_until(next_ping) => {
                next_ping += ping_every;
                if ws.send(Message::text("2")).await.is_err() {
                    s.say("Stream: could not send a ping; the connection broke".to_owned());
                    return Ok(stats);
                }
            }
            frame = ws.next() => {
                let received = Timestamp::now();
                match frame {
                    Some(Ok(Message::Text(text))) => {
                        stats.frames += 1;
                        s.write(&json!({ "kind": "frame", "at": received, "text": text.as_str() }));
                        if let Some(interval) = read_frame(&mut stats, text.as_str(), received) {
                            ping_every = interval;
                            next_ping = tokio::time::Instant::now() + ping_every;
                        }
                        if text.as_str() == "2" {
                            let _ = ws.send(Message::text("3")).await;
                        }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        stats.frames += 1;
                        stats.binary += 1;
                        let hex: String = bytes.iter().take(BINARY_BYTES_KEPT).map(|b| format!("{b:02x}")).collect();
                        s.write(&json!({ "kind": "frame", "at": received, "bytes": bytes.len(), "hex_start": hex }));
                    }
                    Some(Ok(Message::Close(close))) => {
                        s.write(&json!({ "kind": "frame", "at": received, "close": close.map(|c| c.reason.to_string()) }));
                        s.say("Stream: the server closed the connection".to_owned());
                        return Ok(stats);
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        s.say(format!("Stream: the connection broke: {e}"));
                        return Ok(stats);
                    }
                    None => {
                        s.say("Stream: the connection ended".to_owned());
                        return Ok(stats);
                    }
                }
            }
        }
    }
}

/// Counts one text frame; gives the ping interval from Engine.IO's opening packet.
fn read_frame(stats: &mut StreamStats, text: &str, received: Timestamp) -> Option<Duration> {
    if let Some(open) = text.strip_prefix('0') {
        stats.open = Some(open.to_owned());
        let interval = serde_json::from_str::<Value>(open).ok()?.get("pingInterval")?.as_u64()?;
        return Some(Duration::from_millis(interval));
    }
    let Some(event) = text.strip_prefix("42") else {
        *stats.events.entry(format!("packet {}", text.chars().take(2).collect::<String>())).or_default() += 1;
        return None;
    };
    let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(event) else {
        *stats.events.entry("unreadable event".to_owned()).or_default() += 1;
        return None;
    };
    let name = parts.first().and_then(Value::as_str).unwrap_or("(no name)").to_owned();
    if name == TOUCHLINE_EVENT {
        match read_touchline(parts.get(1).unwrap_or(&Value::Null)) {
            Ok(touchline) => {
                stats.touchlines_read += 1;
                if let Some(updated) = touchline.updated_at {
                    stats.offsets.push(updated.duration_since(received).as_secs_f64());
                }
            }
            Err(problem) => {
                stats.touchlines_unreadable += 1;
                stats.first_problem.get_or_insert(problem);
            }
        }
    }
    *stats.events.entry(name).or_default() += 1;
    None
}

fn summarize_stream(s: &mut Session, path: &str, stats: &StreamStats) {
    s.say(format!(
        "Stream: connected on {path}; {} frames ({} binary); opening packet {}",
        stats.frames,
        stats.binary,
        stats.open.as_deref().unwrap_or("not received"),
    ));
    let events: Vec<String> = stats.events.iter().map(|(name, n)| format!("{name} {n}")).collect();
    s.say(format!("  events: {}", if events.is_empty() { "none".to_owned() } else { events.join(", ") }));
    s.say(format!(
        "  touchlines ({TOUCHLINE_EVENT}) read by the app's reader: {} of {}{}",
        stats.touchlines_read,
        stats.touchlines_read + stats.touchlines_unreadable,
        stats.first_problem.as_ref().map_or(String::new(), |p| format!(" (first problem: {p})")),
    ));
    let mut offsets = stats.offsets.clone();
    offsets.sort_by(f64::total_cmp);
    if let (Some(first), Some(last)) = (offsets.first(), offsets.last()) {
        let median = offsets[offsets.len() / 2];
        s.say(format!(
            "  time base: ExchangeTimeStamp read as seconds since 1980-01-01 IST is {median:+.1} s from this PC's clock \
             (median of {}; from {first:+.1} s to {last:+.1} s). Near 0 means the time base is right; about −19800 s \
             would mean a UTC base.",
            offsets.len()
        ));
    } else {
        s.say("  time base: no update carried an exchange time".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_opening_packet_events_and_touchlines() {
        let mut stats = StreamStats::default();
        let at = Timestamp::now();
        assert_eq!(
            read_frame(&mut stats, r#"0{"sid":"x","pingInterval":20000,"pingTimeout":5000}"#, at),
            Some(Duration::from_secs(20))
        );
        read_frame(&mut stats, "40", at);
        read_frame(&mut stats, r#"42["joined","ok"]"#, at);
        read_frame(&mut stats, r#"42["1501-json-full","not json"]"#, at);
        assert_eq!(stats.events.get("joined"), Some(&1));
        assert_eq!(stats.events.get("packet 40"), Some(&1));
        assert_eq!(stats.touchlines_unreadable, 1);
        assert!(stats.first_problem.is_some());
    }
}
