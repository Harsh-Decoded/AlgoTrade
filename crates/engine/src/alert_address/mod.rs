//! The alert address on the owner's own domain (brief ALG-7 part 7b, rules F1-F10; decision 0030): TradingView posts
//! to https://<domain>/hooks/tradingview on public port 443, which the router forwards to the port on this PC. This
//! service keeps the address and the allowed senders, runs the internet listener, gets the certificate from Let's
//! Encrypt when the owner asks (rule F4), renews it on time (rule F8) and says how the address stands (rules F7, H1).
//!
//! The certificate's private key and the Let's Encrypt account key stay in the key store (rule F8). The address, the
//! account, every certificate and every try are records that are never deleted (rule G3); setting changes and every
//! certificate got are audited (rule F10). Nothing here trades (rule G1).

pub mod acme;
pub mod checks;
mod problems;
pub mod records;
pub mod view;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use instant_acme::AccountCredentials;
use jiff::{SignedDuration, Timestamp};
use rustls::ClientConfig;
use rustls::sign::CertifiedKey;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{Mutex, Notify, watch};
use tokio::task::{AbortHandle, JoinHandle};
use uuid::Uuid;

use domain::alert_address::{
    AlertDomain, InternetPort, MAX_SENDERS, SenderList, next_renewal_try, renewal_alert_due, suggested_port,
};

use self::acme::{Acme, AcmeError, FAILED_CHECKS_PER_HOUR, Issued, certified_key};
use self::checks::{DnsCheck, Lookup};
use self::problems::{
    busy, invalid, key_store_problem, no_certificate, not_agreed, not_listening, not_saved, save_failed,
    too_many_checks, unavailable,
};
use self::records::{
    AccountRecord, AddressRow, AttemptEnd, AttemptKind, AttemptOutcome, AttemptRecord, CertificateRecord,
    account_key_entry, certificate_key_entry,
};
use self::view::{AddressEvent, AlertAddressStatus, AlertAddressView, Getting, InUse, StatusInput};
use crate::audit::{Actor, Change};
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus, NoticeLink};
use crate::instruments::calendar::Calendar;
use crate::market_data::words::day_date;
use crate::platform::config::{Secret, TradingMode};
use crate::platform::db;
use crate::platform::keystore::KeyStore;
use crate::problem::Problem;
use crate::signals::internet::{self, Gate, InternetListener};
use crate::signals::receiver::ReceiverState;
use crate::strategies::Strategies;

/// How often the status is worked out again (a quiet row, the time of day), as the health checks.
const STATUS_EVERY: Duration = crate::health::RECHECK_INTERVAL;
/// Rule F8: how often Let's Encrypt's renewal window is asked again when it names no time.
const WINDOW_ASK_EVERY: SignedDuration = SignedDuration::from_hours(6);
/// The shortest wait before asking for the renewal window again, whatever Let's Encrypt says.
const WINDOW_ASK_AT_LEAST: SignedDuration = SignedDuration::from_hours(1);
/// Rule F4: the window in which Let's Encrypt counts failed checks.
const CHECK_LIMIT_WINDOW: SignedDuration = SignedDuration::from_hours(1);
/// The tries kept in memory for the status (newest first).
const RECENT_ATTEMPTS: i64 = 50;
/// A key store entry that is never written: reading it shows whether the key store answers.
const PROBE_ENTRY: &str = "probe";
/// The TradingView alerts page, for the alerts' buttons.
const PAGE: &str = "/tradingview";
/// Let's Encrypt's documents, for the Subscriber Agreement link before the directory has been read.
const LETS_ENCRYPT_REPOSITORY: &str = "https://letsencrypt.org/repository/";

/// What the alert address service needs.
#[derive(Debug, Clone)]
pub struct AlertAddressDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub calendar: Arc<Calendar>,
    /// The alert address's key store ("<product> Alert address").
    pub keys: KeyStore,
    pub bus: EventBus,
    pub mode: TradingMode,
    /// This app's HTTPS settings, for Let's Encrypt; why not, when the system's certificates cannot be used.
    pub tls: Result<Arc<ClientConfig>, String>,
    /// The certificate authority's directory (`alert_address.acme_directory`).
    pub acme_directory: String,
    /// The receiver's route and intake: the internet listener answers through them.
    pub receiver: ReceiverState,
    /// The receiver on this PC (rule F6): the alert address may not take its port.
    pub local_receiver: SocketAddr,
    /// For the quiet alert rows of the light (rule H1).
    pub strategies: Strategies,
    pub lookup: Lookup,
}

/// The handle the engine keeps. Cheap to clone; every clone is the same service.
#[derive(Debug, Clone)]
pub struct AlertAddress {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    deps: AlertAddressDeps,
    gate: Arc<Gate>,
    /// One change at a time; what the service knows. Never held across a call to Let's Encrypt.
    state: Mutex<State>,
    status: watch::Sender<AlertAddressStatus>,
    /// Something changed: the status is worked out and published again (also when only the Setup tab changed).
    changed: AtomicBool,
    wake_status: Notify,
    wake_renewal: Notify,
    stopping: watch::Sender<bool>,
    tasks: std::sync::Mutex<Vec<JoinHandle<()>>>,
}

#[derive(Debug)]
struct State {
    address: AddressRow,
    /// Taken at stop, so the decision queue can close once the listener has stopped.
    receiver: Option<ReceiverState>,
    listener: Option<InternetListener>,
    /// Why the internet listener is not listening, while it is not.
    listen_problem: Option<String>,
    account: Option<AccountKey>,
    /// The newest certificate for the saved domain.
    certificate: Option<Certificate>,
    /// The tries for the saved domain, newest first.
    attempts: Vec<AttemptRecord>,
    getting: Option<Running>,
    dns: Option<DnsCheck>,
    /// Rule F8: the last renewal alert (one a day).
    last_renewal_alert: Option<Timestamp>,
    /// When Let's Encrypt's renewal window is asked next.
    window_ask_at: Option<Timestamp>,
    latest: Option<AddressEvent>,
}

/// The Let's Encrypt account and its key (instant-acme's credentials, from the key store).
#[derive(Debug, Clone)]
struct AccountKey {
    record: AccountRecord,
    credentials: Secret,
}

#[derive(Debug)]
struct Certificate {
    record: CertificateRecord,
    /// The certificate with its private key, or why its key cannot be used.
    key: Result<Arc<CertifiedKey>, String>,
}

