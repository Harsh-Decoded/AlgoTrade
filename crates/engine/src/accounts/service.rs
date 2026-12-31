//! The accounts service task: its state, its loop and what it publishes. The daily login is in `login`, the logins the
//! app makes by itself in `app_login`; sessions, checks, reminders, log out and unlink are in `session`; the reads of
//! the account at the broker in `reads`.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::Date;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

use domain::accounts::{AlertGate, SESSION_LASTS, next_reminder, next_session_check, session_counts};
use domain::market_time::{MarketMoment, ist_timestamp};

use super::app_login::{AppLogins, AppTry};
use super::login::{Begun, Login};
use super::reads::{CheckResult, LastCheck, ReadTasks, Reads};
use super::records::{self, AccountRow, LogLine, LoginMethod};
use super::status::{AccountState, AccountView, AccountsStatus, AppReason, CheckFailed, LoginOutcome};
use super::view::ReadsSnapshot;
use super::words;
use super::{AccountsDeps, Command, Published, Started};
use crate::brokers::xts::interactive::{ApiSession, InteractiveClient};
use crate::events::EngineEvent;
use crate::market_data::KeyStoreView;
use crate::market_data::words::AlertLevel;
use crate::platform::keystore::StoredKeys;
use crate::problem::Problem;

/// An open API session of an account (rule B4).
#[derive(Debug, Clone)]
pub(super) struct Session {
    /// New with each login and each session read back at start-up: a read of an earlier session is dropped.
    pub session_id: Uuid,
    pub api: ApiSession,
    pub user_id: String,
    pub logged_in_at: Timestamp,
    /// The app made its login by itself (brief ALG-25 J10).
    pub by_app: bool,
    /// The exchange segments of the login, such as NSEFO (rule C7).
    pub segments: Vec<String>,
}

/// The broker ended today's session (rule B6).
#[derive(Debug, Clone)]
pub(super) struct Ended {
    pub at: Timestamp,
    pub reason: String,
}

/// One client account and what the service knows about it.
#[derive(Debug)]
pub(super) struct Account {
    pub row: AccountRow,
    /// The key and secret from the key store; `None` when the account is unlinked or the key store has none.
    pub keys: Option<StoredKeys>,
    /// Why the key and secret could not be read, if they could not.
    pub keys_problem: Option<String>,
    pub session: Option<Session>,
    /// Cleared by a new login and at the start of each market day.
    pub ended: Option<Ended>,
    pub last_login_at: Option<Timestamp>,
    pub check_failed: Option<CheckFailed>,
    /// The Interactive client for the account's server, made when first needed.
    pub client: Option<InteractiveClient>,
    /// The margin, order book and positions read from the broker, and the last session check (rules B6, C2, C3).
    pub reads: Reads,
    /// The logins the app makes to it by itself (brief ALG-25).
    pub app_logins: AppLogins,
}

impl Account {
    pub fn new(row: AccountRow, last_login_at: Option<Timestamp>) -> Self {
        Self {
            row,
            keys: None,
            keys_problem: None,
            session: None,
            ended: None,
            last_login_at,
            check_failed: None,
            client: None,
            reads: Reads::default(),
            app_logins: AppLogins::default(),
        }
    }

    pub fn id(&self) -> Uuid {
        self.row.account_id
    }

    pub fn name(&self) -> &str {
        self.row.name.as_str()
    }

    pub fn is_linked(&self) -> bool {
        self.row.unlinked_at.is_none()
    }

    /// The session, while it counts at `moment` (rule B5).
    pub fn counting_session(&self, moment: &MarketMoment) -> Option<&Session> {
        self.session.as_ref().filter(|session| session_counts(session.logged_in_at, moment))
    }

    /// Rule B5: linked, a trading day, and no session that counts.
    pub fn needs_login(&self, moment: &MarketMoment) -> bool {
        self.is_linked() && moment.is_trading_day && self.counting_session(moment).is_none()
    }
}

