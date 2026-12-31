//! The client accounts service against the pretend XTS and a throwaway database (brief ALG-6 test plan; addendum G.3
//! and G.5). Part 6a: adding an account with its first login on the pretend broker page, a refused, cancelled or
//! timed-out login, the token forms of the return address, a dealer key, one key per account, the morning reminders, a
//! restart that reuses the day's session, a session the broker ends, log out, unlink and link again, the segment check
//! and Edit. Part 6b: the margin read at login and kept for after a restart, the screen's reads every 15 s and 10 s
//! while it shows the account, a failed read that keeps the last values and is tried again, a read that finds the
//! session refused, "Check margin" and "Try now", a session check covered by a margin read under way, the day's last
//! margin in the session log, and no order call. The clock is a test clock, so every timer runs when the test moves it.
//! ALG-12: the API version of each account. ALG-13: the login with the key and secret alone, with no page. ALG-25: the
//! logins the app makes by itself (`app_login`).
//! Needs `just db-up`; `just test` loads APP_DB_PASSWORD from .env.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::market_time::ist_timestamp;
use engine::accounts::view::{ReadsSnapshot, broker_view};
use engine::accounts::{
    AccountState, Accounts, AccountsDeps, AccountsStatus, AddAccount, CancelReason, CheckResult, EditAccount,
    LinkAgain, LoginMethod, LoginResult, LoginStage, LoginStart, ReadKind, Started,
};
use engine::brokers::xts::interactive::KeyKind;
use engine::clock::{Clock, ManualClock};
use engine::events::{EngineEvent, EventBus};
use engine::instruments::calendar::Calendar;
use engine::market_data::LightLevel;
use engine::platform::config::{Secret, TradingMode};
use engine::platform::keystore::{KeyStore, KeyStoreKind};
use engine::platform::{db, tls};
use fake_xts::{
    API_VERSION, Book, Call, DEALER, Dataset, Failure, FakeXts, INVESTOR, InteractiveStats, ONE_CLIENT_DEALER,
    PretendKey, ReturnForm, SessionRequest,
};
use jiff::civil::{Date, date, time};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection as _, PgConnection, PgPool};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use uuid::Uuid;

#[path = "accounts_service/app_login.rs"]
mod app_login;

const DEV_PORT: u16 = 54329;
const WAIT: Duration = Duration::from_secs(10);
const RETURN_URL: &str = "https://broker-login.invalid/return";

/// Monday 14 Dec 2026 and Tuesday 15 Dec 2026, trading days in the 2026 calendar file.
fn monday() -> Date {
    date(2026, 12, 14)
}

fn tuesday() -> Date {
    date(2026, 12, 15)
}

fn ist(day: Date, hour: i8, minute: i8) -> Timestamp {
    ist_timestamp(day, time(hour, minute, 0, 0))
}

fn ist_s(day: Date, hour: i8, minute: i8, second: i8) -> Timestamp {
    ist_timestamp(day, time(hour, minute, second, 0))
}