/// A try running in its own task.
#[derive(Debug)]
struct Running {
    attempt: AttemptRecord,
    abort: AbortHandle,
}

/// What one try needs; taken from the state when it starts, so the state is not held while Let's Encrypt is asked.
#[derive(Debug)]
struct Job {
    attempt: AttemptRecord,
    domain: AlertDomain,
    account: Option<AccountKey>,
    /// The chain of the certificate it replaces (rule F8), for renewals.
    replaces: Option<(Uuid, String)>,
    actor: Actor,
}

/// Why a try got no certificate.
#[derive(Debug)]
enum Failure {
    Acme(AcmeError),
    /// The certificate or the account could not be kept (key store or database).
    Keep(String),
}

impl Failure {
    fn words(&self) -> String {
        match self {
            Failure::Acme(e) => e.to_string(),
            Failure::Keep(text) => text.clone(),
        }
    }

    fn is_check_failure(&self) -> bool {
        matches!(self, Failure::Acme(e) if e.is_check_failure())
    }
}

impl From<AcmeError> for Failure {
    fn from(e: AcmeError) -> Self {
        Failure::Acme(e)
    }
}

/// Steps 1 and 2: the alert domain and the port on this PC.
#[derive(Debug, Clone, Deserialize)]
pub struct AddressForm {
    pub domain: String,
    pub port: i64,
}

/// Rule F5: the allowed senders, in the order shown.
#[derive(Debug, Clone, Deserialize)]
pub struct SendersForm {
    pub senders: Vec<String>,
}

/// Step 5: Get certificate, with the Subscriber Agreement box (needed only before the account exists).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct CertificateForm {
    pub agreed: bool,
}

impl AlertAddress {
    /// Starts the service: marks tries the app could not finish, reads the address, the account and the certificate
    /// in use, and listens on the saved port. Fails only when the database cannot be read.
    pub async fn start(deps: AlertAddressDeps) -> Result<Self, sqlx::Error> {
        let pool = deps.pool.clone();
        let now = deps.clock.now();
        let interrupted = records::interrupt_open_attempts(&pool, now).await?;
        if interrupted > 0 {
            tracing::warn!(
                event = "certificate.interrupted",
                tries = interrupted,
                "Certificate tries the app could not finish were marked interrupted"
            );
        }
        let address = records::ensure_address(&pool, now).await?;
        let gate = Arc::new(Gate::new(address.senders.clone()));
        gate.set_domain(address.domain.as_ref().map(ToString::to_string));
        let state = State {
            address,
            receiver: Some(deps.receiver.clone()),
            listener: None,
            listen_problem: None,
            account: None,
            certificate: None,
            attempts: Vec::new(),
            getting: None,
            dns: None,
            last_renewal_alert: None,
            window_ask_at: None,
            latest: None,
        };
        let first = view::status(&StatusInput {
            now,
            address: &state.address,
            local_receiver: deps.local_receiver,
            listen_problem: None,
            certificate: None,
            getting: None,
            attempts: &[],
            next_renewal: None,
            last_message: None,
            quiet: &[],
            latest: None,
        });
        let (status, _) = watch::channel(first);
        let (stopping, _) = watch::channel(false);
        let service = Self {
            inner: Arc::new(Inner {
                deps,
                gate,
                state: Mutex::new(state),
                status,
                changed: AtomicBool::new(true),
                wake_status: Notify::new(),
                wake_renewal: Notify::new(),
                stopping,
                tasks: std::sync::Mutex::new(Vec::new()),
            }),
        };
        {
            let mut state = service.inner.state.lock().await;
            state.account = service.load_account().await?;
            service.load_domain(&mut state).await?;
            if let Some(port) = state.address.port {
                service.listen(&mut state, port).await;
            }
        }
        service.check_domain_later();
        service.publish_status().await;
        let status_task = tokio::spawn(service.clone().status_loop());
        let renewal_task = tokio::spawn(service.clone().renewal_loop());
        service.tasks().extend([status_task, renewal_task]);
        Ok(service)
    }

    fn deps(&self) -> &AlertAddressDeps {
        &self.inner.deps
    }

    fn now(&self) -> Timestamp {
        self.deps().clock.now()
    }

