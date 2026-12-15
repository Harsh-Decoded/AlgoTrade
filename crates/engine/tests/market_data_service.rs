//! The Market Data service against the pretend XTS and a throwaway database (brief ALG-5 part 5b test plan; addendum
//! G.3 and G.5): set-up, logins at start and 08:25, ended sessions, the stream's reconnects, the day's list at 08:30
//! and its retries, picks within the subscription limit, and a restart. The clock is a test clock, so every timer
//! runs at once when the test moves it. Needs `just db-up`; `just test` loads APP_DB_PASSWORD from .env.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::instruments::{Exchange, InstrumentKey};
use domain::market_time::ist_timestamp;
use engine::clock::{Clock, ManualClock};
use engine::events::{EngineEvent, EventBus};
use engine::instruments::calendar::Calendar;
use engine::market_data::{
    Connection, LightLevel, ListView, MarketData, MarketDataDeps, MarketDataStatus, Readiness, SetUp, StreamView,
};
use engine::platform::config::{Secret, TradingMode};
use engine::platform::keystore::{KeyStore, KeyStoreKind};
use engine::platform::{db, tls};
use fake_xts::{Call, Dataset, Failure, FakeXts, KEY, SECRET};
use jiff::civil::{Date, date, time};
use jiff::{SignedDuration, Timestamp};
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
        let database = format!("trading_test_{}", Uuid::new_v4().simple());
        let mut admin = admin().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
        admin.close().await.unwrap();
        let pool = PgPoolOptions::new().max_connections(5).connect_with(db_options(&database)).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let fake = FakeXts::start(Dataset::standard(monday())).await.unwrap();
        let clock = Arc::new(ManualClock::new(at));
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
        let drop = format!("DROP DATABASE {} WITH (FORCE)", self.database);
        sqlx::raw_sql(sqlx::AssertSqlSafe(drop)).execute(&mut admin).await.unwrap();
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

    async fn audited(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM audit_event ORDER BY audit_id").fetch_all(&self.pool).await.unwrap()
    }

    async fn logged(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT event FROM market_data_event ORDER BY event_id").fetch_all(&self.pool).await.unwrap()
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

fn notices(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<String> {
    let mut titles = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::Notice { title, .. } = event {
            titles.push(title);
        }
    }
    titles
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

#[tokio::test]
async fn k5_a_lost_stream_reconnects_and_its_subscriptions_come_back() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.set_up().await;
    h.connected_with_list().await;
    let status = h.md.pick(nifty()).await.unwrap();
    let picked = status.picks.iter().find(|p| p.name == "NIFTY").unwrap();
    assert!(picked.readiness.is_ready(), "{:?}", picked.readiness);
    let subscribed = h.fake.stats().subscribed.len();
    assert!(subscribed > 2, "NIFTY's spot and options stream with the header spots");

    h.fake.drop_streams();
    let status = h.wait_for("reconnecting", |s| matches!(s.stream, StreamView::Reconnecting { .. })).await;
    let StreamView::Reconnecting { tries, next_try_at, .. } = status.stream else { unreachable!() };
    assert_eq!(tries, 0, "no reconnect tried yet");
    assert_eq!(next_try_at.duration_since(h.clock.now()), SignedDuration::from_secs(1), "first wait 1 s");
    let nifty_now = status.picks.iter().find(|p| p.name == "NIFTY").unwrap();
    assert!(!nifty_now.readiness.is_ready(), "not ready while its prices do not stream");

    h.clock.set(next_try_at);
    let status = h
        .wait_for("streaming again", |s| {
            matches!(s.stream, StreamView::Connected { .. }) && s.picks.iter().all(|p| p.readiness.is_ready())
        })
        .await;
    assert_eq!(h.fake.stats().streams_opened, 2);
    assert_eq!(h.fake.stats().subscribed.len(), subscribed, "every subscription is back");
    assert_eq!(status.subscriptions.in_use, u32::try_from(subscribed).unwrap());
    assert!(h.logged().await.iter().any(|e| e == "market_data.stream_lost"));
    h.stop().await;
}

#[tokio::test]
async fn i1_p5_a_pick_streams_within_the_limit_and_one_beyond_it_is_refused() {
    let h = Harness::start(ist(monday(), 8, 31)).await;
    h.fake.set_limit(250);
    h.set_up().await;
    h.connected_with_list().await;

    let status = h.md.pick(nifty()).await.unwrap();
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

    h.clock.advance(SignedDuration::from_mins(30));
    h.restart().await;
    let status = h
        .wait_for("NIFTY ready after the restart", |s| {
            matches!(s.connection, Connection::Connected { .. })
                && matches!(s.list, ListView::InUse { .. })
                && s.picks.iter().any(|p| p.name == "NIFTY" && p.readiness.is_ready())
        })
        .await;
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
    let status = h
        .wait_for("NIFTY ready on Monday's list", |s| {
            matches!(s.list, ListView::InUse { trading_day, .. } if trading_day == monday())
                && s.picks.iter().all(|p| p.readiness.is_ready())
        })
        .await;
    assert_eq!(status.light.level, LightLevel::Ok, "{}", status.light.text);

    for (hour, minute) in [(9, 15), (9, 20)] {
        h.clock.set(ist(monday(), hour, minute));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let status = h.md.status();
        assert_eq!(status.light.level, LightLevel::Ok, "{hour}:{minute}: {}", status.light.text);
        assert!(status.picks.iter().all(|p| p.readiness.is_ready()), "{hour}:{minute}: {:?}", status.picks);
    }
    assert_eq!(h.fake.stats().master_downloads, 2, "Friday's list and Monday's");
    assert_eq!(h.fake.stats().logins, logins + 1, "no login after 08:25");
    let logged = h.logged().await;
    assert_eq!(logged.iter().filter(|e| *e == "instrument_list.downloaded").count(), 2, "{logged:?}");
    h.stop().await;
}
