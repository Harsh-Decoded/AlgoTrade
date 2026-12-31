//! The broker login (rules A3, A5-A9, B1-B3, B7, B8 and C7; brief ALG-13 W1-W11): "Add account", "Log in", "Link
//! again" and an Edit with a new server, key or secret start a login in the account's way. On the broker's own page:
//! the address the broker returns to gives the access token, and a fresh host lookup and the session login finish it.
//! With the key and secret: the host lookup and the session login follow at once, with no page. Only then are the
//! key, secret and day's session kept in the key store and the account in the database, with audit entries that never
//! hold them. Any failure keeps nothing new. The logins the app makes by itself (brief ALG-25) share the calls and the
//! keeping; when they are made and what a failed one means is in `app_login`.

use jiff::{SignedDuration, Timestamp};
use serde_json::json;
use url::Url;
use uuid::Uuid;

use domain::accounts::{AccountName, app_login_from};

use super::reads::ReadKind;
use super::records::{self, AccountRow, AlgoChoice, Audit, Change, LoginMethod};
use super::service::{Account, Service, Session};
use super::session::{keys_entry, not_found, saved_session_text, session_entry};
use super::status::{AppReason, CancelReason, LoginOutcome, LoginResult, LoginStage, LoginView, Purpose, Refusal};
use super::words;
use super::{AddAccount, EditAccount, LinkAgain, LoginStart};
use crate::audit::Actor;
use crate::brokers::xts::interactive::{
    ApiAddress, ApiSession, InteractiveClient, InteractiveLogin, KeyKind, NoToken, access_token,
};
use crate::brokers::xts::rest::XtsError;
use crate::brokers::{ApiVersion, Provider, ServerAddress};
use crate::platform::config::Secret;
use crate::platform::keystore::StoredKeys;
use crate::problem::Problem;

/// How long a login may wait for the broker's page, and then for a dealer key's client choice.
pub(super) const LOGIN_TIME_LIMIT: SignedDuration = SignedDuration::from_mins(10);
/// The longest key or secret accepted; XTS's are a few dozen characters.
const MAX_KEY_CHARS: usize = 200;
/// The longest return URL the database keeps.
const MAX_RETURN_URL_CHARS: usize = 500;
/// The return URL a new account keeps when it logs in with the key and secret (brief ALG-13 W5), in case it is switched
/// to the broker's page later: the form's suggestion for a key with none registered, a name that can never exist.
const SUGGESTED_RETURN_URL: &str = "https://broker-login.invalid/return";

/// Who makes a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    You,
    /// The app by itself, and why (brief ALG-25 J10).
    App(AppReason),
}

/// The login under way (one at a time, rule B7).
#[derive(Debug)]
pub(super) struct Login {
    pub login_id: Uuid,
    /// One trace id for the whole login, from its start to its outcome (addendum D.1).
    pub trace_id: Uuid,
    pub purpose: Purpose,
    pub by: By,
    pub draft: Draft,
    pub keys: StoredKeys,
    /// The key and secret were typed for this login, so they are saved when it works.
    pub new_keys: bool,
    pub client: InteractiveClient,
    /// The broker's page, host and path; none for a login with the key and secret (brief ALG-13 W5).
    pub page_host: Option<String>,
    pub started_at: Timestamp,
    pub deadline: Timestamp,
    pub stage: Stage,
    pub page_opened: bool,
}

/// What the Edit dialog saves straight away (rule A8; brief ALG-9 D1; brief ALG-12 V6; brief ALG-13 W7; brief ALG-25
/// J11).
struct Details {
    name: AccountName,
    return_url: Url,
    api_version: Option<ApiVersion>,
    login_method: LoginMethod,
    log_in_by_itself: bool,
    algo: AlgoChoice,
}

/// The account a login is for, with the details it will have once the login works.
#[derive(Debug, Clone)]
pub(super) struct Draft {
    pub account_id: Uuid,
    /// Saved already (Log in, Link again, Edit), not a new account (Add).
    pub existing: bool,
    pub name: AccountName,
    pub provider: Provider,
    pub server: ServerAddress,
    /// What every host lookup of this login sends (brief ALG-12 V1).
    pub api_version: Option<ApiVersion>,
    /// The way this login goes (brief ALG-13 W1).
    pub login_method: LoginMethod,
    /// The switch "Log in by itself" the account keeps with this login (brief ALG-25 J11).
    pub log_in_by_itself: bool,
    pub return_url: Url,
}

impl Draft {
    pub fn of(row: &AccountRow) -> Self {
        Self {
            account_id: row.account_id,
            existing: true,
            name: row.name.clone(),
            provider: row.provider,
            server: row.server.clone(),
            api_version: row.api_version.clone(),
            login_method: row.login_method,
            log_in_by_itself: row.log_in_by_itself,
            return_url: row.return_url.clone(),
        }
    }
}

/// How a login that started goes on (brief ALG-13 W4 and W5).
#[derive(Debug)]
pub(super) enum Begun {
    /// The login window opens the broker's page (decision 0028). Boxed: the start is large and the other way carries
    /// nothing.
    Window(Box<LoginStart>),
    /// A login with the key and secret: [`Service::log_in_with_keys`] makes its calls right after the answer.
    KeyAndSecret,
}

#[derive(Debug)]
pub(super) enum Stage {
    /// A login with the key and secret (brief ALG-13 W4): its host lookup and session login, with no window.
    LoggingIn,
    /// The login window shows the broker's page.
    Waiting,
    /// The access token is back: the host lookup and the session login are running.
    Finishing,
    /// A dealer key's session is open, waiting for the client this account trades for (rule A6).
    PickClient { opened: Opened },
}

/// A session opened at the broker but not yet kept.
#[derive(Debug)]
pub(super) struct Opened {
    pub api: ApiAddress,
    pub login: InteractiveLogin,
}

impl Opened {
    fn session(&self, dealer_client: Option<String>) -> ApiSession {
        ApiSession { api: self.api.clone(), token: self.login.token.clone(), dealer_client }
    }
}

impl Login {
    pub fn view(&self) -> LoginView {
        LoginView {
            login_id: self.login_id,
            account_id: self.saved_account_id(),
            account_name: self.draft.name.as_str().to_owned(),
            purpose: self.purpose,
            stage: match &self.stage {
                Stage::LoggingIn => LoginStage::LoggingIn { server: self.draft.server.describe() },
                Stage::Waiting => LoginStage::Waiting,
                Stage::Finishing => LoginStage::Finishing,
                Stage::PickClient { opened } => {
                    LoginStage::PickClient { client_codes: opened.login.client_codes.clone() }
                }
            },
            page_host: self.page_host.clone(),
            started_at: self.started_at,
            deadline: self.deadline,
        }
    }

    /// The account's id when it is saved already; `None` while adding one.
    pub fn saved_account_id(&self) -> Option<Uuid> {
        self.draft.existing.then_some(self.draft.account_id)
    }

    /// The session opened for a dealer key's choice, which is logged out if the login ends without it.
    pub fn opened_session(&self) -> Option<ApiSession> {
        match &self.stage {
            Stage::PickClient { opened } => Some(opened.session(None)),
            _ => None,
        }
    }
}

/// Why a login failed: what the dialog says, what the session log says, and what it means for the app's own logins.
#[derive(Debug)]
pub(super) struct Failure {
    status: u16,
    pub code: &'static str,
    detail: String,
    pub log: String,
    pub again: Again,
}

/// Whether the same login may work when it is made again (brief ALG-25 J5 and J6).
#[derive(Debug)]
pub(super) enum Again {
    /// It may: why it failed, as a sentence without its full stop.
    MayPass(String),
    Refused(Refusal),
}

impl Failure {
    /// The login's calls stopped without an answer: a fault in the app (standard 9.3), which may pass.
    pub fn no_result() -> Self {
        Self {
            status: 500,
            code: "accounts.login_stopped",
            detail: "The login stopped without an answer. Nothing was kept.".to_owned(),
            log: "the login's calls stopped without an answer".to_owned(),
            again: Again::MayPass("The login stopped without an answer".to_owned()),
        }
    }
}

