//! Sessions after the login (rules A9, B4-B6, C2 and D2): the key store entries, the session read back at start-up,
//! the checks every minute (each one a margin read), the reminders, "Log out" and "Unlink". After a session the broker
//! ended, the next login may be the app's own (`app_login`).

use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use domain::accounts::{Reminder, session_counts, start_up_reminder};

use super::reads::{CheckResult, LastCheck, ReadKind};
use super::records::{self, Change};
use super::service::{Account, Ended, Service, Session};
use super::status::CheckFailed;
use super::words;
use crate::audit::Actor;
use crate::brokers::xts::interactive::{ApiAddress, ApiSession, InteractiveClient, KeyKind};
use crate::brokers::xts::rest::XtsError;
use crate::platform::config::Secret;
use crate::problem::Problem;
use crate::runs::store::Using;

/// How long a logout may take before the app goes on without it.
pub(super) const LOGOUT_TIMEOUT: Duration = Duration::from_secs(5);

/// The key store entry of an account's key and secret (rule A4).
pub(super) fn keys_entry(account_id: Uuid) -> String {
    format!("{account_id}.keys")
}

/// The key store entry of an account's session (rule B4).
pub(super) fn session_entry(account_id: Uuid) -> String {
    format!("{account_id}.session")
}

/// A session as the key store keeps it. The session server is checked again when it is read back.
#[derive(Serialize, Deserialize)]
struct SavedSession {
    token: String,
    user_id: String,
    api: String,
    logged_in_at: Timestamp,
    /// Not in a session saved before brief ALG-25.
    #[serde(default)]
    by_app: bool,
    segments: Vec<String>,
}

/// The session as the key store keeps it: JSON in one text entry.
pub(super) fn saved_session_text(session: &Session) -> Result<Secret, String> {
    let saved = SavedSession {
        token: session.api.token.expose().to_owned(),
        user_id: session.user_id.clone(),
        api: session.api.api.to_string(),
        logged_in_at: session.logged_in_at,
        by_app: session.by_app,
        segments: session.segments.clone(),
    };
    serde_json::to_string(&saved).map(Secret::new).map_err(|e| e.to_string())
}

/// The session read back from the key store, if it still reads under the account's server.
fn read_saved_session(text: &Secret, account: &Account) -> Option<Session> {
    let saved: SavedSession = serde_json::from_str(text.expose()).ok()?;
    let api = ApiAddress::parse(&saved.api, &account.row.server).ok()?;
    if saved.token.is_empty() {
        return None;
    }
    let dealer_client = (account.row.key_kind == KeyKind::Dealer).then(|| account.row.client_code.clone());
    Some(Session {
        session_id: Uuid::new_v4(),
        api: ApiSession { api, token: Secret::new(saved.token), dealer_client },
        user_id: saved.user_id,
        logged_in_at: saved.logged_in_at,
        by_app: saved.by_app,
        segments: saved.segments,
    })
}

/// How a session check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CheckOutcome {
    Valid,
    /// The broker no longer accepts the session.
    Ended,
    /// No answer or an error that may pass: the session is kept.
    Failed,
}

impl Service {
    /// The account's key and secret from the key store (rule A4).
    pub async fn load_keys(&mut self, index: usize) {
        let entry = keys_entry(self.accounts[index].id());
        match self.deps.keys.load(&entry).await {
            Ok(keys) => self.accounts[index].keys = keys,
            Err(e) => {
                tracing::warn!(event = "client_account.key_store_unavailable", account_id = %self.accounts[index].id(), error = %e, "The key store cannot be used");
                self.accounts[index].keys_problem = Some(e.to_string());
                self.key_store_problem = Some(e.to_string());
            }
        }
    }

