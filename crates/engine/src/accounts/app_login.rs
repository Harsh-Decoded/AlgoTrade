//! The broker logins the app makes by itself (brief ALG-25 rules J1-J11; decision 0051): on trading days from 08:25 to
//! 15:45 IST, an account that logs in with its key and secret, with its switch "Log in by itself" on, is logged in when
//! it has no session for today: in the morning, when the app opens, and again when the broker ends the session. When a
//! try is due is a rule of `domain::accounts` ([`AppLogin`]). The two calls run beside the service, so no screen waits
//! for them; what follows them is the same as for a login you make (`login`).

use jiff::Timestamp;
use tokio::task::JoinSet;
use uuid::Uuid;

use domain::accounts::{AppLogin, Reminder, app_login_from};
use domain::market_data::{MORNING_LOGIN, next_morning_login};
use domain::market_time::{MarketMoment, TradingCalendar, ist_timestamp};

use super::login::{Again, By, Draft, Failure, LOGIN_TIME_LIMIT, Login, LoginCalls, Opened, Stage, login_calls};
use super::records::LoginMethod;
use super::service::{Account, Service};
use super::status::{AppLoginState, AppLoginView, AppReason, Purpose, Refusal};
use super::words;

/// Where the app's own logins to one account stand.
#[derive(Debug, Default)]
pub(super) struct AppLogins {
    /// When the next one is due (J2, J4-J7).
    rule: AppLogin,
    /// Why the next one is made (J10).
    reason: AppReason,
    /// Why the last try failed, for a reason that may pass (J5); `None` before the first try.
    failed: Option<String>,
    /// Why the app makes none before the next 08:25 (J4, J6, J7).
    stopped: Option<Stopped>,
    /// The broker ended the session then, and its alert waits for the end of the first try (J9).
    alert_owed: Option<Timestamp>,
    /// The failure last written to the session log, so a long outage writes one line, not one every 30 s.
    logged_failure: Option<String>,
}

/// What stopped the app's own logins to an account.
#[derive(Debug, Clone)]
enum Stopped {
    /// J6.
    Refused { at: Timestamp, refusal: Refusal },
    /// J4: the third ending in 10 minutes.
    SessionEndings { at: Timestamp },
    /// J7: you logged out.
    LoggedOut { at: Timestamp },
}

impl AppLogins {
    /// Forgets the failures, the endings and what stopped the logins: after a login of yours, at the start of a market
    /// day, and when the account's way to log in changes.
    pub fn start_again(&mut self, reason: AppReason) {
        *self = Self { reason, ..Self::default() };
    }

    /// J4 and J6: no try before the next 08:25; J7: none before the next trading day's.
    fn stop(&mut self, why: Stopped, now: Timestamp, calendar: &TradingCalendar) {
        self.start_again(AppReason::Morning);
        match why {
            Stopped::LoggedOut { .. } => self.rule.logged_out(now, calendar),
            Stopped::Refused { .. } | Stopped::SessionEndings { .. } => self.rule.stop(now, calendar),
        }
        self.stopped = Some(why);
    }
}

/// The app's try under way, one at a time (J8). Dropping it stops its calls.
#[derive(Debug)]
pub(super) struct AppTry {
    /// The login as it goes on once the calls end.
    login: Login,
    calls: JoinSet<Result<Opened, Failure>>,
}

impl AppTry {
    /// The end of the try under way; waits for ever when there is none. Dropping the wait loses nothing.
    pub async fn ended(app_try: &mut Option<AppTry>) -> Result<Opened, Failure> {
        let Some(app_try) = app_try else { return std::future::pending().await };
        match app_try.calls.join_next().await {
            Some(Ok(result)) => result,
            _ => Err(Failure::no_result()),
        }
    }
}

impl Account {
    /// J1 and J11: linked, "Log in with: Key and secret", "Log in by itself" on, and the key and secret are there.
    pub fn logs_in_by_itself(&self) -> bool {
        self.is_linked()
            && self.row.login_method == LoginMethod::KeyAndSecret
            && self.row.log_in_by_itself
            && self.keys.is_some()
    }
}