fn rupees(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn db_password() -> String {
    std::env::var("APP_DB_PASSWORD").unwrap_or_else(|_| {
        panic!("APP_DB_PASSWORD is not set. Run `just setup` and `just db-up`, then `just test` (it loads .env).")
    })
}

fn db_options(database: &str) -> PgConnectOptions {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(DEV_PORT)
        .username("trading")
        .password(&db_password())
        .database(database)
}

async fn admin() -> PgConnection {
    db_options("trading").connect().await.expect("the development database answers (just db-up)")
}

/// The service on its own database, key store, test clock and pretend XTS.
struct Harness {
    fake: FakeXts,
    clock: Arc<ManualClock>,
    keys: KeyStore,
    pool: PgPool,
    bus: EventBus,
    database: String,
    accounts: Accounts,
    task: JoinHandle<()>,
}

impl Harness {
    async fn start(at: Timestamp) -> Self {
        Self::start_on(at, FakeXts::start(Dataset::standard(monday())).await.unwrap()).await
    }

    /// The service with `fake` as its pretend XTS.
    async fn start_on(at: Timestamp, fake: FakeXts) -> Self {
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        admin.close().await.unwrap();
        let pool = PgPoolOptions::new().max_connections(5).connect_with(db_options(&database)).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let clock = Arc::new(ManualClock::new(at));
        let keys = KeyStore::for_accounts(KeyStoreKind::Memory, "Engine test");
        let bus = EventBus::new();
        let (accounts, task) = start_service(&pool, &clock, &keys, &bus);
        Self { fake, clock, keys, pool, bus, database, accounts, task }
    }

    /// Stops the service and starts a new one on the same database and key store, as a restart of the app would.
    async fn restart(&mut self) {
        self.accounts.stop().await;
        (&mut self.task).await.unwrap();
        let (accounts, task) = start_service(&self.pool, &self.clock, &self.keys, &self.bus);
        self.accounts = accounts;
        self.task = task;
    }

    async fn stop(self) {
        self.accounts.stop().await;
        self.task.await.unwrap();
        self.pool.close().await;
        let mut admin = admin().await;
        drop_database(&mut admin, &self.database).await;
    }

    /// "Add account" with the broker's page: most tests here are of that login (decision 0028). The login with the key
    /// and secret alone (brief ALG-13) has [`Harness::key_request`].
    fn request(&self, name: &str, key: PretendKey, secret: &str) -> AddAccount {
        AddAccount {
            provider: "xts".to_owned(),
            name: name.to_owned(),
            server: self.fake.server_address(),
            api_version: API_VERSION.to_owned(),
            login_method: "broker_page".to_owned(),
            log_in_by_itself: true,
            key: Secret::new(key.key),
            secret: Secret::new(secret),
            return_url: RETURN_URL.to_owned(),
        }
    }

    /// "Add account" with "Log in with: Key and secret" (brief ALG-13 W1, W2): no return URL typed (W5), and the switch
    /// "Log in by itself" off, so every login is one the test makes (brief ALG-25 J11).
    fn key_request(&self, name: &str, key: PretendKey, secret: &str) -> AddAccount {
        AddAccount {
            login_method: "key_and_secret".to_owned(),
            log_in_by_itself: false,
            return_url: String::new(),
            ..self.request(name, key, secret)
        }
    }

    /// "Add account", then the person's login on the pretend broker page.
    async fn add(&self, name: &str, key: PretendKey) -> AccountsStatus {
        let start = window(self.accounts.add(self.request(name, key, key.secret)).await.unwrap());
        self.return_from(&start, key).await
    }

    /// The person logs in on the pretend broker page; the login window catches the return address.
    async fn return_from(&self, start: &LoginStart, key: PretendKey) -> AccountsStatus {
        let returned = self.fake.return_address(start.page(), key.user_id).unwrap();
        assert!(start.is_return_address(&returned), "the page returns to the return URL: {returned}");
        self.accounts.login_returned(start.login_id, returned).await.unwrap()
    }

    async fn wait_for(&self, what: &str, test: impl Fn(&AccountsStatus) -> bool) -> AccountsStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            let status = self.accounts.status();
            if test(&status) {
                return status;
            }
            assert!(Instant::now() < deadline, "{what}: still {status:#?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn audited(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM audit_event ORDER BY audit_id").fetch_all(&self.pool).await.unwrap()
    }

    async fn audit_text(&self) -> String {
        sqlx::query_scalar("SELECT coalesce(string_agg(details::text, ' '), '') FROM audit_event")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn logged(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM broker_session_event ORDER BY event_id")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    async fn log_text(&self) -> String {
        sqlx::query_scalar("SELECT coalesce(string_agg(detail, ' | ' ORDER BY event_id), '') FROM broker_session_event")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn saved_accounts(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM client_account").fetch_one(&self.pool).await.unwrap()
    }

    /// "Add account" with the dealer key, then the login and the choice of client PRETEND02.
    async fn add_dealer(&self, name: &str) -> Uuid {
        let start = window(self.accounts.add(self.request(name, DEALER, DEALER.secret)).await.unwrap());
        self.return_from(&start, DEALER).await;
        let status = self.accounts.pick_client(start.login_id, "PRETEND02".to_owned()).await.unwrap();
        status.accounts[0].account_id
    }

    /// Waits until the account's reads at the broker pass `test`.
    async fn wait_reads(&self, id: Uuid, what: &str, test: impl Fn(&ReadsSnapshot) -> bool) -> ReadsSnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            let reads = self.accounts.reads(id).unwrap_or_default();
            if test(&reads) {
                return reads;
            }
            assert!(Instant::now() < deadline, "{what}: still {reads:#?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until what the pretend broker has seen passes `test`.
    async fn wait_stats(&self, what: &str, test: impl Fn(&InteractiveStats) -> bool) -> InteractiveStats {
        let deadline = Instant::now() + WAIT;
        loop {
            let stats = self.fake.interactive_stats();
            if test(&stats) {
                return stats;
            }
            assert!(Instant::now() < deadline, "{what}: still {stats:#?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until the session log holds `event`.
    async fn wait_logged(&self, event: &str) {
        let deadline = Instant::now() + WAIT;
        while !self.logged().await.iter().any(|e| e == event) {
            assert!(Instant::now() < deadline, "no {event} in the session log: {:?}", self.logged().await);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The screen shows the account and the test clock moves on, as a few seconds on the Interactive API screen.
    fn watch_and_advance(&self, id: Uuid, seconds: i64) {
        self.accounts.keep_reading(id);
        self.clock.advance(SignedDuration::from_secs(seconds));
        self.accounts.keep_reading(id);
    }
}

/// The login window's page of a login on the broker's page.
fn window(started: Started) -> LoginStart {
    started.window.expect("a login on the broker's page opens the login window")
}

fn start_service(
    pool: &PgPool,
    clock: &Arc<ManualClock>,
    keys: &KeyStore,
    bus: &EventBus,
) -> (Accounts, JoinHandle<()>) {
    let clock: Arc<dyn Clock> = Arc::clone(clock) as Arc<dyn Clock>;
    Accounts::start(AccountsDeps {
        pool: pool.clone(),
        clock,
        calendar: Arc::new(Calendar::built_in().unwrap()),
        keys: keys.clone(),
        tls: tls::client_config().map_err(|e| e.to_string()),
        bus: bus.clone(),
        mode: TradingMode::Paper,
        product: "AlgoTrade".to_owned(),
    })
}

fn notices(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<String> {
    let mut titles = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::Notice { title, .. } = event {
            titles.push(title);
        }
    }
    titles
}

fn failed_code(status: &AccountsStatus) -> (String, String) {
    match status.last_login.as_ref().map(|outcome| &outcome.result) {
        Some(LoginResult::Failed { code, detail, .. }) => (code.clone(), detail.clone()),
        other => panic!("expected a failed login, got {other:#?}"),
    }
}

/// Drops a test database. An autovacuum worker that just started on it cannot be stopped by the test role ("permission
/// denied to terminate process"); it finishes within moments on these small databases, so the drop is tried again.
async fn drop_database(admin: &mut PgConnection, database: &str) {
    let drop = format!("DROP DATABASE {database} WITH (FORCE)");
    for attempt in 1..=20 {
        match sqlx::raw_sql(sqlx::AssertSqlSafe(drop.clone())).execute(&mut *admin).await {
            Ok(_) => return,
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42501") && attempt < 20 => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(e) => panic!("cannot drop the test database {database}: {e}"),
        }
    }
}

#[tokio::test]
async fn a4_b2_add_logs_in_on_the_broker_page_and_keeps_keys_and_session_only_in_the_key_store() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    assert_eq!(h.accounts.status().light.text, "Broker: no client account yet");

    let start = window(h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap());
    assert_eq!(start.page().path(), "/interactive/thirdparty", "the broker's page from the host lookup");
    let waiting = h.accounts.status();
    let login = waiting.login.as_ref().expect("a login waits for the broker's page");
    assert_eq!((login.account_name.as_str(), &login.stage), ("CLIENT-04", &LoginStage::Waiting));
    assert!(waiting.accounts.is_empty(), "nothing is kept before the login works");

    let status = h.return_from(&start, INVESTOR).await;
    assert!(status.login.is_none());
    let account = &status.accounts[0];
    assert_eq!(account.name, "CLIENT-04");
    assert_eq!((account.client_code.as_str(), account.key_kind), ("PRETEND01", KeyKind::Investor));
    assert_eq!(account.state, AccountState::LoggedIn);
    assert_eq!(account.segments, ["NSE cash", "NSE F&O", "BSE cash", "BSE F&O"]);
    match status.last_login.as_ref().map(|outcome| &outcome.result) {
        Some(LoginResult::LoggedIn { client_code, session_day, next_login_day, .. }) => {
            assert_eq!((client_code.as_str(), *session_day, *next_login_day), ("PRETEND01", monday(), tuesday()));
        }
        other => panic!("expected a kept login, got {other:#?}"),
    }
    assert_eq!(status.light.level, LightLevel::Ok);
    assert_eq!(status.light.text, "Broker: CLIENT-04 logged in today at 16:18:00 IST");

    let id = account.account_id;
    let keys = h.keys.load(&format!("{id}.keys")).await.unwrap().expect("the key and secret are in the key store");
    assert_eq!((keys.key.expose(), keys.secret.expose()), (INVESTOR.key, INVESTOR.secret));
    let session = h.keys.load_text(&format!("{id}.session")).await.unwrap().expect("the day's session too");
    assert!(session.expose().contains("pretend-session-"), "the session token is kept for a restart");

    assert_eq!(h.audited().await, ["client_account.added", "client_account.keys_saved", "broker.logged_in"]);
    let audit = h.audit_text().await;
    for secret in [INVESTOR.key, INVESTOR.secret, "pretend-session-", "pretend-access-", "pretend-unique-"] {
        assert!(!audit.contains(secret), "no {secret} in the audit log: {audit}");
    }
    let row: (String, String, String, String) =
        sqlx::query_as("SELECT name, client_code, key_kind::text, server_url FROM client_account")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(row, ("CLIENT-04".to_owned(), "PRETEND01".to_owned(), "investor".to_owned(), h.fake.server_address()));
    assert_eq!(h.logged().await, ["broker_login.started", "broker_login.finished"]);
    let log = h.log_text().await;
    assert!(log.contains("client PRETEND01, investor key; session for today"), "{log}");
    assert!(!log.contains("pretend-access-") && !log.contains(INVESTOR.key), "no token or key in the session log");
    h.stop().await;
}

#[tokio::test]
async fn h1_h3_an_http_server_typed_by_name_logs_in_on_its_plain_http_login_page() {
    let fake = FakeXts::start_by_name(Dataset::standard(monday())).await.unwrap();
    let h = Harness::start_on(ist(monday(), 16, 18), fake).await;
    let server = h.fake.server_address_by_name();
    let request = AddAccount { server: server.clone(), ..h.request("CLIENT-01", INVESTOR, INVESTOR.secret) };
    let start = window(h.accounts.add(request).await.unwrap());
    assert_eq!((start.page().scheme(), start.page().path()), ("http", "/interactive/thirdparty"));
    assert!(start.may_open(start.page()), "the login window opens the plain http page on its own server");
    let status = h.return_from(&start, INVESTOR).await;
    let account = &status.accounts[0];
    assert_eq!((&account.state, account.server.as_str()), (&AccountState::LoggedIn, server.as_str()));
    let saved: String = sqlx::query_scalar("SELECT server_url FROM client_account").fetch_one(&h.pool).await.unwrap();
    assert_eq!(saved, server, "kept and shown as typed (rule H6)");
    h.stop().await;
}

#[tokio::test]
async fn edge_a_wrong_secret_is_refused_with_the_brokers_words_and_nothing_is_kept() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let start = window(h.accounts.add(h.request("CLIENT-04", INVESTOR, "not-the-secret")).await.unwrap());
    let status = h.return_from(&start, INVESTOR).await;
    let (code, detail) = failed_code(&status);
    assert_eq!(code, "accounts.login_refused");
    assert!(
        detail.starts_with("Login refused. The broker said: “Invalid appKey or secretKey”. Nothing was kept."),
        "{detail}"
    );
    assert!(detail.ends_with("not the Market Data ones."), "{detail}");
    assert!(status.accounts.is_empty() && status.login.is_none());
    assert_eq!(h.saved_accounts().await, 0);
    assert!(h.audited().await.is_empty(), "nothing to audit: nothing was kept");
    assert_eq!(h.logged().await, ["broker_login.started", "broker_login.failed"]);
    assert_eq!(h.fake.interactive_stats().refused_sessions, 1);
    h.stop().await;
}

#[tokio::test]
async fn edge_the_ip_refusal_suggests_checking_the_static_ip() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Refused("Request from unregistered IP"), 1);
    let start = window(h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap());
    let (_, detail) = failed_code(&h.return_from(&start, INVESTOR).await);
    assert!(detail.ends_with("Check that this PC’s public IP is the static IP registered with the key."), "{detail}");
    h.stop().await;
}

#[tokio::test]
async fn edge_closing_the_login_window_or_waiting_ten_minutes_cancels_and_keeps_nothing() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let start = window(h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap());
    let status = h.accounts.cancel_login(start.login_id, CancelReason::WindowClosed).await.unwrap();
    assert!(matches!(
        status.last_login.as_ref().map(|outcome| &outcome.result),
        Some(LoginResult::Cancelled { reason: CancelReason::WindowClosed })
    ));
    assert!(status.accounts.is_empty() && status.login.is_none());
    let late =
        h.accounts.login_returned(start.login_id, h.fake.return_address(start.page(), "PRETEND01").unwrap()).await;
    assert_eq!(late.unwrap_err().code, "accounts.no_login", "a return after the cancel is refused");

    let again = window(h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap());
    h.clock.advance(SignedDuration::from_mins(10));
    let status = h
        .wait_for("timed out", |s| {
            matches!(
                s.last_login.as_ref().map(|o| &o.result),
                Some(LoginResult::Cancelled { reason: CancelReason::TimedOut })
            )
        })
        .await;
    assert!(status.login.is_none() && status.accounts.is_empty());
    assert_eq!(h.saved_accounts().await, 0);
    assert!(h.keys.load(&format!("{}.keys", again.login_id)).await.unwrap().is_none());
    assert_eq!(h.logged().await.iter().filter(|e| *e == "broker_login.cancelled").count(), 2);
    h.stop().await;
}

#[tokio::test]
async fn b8_the_token_is_read_from_the_query_the_session_value_and_the_fragment() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let status = h.add("CLIENT-04", INVESTOR).await;
    let id = status.accounts[0].account_id;
    for form in [ReturnForm::Session, ReturnForm::Fragment, ReturnForm::Query] {
        h.fake.set_return_form(form);
        let start = window(h.accounts.log_in(id).await.unwrap());
        let status = h.return_from(&start, INVESTOR).await;
        assert!(
            matches!(status.last_login.as_ref().map(|o| &o.result), Some(LoginResult::LoggedIn { .. })),
            "{form:?}: {:#?}",
            status.last_login
        );
    }
    h.fake.set_return_form(ReturnForm::BrokerError);
    let start = window(h.accounts.log_in(id).await.unwrap());
    let (code, detail) = failed_code(&h.return_from(&start, INVESTOR).await);
    assert_eq!(code, "accounts.login_refused");
    assert!(detail.contains("“Login not allowed for this app”"), "{detail}");
    h.fake.set_return_form(ReturnForm::NoToken);
    let start = window(h.accounts.log_in(id).await.unwrap());
    let (code, detail) = failed_code(&h.return_from(&start, INVESTOR).await);
    assert_eq!(
        (code.as_str(), detail.as_str()),
        ("accounts.no_access_token", "The broker sent no access token. Nothing was kept.")
    );
    let log = h.log_text().await;
    assert!(log.contains("the names of its parts: status"), "only part names are logged: {log}");
    h.stop().await;
}

#[tokio::test]
async fn a6_a_dealer_key_asks_for_the_client_and_every_read_names_it() {
    let h = Harness::start(ist(monday(), 15, 40)).await;
    let start = window(h.accounts.add(h.request("CLIENT-04", DEALER, DEALER.secret)).await.unwrap());
    let status = h.return_from(&start, DEALER).await;
    let login = status.login.as_ref().expect("the login waits for the client choice");
    assert_eq!(
        login.stage,
        LoginStage::PickClient { client_codes: vec!["PRETEND01".to_owned(), "PRETEND02".to_owned()] }
    );
    assert!(status.accounts.is_empty(), "nothing is kept before the choice");
    let unknown = h.accounts.pick_client(start.login_id, "SOMEONE".to_owned()).await.unwrap_err();
    assert_eq!(unknown.code, "accounts.unknown_client");

    let status = h.accounts.pick_client(start.login_id, "PRETEND02".to_owned()).await.unwrap();
    let account = &status.accounts[0];
    assert_eq!((account.client_code.as_str(), account.key_kind), ("PRETEND02", KeyKind::Dealer));
    // the next minute's session check reads the balance, naming the client
    h.clock.advance(SignedDuration::from_mins(1));
    let deadline = Instant::now() + WAIT;
    while h.fake.interactive_stats().balance_reads == 0 {
        assert!(Instant::now() < deadline, "no session check");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let reads = h.fake.interactive_stats().balance_clients;
    assert!(reads.iter().all(|client| client.as_deref() == Some("PRETEND02")), "{reads:?}");
    assert_eq!(h.accounts.status().accounts[0].state, AccountState::LoggedIn);
    h.stop().await;
}

#[tokio::test]
async fn a7_one_key_belongs_to_one_account_and_names_are_unique() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    h.add("CLIENT-04", INVESTOR).await;
    let same_key = h.accounts.add(h.request("CLIENT-07", INVESTOR, INVESTOR.secret)).await.unwrap_err();
    assert_eq!(same_key.code, "accounts.key_in_use");
    assert!(same_key.detail.starts_with("This API key belongs to CLIENT-04."), "{}", same_key.detail);
    let same_name = h.accounts.add(h.request("client-04", DEALER, DEALER.secret)).await.unwrap_err();
    assert_eq!(same_name.code, "accounts.name_taken");
    h.stop().await;
}

#[tokio::test]
async fn b7_one_login_at_a_time() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let status = h.add("CLIENT-04", INVESTOR).await;
    let _waiting = window(h.accounts.add(h.request("CLIENT-07", DEALER, DEALER.secret)).await.unwrap());
    let second = h.accounts.log_in(status.accounts[0].account_id).await.unwrap_err();
    assert_eq!(second.code, "accounts.login_in_progress");
    assert!(second.detail.starts_with("A login to CLIENT-07 is under way."), "{}", second.detail);
    h.stop().await;
}

#[tokio::test]
async fn b5_a_session_from_yesterday_needs_todays_login_with_reminders_and_red_at_the_open() {
    let h = Harness::start(ist(monday(), 16, 20)).await;
    h.add("CLIENT-04", INVESTOR).await;
    let mut events = h.bus.subscribe();

    h.clock.set(ist(tuesday(), 8, 45));
    let status = h.wait_for("log in needed", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    assert_eq!(status.light.level, LightLevel::Warn);
    assert_eq!(status.light.text, "Broker: CLIENT-04 needs today’s login; the market opens at 09:15 IST");
    assert_eq!(status.accounts[0].last_login_day, Some(monday()));
    h.wait_for("the reminder's log line", |_| true).await;
    let deadline = Instant::now() + WAIT;
    let mut titles = Vec::new();
    while !titles.iter().any(|t: &String| t == "Log in to CLIENT-04 before 09:15") {
        assert!(Instant::now() < deadline, "no reminder: {titles:?}");
        titles.extend(notices(&mut events));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let deadline = Instant::now() + WAIT;
    while !h.log_text().await.contains("Mon 14 Dec’s session is no longer valid") {
        assert!(Instant::now() < deadline, "the old session was not removed: {}", h.log_text().await);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let id = status.accounts[0].account_id;
    assert!(h.keys.load_text(&format!("{id}.session")).await.unwrap().is_none(), "yesterday's session is removed");

    h.clock.set(ist(tuesday(), 9, 15));
    let status = h.wait_for("red at the open", |s| s.light.level == LightLevel::Error).await;
    assert_eq!(status.light.text, "Broker: CLIENT-04 is not logged in and the market is open");
    let deadline = Instant::now() + WAIT;
    while !titles.iter().any(|t| t == "CLIENT-04 is not logged in and the market is open") {
        assert!(Instant::now() < deadline, "no market-open alert: {titles:?}");
        titles.extend(notices(&mut events));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let reminders = h.logged().await.iter().filter(|e| *e == "broker_login.reminder").count();
    assert_eq!(reminders, 2, "08:45 and 09:15 (09:05 was skipped by the jump)");
    h.stop().await;
}

#[tokio::test]
async fn b4_a_restart_during_the_day_reuses_the_saved_session() {
    let mut h = Harness::start(ist(tuesday(), 8, 50)).await;
    h.add("CLIENT-04", INVESTOR).await;
    h.clock.set(ist(tuesday(), 11, 0));
    h.restart().await;
    let status = h.wait_for("restored", |s| !s.accounts.is_empty()).await;
    assert_eq!(status.accounts[0].state, AccountState::LoggedIn);
    assert_eq!(status.accounts[0].logged_in_at, Some(ist(tuesday(), 8, 50)));
    assert_eq!(h.fake.interactive_stats().sessions_opened, 1, "no new login");
    let deadline = Instant::now() + WAIT;
    while !h.logged().await.iter().any(|e| e == "broker_session.restored") {
        assert!(Instant::now() < deadline, "the restored session was not checked: {:?}", h.logged().await);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(h.fake.interactive_stats().balance_reads >= 1, "checked with the broker at start-up");
    assert_eq!(h.accounts.status().light.text, "Broker: CLIENT-04 logged in today at 08:50:00 IST");
    h.stop().await;
}

#[tokio::test]
async fn b6_a_session_the_broker_ends_turns_the_light_red_with_one_alert() {
    let h = Harness::start(ist(tuesday(), 8, 50)).await;
    h.add("CLIENT-04", INVESTOR).await;
    let mut events = h.bus.subscribe();
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 2));
    let status = h.wait_for("ended", |s| matches!(s.accounts[0].state, AccountState::Ended { .. })).await;
    assert_eq!(status.light.level, LightLevel::Error);
    assert_eq!(status.light.text, "Broker: the broker ended CLIENT-04’s session at 11:02:00 IST");
    match &status.accounts[0].state {
        AccountState::Ended { reason, .. } => assert!(reason.contains("e-session-0002"), "{reason}"),
        other => panic!("{other:?}"),
    }
    h.clock.set(ist(tuesday(), 11, 5));
    h.wait_for("a later minute", |s| s.revision > 0).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let titles = notices(&mut events);
    assert_eq!(titles.iter().filter(|t| *t == "The broker ended CLIENT-04’s session").count(), 1, "{titles:?}");
    let id = status.accounts[0].account_id;
    assert!(h.keys.load_text(&format!("{id}.session")).await.unwrap().is_none(), "the ended session is removed");
    assert!(h.logged().await.iter().any(|e| e == "broker_session.ended"));
    h.stop().await;
}

#[tokio::test]
async fn b4_a9_log_out_and_unlink_remove_what_the_key_store_holds_and_keep_the_records() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let status = h.add("CLIENT-04", INVESTOR).await;
    let id = status.accounts[0].account_id;

    let status = h.accounts.log_out(id).await.unwrap();
    assert_eq!(status.accounts[0].state, AccountState::LogInNeeded);
    assert_eq!(h.fake.interactive_stats().logouts, 1, "logged out at the broker");
    assert!(h.keys.load_text(&format!("{id}.session")).await.unwrap().is_none());
    assert!(h.keys.load(&format!("{id}.keys")).await.unwrap().is_some(), "log out keeps the key and secret");

    let status = h.accounts.unlink(id).await.unwrap();
    assert_eq!(status.accounts[0].state, AccountState::Unlinked);
    assert!(h.keys.load(&format!("{id}.keys")).await.unwrap().is_none(), "unlink removes the key and secret");
    assert_eq!(h.saved_accounts().await, 1, "the account and its records stay");
    let audited = h.audited().await;
    for event in ["broker.logged_out", "client_account.unlinked", "client_account.keys_removed"] {
        assert!(audited.iter().any(|e| e == event), "{event} in {audited:?}");
    }
    let taken = h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap_err();
    assert_eq!(taken.code, "accounts.name_taken", "an unlinked account keeps its name");
    assert_eq!(h.accounts.status().light.text, "Broker: no linked client account");

    let start = window(
        h.accounts
            .link_again(LinkAgain {
                account_id: id,
                server: h.fake.server_address(),
                // brief ALG-12 V6: Link again's login sends the version typed, here none
                api_version: String::new(),
                login_method: "broker_page".to_owned(),
                log_in_by_itself: true,
                key: Secret::new(INVESTOR.key),
                secret: Secret::new(INVESTOR.secret),
                return_url: RETURN_URL.to_owned(),
            })
            .await
            .unwrap(),
    );
    let status = h.return_from(&start, INVESTOR).await;
    assert_eq!(status.accounts[0].state, AccountState::LoggedIn);
    assert!(status.accounts[0].unlinked_at.is_none());
    assert!(h.audited().await.iter().any(|e| e == "client_account.changed"), "linking again is audited");
    let sent = h.fake.interactive_stats().host_lookup_versions;
    assert_eq!(sent[sent.len() - 2..], [None, None], "both host lookups of the new login sent no version");
    assert_eq!(status.accounts[0].api_version, None, "kept once the login worked");
    h.stop().await;
}

#[tokio::test]
async fn c7_an_account_without_bse_fo_shows_it_and_alerts() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    h.fake.set_segments(&["NSECM", "NSEFO"]);
    let mut events = h.bus.subscribe();
    let status = h.add("CLIENT-04", INVESTOR).await;
    assert_eq!(status.accounts[0].cannot_trade, ["BSE F&O"]);
    assert!(notices(&mut events).iter().any(|t| t == "CLIENT-04 cannot trade BSE F&O"));
    assert!(h.logged().await.iter().any(|e| e == "client_account.cannot_trade_segment"));
    h.stop().await;
}

#[tokio::test]
async fn a8_a_new_name_is_saved_at_once_and_a_new_secret_needs_a_login_that_keeps_the_old_keys_until_it_works() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let status = h.add("CLIENT-04", INVESTOR).await;
    let id = status.accounts[0].account_id;
    let edit = |name: &str, secret: Option<&str>| EditAccount {
        account_id: id,
        name: name.to_owned(),
        server: h.fake.server_address(),
        api_version: None,
        login_method: None,
        log_in_by_itself: None,
        key: None,
        secret: secret.map(Secret::new),
        return_url: RETURN_URL.to_owned(),
        algo: None,
    };
    let renamed = h.accounts.edit(edit("CLIENT-05", None)).await.unwrap();
    assert!(renamed.is_none(), "a new name needs no login");
    assert_eq!(h.accounts.status().accounts[0].name, "CLIENT-05");
    assert!(h.audited().await.iter().any(|e| e == "client_account.changed"));

    let start = window(
        h.accounts.edit(edit("CLIENT-05", Some("a-wrong-secret"))).await.unwrap().expect("a new secret logs in"),
    );
    let status = h.return_from(&start, INVESTOR).await;
    assert_eq!(failed_code(&status).0, "accounts.login_refused");
    assert_eq!(status.accounts[0].state, AccountState::LoggedIn, "the old session stays");
    let keys = h.keys.load(&format!("{id}.keys")).await.unwrap().unwrap();
    assert_eq!(keys.secret.expose(), INVESTOR.secret, "the old secret stays until a login works");
    h.stop().await;
}

#[tokio::test]
async fn c2_the_margin_is_read_at_login_and_the_last_one_stays_after_log_out_and_a_restart() {
    let mut h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    let reads = h.wait_reads(id, "the margin read after the login", |r| r.margin.is_some()).await;
    let margin = reads.margin.as_ref().unwrap();
    assert_eq!(margin.at, ist(tuesday(), 10, 0));
    assert_eq!(margin.value.net_margin_available, rupees("574999.50"), "available = cash + collateral − used");
    assert_eq!(
        (margin.value.cash_available, margin.value.collateral, margin.value.margin_used),
        (rupees("500000.00"), rupees("200000.00"), rupees("125000.50"))
    );
    assert_eq!(h.fake.interactive_stats().balance_reads, 1, "one balance call at login");
    let view = broker_view(id, &reads, None);
    assert_eq!(view.margin.as_ref().map(|m| m.available), Some(rupees("574999.50")));
    assert!(view.orders.is_none() && view.positions.is_none(), "the book is read only while the screen is open");

    h.accounts.log_out(id).await.unwrap();
    let reads = h.accounts.reads(id).unwrap();
    assert!(reads.margin.is_none(), "no session, no margin of this session");
    assert_eq!(reads.last_margin.as_ref().map(|m| m.value.net_margin_available), Some(rupees("574999.50")));

    h.clock.set(ist(tuesday(), 11, 0));
    h.restart().await;
    let reads = h.wait_reads(id, "the last margin from the database", |r| r.last_margin.is_some()).await;
    let last = reads.last_margin.as_ref().unwrap();
    assert_eq!((last.at, last.value.net_margin_available), (ist(tuesday(), 10, 0), rupees("574999.50")));
    let view = broker_view(id, &reads, None);
    assert!(view.margin.is_none());
    assert_eq!(view.last_margin.map(|m| m.read_at), Some(ist(tuesday(), 10, 0)));
    h.stop().await;
}

#[tokio::test]
async fn c2_c3_the_screen_reads_the_margin_every_15_s_and_the_book_every_10_s_for_the_dealers_client() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add_dealer("CLIENT-04").await;
    h.wait_stats("the margin read after the login", |s| s.balance_reads == 1).await;

    h.accounts.keep_reading(id);
    let reads = h.wait_reads(id, "the first book read", |r| r.orders.is_some() && r.positions.is_some()).await;
    let stats = h.fake.interactive_stats();
    assert_eq!((stats.order_book_reads, stats.position_reads, stats.balance_reads), (1, 1, 1));
    assert!(stats.book_clients.iter().all(|c| c.as_deref() == Some("PRETEND02")), "{:?}", stats.book_clients);
    let view = broker_view(id, &reads, None);
    let orders = view.orders.expect("orders");
    let ids: Vec<&str> = orders.rows.iter().map(|o| o.order_id.as_str()).collect();
    assert_eq!(ids, ["1210483328", "1210483327", "1210471190"], "newest first");
    assert!(orders.rows.iter().all(|o| !o.from_app), "rule C4: not from AlgoTrade");
    assert_eq!((orders.rows[0].side, orders.rows[0].filled_quantity), (Some("sell"), 65));
    assert_eq!(orders.rows[2].average_price, None, "a cancelled order filled nothing");
    let positions = view.positions.expect("positions");
    let net: Vec<i64> = positions.rows.iter().map(|p| p.net_quantity).collect();
    assert_eq!(net, [65, -65]);
    assert_eq!(positions.total_mtm, Some(rupees("848.25")));

    h.watch_and_advance(id, 10);
    h.wait_stats("the book read 10 s later", |s| s.order_book_reads == 2 && s.position_reads == 2).await;
    assert_eq!(h.fake.interactive_stats().balance_reads, 1, "the margin comes 15 s after the last one");
    h.watch_and_advance(id, 5);
    h.wait_stats("the margin read 15 s after the login", |s| s.balance_reads == 2).await;

    // the screen closes: its reads stop once the last ask is 15 s old; the minute's session check still reads
    h.clock.set(ist_s(tuesday(), 10, 0, 31));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let quiet = h.fake.interactive_stats();
    assert_eq!((quiet.order_book_reads, quiet.balance_reads), (2, 2), "no reads without the screen");
    h.clock.set(ist(tuesday(), 10, 1));
    let stats = h.wait_stats("the minute's session check", |s| s.balance_reads == 3).await;
    assert_eq!(stats.order_book_reads, 2);
    assert!(stats.balance_clients.iter().all(|c| c.as_deref() == Some("PRETEND02")), "{:?}", stats.balance_clients);
    h.stop().await;
}