    /// The day's session from the key store (rule B4). One that no longer counts is removed (rule B5).
    pub async fn read_back_session(&mut self, index: usize, trace_id: Uuid) {
        let account_id = self.accounts[index].id();
        let text = match self.deps.keys.load_text(&session_entry(account_id)).await {
            Ok(Some(text)) => text,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(event = "broker_session.unreadable", trace_id = %trace_id.simple(), account_id = %account_id, error = %e, "Could not read the saved session");
                return;
            }
        };
        let Some(session) = read_saved_session(&text, &self.accounts[index]) else {
            tracing::warn!(event = "broker_session.unreadable", trace_id = %trace_id.simple(), account_id = %account_id, "The saved session does not read; it is removed");
            self.remove_session_entry(index, trace_id).await;
            return;
        };
        let logged_in_at = session.logged_in_at;
        self.accounts[index].session = Some(session);
        if !session_counts(logged_in_at, &self.moment()) {
            self.expire(index, trace_id).await;
        }
    }

    /// Rule B6: every minute from 08:30 to 16:00 IST on trading days, each session that still counts is checked with
    /// the broker; one that no longer counts (rule B5) is removed. A margin read of the screen that runs now counts as
    /// the check (rule C2: the same call).
    pub async fn check_sessions(&mut self, trace_id: Uuid) {
        let moment = self.moment();
        for index in 0..self.accounts.len() {
            let Some(logged_in_at) = self.accounts[index].session.as_ref().map(|session| session.logged_in_at) else {
                continue;
            };
            if !session_counts(logged_in_at, &moment) {
                self.expire(index, trace_id).await;
            } else if !self.check_covered_by_margin_read(index) {
                self.check_session(index, trace_id).await;
            }
        }
        self.note_no_sessions();
    }

    /// Checks one session with the broker (rule B6): the balance read, which needs a valid session. The balance is the
    /// account's margin (rule C2).
    pub async fn check_session(&mut self, index: usize, trace_id: Uuid) -> CheckOutcome {
        let Some(api) = self.accounts[index].session.as_ref().map(|session| session.api.clone()) else {
            return CheckOutcome::Ended;
        };
        let client = match self.client_for(index) {
            Ok(client) => client,
            Err(reason) => {
                self.note_check_failed(index, reason, trace_id).await;
                return CheckOutcome::Failed;
            }
        };
        // the screen's next margin read comes 15 s after this one
        self.accounts[index].reads.slot_mut(ReadKind::Margin).started_at = Some(self.now());
        match client.balance(&api).await {
            Ok(balance) => {
                let now = self.now();
                self.keep_margin(index, balance, now).await;
                self.check_passed(index, now);
                // a balance answer is a margin read that worked: a failed screen read of it no longer stands
                self.margin_read_worked(index, now);
                CheckOutcome::Valid
            }
            Err(XtsError::SessionEnded { code, description }) => {
                self.end_by_broker(index, words::session_refused(&code, &description), trace_id).await;
                CheckOutcome::Ended
            }
            Err(error) => {
                self.note_check_failed(index, error.to_string(), trace_id).await;
                CheckOutcome::Failed
            }
        }
    }

    /// The Interactive client for the account's server.
    pub fn client_for(&mut self, index: usize) -> Result<InteractiveClient, String> {
        if let Some(client) = &self.accounts[index].client {
            return Ok(client.clone());
        }
        let tls = self.deps.tls.clone().map_err(|e| crate::market_data::words::no_certificates(&e))?;
        let client =
            InteractiveClient::new(self.accounts[index].row.server.clone(), &tls).map_err(|e| e.to_string())?;
        self.accounts[index].client = Some(client.clone());
        Ok(client)
    }

    /// A check failed for a reason that may pass: the session is kept, the next check is the retry. Logged when the
    /// reason is new, so a long outage writes one line, not one a minute.
    pub async fn note_check_failed(&mut self, index: usize, reason: String, trace_id: Uuid) {
        let now = self.now();
        let repeated = self.accounts[index].check_failed.as_ref().is_some_and(|failed| failed.reason == reason);
        self.accounts[index].check_failed = Some(CheckFailed { at: now, reason: reason.clone() });
        let result = CheckResult::Failed { reason: reason.clone() };
        self.accounts[index].reads.last_check = Some(LastCheck { at: now, result });
        if repeated {
            return;
        }
        self.log_account(index, "broker_session.check_failed", &reason, trace_id).await;
        tracing::warn!(event = "broker_session.check_failed", trace_id = %trace_id.simple(), account_id = %self.accounts[index].id(), reason = %reason, "A session check failed; the session is kept");
    }

    /// Rule B6: the broker no longer accepts the session, and it ends in the app. The next login is the app's own (brief
    /// ALG-25 J3) or yours; one alert (rule D2), for the app's own after its first try (J9).
    pub async fn end_by_broker(&mut self, index: usize, reason: String, trace_id: Uuid) {
        let now = self.now();
        self.remove_session_entry(index, trace_id).await;
        let account = &mut self.accounts[index];
        account.session = None;
        account.check_failed = None;
        account.ended = Some(Ended { at: now, reason: reason.clone() });
        account.reads.end_session();
        account.reads.last_check = Some(LastCheck { at: now, result: CheckResult::Ended { reason: reason.clone() } });
        let (account_id, name) = (account.id(), account.name().to_owned());
        self.log_account(index, "broker_session.ended", &reason, trace_id).await;
        tracing::warn!(event = "broker_session.ended", trace_id = %trace_id.simple(), account_id = %account_id, "The broker ended the session");
        if !self.ended_for_app(index, now, trace_id).await {
            let alert = words::ended_alert(&name, now, self.moment().is_market_open());
            self.alert_once(account_id, "session_ended", alert);
        }
    }

    /// Rule B5: the session no longer counts (made on an earlier trading day, or past its 24 hours).
    pub async fn expire(&mut self, index: usize, trace_id: Uuid) {
        let Some(session) = self.accounts[index].session.take() else { return };
        self.accounts[index].check_failed = None;
        self.accounts[index].reads.end_session();
        self.remove_session_entry(index, trace_id).await;
        self.log_account(index, "broker_session.expired", &words::expired_detail(session.logged_in_at), trace_id).await;
        tracing::info!(event = "broker_session.expired", trace_id = %trace_id.simple(), account_id = %self.accounts[index].id(), "A broker session no longer counts and was removed");
    }

    /// Removes the account's session from the key store. A failure is logged: the session is gone from the app either
    /// way, and a session read back later is checked before use.
    pub async fn remove_session_entry(&mut self, index: usize, trace_id: Uuid) {
        let account_id = self.accounts[index].id();
        if let Err(e) = self.deps.keys.remove(&session_entry(account_id)).await {
            tracing::warn!(event = "broker_session.remove_failed", trace_id = %trace_id.simple(), account_id = %account_id, error = %e, "Could not remove the session from the key store");
        }
    }

    /// Rule B5, D2: the reminder due now for every linked account without today's session: before the open "log in
    /// before 09:15", from the open "the market is open". None after the close or on a day without trading, and none
    /// for an account whose login is under way, or that the app is about to log in (brief ALG-25 J9).
    pub async fn remind(&mut self, trace_id: Uuid) {
        let moment = self.moment();
        let Some(reminder) = start_up_reminder(&moment) else { return };
        for index in 0..self.accounts.len() {
            let account = &self.accounts[index];
            let logging_in = self.login.as_ref().is_some_and(|login| login.saved_account_id() == Some(account.id()));
            if account.needs_login(&moment) && !logging_in && !self.is_first_app_try_ahead(index) {
                self.send_reminder(index, reminder, trace_id).await;
            }
        }
    }

    /// The reminder's alert and its line in the session log, once per account in 10 minutes (rule D2).
    pub async fn send_reminder(&mut self, index: usize, reminder: Reminder, trace_id: Uuid) {
        let moment = self.moment();
        let reason = match reminder {
            Reminder::BeforeOpen => "login_before_open",
            Reminder::MarketOpen => "market_open_no_login",
        };
        let (account_id, name) = (self.accounts[index].id(), self.accounts[index].name().to_owned());
        if !self.alerts.allow((account_id, reason), moment.at) {
            return;
        }
        let account = &self.accounts[index];
        let reminded = words::ReminderFor {
            name: &name,
            login_method: account.row.login_method,
            last_login_day: account.last_login_at.map(words::ist_date),
            keys_missing: account.keys.is_none(),
            app_tries: self.app_try_failure(index).map(|cause| (cause, self.deps.product.as_str())),
        };
        let (level, title, text) = words::reminder_alert(&reminded, reminder, moment.date);
        self.deps.bus.publish(crate::events::EngineEvent::Notice {
            level: level.as_str(),
            title,
            text,
            at: moment.at,
            link: None,
        });
        self.log_account(index, "broker_login.reminder", &words::reminder_log(&name, reminder), trace_id).await;
        tracing::info!(event = "broker_login.reminder", trace_id = %trace_id.simple(), account_id = %account_id, reminder = reason, "Login reminder sent");
    }

    /// "Log out" (rule B4): ends the API session at the broker and removes it from the key store. The app then makes no
    /// login to the account before the next 08:25; without a session, Log out stops its tries (brief ALG-25 J7).
    /// Logging out an account that is not logged in, with no try to stop, does nothing.
    pub async fn log_out(&mut self, account_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(account_id).ok_or_else(|| not_found(trace_id))?;
        let was_trying = self.is_app_logging_in(index);
        let Some(session) = self.accounts[index].session.take() else {
            if was_trying {
                self.stop_app_logins(index);
                self.accounts[index].ended = None;
                self.audit_logout(index, "operator", trace_id).await;
                self.log_account(index, "broker_session.logged_out", "you logged out", trace_id).await;
                tracing::info!(event = "broker_login.stopped_by_you", trace_id = %trace_id.simple(), account_id = %account_id, "You logged out while the app was trying to log in; it stops");
            }
            return Ok(());
        };
        self.stop_app_logins(index);
        self.accounts[index].check_failed = None;
        self.accounts[index].reads.end_session();
        if let Ok(client) = self.client_for(index) {
            self.log_out_quietly(&client, &session.api, trace_id).await;
        }
        let removed = self.deps.keys.remove(&session_entry(account_id)).await;
        let name = self.accounts[index].name().to_owned();
        self.audit_logout(index, "operator", trace_id).await;
        self.log_account(index, "broker_session.logged_out", "you logged out", trace_id).await;
        tracing::info!(event = "broker_session.logged_out", trace_id = %trace_id.simple(), account_id = %account_id, "Logged out of the broker session");
        removed.map_err(|e| {
            Problem::new(
                503,
                "accounts.key_store_failed",
                format!(
                    "{name} is logged out at the broker, but its session could not be removed from the key store: {e}."
                ),
                trace_id,
            )
        })
    }

    /// "Unlink" (rule A9): removes key, secret and session from the key store, logs out at the broker, and marks the
    /// account unlinked; the account and its records stay. If the key store cannot remove them, nothing changes.
    pub async fn unlink(&mut self, account_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(account_id).ok_or_else(|| not_found(trace_id))?;
        let name = self.accounts[index].name().to_owned();
        if !self.accounts[index].is_linked() {
            return Ok(());
        }
        crate::runs::refuse_if_used(&self.deps.pool, Using::Account(account_id), &name, trace_id).await?;
        if self.login.as_ref().is_some_and(|login| login.saved_account_id() == Some(account_id)) {
            return Err(Problem::new(
                409,
                "accounts.login_in_progress",
                format!("A login to {name} is under way. Finish or cancel it first."),
                trace_id,
            ));
        }
        let key_store_failed = |e: crate::platform::keystore::KeyStoreError| {
            Problem::new(
                503,
                "accounts.key_store_failed",
                format!(
                    "Could not remove {name}’s key and secret from the key store: {e}. {name} stays linked; try again."
                ),
                trace_id,
            )
        };
        self.deps.keys.remove(&keys_entry(account_id)).await.map_err(key_store_failed)?;
        self.deps.keys.remove(&session_entry(account_id)).await.map_err(key_store_failed)?;
        let session = self.accounts[index].session.take();
        self.accounts[index].reads.end_session();
        if let Some(session) = &session
            && let Ok(client) = self.client_for(index)
        {
            self.log_out_quietly(&client, &session.api, trace_id).await;
        }
        let account = &mut self.accounts[index];
        account.keys = None;
        account.keys_problem = None;
        account.check_failed = None;
        account.ended = None;
        let now = self.now();
        let mut unlinked = self.accounts[index].row.clone();
        unlinked.unlinked_at = Some(now);
        let mut audits = vec![
            ("client_account.unlinked", json!({ "account_id": account_id, "name": name })),
            ("client_account.keys_removed", json!({ "account_id": account_id, "name": name })),
        ];
        if session.is_some() {
            audits.push(("broker.logged_out", json!({ "account_id": account_id, "name": name, "reason": "unlink" })));
        }
        let change = Change { at: now, actor: Actor::Operator, mode: self.deps.mode, trace_id };
        records::update_account(&self.deps.pool, &unlinked, change, &audits).await.map_err(|e| {
            tracing::error!(event = "client_account.save_failed", trace_id = %trace_id.simple(), account_id = %account_id, error = %e, "Could not mark the account unlinked");
            Problem::new(
                503,
                "accounts.not_saved",
                format!(
                    "{name}’s key, secret and session were removed, but the account could not be marked unlinked: {}. \
                     It shows as having no key and secret until it is unlinked again.",
                    crate::platform::db::describe(&e)
                ),
                trace_id,
            )
        })?;
        self.accounts[index].row = unlinked;
        self.log_account(index, "broker_session.logged_out", "the account was unlinked", trace_id).await;
        tracing::info!(event = "client_account.unlinked", trace_id = %trace_id.simple(), account_id = %account_id, "Client account unlinked; its key, secret and session were removed");
        Ok(())
    }

    /// The audit entry of a logout. The logout has happened whatever the database says, so a failure is logged.
    async fn audit_logout(&self, index: usize, reason: &str, trace_id: Uuid) {
        let account = &self.accounts[index];
        let change = Change { at: self.now(), actor: Actor::Operator, mode: self.deps.mode, trace_id };
        let details = json!({ "account_id": account.id(), "name": account.name(), "reason": reason });
        if let Err(e) = records::audit_only(&self.deps.pool, change, &[("broker.logged_out", details)]).await {
            tracing::error!(event = "audit.write_failed", trace_id = %trace_id.simple(), account_id = %account.id(), error = %e, "Could not audit the logout");
        }
    }

    /// Ends an API session at the broker, waiting at most 5 s; a failure only means the session ends by itself before
    /// the next trading day.
    pub async fn log_out_quietly(&self, client: &InteractiveClient, api: &ApiSession, trace_id: Uuid) {
        match tokio::time::timeout(LOGOUT_TIMEOUT, client.log_out(api)).await {
            Ok(Ok(())) => {
                tracing::info!(event = "broker_session.closed", trace_id = %trace_id.simple(), "Logged out of the API session at the broker");
            }
            Ok(Err(e)) => {
                tracing::warn!(event = "broker_session.logout_failed", trace_id = %trace_id.simple(), error = %e, "The broker logout failed; the session ends by itself before the next trading day");
            }
            Err(_) => {
                tracing::warn!(event = "broker_session.logout_failed", trace_id = %trace_id.simple(), "The broker logout took too long; the session ends by itself before the next trading day");
            }
        }
    }
}

pub(super) fn not_found(trace_id: Uuid) -> Problem {
    Problem::new(404, "accounts.not_found", "That client account does not exist.", trace_id)
}