impl Service {
    /// When the app's next login to the account is due, at the earliest now; `None` when its logins are yours, or it has
    /// a session that counts.
    fn app_login_due(&self, index: usize, moment: &MarketMoment) -> Option<Timestamp> {
        let account = &self.accounts[index];
        let wanted = account.logs_in_by_itself() && account.counting_session(moment).is_none();
        wanted.then(|| account.app_logins.rule.due_at(moment.at, &self.deps.calendar.trading))
    }

    /// When the service must wake for the app's own logins: the earliest one due, unless a login is under way (its end
    /// wakes the service), and 08:25, when the screens' next login moves to the next trading day.
    pub fn next_app_login_at(&self) -> Option<Timestamp> {
        if !self.accounts.iter().any(Account::logs_in_by_itself) {
            return None;
        }
        let moment = self.moment();
        let morning = next_morning_login(moment.at, &self.deps.calendar.trading);
        if self.login.is_some() || self.app_try.is_some() {
            return Some(morning);
        }
        (0..self.accounts.len()).filter_map(|index| self.app_login_due(index, &moment)).chain([morning]).min()
    }

    /// J2 and J8: starts the login that is due, one account after another: the one that has waited longest goes first, so
    /// a broker that does not answer holds up no other account. It waits while a login of yours is under way.
    pub async fn start_app_login(&mut self) {
        if self.login.is_some() || self.app_try.is_some() {
            return;
        }
        let moment = self.moment();
        let is_due = |index: &usize| self.app_login_due(*index, &moment).is_some_and(|due| due <= moment.at);
        let waits_since = |index: &usize| self.accounts[*index].app_logins.rule.not_before();
        let Some(index) = (0..self.accounts.len()).filter(is_due).min_by_key(waits_since) else { return };
        let Some(keys) = self.accounts[index].keys.clone() else { return };
        let (login_id, trace_id) = (Uuid::new_v4(), Uuid::new_v4());
        // yesterday's session, left until now when the app was open overnight
        self.expire(index, trace_id).await;
        let account = &mut self.accounts[index];
        // it held until this 08:25
        account.app_logins.stopped = None;
        // one "Login started" line for a login and its repeats
        let (reason, is_new) = (account.app_logins.reason, account.app_logins.logged_failure.is_none());
        let draft = Draft::of(&account.row);
        if is_new {
            let started = words::login_started(draft.name.as_str(), draft.login_method, None);
            let detail = format!("{started}; {}", words::by_app(&self.deps.product, reason));
            self.log_account(index, "broker_login.started", &detail, trace_id).await;
        }
        tracing::info!(event = "broker_login.started", trace_id = %trace_id.simple(), login_id = %login_id, account_id = %draft.account_id, purpose = Purpose::LogIn.as_str(), login_method = draft.login_method.as_str(), server = %draft.server.describe(), by_app = reason.as_str(), "The app starts a broker login");
        let client = match self.login_client(&draft) {
            Ok(client) => client,
            Err(failure) => return self.app_login_failed(index, failure, trace_id).await,
        };
        let mut calls = JoinSet::new();
        calls.spawn(login_calls(LoginCalls {
            client: client.clone(),
            keys: keys.clone(),
            api_version: draft.api_version.clone(),
            access_token: None,
        }));
        let login = Login {
            login_id,
            trace_id,
            purpose: Purpose::LogIn,
            by: By::App(reason),
            draft,
            keys,
            new_keys: false,
            client,
            page_host: None,
            started_at: moment.at,
            deadline: moment.at.checked_add(LOGIN_TIME_LIMIT).unwrap_or(moment.at),
            stage: Stage::Finishing,
            page_opened: false,
        };
        self.app_try = Some(AppTry { login, calls });
    }

    /// The calls of the app's try ended: the rest goes as for a login you make.
    pub async fn app_try_ended(&mut self, result: Result<Opened, Failure>) {
        let Some(app_try) = self.app_try.take() else { return };
        self.login = Some(app_try.login);
        self.calls_ended(result).await;
    }

    /// J8: what you do with an account comes before the app's try, which is dropped. If a login is still due afterwards,
    /// the app starts a new one.
    pub fn drop_app_try(&mut self) {
        if let Some(app_try) = self.app_try.take() {
            let login = &app_try.login;
            tracing::info!(event = "broker_login.dropped", trace_id = %login.trace_id.simple(), account_id = %login.draft.account_id, "The app dropped its own login: you did something with a client account");
        }
    }