#[tokio::test]
async fn c2_a_failed_read_keeps_the_last_values_and_is_tried_again_after_15_s_or_30_s_after_too_many_requests() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.accounts.keep_reading(id);
    h.wait_reads(id, "the first book read", |r| r.orders.is_some()).await;

    let answered = h.fake.interactive_stats().order_book_reads;
    h.fake.fail_next(Call::Orders, Failure::Status(503), 1);
    h.watch_and_advance(id, 10);
    let reads = h.wait_reads(id, "the failed read", |r| !r.failures.is_empty()).await;
    let (kind, failure) = &reads.failures[0];
    assert_eq!(*kind, ReadKind::Orders);
    assert_eq!((failure.attempts, failure.next_try_at), (1, ist_s(tuesday(), 10, 0, 25)), "tried again after 15 s");
    assert_eq!(failure.reason, "the broker refused the read: “Pretend failure” (code e-pretend-0001)");
    assert_eq!(reads.orders.as_ref().map(|o| o.at), Some(ist(tuesday(), 10, 0)), "the last orders stay");
    let view = broker_view(id, &reads, None);
    let failed = view.refresh_failed.expect("the screen says the refresh failed");
    assert_eq!((failed.kinds, failed.next_try_at), (vec![ReadKind::Orders], ist_s(tuesday(), 10, 0, 25)));
    h.wait_logged("broker.read_failed").await;
    assert!(
        h.log_text().await.contains("Pretend failure (e-pretend-0001); next try 10:00:25"),
        "{}",
        h.log_text().await
    );
    assert_eq!(h.accounts.status().accounts[0].state, AccountState::LoggedIn, "the session stays");

    h.watch_and_advance(id, 10);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.interactive_stats().order_book_reads, answered, "not before the retry time");
    h.watch_and_advance(id, 5);
    let reads = h
        .wait_reads(id, "the retry", |r| {
            r.failures.is_empty() && r.orders.as_ref().is_some_and(|o| o.at > ist(tuesday(), 10, 0))
        })
        .await;
    assert!(broker_view(id, &reads, None).refresh_failed.is_none());

    // the margin's next screen read is due 15 s after the one at 10:00:20
    h.fake.fail_next(Call::Balance, Failure::TooManyRequests, 1);
    h.watch_and_advance(id, 10);
    let reads = h.wait_reads(id, "too many requests", |r| r.failures.iter().any(|(k, _)| *k == ReadKind::Margin)).await;
    let (_, failure) = reads.failures.iter().find(|(k, _)| *k == ReadKind::Margin).unwrap();
    assert_eq!(failure.next_try_at, ist_s(tuesday(), 10, 1, 5), "at least 30 s after “too many requests”");
    assert_eq!(reads.margin.as_ref().map(|m| m.at), Some(ist_s(tuesday(), 10, 0, 20)), "the last margin stays");
    let failed_lines = h.logged().await.iter().filter(|e| *e == "broker.read_failed").count();
    assert_eq!(failed_lines, 2, "one session log line per new reason");
    h.stop().await;
}