pub(super) struct Service {
    pub deps: AccountsDeps,
    commands: mpsc::Receiver<Command>,
    published: watch::Sender<Published>,
    /// The published status's revision.
    revision: u64,
    /// The market day (IST) the state below belongs to.
    pub day: Date,
    /// Oldest first.
    pub accounts: Vec<Account>,
    pub key_store_problem: Option<String>,
    pub load_problem: Option<String>,
    pub login: Option<Login>,
    /// The app's own login under way, beside this loop (brief ALG-25 J8).
    pub app_try: Option<AppTry>,
    pub last_login: Option<LoginOutcome>,
    pub next_check_at: Timestamp,
    pub next_reminder_at: Timestamp,
    /// Rule D2: each reason alerts once per account per 10 minutes.
    pub alerts: AlertGate<(Uuid, &'static str)>,
    /// The reads under way (rules C2 and C3).
    pub read_tasks: ReadTasks,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service").field("accounts", &self.accounts.len()).finish_non_exhaustive()
    }
}

impl Service {
    pub fn new(deps: AccountsDeps, commands: mpsc::Receiver<Command>) -> (Self, watch::Receiver<Published>) {
        let now = deps.clock.now();
        let moment = deps.calendar.trading.moment(now);
        let status = AccountsStatus {
            key_store: KeyStoreView { kind: deps.keys.kind(), problem: None },
            accounts: Vec::new(),
            login: None,
            last_login: None,
            next_trading_day: deps.calendar.trading.next_trading_day(moment.date),
            light: words::light(&words::LightInput { accounts: &[], login: None, moment, load_problem: None }),
            revision: 0,
        };
        let (published, receiver) =
            watch::channel(Published { status, reads: HashMap::new(), sessions: HashMap::new() });
        let next_check_at = next_session_check(now, &deps.calendar.trading);
        let next_reminder_at = next_reminder(now, &deps.calendar.trading).0;
        let service = Self {
            deps,
            commands,
            published,
            revision: 0,
            day: moment.date,
            accounts: Vec::new(),
            key_store_problem: None,
            load_problem: None,
            login: None,
            app_try: None,
            last_login: None,
            next_check_at,
            next_reminder_at,
            alerts: AlertGate::default(),
            read_tasks: ReadTasks::default(),
        };
        (service, receiver)
    }

    pub async fn run(mut self) {
        let trace_id = Uuid::new_v4();
        self.load(trace_id).await;
        self.publish();
        self.start_up_checks(trace_id).await;
        self.start_app_login().await;
        self.publish();
        loop {
            let wake_at = self.next_wake();
            let clock = Arc::clone(&self.deps.clock);
            tokio::select! {
                command = self.commands.recv() => {
                    let Some(command) = command else { break };
                    if self.handle_command(command).await.is_break() {
                        break;
                    }
                }
                Some((of, result)) = self.read_tasks.next(), if !self.read_tasks.is_empty() => {
                    self.read_ended(of, result).await;
                }
                result = AppTry::ended(&mut self.app_try) => self.app_try_ended(result).await,
                () = clock.sleep_until(wake_at) => self.on_timer().await,
            }
            self.start_due_reads().await;
            self.start_app_login().await;
            self.publish();
        }
        tracing::info!(event = "client_account.service_stopped", "Client accounts stopped");
    }

    pub fn now(&self) -> Timestamp {
        self.deps.clock.now()
    }

    pub fn moment(&self) -> MarketMoment {
        self.deps.calendar.trading.moment(self.now())
    }

    pub fn index_of(&self, account_id: Uuid) -> Option<usize> {
        self.accounts.iter().position(|account| account.id() == account_id)
    }

