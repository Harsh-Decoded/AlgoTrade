//! The XTS price stream (rule K6, decision 0003): Socket.IO over a WebSocket. XTS's own Python client uses
//! python-socketio 4.6, which speaks Engine.IO protocol 3; today's Rust Socket.IO crates speak only protocol 4, so this
//! is a small client of our own: WebSocket transport only, JSON packets (brief ALG-5: no binary decoder), the server's
//! certificate always checked (plain ws only to 127.0.0.1, rule K6).
//!
//! Engine.IO 3 in short: the server opens with `0{"sid":…,"pingInterval":25000,"pingTimeout":5000}`; the client sends
//! `2` (ping) every pingInterval and the server answers `3` (pong); `1` closes. Socket.IO packets ride inside as `4…`:
//! `40` connected, `41` disconnected, `42["event",data]` an event, `44…` an error.
//! Checked on the owner's broker with a probe on 2026-12-22 (decision 0043): the JSON server's stream answers on
//! /apimarketdata/socket.io/, says `joined` and sends touchlines as `1501-json-full`; the binary server
//! (/apibinarymarketdata) sends prices only as binary packets (`xts-binary-packet`), which this client counts as ignored.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until, timeout};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use url::Url;

use super::API_PATH;
use super::quotes::{Touchline, read_touchline};
use super::rest::XtsError;
use crate::brokers::ServerAddress;
use crate::platform::config::Secret;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the server has, once the WebSocket is up, to send its opening packet.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Engine.IO 3's own heartbeat defaults, used when the opening packet gives none.
const DEFAULT_PING_INTERVAL: Duration = Duration::from_millis(25_000);
const DEFAULT_PING_TIMEOUT: Duration = Duration::from_millis(5_000);
/// The largest message accepted; a touchline is well under a kilobyte.
const MAX_MESSAGE_BYTES: usize = 1 << 20;
/// The touchline event in JSON with every field (publishFormat JSON, broadcastMode Full).
pub const TOUCHLINE_EVENT: &str = "1501-json-full";

/// What the stream needs: the server, and the session from the login (rule K3).
#[derive(Debug, Clone)]
pub struct StreamLogin {
    pub server: ServerAddress,
    pub token: Secret,
    pub user_id: String,
}

/// What the stream reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// The WebSocket is up and the server opened the session.
    Connected,
    /// XTS confirmed the connection ("joined").
    Joined,
    /// A price update (touchline, message 1501).
    Touchline(Touchline),
    /// XTS sent a warning; the stream goes on.
    Warning(String),
}

/// Why the stream ended.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StreamEnd {
    #[error("stopped")]
    Stopped,
    #[error("could not connect: {0}")]
    NotConnected(XtsError),
    #[error("XTS refused the stream: {0}")]
    Refused(String),
    #[error("XTS closed the stream")]
    Closed,
    #[error("nothing from XTS for {secs} s")]
    Silent { secs: u64 },
    #[error("the connection broke: {0}")]
    Lost(String),
}

impl StreamEnd {
    /// The stable reason code for logs and the connection log.
    pub const fn code(&self) -> &'static str {
        match self {
            StreamEnd::Stopped => "stopped",
            StreamEnd::NotConnected(_) => "not_connected",
            StreamEnd::Refused(_) => "refused",
            StreamEnd::Closed => "closed",
            StreamEnd::Silent { .. } => "silent",
            StreamEnd::Lost(_) => "lost",
        }
    }
}

/// Counts of what the stream received, logged when it ends (standard 8.4: no log line per packet).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamCounts {
    pub touchlines: u64,
    /// Price events that could not be read.
    pub unreadable: u64,
    /// Events and packets AlgoTrade does not use, binary ones included.
    pub ignored: u64,
}