#[tokio::test]
async fn x2_x3_a_position_row_the_app_cannot_read_fails_the_read_says_why_and_the_last_positions_stay() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.accounts.keep_reading(id);
    let first = h.wait_reads(id, "the first positions read", |r| r.positions.is_some()).await.positions.unwrap();
    assert_eq!(first.value.len(), 2);

    h.fake.set_unknown_positions(1);
    h.watch_and_advance(id, 10);
    let reads = h.wait_reads(id, "the failed read", |r| !r.failures.is_empty()).await;
    let (kind, failure) = &reads.failures[0];
    assert_eq!(*kind, ReadKind::Positions);
    let words = "1 of 2 position rows are in a form this app does not know";
    assert_eq!(failure.reason, format!("the broker’s answer could not be read: {words}"));
    assert_eq!(reads.positions, Some(first), "the last positions stay, with their time");
    h.wait_logged("broker.read_failed").await;
    assert!(h.log_text().await.contains(words), "{}", h.log_text().await);

    h.fake.set_unknown_positions(0);
    h.watch_and_advance(id, 15);
    let read_again = |r: &ReadsSnapshot| r.positions.as_ref().is_some_and(|p| p.at > ist(tuesday(), 10, 0));
    let reads = h.wait_reads(id, "the retry", read_again).await;
    assert!(reads.failures.is_empty());
    h.stop().await;
}