/// What the two calls of a login need (rule B1).
pub(super) struct LoginCalls {
    pub client: InteractiveClient,
    pub keys: StoredKeys,
    pub api_version: Option<ApiVersion>,
    /// From the broker's page; `None` for a login with the key and secret alone (brief ALG-13 W4).
    pub access_token: Option<Secret>,
}

/// The calls that finish a login (rule B1): a host lookup with the account's API version, then the session login. Each
/// has its time limit (15 s) and one try (W6).
pub(super) async fn login_calls(calls: LoginCalls) -> Result<Opened, Failure> {
    let LoginCalls { client, keys, api_version, access_token } = calls;
    let lookup = client
        .host_lookup(api_version.as_ref())
        .await
        .map_err(|error| broker_failure(&error, Step::HostLookup(api_version.as_ref())))?;
    let login = client
        .open_session(&lookup, &keys.key, &keys.secret, access_token.as_ref())
        .await
        .map_err(|error| broker_failure(&error, Step::Session))?;
    Ok(Opened { api: lookup.api, login })
}

/// Which broker call a failure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    /// The host lookup, with the API version it sent (brief ALG-12 V7).
    HostLookup(Option<&'a ApiVersion>),
    Session,
}

impl Service {
    /// "Add account" (rules A3, A6 and A7): checks the details and starts the login in the way picked (brief ALG-13
    /// W2). Nothing is kept until the login works.
    pub async fn add(&mut self, request: AddAccount, trace_id: Uuid) -> Result<Begun, Problem> {
        self.no_login_under_way(trace_id)?;
        let provider = Provider::parse(request.provider.trim()).ok_or_else(|| {
            bad(trace_id, "accounts.unknown_provider", "Choose the provider: XTS is the only one so far.")
        })?;
        let name = parse_name(&request.name, trace_id)?;
        self.name_free(&name, None, trace_id)?;
        let server = parse_server(&request.server, trace_id)?;
        let api_version = parse_api_version(&request.api_version, trace_id)?;
        let login_method = parse_login_method(&request.login_method, trace_id)?;
        let keys = typed_keys(&request.key, &request.secret, trace_id)?;
        let return_url = return_url_for(login_method, &request.return_url, None, trace_id)?;
        self.key_free(&keys.key, None, trace_id)?;
        let account_id = Uuid::new_v4();
        self.probe_key_store(account_id, trace_id).await?;
        let draft = Draft {
            account_id,
            existing: false,
            name,
            provider,
            server,
            api_version,
            login_method,
            log_in_by_itself: request.log_in_by_itself,
            return_url,
        };
        self.begin(draft, keys, true, Purpose::Add, trace_id).await
    }

    /// "Log in" or "Log in again" with the saved key and secret (rule B5), in the account's way (brief ALG-13 W1).
    pub async fn log_in(&mut self, account_id: Uuid, trace_id: Uuid) -> Result<Begun, Problem> {
        self.no_login_under_way(trace_id)?;
        let index = self.index_of(account_id).ok_or_else(|| not_found(trace_id))?;
        let account = &self.accounts[index];
        let name = account.name().to_owned();
        if !account.is_linked() {
            return Err(Problem::new(
                409,
                "accounts.unlinked",
                format!("{name} is unlinked: use Link again, which asks for its key and secret."),
                trace_id,
            ));
        }
        let Some(keys) = account.keys.clone() else {
            return Err(Problem::new(
                409,
                "accounts.keys_unavailable",
                format!("{name}’s key and secret are not in this computer’s key store. Type them again with Edit."),
                trace_id,
            ));
        };
        let draft = Draft::of(&account.row);
        self.begin(draft, keys, false, Purpose::LogIn, trace_id).await
    }

    /// "Link again" (rule A9): the key and secret typed again, and a new login in the way picked; the account keeps that
    /// way once the login works (brief ALG-13 W7).
    pub async fn link_again(&mut self, request: LinkAgain, trace_id: Uuid) -> Result<Begun, Problem> {
        self.no_login_under_way(trace_id)?;
        let index = self.index_of(request.account_id).ok_or_else(|| not_found(trace_id))?;
        if self.accounts[index].is_linked() {
            let name = self.accounts[index].name().to_owned();
            return Err(Problem::new(409, "accounts.linked", format!("{name} is linked: use Log in."), trace_id));
        }
        let server = parse_server(&request.server, trace_id)?;
        let api_version = parse_api_version(&request.api_version, trace_id)?;
        let login_method = parse_login_method(&request.login_method, trace_id)?;
        let keys = typed_keys(&request.key, &request.secret, trace_id)?;
        let saved_return_url = &self.accounts[index].row.return_url;
        let return_url = return_url_for(login_method, &request.return_url, Some(saved_return_url), trace_id)?;
        self.key_free(&keys.key, Some(request.account_id), trace_id)?;
        self.probe_key_store(request.account_id, trace_id).await?;
        let mut draft = Draft::of(&self.accounts[index].row);
        draft.server = server;
        draft.api_version = api_version;
        draft.login_method = login_method;
        draft.log_in_by_itself = request.log_in_by_itself;
        draft.return_url = return_url;
        self.begin(draft, keys, true, Purpose::LinkAgain, trace_id).await
    }

    /// "Save" in the Edit dialog (rule A8, PICK 3): a new name, return URL, API version (brief ALG-12 V6), way to log in
    /// (brief ALG-13 W7) or "Log in by itself" (brief ALG-25 J11) is saved straight away; a new server, key or secret
    /// starts a login, in the way now saved, and the account keeps its old keys and session until it works.
    pub async fn edit(&mut self, request: EditAccount, trace_id: Uuid) -> Result<Option<Begun>, Problem> {
        let account_id = request.account_id;
        let index = self.index_of(account_id).ok_or_else(|| not_found(trace_id))?;
        if self.login.as_ref().is_some_and(|login| login.saved_account_id() == Some(account_id)) {
            let name = self.accounts[index].name().to_owned();
            return Err(Problem::new(
                409,
                "accounts.login_in_progress",
                format!("A login to {name} is under way. Finish or cancel it first."),
                trace_id,
            ));
        }
        let name = parse_name(&request.name, trace_id)?;
        self.name_free(&name, Some(account_id), trace_id)?;
        let server = parse_server(&request.server, trace_id)?;
        let api_version = match &request.api_version {
            Some(text) => parse_api_version(text, trace_id)?,
            None => self.accounts[index].row.api_version.clone(),
        };
        let login_method = match &request.login_method {
            Some(text) => parse_login_method(text, trace_id)?,
            None => self.accounts[index].row.login_method,
        };
        let saved_return_url = &self.accounts[index].row.return_url;
        let return_url = return_url_for(login_method, &request.return_url, Some(saved_return_url), trace_id)?;
        fn typed(text: &Option<Secret>) -> Option<&Secret> {
            text.as_ref().filter(|text| !text.expose().trim().is_empty())
        }
        let key = typed(&request.key)
            .map(|key| checked(key).ok_or_else(|| bad(trace_id, "accounts.invalid_key", KEY_WORDS)))
            .transpose()?;
        let secret = typed(&request.secret)
            .map(|secret| checked(secret).ok_or_else(|| bad(trace_id, "accounts.invalid_secret", SECRET_WORDS)))
            .transpose()?;
        let account = &self.accounts[index];
        let saved = account.keys.clone();
        let differs = |typed: &Option<Secret>, saved: Option<&Secret>| {
            typed.as_ref().is_some_and(|typed| saved.is_none_or(|saved| saved.expose() != typed.expose()))
        };
        let key_changed = differs(&key, saved.as_ref().map(|keys| &keys.key));
        let secret_changed = differs(&secret, saved.as_ref().map(|keys| &keys.secret));
        let needs_login = server != account.row.server || key_changed || secret_changed;
        let old_name = account.name().to_owned();
        if needs_login && !account.is_linked() {
            return Err(Problem::new(
                409,
                "accounts.unlinked",
                format!("{old_name} is unlinked: use Link again for a new server, key or secret."),
                trace_id,
            ));
        }
        let login_keys = if needs_login {
            self.no_login_under_way(trace_id)?;
            let key = key.or_else(|| saved.as_ref().map(|keys| keys.key.clone()));
            let secret = secret.or_else(|| saved.as_ref().map(|keys| keys.secret.clone()));
            let (Some(key), Some(secret)) = (key, secret) else {
                return Err(bad(
                    trace_id,
                    "accounts.keys_needed",
                    format!("Type the key and secret: {old_name} has none in this computer’s key store."),
                ));
            };
            if key_changed {
                self.key_free(&key, Some(account_id), trace_id)?;
            }
            self.probe_key_store(account_id, trace_id).await?;
            Some(StoredKeys { key, secret })
        } else {
            None
        };
        let algo = match &request.algo {
            Some(input) => AlgoChoice::parse(&input.id, &input.category, input.not_needed)
                .map_err(|words| bad(trace_id, "accounts.invalid_algo", words))?,
            None => self.accounts[index].row.algo.clone(),
        };
        let log_in_by_itself = request.log_in_by_itself.unwrap_or(self.accounts[index].row.log_in_by_itself);
        let details = Details { name, return_url, api_version, login_method, log_in_by_itself, algo };
        let saved = self.save_details(index, details, trace_id).await?;
        let Some(keys) = login_keys else { return Ok(None) };
        let mut draft = Draft::of(&self.accounts[index].row);
        draft.server = server;
        match self.begin(draft, keys, key_changed || secret_changed, Purpose::ChangeKeys, trace_id).await {
            Ok(begun) => Ok(Some(begun)),
            Err(mut problem) => {
                if saved {
                    problem.detail.push_str(" The other changes were saved.");
                }
                Err(problem)
            }
        }
    }