    /// Reads the accounts, their keys and their saved sessions (rule B4). A session that no longer counts is removed;
    /// the others are checked with the broker in [`Service::start_up_checks`].
    async fn load(&mut self, trace_id: Uuid) {
        let rows = match records::load_accounts(&self.deps.pool).await {
            Ok(rows) => rows,
            Err(e) => {
                tracing::error!(event = "client_account.load_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the client accounts");
                self.load_problem = Some(crate::platform::db::describe(&e));
                return;
            }
        };
        let mut margins = records::load_margins(&self.deps.pool).await.unwrap_or_else(|e| {
            tracing::warn!(event = "broker.margins_unreadable", trace_id = %trace_id.simple(), error = %e, "Could not read the last margins; they show again after the next read");
            HashMap::new()
        });
        for (row, last_login_at) in rows {
            let mut account = Account::new(row, last_login_at);
            account.reads.last_margin = margins.remove(&account.id());
            self.accounts.push(account);
        }
        for index in 0..self.accounts.len() {
            if self.accounts[index].is_linked() {
                self.load_keys(index).await;
                self.read_back_session(index, trace_id).await;
            }
        }
        tracing::info!(
            event = "client_account.loaded",
            trace_id = %trace_id.simple(),
            accounts = self.accounts.len(),
            linked = self.accounts.iter().filter(|account| account.is_linked()).count(),
            "Client accounts read"
        );
    }

    /// Checks each restored session with the broker (rule B4), then sends the start-up reminders (rule B5) for the accounts
    /// whose login is yours (brief ALG-25 J9).
    async fn start_up_checks(&mut self, trace_id: Uuid) {
        self.note_no_sessions();
        for index in 0..self.accounts.len() {
            let Some(logged_in_at) = self.accounts[index].session.as_ref().map(|session| session.logged_in_at) else {
                continue;
            };
            if self.check_session(index, trace_id).await == super::session::CheckOutcome::Valid {
                let detail = format!("the session from {} restored after a restart", words_time(logged_in_at));
                self.log_account(index, "broker_session.restored", &detail, trace_id).await;
                tracing::info!(event = "broker_session.restored", trace_id = %trace_id.simple(), account_id = %self.accounts[index].id(), "A saved broker session was restored");
            }
        }
        self.note_app_opened();
        self.remind(trace_id).await;
    }

