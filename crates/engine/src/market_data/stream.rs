//! The price stream's life (rules K5 and K6): started after each login, reconnected after a loss with growing waits
//! (1, 2, 4, 8 and 16 s, then every 30 s, all day), every subscription sent again once XTS confirms the connection.
//! Prices go straight from the stream's task into the price book; only the stream's state comes to the service.
//! A stream that XTS closes without a word may mean that another login ended the session: the app then asks the server
//! for one price, and logs in again if the session is over (rule K4, brief ALG-22).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use uuid::Uuid;

use domain::market_data::reconnect_wait;

use super::checks::Answer;
use super::service::{Notice, Service, StreamTask};
use super::status::StreamView;
use super::words;
use crate::brokers::xts::socket::{self, StreamCounts, StreamEnd, StreamEvent, StreamLogin};

/// How long stopping the stream may take before its task is aborted.
const STOP_WAIT: Duration = Duration::from_secs(3);

impl Service {
    /// Starts the stream for the current session.
    pub fn start_stream(&mut self) {
        let (Some(session), Ok(tls)) = (&self.session, &self.deps.tls) else { return };
        if self.stream.is_some() {
            return;
        }
        self.next_stream_id += 1;
        let stream_id = self.next_stream_id;
        let login = StreamLogin {
            server: session.client.server().clone(),
            token: session.token.clone(),
            user_id: session.user_id.clone(),
        };
        let (stop, stopped) = oneshot::channel();
        let tls = Arc::clone(tls);
        let prices = Arc::clone(&self.prices);
        let clock = Arc::clone(&self.deps.clock);
        let notices = self.notices_tx.clone();
        let handle = tokio::spawn(async move {
            let events = notices.clone();
            let on_event = move |event: StreamEvent| match event {
                StreamEvent::Touchline(touchline) => {
                    prices.record_tick(touchline, clock.now());
                }
                other => {
                    let _ = events.send(Notice::Stream { stream_id, event: other });
                }
            };
            let (end, counts) = socket::run(&login, tls, on_event, stopped).await;
            let _ = notices.send(Notice::StreamEnded { stream_id, end: end.clone(), counts });
            (end, counts)
        });
        self.stream = Some(StreamTask { id: stream_id, stop: Some(stop), handle });
        self.stream_joined = false;
        if !matches!(self.stream_view, StreamView::Reconnecting { .. }) {
            self.stream_view = StreamView::Connecting { since: self.now() };
        }
    }

    /// Stops the stream, waits briefly for its task to end and logs what it received (decision 0043): the end notice
    /// of a stream that is no longer current is passed over, so this is where a stream AlgoTrade ends is logged.
    pub async fn stop_stream(&mut self, trace_id: Uuid) {
        if let Some(mut task) = self.stream.take() {
            if let Some(stop) = task.stop.take() {
                let _ = stop.send(());
            }
            match tokio::time::timeout(STOP_WAIT, &mut task.handle).await {
                Ok(Ok((end, counts))) => log_stream_end(trace_id, &end, counts),
                Ok(Err(e)) => {
                    tracing::warn!(event = "market_data.stream_counts_lost", trace_id = %trace_id.simple(), error = %e, "The price stream's task failed; what it received is not known");
                }
                Err(_) => {
                    task.handle.abort();
                    tracing::warn!(event = "market_data.stream_counts_lost", trace_id = %trace_id.simple(), error = "did not stop within 3 s", "The price stream did not stop in time; its task was ended and what it received is not known");
                }
            }
        }
        self.stream_joined = false;
        self.stream_view = StreamView::Off;
        self.next_reconnect_at = None;
    }

    fn is_current(&self, stream_id: u64) -> bool {
        self.stream.as_ref().is_some_and(|task| task.id == stream_id)
    }

    pub async fn on_stream_event(&mut self, stream_id: u64, event: StreamEvent) {
        if !self.is_current(stream_id) {
            return;
        }
        match event {
            StreamEvent::Connected => {
                tracing::debug!(event = "market_data.stream_open", stream_id, "The price stream's connection is open");
            }
            StreamEvent::Joined => self.on_joined().await,
            StreamEvent::Warning(text) => {
                tracing::warn!(event = "market_data.stream_warning", stream_id, warning = %text, "XTS sent a warning on the price stream");
                self.log("market_data.stream_warning", &text, Uuid::new_v4()).await;
            }
            // Prices never come here: the stream's task writes them into the price book.
            StreamEvent::Touchline(_) => {}
        }
    }

