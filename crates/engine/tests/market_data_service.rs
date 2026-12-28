//! The Market Data service against the pretend XTS and a throwaway database (brief ALG-5 parts 5b and 5c test plans;
//! brief ALG-15; addendum G.3 and G.5): set-up, logins at start and 08:25, ended sessions, the stream's reconnects,
//! the day's list at 08:30 and its retries, picks within the subscription limit, their requests of at most 100
//! instruments sent 10 seconds apart and again when refused, a restart, stale prices, the window that follows spot,
//! prices that do not move after the open, a stream down in market hours and Check now. The clock is a test clock, so
//! every timer runs at once when the test moves it, and the pretend prices carry its time. Needs `just db-up`;
//! `just test` loads APP_DB_PASSWORD from .env.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::instruments::{Exchange, InstrumentKey};
use domain::market_time::ist_timestamp;
use engine::clock::{Clock, ManualClock};
use engine::events::{EngineEvent, EventBus};
use engine::instruments::calendar::Calendar;
use engine::market_data::{
    CheckState, Connection, LightLevel, ListView, MarketData, MarketDataDeps, MarketDataStatus, PricesHealth,
    Readiness, RequestProblem, SetUp, StreamView,
};
use engine::platform::config::{Secret, TradingMode};
use engine::platform::keystore::{KeyStore, KeyStoreKind};
use engine::platform::{db, tls};
use fake_xts::{Call, Dataset, Failure, FakeXts, KEY, SECRET, USER_ID};
use jiff::civil::{Date, date, time};
use jiff::{SignedDuration, Timestamp};
use rust_decimal_macros::dec;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection as _, PgConnection, PgPool};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use uuid::Uuid;

const DEV_PORT: u16 = 54329;
/// Monday 14 Dec 2026, a trading day in the 2026 calendar file.
const MONDAY: (i16, i8, i8) = (2026, 12, 14);
const WAIT: Duration = Duration::from_secs(10);

