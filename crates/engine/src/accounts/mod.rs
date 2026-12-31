//! Client accounts and the daily broker login (brief ALG-6, rules A1-A9, B1-B8, C1-C7, D1-D3 and E1-E3; decision
//! 0028): the accounts the app trades for, each with its own Interactive API key and its own broker session, the daily
//! login, the session checks, reminders and alerts, the Broker light (part 6a), and each account's margin, order book
//! and positions at the broker, read-only (part 6b). Each account logs in its own way (brief ALG-13, decision 0042):
//! with the key and secret alone, or on the broker's own page in the app's login window. With the key and secret, the
//! app logs the account in by itself on trading days (brief ALG-25, decision 0051; `app_login`).
//!
//! One service task owns the accounts and their sessions, so every change happens in one place and in order
//! (standard 5.24). The desktop shell opens the login window for a [`LoginStart`] and tells the service where the
//! broker sent it ([`Accounts::login_returned`]) or that it was closed. No order call exists here (rule E1).

mod app_login;
mod login;
mod reads;
pub mod records;
mod service;
mod session;
pub mod status;
pub mod view;
pub(crate) mod words;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use rustls::ClientConfig;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use url::Url;
use uuid::Uuid;

pub use reads::{CheckResult, LastCheck, ReadKind};
pub use records::{AlgoChoice, HistoryRow, LoginMethod, SessionLogRow};
pub use status::{
    AccountState, AccountView, AccountsStatus, AppLoginState, AppLoginView, CancelReason, CheckFailed, LoginOutcome,
    LoginResult, LoginStage, LoginView, Purpose, Refusal,
};

use crate::brokers::xts::interactive::{ApiSession, InteractiveClient};
use crate::clock::Clock;
use crate::events::EventBus;
use crate::instruments::calendar::Calendar;
use crate::platform::config::{Secret, TradingMode};
use crate::platform::db;
use crate::platform::keystore::KeyStore;
use crate::problem::Problem;

/// How long a command may wait for the service: a login's calls can take up to a minute together.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(90);
/// How long shutdown waits for the service.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// The most history lines the screen gets.
const HISTORY_ROWS: i64 = 200;
/// The most session log lines the Interactive API screen gets for one account.
const ACCOUNT_LOG_ROWS: i64 = 200;

/// What the service needs.
#[derive(Debug, Clone)]
pub struct AccountsDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub calendar: Arc<Calendar>,
    /// The client accounts' key store (rules A4 and B4).
    pub keys: KeyStore,
    /// The TLS settings for every broker connection; why there are none, if the system's certificates could not be
    /// loaded.
    pub tls: Result<Arc<ClientConfig>, String>,
    pub bus: EventBus,
    pub mode: TradingMode,
    /// The app's name, for what the alerts and logs say about the logins it makes (decision 0022).
    pub product: String,
}

/// "Add account" (rules A3, A6 and B2): the account is kept only if its first login works.
#[derive(Debug, Clone)]
pub struct AddAccount {
    pub provider: String,
    pub name: String,
    pub server: String,
    /// The API version the login sends, as typed; empty sends none (brief ALG-12 V1-V5).
    pub api_version: String,
    /// "Log in with": `key_and_secret` or `broker_page` (brief ALG-13 W1, W2).
    pub login_method: String,
    /// The switch "Log in by itself" (brief ALG-25 J11); counts only with the key and secret.
    pub log_in_by_itself: bool,
    pub key: Secret,
    pub secret: Secret,
    /// Read only for the broker's page (W5).
    pub return_url: String,
}

/// "Save" in the Edit dialog (rule A8). A new name, return URL, API version (brief ALG-12 V6), way to log in (brief
/// ALG-13 W7), "Log in by itself" (brief ALG-25 J11) or algo ID (brief ALG-9 D1) is saved straight away; a new server, key or secret starts a login, and the
/// account keeps its old keys and session until that login works. An empty key or secret keeps the saved one.
#[derive(Debug, Clone)]
pub struct EditAccount {
    pub account_id: Uuid,
    pub name: String,
    pub server: String,
    /// The API version as typed, empty for none (ALG-12 V6); `None` keeps what is saved.
    pub api_version: Option<String>,
    /// "Log in with" (ALG-13 W7); `None` keeps what is saved.
    pub login_method: Option<String>,
    /// The switch "Log in by itself" (ALG-25 J11); `None` keeps what is saved.
    pub log_in_by_itself: Option<bool>,
    pub key: Option<Secret>,
    pub secret: Option<Secret>,
    /// Read only for the broker's page (ALG-13 W5).
    pub return_url: String,
    /// The Live trading section's algo ID, category and "not needed" (D1); `None` keeps what is saved.
    pub algo: Option<AlgoInput>,
}