    /// XTS confirmed the stream: every subscription goes again (rule K5), with whatever the plan wants besides, the
    /// first request at once and the others at least 10 seconds apart (rule P5).
    async fn on_joined(&mut self) {
        let trace_id = Uuid::new_v4();
        let was_lost = matches!(self.stream_view, StreamView::Reconnecting { .. });
        self.stream_joined = true;
        self.stream_view = StreamView::Connected { since: self.now() };
        self.next_reconnect_at = None;
        let restoring = was_lost && self.subscriptions.in_use() > 0;
        self.subscriptions.restore_all();
        self.replan();
        let requests = self.subscriptions.waiting(&self.plan);
        let subscriptions: usize = requests.iter().map(|request| request.instruments.len()).sum();
        let detail = words::to_send_detail(subscriptions, requests.len(), restoring);
        self.log("market_data.stream_connected", &detail, trace_id).await;
        tracing::info!(event = "market_data.stream_connected", trace_id = %trace_id.simple(), subscriptions, requests = requests.len(), restoring, "The price stream is connected");
        self.sync(trace_id).await;
    }

    pub async fn on_stream_ended(&mut self, stream_id: u64, end: StreamEnd, counts: StreamCounts) {
        if !self.is_current(stream_id) {
            return;
        }
        self.stream = None;
        self.stream_joined = false;
        let trace_id = Uuid::new_v4();
        log_stream_end(trace_id, &end, counts);
        match end {
            StreamEnd::Stopped => {}
            StreamEnd::Refused(reason) => self.session_ended(&reason, trace_id).await,
            StreamEnd::Closed => {
                self.stream_lost(&end, trace_id).await;
                self.ask_whether_logged_in(trace_id).await;
            }
            other => self.stream_lost(&other, trace_id).await,
        }
    }

    /// The owner's broker only closes the stream when another login ends the session, and closes every reconnect with
    /// the ended login too (K-74), so its server is asked for one price. "Not logged in" leads to a new login (rule
    /// K4); a price, or no answer, changes nothing: the stream reconnects as after any loss (rule K5).
    async fn ask_whether_logged_in(&mut self, trace_id: Uuid) {
        // The runs and the screens see the lost stream now, not after the server's answer.
        self.publish();
        let (outcome, detail) = match self.ask_server(trace_id).await {
            Answer::Answered { .. } => ("logged_in", String::new()),
            Answer::SessionEnded(reason) => ("session_ended", reason),
            Answer::Failed(problem) => ("no_answer", problem),
            Answer::NotAsked => ("not_asked", "no spot price to ask for".to_owned()),
        };
        tracing::info!(event = "market_data.login_checked", trace_id = %trace_id.simple(), outcome, detail, "Asked XTS whether the Market Data login is still valid, as it closed the price stream");
    }

    /// The stream was lost (rule K5): the next try after 1, 2, 4, 8 and 16 s, then every 30 s.
    async fn stream_lost(&mut self, end: &StreamEnd, trace_id: Uuid) {
        let now = self.now();
        let reason = end.to_string();
        let (since, tries) = match &self.stream_view {
            StreamView::Reconnecting { since, tries, .. } => (*since, tries.saturating_add(1)),
            _ => (now, 0),
        };
        let next_try_at = now.checked_add(reconnect_wait(tries.saturating_add(1))).unwrap_or(now);
        if tries == 0 {
            let wait = words::wait(reconnect_wait(1));
            self.log("market_data.stream_lost", &format!("{reason}; reconnecting in {wait}"), trace_id).await;
            tracing::warn!(event = "market_data.stream_lost", trace_id = %trace_id.simple(), reason = end.code(), error = %reason, "The price stream was lost; reconnecting");
        } else {
            let next = words::ist_time(next_try_at);
            self.log("market_data.reconnect_failed", &format!("try {tries}: {reason}; next try {next}"), trace_id)
                .await;
            tracing::warn!(event = "market_data.reconnect_failed", trace_id = %trace_id.simple(), tries, reason = end.code(), error = %reason, "Reconnecting the price stream failed");
        }
        self.stream_view = StreamView::Reconnecting { since, reason, tries, next_try_at };
        // The 60 seconds to a red light (rule H1) count from the loss, not from the answer to a question asked first.
        self.down_since.get_or_insert(now);
        self.next_reconnect_at = Some(next_try_at);
    }
}

/// Why the stream ended and what it received, in the app log (standard 8.4: counts, not a line per packet). Logged at
/// every end, also when AlgoTrade ends the stream itself (Disconnect, a new login, Quit; decision 0043).
fn log_stream_end(trace_id: Uuid, end: &StreamEnd, counts: StreamCounts) {
    tracing::info!(
        event = "market_data.stream_ended",
        trace_id = %trace_id.simple(),
        reason = end.code(),
        touchlines = counts.touchlines,
        unreadable = counts.unreadable,
        ignored = counts.ignored,
        "The price stream ended"
    );
}
