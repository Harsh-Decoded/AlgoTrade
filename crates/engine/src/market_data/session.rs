//! Logins, logouts and the set-up form (rules K2-K4 and K7). A login always ends our previous session first, so our
//! own stream ending is never counted as "another login ended our session".

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use domain::instruments::Exchange;
use domain::market_data::reconnect_wait;

use super::SetUp;
use super::records::{self, Provider, Source};
use super::service::{LoginReason, Service, Session};
use super::status::Connection;
use super::words::{self, AlertLevel};
use crate::audit::Actor;
use crate::brokers::ServerAddress;
use crate::brokers::xts::master::{IndexLists, read_index_entry};
use crate::brokers::xts::rest::{Login, XtsClient, XtsError};
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::platform::config::Secret;
use crate::platform::keystore::StoredKeys;
use crate::problem::Problem;

/// How long a logout may take before the app goes on without it.
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the picked instruments' spot prices may take before the stream starts without them.
const FIRST_PRICES_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest key or secret accepted; XTS's are a few dozen characters.
const MAX_KEY_CHARS: usize = 200;
/// The spots the header shows (screen flow; rule P1).
const HEADER_SPOTS: [(Exchange, &str); 2] = [(Exchange::Nse, "NIFTY 50"), (Exchange::Bse, "SENSEX")];