    /// Rule A8: a new name, return URL, API version (brief ALG-12 V6), way to log in (brief ALG-13 W7) or "Log in by
    /// itself" (brief ALG-25 J11) is saved at once, with its audit entry; so is a new algo ID choice, with its own (brief
    /// ALG-9 D1, H2). Today's session stays. Whether anything changed.
    async fn save_details(&mut self, index: usize, details: Details, trace_id: Uuid) -> Result<bool, Problem> {
        let before = self.accounts[index].row.clone();
        let Details { name, return_url, api_version, login_method, log_in_by_itself, algo } = details;
        let renamed = before.name != name || before.return_url != return_url;
        let version_changed = before.api_version != api_version;
        let method_changed = before.login_method != login_method || before.log_in_by_itself != log_in_by_itself;
        let algo_changed = before.algo != algo;
        if !renamed && !version_changed && !method_changed && !algo_changed {
            return Ok(false);
        }
        let mut after = before.clone();
        after.name = name;
        after.return_url = return_url;
        after.api_version = api_version;
        after.login_method = login_method;
        after.log_in_by_itself = log_in_by_itself;
        after.algo = algo;
        let mut audits = Vec::new();
        if renamed || version_changed || method_changed {
            let details = json!({
                "account_id": after.account_id,
                "name": after.name.as_str(),
                "before": before.describe(),
                "after": after.describe(),
            });
            audits.push(("client_account.changed", details));
        }
        if algo_changed {
            let details = json!({
                "account_id": after.account_id,
                "name": after.name.as_str(),
                "before": before.algo.describe(),
                "after": after.algo.describe(),
            });
            audits.push(("client_account.algo_changed", details));
        }
        let change = Change { at: self.now(), actor: Actor::Operator, mode: self.deps.mode, trace_id };
        records::update_account(&self.deps.pool, &after, change, &audits).await.map_err(
            |e| {
                tracing::error!(event = "client_account.save_failed", trace_id = %trace_id.simple(), account_id = %after.account_id, error = %e, "Could not save the account's changed details");
                Problem::new(
                    503,
                    "accounts.not_saved",
                    format!("Could not save the change: {}. Nothing was changed.", crate::platform::db::describe(&e)),
                    trace_id,
                )
            },
        )?;
        tracing::info!(event = "client_account.changed", trace_id = %trace_id.simple(), account_id = %after.account_id, renamed, version_changed, method_changed, algo_changed, "Client account changed");
        let was_the_apps = self.accounts[index].logs_in_by_itself();
        self.accounts[index].row = after;
        if self.accounts[index].logs_in_by_itself() != was_the_apps {
            // J11: turned on, a login that is due is made at once; turned off, nothing is left of the app's tries
            let now = self.now();
            let is_at_once = !was_the_apps && app_login_from(now, &self.deps.calendar.trading) == now;
            let reason = if is_at_once { AppReason::SwitchedOn } else { AppReason::Morning };
            self.accounts[index].app_logins.start_again(reason);
        }
        Ok(renamed || version_changed || method_changed || algo_changed)
    }

    /// Starts the login in the draft's way (brief ALG-13 W1). For the broker's page, the host lookup says where the
    /// page is, and the login window opens it. With the key and secret, nothing more happens here: its calls follow the
    /// answer ([`Service::log_in_with_keys`]).
    async fn begin(
        &mut self,
        draft: Draft,
        keys: StoredKeys,
        new_keys: bool,
        purpose: Purpose,
        trace_id: Uuid,
    ) -> Result<Begun, Problem> {
        let account_id = draft.existing.then_some(draft.account_id);
        let name = draft.name.as_str().to_owned();
        let step = Step::HostLookup(draft.api_version.as_ref());
        let client = self
            .login_client(&draft)
            .map_err(|failure| Problem::new(failure.status, failure.code, failure.detail, trace_id))?;
        let login_id = Uuid::new_v4();
        let now = self.now();
        let deadline = now.checked_add(LOGIN_TIME_LIMIT).unwrap_or(now);
        let (begun, page_host) = match draft.login_method {
            LoginMethod::KeyAndSecret => (Begun::KeyAndSecret, None),
            LoginMethod::BrokerPage => {
                let lookup = match client.host_lookup(draft.api_version.as_ref()).await {
                    Ok(lookup) => lookup,
                    Err(error) => {
                        let failure = broker_failure(&error, step);
                        self.log(account_id, &name, "broker_login.failed", &failure.log, trace_id).await;
                        let sent = words::api_version_words(draft.api_version.as_ref());
                        tracing::warn!(event = "broker_login.failed", trace_id = %trace_id.simple(), account_id = %draft.account_id, purpose = purpose.as_str(), step = "host_lookup", api_version = %sent, reason = error.code(), error = %error, "The broker login could not start");
                        return Err(Problem::new(failure.status, failure.code, failure.detail, trace_id));
                    }
                };
                let page = lookup.api.login_page(&keys.key, &draft.return_url);
                let start = LoginStart {
                    login_id,
                    account_name: name.clone(),
                    plain_origin: (page.scheme() == "http").then(|| page.origin()),
                    page,
                    return_url: draft.return_url.clone(),
                    deadline,
                };
                if start.is_return_address(start.page()) {
                    return Err(bad(
                        trace_id,
                        "accounts.invalid_return_url",
                        "The return URL cannot be the broker’s login page itself. Keep the suggested one if the key \
                         has none registered.",
                    ));
                }
                (Begun::Window(Box::new(start)), Some(lookup.api.describe()))
            }
        };
        let detail = words::login_started(&name, draft.login_method, page_host.as_deref());
        self.log(account_id, &name, "broker_login.started", &detail, trace_id).await;
        tracing::info!(event = "broker_login.started", trace_id = %trace_id.simple(), login_id = %login_id, account_id = %draft.account_id, purpose = purpose.as_str(), login_method = draft.login_method.as_str(), server = %draft.server.describe(), page = page_host.as_deref().unwrap_or("none"), "A broker login started");
        let stage = match begun {
            Begun::Window(_) => Stage::Waiting,
            Begun::KeyAndSecret => Stage::LoggingIn,
        };
        self.last_login = None;
        self.login = Some(Login {
            login_id,
            trace_id,
            purpose,
            by: By::You,
            draft,
            keys,
            new_keys,
            client,
            page_host,
            started_at: now,
            deadline,
            stage,
            page_opened: false,
        });
        Ok(begun)
    }