fn monday() -> Date {
    date(MONDAY.0, MONDAY.1, MONDAY.2)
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

/// The service on its own database, list folder, key store, test clock and pretend XTS.
struct Harness {
    fake: FakeXts,
    clock: Arc<ManualClock>,
    keys: KeyStore,
    pool: PgPool,
    bus: EventBus,
    list_dir: PathBuf,
    database: String,
    md: MarketData,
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
        // The pretend prices carry the test clock's time, as real ones carry the exchange's (rule P7).
        let prices_clock = Arc::clone(&clock);
        fake.set_time_source(move || prices_clock.now());
        let keys = KeyStore::new(KeyStoreKind::Memory, "Engine test");
        let bus = EventBus::new();
        let list_dir = std::env::temp_dir().join(format!("market-data-test-{}", Uuid::new_v4().simple()));
        let (md, task) = start_service(&pool, &clock, &keys, &bus, &list_dir);
        Self { fake, clock, keys, pool, bus, list_dir, database, md, task }
    }

    /// Stops the service and starts a new one on the same database, key store and list folder, as a restart of the
    /// app would.
    async fn restart(&mut self) {
        self.md.stop().await;
        (&mut self.task).await.unwrap();
        let (md, task) = start_service(&self.pool, &self.clock, &self.keys, &self.bus, &self.list_dir);
        self.md = md;
        self.task = task;
    }

    async fn stop(self) {
        self.md.stop().await;
        self.task.await.unwrap();
        self.pool.close().await;
        let mut admin = admin().await;
        drop_database(&mut admin, &self.database).await;
        let _ = std::fs::remove_dir_all(&self.list_dir);
    }

    fn request(&self, secret: &str) -> SetUp {
        SetUp {
            provider: "xts".to_owned(),
            server: self.fake.server_address(),
            key: Secret::new(KEY),
            secret: Secret::new(secret),
        }
    }

    /// "Test and connect" with the pretend key and secret.
    async fn set_up(&self) -> MarketDataStatus {
        self.md.set_up(self.request(SECRET)).await.unwrap_or_else(|problem| panic!("set-up failed: {problem:?}"))
    }

    async fn wait_for(&self, what: &str, test: impl Fn(&MarketDataStatus) -> bool) -> MarketDataStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            let status = self.md.status();
            if test(&status) {
                return status;
            }
            assert!(Instant::now() < deadline, "{what}: still {status:#?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn wait_for_fake(&self, what: &str, test: impl Fn(&fake_xts::Stats) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !test(&self.fake.stats()) {
            assert!(Instant::now() < deadline, "{what}: the pretend XTS has {:#?}", self.fake.stats());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn connected_with_list(&self) -> MarketDataStatus {
        self.wait_for("connected with today's list", |s| {
            matches!(s.connection, Connection::Connected { .. })
                && matches!(s.stream, StreamView::Connected { .. })
                && matches!(s.list, ListView::InUse { .. })
        })
        .await
    }

    /// Lets the subscription requests that wait go (rule P5): moves the clock to each one's time until none waits.
    async fn requests_sent(&self) -> MarketDataStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            let status = self.md.status();
            let Some(requests) = &status.requests else { return status };
            if requests.next_at > self.clock.now() {
                self.clock.set(requests.next_at);
            }
            assert!(Instant::now() < deadline, "subscription requests still wait: {status:#?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Sends a price of everything subscribed, stamped with the test clock's time, waits until every spot has it,
    /// then moves the clock on by a second so the service's health check runs.
    async fn tick(&self) {
        let stamped = Timestamp::from_second(self.clock.now().as_second()).unwrap();
        self.fake.push_ticks();
        let deadline = Instant::now() + WAIT;
        loop {
            let view = self.md.prices_view();
            if !view.spots.is_empty() && view.spots.iter().all(|spot| spot.updated_at.is_some_and(|at| at >= stamped)) {
                break;
            }
            assert!(Instant::now() < deadline, "the prices of {stamped} did not arrive: {:#?}", view.spots);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.clock.advance(SignedDuration::from_secs(1));
    }

    /// Runs the market until `until`: prices every 30 s, as a quiet market would send them at least.
    async fn trade_until(&self, until: Timestamp) {
        loop {
            self.tick().await;
            let now = self.clock.now();
            if now >= until {
                return;
            }
            self.clock.set(until.min(now + SignedDuration::from_secs(29)));
        }
    }

    /// Connected at `at` on Monday with today's list and NIFTY picked and streaming.
    async fn nifty_picked(at: Timestamp) -> Self {
        let h = Self::start(ist(monday(), 8, 31)).await;
        h.set_up().await;
        h.connected_with_list().await;
        h.md.pick(nifty()).await.unwrap();
        h.requests_sent().await;
        h.clock.set(at);
        h
    }

    async fn audited(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM audit_event ORDER BY audit_id").fetch_all(&self.pool).await.unwrap()
    }

    async fn logged(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM market_data_event ORDER BY event_id").fetch_all(&self.pool).await.unwrap()
    }

    /// The connection log's details of one kind of line, oldest first.
    async fn log_details(&self, event: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT detail FROM market_data_event WHERE event = $1 ORDER BY event_id")
            .bind(event)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    /// The subscription requests the pretend XTS got: how many instruments each carried and the answer's HTTP status.
    /// Fails if two of them came less than 10 seconds apart (rule P5).
    fn requests(&self) -> Vec<(usize, u16)> {
        let requests = self.fake.stats().subscription_requests;
        for pair in requests.windows(2) {
            let apart = pair[1].at.duration_since(pair[0].at);
            assert!(apart >= SignedDuration::from_secs(10), "{apart:?} between {:?} and {:?}", pair[0], pair[1]);
        }
        requests.iter().map(|request| (request.instruments, request.status)).collect()
    }

    async fn downloads(&self) -> Vec<(String, String)> {
        sqlx::query_as("SELECT outcome::text, reason FROM instrument_list_download ORDER BY started_at, finished_at")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }
}

fn start_service(
    pool: &PgPool,
    clock: &Arc<ManualClock>,
    keys: &KeyStore,
    bus: &EventBus,
    list_dir: &std::path::Path,
) -> (MarketData, JoinHandle<()>) {
    let clock: Arc<dyn Clock> = Arc::clone(clock) as Arc<dyn Clock>;
    MarketData::start(MarketDataDeps {
        pool: pool.clone(),
        clock,
        calendar: Arc::new(Calendar::built_in().unwrap()),
        keys: keys.clone(),
        tls: tls::client_config().map_err(|e| e.to_string()),
        bus: bus.clone(),
        mode: TradingMode::Paper,
        list_dir: list_dir.to_path_buf(),
    })
}

fn nifty() -> InstrumentKey {
    InstrumentKey::new(Exchange::Nse, "NIFTY")
}

fn sensex() -> InstrumentKey {
    InstrumentKey::new(Exchange::Bse, "SENSEX")
}

fn readiness<'a>(status: &'a MarketDataStatus, name: &str) -> &'a Readiness {
    &status.picks.iter().find(|pick| pick.name == name).unwrap_or_else(|| panic!("{name} is not picked")).readiness
}

/// Whether the pick waits for its strikes, with this many of its requests sent.
fn is_subscribing(status: &MarketDataStatus, name: &str, sent: usize, all: usize) -> bool {
    let reason = format!("strikes subscribing ({sent} of {all} requests sent)");
    *readiness(status, name) == Readiness::Subscribing { reason }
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
async fn k2_set_up_keeps_the_key_and_secret_only_after_a_working_login() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    assert!(matches!(h.md.status().connection, Connection::NotSetUp));

    let refused = h.md.set_up(h.request("not-the-secret")).await.unwrap_err();
    assert_eq!(refused.code, "market_data.login_refused");
    assert!(refused.detail.contains("Nothing was saved"), "{}", refused.detail);
    assert!(h.keys.load("xts").await.unwrap().is_none(), "a refused login keeps no keys");
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM market_data_source").fetch_one(&h.pool).await.unwrap();
    assert_eq!(saved, 0, "a refused login keeps no server address");
    assert!(matches!(h.md.status().connection, Connection::NotSetUp));

    let status = h.set_up().await;
    assert!(matches!(status.connection, Connection::Connected { .. }), "{:?}", status.connection);
    let stored = h.keys.load("xts").await.unwrap().expect("the keys are kept after the login works");
    assert_eq!((stored.key.expose(), stored.secret.expose()), (KEY, SECRET));
    let audited = h.audited().await;
    for event in ["market_data.keys_saved", "market_data.source_saved", "market_data.logged_in"] {
        assert!(audited.iter().any(|e| e == event), "{event} in {audited:?}");
    }
    let details: String = sqlx::query_scalar("SELECT coalesce(string_agg(details::text, ' '), '') FROM audit_event")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert!(!details.contains(SECRET) && !details.contains(KEY), "no key or secret in the audit log: {details}");
    h.stop().await;
}

#[tokio::test]
async fn h1_an_http_server_typed_by_name_connects_and_streams_prices_over_plain_websocket() {
    let fake = FakeXts::start_by_name(Dataset::standard(monday())).await.unwrap();
    let h = Harness::start_on(ist(monday(), 8, 31), fake).await;
    let server = h.fake.server_address_by_name();
    let request = SetUp { server: server.clone(), ..h.request(SECRET) };
    let status = h.md.set_up(request).await.unwrap_or_else(|problem| panic!("set-up failed: {problem:?}"));
    assert_eq!(status.server.as_deref(), Some(server.as_str()), "kept and shown as typed (rule H6)");
    h.connected_with_list().await;
    h.tick().await;
    let saved: String =
        sqlx::query_scalar("SELECT server_url FROM market_data_source").fetch_one(&h.pool).await.unwrap();
    assert_eq!(saved, server);
    h.stop().await;
}

/// The window keeps the status with the highest revision (ui/src/lib/engine/marketData.ts): the answer to "Test and
/// connect" leaves the engine before the stream joins, but can reach the window after the stream's event.
#[tokio::test]
async fn each_status_change_has_a_higher_revision_and_an_unchanged_status_is_not_sent_again() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    let mut events = h.bus.subscribe();
    let before = h.md.status().revision;
    let answer = h.set_up().await;
    assert!(answer.revision > before, "the set-up is a change: revision {} after {before}", answer.revision);
    assert!(matches!(answer.stream, StreamView::Connecting { .. }), "{:?}", answer.stream);
    let streaming = h.connected_with_list().await;
    assert!(streaming.revision > answer.revision, "the stream joined after the answer, so its status is newer");

    let mut sent: Vec<MarketDataStatus> = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::MarketData { status } = event {
            sent.push(*status);
        }
    }
    assert!(sent.iter().any(|s| s.revision == answer.revision), "the answer's status went out as an event too");
    for pair in sent.windows(2) {
        assert!(pair[1].revision > pair[0].revision, "revision {} after {}", pair[1].revision, pair[0].revision);
        let same_revision = MarketDataStatus { revision: pair[0].revision, ..pair[1].clone() };
        assert_ne!(same_revision, pair[0], "an event goes out only for a change (revision {})", pair[1].revision);
    }
    h.stop().await;
}

#[tokio::test]
async fn l1_l9_downloads_todays_list_after_0830_and_keeps_a_compressed_copy() {
    let h = Harness::start(ist(monday(), 8, 20)).await;
    let status = h.set_up().await;
    assert!(matches!(status.list, ListView::Waiting { from: Some(_), .. }), "before 08:30: {:?}", status.list);
    assert_eq!(h.fake.stats().master_downloads, 0);

    h.clock.set(ist(monday(), 8, 30));
    let status = h.connected_with_list().await;
    let ListView::InUse { trading_day, contracts, contracts_nse, contracts_bse, file_name, file_bytes, .. } =
        status.list
    else {
        unreachable!()
    };
    assert_eq!(trading_day, monday());
    let expected = u32::try_from(h.fake.dataset().contracts().len()).unwrap();
    assert_eq!(contracts, expected);
    assert_eq!(contracts_nse + contracts_bse, contracts);
    let saved = h.list_dir.join(&file_name);
    assert_eq!(std::fs::metadata(&saved).unwrap().len(), file_bytes, "{} is the day's copy", saved.display());
    assert_eq!(h.downloads().await, [("in_use".to_owned(), "in_use".to_owned())]);
    assert_eq!(h.fake.stats().master_downloads, 1);
    h.stop().await;
}

