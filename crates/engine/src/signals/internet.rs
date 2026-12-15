//! The internet listener (brief ALG-7 part 7b, rules F2-F9; decision 0030): HTTPS on the port on this PC that the
//! router forwards public port 443 to. Only the allowed senders get past the TCP accept (rule F5); any other address is
//! dropped before anything is read and counted. While a certificate is being got, Let's Encrypt's TLS-ALPN-01 check
//! (RFC 8737) is let through for its handshake only. Each connection carries one request: at most 8 connections at
//! once, the request (handshake, headers and body) in full within 2 seconds of the accept, at most 4 KB of body and
//! 120 requests a minute per sender (rule F9). The request then goes through the same route as the local receiver, so
//! a message gets the same checks whichever way it came.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::response::Response;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use jiff::{SignedDuration, Timestamp};
use rustls::ServerConfig;
use rustls::server::Acceptor;
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, Sleep};
use tokio_rustls::LazyConfigAcceptor;
use uuid::Uuid;

use domain::alert_address::SenderList;

use super::receiver::{self, ReceiverState};
use crate::clock::{Clock, start_of_market_day};
use crate::problem::Problem;

/// Rule F9: connections served at once.
pub const MAX_CONNECTIONS: usize = 8;
/// Rule F9: the time from the accept to the last byte of the request.
pub const REQUEST_TIME: Duration = Duration::from_secs(2);
/// Rule F9: requests a minute from one sender.
pub const REQUESTS_PER_MINUTE: usize = 120;
/// RFC 8737: the protocol name Let's Encrypt's TLS-ALPN-01 check asks for.
pub const ACME_TLS_ALPN: &[u8] = b"acme-tls/1";
/// The only protocol the listener speaks to senders.
const HTTP_ALPN: &[u8] = b"http/1.1";
/// Rule F5: one log line per dropped address per hour.
const DROP_LOG_EVERY: SignedDuration = SignedDuration::from_hours(1);
/// Addresses counted one by one in a day; further ones only add to the day's total (bounded memory).
const MAX_TRACKED_DROPS: usize = 10_000;
/// The window of the per-sender limit.
const RATE_WINDOW: SignedDuration = SignedDuration::from_mins(1);
/// How long a stop waits for requests in progress.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// A pause after a failed accept (such as too many open files), so the loop does not spin.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// What the internet listener lets through. The alert address service changes it while the listener runs: the domain,
/// the allowed senders, the certificate in use and, while a certificate is being got, Let's Encrypt's check.
#[derive(Debug)]
pub struct Gate {
    state: RwLock<GateState>,
    drops: Mutex<Drops>,
    rates: Mutex<HashMap<Ipv4Addr, Vec<Timestamp>>>,
}

#[derive(Debug)]
struct GateState {
    domain: Option<String>,
    senders: SenderList,
    https: Option<Arc<ServerConfig>>,
    /// The domain being checked and the configuration that answers the check with its certificate (RFC 8737).
    check: Option<(String, Arc<ServerConfig>)>,
}

/// Addresses dropped since midnight IST (rule F5).
#[derive(Debug, Default)]
struct Drops {
    day: Option<Timestamp>,
    total: u64,
    addresses: HashMap<Ipv4Addr, Dropped>,
}

#[derive(Debug, Clone, Copy)]
struct Dropped {
    count: u64,
    logged_at: Timestamp,
    logged_count: u64,
}

/// The Setup tab's line under the allowed senders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct DroppedToday {
    pub total: u64,
    pub addresses: usize,
}

/// Why a connection was not served; for the log only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turned {
    NoCertificate,
    OtherName,
    NoCheck,
}

