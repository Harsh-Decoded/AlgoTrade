//! What the accounts service publishes for the Client accounts screen, the header's account picker and the Broker
//! light (brief ALG-6 rules A2-A9, B4-B7, C7 and D1; brief ALG-25 rules J1-J11). Times are UTC; the screens show them in
//! IST. Never a key, secret, access token or session token.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::Serialize;
use uuid::Uuid;

use crate::brokers::Provider;
use crate::brokers::xts::interactive::KeyKind;
use crate::market_data::{KeyStoreView, Light};

/// Everything the screens show about the client accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountsStatus {
    pub key_store: KeyStoreView,
    /// Linked accounts first, each group oldest first.
    pub accounts: Vec<AccountView>,
    /// The login under way, if any (one at a time, rule B7).
    pub login: Option<LoginView>,
    /// How the latest login ended, for the dialog that started it.
    pub last_login: Option<LoginOutcome>,
    /// The next trading day after today: the next login is due before its open (rule B5).
    pub next_trading_day: Date,
    pub light: Light,
    /// Grows by one with every change, so a screen never replaces a newer status with an older one.
    pub revision: u64,
}

/// One client account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountView {
    pub account_id: Uuid,
    pub name: String,
    pub provider: Provider,
    pub server: String,
    /// What its login sends as the API version; `None` sends none (brief ALG-12 V1-V4).
    pub api_version: Option<String>,
    /// How its login is made: with the key and secret, or on the broker's page (brief ALG-13 W1).
    pub login_method: super::records::LoginMethod,
    /// The switch "Log in by itself" (brief ALG-25 J11); shown and used only with the key and secret.
    pub log_in_by_itself: bool,
    pub return_url: String,
    pub client_code: String,
    pub key_kind: KeyKind,
    pub state: AccountState,
    /// The current session's login time, while one counts (rule B5).
    pub logged_in_at: Option<Timestamp>,
    /// The app made the current session's login by itself (brief ALG-25 J10).
    pub logged_in_by_app: bool,
    /// The logins the app makes to the account by itself; `None` when every login is yours (brief ALG-25 J1).
    pub app_login: Option<AppLoginView>,
    /// The IST day of the last finished login, for "Mon 14 Dec's session has ended".
    pub last_login_day: Option<Date>,
    /// The exchange segments of the current session (rule C7).
    pub segments: Vec<String>,
    /// F&O segments the account cannot trade, such as "BSE F&O" (rule C7, PICK 12).
    pub cannot_trade: Vec<String>,
    /// The last session check that failed without ending the session (no answer, a server error), if the latest one
    /// did (rule B6).
    pub check_failed: Option<CheckFailed>,
    /// What its live orders carry for the broker's algo ID (brief ALG-9 D1).
    pub algo: super::records::AlgoChoice,
    pub created_at: Timestamp,
    pub unlinked_at: Option<Timestamp>,
}

/// How an account stands (rules B4-B6, A9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AccountState {
    /// A session good for today (on a day without trading: still valid).
    LoggedIn,
    /// A trading day without today's session: "Log in needed for today".
    LogInNeeded,
    /// The broker ended today's session (rule B6). A new one needs a login: the app's own (`app_login`) or yours.
    Ended { at: Timestamp, reason: String },
    /// A day without trading and no valid session: the next login is due on `next_trading_day`.
    NoLoginNeeded { next_trading_day: Date },
    /// The key store cannot be read, or holds no key for the account: it cannot log in until that is fixed or the
    /// keys are typed again (Edit).
    KeysUnavailable { problem: String },
    /// Unlinked (rule A9): kept with its records; "Link again" needs the keys and a new login.
    Unlinked,
}

/// The logins the app makes to an account by itself (brief ALG-25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppLoginView {
    /// The app's next login if nothing happens before (J2): 08:25 IST on the next trading day whose session it still
    /// has to make.
    pub next_at: Timestamp,
    #[serde(flatten)]
    pub state: AppLoginState,
}

/// What the app is doing about an account's login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AppLoginState {
    /// Nothing to do before `next_at`.
    Scheduled,
    /// Logging in: a try is under way, or the last one failed for a reason that may pass (J5).
    Trying {
        under_way: bool,
        /// Why the last try failed, such as "The broker does not answer".
        cause: Option<String>,
        next_try_at: Option<Timestamp>,
    },
    /// J6: refused; no try before `next_at`.
    Refused { at: Timestamp, refusal: Refusal },
    /// J4: the broker ended the session 3 times in 10 minutes; no try before `next_at`.
    Stopped { at: Timestamp },
    /// J7: you logged out; no try before `next_at`.
    LoggedOut { at: Timestamp },
}