#[tokio::test]
async fn l3_a_refused_list_download_is_tried_again_two_minutes_later() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.fake.fail_next(Call::Master, Failure::Status(400), 1);
    h.set_up().await;
    let status = h.wait_for("the first try failed", |s| matches!(s.list, ListView::Failing { .. })).await;
    let ListView::Failing { tries, next_try_at, .. } = status.list else { unreachable!() };
    assert_eq!(tries, 1);
    let next_try_at = next_try_at.expect("tried again while the day lasts");
    assert_eq!(next_try_at.duration_since(h.clock.now()), SignedDuration::from_mins(2));

    h.clock.advance(SignedDuration::from_mins(1));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.downloads().await.len(), 1, "no second try before 2 minutes");

    h.clock.set(next_try_at);
    h.connected_with_list().await;
    let downloads = h.downloads().await;
    assert_eq!(downloads.len(), 2, "{downloads:?}");
    assert_eq!(downloads[0].0, "failed");
    assert_eq!(downloads[1], ("in_use".to_owned(), "in_use".to_owned()));
    h.stop().await;
}

#[tokio::test]
async fn k4_an_ended_session_logs_in_again_and_three_in_ten_minutes_stop_the_logins() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    let mut events = h.bus.subscribe();
    h.set_up().await;
    h.connected_with_list().await;
    assert_eq!(h.fake.stats().logins, 1);

    h.fake.end_session();
    h.wait_for_fake("a second login", |s| s.logins == 2).await;
    h.connected_with_list().await;

    h.fake.end_session();
    h.wait_for_fake("a third login", |s| s.logins == 3).await;
    h.connected_with_list().await;

    h.fake.end_session();
    let status =
        h.wait_for("the key is used elsewhere", |s| matches!(s.connection, Connection::KeyInUseElsewhere { .. })).await;
    assert_eq!(status.light.level, LightLevel::Error);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.stats().logins, 3, "no login after the third ended session");
    assert!(!notices(&mut events).is_empty(), "the person is told");
    assert!(h.logged().await.iter().any(|e| e == "market_data.session_ended"));

    // No morning login either until Reconnect.
    h.clock.set(ist(date(2026, 12, 15), 8, 26));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.stats().logins, 3, "the 08:25 login waits for Reconnect");

    h.fake.set_dataset(Dataset::standard(date(2026, 12, 15)));
    let status = h.md.reconnect().await.unwrap();
    assert!(matches!(status.connection, Connection::Connected { .. }), "{:?}", status.connection);
    assert_eq!(h.fake.stats().logins, 4);
    h.stop().await;
}

/// Brief ALG-22, V1 and V2 (K-74): the owner's broker only closes the price stream when another login ends the session,
/// and says no more on a stream opened with the ended login. The app asks it for one price, hears that the login is no
/// longer valid, and logs in again at once with every subscription restored.
#[tokio::test]
async fn k4_v2_a_stream_closed_without_a_word_by_another_login_logs_in_again_and_restores_everything() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    let subscribed = h.fake.stats().subscribed.len();
    h.fake.set_says_session_ended(false);

    h.fake.end_session();
    h.wait_for_fake("a second login", |s| s.logins == 2).await;
    h.connected_with_list().await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", readiness(&status, "NIFTY"));
    assert_eq!(h.fake.stats().subscribed.len(), subscribed, "every subscription is back");
    assert_eq!(h.fake.stats().streams_opened, 2, "no stream is opened with the ended login");
    assert_eq!(
        h.clock.now().duration_since(ist(monday(), 10, 0)),
        SignedDuration::from_secs(10),
        "at once: only the pace of rule P5 took time"
    );
    assert_eq!(h.log_details("market_data.session_ended").await, ["Invalid Token"]);
    let logins = h.audited().await.iter().filter(|event| *event == "market_data.logged_in").count();
    assert_eq!(logins, 2, "the new login is audited");
    h.stop().await;
}

/// Brief ALG-22, V1: the login ends while the stream is already down, so the broker takes the reconnect and closes it
/// before it has started.
#[tokio::test]
async fn k4_v1_a_reconnect_closed_before_it_has_started_asks_too_and_logs_in_again() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.fake.set_says_session_ended(false);
    h.fake.drop_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { next_try_at, .. } = status.stream else { unreachable!() };
    h.fake.end_session();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.stats().logins, 1, "a connection that broke asks nothing: it is a lost stream (rule K5)");

    h.clock.set(next_try_at);
    h.wait_for_fake("a second login", |s| s.logins == 2).await;
    h.connected_with_list().await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", readiness(&status, "NIFTY"));
    h.stop().await;
}

/// Brief ALG-22, V3: the broker closes the stream while the login is still valid (its server restarts), or does not
/// answer the question: the stream reconnects as rule K5 says, without a new login.
#[tokio::test]
async fn k5_v3_a_stream_closed_while_the_login_is_valid_reconnects_without_a_new_login() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    let subscribed = h.fake.stats().subscribed.len();
    h.fake.set_says_session_ended(false);

    // The answer takes its time: the loss shows meanwhile, with the time the Data light turns red.
    h.fake.fail_next(Call::Quotes, Failure::Delay(Duration::from_millis(300)), 1);
    h.fake.close_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { since, next_try_at, .. } = status.stream else { unreachable!() };
    assert_eq!(next_try_at.duration_since(h.clock.now()), SignedDuration::from_secs(1), "the first wait of rule K5");
    assert_eq!(status.down_turns_red_at, Some(since + SignedDuration::from_secs(60)), "rule H1 counts from the loss");
    h.clock.set(next_try_at);
    h.wait_for("streaming again", |s| matches!(s.stream, StreamView::Connected { .. })).await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", readiness(&status, "NIFTY"));

    // The question itself is refused, for a reason that says nothing about the login: nothing changes.
    h.fake.fail_next(Call::Quotes, Failure::Refused("Pretend failure"), 1);
    h.fake.close_streams();
    let status = h.wait_for("reconnecting again", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { next_try_at, .. } = status.stream else { unreachable!() };
    h.clock.set(next_try_at);
    h.wait_for("streaming once more", |s| matches!(s.stream, StreamView::Connected { .. })).await;
    h.requests_sent().await;
    assert_eq!(h.fake.failures_waiting(Call::Quotes), 0, "the question was asked");
    let stats = h.fake.stats();
    assert_eq!((stats.logins, stats.streams_opened), (1, 3), "one login, three streams");
    assert_eq!(stats.subscribed.len(), subscribed);
    assert!(!h.logged().await.iter().any(|event| event == "market_data.session_ended"));
    h.stop().await;
}

/// Brief ALG-22, V4: a spot refresh of the Instruments screen is still out when another login ends the session. Its
/// refusal comes back after the new login: it must not end that one too, nor count as a second ending.
#[tokio::test]
async fn k4_v4_a_late_refusal_of_the_ended_login_does_not_end_the_new_one() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.fake.set_says_session_ended(false);
    h.fake.fail_next(Call::Quotes, Failure::Delay(Duration::from_secs(1)), 1);
    h.md.refresh_spots();
    let deadline = Instant::now() + WAIT;
    while h.fake.failures_waiting(Call::Quotes) > 0 {
        assert!(Instant::now() < deadline, "the refresh did not reach the pretend XTS");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    h.fake.end_session();
    h.wait_for_fake("logged in again", |s| s.logins == 2).await;
    h.connected_with_list().await;
    // The refresh's answer comes 1 second after it was asked.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    h.connected_with_list().await;
    let stats = h.fake.stats();
    assert_eq!((stats.logins, stats.streams_opened), (2, 2), "one new login, one new stream");
    assert_eq!(h.log_details("market_data.session_ended").await, ["Invalid Token"]);
    h.stop().await;
}