#[tokio::test]
async fn x7_a_refusal_in_the_brokers_other_forms_shows_its_reason() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.accounts.keep_reading(id);
    h.wait_reads(id, "the first book read", |r| r.orders.is_some()).await;
    // The nested form {"err": true, "data": {...}}, then a page of the web server in front of XTS.
    let forms =
        [(Failure::TooSoon, "have reached max limit for"), (Failure::WebPage, "the server answered with a web page")];
    for (n, (failure, words)) in (1..).zip(forms) {
        h.fake.fail_next(Call::Orders, failure, 1);
        h.watch_and_advance(id, 15 * n);
        let failed = |r: &ReadsSnapshot| r.failures.first().is_some_and(|(_, failure)| failure.attempts == n as u32);
        let reads = h.wait_reads(id, words, failed).await;
        assert!(reads.failures[0].1.reason.contains(words), "{}", reads.failures[0].1.reason);
    }
    h.stop().await;
}

#[tokio::test]
async fn b6_a_read_that_finds_the_session_refused_ends_it_with_one_alert() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.accounts.keep_reading(id);
    h.wait_reads(id, "the first book read", |r| r.orders.is_some()).await;
    let mut events = h.bus.subscribe();

    h.fake.end_interactive_sessions();
    h.watch_and_advance(id, 10);
    let status = h.wait_for("ended", |s| matches!(s.accounts[0].state, AccountState::Ended { .. })).await;
    assert_eq!(status.light.level, LightLevel::Error);
    let reads = h.accounts.reads(id).unwrap();
    assert!(reads.margin.is_none() && reads.orders.is_none() && reads.positions.is_none(), "{reads:#?}");
    assert!(reads.last_margin.is_some(), "the last margin stays for the logged-out card");
    match reads.last_check.as_ref().map(|c| &c.result) {
        Some(CheckResult::Ended { reason }) => assert!(reason.contains("e-session-0002"), "{reason}"),
        other => panic!("expected an ended session, got {other:?}"),
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let titles = notices(&mut events);
    assert_eq!(titles.iter().filter(|t| *t == "The broker ended CLIENT-04’s session").count(), 1, "{titles:?}");
    let ended = h.logged().await.iter().filter(|e| *e == "broker_session.ended").count();
    assert_eq!(ended, 1);

    let answered = h.fake.interactive_stats().order_book_reads;
    h.watch_and_advance(id, 10);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.interactive_stats().order_book_reads, answered, "no reads without a session");
    assert!(h.accounts.reads(id).unwrap().running.is_empty());

    // the next login starts a new session: the refused check was the old session's
    let start = window(h.accounts.log_in(id).await.unwrap());
    h.return_from(&start, INVESTOR).await;
    let reads = h.wait_reads(id, "the new session's margin", |r| r.margin.is_some()).await;
    assert!(reads.last_check.is_none(), "{:?}", reads.last_check);
    h.stop().await;
}