/// Connects and runs the stream until it ends or `stop` fires. `on_event` is called for every event, in order, on the
/// stream's own task, so it must not block. Never logs the address with its query: it holds the session token.
pub async fn run(
    login: &StreamLogin,
    tls: Arc<ClientConfig>,
    on_event: impl FnMut(StreamEvent) + Send,
    stop: oneshot::Receiver<()>,
) -> (StreamEnd, StreamCounts) {
    let url = stream_url(login);
    let (host, port) = login.server.host_and_port();
    let tcp = match timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port))).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(e)) => return not_connected(XtsError::Unreachable(e.to_string())),
        Err(_) => return not_connected(XtsError::Timeout { secs: CONNECT_TIMEOUT.as_secs() }),
    };
    if let Err(e) = tcp.set_nodelay(true) {
        tracing::debug!(event = "xts.stream_nodelay_failed", error = %e, "Could not turn off Nagle's algorithm");
    }
    if !login.server.is_encrypted() {
        return handshake_and_run(&url, tcp, on_event, stop).await;
    }
    let Ok(name) = ServerName::try_from(host) else {
        return not_connected(XtsError::Unreachable("the server name is not valid".to_owned()));
    };
    let tls_stream = match timeout(CONNECT_TIMEOUT, TlsConnector::from(tls).connect(name, tcp)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => return not_connected(XtsError::Unreachable(describe(&e))),
        Err(_) => return not_connected(XtsError::Timeout { secs: CONNECT_TIMEOUT.as_secs() }),
    };
    handshake_and_run(&url, tls_stream, on_event, stop).await
}

/// `wss://host/apimarketdata/socket.io/?token=…&userID=…&publishFormat=JSON&broadcastMode=Full&EIO=3&transport=websocket`.
fn stream_url(login: &StreamLogin) -> Url {
    let mut url = login.server.join(&format!("{API_PATH}/socket.io/"));
    // Both pairs of schemes are "special" in the URL standard, so the change cannot fail.
    let scheme = if login.server.is_encrypted() { "wss" } else { "ws" };
    let _ = url.set_scheme(scheme);
    url.query_pairs_mut()
        .append_pair("token", login.token.expose())
        .append_pair("userID", &login.user_id)
        .append_pair("publishFormat", "JSON")
        .append_pair("broadcastMode", "Full")
        .append_pair("EIO", "3")
        .append_pair("transport", "websocket");
    url
}

async fn handshake_and_run<S>(
    url: &Url,
    stream: S,
    on_event: impl FnMut(StreamEvent) + Send,
    stop: oneshot::Receiver<()>,
) -> (StreamEnd, StreamCounts)
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES));
    let handshake = tokio_tungstenite::client_async_with_config(url.as_str(), stream, Some(config));
    match timeout(CONNECT_TIMEOUT, handshake).await {
        Ok(Ok((ws, _response))) => Session::new(ws, on_event).run(stop).await,
        Ok(Err(tungstenite::Error::Http(response))) => {
            let status = response.status().as_u16();
            let refusal = format!("the server answered HTTP {status} to the stream request");
            if matches!(status, 401 | 403) {
                (StreamEnd::Refused(refusal), StreamCounts::default())
            } else {
                not_connected(XtsError::Refused { status, code: String::new(), description: refusal })
            }
        }
        Ok(Err(e)) => not_connected(XtsError::Unreachable(describe(&e))),
        Err(_) => not_connected(XtsError::Timeout { secs: CONNECT_TIMEOUT.as_secs() }),
    }
}

fn not_connected(error: XtsError) -> (StreamEnd, StreamCounts) {
    (StreamEnd::NotConnected(error), StreamCounts::default())
}

/// The Engine.IO opening packet's heartbeat.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPacket {
    ping_interval: Option<u64>,
    ping_timeout: Option<u64>,
}

/// One running stream.
struct Session<S, F> {
    ws: WebSocketStream<S>,
    on_event: F,
    counts: StreamCounts,
    last_heard: Instant,
}