/// Brief ALG-22, V4: another program that keeps logging in ends our login three times within 10 minutes: the app stops
/// logging in and says so, as when the server names the reason.
#[tokio::test]
async fn k4_v4_three_logins_ended_without_a_word_in_ten_minutes_stop_the_logins() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    let mut events = h.bus.subscribe();
    h.set_up().await;
    h.connected_with_list().await;
    h.fake.set_says_session_ended(false);
    for logins in [2, 3] {
        h.fake.end_session();
        h.wait_for_fake("another login", |s| s.logins == logins).await;
        h.connected_with_list().await;
    }
    h.fake.end_session();
    let status =
        h.wait_for("the key is used elsewhere", |s| matches!(s.connection, Connection::KeyInUseElsewhere { .. })).await;
    assert_eq!(status.light.level, LightLevel::Error);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.stats().logins, 3, "no login after the third ended session");
    let told = notices(&mut events);
    assert!(told.iter().any(|title| title == "Another program is using this Market Data key"), "{told:?}");
    h.stop().await;
}

#[tokio::test]
async fn k5_a_lost_stream_reconnects_and_its_subscriptions_come_back() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", readiness(&status, "NIFTY"));
    let subscribed = h.fake.stats().subscribed.len();
    assert!(subscribed > 2, "NIFTY's spot and options stream with the header spots");

    h.fake.drop_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { tries, next_try_at, .. } = status.stream else { unreachable!() };
    assert_eq!(tries, 0, "no reconnect tried yet");
    assert_eq!(next_try_at.duration_since(h.clock.now()), SignedDuration::from_secs(1), "first wait 1 s");
    assert!(!readiness(&status, "NIFTY").is_ready(), "not ready while its prices do not stream");

    h.clock.set(next_try_at);
    h.wait_for("streaming again", |s| matches!(s.stream, StreamView::Connected { .. })).await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", readiness(&status, "NIFTY"));
    assert_eq!(h.fake.stats().streams_opened, 2);
    assert_eq!(h.fake.stats().subscribed.len(), subscribed, "every subscription is back");
    assert_eq!(status.subscriptions.in_use, u32::try_from(subscribed).unwrap());
    assert!(h.logged().await.iter().any(|e| e == "market_data.stream_lost"));
    h.stop().await;
}

/// Brief ALG-15: after a loss everything goes again in as few requests as the server's limit allows, 10 seconds apart,
/// and a pick is ready again once all its strikes stream.
#[tokio::test]
async fn k5_p5_a_reconnect_restores_two_picks_in_paced_requests_of_at_most_100() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.md.pick(sensex()).await.unwrap();
    let status = h.requests_sent().await;
    let subscribed = h.fake.stats().subscribed.len();
    assert_eq!(status.subscriptions.in_use, u32::try_from(subscribed).unwrap());
    assert!((301..=400).contains(&subscribed), "NIFTY and SENSEX take four requests: {subscribed}");
    let sent_before = h.requests().len();

    h.clock.advance(SignedDuration::from_mins(5));
    h.fake.drop_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { next_try_at, .. } = status.stream else { unreachable!() };
    h.clock.set(next_try_at);
    let status = h.wait_for("the first request of the restore", |s| s.subscriptions.in_use == 100).await;
    assert!(is_subscribing(&status, "NIFTY", 1, 2), "{:?}", status.picks);
    assert!(is_subscribing(&status, "SENSEX", 0, 3), "{:?}", status.picks);
    assert_eq!(status.requests.unwrap().next_at, next_try_at + SignedDuration::from_secs(10));

    let status = h.requests_sent().await;
    assert!(status.picks.iter().all(|pick| pick.readiness.is_ready()), "{:?}", status.picks);
    assert_eq!(status.subscriptions.in_use, u32::try_from(subscribed).unwrap());
    let restore = h.requests().split_off(sent_before);
    assert_eq!(restore, [(100, 200), (100, 200), (100, 200), (subscribed - 300, 200)]);
    let connected = h.log_details("market_data.stream_connected").await;
    let last = connected.last().unwrap();
    assert_eq!(*last, format!("{subscribed} subscriptions to restore in 4 requests, 10 s apart"));
    h.stop().await;
}

/// Brief ALG-15 (rules C3 and P5): a stream lost again while NIFTY's strikes are being restored leaves half a window.
/// It does not show, and no strike may be chosen from it. After the first loss the window was whole, so its last
/// prices still count while they are fresh.
#[tokio::test]
async fn p5_c3_a_stream_lost_while_strikes_subscribe_leaves_no_window_to_choose_from() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.requests_sent().await;
    let window = || (h.md.published().window_is_incomplete(&nifty()), h.md.prices_view().windows.len());
    let lost = async || {
        h.fake.drop_streams();
        let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
        let StreamView::Reconnecting { next_try_at, .. } = status.stream else { unreachable!() };
        next_try_at
    };
    assert_eq!(window(), (false, 1), "every strike streams");
    h.clock.advance(SignedDuration::from_mins(5));
    let next_try_at = lost().await;
    assert_eq!(window(), (false, 1), "lost whole: the last prices still show and count");

    h.clock.set(next_try_at);
    h.wait_for("part of NIFTY's strikes", |s| s.subscriptions.in_use == 100).await;
    assert_eq!(window(), (true, 0), "half a window");
    let next_try_at = lost().await;
    assert_eq!(window(), (true, 0), "lost half way: still half a window");

    h.clock.set(next_try_at);
    h.wait_for("streaming again", |s| matches!(s.stream, StreamView::Connected { .. })).await;
    h.requests_sent().await;
    assert_eq!(window(), (false, 1), "every strike streams again");
    h.stop().await;
}

/// Brief ALG-15 (rules I3 and P5): the header's spots have just gone, so NIFTY's 173 subscriptions follow in requests
/// 10 and 20 seconds later; until the last one it is not ready and no half window shows.
#[tokio::test]
async fn p5_a_pick_goes_in_requests_of_at_most_100_10_seconds_apart_and_is_ready_when_all_its_strikes_stream() {
    let at = ist(monday(), 8, 31);
    let h = Harness::start(at).await;
    h.set_up().await;
    h.connected_with_list().await;
    let status = h.md.pick(nifty()).await.unwrap();
    assert!(is_subscribing(&status, "NIFTY", 0, 2), "{:?}", status.picks);
    assert_eq!(status.light.level, LightLevel::Warn);
    assert_eq!(status.light.text, "Market Data: NIFTY is not ready: strikes subscribing (0 of 2 requests sent)");
    let requests = status.requests.expect("two requests wait");
    assert_eq!((requests.per_request, requests.seconds_apart, requests.problem), (100, 10, None));
    assert_eq!(requests.next_at, at + SignedDuration::from_secs(10));

    h.clock.set(requests.next_at);
    let status = h.wait_for("the pick's first request", |s| is_subscribing(s, "NIFTY", 1, 2)).await;
    assert_eq!(status.subscriptions.in_use, 102);
    assert!(h.md.prices_view().windows.is_empty(), "never half a window");
    h.clock.advance(SignedDuration::from_secs(9));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(is_subscribing(&h.md.status(), "NIFTY", 1, 2), "nothing goes before its time");

    h.clock.advance(SignedDuration::from_secs(1));
    let status = h.wait_for("NIFTY streams", |s| readiness(s, "NIFTY").is_ready()).await;
    assert_eq!((status.requests, status.light.level), (None, LightLevel::Ok));
    assert_eq!(h.md.prices_view().windows.len(), 1);
    assert_eq!(h.requests(), [(2, 200), (100, 200), (72, 200)]);
    assert_eq!(h.log_details("market_data.stream_connected").await, ["2 subscriptions to send in 1 request"]);
    assert_eq!(h.log_details("market_data.subscribed").await, ["NIFTY: 173 subscriptions, its spot and option window"]);
    h.stop().await;
}