    fn tasks(&self) -> std::sync::MutexGuard<'_, Vec<JoinHandle<()>>> {
        self.inner.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, actor: Actor, trace_id: Uuid) -> Change {
        Change { at: self.now(), actor, mode: self.deps().mode, trace_id }
    }

    /// The status last worked out, for the window's first paint.
    pub fn status(&self) -> AlertAddressStatus {
        self.inner.status.borrow().clone()
    }

    /// Something changed: the status and the Setup tab are read again.
    fn touch(&self) {
        self.inner.changed.store(true, Ordering::Release);
        self.inner.wake_status.notify_one();
        self.inner.wake_renewal.notify_one();
    }

    /// The account at the configured certificate authority, with its key from the key store; `None` when there is
    /// none or its key is gone (a new one is then made after the owner agrees again).
    async fn load_account(&self) -> Result<Option<AccountKey>, sqlx::Error> {
        let Some(record) = records::account_for(&self.deps().pool, &self.deps().acme_directory).await? else {
            return Ok(None);
        };
        match self.deps().keys.load_text(&account_key_entry(record.acme_account_id)).await {
            Ok(Some(credentials)) => Ok(Some(AccountKey { record, credentials })),
            Ok(None) => {
                tracing::warn!(event = "certificate.account_key_missing", acme_account_id = %record.acme_account_id, "The Let's Encrypt account key is not in the key store; a new account is made after the owner agrees again");
                Ok(None)
            }
            Err(e) => {
                tracing::warn!(event = "certificate.key_store_unavailable", error = %e, "The key store cannot be read for the Let's Encrypt account key");
                Ok(None)
            }
        }
    }

    /// Reads what belongs to the saved domain: its newest certificate (with its key, which then goes to the listener)
    /// and its tries.
    async fn load_domain(&self, state: &mut State) -> Result<(), sqlx::Error> {
        state.certificate = None;
        state.attempts = Vec::new();
        state.window_ask_at = None;
        self.inner.gate.set_domain(state.address.domain.as_ref().map(ToString::to_string));
        let Some(domain) = state.address.domain.clone() else {
            return Ok(());
        };
        let pool = &self.deps().pool;
        state.attempts = records::latest_attempts(pool, domain.as_str(), RECENT_ATTEMPTS).await?;
        let Some(record) = records::newest_certificate(pool, domain.as_str()).await? else {
            return Ok(());
        };
        let key = match self.deps().keys.load_text(&certificate_key_entry(record.certificate_id)).await {
            Ok(Some(key_pem)) => certified_key(&record.chain_pem, &key_pem).map_err(|e| e.to_string()),
            Ok(None) => Err("its private key is not in the key store".to_owned()),
            Err(e) => Err(format!("the key store cannot be read ({e})")),
        };
        match &key {
            Ok(key) => self.use_certificate(Some(Arc::clone(key)), record.certificate_id),
            Err(problem) => {
                tracing::warn!(event = "certificate.key_unavailable", certificate_id = %record.certificate_id, problem = %problem, "The certificate in use cannot be used");
            }
        }
        state.certificate = Some(Certificate { record, key });
        Ok(())
    }

    fn use_certificate(&self, key: Option<Arc<CertifiedKey>>, certificate_id: Uuid) {
        if let Err(e) = self.inner.gate.set_certificate(key) {
            tracing::error!(event = "certificate.unusable", certificate_id = %certificate_id, error = %e, "The listener cannot use the certificate");
        }
    }

    /// Takes the port and starts listening; a port that cannot be taken is kept as the reason the address does not
    /// work.
    async fn listen(&self, state: &mut State, port: u16) {
        match internet::bind(port).await {
            Ok(listener) => self.serve(state, listener),
            Err(e) => {
                tracing::warn!(event = "receiver.internet_bind_failed", port, error = %e, "Cannot listen on the alert address's port");
                state.listen_problem = Some(e.to_string());
            }
        }
    }

    fn serve(&self, state: &mut State, listener: tokio::net::TcpListener) {
        let Some(receiver) = state.receiver.clone() else {
            return;
        };
        match InternetListener::serve(listener, Arc::clone(&self.inner.gate), receiver) {
            Ok(running) => {
                state.listener = Some(running);
                state.listen_problem = None;
            }
            Err(e) => state.listen_problem = Some(format!("Cannot listen: {e}.")),
        }
    }

    /// Step 1: looks the saved domain up, in the background.
    fn check_domain_later(&self) {
        let service = self.clone();
        let task = tokio::spawn(async move {
            let domain = service.inner.state.lock().await.address.domain.clone();
            let Some(domain) = domain else {
                return;
            };
            let check = checks::check_domain(&service.deps().lookup, &domain, service.now()).await;
            let mut state = service.inner.state.lock().await;
            if state.address.domain.as_ref() == Some(&domain) {
                state.dns = Some(check);
                drop(state);
                service.touch();
            }
        });
        let mut tasks = self.tasks();
        tasks.retain(|task| !task.is_finished());
        tasks.push(task);
    }

    /// The status as it is now: reads the quiet rows and the last message from outside, then the state.
    async fn current_status(&self) -> AlertAddressStatus {
        let quiet = match self.deps().strategies.quiet_rows().await {
            Ok(quiet) => Some(quiet),
            Err(e) => {
                tracing::debug!(event = "alert_address.status_read_failed", error = %e, "Could not read the quiet rows");
                None
            }
        };
        let last = records::outside_messages(&self.deps().pool).await.map(|(_, last)| last).ok();
        let previous = self.inner.status.borrow().clone();
        let quiet = quiet.unwrap_or(previous.quiet);
        let state = self.inner.state.lock().await;
        let last = match last {
            Some(last) => last,
            // The database is not reachable: keep the last message last known.
            None => previous.last_message.map(|message| records::OutsideMessage {
                received_at: message.at,
                strategy: message.strategy,
                instrument: message.instrument,
                handled_us: message.handled_us,
            }),
        };
        self.status_of(&state, last.as_ref(), &quiet)
    }

    fn status_of(
        &self,
        state: &State,
        last: Option<&records::OutsideMessage>,
        quiet: &[crate::strategies::view::QuietRow],
    ) -> AlertAddressStatus {
        let certificate = state.certificate.as_ref().map(|certificate| InUse {
            record: &certificate.record,
            key_problem: certificate.key.as_ref().err().map(String::as_str),
        });
        view::status(&StatusInput {
            now: self.now(),
            address: &state.address,
            local_receiver: self.deps().local_receiver,
            listen_problem: state.listen_problem.as_deref(),
            certificate,
            getting: state
                .getting
                .as_ref()
                .map(|running| Getting { kind: running.attempt.kind, since: running.attempt.started_at }),
            attempts: &state.attempts,
            next_renewal: renewal_due(state).filter(|_| last_renewal_failure(state).is_some()),
            last_message: last,
            quiet,
            latest: state.latest.as_ref(),
        })
    }

    /// Works the status out and publishes it when it changed (or when something else on the Setup tab did).
    async fn publish_status(&self) {
        let status = self.current_status().await;
        let changed = self.inner.changed.swap(false, Ordering::AcqRel);
        let differs = self.inner.status.send_if_modified(|current| {
            if *current == status {
                return false;
            }
            *current = status.clone();
            true
        });
        if differs || changed {
            self.deps().bus.publish(EngineEvent::AlertAddress { status: Box::new(status) });
        }
    }

    async fn status_loop(self) {
        let mut stopping = self.inner.stopping.subscribe();
        loop {
            tokio::select! {
                _ = stopping.wait_for(|stop| *stop) => break,
                () = tokio::time::sleep(STATUS_EVERY) => {}
                () = self.inner.wake_status.notified() => {}
            }
            self.publish_status().await;
        }
    }

    /// Rule F8: renews when a third of the certificate's life is left (or when Let's Encrypt's window asks), retries
    /// every 6 hours after a failure, and asks Let's Encrypt's renewal window every few hours.
    async fn renewal_loop(self) {
        let mut stopping = self.inner.stopping.subscribe();
        loop {
            let next = {
                let state = self.inner.state.lock().await;
                next_step(&state, self.now())
            };
            let clock = Arc::clone(&self.deps().clock);
            let sleep = async {
                match next {
                    Some((at, _)) => clock.sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = stopping.wait_for(|stop| *stop) => break,
                () = self.inner.wake_renewal.notified() => continue,
                () = sleep => {}
            }
            match next.map(|(_, step)| step) {
                Some(Step::Renew) => self.renew_by_timer().await,
                Some(Step::AskWindow) => self.ask_window().await,
                None => {}
            }
        }
    }

    /// The Setup tab.
    pub async fn view(&self) -> Result<AlertAddressView, Problem> {
        let pool = &self.deps().pool;
        let now = self.now();
        let (first, last) = records::outside_messages(pool).await.map_err(|e| unavailable(&e))?;
        let from_senders = records::last_from_outside(pool).await.map_err(|e| unavailable(&e))?;
        let quiet = self.deps().strategies.quiet_rows().await.map_err(|e| unavailable(&e))?;
        let state = self.inner.state.lock().await;
        let failed = match &state.address.domain {
            Some(domain) => records::failed_checks_since(pool, domain.as_str(), now - CHECK_LIMIT_WINDOW)
                .await
                .map_err(|e| unavailable(&e))?,
            None => Vec::new(),
        };
        let status = self.status_of(&state, last.as_ref(), &quiet);
        let account = state.account.as_ref().map(|account| &account.record);
        let proved_at = match (&state.address.domain, state.address.port) {
            (Some(domain), Some(port)) => view::proved_at(&state.attempts, domain.as_str(), port),
            _ => None,
        };
        let checks_free_at = (failed.len() >= limit()).then(|| failed[0] + CHECK_LIMIT_WINDOW);
        Ok(AlertAddressView {
            status,
            local_port: self.deps().local_receiver.port(),
            suggested_port: suggested_port(self.deps().local_receiver.port()),
            dns: state.dns.clone(),
            lan_address: checks::lan_address(),
            listening_since: state.listener.as_ref().map(|listener| listener.since),
            proved_at,
            failed_checks: failed.len(),
            checks_free_at,
            agreed: account
                .map(|account| view::Agreement { at: account.agreed_at, terms_url: account.terms_url.clone() }),
            terms_url: account
                .and_then(|account| account.terms_url.clone())
                .unwrap_or_else(|| LETS_ENCRYPT_REPOSITORY.to_owned()),
            senders: view::senders(&state.address, &from_senders),
            senders_are_tradingview: state.address.senders.is_tradingview(),
            tradingview_senders: view::tradingview_senders(),
            max_senders: MAX_SENDERS,
            dropped_today: self.inner.gate.dropped_today(now),
            first_message: first.as_ref().map(view::MessageBrief::from),
            market_open: self.deps().calendar.trading.moment(now).is_market_open(),
            next_open: self.deps().calendar.trading.next_open(now),
            key_store: self.deps().keys.kind().as_str(),
        })
    }

    /// The Subscriber Agreement to link to in step 5: the account's, else Let's Encrypt's documents.
    pub async fn terms_url(&self) -> String {
        let state = self.inner.state.lock().await;
        state
            .account
            .as_ref()
            .and_then(|account| account.record.terms_url.clone())
            .unwrap_or_else(|| LETS_ENCRYPT_REPOSITORY.to_owned())
    }

    /// Steps 1 and 2 (rules F1, F3, F10): saves the domain and the port on this PC. A new port is taken before
    /// anything is saved, so a port in use is refused and the address stays as it was.
    pub async fn save_address(&self, form: AddressForm) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let domain = AlertDomain::parse(&form.domain)
            .map_err(|e| invalid(trace_id, "alert_address.invalid_domain", e.to_string()))?;
        let port = InternetPort::parse(form.port, self.deps().local_receiver.port())
            .map_err(|e| invalid(trace_id, "alert_address.invalid_port", e.to_string()))?
            .get();
        let mut state = self.inner.state.lock().await;
        if state.getting.is_some() {
            return Err(busy(trace_id));
        }
        let before = (state.address.domain.clone(), state.address.port);
        if before == (Some(domain.clone()), Some(port)) {
            return Ok(());
        }
        // A new port (or the saved one, when it could not be taken before) is taken while the old one still listens.
        let new_listener = if before.1 != Some(port) || state.listener.is_none() {
            match internet::bind(port).await {
                Ok(listener) => Some(listener),
                Err(e) => return Err(Problem::new(409, "alert_address.port_in_use", e.to_string(), trace_id)),
            }
        } else {
            None
        };
        let change = self.change(Actor::Operator, trace_id);
        let describe = |(domain, port): &(Option<AlertDomain>, Option<u16>)| json!({ "domain": domain.as_ref().map(ToString::to_string), "port": port });
        let after = (Some(domain.clone()), Some(port));
        let audits = [("receiver.address_changed", json!({ "before": describe(&before), "after": describe(&after) }))];
        records::save_address(&self.deps().pool, &domain, port, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        state.address.domain = Some(domain.clone());
        state.address.port = Some(port);
        state.address.updated_at = change.at;
        if let Some(listener) = new_listener {
            if let Some(old) = state.listener.take() {
                old.stop().await;
            }
            self.serve(&mut state, listener);
        }
        if before.0.as_ref() != Some(&domain) {
            state.dns = None;
            if let Err(e) = self.load_domain(&mut state).await {
                tracing::warn!(event = "alert_address.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the new domain's certificate");
            }
        }
        state.latest = Some(AddressEvent {
            at: change.at,
            text: format!("alert address saved: {domain}, port {port}"),
            level: None,
        });
        tracing::info!(event = "receiver.address_changed", trace_id = %trace_id.simple(), domain = %domain, port, "Alert address saved");
        drop(state);
        self.check_domain_later();
        self.touch();
        Ok(())
    }

    /// Rule F5 (and F10): saves the allowed senders; they apply to the next connection.
    pub async fn save_senders(&self, form: SendersForm) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let senders = SenderList::parse(&form.senders)
            .map_err(|e| invalid(trace_id, "alert_address.invalid_senders", e.to_string()))?;
        let mut state = self.inner.state.lock().await;
        if state.address.senders == senders {
            return Ok(());
        }
        let change = self.change(Actor::Operator, trace_id);
        let list = |senders: &SenderList| -> Value {
            senders.addresses().iter().map(ToString::to_string).collect::<Vec<_>>().into()
        };
        let audits =
            [("receiver.senders_changed", json!({ "before": list(&state.address.senders), "after": list(&senders) }))];
        records::save_senders(&self.deps().pool, &senders, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        self.inner.gate.set_senders(senders.clone());
        let count = senders.addresses().len();
        state.address.senders = senders;
        state.address.updated_at = change.at;
        state.latest = Some(AddressEvent {
            at: change.at,
            text: format!("allowed senders saved: {count} address{}", if count == 1 { "" } else { "es" }),
            level: None,
        });
        tracing::info!(event = "receiver.senders_changed", trace_id = %trace_id.simple(), senders = count, "Allowed senders saved");
        drop(state);
        self.touch();
        Ok(())
    }

    /// Step 5 (rule F4): asks Let's Encrypt for a certificate, after the owner agreed to its Subscriber Agreement
    /// once. Each press is one try: a failed one is not tried again on its own.
    pub async fn get_certificate(&self, form: CertificateForm) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let mut state = self.inner.state.lock().await;
        self.begin(&mut state, Actor::Operator, form.agreed, trace_id).await
    }

    /// Rule F8: renews the certificate in use now.
    pub async fn renew_now(&self) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let mut state = self.inner.state.lock().await;
        if state.certificate.is_none() {
            return Err(no_certificate(trace_id));
        }
        self.begin(&mut state, Actor::Operator, false, trace_id).await
    }

    /// Stops the try under way; Let's Encrypt's way through the sender list closes with it.
    pub async fn cancel(&self) -> Result<(), Problem> {
        let mut state = self.inner.state.lock().await;
        let Some(running) = state.getting.take() else {
            return Ok(());
        };
        running.abort.abort();
        self.inner.gate.close_check();
        let now = self.now();
        let end = AttemptEnd { at: now, outcome: AttemptOutcome::Cancelled, check_failed: false, reason: None };
        let attempt_id = running.attempt.attempt_id;
        if let Err(e) = records::finish_attempt(&self.deps().pool, attempt_id, &end).await {
            tracing::error!(event = "certificate.save_failed", trace_id = %running.attempt.trace_id.simple(), error = %e, "Could not record the cancelled try; it is marked interrupted at the next start");
        }
        set_end(&mut state.attempts, attempt_id, end);
        state.latest =
            Some(AddressEvent { at: now, text: "getting the certificate cancelled".to_owned(), level: None });
        tracing::info!(event = "certificate.cancelled", trace_id = %running.attempt.trace_id.simple(), attempt_id = %attempt_id, "Certificate try cancelled");
        drop(state);
        self.touch();
        Ok(())
    }

    /// "Check again": looks the domain up again and, when the port could not be taken, tries it again.
    pub async fn check_again(&self) -> Result<(), Problem> {
        let mut state = self.inner.state.lock().await;
        if let (Some(port), true) = (state.address.port, state.listener.is_none()) {
            self.listen(&mut state, port).await;
        }
        drop(state);
        self.check_domain_later();
        self.touch();
        Ok(())
    }

    /// Starts a try: the first certificate, or the renewal of the one in use (which it names, rule F8).
    async fn begin(&self, state: &mut State, actor: Actor, agreed: bool, trace_id: Uuid) -> Result<(), Problem> {
        let (Some(domain), Some(port)) = (state.address.domain.clone(), state.address.port) else {
            return Err(not_saved(trace_id));
        };
        if state.getting.is_some() {
            return Err(busy(trace_id));
        }
        if let Some(problem) = &state.listen_problem {
            return Err(not_listening(problem, trace_id));
        }
        if state.listener.is_none() {
            return Err(not_listening("This PC is not listening on the port.", trace_id));
        }
        if let Err(problem) = &self.deps().tls {
            let detail =
                format!("This PC's certificates cannot be used, so Let's Encrypt cannot be reached: {problem}.");
            return Err(Problem::new(503, "alert_address.no_certificates", detail, trace_id));
        }
        if state.account.is_none() {
            state.account = self.load_account().await.map_err(|e| unavailable(&e))?;
        }
        if state.account.is_none() && !agreed {
            return Err(not_agreed(trace_id));
        }
        let now = self.now();
        let pool = &self.deps().pool;
        let failed = records::failed_checks_since(pool, domain.as_str(), now - CHECK_LIMIT_WINDOW)
            .await
            .map_err(|e| unavailable(&e))?;
        if failed.len() >= limit() {
            return Err(too_many_checks(failed[0] + CHECK_LIMIT_WINDOW, trace_id));
        }
        // A certificate that cannot be kept would be wasted (Let's Encrypt limits new certificates for a name).
        self.deps().keys.load_text(PROBE_ENTRY).await.map_err(|e| key_store_problem(&e, trace_id))?;
        // A certificate whose key is gone cannot be renewed: a new one is got as the first was.
        let kind = if state.certificate.as_ref().is_some_and(|certificate| certificate.key.is_ok()) {
            AttemptKind::Renewal
        } else {
            AttemptKind::First
        };
        // Rule F8: the order names the certificate it replaces, but only for the account that got it (Let's Encrypt
        // refuses a replacement asked by another account, such as one made after its key left the key store).
        let ordering_account = state.account.as_ref().map(|account| account.record.acme_account_id);
        let replaces = state
            .certificate
            .as_ref()
            .filter(|certificate| Some(certificate.record.acme_account_id) == ordering_account)
            .map(|certificate| (certificate.record.certificate_id, certificate.record.chain_pem.clone()));
        let attempt = AttemptRecord {
            attempt_id: Uuid::now_v7(),
            kind,
            domain: domain.to_string(),
            port,
            started_at: now,
            ended: None,
            trace_id,
        };
        records::start_attempt(pool, &attempt).await.map_err(|e| save_failed(&e, trace_id))?;
        state.attempts.insert(0, attempt.clone());
        let attempt_id = attempt.attempt_id;
        let job = Job { attempt: attempt.clone(), domain, account: state.account.clone(), replaces, actor };
        let service = self.clone();
        let task = tokio::spawn(async move {
            let (account_made, result) = service.order(&job).await;
            service.finish(job, account_made, result).await;
        });
        state.getting = Some(Running { attempt, abort: task.abort_handle() });
        state.latest =
            Some(AddressEvent { at: now, text: "asking Let’s Encrypt for a certificate".to_owned(), level: None });
        tracing::info!(event = "certificate.ordered", trace_id = %trace_id.simple(), attempt_id = %attempt_id, kind = kind.as_str(), "Asking Let's Encrypt for a certificate");
        self.touch();
        Ok(())
    }

    /// Talks to Let's Encrypt: the account (made once, after the owner agreed), then the order and its check.
    async fn order(&self, job: &Job) -> (Option<AccountKey>, Result<Issued, Failure>) {
        let tls = match &self.deps().tls {
            Ok(tls) => Arc::clone(tls),
            Err(problem) => return (None, Err(Failure::Keep(problem.clone()))),
        };
        let acme = match Acme::new(&tls, &self.deps().acme_directory) {
            Ok(acme) => acme,
            Err(e) => return (None, Err(e.into())),
        };
        let mut made = None;
        let account = match &job.account {
            Some(key) => match credentials(key) {
                Ok(credentials) => acme.restore_account(credentials).await,
                Err(e) => return (None, Err(e)),
            },
            None => match self.make_account(&acme, job).await {
                Ok((account, key)) => {
                    made = Some(key);
                    Ok(account)
                }
                Err(e) => return (None, Err(e)),
            },
        };
        let account = match account {
            Ok(account) => account,
            Err(e) => return (made, Err(e.into())),
        };
        let replaces = job.replaces.as_ref().map(|(_, chain)| chain.as_str());
        let result = acme.order(&account, job.domain.as_str(), &self.inner.gate, replaces).await;
        (made, result.map_err(Failure::from))
    }

    /// Rule F4: makes the account (no email) and keeps its key in the key store and its record, with an audit entry
    /// of the agreement, in the database.
    async fn make_account(&self, acme: &Acme, job: &Job) -> Result<(instant_acme::Account, AccountKey), Failure> {
        let terms_url = acme.terms_url().await?;
        let (account, credentials) = acme.create_account().await?;
        let text = serde_json::to_string(&credentials).map_err(|e| Failure::Keep(e.to_string()))?;
        let credentials = Secret::new(text);
        let record = AccountRecord {
            acme_account_id: Uuid::now_v7(),
            directory_url: acme.directory().to_owned(),
            account_url: account.id().to_owned(),
            terms_url,
            agreed_at: self.now(),
        };
        let entry = account_key_entry(record.acme_account_id);
        self.deps().keys.save_text(&entry, &credentials).await.map_err(|e| {
            Failure::Keep(format!("The computer's key store could not keep the Let's Encrypt account key ({e})."))
        })?;
        let change =
            Change { at: record.agreed_at, actor: job.actor, mode: self.deps().mode, trace_id: job.attempt.trace_id };
        let audits = [(
            "certificate.account_made",
            json!({
                "directory": record.directory_url,
                "account": record.account_url,
                "terms_agreed": record.terms_url,
                "key_store": self.deps().keys.kind().as_str(),
            }),
        )];
        if let Err(e) = records::insert_account(&self.deps().pool, &record, change, &audits).await {
            let _ = self.deps().keys.remove(&entry).await;
            return Err(Failure::Keep(format!("The Let's Encrypt account could not be saved: {}.", db::describe(&e))));
        }
        tracing::info!(event = "certificate.account_made", trace_id = %job.attempt.trace_id.simple(), acme_account_id = %record.acme_account_id, "Let's Encrypt account made; the Subscriber Agreement was agreed");
        Ok((account, AccountKey { record, credentials }))
    }

    /// The try ended: keeps the certificate, or records why there is none. A cancelled try's end is dropped.
    async fn finish(&self, job: Job, account_made: Option<AccountKey>, result: Result<Issued, Failure>) {
        let mut state = self.inner.state.lock().await;
        if let Some(account) = account_made {
            state.account = Some(account);
        }
        if let Err(Failure::Acme(AcmeError::AccountGone(_))) = &result {
            // The next try makes a new account, after the owner agrees again.
            state.account = None;
        }
        if state.getting.as_ref().map(|running| running.attempt.attempt_id) != Some(job.attempt.attempt_id) {
            return;
        }
        state.getting = None;
        let now = self.now();
        let kept = match result {
            Ok(issued) => self.keep(&mut state, &job, issued, now).await,
            Err(failure) => Err(failure),
        };
        if let Err(failure) = kept {
            self.record_failure(&mut state, &job, &failure, now).await;
        }
        drop(state);
        self.touch();
    }

    /// Rule F8: the key goes to the key store, the certificate and its audit entry to the database, and the listener
    /// answers with it from the next connection. The replaced certificate's key leaves the key store.
    async fn keep(&self, state: &mut State, job: &Job, issued: Issued, now: Timestamp) -> Result<(), Failure> {
        let key = certified_key(&issued.chain_pem, &issued.key_pem).map_err(Failure::Acme)?;
        let Some(account) = state.account.as_ref() else {
            return Err(Failure::Keep("The Let's Encrypt account is not known.".to_owned()));
        };
        let record = CertificateRecord {
            certificate_id: Uuid::now_v7(),
            acme_account_id: account.record.acme_account_id,
            domain: job.domain.to_string(),
            chain_pem: issued.chain_pem,
            issuer: issued.details.issuer,
            life: issued.details.life,
            window: None,
            window_checked_at: None,
            got_at: now,
        };
        let entry = certificate_key_entry(record.certificate_id);
        self.deps().keys.save_text(&entry, &issued.key_pem).await.map_err(|e| {
            Failure::Keep(format!("The computer's key store could not keep the certificate's private key ({e})."))
        })?;
        let change = Change { at: now, actor: job.actor, mode: self.deps().mode, trace_id: job.attempt.trace_id };
        let audits = [(
            "certificate.got",
            json!({
                "certificate_id": record.certificate_id,
                "domain": record.domain,
                "issuer": record.issuer,
                "not_before": record.life.not_before,
                "not_after": record.life.not_after,
                "kind": job.attempt.kind.as_str(),
                "replaces": job.replaces.as_ref().map(|(id, _)| id),
                "key_store": self.deps().keys.kind().as_str(),
            }),
        )];
        if let Err(e) =
            records::store_certificate(&self.deps().pool, &record, job.attempt.attempt_id, change, &audits).await
        {
            if let Err(removed) = self.deps().keys.remove(&entry).await {
                tracing::error!(event = "certificate.key_store_restore_failed", error = %removed, "Could not take the unsaved certificate's key out of the key store");
            }
            return Err(Failure::Keep(format!("The certificate could not be saved: {}.", db::describe(&e))));
        }
        self.use_certificate(Some(Arc::clone(&key)), record.certificate_id);
        let life = record.life;
        let certificate_id = record.certificate_id;
        let old = state.certificate.replace(Certificate { record, key: Ok(key) });
        if let Some(old) = old.filter(|old| old.record.certificate_id != certificate_id)
            && let Err(e) = self.deps().keys.remove(&certificate_key_entry(old.record.certificate_id)).await
        {
            tracing::warn!(event = "certificate.old_key_kept", certificate_id = %old.record.certificate_id, error = %e, "Could not take the replaced certificate's key out of the key store");
        }
        let end = AttemptEnd { at: now, outcome: AttemptOutcome::Got, check_failed: false, reason: None };
        set_end(&mut state.attempts, job.attempt.attempt_id, end);
        state.window_ask_at = None;
        state.latest = Some(AddressEvent { at: now, text: view::got_words(&life), level: None });
        tracing::info!(event = "certificate.got", trace_id = %job.attempt.trace_id.simple(), attempt_id = %job.attempt.attempt_id, certificate_id = %certificate_id, kind = job.attempt.kind.as_str(), not_after = %life.not_after, "Certificate got from Let's Encrypt");
        Ok(())
    }

    /// Records a failed try: a failed first certificate alerts at once (rule F4); a failing renewal alerts once a day
    /// when fewer than 14 days are left (rule F8).
    async fn record_failure(&self, state: &mut State, job: &Job, failure: &Failure, now: Timestamp) {
        let words = failure.words();
        let check_failed = failure.is_check_failure();
        let end = AttemptEnd { at: now, outcome: AttemptOutcome::Failed, check_failed, reason: Some(words.clone()) };
        let trace_id = job.attempt.trace_id;
        if let Err(e) = records::finish_attempt(&self.deps().pool, job.attempt.attempt_id, &end).await {
            tracing::error!(event = "certificate.save_failed", trace_id = %trace_id.simple(), error = %e, "Could not record the failed try; it is marked interrupted at the next start");
        }
        set_end(&mut state.attempts, job.attempt.attempt_id, end);
        match job.attempt.kind {
            AttemptKind::First => {
                tracing::warn!(event = "certificate.refused", trace_id = %trace_id.simple(), domain = %job.domain, check_failed, reason = %words, "No certificate");
                let text = if check_failed {
                    "certificate refused: Let’s Encrypt could not reach the address".to_owned()
                } else {
                    format!("certificate refused: {words}")
                };
                state.latest = Some(AddressEvent { at: now, text, level: Some("error") });
                self.first_failed_notice(state, job, failure, now);
            }
            AttemptKind::Renewal => {
                tracing::warn!(event = "certificate.renewal_failed", trace_id = %trace_id.simple(), domain = %job.domain, check_failed, reason = %words, "Certificate renewal failed");
                state.latest = Some(AddressEvent {
                    at: now,
                    text: "certificate renewal failing".to_owned(),
                    level: Some("warning"),
                });
                self.renewal_notice(state, failure, now);
            }
        }
    }

    fn first_failed_notice(&self, state: &State, job: &Job, failure: &Failure, now: Timestamp) {
        let (title, text) = if failure.is_check_failure() {
            let port = state.address.port.unwrap_or(job.attempt.port);
            let to = match checks::lan_address() {
                Some(lan) => format!("{lan}:{port}"),
                None => format!("this PC's port {port}"),
            };
            (
                format!("No certificate: Let’s Encrypt could not reach {}", job.domain),
                format!(
                    "Check that the router forwards public TCP 443 to {to} and that this PC's firewall allows TCP {port}, \
                     then press Get certificate again."
                ),
            )
        } else {
            (
                format!("No certificate for {}", job.domain),
                format!("{} Press Get certificate to try again.", failure.words()),
            )
        };
        self.deps().bus.publish(EngineEvent::Notice {
            level: "error",
            title,
            text,
            at: now,
            link: Some(NoticeLink { label: "Open TradingView alerts".to_owned(), href: PAGE.to_owned() }),
        });
    }

    fn renewal_notice(&self, state: &mut State, failure: &Failure, now: Timestamp) {
        let Some(certificate) = &state.certificate else {
            return;
        };
        let life = certificate.record.life;
        if !renewal_alert_due(&life, now, state.last_renewal_alert) {
            return;
        }
        state.last_renewal_alert = Some(now);
        let days = life.days_left(now);
        let since = last_renewal_streak_start(state).unwrap_or(now);
        let since = crate::accounts::words::short_day(crate::accounts::words::ist_date(since));
        let domain = state.address.domain.as_ref().map(ToString::to_string).unwrap_or_default();
        let cause = match failure {
            Failure::Acme(AcmeError::Unreachable(_)) => format!("This PC could not reach Let’s Encrypt since {since}."),
            Failure::Acme(AcmeError::CheckFailed { .. }) => {
                format!("Let’s Encrypt could not reach {domain} since {since}.")
            }
            other => format!("Renewing has failed since {since}: {}", other.words()),
        };
        let until = day_date(crate::accounts::words::ist_date(life.not_after));
        let text = format!(
            "{cause} Alerts keep arriving until {until}; after that TradingView cannot send. Shown once a day."
        );
        let days_words = if days == 1 { "1 day left".to_owned() } else { format!("{days} days left") };
        self.deps().bus.publish(EngineEvent::Notice {
            level: "warning",
            title: format!("Certificate renewal failing: {days_words}"),
            text,
            at: now,
            link: Some(NoticeLink { label: "Renew now".to_owned(), href: format!("{PAGE}?renew=1") }),
        });
    }

    /// Rule F8: the timer's renewal. What stops it (no account key, the port, Let's Encrypt's limit) is recorded as a
    /// failed renewal, so it shows, retries in 6 hours and alerts like any other.
    async fn renew_by_timer(&self) {
        let trace_id = Uuid::new_v4();
        let mut state = self.inner.state.lock().await;
        if state.getting.is_some() || !has_usable_key(&state) {
            return;
        }
        let Err(problem) = self.begin(&mut state, Actor::System, false, trace_id).await else {
            return;
        };
        let (Some(domain), Some(port)) = (state.address.domain.clone(), state.address.port) else {
            return;
        };
        let now = self.now();
        let attempt = AttemptRecord {
            attempt_id: Uuid::now_v7(),
            kind: AttemptKind::Renewal,
            domain: domain.to_string(),
            port,
            started_at: now,
            ended: None,
            trace_id,
        };
        // Kept in memory even when the database cannot take it, so the next try waits 6 hours (rule F8).
        if let Err(e) = records::start_attempt(&self.deps().pool, &attempt).await {
            tracing::error!(event = "certificate.save_failed", trace_id = %trace_id.simple(), error = %e, "Could not record the renewal that could not start; it is tried again in 6 hours");
        }
        state.attempts.insert(0, attempt.clone());
        let words = if problem.code == "alert_address.not_agreed" {
            "The Let’s Encrypt account key is not in the key store. Tick the Subscriber Agreement box and press Renew now."
                .to_owned()
        } else {
            problem.detail.clone()
        };
        let job = Job { attempt, domain, account: None, replaces: None, actor: Actor::System };
        self.record_failure(&mut state, &job, &Failure::Keep(words), now).await;
        drop(state);
        self.touch();
    }

    /// Rule F8: asks Let's Encrypt's renewal window (ARI) for the certificate in use.
    async fn ask_window(&self) {
        let (account, record) = {
            let state = self.inner.state.lock().await;
            (state.account.clone(), state.certificate.as_ref().map(|certificate| certificate.record.clone()))
        };
        let (Some(account), Some(record)) = (account, record) else {
            return;
        };
        let now = self.now();
        let answer = async {
            let tls = self.deps().tls.as_ref().map_err(|problem| AcmeError::Unreachable(problem.clone()))?;
            let acme = Acme::new(tls, &self.deps().acme_directory)?;
            let credentials = credentials(&account).map_err(|failure| AcmeError::Refused(failure.words()))?;
            let account = acme.restore_account(credentials).await?;
            acme.renewal_window(&account, &record.chain_pem).await
        }
        .await;
        let mut state = self.inner.state.lock().await;
        match answer {
            Ok(answer) => {
                let window = answer.map(|(window, _)| window);
                let ask_again = answer
                    .and_then(|(_, after)| SignedDuration::try_from(after).ok())
                    .unwrap_or(WINDOW_ASK_EVERY)
                    .max(WINDOW_ASK_AT_LEAST);
                if let Err(e) = records::set_window(&self.deps().pool, record.certificate_id, window, now).await {
                    tracing::warn!(event = "certificate.window_not_saved", error = %e, "Could not save Let's Encrypt's renewal window");
                }
                if let Some(certificate) = state
                    .certificate
                    .as_mut()
                    .filter(|certificate| certificate.record.certificate_id == record.certificate_id)
                {
                    certificate.record.window = window;
                    certificate.record.window_checked_at = Some(now);
                }
                state.window_ask_at = Some(now + ask_again);
                tracing::debug!(event = "certificate.window_read", certificate_id = %record.certificate_id, window = ?window, "Let's Encrypt's renewal window read");
            }
            Err(e) => {
                state.window_ask_at = Some(now + WINDOW_ASK_EVERY);
                tracing::warn!(event = "certificate.window_failed", certificate_id = %record.certificate_id, error = %e, "Could not read Let's Encrypt's renewal window; asked again in 6 hours");
            }
        }
        drop(state);
        self.touch();
    }

    /// Stops the listener and the timers. A try under way is dropped and marked interrupted at the next start.
    pub async fn stop(&self) {
        let _ = self.inner.stopping.send(true);
        let mut state = self.inner.state.lock().await;
        if let Some(running) = state.getting.take() {
            running.abort.abort();
            self.inner.gate.close_check();
        }
        state.receiver = None;
        if let Some(listener) = state.listener.take() {
            listener.stop().await;
        }
        drop(state);
        let tasks: Vec<JoinHandle<()>> = self.tasks().drain(..).collect();
        for task in tasks {
            task.abort();
            let _ = task.await;
        }
    }
}