impl<S, F> Session<S, F>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
    F: FnMut(StreamEvent) + Send,
{
    fn new(ws: WebSocketStream<S>, on_event: F) -> Self {
        Self { ws, on_event, counts: StreamCounts::default(), last_heard: Instant::now() }
    }

    async fn run(mut self, mut stop: oneshot::Receiver<()>) -> (StreamEnd, StreamCounts) {
        let (ping_interval, ping_timeout) = match self.wait_for_open(&mut stop).await {
            Ok(heartbeat) => heartbeat,
            Err(end) => return (end, self.counts),
        };
        (self.on_event)(StreamEvent::Connected);
        let silence_limit = ping_interval + ping_timeout;
        let mut next_ping = Instant::now() + ping_interval;
        let end = loop {
            tokio::select! {
                _ = &mut stop => {
                    let _ = self.ws.close(None).await;
                    break StreamEnd::Stopped;
                }
                () = sleep_until(next_ping) => {
                    next_ping += ping_interval;
                    if let Err(e) = self.ws.send(Message::text("2")).await {
                        break StreamEnd::Lost(describe(&e));
                    }
                }
                () = sleep_until(self.last_heard + silence_limit) => {
                    break StreamEnd::Silent { secs: silence_limit.as_secs() };
                }
                frame = self.ws.next() => {
                    self.last_heard = Instant::now();
                    match frame {
                        Some(Ok(Message::Text(text))) => {
                            if let Some(end) = self.on_text(&text).await {
                                break end;
                            }
                        }
                        Some(Ok(Message::Binary(_))) => self.counts.ignored += 1,
                        Some(Ok(Message::Close(_))) | None => break StreamEnd::Closed,
                        Some(Ok(_)) => {}
                        Some(Err(e)) => break StreamEnd::Lost(describe(&e)),
                    }
                }
            }
        };
        (end, self.counts)
    }

    /// Waits for `0{…}` and reads the heartbeat from it.
    async fn wait_for_open(&mut self, stop: &mut oneshot::Receiver<()>) -> Result<(Duration, Duration), StreamEnd> {
        let deadline = Instant::now() + OPEN_TIMEOUT;
        loop {
            let frame = tokio::select! {
                _ = &mut *stop => return Err(StreamEnd::Stopped),
                () = sleep_until(deadline) => {
                    return Err(StreamEnd::NotConnected(XtsError::Timeout { secs: OPEN_TIMEOUT.as_secs() }));
                }
                frame = self.ws.next() => frame,
            };
            match frame {
                Some(Ok(Message::Text(text))) => match parse_packet(&text) {
                    Packet::Open(open) => {
                        let interval = open.ping_interval.map_or(DEFAULT_PING_INTERVAL, Duration::from_millis);
                        let timeout = open.ping_timeout.map_or(DEFAULT_PING_TIMEOUT, Duration::from_millis);
                        return Ok((interval, timeout));
                    }
                    Packet::Event { name: "error", data } => return Err(StreamEnd::Refused(text_of(&data))),
                    Packet::Close | Packet::Disconnect => return Err(StreamEnd::Closed),
                    _ => self.counts.ignored += 1,
                },
                Some(Ok(Message::Close(_))) | None => return Err(StreamEnd::Closed),
                Some(Ok(_)) => self.counts.ignored += 1,
                Some(Err(e)) => return Err(StreamEnd::Lost(describe(&e))),
            }
        }
    }

    /// Handles one text frame; gives the end if the frame ends the stream.
    async fn on_text(&mut self, text: &str) -> Option<StreamEnd> {
        match parse_packet(text) {
            Packet::Pong | Packet::Connect | Packet::Noop => None,
            Packet::Ping => self.ws.send(Message::text("3")).await.err().map(|e| StreamEnd::Lost(describe(&e))),
            Packet::Close | Packet::Disconnect => Some(StreamEnd::Closed),
            Packet::Error(data) => Some(StreamEnd::Refused(data)),
            Packet::Event { name: "joined", .. } => {
                (self.on_event)(StreamEvent::Joined);
                None
            }
            Packet::Event { name: "error", data } => Some(StreamEnd::Refused(text_of(&data))),
            Packet::Event { name: "warning", data } => {
                (self.on_event)(StreamEvent::Warning(text_of(&data)));
                None
            }
            Packet::Event { name: TOUCHLINE_EVENT, data } => {
                match read_touchline(&data) {
                    Ok(touchline) => {
                        self.counts.touchlines += 1;
                        (self.on_event)(StreamEvent::Touchline(touchline));
                    }
                    Err(reason) => {
                        self.counts.unreadable += 1;
                        if self.counts.unreadable == 1 {
                            tracing::warn!(event = "xts.stream_unreadable", reason = %reason, "A price event could not be read; later ones are counted");
                        }
                    }
                }
                None
            }
            Packet::Open(_) | Packet::Event { .. } | Packet::Other => {
                self.counts.ignored += 1;
                None
            }
        }
    }
}