impl Service {
    /// "Test and connect" (rules K2 and K3): checks the form, logs out the old session (the brief: keys changed), logs
    /// in with the new details, and only then keeps the key and secret in the key store and the server in the
    /// database, with audit entries that never hold the values. On any failure nothing new is kept and the old keys,
    /// if any, log in again.
    pub async fn set_up(&mut self, request: SetUp, trace_id: Uuid) -> Result<(), Problem> {
        let bad = |code: &str, detail: &str| Problem::new(400, code, detail, trace_id);
        let provider = Provider::parse(request.provider.trim())
            .ok_or_else(|| bad("market_data.unknown_provider", "Choose the provider: XTS is the only one so far."))?;
        let server = ServerAddress::parse(request.server.trim())
            .map_err(|e| bad("market_data.invalid_server", &format!("Server address: {e}.")))?;
        let key = request.key.expose().trim();
        if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
            return Err(bad("market_data.invalid_key", "Enter the API key your broker gave you."));
        }
        let secret = request.secret.expose().trim();
        if secret.is_empty() || secret.chars().count() > MAX_KEY_CHARS {
            return Err(bad("market_data.invalid_secret", "Enter the secret key your broker gave you."));
        }
        let keys = StoredKeys { key: Secret::new(key), secret: Secret::new(secret) };
        if let Err(e) = self.deps.keys.load(provider.as_str()).await {
            self.key_store_problem = Some(e.to_string());
            self.connection = self.idle_connection();
            return Err(Problem::new(
                503,
                "market_data.no_key_store",
                format!("{e}. Market Data stays off: the key and secret are never written anywhere else."),
                trace_id,
            ));
        }
        self.key_store_problem = None;
        let tls = self.deps.tls.clone().map_err(|e| {
            Problem::new(503, "market_data.no_certificates", words::sentence(&words::no_certificates(&e)), trace_id)
        })?;
        let client = XtsClient::new(server.clone(), tls)
            .map_err(|e| Problem::new(503, "market_data.unreachable", format!("{e}. Nothing was saved."), trace_id))?;
        let had_session = self.session.is_some();
        self.end_session(true, trace_id).await;
        self.connection = Connection::LoggingIn { since: self.now() };
        self.publish();
        let login = match client.login(&keys.key, &keys.secret).await {
            Ok(login) => login,
            Err(error) => {
                self.log("market_data.login_failed", &format!("test login: {error}"), trace_id).await;
                tracing::warn!(event = "market_data.login_failed", trace_id = %trace_id.simple(), reason = error.code(), error = %error, "The test login failed; nothing was saved");
                self.restore_after_failed_set_up(had_session);
                let mut problem = login_problem(&error, trace_id);
                problem.detail.push_str(" Nothing was saved.");
                return Err(problem);
            }
        };
        if let Err(problem) = self.keep(provider, server, &keys, &client, &login, trace_id).await {
            self.restore_after_failed_set_up(had_session);
            return Err(problem);
        }
        self.endings.clear();
        self.on_logged_in(client, login, LoginReason::Operator, trace_id).await;
        Ok(())
    }

    /// Keeps the new keys and server after a successful test login; on failure puts the key store back as it was and
    /// logs the test session out.
    async fn keep(
        &mut self,
        provider: Provider,
        server: ServerAddress,
        keys: &StoredKeys,
        client: &XtsClient,
        login: &Login,
        trace_id: Uuid,
    ) -> Result<(), Problem> {
        let not_kept = |detail: String| Problem::new(503, "market_data.not_saved", detail, trace_id);
        if let Err(e) = self.deps.keys.save(provider.as_str(), keys).await {
            let _ = tokio::time::timeout(LOGOUT_TIMEOUT, client.logout(&login.token)).await;
            return Err(not_kept(format!(
                "The login worked, but the key and secret could not be kept: {e}. Nothing was saved."
            )));
        }
        let source = Source { provider, server };
        let before = self.source.clone();
        let saved =
            records::save_source(&self.deps.pool, &source, before.as_ref(), self.now(), self.deps.mode, trace_id).await;
        if let Err(e) = saved {
            let put_back = match &self.keys {
                Some(old) => self.deps.keys.save(provider.as_str(), old).await,
                None => self.deps.keys.remove(provider.as_str()).await,
            };
            if let Err(put_back) = put_back {
                tracing::error!(event = "market_data.key_store_restore_failed", trace_id = %trace_id.simple(), error = %put_back, "Could not put the old keys back in the key store");
            }
            let _ = tokio::time::timeout(LOGOUT_TIMEOUT, client.logout(&login.token)).await;
            let detail = format!(
                "The login worked, but the settings could not be saved: {}. Nothing was saved.",
                crate::platform::db::describe(&e)
            );
            return Err(not_kept(detail));
        }
        tracing::info!(event = "market_data.keys_saved", trace_id = %trace_id.simple(), provider = provider.as_str(), server = %source.server, "Market Data set up; the key and secret are in the key store");
        self.source = Some(source);
        self.keys = Some(keys.clone());
        Ok(())
    }

    fn restore_after_failed_set_up(&mut self, had_session: bool) {
        self.connection = self.idle_connection();
        if self.is_set_up() {
            if had_session {
                self.next_login = Some((self.now(), LoginReason::Operator));
            } else {
                self.schedule_morning_login();
            }
        }
    }

    /// Connect: logs in now, on any day (rule K4), and forgets earlier ended sessions.
    pub async fn connect(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        if !self.is_set_up() {
            return Err(Problem::new(409, "market_data.not_set_up", "Set up Market Data first.", trace_id));
        }
        self.endings.clear();
        self.log_in(LoginReason::Operator, trace_id).await.map_err(|error| login_problem(&error, trace_id))
    }

    /// Reconnect: a new login, the stream started again and every subscription restored; logins resume after
    /// "another program is using this key".
    pub async fn reconnect(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        self.connect(trace_id).await
    }

    /// Disconnect: stops the stream and logs out; the next morning login, or Connect, logs in again.
    pub async fn disconnect(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        let was_logged_in = self.session.is_some();
        self.end_session(true, trace_id).await;
        let now = self.now();
        if self.is_set_up() {
            self.connection = Connection::Disconnected { at: now };
            self.schedule_morning_login();
        }
        if was_logged_in {
            self.audit_session("market_data.logged_out", Actor::Operator, trace_id, json!({ "reason": "operator" }))
                .await;
            self.log("market_data.logged_out", "you disconnected", trace_id).await;
            tracing::info!(event = "market_data.logged_out", trace_id = %trace_id.simple(), "Disconnected from Market Data");
        }
        self.replan();
        Ok(())
    }

    /// Does now what is waiting for its next try: the stream's reconnect, a login, or the list download.
    pub async fn retry_now(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        if self.next_reconnect_at.take().is_some() {
            self.start_stream();
        } else if matches!(self.connection, Connection::Retrying { .. }) {
            self.next_login = None;
            self.log_in(LoginReason::Retry, trace_id).await.map_err(|error| login_problem(&error, trace_id))?;
        } else if self.session.is_some() && self.list_task.is_none() && !self.has_todays_list() {
            self.start_list_download(trace_id);
        }
        Ok(())
    }

    /// A login the timer called for.
    pub async fn timed_login(&mut self, reason: LoginReason) {
        let trace_id = Uuid::new_v4();
        let is_trading_day = self.deps.calendar.trading.moment(self.now()).is_trading_day;
        if matches!(reason, LoginReason::Morning | LoginReason::Retry) && !is_trading_day {
            // Due on a day without trading: a computer that slept through 08:25, or retries that ran into a
            // holiday. Logins are for trading days (rule K4), so wait for the next trading day's 08:25 login.
            tracing::info!(
                event = "market_data.login_postponed",
                reason = reason.as_str(),
                "No trading today: the next login is at 08:25 IST on the next trading day"
            );
            if matches!(self.connection, Connection::Retrying { .. }) {
                self.connection = self.idle_connection();
            }
            self.schedule_morning_login();
            return;
        }
        match self.connection {
            Connection::NotSetUp | Connection::NoKeyStore { .. } => {}
            Connection::KeyInUseElsewhere { .. } => {
                tracing::info!(
                    event = "market_data.login_skipped",
                    reason = reason.as_str(),
                    "No login: another program uses the key; waiting for Reconnect"
                );
            }
            _ => {
                let _ = self.log_in(reason, trace_id).await;
            }
        }
    }

    /// Logs in with the saved details (rule K3). The state, the log and the next try follow from the outcome.
    pub async fn log_in(&mut self, reason: LoginReason, trace_id: Uuid) -> Result<(), XtsError> {
        let (Some(source), Some(keys)) = (self.source.clone(), self.keys.clone()) else {
            return Ok(());
        };
        self.end_session(true, trace_id).await;
        let now = self.now();
        let tls = match self.deps.tls.clone() {
            Ok(tls) => tls,
            Err(e) => {
                let reason = words::no_certificates(&e);
                self.connection = Connection::LoginRefused { at: now, reason: reason.clone(), trace_id };
                return Err(XtsError::Unreachable(reason));
            }
        };
        self.connection = Connection::LoggingIn { since: now };
        self.publish();
        let result = match XtsClient::new(source.server.clone(), tls) {
            Ok(client) => client.login(&keys.key, &keys.secret).await.map(|login| (client, login)),
            Err(e) => Err(e),
        };
        match result {
            Ok((client, login)) => {
                self.on_logged_in(client, login, reason, trace_id).await;
                Ok(())
            }
            Err(error) => {
                self.on_login_failed(&error, reason, trace_id).await;
                Err(error)
            }
        }
    }

    pub async fn on_logged_in(&mut self, client: XtsClient, login: Login, reason: LoginReason, trace_id: Uuid) {
        let now = self.now();
        let access_ends = login.access_ends;
        let server = client.server().to_string();
        self.session =
            Some(Session { client, token: login.token, user_id: login.user_id, logged_in_at: now, access_ends });
        self.connection = Connection::Connected { since: now };
        self.login_failures = 0;
        self.schedule_morning_login();
        let actor = if reason == LoginReason::Operator { Actor::Operator } else { Actor::System };
        let details = json!({
            "provider": Provider::Xts.as_str(),
            "server": server,
            "reason": reason.as_str(),
            "access_ends": access_ends.map(|date| date.to_string()),
        });
        self.audit_session("market_data.logged_in", actor, trace_id, details).await;
        let valid_until = words::session_ends(now);
        self.log(
            "market_data.logged_in",
            &format!("session valid until {}", words::ist_day_time(valid_until)),
            trace_id,
        )
        .await;
        tracing::info!(event = "market_data.logged_in", trace_id = %trace_id.simple(), reason = reason.as_str(), access_ends = ?access_ends, "Logged in to Market Data");
        if let Some(ends) = access_ends
            && domain::market_data::access_ends_soon(self.day, ends)
        {
            self.alert(
                AlertLevel::Warning,
                "Market Data API access ends soon".to_owned(),
                format!(
                    "Your Market Data API access ends on {}. Ask your broker to renew it before then.",
                    words::long_date(ends)
                ),
            );
        }
        self.fetch_header_spots(trace_id).await;
        self.fetch_first_prices(trace_id).await;
        self.start_stream();
    }

    async fn on_login_failed(&mut self, error: &XtsError, reason: LoginReason, trace_id: Uuid) {
        let now = self.now();
        self.log("market_data.login_failed", &error.to_string(), trace_id).await;
        tracing::warn!(event = "market_data.login_failed", trace_id = %trace_id.simple(), reason = reason.as_str(), code = error.code(), error = %error, "The Market Data login failed");
        if matches!(error, XtsError::Refused { status, .. } if *status < 500) {
            self.connection = Connection::LoginRefused { at: now, reason: error.to_string(), trace_id };
            self.schedule_morning_login();
            if reason != LoginReason::Operator {
                self.alert(
                    AlertLevel::Error,
                    "Market Data login refused".to_owned(),
                    format!(
                        "The server said: {error}. Prices stop until the next login at 08:25 IST on a trading day, or \
                         until you press Connect on the Market Data page."
                    ),
                );
            }
            return;
        }
        self.login_failures = self.login_failures.saturating_add(1);
        let next_try_at = now.checked_add(reconnect_wait(self.login_failures)).unwrap_or(now);
        let since = match &self.connection {
            Connection::Retrying { since, .. } => *since,
            _ => now,
        };
        self.connection = Connection::Retrying { since, reason: error.to_string(), next_try_at };
        self.next_login = Some((next_try_at, LoginReason::Retry));
    }

    /// Ends our session: the stream stopped, the session logged out when `logout` (not when XTS already ended it),
    /// subscriptions forgotten (a new session starts with none), a running list download stopped (it used the old
    /// session).
    pub async fn end_session(&mut self, logout: bool, trace_id: Uuid) {
        self.stop_stream(trace_id).await;
        if let Some(task) = self.list_task.take() {
            task.handle.abort();
        }
        if let Some(session) = self.session.take()
            && logout
        {
            match tokio::time::timeout(LOGOUT_TIMEOUT, session.client.logout(&session.token)).await {
                Ok(Ok(())) => {
                    tracing::info!(event = "market_data.session_closed", trace_id = %trace_id.simple(), "Logged out of the Market Data session")
                }
                Ok(Err(e)) if e.is_not_available() => {
                    tracing::info!(event = "market_data.session_closed", trace_id = %trace_id.simple(), "The server offers no logout; the Market Data session ends by itself within 24 hours")
                }
                Ok(Err(e)) => {
                    tracing::warn!(event = "market_data.logout_failed", trace_id = %trace_id.simple(), error = %e, "The logout failed; the session ends by itself within 24 hours")
                }
                Err(_) => {
                    tracing::warn!(event = "market_data.logout_failed", trace_id = %trace_id.simple(), "The logout took too long; the session ends by itself within 24 hours")
                }
            }
        }
        self.subscriptions.clear();
    }

    /// XTS said our session is no longer valid (rule K4): another login with the key, or the token expired. Logs in
    /// again on a trading day, unless this is the third ending within 10 minutes: then another program uses the key,
    /// and the app stops logging in until you press Reconnect.
    pub async fn session_ended(&mut self, reason: &str, trace_id: Uuid) {
        let now = self.now();
        self.log("market_data.session_ended", reason, trace_id).await;
        tracing::warn!(event = "market_data.session_ended", trace_id = %trace_id.simple(), reason, "XTS ended the Market Data session");
        self.end_session(false, trace_id).await;
        if self.endings.record(now) {
            self.connection = Connection::KeyInUseElsewhere { since: now, reason: reason.to_owned() };
            self.next_login = None;
            self.log("market_data.stopped_logging_in", "the 3rd ended session in 10 minutes", trace_id).await;
            tracing::error!(event = "market_data.key_in_use_elsewhere", trace_id = %trace_id.simple(), "Stopped logging in: another program is using the Market Data key");
            self.alert(
                AlertLevel::Error,
                "Another program is using this Market Data key".to_owned(),
                "Another login ended our session 3 times in 10 minutes. Only one session is allowed per key, so close \
                 the other program (or the other copy of this app), then press Reconnect on the Market Data page."
                    .to_owned(),
            );
            self.replan();
            return;
        }
        if self.deps.calendar.trading.moment(now).is_trading_day {
            let _ = self.log_in(LoginReason::SessionEnded, trace_id).await;
        } else {
            self.connection = self.idle_connection();
            self.schedule_morning_login();
        }
        self.replan();
    }

    /// The ids of NIFTY 50 and SENSEX from the index lists, for the header (rule P1). A failure leaves the header
    /// without them until the next login; the stream goes on.
    async fn fetch_header_spots(&mut self, trace_id: Uuid) {
        let Some(session) = &self.session else { return };
        let mut lists = IndexLists::default();
        for segment in [Segment::NseCash, Segment::BseCash] {
            match session.client.index_list(&session.token, segment).await {
                Ok(entries) => {
                    let entries = entries.iter().filter_map(|entry| read_index_entry(entry)).collect();
                    match segment.exchange() {
                        Exchange::Nse => lists.nse = entries,
                        Exchange::Bse => lists.bse = entries,
                    }
                }
                Err(e) => {
                    tracing::warn!(event = "market_data.index_list_failed", trace_id = %trace_id.simple(), segment = segment.name(), error = %e, "Could not read the index list");
                }
            }
        }
        let spots: Vec<_> = HEADER_SPOTS.iter().filter_map(|(exchange, name)| lists.find(*exchange, name)).collect();
        if spots.is_empty() {
            return;
        }
        let names = spots.iter().map(|spot| spot.name.as_str()).collect::<Vec<_>>().join(" and ");
        self.header_spots = spots;
        self.log("market_data.index_list", &format!("spot ids for {names}"), trace_id).await;
    }

    /// The spot prices the windows of the picked instruments are placed at, asked for before the stream starts: then
    /// the windows go in its first requests instead of waiting 10 seconds for a spot to stream first (rule P5).
    async fn fetch_first_prices(&mut self, trace_id: Uuid) {
        self.replan();
        let spots: BTreeSet<InstrumentRef> =
            self.plan.picks.iter().filter_map(|pick| pick.refs.first()).copied().collect();
        let unknown: Vec<InstrumentRef> = spots.into_iter().filter(|spot| self.prices.get(spot).is_none()).collect();
        let Some(session) = self.session.as_ref().filter(|_| !unknown.is_empty()) else { return };
        match tokio::time::timeout(FIRST_PRICES_TIMEOUT, session.client.quotes(&session.token, &unknown)).await {
            Ok(Ok(quotes)) => quotes.into_iter().for_each(|quote| {
                self.prices.update(quote);
            }),
            Ok(Err(e)) => {
                tracing::warn!(event = "market_data.first_prices_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the picked instruments' spot prices; their windows follow once the spots stream");
            }
            Err(_) => {
                tracing::warn!(event = "market_data.first_prices_failed", trace_id = %trace_id.simple(), "Reading the picked instruments' spot prices took too long; their windows follow once the spots stream");
            }
        }
    }

    async fn audit_session(&self, event: &'static str, actor: Actor, trace_id: Uuid, details: serde_json::Value) {
        let at = self.now();
        if let Err(e) =
            records::audit_session(&self.deps.pool, event, actor, at, self.deps.mode, trace_id, details).await
        {
            tracing::error!(event = "audit.write_failed", trace_id = %trace_id.simple(), audit_event = event, error = %e, "Could not audit the Market Data session change");
        }
    }
}

/// The words for a failed login, for the set-up form and the Connect button.
fn login_problem(error: &XtsError, trace_id: Uuid) -> Problem {
    match error {
        XtsError::Refused { status, description, .. } if *status < 500 => Problem::new(
            401,
            "market_data.login_refused",
            format!("Login refused. The server said: “{description}”."),
            trace_id,
        ),
        XtsError::SessionEnded { description, .. } => Problem::new(
            401,
            "market_data.login_refused",
            format!("Login refused. The server said: “{description}”."),
            trace_id,
        ),
        XtsError::TooManyRequests => Problem::new(
            503,
            "market_data.too_many_requests",
            "The server answered “too many requests”. Try again in a minute.",
            trace_id,
        ),
        other => Problem::new(
            503,
            "market_data.unreachable",
            format!("Could not log in: {other}. Check the server address and the internet connection."),
            trace_id,
        ),
    }
}
