//! The alert receiver (decision 0012): an HTTP server on a loopback address that answers only
//! `POST /hooks/tradingview`. It replies as soon as the alert's records are stored and leaves the decision to the
//! worker. While the database is down it refuses alerts with 503 and writes each one to the app log only; they are
//! never replayed (decision 0023, pick 2).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, FailedToBufferBody};
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::Instrument;
use uuid::Uuid;

use super::body::{self, MAX_BODY_BYTES};
use super::intake::{self, Arrival, Body, IntakeContext, Reply};
use crate::clock::Clock;
use crate::events::EngineEvent;
use crate::health::DatabaseHealth;
use crate::platform::config::ReceiverSettings;
use crate::platform::db;
use crate::problem::Problem;

/// Longest time one alert may take to check and store before the sender gets 503 (TradingView waits 3 s).
const HANDLING_TIMEOUT: Duration = Duration::from_millis(2500);
/// How long a stop waits for requests in progress.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct ReceiverState {
    pub intake: Arc<IntakeContext>,
    pub health: watch::Receiver<DatabaseHealth>,
    /// Asks the health monitor to check at once (a write failed).
    pub wake_health: Arc<Notify>,
    pub clock: Arc<dyn Clock>,
}

/// Why the receiver cannot listen. Shown on the start-up check screen.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    #[error("Port {} on {} is already used by another program. Close it or choose another alert_receiver.port.", .0.port(), .0.ip())]
    InUse(SocketAddr),
    #[error("Cannot listen on {0}: {1}.")]
    Other(SocketAddr, std::io::Error),
}

/// Takes the receiver's address; done at start-up so a busy port fails the start-up check.
pub async fn bind(settings: &ReceiverSettings) -> Result<TcpListener, BindError> {
    TcpListener::bind(settings.address).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => BindError::InUse(settings.address),
        _ => BindError::Other(settings.address, e),
    })
}

/// A running receiver.
#[derive(Debug)]
pub struct ReceiverHandle {
    pub local_addr: SocketAddr,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl ReceiverHandle {
    /// Stops taking requests and waits for those in progress.
    pub async fn stop(self) {
        let _ = self.stop.send(());
        if tokio::time::timeout(STOP_TIMEOUT, self.task).await.is_err() {
            tracing::warn!(event = "receiver.stop_timeout", "Requests still running after 5 s were cut off");
        }
    }
}

/// The one route both receivers answer: this one on the loopback address and the internet listener (brief ALG-7 rule
/// F9), so a message gets the same checks whichever way it came.
pub(crate) fn router(state: ReceiverState) -> Router {
    Router::new()
        .route(ReceiverSettings::PATH, post(handle_alert))
        // The handler reads the limit itself, so an oversized body still leaves a receipt.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}

/// Starts answering on an address taken with [`bind`].
pub fn serve(listener: TcpListener, state: ReceiverState) -> std::io::Result<ReceiverHandle> {
    let local_addr = listener.local_addr()?;
    let router = router(state);
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let service = router.into_make_service_with_connect_info::<SocketAddr>();
        let serving = axum::serve(listener, service).with_graceful_shutdown(async {
            let _ = stopped.await;
        });
        if let Err(e) = serving.await {
            tracing::error!(event = "receiver.failed", error = %e, "The alert receiver stopped with an error");
        }
    });
    Ok(ReceiverHandle { local_addr, stop, task })
}

async fn handle_alert(
    State(state): State<ReceiverState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let arrival = Arrival {
        received_at: state.clock.now(),
        started: Instant::now(),
        trace_id: Uuid::new_v4(),
        remote_addr: peer.to_string(),
    };
    let span = tracing::info_span!("alert", trace_id = %arrival.trace_id.simple());
    async move {
        let request = match body {
            Ok(bytes) => Body::Read(bytes),
            Err(BytesRejection::FailedToBufferBody(FailedToBufferBody::LengthLimitError(_))) => Body::TooLarge,
            Err(e) => {
                tracing::warn!(event = "alert.unreadable", error = %e, "Could not read the request body");
                let problem = Problem::new(400, "signals.unreadable_body", "The request body could not be read.", arrival.trace_id);
                return problem_response(&problem);
            }
        };
        if !state.health.borrow().is_up() {
            return refuse(&state, &arrival, &request);
        }
        match tokio::time::timeout(HANDLING_TIMEOUT, intake::receive(&state.intake, &arrival, request)).await {
            Ok(Ok(reply)) => reply_response(&reply, arrival.trace_id),
            Ok(Err(e)) => {
                if db::is_connection_error(&e) {
                    state.wake_health.notify_one();
                }
                tracing::error!(event = "alert.store_failed", error = %e, "Could not store the alert; nothing was acknowledged");
                let detail = "The alert could not be stored, so it was not accepted. Nothing was traded.";
                problem_response(&Problem::new(503, "signals.store_failed", detail, arrival.trace_id))
            }
            Err(_) => {
                state.wake_health.notify_one();
                tracing::error!(event = "alert.store_timeout", "Storing the alert took longer than 2.5 s");
                let detail = "Storing the alert took too long, so it may not have been accepted. Nothing was traded.";
                problem_response(&Problem::new(503, "signals.store_timeout", detail, arrival.trace_id))
            }
        }
    }
    .instrument(span)
    .await
}