/// The Edit dialog's Live trading section as typed (brief ALG-9 D1).
#[derive(Debug, Clone, Default)]
pub struct AlgoInput {
    pub id: String,
    pub category: String,
    pub not_needed: bool,
}

/// "Link again" for an unlinked account (rule A9): the keys typed again and a new login.
#[derive(Debug, Clone)]
pub struct LinkAgain {
    pub account_id: Uuid,
    pub server: String,
    /// The API version the login sends, as typed; empty sends none (brief ALG-12 V6).
    pub api_version: String,
    /// "Log in with", kept once the login works (brief ALG-13 W7).
    pub login_method: String,
    /// The switch "Log in by itself", kept once the login works (brief ALG-25 J11).
    pub log_in_by_itself: bool,
    pub key: Secret,
    pub secret: Secret,
    /// Read only for the broker's page (ALG-13 W5).
    pub return_url: String,
}

/// A login that started (rules B2 and B7; brief ALG-13 W4 and W5).
#[derive(Debug, Clone)]
pub struct Started {
    /// The broker's page for the login window; `None` for a login with the key and secret, which opens no window.
    pub window: Option<LoginStart>,
    /// The status as the service answered, with this login under way in it: a login with the key and secret goes on at
    /// once and can end before the screen reads the status again.
    pub status: AccountsStatus,
}

/// A login that waits for the broker's page: what the desktop shell needs to open the login window (rules B2 and B7).
#[derive(Clone)]
pub struct LoginStart {
    pub login_id: Uuid,
    pub account_name: String,
    /// The broker's login page. It carries the API key, so it is opened but never logged or shown whole.
    page: Url,
    return_url: Url,
    /// Plain http is opened only for the pretend XTS on this computer: its scheme, host and port.
    plain_origin: Option<url::Origin>,
    pub deadline: Timestamp,
}

impl std::fmt::Debug for LoginStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginStart")
            .field("login_id", &self.login_id)
            .field("account_name", &self.account_name)
            .field("page", &address_without_query(&self.page))
            .finish_non_exhaustive()
    }
}

impl LoginStart {
    /// The page to open.
    pub fn page(&self) -> &Url {
        &self.page
    }

    /// Rule B2: whether the window is being sent to the return URL: same scheme, server and path, whatever the query
    /// or fragment (where the token is). Such an address is never loaded.
    pub fn is_return_address(&self, url: &Url) -> bool {
        let path = |url: &Url| url.path().trim_end_matches('/').to_owned();
        url.scheme() == self.return_url.scheme()
            && url.host_str() == self.return_url.host_str()
            && url.port_or_known_default() == self.return_url.port_or_known_default()
            && path(url) == path(&self.return_url)
    }

    /// Rule B7: whether the login window may open `url`: https pages (and pages they draw in frames: about:blank,
    /// about:srcdoc, blob: of an https page), and plain http only on the login page's own server when that page is
    /// itself plain http (brief ALG-11 rule H3: an http:// server). Everything else (http elsewhere, file:, data:, the
    /// app's own pages) is refused.
    pub fn may_open(&self, url: &Url) -> bool {
        match url.scheme() {
            "https" => true,
            "about" => matches!(url.path(), "blank" | "srcdoc"),
            "blob" => Url::parse(url.path()).is_ok_and(|inner| self.may_open(&inner) && inner.scheme() != "blob"),
            "http" => self.plain_origin.as_ref().is_some_and(|origin| url.origin() == *origin),
            _ => false,
        }
    }
}

/// `https://host/path` without the query or fragment: the login window's title (rule B7) and what logs may say.
pub fn address_without_query(url: &Url) -> String {
    let mut shown = url.clone();
    shown.set_query(None);
    shown.set_fragment(None);
    let _ = shown.set_username("");
    let _ = shown.set_password(None);
    shown.as_str().trim_end_matches('/').to_owned()
}

/// What the service publishes after every change.
#[derive(Debug, Clone)]
pub struct Published {
    pub status: AccountsStatus,
    /// Each account's reads at the broker (rules C2 and C3), by account id.
    pub reads: HashMap<Uuid, view::ReadsSnapshot>,
    /// The accounts logged in today, with what the broker's margin calculator needs (brief ALG-8 C6), by account id.
    pub sessions: HashMap<Uuid, BrokerAccess>,
}