    /// The Interactive client for a login: the draft's server, which may not be the account's yet.
    pub fn login_client(&self, draft: &Draft) -> Result<InteractiveClient, Failure> {
        let tls = self.deps.tls.clone().map_err(|e| {
            let words = crate::market_data::words::sentence(&crate::market_data::words::no_certificates(&e));
            Failure {
                status: 503,
                code: "accounts.no_certificates",
                detail: format!("{words}. Nothing was kept."),
                log: words.clone(),
                again: Again::MayPass(words),
            }
        })?;
        InteractiveClient::new(draft.server.clone(), &tls)
            .map_err(|e| broker_failure(&e, Step::HostLookup(draft.api_version.as_ref())))
    }

    /// Brief ALG-13 W4: a login with the key and secret makes its calls right after the answer that started it, so the
    /// screen already shows it under way. Does nothing unless such a login has just started.
    pub async fn log_in_with_keys(&mut self) {
        if self.login.as_ref().is_some_and(|login| matches!(login.stage, Stage::LoggingIn)) {
            self.finish(None).await;
        }
    }

    /// The login window has shown the broker's page (logged once per login).
    pub async fn page_opened(&mut self, login_id: Uuid) {
        let Some(login) = self.login.as_mut().filter(|login| login.login_id == login_id && !login.page_opened) else {
            return;
        };
        login.page_opened = true;
        let (account_id, name, trace_id) =
            (login.saved_account_id(), login.draft.name.as_str().to_owned(), login.trace_id);
        self.log(account_id, &name, "broker_login.page_opened", &format!("the broker’s page, for {name}"), trace_id)
            .await;
        tracing::info!(event = "broker_login.page_opened", trace_id = %trace_id.simple(), login_id = %login_id, "The login window shows the broker's page");
    }

    /// The broker sent the login window to the return URL (rules B2 and B8). The outcome, kept or failed, is in the
    /// published status; an error means the login had already ended.
    pub async fn returned(&mut self, login_id: Uuid, returned: Url) -> Result<(), Problem> {
        let Some(login) =
            self.login.as_mut().filter(|login| login.login_id == login_id && matches!(login.stage, Stage::Waiting))
        else {
            return Err(no_login(Uuid::new_v4()));
        };
        let trace_id = login.trace_id;
        let token = match access_token(&returned) {
            Ok(token) => token,
            Err(NoToken::BrokerSaid(said)) => {
                self.fail(Failure {
                    status: 401,
                    code: "accounts.login_refused",
                    detail: format!("Login refused. The broker said: “{said}”. Nothing was kept."),
                    log: format!("the broker returned “{said}” instead of an access token"),
                    again: refused_by_broker(&said, Step::Session),
                })
                .await;
                return Ok(());
            }
            Err(NoToken::Missing { parts }) => {
                tracing::warn!(event = "broker_login.no_access_token", trace_id = %trace_id.simple(), parts = ?parts, "The return address had no access token");
                let names = if parts.is_empty() { "none".to_owned() } else { parts.join(", ") };
                self.fail(Failure {
                    status: 503,
                    code: "accounts.no_access_token",
                    detail: "The broker sent no access token. Nothing was kept.".to_owned(),
                    log: format!("the return address had no access token (the names of its parts: {names})"),
                    again: Again::MayPass("The broker sent no access token".to_owned()),
                })
                .await;
                return Ok(());
            }
        };
        // the address holds the token: it is not kept
        drop(returned);
        login.stage = Stage::Finishing;
        self.publish();
        self.finish(Some(token)).await;
        Ok(())
    }

    /// Finishes a login you started: its calls, with the access token from the broker's page or, with `None`, with the key
    /// and secret alone (brief ALG-13 W4); then the client choice and the keeping, or the failure.
    async fn finish(&mut self, access_token: Option<Secret>) {
        let Some(login) = self.login.as_ref() else { return };
        let calls = LoginCalls {
            client: login.client.clone(),
            keys: login.keys.clone(),
            api_version: login.draft.api_version.clone(),
            access_token,
        };
        let result = login_calls(calls).await;
        self.calls_ended(result).await;
    }

    /// The calls of the login under way ended.
    pub async fn calls_ended(&mut self, result: Result<Opened, Failure>) {
        match result {
            Ok(opened) => self.choose_client(opened).await,
            Err(failure) => self.fail(failure).await,
        }
    }

    /// Rule A6: the client code from the login. An investor key has one; a dealer key's list is offered for a new
    /// account, and must hold the saved client for an existing one. A saved account never changes client: a key of
    /// another client is refused (fail-safe; add it as a new account).
    async fn choose_client(&mut self, opened: Opened) {
        let Some(login) = self.login.as_ref() else { return };
        let name = login.draft.name.as_str().to_owned();
        let saved = login
            .saved_account_id()
            .and_then(|id| self.index_of(id))
            .map(|index| self.accounts[index].row.client_code.clone());
        let codes = opened.login.client_codes.clone();
        let chosen = match (opened.login.kind, saved, codes.first()) {
            (KeyKind::Investor, _, None) => Err(no_client(&name)),
            (KeyKind::Dealer, _, None) => Err(no_dealer_clients()),
            (KeyKind::Investor, None, Some(code)) => Ok(Some(code.clone())),
            (KeyKind::Investor, Some(saved), Some(code)) if *code == saved => Ok(Some(saved)),
            (KeyKind::Investor, Some(saved), Some(code)) => Err(other_client(&name, code, &saved)),
            (KeyKind::Dealer, Some(saved), _) if codes.contains(&saved) => Ok(Some(saved)),
            (KeyKind::Dealer, Some(saved), _) => Err(dealer_without(&name, &saved)),
            (KeyKind::Dealer, None, _) => Ok(None),
        };
        match chosen {
            Ok(Some(code)) => self.keep(opened, code).await,
            Ok(None) => {
                let now = self.now();
                let Some(login) = self.login.as_mut() else { return };
                login.stage = Stage::PickClient { opened };
                login.deadline = now.checked_add(LOGIN_TIME_LIMIT).unwrap_or(now);
                let (account_id, trace_id) = (login.saved_account_id(), login.trace_id);
                let detail = format!("a dealer key with {} clients: pick the one {name} trades for", codes.len());
                self.log(account_id, &name, "broker_login.dealer_key", &detail, trace_id).await;
                tracing::info!(event = "broker_login.dealer_key", trace_id = %trace_id.simple(), clients = codes.len(), "Dealer key: waiting for the client choice");
            }
            Err(failure) => {
                let (client, trace_id) = (login.client.clone(), login.trace_id);
                self.log_out_quietly(&client, &opened.session(None), trace_id).await;
                self.fail(failure).await;
            }
        }
    }

    /// The client a dealer key's account trades for (rule A6).
    pub async fn pick_client(&mut self, login_id: Uuid, client_code: String) -> Result<(), Problem> {
        let client_code = client_code.trim().to_owned();
        let Some(login) = self.login.as_mut().filter(|login| login.login_id == login_id) else {
            return Err(no_login(Uuid::new_v4()));
        };
        let trace_id = login.trace_id;
        let Stage::PickClient { opened } = &login.stage else {
            return Err(no_login(trace_id));
        };
        if !opened.login.client_codes.contains(&client_code) {
            return Err(bad(trace_id, "accounts.unknown_client", "Pick one of the clients the broker listed."));
        }
        let Stage::PickClient { opened } = std::mem::replace(&mut login.stage, Stage::Finishing) else {
            return Err(no_login(trace_id));
        };
        self.keep(opened, client_code).await;
        Ok(())
    }