/// Database down: answer 503 and keep the alert in the app log only (decision 0023, pick 2).
fn refuse(state: &ReceiverState, arrival: &Arrival, request: &Body) -> Response {
    let stored = match request {
        Body::Read(bytes) => body::read(bytes, &state.intake.book().secret_values()).stored,
        Body::TooLarge => body::too_large_body(),
    };
    tracing::warn!(
        event = "alert.refused",
        reason = "database_down",
        body = %stored,
        remote_addr = %arrival.remote_addr,
        "Alert refused: the database is not reachable"
    );
    state
        .intake
        .bus
        .publish(EngineEvent::AlertRefused { received_at: arrival.received_at, trace_id: arrival.trace_id });
    let detail = "The database is not reachable, so alerts are refused until it is back. Nothing was traded.";
    problem_response(&Problem::new(503, "signals.database_unavailable", detail, arrival.trace_id))
}

fn reply_response(reply: &Reply, trace_id: Uuid) -> Response {
    let body = match reply {
        Reply::Accepted { alert_id, decision_id } => {
            json!({ "result": "accepted", "alert_id": alert_id, "decision_id": decision_id, "trace_id": trace_id.simple().to_string() })
        }
        Reply::Ignored { reason, decision_id } => {
            json!({ "result": "ignored", "reason": reason.as_str(), "decision_id": decision_id, "trace_id": trace_id.simple().to_string() })
        }
        Reply::Rejected(problem) => return problem_response(problem),
    };
    json_response(StatusCode::OK, "application/json", body.to_string())
}

pub(crate) fn problem_response(problem: &Problem) -> Response {
    let status = StatusCode::from_u16(problem.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::to_string(problem).unwrap_or_default();
    json_response(status, "application/problem+json", body)
}

fn json_response(status: StatusCode, content_type: &'static str, body: String) -> Response {
    let mut response = (status, body).into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::mpsc;

    use super::*;
    use crate::clock::SystemClock;
    use crate::events::EventBus;
    use crate::platform::config::TradingMode;
    use crate::signals::intake::NoticeGates;
    use crate::signals::strategies::StrategyBook;

    #[tokio::test]
    async fn refuses_alerts_with_503_and_touches_no_database_while_it_is_down() {
        // A pool that would fail if anything tried to use it.
        let pool = PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new().host("127.0.0.1").port(9));
        let (decisions, _queue) = mpsc::channel(1);
        let bus = EventBus::new();
        let mut events = bus.subscribe();
        let (_book, strategies) = watch::channel(Arc::new(StrategyBook::default()));
        let intake = Arc::new(IntakeContext {
            pool,
            strategies,
            mode: TradingMode::Paper,
            bus,
            decisions,
            notices: Arc::new(std::sync::Mutex::new(NoticeGates::default())),
        });
        let down = DatabaseHealth::Down { since: jiff::Timestamp::now(), problem: "connection refused".to_owned() };
        let (_keep, health) = watch::channel(down);
        let state =
            ReceiverState { intake, health, wake_health: Arc::new(Notify::new()), clock: Arc::new(SystemClock) };
        let handle = serve(TcpListener::bind("127.0.0.1:0").await.unwrap(), state).unwrap();

        let body = r#"{"strategy":"DEMO","instrument":"NIFTY","side":"Long","candle_time":"2026-12-14T11:23:00+05:30","secret":"x"}"#;
        let mut stream = tokio::net::TcpStream::connect(handle.local_addr).await.unwrap();
        let request = format!(
            "POST /hooks/tradingview HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();

        assert!(response.starts_with("HTTP/1.1 503"), "{response}");
        assert!(response.contains("signals.database_unavailable"), "{response}");
        assert!(matches!(events.try_recv(), Ok(EngineEvent::AlertRefused { .. })));
        handle.stop().await;
    }
}