/// An account's session today, for the strategy runs: paper runs ask the broker's margin calculator on it (brief ALG-8
/// C6, PICK 11) and nothing else; live runs also read its balance and books and send their orders on it (brief ALG-9
/// C2, C3, C5).
#[derive(Debug, Clone)]
pub struct BrokerAccess {
    pub account_name: String,
    pub client: InteractiveClient,
    pub api: ApiSession,
    pub user_id: String,
    pub logged_in_at: Timestamp,
    /// What its live orders carry for the broker's algo ID (D1).
    pub algo: AlgoChoice,
}

/// The handle the engine keeps. Cheap to clone; every clone talks to the same service.
#[derive(Debug, Clone)]
pub struct Accounts {
    commands: mpsc::Sender<Command>,
    published: watch::Receiver<Published>,
    pool: PgPool,
    /// The app's name, for the history's words.
    product: Arc<str>,
}

/// What the screens and the login window ask the service to do.
#[derive(Debug)]
pub(crate) enum Command {
    Add {
        request: AddAccount,
        trace_id: Uuid,
        reply: oneshot::Sender<Result<Started, Problem>>,
    },
    LogIn {
        account_id: Uuid,
        trace_id: Uuid,
        reply: oneshot::Sender<Result<Started, Problem>>,
    },
    LinkAgain {
        request: LinkAgain,
        trace_id: Uuid,
        reply: oneshot::Sender<Result<Started, Problem>>,
    },
    Edit {
        request: EditAccount,
        trace_id: Uuid,
        reply: oneshot::Sender<Result<Option<Started>, Problem>>,
    },
    PageOpened {
        login_id: Uuid,
    },
    Returned {
        login_id: Uuid,
        returned: Url,
        reply: Reply,
    },
    Cancel {
        login_id: Uuid,
        reason: CancelReason,
        reply: Reply,
    },
    PickClient {
        login_id: Uuid,
        client_code: String,
        reply: Reply,
    },
    LogOut {
        account_id: Uuid,
        trace_id: Uuid,
        reply: Reply,
    },
    Unlink {
        account_id: Uuid,
        trace_id: Uuid,
        reply: Reply,
    },
    /// The Interactive API screen shows the account (rules C2 and C3).
    Watch {
        account_id: Uuid,
    },
    /// "Check margin" or "Try now": answered when the reads end.
    ReadNow {
        account_id: Uuid,
        kinds: &'static [ReadKind],
        trace_id: Uuid,
        reply: Reply,
    },
    Stop {
        reply: oneshot::Sender<()>,
    },
}

pub(crate) type Reply = oneshot::Sender<Result<(), Problem>>;

impl Accounts {
    /// Starts the service. It reads the accounts, their keys and saved sessions, checks each session with the broker
    /// (rule B4), sends the start-up reminders (rule B5) and makes the logins that are the app's (brief ALG-25 J2).
    pub fn start(deps: AccountsDeps) -> (Self, JoinHandle<()>) {
        let (commands, receiver) = mpsc::channel(32);
        let pool = deps.pool.clone();
        let product = Arc::from(deps.product.as_str());
        let (service, published) = service::Service::new(deps, receiver);
        let task = tokio::spawn(service.run());
        (Self { commands, published, pool, product }, task)
    }

    pub fn status(&self) -> AccountsStatus {
        self.published.borrow().status.clone()
    }

    /// Changes of the published state, for the login window: it closes when its login ends.
    pub fn watch(&self) -> watch::Receiver<Published> {
        self.published.clone()
    }

    /// "Add account": checks the details and starts the login. For the broker's page, the login window then opens
    /// [`LoginStart::page`]; a login with the key and secret goes on by itself (brief ALG-13 W4).
    pub async fn add(&self, request: AddAccount) -> Result<Started, Problem> {
        self.ask_start(|trace_id, reply| Command::Add { request, trace_id, reply }).await
    }

    /// "Log in" or "Log in again" with the saved keys (rule B5), in the account's way.
    pub async fn log_in(&self, account_id: Uuid) -> Result<Started, Problem> {
        self.ask_start(|trace_id, reply| Command::LogIn { account_id, trace_id, reply }).await
    }

    /// "Link again" (rule A9).
    pub async fn link_again(&self, request: LinkAgain) -> Result<Started, Problem> {
        self.ask_start(|trace_id, reply| Command::LinkAgain { request, trace_id, reply }).await
    }