/// What the renewal timer does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Renew,
    AskWindow,
}

/// Rule F8: the next renewal or renewal-window question, and when.
fn next_step(state: &State, now: Timestamp) -> Option<(Timestamp, Step)> {
    let saved = state.address.domain.is_some() && state.address.port.is_some();
    if state.getting.is_some() || state.receiver.is_none() || !saved || !has_usable_key(state) {
        return None;
    }
    let renew_at = renewal_due(state)?;
    let certificate = state.certificate.as_ref()?;
    let ask_at = match (&state.account, state.window_ask_at, certificate.record.window_checked_at) {
        (None, _, _) => None,
        (Some(_), Some(at), _) => Some(at),
        (Some(_), None, Some(checked)) => Some(checked + WINDOW_ASK_EVERY),
        (Some(_), None, None) => Some(now),
    };
    match ask_at {
        Some(ask_at) if ask_at < renew_at => Some((ask_at, Step::AskWindow)),
        _ => Some((renew_at, Step::Renew)),
    }
}

/// Whether the certificate in use has its private key (only then is it renewed: one without is got anew).
fn has_usable_key(state: &State) -> bool {
    state.certificate.as_ref().is_some_and(|certificate| certificate.key.is_ok())
}

/// Rule F8: when the certificate in use is renewed next (6 hours after a failed renewal at the soonest).
fn renewal_due(state: &State) -> Option<Timestamp> {
    let certificate = state.certificate.as_ref()?;
    let record = &certificate.record;
    Some(next_renewal_try(record.life.renew_from(record.window), last_renewal_failure(state)))
}