#[tokio::test]
async fn c1_check_margin_and_try_now_read_at_once_and_need_a_session() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.wait_reads(id, "the margin read after the login", |r| r.margin.is_some()).await;

    h.accounts.check_margin(id).await.unwrap();
    assert_eq!(h.fake.interactive_stats().balance_reads, 1, "not within 2 s of the last balance call");
    h.clock.advance(SignedDuration::from_secs(3));
    h.accounts.check_margin(id).await.unwrap();
    assert_eq!(h.fake.interactive_stats().balance_reads, 2);
    assert_eq!(h.accounts.reads(id).unwrap().margin.map(|m| m.at), Some(ist_s(tuesday(), 10, 0, 3)));

    h.accounts.refresh_now(id).await.unwrap();
    let stats = h.fake.interactive_stats();
    assert_eq!((stats.balance_reads, stats.order_book_reads, stats.position_reads), (2, 1, 1));
    let reads = h.accounts.reads(id).unwrap();
    assert!(reads.orders.is_some() && reads.positions.is_some(), "answered once the reads ended");

    h.fake.set_book(Book::Empty);
    h.clock.advance(SignedDuration::from_secs(3));
    h.accounts.refresh_now(id).await.unwrap();
    let view = broker_view(id, &h.accounts.reads(id).unwrap(), None);
    assert!(view.orders.is_some_and(|o| o.rows.is_empty()));
    assert!(view.positions.is_some_and(|p| p.rows.is_empty() && p.total_mtm == Some(Decimal::ZERO)));

    h.accounts.log_out(id).await.unwrap();
    let out = h.accounts.check_margin(id).await.unwrap_err();
    assert_eq!((out.status, out.code.as_str()), (409, "accounts.not_logged_in"));
    assert_eq!(out.detail, "CLIENT-04 is not logged in. Log in first: the login needs your password and TOTP.");
    let unknown = h.accounts.refresh_now(Uuid::new_v4()).await.unwrap_err();
    assert_eq!((unknown.status, unknown.code.as_str()), (404, "accounts.not_found"));
    h.stop().await;
}

#[tokio::test]
async fn b6_the_minute_check_counts_a_margin_read_under_way_so_the_broker_gets_one_balance_call() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let id = h.add("CLIENT-04", INVESTOR).await.accounts[0].account_id;
    h.wait_reads(id, "the margin read after the login", |r| r.margin.is_some()).await;
    h.clock.set(ist_s(tuesday(), 10, 0, 58));
    h.fake.fail_next(Call::Balance, Failure::Delay(Duration::from_millis(500)), 1);

    let check = async {
        h.wait_reads(id, "the slow margin read", |r| r.running.contains(&ReadKind::Margin)).await;
        h.clock.set(ist(tuesday(), 10, 1));
    };
    let (answer, ()) = tokio::join!(h.accounts.check_margin(id), check);
    answer.unwrap();
    let reads =
        h.wait_reads(id, "the check", |r| r.last_check.as_ref().is_some_and(|c| c.at == ist(tuesday(), 10, 1))).await;
    assert_eq!(reads.last_check.map(|c| c.result), Some(CheckResult::Valid));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.interactive_stats().balance_reads, 2, "login, then one read that was also the check");
    h.stop().await;
}

#[tokio::test]
async fn c6_the_days_last_session_check_writes_the_margin_to_the_session_log() {
    let h = Harness::start(ist(tuesday(), 15, 58)).await;
    h.add("CLIENT-04", INVESTOR).await;
    h.clock.set(ist(tuesday(), 15, 59));
    h.wait_stats("the 15:59 check", |s| s.balance_reads == 2).await;
    assert!(!h.logged().await.iter().any(|e| e == "broker_session.margin_read"), "not before the last check");
    h.clock.set(ist(tuesday(), 16, 0));
    h.wait_logged("broker_session.margin_read").await;
    let log = h.log_text().await;
    assert!(log.contains("last read of the day: ₹5,74,999.50 available"), "{log}");
    h.stop().await;
}

/// Since part 9a the pretend broker takes orders for the live runs' tests (brief ALG-9), but only within a session:
/// a call without one is refused, the routes the app never uses (modify, bracket and cover orders, cancel all,
/// position conversion) do not exist, and every try is counted, so a paper trading test can check that none came
/// (brief ALG-8 H1).
#[tokio::test]
async fn e1_the_pretend_broker_counts_every_order_call_and_takes_none_without_a_session() {
    let h = Harness::start(ist(tuesday(), 10, 0)).await;
    let tls = tls::client_config().unwrap();
    let client = reqwest::Client::builder().tls_backend_preconfigured((*tls).clone()).build().unwrap();
    let base = h.fake.server_address();
    for (method, path, refused) in [
        (reqwest::Method::POST, "/interactive/orders", 400),
        (reqwest::Method::PUT, "/interactive/orders", 405),
        (reqwest::Method::DELETE, "/interactive/orders", 400),
        (reqwest::Method::POST, "/interactive/orders/bracket", 404),
        (reqwest::Method::POST, "/interactive/orders/cover", 404),
        (reqwest::Method::DELETE, "/interactive/orders/cancelall", 404),
        (reqwest::Method::POST, "/interactive/portfolio/positions/convert", 404),
    ] {
        let answer = client.request(method.clone(), format!("{base}{path}")).send().await.unwrap();
        assert_eq!(answer.status().as_u16(), refused, "{method} {path}");
    }
    assert_eq!(h.fake.interactive_stats().order_calls, 7);
    assert!(h.fake.placed_orders().is_empty(), "no order is taken without a session");
    h.stop().await;
}

/// Brief ALG-12: the API version on the account's form, sent by every host lookup of its logins.
mod api_version {
    use super::*;

    /// The history's words for the account, newest first.
    async fn history(h: &Harness) -> Vec<(String, String)> {
        h.accounts.history().await.unwrap().into_iter().map(|row| (row.event, row.detail)).collect()
    }

    async fn saved_version(h: &Harness) -> Option<String> {
        sqlx::query_scalar("SELECT api_version FROM client_account").fetch_one(&h.pool).await.unwrap()
    }