/// Why a login was refused, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// The broker refused it, in the words of `reason`; otherwise the app did, such as a key of another client.
    pub by_broker: bool,
    pub reason: String,
    /// What to check, such as "Check the key and secret".
    pub advice: &'static str,
    /// What to check is on the account's form (Edit).
    pub in_edit: bool,
}

/// Why the app makes a login (brief ALG-25 J10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppReason {
    /// 08:25 IST on a trading day, or later when the PC slept through it (J2).
    #[default]
    Morning,
    /// The app opened after 08:25 (J2).
    AppOpened,
    /// The broker ended the session (J3).
    SessionEnded,
    /// You turned "Log in by itself" on (J11).
    SwitchedOn,
    /// The login you pressed got no answer; the app goes on trying (J5).
    AfterYours,
}

impl AppReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            AppReason::Morning => "morning",
            AppReason::AppOpened => "app_opened",
            AppReason::SessionEnded => "session_ended",
            AppReason::SwitchedOn => "switched_on",
            AppReason::AfterYours => "after_yours",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [
            AppReason::Morning,
            AppReason::AppOpened,
            AppReason::SessionEnded,
            AppReason::SwitchedOn,
            AppReason::AfterYours,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == text)
    }
}

/// A session check that failed for a reason that may pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckFailed {
    pub at: Timestamp,
    pub reason: String,
}

/// What a login is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// "Add account": a new account, kept only if the login works.
    Add,
    /// "Log in" or "Log in again" with the saved keys.
    LogIn,
    /// "Link again" for an unlinked account, with its keys typed again.
    LinkAgain,
    /// Edit with a new server, key or secret (rule A8): the old keys and session stay until it works.
    ChangeKeys,
}

impl Purpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Purpose::Add => "add",
            Purpose::LogIn => "log_in",
            Purpose::LinkAgain => "link_again",
            Purpose::ChangeKeys => "change_keys",
        }
    }
}

/// The login under way: one you started. The app's own is in [`AccountView::app_login`], so it opens no dialog and
/// disables no button (brief ALG-25 J8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginView {
    pub login_id: Uuid,
    pub account_id: Option<Uuid>,
    pub account_name: String,
    pub purpose: Purpose,
    pub stage: LoginStage,
    /// The broker's login page, host and path only, such as "xts.example.com/interactive"; none for a login with the
    /// key and secret, which has no page (brief ALG-13 W5).
    pub page_host: Option<String>,
    pub started_at: Timestamp,
    /// When the login is cancelled if it has not ended.
    pub deadline: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum LoginStage {
    /// A login with the key and secret (brief ALG-13 W4): the app asks the broker's server, host and port only, for
    /// today's API session. No window, nothing to type at the broker.
    LoggingIn { server: String },
    /// The login window shows the broker's page: waiting for your login there.
    Waiting,
    /// The broker returned the access token: the app opens the API session.
    Finishing,
    /// A dealer key: pick the client this account trades for (rule A6).
    PickClient { client_codes: Vec<String> },
}

/// How a login ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginOutcome {
    pub login_id: Uuid,
    pub account_id: Option<Uuid>,
    pub account_name: String,
    pub purpose: Purpose,
    pub at: Timestamp,
    pub result: LoginResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum LoginResult {
    LoggedIn {
        client_code: String,
        key_kind: KeyKind,
        /// The IST day the session counts for.
        session_day: Date,
        segments: Vec<String>,
        cannot_trade: Vec<String>,
        /// The next trading day, when the next login is due before 09:15 IST.
        next_login_day: Date,
    },
    /// The broker refused, sent no token, or could not be reached. Nothing was kept.
    Failed {
        code: String,
        detail: String,
        #[serde(with = "uuid::serde::simple")]
        trace_id: Uuid,
    },
    /// The login window was closed, Cancel was pressed or the login took too long. Nothing was kept.
    Cancelled { reason: CancelReason },
}

/// Why a login was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelReason {
    /// The login window was closed before the broker returned.
    WindowClosed,
    /// "Cancel login", or Cancel on the dealer key's client choice.
    YouCancelled,
    /// Not finished within 10 minutes.
    TimedOut,
    /// The login window could not be opened.
    WindowFailed,
}

impl CancelReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            CancelReason::WindowClosed => "window_closed",
            CancelReason::YouCancelled => "you_cancelled",
            CancelReason::TimedOut => "timed_out",
            CancelReason::WindowFailed => "window_failed",
        }
    }
}