/// One Engine.IO / Socket.IO packet as text.
#[derive(Debug, PartialEq)]
enum Packet<'a> {
    Open(OpenPacketView),
    Close,
    Ping,
    Pong,
    Noop,
    /// Socket.IO `40`.
    Connect,
    /// Socket.IO `41`.
    Disconnect,
    /// Socket.IO `42["name", data]`.
    Event {
        name: &'a str,
        data: Value,
    },
    /// Socket.IO `44…`.
    Error(String),
    /// Anything else: binary events and acknowledgements, messages that cannot be read.
    Other,
}

/// The heartbeat of an opening packet, as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OpenPacketView {
    ping_interval: Option<u64>,
    ping_timeout: Option<u64>,
}

fn parse_packet(text: &str) -> Packet<'_> {
    let mut chars = text.chars();
    match chars.next() {
        Some('0') => serde_json::from_str::<OpenPacket>(chars.as_str()).map_or(Packet::Other, |open| {
            Packet::Open(OpenPacketView { ping_interval: open.ping_interval, ping_timeout: open.ping_timeout })
        }),
        Some('1') => Packet::Close,
        Some('2') => Packet::Ping,
        Some('3') => Packet::Pong,
        Some('6') => Packet::Noop,
        Some('4') => parse_socket_io(chars.as_str()),
        _ => Packet::Other,
    }
}

/// A Socket.IO packet: type digit, optional `/namespace,`, optional acknowledgement id, then the JSON data.
fn parse_socket_io(text: &str) -> Packet<'_> {
    let mut chars = text.chars();
    let kind = chars.next();
    let mut rest = chars.as_str();
    if rest.starts_with('/') {
        rest = rest.split_once(',').map_or("", |(_, after)| after);
    }
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    match kind {
        Some('0') => Packet::Connect,
        Some('1') => Packet::Disconnect,
        Some('2') => parse_event(rest),
        Some('4') => {
            Packet::Error(serde_json::from_str::<Value>(rest).map_or_else(|_| rest.to_owned(), |v| text_of(&v)))
        }
        _ => Packet::Other,
    }
}

fn parse_event(json: &str) -> Packet<'_> {
    // The event name is borrowed from the text when it holds no escapes; XTS's names never do.
    let Some(after_bracket) = json.strip_prefix("[\"") else { return Packet::Other };
    let Some((name, _)) = after_bracket.split_once('"') else { return Packet::Other };
    if name.contains('\\') {
        return Packet::Other;
    }
    match serde_json::from_str::<Vec<Value>>(json) {
        Ok(mut items) if !items.is_empty() => {
            let data = if items.len() > 1 { items.swap_remove(1) } else { Value::Null };
            Packet::Event { name, data }
        }
        _ => Packet::Other,
    }
}