    /// "Save" in the Edit dialog (rule A8): a login when the server, key or secret changed.
    pub async fn edit(&self, request: EditAccount) -> Result<Option<Started>, Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(Command::Edit { request, trace_id, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// The login window has shown the broker's page (logged once per login).
    pub fn login_page_opened(&self, login_id: Uuid) {
        // a full queue means the service is busy; the line is only for the log
        let _ = self.commands.try_send(Command::PageOpened { login_id });
    }

    /// The broker sent the login window to the return URL (rule B2): the service reads the access token from
    /// `returned` and finishes the login. `returned` carries the token: it is never logged or shown.
    pub async fn login_returned(&self, login_id: Uuid, returned: Url) -> Result<AccountsStatus, Problem> {
        self.ask(|_, reply| Command::Returned { login_id, returned, reply }).await
    }

    /// The login window was closed, "Cancel login" was pressed, or the window could not open.
    pub async fn cancel_login(&self, login_id: Uuid, reason: CancelReason) -> Result<AccountsStatus, Problem> {
        self.ask(|_, reply| Command::Cancel { login_id, reason, reply }).await
    }

    /// A dealer key's client for the account (rule A6).
    pub async fn pick_client(&self, login_id: Uuid, client_code: String) -> Result<AccountsStatus, Problem> {
        self.ask(|_, reply| Command::PickClient { login_id, client_code, reply }).await
    }

    /// "Log out": ends the API session at the broker and removes it from the key store (rule B4); while the app is trying
    /// to log the account in, it stops the tries (brief ALG-25 J7).
    pub async fn log_out(&self, account_id: Uuid) -> Result<AccountsStatus, Problem> {
        self.ask(|trace_id, reply| Command::LogOut { account_id, trace_id, reply }).await
    }

    /// "Unlink" (rule A9): logs out, removes key, secret and session; the account stays, unlinked.
    pub async fn unlink(&self, account_id: Uuid) -> Result<AccountsStatus, Problem> {
        self.ask(|trace_id, reply| Command::Unlink { account_id, trace_id, reply }).await
    }

    /// The Interactive API screen shows the account: its margin is read every 15 s and its order book and positions
    /// every 10 s for the next 15 s (rules C2 and C3, PICK 9 and 10). The screen asks again while it stays open.
    pub fn keep_reading(&self, account_id: Uuid) {
        // a full queue means the service is busy; the screen asks again in a few seconds
        let _ = self.commands.try_send(Command::Watch { account_id });
    }

    /// The account's reads at the broker, as last published.
    pub fn reads(&self, account_id: Uuid) -> Option<view::ReadsSnapshot> {
        self.published.borrow().reads.get(&account_id).cloned()
    }

    /// "Check margin" (rule C2): reads the margin now and answers when the read ends; the screen shows the result.
    pub async fn check_margin(&self, account_id: Uuid) -> Result<(), Problem> {
        self.read_now(account_id, &[ReadKind::Margin]).await
    }

    /// "Try now" after a failed read (rules C2 and C3): reads the margin, order book and positions now.
    pub async fn refresh_now(&self, account_id: Uuid) -> Result<(), Problem> {
        self.read_now(account_id, &ReadKind::ALL).await
    }

    async fn read_now(&self, account_id: Uuid, kinds: &'static [ReadKind]) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(Command::ReadNow { account_id, kinds, trace_id, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// One account's session log, any day, newest first (the Interactive API screen, rule C6).
    pub async fn account_log(&self, account_id: Uuid) -> Result<Vec<SessionLogRow>, Problem> {
        records::read_account_log(&self.pool, account_id, ACCOUNT_LOG_ROWS).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "client_account.log_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the session log");
            Problem::new(
                503,
                "accounts.log_unavailable",
                format!("Could not read the session log: {}.", db::describe(&e)),
                trace_id,
            )
        })
    }

    /// The account history from the audit log, newest first.
    pub async fn history(&self) -> Result<Vec<HistoryRow>, Problem> {
        records::read_history(&self.pool, HISTORY_ROWS, &self.product).await.map_err(|e| {
            let trace_id = Uuid::new_v4();
            tracing::warn!(event = "client_account.history_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the account history");
            Problem::new(
                503,
                "accounts.history_unavailable",
                format!("Could not read the account history: {}.", db::describe(&e)),
                trace_id,
            )
        })
    }

    /// Stops the service (standard 9.8). Sessions stay at the broker and in the key store, so a restart the same day
    /// needs no new login (rule B4). Calling it again does nothing.
    pub async fn stop(&self) {
        let (reply, answer) = oneshot::channel();
        if self.commands.send(Command::Stop { reply }).await.is_ok() {
            let _ = tokio::time::timeout(STOP_TIMEOUT, answer).await;
        }
    }

    async fn send(&self, command: Command, trace_id: Uuid) -> Result<(), Problem> {
        self.commands.send(command).await.map_err(|_| unavailable(trace_id))
    }