impl Gate {
    pub fn new(senders: SenderList) -> Self {
        Self {
            state: RwLock::new(GateState { domain: None, senders, https: None, check: None }),
            drops: Mutex::new(Drops::default()),
            rates: Mutex::new(HashMap::new()),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, GateState> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, GateState> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The saved alert domain; the certificate in use must be for it.
    pub fn set_domain(&self, domain: Option<String>) {
        let mut state = self.write();
        if state.domain != domain {
            state.https = None;
        }
        state.domain = domain;
    }

    pub fn set_senders(&self, senders: SenderList) {
        self.write().senders = senders;
    }

    /// The certificate for the saved domain; `None` until one is got (then only Let's Encrypt's check is answered).
    pub fn set_certificate(&self, key: Option<Arc<CertifiedKey>>) -> Result<(), rustls::Error> {
        let https = key.map(|key| server_config(key, HTTP_ALPN)).transpose()?;
        self.write().https = https;
        Ok(())
    }

    /// Lets Let's Encrypt's check for `domain` through and answers it with `key` (RFC 8737).
    pub fn open_check(&self, domain: &str, key: Arc<CertifiedKey>) -> Result<(), rustls::Error> {
        let config = server_config(key, ACME_TLS_ALPN)?;
        self.write().check = Some((domain.to_owned(), config));
        Ok(())
    }

    pub fn close_check(&self) {
        self.write().check = None;
    }

    pub fn is_checking(&self) -> bool {
        self.read().check.is_some()
    }

    pub fn has_certificate(&self) -> bool {
        self.read().https.is_some()
    }

    fn allows(&self, address: Ipv4Addr) -> bool {
        self.read().senders.contains(address)
    }

    fn check_config(&self, server_name: Option<&str>) -> Option<Arc<ServerConfig>> {
        let state = self.read();
        let (domain, config) = state.check.as_ref()?;
        server_name.filter(|name| name.eq_ignore_ascii_case(domain))?;
        Some(Arc::clone(config))
    }

    fn https_config(&self, server_name: Option<&str>) -> Result<Arc<ServerConfig>, Turned> {
        let state = self.read();
        let https = state.https.as_ref().ok_or(Turned::NoCertificate)?;
        match (state.domain.as_deref(), server_name) {
            (Some(domain), Some(name)) if name.eq_ignore_ascii_case(domain) => Ok(Arc::clone(https)),
            _ => Err(Turned::OtherName),
        }
    }

    /// Counts an address that is not allowed; logs it at most once an hour (rule F5).
    fn count_drop(&self, address: Ipv4Addr, now: Timestamp) {
        let mut drops = self.drops.lock().unwrap_or_else(PoisonError::into_inner);
        let day = start_of_market_day(now);
        if drops.day != Some(day) {
            *drops = Drops { day: Some(day), ..Drops::default() };
        }
        drops.total += 1;
        let tracked = drops.addresses.len();
        let entry = match drops.addresses.get_mut(&address) {
            Some(entry) => entry,
            None if tracked < MAX_TRACKED_DROPS => {
                drops.addresses.insert(address, Dropped { count: 0, logged_at: now - DROP_LOG_EVERY, logged_count: 0 });
                drops.addresses.get_mut(&address).expect("just inserted")
            }
            None => return,
        };
        entry.count += 1;
        if now.duration_since(entry.logged_at) >= DROP_LOG_EVERY {
            tracing::info!(
                event = "receiver.sender_dropped",
                remote_addr = %address,
                dropped = entry.count - entry.logged_count,
                "Dropped a connection from an address that is not an allowed sender"
            );
            entry.logged_at = now;
            entry.logged_count = entry.count;
        }
    }

    /// Rule F5: what was dropped since midnight IST.
    pub fn dropped_today(&self, now: Timestamp) -> DroppedToday {
        let drops = self.drops.lock().unwrap_or_else(PoisonError::into_inner);
        if drops.day != Some(start_of_market_day(now)) {
            return DroppedToday::default();
        }
        DroppedToday { total: drops.total, addresses: drops.addresses.len() }
    }

    /// Rule F9: takes one of the sender's 120 requests of the last minute; false when none is left.
    fn take_request(&self, address: Ipv4Addr, now: Timestamp) -> bool {
        let mut rates = self.rates.lock().unwrap_or_else(PoisonError::into_inner);
        rates.retain(|_, times| times.last().is_some_and(|last| now.duration_since(*last) < RATE_WINDOW));
        let times = rates.entry(address).or_default();
        times.retain(|at| now.duration_since(*at) < RATE_WINDOW);
        if times.len() >= REQUESTS_PER_MINUTE {
            return false;
        }
        times.push(now);
        true
    }
}

fn server_config(key: Arc<CertifiedKey>, alpn: &[u8]) -> Result<Arc<ServerConfig>, rustls::Error> {
    // ring stays the crypto provider for now, as in platform::tls (known issue K-17).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(key)));
    config.alpn_protocols = vec![alpn.to_vec()];
    Ok(Arc::new(config))
}

/// Why the internet listener cannot listen. Shown on the Setup tab.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    #[error("Port {0} on this PC is used by another program. Close it or choose another port.")]
    InUse(u16),
    #[error("Cannot listen on port {0}: {1}.")]
    Other(u16, std::io::Error),
}

/// Takes the port on every IPv4 address of this PC (TradingView does not send to IPv6, rule F1).
pub async fn bind(port: u16) -> Result<TcpListener, BindError> {
    TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => BindError::InUse(port),
        _ => BindError::Other(port, e),
    })
}