    /// The login window was closed, Cancel was pressed, the window could not open, or the time ran out. Nothing is
    /// kept; a session opened for a dealer key's choice is logged out. Cancelling a login that has ended does nothing.
    pub async fn cancel(&mut self, login_id: Uuid, reason: CancelReason) {
        let Some(login) = self.login.take_if(|login| login.login_id == login_id) else { return };
        let trace_id = login.trace_id;
        if let Some(api) = login.opened_session() {
            self.log_out_quietly(&login.client, &api, trace_id).await;
        }
        let name = login.draft.name.as_str().to_owned();
        self.log(login.saved_account_id(), &name, "broker_login.cancelled", words::cancelled_detail(reason), trace_id)
            .await;
        tracing::info!(event = "broker_login.cancelled", trace_id = %trace_id.simple(), login_id = %login_id, reason = reason.as_str(), "The broker login was cancelled; nothing was kept");
        self.last_login = Some(LoginOutcome {
            login_id,
            account_id: login.saved_account_id(),
            account_name: name,
            purpose: login.purpose,
            at: self.now(),
            result: LoginResult::Cancelled { reason },
        });
    }

    /// Keeps a login that worked (rules A4, B4 and C7): the key and secret (when typed), then the day's session in the
    /// key store, then the account and its audit entries in one transaction. A failure at any step puts back what was
    /// there before and logs the new session out.
    async fn keep(&mut self, opened: Opened, client_code: String) {
        let Some(login) = self.login.as_ref() else { return };
        let (trace_id, purpose, by, new_keys) = (login.trace_id, login.purpose, login.by, login.new_keys);
        let (draft, keys, client) = (login.draft.clone(), login.keys.clone(), login.client.clone());
        let now = self.now();
        let kind = opened.login.kind;
        let id = draft.account_id;
        let index = if draft.existing { self.index_of(id) } else { None };
        let session = Session {
            session_id: Uuid::new_v4(),
            api: opened.session((kind == KeyKind::Dealer).then(|| client_code.clone())),
            user_id: opened.login.user_id.clone(),
            logged_in_at: now,
            by_app: by != By::You,
            segments: opened.login.segments.clone(),
        };
        let before = index.map(|index| self.accounts[index].row.clone());
        let old_keys = index.and_then(|index| self.accounts[index].keys.clone());
        let old_session = index.and_then(|index| self.accounts[index].session.clone());

        if new_keys && let Err(e) = self.deps.keys.save(&keys_entry(id), &keys).await {
            self.key_store_problem = Some(e.to_string());
            self.log_out_quietly(&client, &session.api, trace_id).await;
            self.fail(not_kept(format!("The login worked, but the key and secret could not be kept: {e}."))).await;
            return;
        }
        let saved_session = match saved_session_text(&session) {
            Ok(text) => self.deps.keys.save_text(&session_entry(id), &text).await.map_err(|e| e.to_string()),
            Err(e) => Err(e),
        };
        if let Err(e) = saved_session {
            self.put_back_keys(id, new_keys, old_keys.as_ref(), trace_id).await;
            self.log_out_quietly(&client, &session.api, trace_id).await;
            self.fail(not_kept(format!("The login worked, but the session could not be kept: {e}."))).await;
            return;
        }
        let row = AccountRow {
            account_id: id,
            name: draft.name.clone(),
            provider: draft.provider,
            server: draft.server.clone(),
            api_version: draft.api_version.clone(),
            login_method: draft.login_method,
            log_in_by_itself: draft.log_in_by_itself,
            return_url: draft.return_url.clone(),
            client_code: client_code.clone(),
            key_kind: kind,
            algo: before.as_ref().map(|before| before.algo.clone()).unwrap_or_default(),
            unlinked_at: None,
            created_at: before.as_ref().map_or(now, |before| before.created_at),
        };
        let session_day = words::ist_date(now);
        let audits = login_audits(&LoginAudit {
            purpose,
            by,
            before: before.as_ref(),
            row: &row,
            new_keys,
            api: &session.api.api,
            segments: &session.segments,
            session_day: &session_day.to_string(),
            key_store: self.deps.keys.kind().as_str(),
        });
        let actor = if by == By::You { Actor::Operator } else { Actor::System };
        let change = Change { at: now, actor, mode: self.deps.mode, trace_id };
        let saved = match &before {
            None => records::insert_account(&self.deps.pool, &row, change, &audits).await,
            Some(before) if *before != row => records::update_account(&self.deps.pool, &row, change, &audits).await,
            Some(_) => records::audit_only(&self.deps.pool, change, &audits).await,
        };
        if let Err(e) = saved {
            tracing::error!(event = "client_account.save_failed", trace_id = %trace_id.simple(), account_id = %id, error = %e, "The login worked but the account could not be saved");
            self.put_back_session(id, old_session.as_ref(), trace_id).await;
            self.put_back_keys(id, new_keys, old_keys.as_ref(), trace_id).await;
            self.log_out_quietly(&client, &session.api, trace_id).await;
            let detail =
                format!("The login worked, but the account could not be saved: {}.", crate::platform::db::describe(&e));
            self.fail(not_kept(detail)).await;
            return;
        }

        let Some(login) = self.login.take() else { return };
        let index = index.unwrap_or_else(|| {
            self.accounts.push(Account::new(row.clone(), None));
            self.accounts.len() - 1
        });
        let segments = session.segments.clone();
        let account = &mut self.accounts[index];
        account.row = row;
        if new_keys {
            account.keys = Some(keys);
            self.key_store_problem = None;
        }
        let account = &mut self.accounts[index];
        account.keys_problem = None;
        account.session = Some(session);
        account.ended = None;
        account.check_failed = None;
        account.last_login_at = Some(now);
        account.client = Some(client);
        // the old session's reads and last check go; the margin is read at once (rule C2)
        account.reads.begin_session();
        self.start_read(index, ReadKind::Margin).await;
        let name = self.accounts[index].name().to_owned();
        self.log_account(index, "broker_login.finished", &words::login_finished(&client_code, kind.as_str()), trace_id)
            .await;
        tracing::info!(event = "broker_login.finished", trace_id = %trace_id.simple(), login_id = %login.login_id, account_id = %id, purpose = purpose.as_str(), key_kind = kind.as_str(), segments = segments.len(), "Logged in to the broker; the session is in the key store");
        let missing = words::cannot_trade(&segments);
        if !missing.is_empty() {
            let verb = if missing.len() > 1 { "are" } else { "is" };
            let detail = format!("{} {verb} not among the account’s segments", missing.join(" and "));
            self.log_account(index, "client_account.cannot_trade_segment", &detail, trace_id).await;
            tracing::warn!(event = "client_account.cannot_trade_segment", trace_id = %trace_id.simple(), account_id = %id, missing = ?missing, "The account lacks a traded F&O segment");
            self.alert_once(id, "cannot_trade", words::cannot_trade_alert(&name, &missing));
        }
        self.login_worked(index, by, now);
        if by != By::You {
            return; // `last_login` is for the dialog of a login you started
        }
        let next_login_day = self.deps.calendar.trading.next_trading_day(session_day);
        self.last_login = Some(LoginOutcome {
            login_id: login.login_id,
            account_id: Some(id),
            account_name: name,
            purpose,
            at: now,
            result: LoginResult::LoggedIn {
                client_code,
                key_kind: kind,
                session_day,
                segments: segments.iter().map(|segment| words::segment_name(segment)).collect(),
                cannot_trade: missing,
                next_login_day,
            },
        });
    }

    /// The login failed: nothing new is kept; the outcome goes to the dialog that started it. The app's own has no dialog:
    /// it tries again or stops ([`Service::app_login_failed`]).
    async fn fail(&mut self, failure: Failure) {
        let Some(login) = self.login.take() else { return };
        let trace_id = login.trace_id;
        let index = login.saved_account_id().and_then(|account_id| self.index_of(account_id));
        if let (By::App(_), Some(index)) = (login.by, index) {
            self.app_login_failed(index, failure, trace_id).await;
            return;
        }
        let name = login.draft.name.as_str().to_owned();
        self.log(login.saved_account_id(), &name, "broker_login.failed", &failure.log, trace_id).await;
        let sent = words::api_version_words(login.draft.api_version.as_ref());
        tracing::warn!(event = "broker_login.failed", trace_id = %trace_id.simple(), login_id = %login.login_id, account_id = %login.draft.account_id, purpose = login.purpose.as_str(), login_method = login.draft.login_method.as_str(), api_version = %sent, code = failure.code, status = failure.status, "The broker login failed; nothing was kept");
        self.last_login = Some(LoginOutcome {
            login_id: login.login_id,
            account_id: login.saved_account_id(),
            account_name: name,
            purpose: login.purpose,
            at: self.now(),
            result: LoginResult::Failed { code: failure.code.to_owned(), detail: failure.detail, trace_id },
        });
        if let (Purpose::LogIn, Some(index)) = (login.purpose, index) {
            self.your_login_failed(index, failure.again);
        }
    }