/// The end of the newest failed renewal of the certificate in use.
fn last_renewal_failure(state: &State) -> Option<Timestamp> {
    let got_at = state.certificate.as_ref()?.record.got_at;
    state
        .attempts
        .iter()
        .filter(|attempt| attempt.kind == AttemptKind::Renewal && attempt.started_at >= got_at)
        .find_map(|attempt| {
            attempt.ended.as_ref().filter(|end| end.outcome == AttemptOutcome::Failed).map(|end| end.at)
        })
}

/// When renewals of the certificate in use began failing in a row.
fn last_renewal_streak_start(state: &State) -> Option<Timestamp> {
    let got_at = state.certificate.as_ref()?.record.got_at;
    let mut since = None;
    for attempt in state.attempts.iter().filter(|attempt| attempt.started_at >= got_at) {
        match attempt.ended.as_ref().map(|end| end.outcome) {
            Some(AttemptOutcome::Failed) if attempt.kind == AttemptKind::Renewal => since = Some(attempt.started_at),
            Some(AttemptOutcome::Got) => break,
            _ => {}
        }
    }
    since
}

fn set_end(attempts: &mut [AttemptRecord], attempt_id: Uuid, end: AttemptEnd) {
    if let Some(attempt) = attempts.iter_mut().find(|attempt| attempt.attempt_id == attempt_id) {
        attempt.ended = Some(end);
    }
}

/// Rule F4's limit as a count.
fn limit() -> usize {
    usize::try_from(FAILED_CHECKS_PER_HOUR).unwrap_or(5)
}

fn credentials(account: &AccountKey) -> Result<AccountCredentials, Failure> {
    serde_json::from_str(account.credentials.expose())
        .map_err(|e| Failure::Keep(format!("The Let’s Encrypt account key in the key store cannot be read ({e}).")))
}