    #[tokio::test]
    async fn v1_v3_both_host_lookups_send_the_typed_version_and_the_account_keeps_it() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let status = h.add("CLIENT-01", INVESTOR).await;
        assert_eq!(status.accounts[0].state, AccountState::LoggedIn);
        assert_eq!(status.accounts[0].api_version.as_deref(), Some("interactive_1.0.1"));
        let sent = h.fake.interactive_stats().host_lookup_versions;
        assert_eq!(sent, [Some(API_VERSION.to_owned()), Some(API_VERSION.to_owned())], "before and after the page");
        assert_eq!(saved_version(&h).await.as_deref(), Some("interactive_1.0.1"));
        let added = history(&h).await.into_iter().find(|(event, _)| event == "client_account.added").unwrap();
        assert_eq!(
            added.1,
            format!("XTS, {}, API version interactive_1.0.1; log in with the broker’s page", h.fake.server_address())
        );
        h.stop().await;
    }

    #[tokio::test]
    async fn v4_an_empty_version_sends_the_host_lookup_without_one() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let request = AddAccount { api_version: "  ".to_owned(), ..h.request("CLIENT-01", INVESTOR, INVESTOR.secret) };
        let start = window(h.accounts.add(request).await.unwrap());
        let status = h.return_from(&start, INVESTOR).await;
        assert_eq!(status.accounts[0].state, AccountState::LoggedIn, "the pretend XTS takes a lookup without one");
        assert_eq!(status.accounts[0].api_version, None);
        assert_eq!(h.fake.interactive_stats().host_lookup_versions, [None, None]);
        assert_eq!(saved_version(&h).await, None);
        h.stop().await;
    }

    #[tokio::test]
    async fn v7_a_version_the_broker_refuses_keeps_nothing_and_says_to_check_the_server_and_the_version() {
        let h = Harness::start(ist(tuesday(), 9, 11)).await;
        let request = AddAccount {
            api_version: "interactive_1.0.2".to_owned(),
            ..h.request("CLIENT-01", INVESTOR, INVESTOR.secret)
        };
        let problem = h.accounts.add(request).await.unwrap_err();
        assert_eq!(problem.code, "accounts.host_lookup_refused");
        assert_eq!(
            problem.detail,
            "Login refused. The broker said: “HostLookUp failed, Specified interactive_1.0.2 not found”. Nothing was \
             kept. Check the server address and the API version."
        );
        assert_eq!(h.fake.interactive_stats().host_lookup_versions, [Some("interactive_1.0.2".to_owned())]);
        assert_eq!(h.saved_accounts().await, 0);
        assert!(h.audited().await.is_empty(), "nothing to audit: nothing was kept");
        assert_eq!(h.logged().await, ["broker_login.failed"]);
        assert_eq!(
            h.log_text().await,
            "the broker refused the host lookup with API version interactive_1.0.2: “HostLookUp failed, Specified \
             interactive_1.0.2 not found” (e-hostlookup-0002)"
        );
        h.stop().await;
    }

    #[tokio::test]
    async fn v5_a_version_with_a_space_is_refused_under_its_field_before_any_call() {
        let h = Harness::start(ist(tuesday(), 9, 11)).await;
        let request = AddAccount {
            api_version: "interactive 1.0.1".to_owned(),
            ..h.request("CLIENT-01", INVESTOR, INVESTOR.secret)
        };
        let problem = h.accounts.add(request).await.unwrap_err();
        assert_eq!(problem.code, "accounts.invalid_api_version");
        assert_eq!(
            problem.detail,
            "Use only letters, digits, dots, underscores and hyphens, such as interactive_1.0.1."
        );
        assert!(h.fake.interactive_stats().host_lookup_versions.is_empty(), "nothing was sent");
        assert!(h.logged().await.is_empty());
        h.stop().await;
    }

    #[tokio::test]
    async fn v6_edit_saves_a_new_version_at_once_the_session_stays_and_the_next_login_sends_it() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let id = h.add("CLIENT-01", INVESTOR).await.accounts[0].account_id;
        let edit = |version: &str| EditAccount {
            account_id: id,
            name: "CLIENT-01".to_owned(),
            server: h.fake.server_address(),
            api_version: Some(version.to_owned()),
            login_method: None,
            log_in_by_itself: None,
            key: None,
            secret: None,
            return_url: RETURN_URL.to_owned(),
            algo: None,
        };

        let refused = h.accounts.edit(edit("interactive 1.0.3")).await.unwrap_err();
        assert_eq!(refused.code, "accounts.invalid_api_version");
        assert_eq!(h.accounts.status().accounts[0].api_version.as_deref(), Some("interactive_1.0.1"), "unchanged");

        let started = h.accounts.edit(edit("interactive_1.0.3")).await.unwrap();
        assert!(started.is_none(), "a new version needs no login");
        let account = &h.accounts.status().accounts[0];
        assert_eq!(account.api_version.as_deref(), Some("interactive_1.0.3"));
        assert_eq!(account.state, AccountState::LoggedIn, "today's session stays");
        assert_eq!(saved_version(&h).await.as_deref(), Some("interactive_1.0.3"));
        let (event, detail) = history(&h).await.into_iter().next().unwrap();
        assert_eq!(
            (event.as_str(), detail.as_str()),
            ("client_account.changed", "API version interactive_1.0.1 → interactive_1.0.3")
        );
        let lookups = h.fake.interactive_stats().host_lookup_versions.len();

        // the pretend XTS takes only interactive_1.0.1: the next login sends the new name and is refused
        let problem = h.accounts.log_in(id).await.unwrap_err();
        assert_eq!(problem.code, "accounts.host_lookup_refused");
        assert!(problem.detail.contains("Specified interactive_1.0.3 not found"), "{}", problem.detail);
        let sent = h.fake.interactive_stats().host_lookup_versions;
        assert_eq!(sent[lookups..], [Some("interactive_1.0.3".to_owned())]);
        assert_eq!(h.accounts.status().accounts[0].state, AccountState::LoggedIn, "the refused login changes nothing");

        assert!(h.accounts.edit(edit(API_VERSION)).await.unwrap().is_none());
        let start = window(h.accounts.log_in(id).await.unwrap());
        let status = h.return_from(&start, INVESTOR).await;
        assert_eq!(status.accounts[0].state, AccountState::LoggedIn);
        let sent = h.fake.interactive_stats().host_lookup_versions;
        assert_eq!(sent[sent.len() - 2..], [Some(API_VERSION.to_owned()), Some(API_VERSION.to_owned())]);
        h.stop().await;
    }

    #[tokio::test]
    async fn v8_an_account_saved_before_the_api_version_keeps_interactive_1_0_2() {
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        let pool = PgPoolOptions::new().max_connections(2).connect_with(db_options(&database)).await.unwrap();
        // the database as release 0.3.0 left it, with one account
        sqlx::migrate!("./migrations").run_to(10, &pool).await.unwrap();
        sqlx::query(
            "INSERT INTO client_account (account_id, name, provider, server_url, return_url, client_code, key_kind) \
             VALUES ($1, 'CLIENT-01', 'xts', 'https://xts.examplebroker.in', $2, 'DEMO101', 'investor')",
        )
        .bind(Uuid::new_v4())
        .bind(RETURN_URL)
        .execute(&pool)
        .await
        .unwrap();

        db::migrate(&pool).await.unwrap();
        let version: Option<String> =
            sqlx::query_scalar("SELECT api_version FROM client_account").fetch_one(&pool).await.unwrap();
        assert_eq!(version.as_deref(), Some("interactive_1.0.2"), "the version it logged in with");
        let refused = sqlx::query("UPDATE client_account SET api_version = 'interactive 1.0.1'").execute(&pool).await;
        assert!(refused.is_err(), "the database keeps only what rule V5 allows");
        pool.close().await;
        drop_database(&mut admin, &database).await;
    }
}

/// Brief ALG-13 (decision 0042): "Log in with: Key and secret": the host lookup and the session login with source WEBAPI
/// follow the answer at once, with no login window.
mod key_and_secret {
    use super::*;

    /// What the session login with the key and secret alone sends (W4): never an access token.
    fn key_and_secret_request() -> SessionRequest {
        let fields = ["appKey", "secretKey", "source", "uniqueKey"].map(str::to_owned).to_vec();
        SessionRequest { fields, source: Some("WEBAPI".to_owned()) }
    }

    /// The login that `started` began, once it has ended.
    async fn ended(h: &Harness, started: &Started) -> AccountsStatus {
        let login_id = started.status.login.as_ref().expect("the answer shows the login under way").login_id;
        h.wait_for("the login ended", |s| s.last_login.as_ref().is_some_and(|o| o.login_id == login_id)).await
    }

    async fn history(h: &Harness) -> Vec<(String, String)> {
        h.accounts.history().await.unwrap().into_iter().map(|row| (row.event, row.detail)).collect()
    }

    async fn saved_way(h: &Harness) -> (String, String) {
        sqlx::query_as("SELECT login_method, return_url FROM client_account").fetch_one(&h.pool).await.unwrap()
    }

    fn edit(h: &Harness, id: Uuid, login_method: &str) -> EditAccount {
        EditAccount {
            account_id: id,
            name: "CLIENT-01".to_owned(),
            server: h.fake.server_address(),
            api_version: None,
            login_method: Some(login_method.to_owned()),
            log_in_by_itself: None,
            key: None,
            secret: None,
            // the form hides the Return URL for the key and secret (W5): what it sends is not read
            return_url: String::new(),
            algo: None,
        }
    }

    #[tokio::test]
    async fn w1_w4_add_logs_in_with_the_key_and_secret_and_source_webapi_with_no_window_and_no_access_token() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let started = h.accounts.add(h.key_request("CLIENT-01", INVESTOR, INVESTOR.secret)).await.unwrap();
        assert!(started.window.is_none(), "no login window (W5)");
        let login = started.status.login.as_ref().expect("the answer's status has the login under way");
        let server = h.fake.server_address().trim_start_matches("http://").to_owned();
        assert_eq!(login.stage, LoginStage::LoggingIn { server });
        assert_eq!(login.page_host, None, "no page");

        let status = ended(&h, &started).await;
        assert!(status.login.is_none());
        let account = &status.accounts[0];
        assert_eq!((account.state.clone(), account.login_method), (AccountState::LoggedIn, LoginMethod::KeyAndSecret));
        assert_eq!((account.client_code.as_str(), account.key_kind), ("PRETEND01", KeyKind::Investor));
        let stats = h.fake.interactive_stats();
        assert_eq!(stats.host_lookups, 1, "one host lookup (W4)");
        assert_eq!((stats.login_pages, stats.page_logins), (0, 0), "nothing typed at the broker");
        assert_eq!(stats.session_requests, [key_and_secret_request()]);
        assert_eq!(
            saved_way(&h).await,
            ("key_and_secret".to_owned(), RETURN_URL.to_owned()),
            "a new account keeps the suggested return URL for a later switch to the page (W5)"
        );
        let id = account.account_id;
        let keys = h.keys.load(&format!("{id}.keys")).await.unwrap().expect("kept once the login worked (A4)");
        assert_eq!((keys.key.expose(), keys.secret.expose()), (INVESTOR.key, INVESTOR.secret));