/// A running internet listener.
#[derive(Debug)]
pub struct InternetListener {
    pub local_addr: SocketAddr,
    pub since: Timestamp,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl InternetListener {
    /// Starts answering on a port taken with [`bind`].
    pub fn serve(listener: TcpListener, gate: Arc<Gate>, state: ReceiverState) -> std::io::Result<Self> {
        let local_addr = listener.local_addr()?;
        let since = state.clock.now();
        let clock = Arc::clone(&state.clock);
        let shared = Arc::new(Shared {
            gate,
            clock,
            service: TowerToHyperService::new(receiver::router(state)),
            permits: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
        });
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(accept_loop(listener, shared, stopped));
        tracing::info!(event = "receiver.internet_started", local_addr = %local_addr, "Listening for TradingView on the internet port");
        Ok(Self { local_addr, since, stop, task })
    }

    /// Stops taking connections and waits for those in progress.
    pub async fn stop(self) {
        let _ = self.stop.send(());
        if tokio::time::timeout(STOP_TIMEOUT, self.task).await.is_err() {
            tracing::warn!(event = "receiver.stop_timeout", "Internet requests still running after 5 s were cut off");
        }
        tracing::info!(event = "receiver.internet_stopped", local_addr = %self.local_addr, "Stopped listening on the internet port");
    }
}

#[derive(Debug)]
struct Shared {
    gate: Arc<Gate>,
    clock: Arc<dyn Clock>,
    service: TowerToHyperService<axum::Router>,
    permits: Arc<Semaphore>,
}

async fn accept_loop(listener: TcpListener, shared: Arc<Shared>, mut stopped: oneshot::Receiver<()>) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            _ = &mut stopped => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    if let Some((address, permit)) = admit(&shared, &peer) {
                        connections.spawn(serve_connection(Arc::clone(&shared), stream, address, peer, permit));
                    }
                }
                Err(e) => {
                    tracing::warn!(event = "receiver.accept_failed", error = %e, "Could not take a connection on the internet port");
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
    drop(listener);
    let finished = tokio::time::timeout(STOP_TIMEOUT, async { while connections.join_next().await.is_some() {} }).await;
    if finished.is_err() {
        connections.abort_all();
    }
}

/// Rule F5 and F9 before anything is read: an address that is not allowed is dropped, unless Let's Encrypt's check is
/// running (it comes from addresses no one can list); a ninth connection is dropped.
fn admit(shared: &Shared, peer: &SocketAddr) -> Option<(Ipv4Addr, OwnedSemaphorePermit)> {
    let address = match peer.ip() {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => v6.to_ipv4_mapped()?,
    };
    if !shared.gate.allows(address) && !shared.gate.is_checking() {
        shared.gate.count_drop(address, shared.clock.now());
        return None;
    }
    match Arc::clone(&shared.permits).try_acquire_owned() {
        Ok(permit) => Some((address, permit)),
        Err(_) => {
            tracing::warn!(event = "receiver.too_many_connections", remote_addr = %address, "Dropped a connection: 8 are already open");
            None
        }
    }
}