/// Brief ALG-15 (rule P5; known issues K-64 and K-65): a request the server refuses for coming too soon goes again
/// after 10, 20 and 40 seconds. The pick stays and says so, and the log has the server's words without the user id.
#[tokio::test]
async fn p5_a_request_refused_as_too_soon_goes_again_after_growing_waits_and_the_pick_stays() {
    let at = ist(monday(), 8, 31);
    let h = Harness::start(at).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.fake.fail_next(Call::Subscribe, Failure::TooSoon, 2);
    h.fake.fail_next(Call::Subscribe, Failure::WebPage, 1);
    h.md.pick(nifty()).await.unwrap();

    let mut tried_at = at + SignedDuration::from_secs(10);
    let too_soon = "too many subscription requests (e-apirl-0004)";
    let web_page = "the server answered with a web page (HTTP 404 Not Found)";
    for (reason, wait) in [(too_soon, 10), (too_soon, 20), (web_page, 40)] {
        h.clock.set(tried_at);
        let next_at = tried_at + SignedDuration::from_secs(wait);
        let status =
            h.wait_for("a refusal", |s| s.requests.as_ref().is_some_and(|requests| requests.next_at == next_at)).await;
        let problem = RequestProblem { refused: true, reason: reason.to_owned() };
        assert_eq!(status.requests.as_ref().unwrap().problem, Some(problem));
        assert!(is_subscribing(&status, "NIFTY", 0, 2), "the pick stays: {:?}", status.picks);
        tried_at = next_at;
    }
    h.clock.set(tried_at);
    let status = h.wait_for("the first request", |s| is_subscribing(s, "NIFTY", 1, 2)).await;
    assert_eq!(status.requests.unwrap().problem, None, "the server takes requests again");
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", status.picks);

    assert_eq!(h.requests(), [(2, 200), (100, 404), (100, 404), (100, 404), (100, 200), (72, 200)]);
    let refusals = h.log_details("market_data.subscribe_failed").await;
    assert_eq!(
        refusals,
        [
            format!("NIFTY: {too_soon}; next try 08:31:20"),
            format!("NIFTY: {too_soon}; next try 08:31:40"),
            format!("NIFTY: {web_page}; next try 08:32:20"),
        ]
    );
    assert!(!refusals.iter().any(|line| line.contains(USER_ID)), "{refusals:?}");
    h.stop().await;
}

/// Brief ALG-15: a request the server would refuse again, such as one that is too large for it, makes the pick not
/// ready with the server's words; what else streams goes on. Picked again, it is tried again.
#[tokio::test]
async fn p5_a_request_refused_for_good_leaves_only_its_pick_out() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    let words = "In subscription api only 50 instruments allowed per request";
    h.fake.fail_next(Call::Subscribe, Failure::Refused(words), 1);
    h.md.pick(sensex()).await.unwrap();
    let status = h.requests_sent().await;
    let refused = format!("{words} (e-pretend-0400)");
    let reason = format!("XTS refused its subscriptions: {refused}");
    assert_eq!(*readiness(&status, "SENSEX"), Readiness::NotStreaming { reason });
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", status.picks);
    assert_eq!(status.subscriptions.in_use, 174, "NIFTY and the header's spots stream on");
    assert_eq!(h.log_details("market_data.subscribe_failed").await, [format!("SENSEX: {refused}")]);

    h.md.unpick(sensex()).await.unwrap();
    h.md.pick(sensex()).await.unwrap();
    let status = h.requests_sent().await;
    assert!(readiness(&status, "SENSEX").is_ready(), "{:?}", status.picks);
    h.stop().await;
}

/// The same at the start of a stream, when one request carries the header's spots and a pick: each then goes alone, and
/// only what the server refuses is left out.
#[tokio::test]
async fn p5_a_refused_request_that_carried_several_goes_again_apart() {
    let mut h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.fake.fail_next(Call::Subscribe, Failure::Refused("Invalid instrument"), 1);
    h.restart().await;
    let refused = |s: &MarketDataStatus| s.requests.as_ref().is_some_and(|requests| requests.problem.is_some());
    h.wait_for("the first request is refused", refused).await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "nothing refused it alone: {:?}", status.picks);
    let requests = h.requests().split_off(3);
    assert_eq!(requests, [(100, 400), (2, 200), (100, 200), (72, 200)]);
    let refusals = h.log_details("market_data.subscribe_failed").await;
    assert_eq!(refusals, ["header spots and NIFTY: Invalid instrument (e-pretend-0400); next try 10:00:10"]);
    h.stop().await;
}

/// Brief ALG-15: unpicked while its requests wait, those are dropped and what already streams is ended, at the same
/// pace.
#[tokio::test]
async fn p5_an_unpick_while_requests_wait_drops_them_and_ends_what_streams() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    h.clock.advance(SignedDuration::from_secs(10));
    h.wait_for("the pick's first request", |s| is_subscribing(s, "NIFTY", 1, 2)).await;

    let status = h.md.unpick(nifty()).await.unwrap();
    assert!(status.picks.is_empty());
    let status = h.requests_sent().await;
    assert_eq!(status.subscriptions.in_use, 2, "only the header spots stream");
    assert_eq!(h.fake.stats().subscribed.len(), 2, "none is left in use on the server");
    assert_eq!(h.requests(), [(2, 200), (100, 200), (100, 200)], "the pick's second request was never sent");
    h.stop().await;
}

/// Brief ALG-15: a session that ends while requests wait starts them again after the next login.
#[tokio::test]
async fn p5_k4_a_session_that_ends_while_requests_wait_starts_them_again() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    h.clock.advance(SignedDuration::from_secs(10));
    h.wait_for("the pick's first request", |s| is_subscribing(s, "NIFTY", 1, 2)).await;

    h.fake.end_session();
    h.wait_for_fake("a second login", |s| s.logins == 2).await;
    let status = h.wait_for("the stream again", |s| matches!(s.stream, StreamView::Connected { .. })).await;
    assert!(is_subscribing(&status, "NIFTY", 0, 2), "a new session starts with nothing: {:?}", status.picks);
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "{:?}", status.picks);
    assert_eq!(h.requests(), [(2, 200), (100, 200), (100, 200), (74, 200)]);
    h.stop().await;
}

#[tokio::test]
async fn i1_p5_a_pick_streams_within_the_limit_and_one_beyond_it_is_refused() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.fake.set_limit(250);
    h.set_up().await;
    h.connected_with_list().await;

    h.md.pick(nifty()).await.unwrap();
    let status = h.requests_sent().await;
    assert_eq!(status.subscriptions.limit, Some(250), "learnt from what XTS says is left");
    let subscribed = h.fake.stats().subscribed.len();

    let refused = h.md.pick(sensex()).await.unwrap_err();
    assert_eq!(refused.code, "instruments.pick_refused");
    assert!(refused.detail.contains("SENSEX needs up to"), "{}", refused.detail);
    assert!(refused.detail.contains("of your 250 are free"), "{}", refused.detail);
    assert_eq!(h.fake.stats().subscribed.len(), subscribed, "a refused pick subscribes nothing");
    assert!(h.md.status().picks.iter().all(|p| p.name != "SENSEX"));

    let status = h.md.unpick(nifty()).await.unwrap();
    assert!(status.picks.is_empty());
    h.requests_sent().await;
    assert_eq!(h.fake.stats().subscribed.len(), 2, "only the header spots stream after the unpick");
    let audited = h.audited().await;
    assert!(audited.iter().any(|e| e == "instrument.picked") && audited.iter().any(|e| e == "instrument.unpicked"));
    h.stop().await;
}