        assert_eq!(h.audited().await, ["client_account.added", "client_account.keys_saved", "broker.logged_in"]);
        let audit = h.audit_text().await;
        assert!(audit.contains(r#""login_method": "key_and_secret""#), "the added entry carries the way (W11)");
        assert_eq!(h.logged().await, ["broker_login.started", "broker_login.finished"]);
        let log = h.log_text().await;
        assert!(log.starts_with("for CLIENT-01; with the key and secret | "), "{log}");
        for text in [&audit, &log] {
            for secret in [INVESTOR.key, INVESTOR.secret, "pretend-session-", "pretend-unique-"] {
                assert!(!text.contains(secret), "no {secret} in the audit or session log (E3)");
            }
        }
        let added = history(&h).await.into_iter().find(|(event, _)| event == "client_account.added").unwrap();
        assert_eq!(
            added.1,
            format!("XTS, {}, API version interactive_1.0.1; log in with key and secret", h.fake.server_address())
        );

        // the daily login (W4, W8): a press of Log in, again with no page
        h.clock.set(ist(date(2026, 12, 16), 8, 50));
        let started = h.accounts.log_in(id).await.unwrap();
        assert!(started.window.is_none());
        let status = ended(&h, &started).await;
        assert!(matches!(status.last_login.as_ref().map(|o| &o.result), Some(LoginResult::LoggedIn { .. })));
        assert_eq!(h.fake.interactive_stats().session_requests, [key_and_secret_request(), key_and_secret_request()]);
        h.stop().await;
    }

    #[tokio::test]
    async fn w6_a_refused_key_or_version_says_why_after_the_answer_and_keeps_nothing() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let started = h.accounts.add(h.key_request("CLIENT-01", INVESTOR, "not-the-secret")).await.unwrap();
        let (code, detail) = failed_code(&ended(&h, &started).await);
        assert_eq!(code, "accounts.login_refused");
        assert_eq!(
            detail,
            "Login refused. The broker said: “Invalid appKey or secretKey”. Nothing was kept. Check that these are the \
             Interactive API key and secret, not the Market Data ones."
        );
        assert_eq!(h.saved_accounts().await, 0);
        assert!(h.audited().await.is_empty(), "nothing to audit: nothing was kept");
        assert_eq!(h.logged().await, ["broker_login.started", "broker_login.failed"]);
        assert!(h.keys.load(&format!("{}.keys", Uuid::nil())).await.unwrap().is_none());

        // the host lookup runs after the answer too: its refusal is the login's end, in rule V7's words
        let request = AddAccount {
            api_version: "interactive_1.0.2".to_owned(),
            ..h.key_request("CLIENT-01", INVESTOR, INVESTOR.secret)
        };
        let started = h.accounts.add(request).await.unwrap();
        let (code, detail) = failed_code(&ended(&h, &started).await);
        assert_eq!(code, "accounts.host_lookup_refused");
        assert!(detail.ends_with("Check the server address and the API version."), "{detail}");
        assert_eq!(h.fake.interactive_stats().session_requests.len(), 1, "no session login after a refused lookup");
        assert_eq!(h.saved_accounts().await, 0);
        h.stop().await;
    }

    #[tokio::test]
    async fn w10_a_dealer_key_with_one_client_lists_it_and_save_account_keeps_it() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        // the owner's key: a dealer key with one client and no BSE F&O (his test of 2026-12-18)
        h.fake.set_segments(&["NSECM", "NSEFO"]);
        let started =
            h.accounts.add(h.key_request("CLIENT-01", ONE_CLIENT_DEALER, ONE_CLIENT_DEALER.secret)).await.unwrap();
        let login_id = started.status.login.as_ref().unwrap().login_id;
        let status = h
            .wait_for("the client choice", |s| {
                s.login
                    .as_ref()
                    .is_some_and(|l| l.login_id == login_id && matches!(l.stage, LoginStage::PickClient { .. }))
            })
            .await;
        assert_eq!(
            status.login.as_ref().unwrap().stage,
            LoginStage::PickClient { client_codes: vec!["PRETEND03".to_owned()] }
        );
        assert!(status.accounts.is_empty(), "nothing is kept before Save account");
        let status = h.accounts.pick_client(login_id, "PRETEND03".to_owned()).await.unwrap();
        let account = &status.accounts[0];
        assert_eq!((account.client_code.as_str(), account.key_kind), ("PRETEND03", KeyKind::Dealer));
        assert_eq!(account.cannot_trade, ["BSE F&O"], "rule C7 as today");
        assert_eq!(h.fake.interactive_stats().session_requests, [key_and_secret_request()]);
        h.stop().await;
    }

    #[tokio::test]
    async fn w7_edit_switches_the_way_at_once_with_an_audit_entry_the_session_stays_and_the_next_login_uses_it() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let id = h.add("CLIENT-01", INVESTOR).await.accounts[0].account_id;
        assert_eq!(h.accounts.status().accounts[0].login_method, LoginMethod::BrokerPage, "added with the page");

        let invalid = h.accounts.edit(edit(&h, id, "oauth")).await.unwrap_err();
        assert_eq!(invalid.code, "accounts.invalid_login_method");
        assert!(h.accounts.edit(edit(&h, id, "key_and_secret")).await.unwrap().is_none(), "saved, no login");
        let account = &h.accounts.status().accounts[0];
        assert_eq!(account.login_method, LoginMethod::KeyAndSecret);
        assert_eq!(account.state, AccountState::LoggedIn, "today's session stays");
        assert_eq!(saved_way(&h).await, ("key_and_secret".to_owned(), RETURN_URL.to_owned()), "return URL kept (W5)");
        let (event, detail) = history(&h).await.into_iter().next().unwrap();
        assert_eq!(
            (event.as_str(), detail.as_str()),
            ("client_account.changed", "log in with the broker’s page → key and secret"),
            "the preview's words"
        );

        let pages = h.fake.interactive_stats().login_pages;
        let started = h.accounts.log_in(id).await.unwrap();
        assert!(started.window.is_none(), "the next login uses the new way");
        let status = ended(&h, &started).await;
        assert!(matches!(status.last_login.as_ref().map(|o| &o.result), Some(LoginResult::LoggedIn { .. })));
        let stats = h.fake.interactive_stats();
        assert_eq!((stats.login_pages, stats.session_requests.last()), (pages, Some(&key_and_secret_request())));

        // and back to the page: its Return URL is read again
        let mut back = edit(&h, id, "broker_page");
        back.return_url = "https://other.invalid/return".to_owned();
        assert!(h.accounts.edit(back).await.unwrap().is_none());
        assert_eq!(saved_way(&h).await, ("broker_page".to_owned(), "https://other.invalid/return".to_owned()));
        let start = window(h.accounts.log_in(id).await.unwrap());
        assert_eq!(start.page().path(), "/interactive/thirdparty");
        h.stop().await;
    }

    #[tokio::test]
    async fn w7_link_again_keeps_the_way_once_its_login_works() {
        let h = Harness::start(ist(tuesday(), 9, 12)).await;
        let id = h.add("CLIENT-01", INVESTOR).await.accounts[0].account_id;
        h.accounts.unlink(id).await.unwrap();
        let started = h
            .accounts
            .link_again(LinkAgain {
                account_id: id,
                server: h.fake.server_address(),
                api_version: API_VERSION.to_owned(),
                login_method: "key_and_secret".to_owned(),
                log_in_by_itself: false,
                key: Secret::new(INVESTOR.key),
                secret: Secret::new(INVESTOR.secret),
                return_url: String::new(),
            })
            .await
            .unwrap();
        assert!(started.window.is_none());
        let status = ended(&h, &started).await;
        let account = &status.accounts[0];
        assert_eq!((account.state.clone(), account.login_method), (AccountState::LoggedIn, LoginMethod::KeyAndSecret));
        assert!(!account.log_in_by_itself, "the switch as you set it (brief ALG-25 J11)");
        let changed = history(&h).await.into_iter().find(|(event, _)| event == "client_account.changed").unwrap();
        assert_eq!(
            changed.1,
            "log in with the broker’s page → key and secret; log in by itself: on to off; linked again"
        );
        h.stop().await;
    }

    #[tokio::test]
    async fn w3_an_account_saved_before_alg_13_keeps_the_brokers_page() {
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        let pool = PgPoolOptions::new().max_connections(2).connect_with(db_options(&database)).await.unwrap();
        // the database as release 0.3.2 left it, with one account
        sqlx::migrate!("./migrations").run_to(11, &pool).await.unwrap();
        sqlx::query(
            "INSERT INTO client_account (account_id, name, provider, server_url, return_url, client_code, key_kind, \
             api_version) VALUES ($1, 'CLIENT-01', 'xts', 'https://xts.examplebroker.in', $2, 'DEMO101', 'investor', \
             'interactive_1.0.1')",
        )
        .bind(Uuid::new_v4())
        .bind(RETURN_URL)
        .execute(&pool)
        .await
        .unwrap();

        db::migrate(&pool).await.unwrap();
        let way: String = sqlx::query_scalar("SELECT login_method FROM client_account").fetch_one(&pool).await.unwrap();
        assert_eq!(way, "broker_page", "the login it was made with");
        let refused = sqlx::query("UPDATE client_account SET login_method = 'oauth'").execute(&pool).await;
        assert!(refused.is_err(), "the database keeps only the two ways");
        let unnamed = sqlx::query(
            "INSERT INTO client_account (account_id, name, provider, server_url, return_url, client_code, key_kind, \
             log_in_by_itself) VALUES ($1, 'CLIENT-02', 'xts', 'https://xts.examplebroker.in', $2, 'DEMO102', \
             'investor', true)",
        )
        .bind(Uuid::new_v4())
        .bind(RETURN_URL)
        .execute(&pool)
        .await;
        assert!(unnamed.is_err(), "from 0012 on, every account saved names its way");
        pool.close().await;
        drop_database(&mut admin, &database).await;
    }
}