async fn serve_connection(
    shared: Arc<Shared>,
    stream: TcpStream,
    address: Ipv4Addr,
    peer: SocketAddr,
    _permit: OwnedSemaphorePermit,
) {
    let deadline = Instant::now() + REQUEST_TIME;
    let Ok(Ok(start)) = tokio::time::timeout_at(deadline, LazyConfigAcceptor::new(Acceptor::default(), stream)).await
    else {
        return;
    };
    let hello = start.client_hello();
    let wants_check = hello.alpn().is_some_and(|mut protocols| protocols.any(|p| p == ACME_TLS_ALPN));
    let server_name = hello.server_name().map(str::to_owned);
    let allowed = shared.gate.allows(address);
    if wants_check {
        let Some(config) = shared.gate.check_config(server_name.as_deref()) else {
            turn_away(&shared, address, allowed, Turned::NoCheck);
            return;
        };
        // RFC 8737: the check reads the certificate in the handshake; nothing more is said.
        if let Ok(Ok(mut tls)) = tokio::time::timeout_at(deadline, start.into_stream(config)).await {
            let _ = tls.shutdown().await;
            tracing::info!(event = "certificate.check_answered", remote_addr = %address, "Answered Let's Encrypt's check");
        }
        return;
    }
    if !allowed {
        shared.gate.count_drop(address, shared.clock.now());
        return;
    }
    let config = match shared.gate.https_config(server_name.as_deref()) {
        Ok(config) => config,
        Err(turned) => {
            turn_away(&shared, address, allowed, turned);
            return;
        }
    };
    let Ok(Ok(tls)) = tokio::time::timeout_at(deadline, start.into_stream(config)).await else {
        return;
    };
    let left = deadline.saturating_duration_since(Instant::now());
    let service_shared = Arc::clone(&shared);
    let service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
        let shared = Arc::clone(&service_shared);
        async move { Ok::<_, Infallible>(answer(&shared, request, address, peer, deadline).await) }
    });
    let served = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(left)
        .keep_alive(false)
        .serve_connection(TokioIo::new(tls), service)
        .await;
    if let Err(e) = served {
        tracing::debug!(event = "receiver.connection_ended", remote_addr = %address, error = %e, "An internet connection ended early");
    }
}

fn turn_away(shared: &Shared, address: Ipv4Addr, allowed: bool, turned: Turned) {
    if !allowed {
        shared.gate.count_drop(address, shared.clock.now());
        return;
    }
    let why = match turned {
        Turned::NoCertificate => "no certificate yet",
        Turned::OtherName => "it asked for another name",
        Turned::NoCheck => "no certificate is being got",
    };
    tracing::info!(event = "receiver.connection_refused", remote_addr = %address, reason = why, "Closed an internet connection from an allowed sender");
}