/// An event's data as words: the text itself, or the JSON written out.
fn text_of(data: &Value) -> String {
    match data {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The innermost cause, which names the real problem (a refused connection, an untrusted certificate).
fn describe(error: &(dyn std::error::Error + 'static)) -> String {
    let mut innermost = error;
    while let Some(source) = innermost.source() {
        innermost = source;
    }
    innermost.to_string()
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;
    use serde_json::json;

    use super::*;
    use crate::brokers::xts::{InstrumentRef, Segment};

    fn login(server: &str) -> StreamLogin {
        StreamLogin {
            server: ServerAddress::parse(server).unwrap(),
            token: Secret::new("tok en/1"),
            user_id: "USER1".to_owned(),
        }
    }

    #[test]
    fn k6_the_stream_address_carries_the_session_and_asks_for_json_over_engine_io_3() {
        let url = stream_url(&login("https://xts.example.com"));
        assert_eq!(
            url.as_str(),
            "wss://xts.example.com/apimarketdata/socket.io/?token=tok+en%2F1&userID=USER1&publishFormat=JSON\
             &broadcastMode=Full&EIO=3&transport=websocket"
        );
        assert!(stream_url(&login("http://127.0.0.1:18080")).as_str().starts_with("ws://127.0.0.1:18080/"));
    }

    #[test]
    fn reads_the_opening_packet_and_the_heartbeat_packets() {
        let open = r#"0{"sid":"abc","upgrades":[],"pingInterval":25000,"pingTimeout":60000}"#;
        assert_eq!(
            parse_packet(open),
            Packet::Open(OpenPacketView { ping_interval: Some(25_000), ping_timeout: Some(60_000) })
        );
        assert_eq!(parse_packet("1"), Packet::Close);
        assert_eq!(parse_packet("2"), Packet::Ping);
        assert_eq!(parse_packet("3"), Packet::Pong);
        assert_eq!(parse_packet("40"), Packet::Connect);
        assert_eq!(parse_packet("40/apimarketdata,"), Packet::Connect);
        assert_eq!(parse_packet("41"), Packet::Disconnect);
        assert_eq!(parse_packet("0not json"), Packet::Other);
        assert_eq!(parse_packet(""), Packet::Other);
    }

    #[test]
    fn reads_events_with_or_without_a_namespace_and_an_acknowledgement_id() {
        assert_eq!(
            parse_packet(r#"42["joined","Socket connected"]"#),
            Packet::Event { name: "joined", data: json!("Socket connected") }
        );
        assert_eq!(
            parse_packet(r#"42/apimarketdata,7["error","Invalid token"]"#),
            Packet::Event { name: "error", data: json!("Invalid token") }
        );
        assert_eq!(parse_packet(r#"42["success"]"#), Packet::Event { name: "success", data: Value::Null });
        assert_eq!(parse_packet(r#"44"Not authorized""#), Packet::Error("Not authorized".to_owned()));
        assert_eq!(parse_packet(r#"451-["xts-binary-packet",{"_placeholder":true,"num":0}]"#), Packet::Other);
        assert_eq!(parse_packet("42[\"bro"), Packet::Other);
    }

    #[test]
    fn p2_a_touchline_event_carries_its_json_as_text() {
        let message = json!({
            "MessageCode": 1501, "ExchangeSegment": 2, "ExchangeInstrumentID": 48225, "ExchangeTimeStamp": 1452051310,
            "Touchline": { "LastTradedPrice": 136.45, "LastTradedTime": 1452051309, "Close": 120.1 }
        })
        .to_string();
        let frame = serde_json::to_string(&json!([TOUCHLINE_EVENT, message])).unwrap();
        let text = format!("42{frame}");
        let Packet::Event { name, data } = parse_packet(&text) else { panic!("not an event") };
        assert_eq!(name, TOUCHLINE_EVENT);
        let touchline = read_touchline(&data).unwrap();
        assert_eq!(touchline.instrument, InstrumentRef { segment: Segment::NseFo, instrument_id: 48225 });
        assert_eq!(touchline.last_price, dec!(136.45));
    }

    #[test]
    fn end_reasons_have_stable_codes() {
        let codes: Vec<_> = [
            StreamEnd::Stopped,
            StreamEnd::NotConnected(XtsError::Timeout { secs: 10 }),
            StreamEnd::Refused(String::new()),
            StreamEnd::Closed,
            StreamEnd::Silent { secs: 30 },
            StreamEnd::Lost(String::new()),
        ]
        .iter()
        .map(StreamEnd::code)
        .collect();
        assert_eq!(codes, ["stopped", "not_connected", "refused", "closed", "silent", "lost"]);
    }
}