    /// A login to the account worked. The app's first one after the broker ended the session gives the one alert (J9).
    pub fn login_worked(&mut self, index: usize, by: By, at: Timestamp) {
        let account = &mut self.accounts[index];
        if by == By::You {
            account.app_logins.start_again(AppReason::Morning);
            return;
        }
        let logins = std::mem::take(&mut account.app_logins);
        // the endings still count (J4)
        account.app_logins.rule = logins.rule;
        account.app_logins.rule.worked();
        if let Some(ended_at) = logins.alert_owed {
            let alert = words::back_in_alert(account.name(), ended_at, at, &self.deps.product);
            let account_id = account.id();
            self.alert_once(account_id, "session_ended", alert);
        }
    }

    /// The app's own login failed. Refused (J6): no try before the next 08:25, and one alert. For a reason that may
    /// pass (J5): the next try after a growing wait; the first failure gives the alert that is owed (J9).
    pub async fn app_login_failed(&mut self, index: usize, failure: Failure, trace_id: Uuid) {
        let moment = self.moment();
        let now = moment.at;
        let calendar = &self.deps.calendar.trading;
        let account = &mut self.accounts[index];
        let (account_id, name) = (account.id(), account.name().to_owned());
        let logins = &mut account.app_logins;
        tracing::warn!(event = "broker_login.failed", trace_id = %trace_id.simple(), account_id = %account_id, code = failure.code, reason = %failure.log, by_app = logins.reason.as_str(), "The app's own broker login failed");
        let cause = match failure.again {
            Again::MayPass(cause) => cause,
            Again::Refused(refusal) => {
                logins.stop(Stopped::Refused { at: now, refusal: refusal.clone() }, now, calendar);
                let next_at = next_morning_login(now, calendar);
                self.log_account(index, "broker_login.failed", &failure.log, trace_id).await;
                self.alert(words::login_refused_alert(&name, &refusal, next_at, &self.deps.product));
                return;
            }
        };
        logins.rule.failed(now);
        let is_first = logins.failed.replace(cause.clone()).is_none();
        let ended_at = logins.alert_owed.take();
        if logins.logged_failure.as_ref() != Some(&failure.log) {
            logins.logged_failure = Some(failure.log.clone());
            let detail = format!("{}; {} keeps trying", failure.log, self.deps.product);
            self.log_account(index, "broker_login.failed", &detail, trace_id).await;
        }
        if let Some(ended_at) = ended_at {
            let alert = words::not_back_alert(&name, ended_at, &cause, moment.is_market_open(), &self.deps.product);
            self.alert_once(account_id, "session_ended_not_back", alert);
        } else if is_first && moment.is_market_open() {
            self.send_reminder(index, Reminder::MarketOpen, trace_id).await;
        }
    }

    /// Your own Log in failed (its dialog says why). It ended whatever had stopped the app's logins; refused, the app
    /// does not send the same login again (J6); for a reason that may pass, it goes on trying (J5).
    pub fn your_login_failed(&mut self, index: usize, again: Again) {
        let moment = self.moment();
        let now = moment.at;
        let account = &mut self.accounts[index];
        let wanted = account.logs_in_by_itself() && account.counting_session(&moment).is_none();
        if !wanted {
            return;
        }
        match again {
            Again::Refused(refusal) => {
                account.app_logins.stop(Stopped::Refused { at: now, refusal }, now, &self.deps.calendar.trading);
            }
            Again::MayPass(cause) if app_login_from(now, &self.deps.calendar.trading) == now => {
                account.app_logins.start_again(AppReason::AfterYours);
                account.app_logins.rule.failed(now);
                account.app_logins.failed = Some(cause);
            }
            Again::MayPass(_) => account.app_logins.start_again(AppReason::Morning),
        }
    }