#[tokio::test]
async fn l_a_restart_reads_todays_list_back_and_streams_the_picks_again() {
    let mut h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    h.requests_sent().await;

    h.clock.advance(SignedDuration::from_mins(30));
    h.restart().await;
    h.connected_with_list().await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "NIFTY after the restart: {:?}", status.picks);
    let requests = h.requests().split_off(3);
    assert_eq!(requests, [(100, 200), (74, 200)], "NIFTY's window goes with the header's spots at once (ALG-15)");
    assert_eq!(h.fake.stats().master_downloads, 1, "today's list is read back, not downloaded again");
    assert_eq!(h.fake.stats().logins, 2, "a trading day: logged in at start");
    assert_eq!(status.picks.len(), 1);
    h.stop().await;
}

#[tokio::test]
async fn k4_on_a_holiday_it_waits_for_the_0825_login_of_the_next_trading_day() {
    let mut h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;

    // Saturday 19 Dec 2026: no trading, so no login at start. The 08:25 logins the clock jumps over while the app
    // runs come due on the Saturday, and wait for the next trading day.
    h.clock.set(ist(date(2026, 12, 19), 10, 0));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(h.fake.stats().logins, 1, "no login on a Saturday");
    h.restart().await;
    let status = h.wait_for("waiting", |s| matches!(s.connection, Connection::Waiting { .. })).await;
    let Connection::Waiting { next_login_at } = status.connection else { unreachable!() };
    let monday_after = date(2026, 12, 21);
    assert_eq!(next_login_at, ist(monday_after, 8, 25));
    assert!(matches!(status.list, ListView::NotNeeded { .. }), "{:?}", status.list);
    assert_eq!(h.fake.stats().logins, 1);

    h.fake.set_dataset(Dataset::standard(monday_after));
    h.clock.set(ist(monday_after, 8, 25));
    let status = h.wait_for("logged in at 08:25", |s| matches!(s.connection, Connection::Connected { .. })).await;
    assert!(matches!(status.list, ListView::Waiting { .. }), "the list waits for 08:30: {:?}", status.list);
    h.clock.set(ist(monday_after, 8, 30));
    let status = h.connected_with_list().await;
    let ListView::InUse { trading_day, previous_day, .. } = status.list else { unreachable!() };
    assert_eq!((trading_day, previous_day), (monday_after, Some(monday())));
    h.stop().await;
}

#[tokio::test]
async fn k5_disconnect_logs_out_and_connect_logs_in_again() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;

    let status = h.md.disconnect().await.unwrap();
    assert!(matches!(status.connection, Connection::Disconnected { .. }), "{:?}", status.connection);
    assert!(matches!(status.stream, StreamView::Off), "{:?}", status.stream);
    assert_eq!(h.fake.stats().logouts, 1);
    assert!(h.audited().await.iter().any(|e| e == "market_data.logged_out"));

    let status = h.md.connect().await.unwrap();
    assert!(matches!(status.connection, Connection::Connected { .. }), "{:?}", status.connection);
    assert_eq!(h.fake.stats().logins, 2);
    h.stop().await;
}

/// The app log's lines while a test runs, as JSON with the fields at the top. `#[tokio::test]` runs every task of the
/// service on the test's own thread, so a subscriber set for that thread sees all their lines.
#[derive(Clone, Default)]
struct LogLines(Arc<std::sync::Mutex<Vec<u8>>>);

impl LogLines {
    fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync + use<> {
        tracing_subscriber::fmt().json().flatten_event(true).with_writer(self.clone()).finish()
    }