async fn answer(
    shared: &Shared,
    request: hyper::Request<Incoming>,
    address: Ipv4Addr,
    peer: SocketAddr,
    deadline: Instant,
) -> Response {
    if !shared.gate.take_request(address, shared.clock.now()) {
        let trace_id = Uuid::new_v4();
        tracing::warn!(event = "alert.too_many_requests", remote_addr = %address, trace_id = %trace_id.simple(), "Refused a request: 120 in the last minute from this sender");
        let detail = "More than 120 requests in a minute from this address. Nothing was traded.";
        return receiver::problem_response(&Problem::new(429, "signals.too_many_requests", detail, trace_id));
    }
    let mut request =
        request.map(|body| BodyByDeadline { body, deadline: Box::pin(tokio::time::sleep_until(deadline)) });
    request.extensions_mut().insert(ConnectInfo(peer));
    match hyper::service::Service::call(&shared.service, request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

/// Rule F9: a request body that fails once the request's 2 seconds are up, so a slow sender cannot hold a connection;
/// the route then answers 400 (unreadable body).
#[derive(Debug)]
struct BodyByDeadline {
    body: Incoming,
    deadline: Pin<Box<Sleep>>,
}

impl hyper::body::Body for BodyByDeadline {
    type Data = Bytes;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn poll_frame(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        if let Poll::Ready(frame) = Pin::new(&mut this.body).poll_frame(cx) {
            return Poll::Ready(frame.map(|f| f.map_err(Into::into)));
        }
        match this.deadline.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Some(Err("the request was not sent in full within 2 seconds".into()))),
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn f5_counts_dropped_addresses_per_day() {
        let gate = Gate::new(SenderList::tradingview());
        let scanner = Ipv4Addr::new(198, 51, 100, 7);
        assert!(!gate.allows(scanner));
        assert!(gate.allows(Ipv4Addr::new(52, 89, 214, 238)));
        gate.count_drop(scanner, at("2026-12-15T05:00:00Z"));
        gate.count_drop(scanner, at("2026-12-15T05:00:01Z"));
        gate.count_drop(Ipv4Addr::new(198, 51, 100, 8), at("2026-12-15T05:00:02Z"));
        assert_eq!(gate.dropped_today(at("2026-12-15T06:00:00Z")), DroppedToday { total: 3, addresses: 2 });
        // A new day (midnight IST is 18:30 UTC) starts again.
        assert_eq!(gate.dropped_today(at("2026-12-15T18:30:00Z")), DroppedToday::default());
        gate.count_drop(scanner, at("2026-12-15T18:30:01Z"));
        assert_eq!(gate.dropped_today(at("2026-12-15T18:31:00Z")), DroppedToday { total: 1, addresses: 1 });
    }

    #[test]
    fn f9_allows_120_requests_a_minute_per_sender() {
        let gate = Gate::new(SenderList::tradingview());
        let sender = Ipv4Addr::new(52, 89, 214, 238);
        let start = at("2026-12-15T05:00:00Z");
        for n in 0..120 {
            assert!(gate.take_request(sender, start + SignedDuration::from_millis(n * 100)), "request {n}");
        }
        assert!(!gate.take_request(sender, start + SignedDuration::from_secs(30)));
        assert!(
            gate.take_request(Ipv4Addr::new(34, 212, 75, 30), start + SignedDuration::from_secs(30)),
            "another sender"
        );
        // A minute after the first request, its place is free again.
        assert!(gate.take_request(sender, start + SignedDuration::from_secs(60)));
    }

    #[test]
    fn f4_lets_the_check_through_only_for_its_domain() {
        let gate = Gate::new(SenderList::tradingview());
        let key = test_key("alerts.yourdomain.example");
        assert!(!gate.is_checking());
        gate.open_check("alerts.yourdomain.example", key).unwrap();
        assert!(gate.is_checking());
        assert!(gate.check_config(Some("ALERTS.yourdomain.example")).is_some());
        assert!(gate.check_config(Some("other.example")).is_none());
        assert!(gate.check_config(None).is_none());
        gate.close_check();
        assert!(gate.check_config(Some("alerts.yourdomain.example")).is_none());
    }

    #[test]
    fn f3_answers_https_only_for_the_saved_domain_with_a_certificate() {
        let gate = Gate::new(SenderList::tradingview());
        gate.set_domain(Some("alerts.yourdomain.example".to_owned()));
        assert_eq!(gate.https_config(Some("alerts.yourdomain.example")).err(), Some(Turned::NoCertificate));
        gate.set_certificate(Some(test_key("alerts.yourdomain.example"))).unwrap();
        assert!(gate.has_certificate());
        assert!(gate.https_config(Some("alerts.yourdomain.example")).is_ok());
        assert_eq!(gate.https_config(Some("203.0.113.24")).err(), Some(Turned::OtherName));
        assert_eq!(gate.https_config(None).err(), Some(Turned::OtherName));
        // A new domain needs its own certificate.
        gate.set_domain(Some("tv.yourdomain.example".to_owned()));
        assert!(!gate.has_certificate());
    }

    fn test_key(domain: &str) -> Arc<CertifiedKey> {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec![domain.to_owned()]).unwrap().self_signed(&key).unwrap();
        let der = rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into());
        let signer = rustls::crypto::ring::sign::any_supported_type(&der).unwrap();
        Arc::new(CertifiedKey::new(vec![cert.der().clone()], signer))
    }
}