    /// J3 and J4: the broker ended the account's session at `at`. True when the next login is the app's: it comes at
    /// once and gives the alert, or the app stops here, after the third ending in 10 minutes, with its own alert. False
    /// when the next login is yours.
    pub async fn ended_for_app(&mut self, index: usize, at: Timestamp, trace_id: Uuid) -> bool {
        let calendar = &self.deps.calendar.trading;
        let account = &mut self.accounts[index];
        if !account.logs_in_by_itself() || app_login_from(at, calendar) != at {
            return false;
        }
        let logins = &mut account.app_logins;
        if !logins.rule.session_ended(at) {
            logins.reason = AppReason::SessionEnded;
            logins.alert_owed = Some(at);
            return true;
        }
        logins.stop(Stopped::SessionEndings { at }, at, calendar);
        let alert = words::login_stopped_alert(account.name(), &self.deps.product);
        let account_id = account.id();
        self.log_account(index, "broker_login.stopped", "the 3rd ended session in 10 minutes", trace_id).await;
        tracing::error!(event = "broker_login.stopped", trace_id = %trace_id.simple(), account_id = %account_id, "The broker ended the session 3 times in 10 minutes; the app stops logging in");
        self.alert(alert);
        true
    }

    /// J7: whether the app is trying to log the account in, so Log out has something to stop.
    pub fn is_app_logging_in(&self, index: usize) -> bool {
        self.app_login_view(index).is_some_and(|view| matches!(view.state, AppLoginState::Trying { .. }))
    }

    /// J7: you logged out.
    pub fn stop_app_logins(&mut self, index: usize) {
        let now = self.now();
        let account = &mut self.accounts[index];
        if account.logs_in_by_itself() {
            account.app_logins.stop(Stopped::LoggedOut { at: now }, now, &self.deps.calendar.trading);
        }
    }

    /// J10: the app opened within the hours of J2, which is why it now logs in the accounts without a session.
    pub fn note_app_opened(&mut self) {
        let now = self.now();
        if app_login_from(now, &self.deps.calendar.trading) != now {
            return;
        }
        for account in self.accounts.iter_mut().filter(|account| account.session.is_none() && account.ended.is_none()) {
            account.app_logins.reason = AppReason::AppOpened;
        }
    }

    /// J9: no reminder while the app's first try is still to come or under way: its end says more.
    pub fn is_first_app_try_ahead(&self, index: usize) -> bool {
        let account = &self.accounts[index];
        let logins = &account.app_logins;
        self.login.is_none() && account.logs_in_by_itself() && logins.failed.is_none() && logins.stopped.is_none()
    }

    /// Why the app's tries fail so far, while it keeps trying (J9).
    pub fn app_try_failure(&self, index: usize) -> Option<&str> {
        let account = &self.accounts[index];
        account.app_logins.failed.as_deref().filter(|_| account.logs_in_by_itself())
    }

    /// What the screens show of the app's own logins to the account; `None` when every login is yours (J1).
    pub fn app_login_view(&self, index: usize) -> Option<AppLoginView> {
        let account = &self.accounts[index];
        if !account.logs_in_by_itself() {
            return None;
        }
        let moment = self.moment();
        let calendar = &self.deps.calendar.trading;
        let logins = &account.app_logins;
        // a session made before 08:25 counts for today, so today's 08:25 makes none; nor does it after your log out
        let next_at = if account.counting_session(&moment).is_some() {
            ist_timestamp(calendar.next_trading_day(moment.date), MORNING_LOGIN)
        } else if logins.stopped.is_some() {
            logins.rule.due_at(moment.at, calendar)
        } else {
            next_morning_login(moment.at, calendar)
        };
        let cause = logins.failed.clone();
        let under_way = self.app_try.as_ref().is_some_and(|app_try| app_try.login.draft.account_id == account.id());
        let state = match (&logins.stopped, self.app_login_due(index, &moment)) {
            _ if under_way => AppLoginState::Trying { under_way, cause, next_try_at: None },
            (Some(Stopped::Refused { at, refusal }), _) => AppLoginState::Refused { at: *at, refusal: refusal.clone() },
            (Some(Stopped::SessionEndings { at }), _) => AppLoginState::Stopped { at: *at },
            (Some(Stopped::LoggedOut { at }), _) => AppLoginState::LoggedOut { at: *at },
            (None, Some(due)) if due < next_at => {
                AppLoginState::Trying { under_way, cause, next_try_at: (due > moment.at).then_some(due) }
            }
            _ => AppLoginState::Scheduled,
        };
        Some(AppLoginView { next_at, state })
    }
}