    /// The lines with `event`.
    fn all(&self, event: &str) -> Vec<serde_json::Value> {
        self.text()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|line| line["event"] == event)
            .collect()
    }

    /// The first line with `event`.
    fn find(&self, event: &str) -> serde_json::Value {
        self.all(event).into_iter().next().unwrap_or_else(|| panic!("no {event} line in:\n{}", self.text()))
    }

    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl std::io::Write for LogLines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogLines {
    type Writer = LogLines;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Decision 0043: what the stream received reaches the app log at every end, also when Disconnect ends it (the end
/// notice of a stream that is no longer current is passed over).
#[tokio::test]
async fn k5_disconnect_logs_what_the_stream_received() {
    let lines = LogLines::default();
    let _logging = tracing::subscriber::set_default(lines.subscriber());
    let h = Harness::start(ist(monday(), 9, 20)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.tick().await;
    // The subscription's answer can satisfy tick() before the pushed prices come through the stream.
    let deadline = Instant::now() + WAIT;
    while h.md.prices_view().feed.updates_last_minute < 2 {
        assert!(Instant::now() < deadline, "the stream's prices did not arrive");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The tests run side by side: another test's thread, which has no subscriber, may have met a log line first and
    // left it marked as wanted by nobody, before this thread's subscriber existed. Ask every log line again.
    tracing::callsite::rebuild_interest_cache();

    h.md.disconnect().await.unwrap();
    let ended = lines.find("market_data.stream_ended");
    assert_eq!(ended["reason"], "stopped", "{ended}");
    assert!(ended["touchlines"].as_u64().is_some_and(|count| count >= 2), "both header spots ticked: {ended}");
    assert_eq!(ended["unreadable"], 0, "{ended}");
    assert!(ended["trace_id"].is_string(), "the session end's trace id: {ended}");
    h.stop().await;
}

/// Known issue K-66: the owner's broker offers no Market Data logout. Disconnect takes that as done and says so once,
/// not as a failed logout.
#[tokio::test]
async fn k_66_disconnect_takes_a_server_without_a_logout_as_logged_out() {
    let lines = LogLines::default();
    let _logging = tracing::subscriber::set_default(lines.subscriber());
    let h = Harness::start(ist(monday(), 9, 20)).await;
    h.set_up().await;
    h.connected_with_list().await;
    tracing::callsite::rebuild_interest_cache();

    h.md.disconnect().await.unwrap();
    assert_eq!(h.fake.stats().logouts, 1, "the logout is still asked for");
    let closed = lines.all("market_data.session_closed");
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert_eq!(closed[0]["level"], "INFO");
    assert_eq!(
        closed[0]["message"],
        "The server offers no logout; the Market Data session ends by itself within 24 hours"
    );
    assert_eq!(lines.all("market_data.logout_failed"), Vec::<serde_json::Value>::new());
    h.stop().await;
}

/// Known issue K-63: the owner's broker counts BSE price times from 1970 and NSE's from 1980. Each spot shows the
/// time of its price, so SENSEX goes stale like any other.
#[tokio::test]
async fn k_63_sensex_and_nifty_50_show_the_time_of_their_prices() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.md.pick(sensex()).await.unwrap();
    h.requests_sent().await;
    let at = h.clock.now();
    h.tick().await;
    let view = h.md.prices_view();
    let times: Vec<(&str, Option<Timestamp>)> =
        view.spots.iter().map(|spot| (spot.name.as_str(), spot.updated_at)).collect();
    assert_eq!(times, [("NIFTY 50", Some(at)), ("SENSEX", Some(at))]);
    h.wait_for("fresh", |s| s.prices == PricesHealth::Fresh).await;

    h.clock.advance(SignedDuration::from_secs(61));
    let status = h.wait_for("stale", |s| matches!(s.prices, PricesHealth::Stale { .. })).await;
    assert_eq!(status.light.level, LightLevel::Error, "{}", status.light.text);
    h.stop().await;
}

#[tokio::test]
async fn i3_a_pick_waits_while_market_data_is_not_connected() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    h.md.disconnect().await.unwrap();
    let status = h.md.status();
    let picked = status.picks.iter().find(|p| p.name == "NIFTY").unwrap();
    assert!(matches!(picked.readiness, Readiness::Waiting { .. }), "{:?}", picked.readiness);
    h.stop().await;
}

/// The brief's scenario test: a trading morning replayed from 08:20 to 09:20 (rules K4, L1, I3; addendum G.4 and
/// G.5). Set up on Friday with NIFTY picked, the app starts on Monday at 08:20: it logs in at start and again at 08:25
/// for the day's session, downloads Monday's list at 08:30, streams NIFTY's window, and Data stays green through the
/// 09:15 open.
#[tokio::test]
async fn scenario_a_trading_morning_from_0820_to_0920() {
    let friday = date(2026, 12, 11);
    let mut h = Harness::start(ist(friday, 15, 0)).await;
    h.fake.set_dataset(Dataset::standard(friday));
    h.set_up().await;
    h.connected_with_list().await;
    h.md.pick(nifty()).await.unwrap();
    h.requests_sent().await;

    h.fake.set_dataset(Dataset::standard(monday()));
    h.clock.set(ist(monday(), 8, 20));
    h.restart().await;
    let status = h.wait_for("logged in at start", |s| matches!(s.connection, Connection::Connected { .. })).await;
    assert!(matches!(status.list, ListView::Waiting { .. }), "the list waits for 08:30: {:?}", status.list);
    assert_eq!(status.light.level, LightLevel::Warn, "{}", status.light.text);
    let picked = status.picks.iter().find(|p| p.name == "NIFTY").unwrap();
    assert!(matches!(picked.readiness, Readiness::Waiting { .. }), "no list yet: {:?}", picked.readiness);
    let logins = h.fake.stats().logins;
    assert_eq!(logins, 2, "Friday's set-up and Monday's start");

    h.clock.set(ist(monday(), 8, 25));
    h.wait_for_fake("the 08:25 login", |s| s.logins == logins + 1).await;
    h.wait_for("connected after the 08:25 login", |s| {
        matches!(s.connection, Connection::Connected { .. }) && matches!(s.stream, StreamView::Connected { .. })
    })
    .await;

    h.clock.set(ist(monday(), 8, 30));
    h.wait_for("Monday's list", |s| matches!(s.list, ListView::InUse { trading_day, .. } if trading_day == monday()))
        .await;
    let status = h.requests_sent().await;
    assert!(readiness(&status, "NIFTY").is_ready(), "on Monday's list: {:?}", status.picks);
    assert_eq!(status.light.level, LightLevel::Ok, "{}", status.light.text);

    // 09:15: the market opens. Data waits for the day's first prices (amber, rule P3), then is green while they
    // stay fresh.
    h.clock.set(ist(monday(), 9, 15));
    let status = h.wait_for("waiting for the first prices", |s| s.prices == PricesHealth::Opening).await;
    assert_eq!(status.light.level, LightLevel::Warn, "{}", status.light.text);
    h.tick().await;
    let status = h.wait_for("fresh prices after the open", |s| s.prices == PricesHealth::Fresh).await;
    assert_eq!(status.light.level, LightLevel::Ok, "{}", status.light.text);
    h.trade_until(ist(monday(), 9, 20)).await;
    let status = h.md.status();
    assert_eq!(status.light.level, LightLevel::Ok, "09:20: {}", status.light.text);
    assert!(status.picks.iter().all(|p| p.readiness.is_ready()), "09:20: {:?}", status.picks);
    assert_eq!(h.fake.stats().master_downloads, 2, "Friday's list and Monday's");
    assert_eq!(h.fake.stats().logins, logins + 1, "no login after 08:25");
    let logged = h.logged().await;
    assert_eq!(logged.iter().filter(|e| *e == "instrument_list.downloaded").count(), 2, "{logged:?}");
    assert_eq!(logged.iter().filter(|e| *e == "market_data.market_open").count(), 1, "{logged:?}");
    assert!(!logged.iter().any(|e| e == "market_data.prices_stale"), "{logged:?}");
    h.stop().await;
}

/// Rules P3, H1 and H2: NIFTY's spot stops updating at 10:00:01; at 10:01:02 it is older than 60 s, Data turns red
/// and one alert goes out. Prices again: green again, and the log says so.
#[tokio::test]
async fn p3_h2_prices_that_stop_updating_turn_data_red_and_alert_once() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    let mut events = h.bus.subscribe();
    h.tick().await;
    let status = h.wait_for("fresh", |s| s.prices == PricesHealth::Fresh && s.light.level == LightLevel::Ok).await;
    assert_eq!(status.light.code, "ok");

    h.clock.advance(SignedDuration::from_secs(61));
    let status = h.wait_for("stale", |s| matches!(s.prices, PricesHealth::Stale { .. })).await;
    assert_eq!((status.light.level, status.light.code), (LightLevel::Error, "prices_stale"));
    assert_eq!(status.light.text, "Market Data: prices stale, NIFTY 50 not updated since 10:00:00 IST");
    h.clock.advance(SignedDuration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alerts = notices(&mut events);
    assert_eq!(alerts.iter().filter(|t| *t == "Market Data prices are stale").count(), 1, "one alert: {alerts:?}");

    h.tick().await;
    let status = h.wait_for("fresh again", |s| s.prices == PricesHealth::Fresh).await;
    assert_eq!(status.light.level, LightLevel::Ok, "{}", status.light.text);
    let logged = h.logged().await;
    assert!(logged.iter().any(|e| e == "market_data.prices_stale"), "{logged:?}");
    assert!(logged.iter().any(|e| e == "market_data.prices_fresh"), "{logged:?}");
    h.stop().await;
}

/// Rule H2: started after 09:15, the app has no list until its first download ends, so Data is red for those seconds;
/// that is no reason to alert or to log "no list by 09:15". The list arrives: nothing alerted.
#[tokio::test]
async fn h2_started_after_the_open_the_first_list_download_does_not_alert() {
    let h = Harness::start(ist(monday(), 11, 20)).await;
    let mut events = h.bus.subscribe();
    h.set_up().await;
    h.connected_with_list().await;
    h.clock.advance(SignedDuration::from_secs(2));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alerts = notices(&mut events);
    assert!(!alerts.iter().any(|t| t == "No instrument list for today"), "{alerts:?}");
    let logged = h.logged().await;
    assert!(!logged.iter().any(|e| e == "instrument_list.missing"), "{logged:?}");
    h.stop().await;
}

/// Rule H2: started after 09:15 and the first list download fails: Data is red, one alert goes out and the log says
/// no list by 09:15.
#[tokio::test]
async fn h2_started_after_the_open_a_failed_list_download_alerts_once() {
    let h = Harness::start(ist(monday(), 11, 20)).await;
    let mut events = h.bus.subscribe();
    h.fake.fail_next(Call::Master, Failure::Status(400), 1);
    h.set_up().await;
    let status = h.wait_for("the first try failed", |s| matches!(s.list, ListView::Failing { .. })).await;
    assert_eq!((status.light.level, status.light.code), (LightLevel::Error, "no_list"));
    h.clock.advance(SignedDuration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alerts = notices(&mut events);
    assert_eq!(alerts.iter().filter(|t| *t == "No instrument list for today").count(), 1, "{alerts:?}");
    let logged = h.logged().await;
    assert_eq!(logged.iter().filter(|e| *e == "instrument_list.missing").count(), 1, "{logged:?}");
    h.stop().await;
}

/// Rule C6: on a day the calendar calls open, no picked spot has moved by 09:16: Data turns red and asks whether the
/// market is closed today.
#[tokio::test]
async fn c6_no_picked_spot_moving_after_the_open_asks_whether_the_market_is_closed() {
    let h = Harness::nifty_picked(ist(monday(), 9, 15)).await;
    let mut events = h.bus.subscribe();
    h.wait_for("waiting for the first prices", |s| s.prices == PricesHealth::Opening).await;
    h.clock.set(ist(monday(), 9, 16));
    let status = h.wait_for("not moving", |s| s.prices == PricesHealth::NotMoving).await;
    assert_eq!((status.light.level, status.light.code), (LightLevel::Error, "prices_not_moving"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alerts = notices(&mut events);
    assert!(alerts.iter().any(|t| t == "Prices are not moving: is the market closed today?"), "{alerts:?}");
    assert!(h.logged().await.iter().any(|e| e == "market_data.prices_not_moving"));
    h.stop().await;
}

/// Rule P4: NIFTY's window follows spot. A move of 0.6% (24,238.65 to 24,390) brings the 4% window to strikes that
/// do not stream: they are subscribed, the far side is unsubscribed, and the log says how the window moved.
#[tokio::test]
async fn p4_the_window_follows_spot_when_the_4_percent_window_reaches_a_strike_that_does_not_stream() {
    let h = Harness::nifty_picked(ist(monday(), 10, 0)).await;
    h.trade_until(ist(monday(), 10, 1)).await;
    let before = h.md.prices_view();
    let window = &before.windows[0].expiries[0];
    assert_eq!((window.streaming_low, window.streaming_high), (Some(dec!(23200)), Some(dec!(25300))), "{window:#?}");
    let subscribed = h.fake.stats().subscribed.len();

    h.fake.set_spot("NIFTY", 2_429_000);
    h.trade_until(ist(monday(), 10, 2)).await;
    assert!(h.md.status().picks.iter().all(|p| p.readiness.is_ready()));
    let small = h.md.prices_view();
    assert_eq!(small.windows[0].expiries[0].streaming_high, Some(dec!(25300)), "a small move keeps the window");

    h.fake.set_spot("NIFTY", 2_439_000);
    h.tick().await;
    let deadline = Instant::now() + WAIT;
    while h.md.prices_view().windows[0].expiries[0].streaming_high != Some(dec!(25450)) {
        assert!(Instant::now() < deadline, "the window did not move: {:#?}", h.md.prices_view().windows);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let after = h.md.prices_view();
    let window = &after.windows[0].expiries[0];
    assert_eq!((window.streaming_low, window.atm), (Some(dec!(23350)), Some(dec!(24400))));
    assert!(h.md.status().picks.iter().all(|p| p.readiness.is_ready()), "the new strikes went at once");
    h.requests_sent().await;
    assert_eq!(h.fake.stats().subscribed.len(), subscribed, "the far side's strikes ended 10 seconds later");
    let logged: Vec<(String, String)> =
        sqlx::query_as("SELECT event, detail FROM market_data_event WHERE event = 'market_data.window_moved'")
            .fetch_all(&h.pool)
            .await
            .unwrap();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].1.starts_with("NIFTY: ATM 24250 to 24400: strikes 25350 to 25450 added"), "{logged:?}");
    h.stop().await;
}

/// Rule H1: not connected for 60 s in market hours turns Data red. A lost stream shows when that happens; your own
/// Disconnect turns red too, without an alert.
#[tokio::test]
async fn h1_a_stream_down_in_market_hours_turns_data_red_after_60_seconds() {
    let h = Harness::nifty_picked(ist(monday(), 10, 2)).await;
    let mut events = h.bus.subscribe();
    h.tick().await;
    h.wait_for("fresh", |s| s.prices == PricesHealth::Fresh).await;

    h.fake.drop_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { since, .. } = status.stream else { unreachable!() };
    assert_eq!(status.down_turns_red_at, Some(since + SignedDuration::from_secs(60)));
    assert_eq!(status.light.level, LightLevel::Warn, "{}", status.light.text);
    h.clock.advance(SignedDuration::from_secs(1));
    h.wait_for("streaming again", |s| matches!(s.stream, StreamView::Connected { .. })).await;

    let status = h.md.disconnect().await.unwrap();
    assert_eq!(status.light.code, "disconnected");
    h.clock.advance(SignedDuration::from_secs(61));
    let status = h.wait_for("red", |s| s.light.level == LightLevel::Error).await;
    assert_eq!(status.light.text, "Market Data: disconnected in market hours, so nothing new opens");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let alerts = notices(&mut events);
    assert!(
        !alerts.iter().any(|t| t.contains("No Market Data prices")),
        "no alert for your own Disconnect: {alerts:?}"
    );
    h.stop().await;
}

/// Rule H3: Check now runs every check and says what it found.
#[tokio::test]
async fn h3_check_now_runs_every_check() {
    let h = Harness::nifty_picked(ist(monday(), 11, 24)).await;
    h.trade_until(ist(monday(), 11, 25)).await;
    h.fake.push_ticks();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let report = h.md.check().await.unwrap();
    let found: Vec<(&str, CheckState)> = report.checks.iter().map(|c| (c.code, c.state)).collect();
    assert_eq!(
        found,
        [
            ("session", CheckState::Pass),
            ("stream", CheckState::Pass),
            ("subscriptions", CheckState::Pass),
            ("last_tick", CheckState::Pass),
            ("list", CheckState::Pass),
            ("calendar", CheckState::Pass),
            ("clock", CheckState::Pass),
        ],
        "{:#?}",
        report.checks
    );
    let detail = |code: &str| report.checks.iter().find(|c| c.code == code).unwrap().detail.clone();
    assert!(detail("session").contains("The server answered in"), "{}", detail("session"));
    assert!(detail("subscriptions").ends_with("NIFTY streams its whole window."), "{}", detail("subscriptions"));
    assert_eq!(detail("calendar"), "Today is a trading day (2026 file, approved 14 Dec 2026, decision 0027).");
    assert_eq!(detail("clock"), "Within 1 s of the exchange.");
    h.stop().await;
}

/// Rules C5 and H3: from 1 December the calendar check warns when next year's holiday file is missing.
#[tokio::test]
async fn h3_c5_the_calendar_check_warns_in_december_when_next_years_file_is_missing() {
    let h = Harness::start(ist(date(2027, 12, 1), 11, 24)).await;
    let report = h.md.check().await.unwrap();
    let calendar = report.checks.iter().find(|check| check.code == "calendar").unwrap();
    assert_eq!(calendar.state, CheckState::Warning);
    assert_eq!(
        calendar.detail,
        "Today is a trading day. The **2028 holiday file is missing**: it is needed before Sat 1 Jan 2028."
    );
    h.stop().await;
}