    async fn ask_start(
        &self,
        command: impl FnOnce(Uuid, oneshot::Sender<Result<Started, Problem>>) -> Command,
    ) -> Result<Started, Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(command(trace_id, reply), trace_id).await?;
        wait(answer, trace_id).await
    }

    async fn ask(&self, command: impl FnOnce(Uuid, Reply) -> Command) -> Result<AccountsStatus, Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(command(trace_id, reply), trace_id).await?;
        wait(answer, trace_id).await.map(|()| self.status())
    }
}

async fn wait<T>(answer: oneshot::Receiver<Result<T, Problem>>, trace_id: Uuid) -> Result<T, Problem> {
    match tokio::time::timeout(COMMAND_TIMEOUT, answer).await {
        Ok(Ok(result)) => result,
        _ => Err(unavailable(trace_id)),
    }
}

fn unavailable(trace_id: Uuid) -> Problem {
    Problem::new(503, "accounts.unavailable", "Client accounts are busy or stopping. Try again in a moment.", trace_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(return_url: &str, plain: Option<&str>) -> LoginStart {
        LoginStart {
            login_id: Uuid::nil(),
            account_name: "CLIENT-04".to_owned(),
            page: Url::parse("https://xts.example.com/interactive/thirdparty?appKey=key-value-1&returnURL=x").unwrap(),
            return_url: Url::parse(return_url).unwrap(),
            plain_origin: plain.map(|origin| Url::parse(origin).unwrap().origin()),
            deadline: Timestamp::UNIX_EPOCH,
        }
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn b2_the_return_address_is_known_by_server_and_path_whatever_its_query() {
        let login = start("https://broker-login.invalid/return", None);
        assert!(login.is_return_address(&url("https://broker-login.invalid/return?accessToken=abc")));
        assert!(login.is_return_address(&url("https://broker-login.invalid/return/#x")));
        assert!(!login.is_return_address(&url("https://broker-login.invalid/other?accessToken=abc")));
        assert!(!login.is_return_address(&url("https://xts.example.com/return?accessToken=abc")));
        assert!(!login.is_return_address(&url("http://broker-login.invalid/return?accessToken=abc")));
        let doc = start("https://developers.symphonyfintech.in/1interactive/testapi#!/logIn", None);
        assert!(doc.is_return_address(&url(
            "https://developers.symphonyfintech.in/1interactive/testapi?accessToken=t#!/logIn"
        )));
    }

    #[test]
    fn b7_the_login_window_opens_https_and_only_the_pretend_xts_over_http() {
        let login = start("https://broker-login.invalid/return", None);
        assert!(login.may_open(&url("https://xts.example.com/interactive/thirdparty")));
        assert!(login.may_open(&url("about:blank")));
        assert!(login.may_open(&url("blob:https://xts.example.com/5b1c")));
        for refused in [
            "http://xts.example.com/login",
            "http://127.0.0.1:1420/",
            "tauri://localhost/",
            "file:///etc/passwd",
            "data:text/html,hello",
            "javascript:alert(1)",
            "blob:http://127.0.0.1:1420/x",
        ] {
            assert!(!login.may_open(&url(refused)), "{refused}");
        }
        let pretend = start("https://broker-login.invalid/return", Some("http://127.0.0.1:18080"));
        assert!(pretend.may_open(&url("http://127.0.0.1:18080/interactive/thirdparty")));
        assert!(!pretend.may_open(&url("http://127.0.0.1:1420/")), "not the app's own development server");
    }

    #[test]
    fn h3_a_plain_http_login_page_opens_over_http_only_on_its_own_server() {
        let plain = start("https://broker-login.invalid/return", Some("http://203.0.113.25:3000"));
        assert!(plain.may_open(&url("http://203.0.113.25:3000/interactive/thirdparty?appKey=k")));
        assert!(plain.may_open(&url("http://203.0.113.25:3000/interactive/login.js")));
        assert!(plain.may_open(&url("https://cdn.example.com/login.css")), "https pages as before");
        for refused in [
            "http://203.0.113.25/interactive/thirdparty",
            "http://203.0.113.26:3000/interactive/thirdparty",
            "http://cdn.example.com/login.css",
            "http://127.0.0.1:1420/",
        ] {
            assert!(!plain.may_open(&url(refused)), "{refused}");
        }
    }

    #[test]
    fn b7_the_title_shows_the_address_without_the_part_after_the_question_mark() {
        let page = url("https://xts.example.com/interactive/thirdparty?appKey=key-value-1&returnURL=x#f");
        assert_eq!(address_without_query(&page), "https://xts.example.com/interactive/thirdparty");
        assert!(!format!("{:?}", start("https://broker-login.invalid/return", None)).contains("key-value-1"));
    }
}