    /// Puts the key store's key and secret back as they were before a failed login.
    async fn put_back_keys(&mut self, account_id: Uuid, new_keys: bool, old: Option<&StoredKeys>, trace_id: Uuid) {
        if !new_keys {
            return;
        }
        let entry = keys_entry(account_id);
        let put_back = match old {
            Some(old) => self.deps.keys.save(&entry, old).await,
            None => self.deps.keys.remove(&entry).await,
        };
        if let Err(e) = put_back {
            tracing::error!(event = "client_account.key_store_restore_failed", trace_id = %trace_id.simple(), account_id = %account_id, error = %e, "Could not put the old key and secret back in the key store");
        }
    }

    /// Puts the key store's session back as it was before a failed login.
    async fn put_back_session(&mut self, account_id: Uuid, old: Option<&Session>, trace_id: Uuid) {
        let entry = session_entry(account_id);
        let put_back = match old.map(saved_session_text) {
            Some(Ok(text)) => self.deps.keys.save_text(&entry, &text).await.map_err(|e| e.to_string()),
            Some(Err(e)) => Err(e),
            None => self.deps.keys.remove(&entry).await.map_err(|e| e.to_string()),
        };
        if let Err(e) = put_back {
            tracing::error!(event = "client_account.key_store_restore_failed", trace_id = %trace_id.simple(), account_id = %account_id, error = %e, "Could not put the old session back in the key store");
        }
    }

    /// One login at a time (rule B7).
    fn no_login_under_way(&self, trace_id: Uuid) -> Result<(), Problem> {
        match &self.login {
            Some(login) => Err(Problem::new(
                409,
                "accounts.login_in_progress",
                format!(
                    "A login to {} is under way. Finish or cancel it first: one login at a time.",
                    login.draft.name
                ),
                trace_id,
            )),
            None => Ok(()),
        }
    }

    /// Rule A6: names are unique whatever their letter case, unlinked accounts included (rule A9).
    fn name_free(&self, name: &AccountName, except: Option<Uuid>, trace_id: Uuid) -> Result<(), Problem> {
        let Some(other) = self
            .accounts
            .iter()
            .find(|account| Some(account.id()) != except && account.row.name.same_as(name.as_str()))
        else {
            return Ok(());
        };
        let detail = if other.is_linked() {
            format!("{} already has this name. Names are unique, whatever their letter case.", other.name())
        } else {
            format!(
                "The unlinked account {} keeps this name: use Link again on it, or choose another name.",
                other.name()
            )
        };
        Err(Problem::new(409, "accounts.name_taken", detail, trace_id))
    }

    /// Rule A7, PICK 2: one key belongs to one account.
    fn key_free(&self, key: &Secret, except: Option<Uuid>, trace_id: Uuid) -> Result<(), Problem> {
        let Some(other) = self.accounts.iter().find(|account| {
            Some(account.id()) != except
                && account.is_linked()
                && account.keys.as_ref().is_some_and(|keys| keys.key.expose() == key.expose())
        }) else {
            return Ok(());
        };
        Err(Problem::new(
            409,
            "accounts.key_in_use",
            format!(
                "This API key belongs to {}. One key belongs to one account: the broker allows one session per key.",
                other.name()
            ),
            trace_id,
        ))
    }

    /// Rule A4: the key store must work before anything is typed into a login, so a key is never written elsewhere.
    async fn probe_key_store(&mut self, account_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        match self.deps.keys.load(&keys_entry(account_id)).await {
            Ok(_) => Ok(()),
            Err(e) => {
                self.key_store_problem = Some(e.to_string());
                Err(Problem::new(
                    503,
                    "accounts.no_key_store",
                    format!("{e}. Nothing was kept: the key and secret are never written anywhere else."),
                    trace_id,
                ))
            }
        }
    }
}

/// What a kept login's audit entries are made from.
struct LoginAudit<'a> {
    purpose: Purpose,
    by: By,
    before: Option<&'a AccountRow>,
    row: &'a AccountRow,
    new_keys: bool,
    api: &'a ApiAddress,
    segments: &'a [String],
    session_day: &'a str,
    key_store: &'a str,
}

/// The audit entries of a kept login (addendum D.3): the account added or changed, the keys saved, the login. Never a
/// key, secret or token.
fn login_audits(input: &LoginAudit<'_>) -> Vec<Audit> {
    let row = input.row;
    let (id, name) = (row.account_id, row.name.as_str());
    let mut audits = Vec::new();
    match input.before {
        None => {
            let mut details = row.describe();
            details["account_id"] = json!(id);
            audits.push(("client_account.added", details));
        }
        Some(before) if before != row => audits.push((
            "client_account.changed",
            json!({ "account_id": id, "name": name, "before": before.describe(), "after": row.describe() }),
        )),
        Some(_) => {}
    }
    if input.new_keys {
        audits.push((
            "client_account.keys_saved",
            json!({ "account_id": id, "name": name, "key_store": input.key_store }),
        ));
    }
    let mut logged_in = json!({
        "account_id": id,
        "name": name,
        "purpose": input.purpose.as_str(),
        "client_code": row.client_code,
        "key_kind": row.key_kind.as_str(),
        "api": input.api.describe(),
        "segments": input.segments,
        "session_day": input.session_day,
    });
    if let By::App(reason) = input.by {
        logged_in["by_app"] = json!(reason.as_str());
    }
    audits.push(("broker.logged_in", logged_in));
    audits
}

const KEY_WORDS: &str = "Enter the Interactive API key your broker gave you.";
const SECRET_WORDS: &str = "Enter the Interactive API secret your broker gave you.";

fn bad(trace_id: Uuid, code: &str, detail: impl Into<String>) -> Problem {
    Problem::new(400, code, detail, trace_id)
}

fn no_login(trace_id: Uuid) -> Problem {
    Problem::new(409, "accounts.no_login", "This login has already ended.", trace_id)
}

fn parse_name(text: &str, trace_id: Uuid) -> Result<AccountName, Problem> {
    AccountName::parse(text).map_err(|e| bad(trace_id, "accounts.invalid_name", e.to_string()))
}

fn parse_server(text: &str, trace_id: Uuid) -> Result<ServerAddress, Problem> {
    ServerAddress::parse(text.trim())
        .map_err(|e| bad(trace_id, "accounts.invalid_server", format!("Server address: {e}.")))
}

/// Brief ALG-13 W1: the form's "Log in with", "key_and_secret" or "broker_page".
fn parse_login_method(text: &str, trace_id: Uuid) -> Result<LoginMethod, Problem> {
    LoginMethod::parse(text.trim()).ok_or_else(|| {
        bad(
            trace_id,
            "accounts.invalid_login_method",
            "Choose how to log in: with the key and secret, or on the broker’s login page.",
        )
    })
}

/// The return URL a login keeps: for the broker's page, the one typed (rule B7). A login with the key and secret has
/// none (brief ALG-13 W5), so the typed one, from a field the form hides, is not read: an account keeps its saved one,
/// and a new account the suggested one, for a later switch to the page.
fn return_url_for(method: LoginMethod, typed: &str, saved: Option<&Url>, trace_id: Uuid) -> Result<Url, Problem> {
    match (method, saved) {
        (LoginMethod::BrokerPage, _) => parse_return_url(typed, trace_id),
        (LoginMethod::KeyAndSecret, Some(saved)) => Ok(saved.clone()),
        (LoginMethod::KeyAndSecret, None) => {
            Ok(Url::parse(SUGGESTED_RETURN_URL).expect("the suggested return URL is a full address"))
        }
    }
}

