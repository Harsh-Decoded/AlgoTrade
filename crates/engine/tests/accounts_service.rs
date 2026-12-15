//! The client accounts service against the pretend XTS and a throwaway database (brief ALG-6 part 6a test plan;
//! addendum G.3 and G.5): adding an account with its first login on the pretend broker page, a refused, cancelled or
//! timed-out login, the token forms of the return address, a dealer key, one key per account, the morning reminders, a
//! restart that reuses the day's session, a session the broker ends, log out, unlink and link again, the segment check
//! and Edit. The clock is a test clock, so every timer runs when the test moves it. Needs `just db-up`; `just test`
//! loads APP_DB_PASSWORD from .env.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::market_time::ist_timestamp;
use engine::accounts::{
    AccountState, Accounts, AccountsDeps, AccountsStatus, AddAccount, CancelReason, EditAccount, LinkAgain,
    LoginResult, LoginStage, LoginStart,
};
use engine::brokers::xts::interactive::KeyKind;
use engine::clock::{Clock, ManualClock};
use engine::events::{EngineEvent, EventBus};
use engine::instruments::calendar::Calendar;
use engine::market_data::LightLevel;
use engine::platform::config::{Secret, TradingMode};
use engine::platform::keystore::{KeyStore, KeyStoreKind};
use engine::platform::{db, tls};
use fake_xts::{Call, DEALER, Dataset, Failure, FakeXts, INVESTOR, PretendKey, ReturnForm};
use jiff::civil::{Date, date, time};
use jiff::{SignedDuration, Timestamp};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection as _, PgConnection, PgPool};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use uuid::Uuid;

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
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        admin.close().await.unwrap();
        let pool = PgPoolOptions::new().max_connections(5).connect_with(db_options(&database)).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let fake = FakeXts::start(Dataset::standard(monday())).await.unwrap();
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
        let drop = format!("DROP DATABASE {} WITH (FORCE)", self.database);
        sqlx::raw_sql(sqlx::AssertSqlSafe(drop)).execute(&mut admin).await.unwrap();
    }

    fn request(&self, name: &str, key: PretendKey, secret: &str) -> AddAccount {
        AddAccount {
            provider: "xts".to_owned(),
            name: name.to_owned(),
            server: self.fake.server_address(),
            key: Secret::new(key.key),
            secret: Secret::new(secret),
            return_url: RETURN_URL.to_owned(),
        }
    }

    /// "Add account", then the person's login on the pretend broker page.
    async fn add(&self, name: &str, key: PretendKey) -> AccountsStatus {
        let start = self.accounts.add(self.request(name, key, key.secret)).await.unwrap();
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

#[tokio::test]
async fn a4_b2_add_logs_in_on_the_broker_page_and_keeps_keys_and_session_only_in_the_key_store() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    assert_eq!(h.accounts.status().light.text, "Broker: no client account yet");

    let start = h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap();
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
async fn edge_a_wrong_secret_is_refused_with_the_brokers_words_and_nothing_is_kept() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let start = h.accounts.add(h.request("CLIENT-04", INVESTOR, "not-the-secret")).await.unwrap();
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
    let start = h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap();
    let (_, detail) = failed_code(&h.return_from(&start, INVESTOR).await);
    assert!(detail.ends_with("Check that this PC’s public IP is the static IP registered with the key."), "{detail}");
    h.stop().await;
}

#[tokio::test]
async fn edge_closing_the_login_window_or_waiting_ten_minutes_cancels_and_keeps_nothing() {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let start = h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap();
    let status = h.accounts.cancel_login(start.login_id, CancelReason::WindowClosed).await.unwrap();
    assert!(matches!(
        status.last_login.as_ref().map(|outcome| &outcome.result),
        Some(LoginResult::Cancelled { reason: CancelReason::WindowClosed })
    ));
    assert!(status.accounts.is_empty() && status.login.is_none());
    let late =
        h.accounts.login_returned(start.login_id, h.fake.return_address(start.page(), "PRETEND01").unwrap()).await;
    assert_eq!(late.unwrap_err().code, "accounts.no_login", "a return after the cancel is refused");

    let again = h.accounts.add(h.request("CLIENT-04", INVESTOR, INVESTOR.secret)).await.unwrap();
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
        let start = h.accounts.log_in(id).await.unwrap();
        let status = h.return_from(&start, INVESTOR).await;
        assert!(
            matches!(status.last_login.as_ref().map(|o| &o.result), Some(LoginResult::LoggedIn { .. })),
            "{form:?}: {:#?}",
            status.last_login
        );
    }
    h.fake.set_return_form(ReturnForm::BrokerError);
    let start = h.accounts.log_in(id).await.unwrap();
    let (code, detail) = failed_code(&h.return_from(&start, INVESTOR).await);
    assert_eq!(code, "accounts.login_refused");
    assert!(detail.contains("“Login not allowed for this app”"), "{detail}");
    h.fake.set_return_form(ReturnForm::NoToken);
    let start = h.accounts.log_in(id).await.unwrap();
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
    let start = h.accounts.add(h.request("CLIENT-04", DEALER, DEALER.secret)).await.unwrap();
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
    let _waiting = h.accounts.add(h.request("CLIENT-07", DEALER, DEALER.secret)).await.unwrap();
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

    let start = h
        .accounts
        .link_again(LinkAgain {
            account_id: id,
            server: h.fake.server_address(),
            key: Secret::new(INVESTOR.key),
            secret: Secret::new(INVESTOR.secret),
            return_url: RETURN_URL.to_owned(),
        })
        .await
        .unwrap();
    let status = h.return_from(&start, INVESTOR).await;
    assert_eq!(status.accounts[0].state, AccountState::LoggedIn);
    assert!(status.accounts[0].unlinked_at.is_none());
    assert!(h.audited().await.iter().any(|e| e == "client_account.changed"), "linking again is audited");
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
        key: None,
        secret: secret.map(Secret::new),
        return_url: RETURN_URL.to_owned(),
    };
    let renamed = h.accounts.edit(edit("CLIENT-05", None)).await.unwrap();
    assert!(renamed.is_none(), "a new name needs no login");
    assert_eq!(h.accounts.status().accounts[0].name, "CLIENT-05");
    assert!(h.audited().await.iter().any(|e| e == "client_account.changed"));

    let start =
        h.accounts.edit(edit("CLIENT-05", Some("a-wrong-secret"))).await.unwrap().expect("a new secret logs in");
    let status = h.return_from(&start, INVESTOR).await;
    assert_eq!(failed_code(&status).0, "accounts.login_refused");
    assert_eq!(status.accounts[0].state, AccountState::LoggedIn, "the old session stays");
    let keys = h.keys.load(&format!("{id}.keys")).await.unwrap().unwrap();
    assert_eq!(keys.secret.expose(), INVESTOR.secret, "the old secret stays until a login works");
    h.stop().await;
}