    async fn handle_command(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            // a login with the key and secret makes its calls after the answer (brief ALG-13 W4)
            Command::Add { request, trace_id, reply } => {
                self.drop_app_try();
                let result = self.add(request, trace_id).await.map(|begun| self.started(begun));
                self.answer(reply, result);
                self.log_in_with_keys().await;
            }
            Command::LogIn { account_id, trace_id, reply } => {
                self.drop_app_try();
                let result = self.log_in(account_id, trace_id).await.map(|begun| self.started(begun));
                self.answer(reply, result);
                self.log_in_with_keys().await;
            }
            Command::LinkAgain { request, trace_id, reply } => {
                self.drop_app_try();
                let result = self.link_again(request, trace_id).await.map(|begun| self.started(begun));
                self.answer(reply, result);
                self.log_in_with_keys().await;
            }
            Command::Edit { request, trace_id, reply } => {
                self.drop_app_try();
                let result = self.edit(request, trace_id).await.map(|begun| begun.map(|begun| self.started(begun)));
                self.answer(reply, result);
                self.log_in_with_keys().await;
            }
            Command::PageOpened { login_id } => self.page_opened(login_id).await,
            Command::Returned { login_id, returned, reply } => {
                let result = self.returned(login_id, returned).await;
                self.answer(reply, result);
            }
            Command::Cancel { login_id, reason, reply } => {
                self.cancel(login_id, reason).await;
                self.answer(reply, Ok(()));
            }
            Command::PickClient { login_id, client_code, reply } => {
                let result = self.pick_client(login_id, client_code).await;
                self.answer(reply, result);
            }
            Command::LogOut { account_id, trace_id, reply } => {
                self.drop_app_try();
                let result = self.log_out(account_id, trace_id).await;
                self.answer(reply, result);
            }
            Command::Unlink { account_id, trace_id, reply } => {
                self.drop_app_try();
                let result = self.unlink(account_id, trace_id).await;
                self.answer(reply, result);
            }
            Command::Watch { account_id } => self.watch(account_id),
            Command::ReadNow { account_id, kinds, trace_id, reply } => {
                match self.index_of(account_id) {
                    None => self.answer(reply, Err(super::session::not_found(trace_id))),
                    Some(index) if self.accounts[index].session.is_none() => {
                        let problem = not_logged_in(&self.accounts[index].row, trace_id);
                        self.answer(reply, Err(problem));
                    }
                    Some(index) => {
                        let ends = self.read_now(index, kinds).await;
                        // answered when the reads end (each has a time limit), without holding up the service
                        tokio::spawn(async move {
                            for end in ends {
                                let _ = end.await;
                            }
                            let _ = reply.send(Ok(()));
                        });
                    }
                }
            }
            Command::Stop { reply } => {
                self.shut_down().await;
                self.publish();
                let _ = reply.send(());
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    /// Publishes first, so the caller reads the state its command made.
    fn answer<T>(&mut self, reply: tokio::sync::oneshot::Sender<Result<T, Problem>>, result: Result<T, Problem>) {
        self.publish();
        let _ = reply.send(result);
    }

    /// A login that started, as its command answers it: published first, so the status in the answer has the login
    /// under way, even when a login with the key and secret ends before the screen reads the status again (brief
    /// ALG-13 W4).
    fn started(&mut self, begun: Begun) -> Started {
        self.publish();
        let status = self.published.borrow().status.clone();
        let window = match begun {
            Begun::Window(start) => Some(*start),
            Begun::KeyAndSecret => None,
        };
        Started { window, status }
    }

    /// The earliest moment something is due: a session check, a reminder, the login's time limit, the app's own login, a
    /// session reaching its 24 hours, or the next market day.
    fn next_wake(&self) -> Timestamp {
        let next_day = ist_timestamp(self.day.tomorrow().unwrap_or(self.day), jiff::civil::Time::midnight());
        let now = self.now();
        let session_ends = self
            .accounts
            .iter()
            .filter_map(|account| account.session.as_ref())
            .filter_map(|session| session.logged_in_at.checked_add(SESSION_LASTS).ok())
            .filter(|ends| *ends > now)
            .min();
        [
            Some(self.next_check_at),
            Some(self.next_reminder_at),
            self.login.as_ref().map(|login| login.deadline),
            self.next_app_login_at(),
            session_ends,
            self.next_read_at(),
            Some(next_day),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(next_day)
    }

    async fn on_timer(&mut self) {
        let now = self.now();
        self.roll_day(now);
        if let Some(login_id) = self.login.as_ref().filter(|login| login.deadline <= now).map(|login| login.login_id) {
            self.cancel(login_id, super::status::CancelReason::TimedOut).await;
        }
        if self.next_reminder_at <= now {
            self.next_reminder_at = next_reminder(now, &self.deps.calendar.trading).0;
            self.remind(Uuid::new_v4()).await;
        }
        if self.next_check_at <= now {
            self.next_check_at = next_session_check(now, &self.deps.calendar.trading);
            let trace_id = Uuid::new_v4();
            self.check_sessions(trace_id).await;
            if words::ist_date(self.next_check_at) != words::ist_date(now) {
                self.log_day_end_margins(trace_id).await;
            }
        }
    }

    /// A new market day (midnight IST): an ended session was yesterday's news; the day's login is due again (rule B5), and
    /// what stopped the app's own logins held until this day's 08:25 (brief ALG-25 J4, J6, J7).
    fn roll_day(&mut self, now: Timestamp) {
        let today = self.deps.calendar.trading.moment(now).date;
        if today == self.day {
            return;
        }
        self.day = today;
        for account in &mut self.accounts {
            account.ended = None;
            account.app_logins.start_again(AppReason::Morning);
        }
        tracing::info!(event = "client_account.new_day", day = %today, "A new market day for the client accounts");
    }

    /// Writes a line of the session log (rule C6) and sends it to the screens. A database problem is logged, not
    /// raised: the session log is a view, the app log keeps everything.
    pub async fn log(&self, account_id: Option<Uuid>, account_name: &str, event: &str, detail: &str, trace_id: Uuid) {
        let line = LogLine { account_id, account_name, at: self.now(), event, detail, trace_id };
        match records::append_log(&self.deps.pool, line).await {
            Ok(row) => self.deps.bus.publish(EngineEvent::AccountsLog { row }),
            Err(e) => {
                tracing::warn!(event = "client_account.log_failed", trace_id = %trace_id.simple(), error = %e, "Could not write the session log");
            }
        }
    }

    /// A session log line about a saved account.
    pub async fn log_account(&self, index: usize, event: &str, detail: &str, trace_id: Uuid) {
        let account = &self.accounts[index];
        self.log(Some(account.id()), account.name(), event, detail, trace_id).await;
    }

    /// An in-app alert (rule D2), once per account and reason in 10 minutes.
    pub fn alert_once(&mut self, account_id: Uuid, reason: &'static str, alert: (AlertLevel, String, String)) {
        let now = self.now();
        if !self.alerts.allow((account_id, reason), now) {
            return;
        }
        self.alert(alert);
    }

    /// An in-app alert every time: for what cannot repeat by itself, as the app stops there (brief ALG-25 J4, J6).
    pub fn alert(&self, (level, title, text): (AlertLevel, String, String)) {
        let at = self.now();
        self.deps.bus.publish(EngineEvent::Notice { level: level.as_str(), title, text, at, link: None });
    }

    pub fn publish(&mut self) {
        let mut status = self.status();
        // status() carries the published revision, so an unchanged status compares equal
        let changed = self.published.borrow().status != status;
        if changed {
            self.revision += 1;
            status.revision = self.revision;
        }
        let reads = self.accounts.iter().map(|account| (account.id(), snapshot(&account.reads))).collect();
        let sessions = self.broker_access();
        self.published.send_replace(Published { status: status.clone(), reads, sessions });
        if changed {
            self.deps.bus.publish(EngineEvent::Accounts { status: Box::new(status) });
        }
    }

    /// The sessions that count today, each with its account's Interactive client (brief ALG-8 C6).
    fn broker_access(&mut self) -> HashMap<Uuid, super::BrokerAccess> {
        let moment = self.moment();
        let mut sessions = HashMap::new();
        for index in 0..self.accounts.len() {
            let Some(session) = self.accounts[index].counting_session(&moment).cloned() else {
                continue;
            };
            // Without the system's certificates there is no client; the runs then wait for the login (rule A11).
            let Ok(client) = self.client_for(index) else {
                continue;
            };
            let account = &self.accounts[index];
            sessions.insert(
                account.id(),
                super::BrokerAccess {
                    account_name: account.name().to_owned(),
                    client,
                    api: session.api,
                    user_id: session.user_id,
                    logged_in_at: session.logged_in_at,
                    algo: account.row.algo.clone(),
                },
            );
        }
        sessions
    }

    pub fn status(&self) -> AccountsStatus {
        let moment = self.moment();
        let mut accounts: Vec<AccountView> = (0..self.accounts.len()).map(|index| self.view(index, &moment)).collect();
        // linked first; the sort is stable, so each group stays oldest first
        accounts.sort_by_key(|view| view.unlinked_at.is_some());
        let login = self.login.as_ref().map(Login::view);
        let light = words::light(&words::LightInput {
            accounts: &accounts,
            login: login.as_ref(),
            moment,
            load_problem: self.load_problem.as_deref(),
        });
        AccountsStatus {
            key_store: KeyStoreView { kind: self.deps.keys.kind(), problem: self.key_store_problem.clone() },
            accounts,
            login,
            last_login: self.last_login.clone(),
            next_trading_day: self.deps.calendar.trading.next_trading_day(moment.date),
            light,
            revision: self.revision,
        }
    }

    fn view(&self, index: usize, moment: &MarketMoment) -> AccountView {
        let account = &self.accounts[index];
        let counting = account.counting_session(moment);
        let state = if !account.is_linked() {
            AccountState::Unlinked
        } else if counting.is_some() {
            AccountState::LoggedIn
        } else if let Some(ended) = &account.ended {
            AccountState::Ended { at: ended.at, reason: ended.reason.clone() }
        } else if account.keys.is_none() {
            AccountState::KeysUnavailable {
                problem: account
                    .keys_problem
                    .clone()
                    .unwrap_or_else(|| "no key and secret in this computer’s key store".to_owned()),
            }
        } else if moment.is_trading_day {
            AccountState::LogInNeeded
        } else {
            AccountState::NoLoginNeeded { next_trading_day: self.deps.calendar.trading.next_trading_day(moment.date) }
        };
        let segments = counting.map(|session| session.segments.clone()).unwrap_or_default();
        let row = &account.row;
        AccountView {
            account_id: row.account_id,
            name: row.name.as_str().to_owned(),
            provider: row.provider,
            server: row.server.to_string(),
            api_version: row.api_version.as_ref().map(ToString::to_string),
            login_method: row.login_method,
            log_in_by_itself: row.log_in_by_itself,
            return_url: row.return_url.to_string(),
            client_code: row.client_code.clone(),
            key_kind: row.key_kind,
            state,
            logged_in_at: counting.map(|session| session.logged_in_at),
            logged_in_by_app: counting.is_some_and(|session| session.by_app),
            app_login: self.app_login_view(index),
            last_login_day: account.last_login_at.map(words::ist_date),
            segments: segments.iter().map(|segment| words::segment_name(segment)).collect(),
            cannot_trade: words::cannot_trade(&segments),
            check_failed: counting.and(account.check_failed.clone()),
            algo: row.algo.clone(),
            created_at: row.created_at,
            unlinked_at: row.unlinked_at,
        }
    }

    /// Stops the service (standard 9.8): a waiting login is dropped (a session opened for a dealer key's choice is
    /// logged out); saved sessions stay at the broker and in the key store (rule B4).
    async fn shut_down(&mut self) {
        self.app_try = None;
        if let Some(login) = self.login.take() {
            let trace_id = login.trace_id;
            if let Some(api) = login.opened_session() {
                self.log_out_quietly(&login.client, &api, trace_id).await;
            }
            let (account_id, name) = (login.saved_account_id(), login.draft.name.as_str().to_owned());
            self.log(account_id, &name, "broker_login.cancelled", "the app stopped", trace_id).await;
        }
    }
}

/// "08:50:14 IST".
fn words_time(at: Timestamp) -> String {
    format!("{} IST", crate::market_data::words::ist_time(at))
}

/// An account's reads as the screens get them.
fn snapshot(reads: &Reads) -> ReadsSnapshot {
    ReadsSnapshot {
        margin: reads.margin.clone(),
        last_margin: reads.last_margin.clone(),
        orders: reads.orders.clone(),
        positions: reads.positions.clone(),
        last_check: reads.last_check.clone(),
        failures: reads.failures().into_iter().map(|(kind, failure)| (kind, failure.clone())).collect(),
        running: reads.running(),
    }
}

/// What the account's login needs, in its own way (brief ALG-13 W1).
fn not_logged_in(row: &AccountRow, trace_id: Uuid) -> Problem {
    let how = match row.login_method {
        LoginMethod::KeyAndSecret => "it uses the saved key and secret",
        LoginMethod::BrokerPage => "the login needs your password and TOTP",
    };
    Problem::new(
        409,
        "accounts.not_logged_in",
        format!("{} is not logged in. Log in first: {how}.", row.name),
        trace_id,
    )
}

impl Service {
    /// Rule B6: a linked account without a session has nothing to check; the screen says when that was last seen. An
    /// ended session keeps its "the broker refused the session" until the next login or market day.
    pub fn note_no_sessions(&mut self) {
        let now = self.now();
        for account in &mut self.accounts {
            if account.is_linked() && account.session.is_none() && account.ended.is_none() {
                account.reads.last_check = Some(LastCheck { at: now, result: CheckResult::NoSession });
            }
        }
    }

    /// At the day's last session check (16:00 IST): each logged-in account's margin goes to the session log, so the
    /// day's last value can be found later (rule C6).
    async fn log_day_end_margins(&mut self, trace_id: Uuid) {
        let today = self.day;
        for index in 0..self.accounts.len() {
            let account = &self.accounts[index];
            let Some(margin) = account.reads.margin.as_ref().filter(|margin| words::ist_date(margin.at) == today)
            else {
                continue;
            };
            if account.session.is_none() {
                continue;
            }
            let detail = words::day_end_margin(margin.value.net_margin_available);
            self.log_account(index, "broker_session.margin_read", &detail, trace_id).await;
        }
    }
}