/// Brief ALG-12 V4 and V5: the typed API version, `None` when the field is empty. The words show under the field.
fn parse_api_version(text: &str, trace_id: Uuid) -> Result<Option<ApiVersion>, Problem> {
    ApiVersion::parse(text).map_err(|e| bad(trace_id, "accounts.invalid_api_version", e.to_string()))
}

fn typed_keys(key: &Secret, secret: &Secret, trace_id: Uuid) -> Result<StoredKeys, Problem> {
    let key = checked(key).ok_or_else(|| bad(trace_id, "accounts.invalid_key", KEY_WORDS))?;
    let secret = checked(secret).ok_or_else(|| bad(trace_id, "accounts.invalid_secret", SECRET_WORDS))?;
    Ok(StoredKeys { key, secret })
}

/// A typed key or secret without the spaces around it: 1 to 200 characters, no control characters.
fn checked(text: &Secret) -> Option<Secret> {
    let text = text.expose().trim();
    let fine = !text.is_empty() && text.chars().count() <= MAX_KEY_CHARS && !text.chars().any(char::is_control);
    fine.then(|| Secret::new(text))
}

/// Rule B7: the return URL registered with the key, or the suggested one. Any address works, since the login window
/// stops at it before it loads; it must be a full http or https address.
fn parse_return_url(text: &str, trace_id: Uuid) -> Result<Url, Problem> {
    let text = text.trim();
    let invalid = || {
        bad(
            trace_id,
            "accounts.invalid_return_url",
            "Return URL: enter the full address registered with the key, starting with https://, or keep the \
             suggested one.",
        )
    };
    let length = text.chars().count();
    if !(8..=MAX_RETURN_URL_CHARS).contains(&length) {
        return Err(invalid());
    }
    let url = Url::parse(text).map_err(|_| invalid())?;
    let plain = matches!(url.scheme(), "https" | "http");
    if !plain || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

fn not_kept(detail: String) -> Failure {
    Failure {
        status: 503,
        code: "accounts.not_saved",
        log: detail.clone(),
        detail: format!("{detail} Nothing was kept."),
        again: Again::MayPass("The login worked, but it could not be kept on this computer".to_owned()),
    }
}

fn no_client(name: &str) -> Failure {
    Failure {
        status: 503,
        code: "accounts.no_client",
        detail: "The broker’s answer named no client code. Nothing was kept.".to_owned(),
        log: format!("the login answer for {name} named no client code"),
        again: Again::MayPass("The broker’s answer named no client code".to_owned()),
    }
}

fn no_dealer_clients() -> Failure {
    Failure {
        status: 409,
        code: "accounts.no_clients",
        detail: "The dealer key’s login lists no clients, so there is no client to trade for. Nothing was kept."
            .to_owned(),
        log: "a dealer key with no clients in its list".to_owned(),
        again: refused_by_app("the dealer key’s login lists no clients".to_owned()),
    }
}

fn other_client(name: &str, code: &str, saved: &str) -> Failure {
    Failure {
        status: 409,
        code: "accounts.other_client",
        detail: format!(
            "This key logs in as client {code}, but {name} trades for client {saved}. Nothing was changed: add client \
             {code} as a new account instead."
        ),
        log: format!("the key logs in as client {code}, not {saved}"),
        again: refused_by_app(format!("the key logs in as client {code}, not {saved}")),
    }
}

fn dealer_without(name: &str, saved: &str) -> Failure {
    Failure {
        status: 409,
        code: "accounts.other_client",
        detail: format!(
            "This dealer key’s clients do not include {saved}, the client {name} trades for. Nothing was changed."
        ),
        log: format!("the dealer key's clients do not include {saved}"),
        again: refused_by_app(format!("the dealer key’s clients do not include {saved}")),
    }
}

/// J6: the login worked at the broker, but not for the account's client.
fn refused_by_app(reason: String) -> Again {
    Again::Refused(Refusal { by_broker: false, reason, advice: CHECK_KEYS, in_edit: true })
}

/// J6: the broker refused the login, with its words and what to check.
fn refused_by_broker(description: &str, step: Step<'_>) -> Again {
    let (advice, in_edit) = match step {
        Step::HostLookup(_) => (CHECK_SERVER, true),
        Step::Session if mentions_ip(description) => (CHECK_IP, false),
        Step::Session => (CHECK_KEYS, true),
    };
    Again::Refused(Refusal { by_broker: true, reason: description.to_owned(), advice, in_edit })
}

/// Brief ALG-25 J5 and J6: whether a failed call may work when it is made again, and why it failed.
fn call_again(error: &XtsError, step: Step<'_>) -> Again {
    let cause = match error {
        XtsError::SessionEnded { description, .. } => return refused_by_broker(description, step),
        XtsError::Refused { description, .. } if error.is_for_good() => return refused_by_broker(description, step),
        XtsError::Timeout { .. } => words::NO_ANSWER,
        XtsError::TooManyRequests => "The broker answers “too many requests”",
        // the broker's own code for it; a web page with HTTP 404 has none
        XtsError::Refused { code, .. } if error.is_too_soon() && !code.is_empty() => {
            "The broker answers “too many requests”"
        }
        XtsError::Refused { .. } => "The broker’s server has an error",
        XtsError::Unreachable(_) => "The broker cannot be reached",
        XtsError::BadAnswer(_) => "The broker’s answer could not be read",
    };
    Again::MayPass(cause.to_owned())
}

/// A broker call that failed, in the dialog's and the session log's words (edge cases of the brief). A host lookup's
/// log words name the API version it sent (brief ALG-12 V7).
fn broker_failure(error: &XtsError, step: Step<'_>) -> Failure {
    let what = match step {
        Step::HostLookup(version) => format!("host lookup with {}", words::api_version_words(version)),
        Step::Session => "session login".to_owned(),
    };
    let again = call_again(error, step);
    match error {
        XtsError::Refused { status, code, description } if *status < 500 => {
            refused(code, description, step, &what, again)
        }
        XtsError::SessionEnded { code, description } => refused(code, description, step, &what, again),
        XtsError::TooManyRequests => Failure {
            status: 503,
            code: "accounts.too_many_requests",
            detail: "The broker answered “too many requests”. Try again in a minute. Nothing was kept.".to_owned(),
            log: format!("{what}: the broker answered “too many requests”"),
            again,
        },
        XtsError::BadAnswer(problem) => Failure {
            status: 503,
            code: "accounts.bad_answer",
            detail: format!("The broker’s answer could not be read: {problem}. Nothing was kept."),
            log: format!("{what}: {problem}"),
            again,
        },
        other => Failure {
            status: 503,
            code: "accounts.unreachable",
            detail: format!(
                "Could not reach the broker: {other}. Check the server address and the internet connection. Nothing \
                 was kept."
            ),
            log: format!("{what}: {other}"),
            again,
        },
    }
}

/// What to check after a refused login, as the alert and the screens say it (brief ALG-25 J6).
const CHECK_KEYS: &str = "Check the key and secret";
/// Brief ALG-12 V7: the host lookup sends the server's address and the API version, never the key or secret.
const CHECK_SERVER: &str = "Check the server address and the API version";
const CHECK_IP: &str = "Check that this PC’s public IP is the static IP registered with the key";

fn refused(code: &str, description: &str, step: Step<'_>, what: &str, again: Again) -> Failure {
    let (problem_code, hint) = match step {
        Step::HostLookup(_) => ("accounts.host_lookup_refused", CHECK_SERVER),
        Step::Session if mentions_ip(description) => ("accounts.login_refused", CHECK_IP),
        Step::Session => (
            "accounts.login_refused",
            "Check that these are the Interactive API key and secret, not the Market Data ones",
        ),
    };
    // what may pass is no refusal in the session log (brief ALG-25 J5): "too many requests" comes in this form too
    let log = match &again {
        Again::MayPass(_) if code.is_empty() => format!("{what}: “{description}”"),
        Again::MayPass(_) => format!("{what}: “{description}” ({code})"),
        Again::Refused(_) => format!("the broker refused the {what}: “{description}” ({code})"),
    };
    Failure {
        status: 401,
        code: problem_code,
        detail: format!("Login refused. The broker said: “{description}”. Nothing was kept. {hint}."),
        log,
        again,
    }
}

/// Whether the broker's words are about the PC's IP address (rule B1a: the key works only from its registered IP).
fn mentions_ip(words: &str) -> bool {
    words
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word.to_ascii_lowercase().as_str(), "ip" | "ips" | "whitelist" | "whitelisted"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b7_the_return_url_must_be_a_full_web_address() {
        let trace_id = Uuid::nil();
        assert!(parse_return_url("https://broker-login.invalid/return", trace_id).is_ok());
        assert!(
            parse_return_url("https://developers.symphonyfintech.in/1interactive/testapi#!/logIn", trace_id).is_ok()
        );
        assert!(parse_return_url("http://127.0.0.1:5000/return", trace_id).is_ok());
        for refused in ["", "broker-login.invalid/return", "ftp://broker.invalid/x", "https://user:pw@broker.invalid/r"]
        {
            assert!(parse_return_url(refused, trace_id).is_err(), "{refused}");
        }
    }

    #[test]
    fn a6_keys_lose_the_spaces_around_them_and_cannot_be_empty() {
        assert_eq!(checked(&Secret::new("  abc123 ")).map(|key| key.expose().to_owned()), Some("abc123".to_owned()));
        assert!(checked(&Secret::new("   ")).is_none());
        assert!(checked(&Secret::new("a\tb")).is_none());
        assert!(checked(&Secret::new("k".repeat(201))).is_none());
    }

    #[test]
    fn edge_a_refused_session_login_suggests_the_ip_or_the_interactive_keys() {
        let ip = broker_failure(
            &XtsError::Refused {
                status: 400,
                code: "e-ip".to_owned(),
                description: "Request from unregistered IP".to_owned(),
            },
            Step::Session,
        );
        assert!(
            ip.detail.ends_with("Check that this PC’s public IP is the static IP registered with the key."),
            "{}",
            ip.detail
        );
        let keys = broker_failure(
            &XtsError::Refused {
                status: 400,
                code: "e-user".to_owned(),
                description: "Invalid appKey or secretKey".to_owned(),
            },
            Step::Session,
        );
        assert!(
            keys.detail.starts_with("Login refused. The broker said: “Invalid appKey or secretKey”. Nothing was kept.")
        );
        assert!(keys.detail.ends_with("not the Market Data ones."));
        assert!(!mentions_ip("Invalid description of the zip"));
    }

    #[test]
    fn v7_a_refused_host_lookup_says_to_check_the_server_and_the_api_version() {
        let version = ApiVersion::parse("interactive_1.0.2").unwrap();
        let refusal = XtsError::Refused {
            status: 400,
            code: "e-hostlookup-0002".to_owned(),
            description: "HostLookUp failed, Specified interactive_1.0.2 not found".to_owned(),
        };
        let failure = broker_failure(&refusal, Step::HostLookup(version.as_ref()));
        assert_eq!(failure.code, "accounts.host_lookup_refused");
        assert_eq!(failure.status, 401);
        assert_eq!(
            failure.detail,
            "Login refused. The broker said: “HostLookUp failed, Specified interactive_1.0.2 not found”. Nothing was \
             kept. Check the server address and the API version."
        );
        assert_eq!(
            failure.log,
            "the broker refused the host lookup with API version interactive_1.0.2: “HostLookUp failed, Specified \
             interactive_1.0.2 not found” (e-hostlookup-0002)"
        );
        let unreachable = broker_failure(&XtsError::TooManyRequests, Step::HostLookup(None));
        assert_eq!(unreachable.log, "host lookup with no API version: the broker answered “too many requests”");
    }

    #[test]
    fn j5_j6_what_may_pass_is_tried_again_and_a_refusal_is_not() {
        let answer = |status: u16, code: &str| XtsError::Refused {
            status,
            code: code.to_owned(),
            description: "words".to_owned(),
        };
        let too_many = "The broker answers “too many requests”";
        let may_pass = [
            (XtsError::Timeout { secs: 15 }, words::NO_ANSWER),
            (XtsError::TooManyRequests, too_many),
            (answer(429, "e-apirl-0004"), too_many),
            (answer(400, "e-apirl-0004"), too_many),
            (answer(500, "e-server-0001"), "The broker’s server has an error"),
            (answer(503, ""), "The broker’s server has an error"),
            (answer(404, ""), "The broker’s server has an error"),
            (XtsError::Unreachable("connection refused".to_owned()), "The broker cannot be reached"),
            (XtsError::BadAnswer("not JSON".to_owned()), "The broker’s answer could not be read"),
        ];
        for (error, cause) in may_pass {
            let Again::MayPass(said) = call_again(&error, Step::Session) else { panic!("{error:?} is refused") };
            assert_eq!(said, cause, "{error:?}");
            let log = broker_failure(&error, Step::Session).log;
            assert!(log.starts_with("session login: ") && !log.contains("refused the"), "no refusal in the log: {log}");
        }
        let refused = |error: &XtsError, step: Step<'_>| match call_again(error, step) {
            Again::Refused(refusal) => (refusal.by_broker, refusal.reason, refusal.advice, refusal.in_edit),
            Again::MayPass(cause) => panic!("{error:?} is tried again: {cause}"),
        };
        let words = "words".to_owned();
        let keys = answer(400, "e-user-0001");
        assert_eq!(refused(&keys, Step::Session), (true, words.clone(), CHECK_KEYS, true));
        assert_eq!(refused(&keys, Step::HostLookup(None)), (true, words.clone(), CHECK_SERVER, true));
        let ended = XtsError::SessionEnded { code: "e-session-0007".to_owned(), description: words.clone() };
        assert_eq!(refused(&ended, Step::Session), (true, words, CHECK_KEYS, true));
        let ip = XtsError::Refused { status: 400, code: "e-ip".to_owned(), description: "unregistered IP".to_owned() };
        assert_eq!(refused(&ip, Step::Session), (true, "unregistered IP".to_owned(), CHECK_IP, false));
    }

    #[test]
    fn w1_the_way_to_log_in_is_one_of_the_two_choices() {
        assert_eq!(parse_login_method("key_and_secret", Uuid::nil()).unwrap(), LoginMethod::KeyAndSecret);
        assert_eq!(parse_login_method(" broker_page ", Uuid::nil()).unwrap(), LoginMethod::BrokerPage);
        for refused in ["", "oauth", "Key and secret"] {
            let problem = parse_login_method(refused, Uuid::nil()).unwrap_err();
            assert_eq!(problem.code, "accounts.invalid_login_method", "{refused}");
        }
    }

    #[test]
    fn w5_a_key_and_secret_login_does_not_read_the_hidden_return_url() {
        let trace_id = Uuid::nil();
        let saved = Url::parse("https://saved.invalid/return").unwrap();
        let key = LoginMethod::KeyAndSecret;
        assert_eq!(return_url_for(key, "not an address", Some(&saved), trace_id).unwrap(), saved);
        assert_eq!(return_url_for(key, "", None, trace_id).unwrap().as_str(), SUGGESTED_RETURN_URL);
        let page = LoginMethod::BrokerPage;
        assert_eq!(
            return_url_for(page, "https://typed.invalid/r", Some(&saved), trace_id).unwrap().as_str(),
            "https://typed.invalid/r"
        );
        let refused = return_url_for(page, "not an address", Some(&saved), trace_id).unwrap_err();
        assert_eq!(refused.code, "accounts.invalid_return_url", "the page's return URL is checked as before (B7)");
    }

    #[test]
    fn v5_an_api_version_with_other_characters_is_refused_under_its_field() {
        assert_eq!(
            parse_api_version(" interactive_1.0.1 ", Uuid::nil()).unwrap().unwrap().as_str(),
            "interactive_1.0.1"
        );
        assert_eq!(parse_api_version("", Uuid::nil()).unwrap(), None);
        let problem = parse_api_version("interactive 1.0.1", Uuid::nil()).unwrap_err();
        assert_eq!(problem.code, "accounts.invalid_api_version");
        assert_eq!(
            problem.detail,
            "Use only letters, digits, dots, underscores and hyphens, such as interactive_1.0.1."
        );
    }
}
