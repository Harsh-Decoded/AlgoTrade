//! Strategy runs on paper through the whole engine (brief ALG-8 part 8a test plan): the engine with Market Data
//! connected to the pretend XTS and NIFTY picked, a client account logged in on the pretend broker page with paper
//! money, and a strategy with a NIFTY alert row; prices that carry the test clock's time; what the runs sent and filled
//! on the paper ledger. Used by the runs service tests and the day replays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::instruments::{Exchange, InstrumentKey};
use domain::market_time::ist_timestamp;
use engine::accounts::{AccountState, AddAccount, EditAccount};
use engine::brokers::xts::{InstrumentRef, Segment};
use engine::clock::Clock;
use engine::events::{EngineEvent, RunDecisionLine};
use engine::market_data::{Connection, ListView, SetUp, StreamView};
use engine::platform::config::Secret;
use engine::runs::{RunCard, RunForm};
use engine::signals::received::{ReceivedCounts, ReceivedQuery};
use engine::strategies::StrategyForm;
use fake_xts::{API_VERSION, Dataset, FakeXts, INVESTOR, KEY, SECRET, premium_paise};
use jiff::Timestamp;
use jiff::civil::{Date, time};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::{Build, TestApp, candle, message, monday, one_minute_form, try_admin_connection};

pub const RETURN_URL: &str = "https://broker-login.invalid/return";
/// How long a paper test waits for the engine to act (a run waits up to 10 s for prices or a fill).
pub const RUN_WAIT: Duration = Duration::from_secs(10);
/// The clock's steps in [`Paper::market_until`].
const SECOND: jiff::SignedDuration = jiff::SignedDuration::from_secs(1);
const MARKET_STEP: jiff::SignedDuration = jiff::SignedDuration::from_secs(50);
/// NIFTY 50's instrument id on NSE's cash segment (the pretend XTS uses the real one).
const NIFTY_50_ID: u64 = 26000;
/// The paper money of the tests' ledger: enough for 10 lots of NIFTY's synthetic future and its hedge.
pub const PAPER_MONEY: &str = "50,00,000";

pub fn nifty() -> InstrumentKey {
    InstrumentKey::new(Exchange::Nse, "NIFTY")
}

/// The whole engine with Market Data connected and NIFTY picked, the client account logged in on the pretend broker
/// page, and a strategy with a NIFTY alert row, at 08:31 (by default Monday's, with ADC TF's 1-minute candles).
pub struct Paper {
    pub app: TestApp,
    pub fake: FakeXts,
    pub account_id: Uuid,
    pub strategy_id: Uuid,
    /// The strategy's name, as its messages carry it.
    pub strategy: String,
    pub secret: String,
}

impl Paper {
    /// Set up on Monday with ADC TF, with the account's paper money.
    pub async fn start() -> Self {
        Self::start_on(monday(), one_minute_form("ADC TF")).await
    }

    /// Set up at 08:31 on `day` with the strategy `form`, with the account's paper money.
    pub async fn start_on(day: Date, form: StrategyForm) -> Self {
        let paper = Self::set_up(day, form).await;
        paper.app.engine.runs().set_paper_money(paper.account_id, PAPER_MONEY.to_owned()).await.unwrap();
        paper
    }

    /// Set up on Monday with ADC TF, before the account has paper money.
    pub async fn without_paper_money() -> Self {
        Self::set_up(monday(), one_minute_form("ADC TF")).await
    }

    pub async fn set_up(day: Date, form: StrategyForm) -> Self {
        let app = TestApp::start_with(Build::Development, ist_timestamp(day, time(8, 31, 0, 0))).await;
        let fake = FakeXts::start(Dataset::standard(day)).await.unwrap();
        // The pretend prices carry the test clock's time, as real ones carry the exchange's.
        let prices_clock = Arc::clone(&app.clock);
        fake.set_time_source(move || prices_clock.now());

        let market_data = app.engine.market_data();
        let set_up = SetUp {
            provider: "xts".to_owned(),
            server: fake.server_address(),
            key: Secret::new(KEY),
            secret: Secret::new(SECRET),
        };
        market_data.set_up(set_up).await.unwrap_or_else(|problem| panic!("Market Data set-up failed: {problem:?}"));
        wait_until("Market Data connected with today's list", || {
            let status = market_data.status();
            matches!(status.connection, Connection::Connected { .. })
                && matches!(status.stream, StreamView::Connected { .. })
                && matches!(status.list, ListView::InUse { .. })
        })
        .await;
        market_data.pick(nifty()).await.unwrap();
        subscriptions_sent(&app).await;

        let accounts = app.engine.accounts();
        let request = AddAccount {
            provider: "xts".to_owned(),
            name: "CLIENT-04".to_owned(),
            server: fake.server_address(),
            api_version: API_VERSION.to_owned(),
            login_method: "broker_page".to_owned(),
            log_in_by_itself: true,
            key: Secret::new(INVESTOR.key),
            secret: Secret::new(INVESTOR.secret),
            return_url: RETURN_URL.to_owned(),
        };
        let start = accounts.add(request).await.unwrap().window.expect("the login window opens the broker's page");
        let returned = fake.return_address(start.page(), INVESTOR.user_id).unwrap();
        let status = accounts.login_returned(start.login_id, returned).await.unwrap();
        let account_id = status.accounts[0].account_id;
        wait_until("the account logged in", || {
            accounts.status().accounts.iter().any(|a| a.account_id == account_id && a.state == AccountState::LoggedIn)
        })
        .await;

        let strategy = form.name.clone();
        let (strategy_id, secret) = app.strategy_with_nifty(form).await;
        Self { app, fake, account_id, strategy_id, strategy, secret }
    }

    pub async fn stop(self) {
        self.app.stop().await;
    }

    /// Stops the engine and starts it again on the same database (see [`TestApp::restart`]).
    pub async fn restart(self) -> Self {
        let Self { app, fake, account_id, strategy_id, strategy, secret } = self;
        let app = app.restart().await;
        Self { app, fake, account_id, strategy_id, strategy, secret }
    }

    /// Moves the clock to `at` and sends prices until the rules could choose a strike in NIFTY's window now.
    pub async fn prices_at(&self, at: Timestamp) {
        self.app.set_clock(at);
        let market_data = self.app.engine.market_data();
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            self.fake.push_ticks();
            tokio::time::sleep(Duration::from_millis(20)).await;
            let view = market_data.prices_view();
            let chosen = view
                .windows
                .iter()
                .filter(|window| window.name == "NIFTY")
                .flat_map(|window| &window.expiries)
                .any(|expiry| expiry.chooses && expiry.chosen.is_some());
            if chosen {
                return;
            }
            assert!(Instant::now() < deadline, "no strike could be chosen at {at}: {view:#?}");
        }
    }

    /// Moves the clock to `until` as a market day goes for the run: the spot moves a little and every subscribed
    /// contract gets a price at least every 50 seconds (prices go stale after 60 seconds without one, and a spot that
    /// never moves after the open looks like a closed market, rule P3), each of the run's scheduled actions is met at
    /// its exact time, and while the run is acting the clock goes one second at a time, so its 10-second waits for
    /// prices and fills pass as on a real clock. The clock moves on only once Market Data has taken the prices and the
    /// runs have had their tick, as they would within a real second.
    pub async fn market_until(&self, run_id: Uuid, until: Timestamp) {
        let mut at = self.app.now();
        while at < until {
            let card = self.card(run_id);
            let busy = card.decision_id.is_some() || card.preparing.is_some();
            let due = card.schedule.iter().map(|action| action.at).filter(|due| *due > at).min();
            let next = if busy { at.checked_add(SECOND).unwrap() } else { at.checked_add(MARKET_STEP).unwrap() };
            at = due.map_or(next, |due| due.min(next)).min(until);
            self.app.set_clock(at);
            self.fake.move_and_push_ticks();
            self.wait_prices_at(run_id, at).await;
            self.wait_runs_at(run_id, at).await;
            if busy {
                // A fill or a fill check comes from the prices or the time just sent.
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    }

    /// Waits until Market Data has taken the prices of `at`: NIFTY 50's, or while the spots stand still those of the
    /// contracts the run holds.
    async fn wait_prices_at(&self, run_id: Uuid, at: Timestamp) {
        let prices = self.app.engine.market_data().shared_prices();
        let watched: Vec<InstrumentRef> = if self.fake.spots_stand_still() {
            let held = self.card(run_id).positions;
            held.iter()
                .map(|line| InstrumentRef { segment: Segment::NseFo, instrument_id: line.instrument_id })
                .collect()
        } else {
            vec![InstrumentRef { segment: Segment::NseCash, instrument_id: NIFTY_50_ID }]
        };
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let updated = |watched| prices.get(watched).and_then(|touchline| touchline.updated_at);
            if watched.iter().all(|watched| updated(watched).is_some_and(|updated| updated >= at)) {
                return;
            }
            assert!(Instant::now() < deadline, "the prices of {at} did not arrive: {watched:?}");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// Waits until the runs have had their tick at `at`: their cards are worked out at `at` or later, and an action of
    /// the run due at `at` has started (or waits, rule D7).
    pub async fn wait_runs_at(&self, run_id: Uuid, at: Timestamp) {
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let published = self.app.engine.runs().published();
            let ticked = published.at.is_some_and(|worked_out| worked_out >= at);
            let card = published.runs.iter().find(|card| card.run_id == run_id).expect("the run has a card");
            let due_now = card.schedule.iter().any(|action| action.at == at && !action.waits);
            if ticked && !due_now {
                return;
            }
            assert!(Instant::now() < deadline, "the runs did not act at {at}: {:#?}", card.schedule);
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// The New strategy run form as its defaults fill it: 10 lots, start On, the strategy's watch times, the hedge on
    /// at 3% bought at 15:15 and sold at 09:16, the roll at 13:30.
    pub fn form(&self, label: &str) -> RunForm {
        RunForm {
            label: label.to_owned(),
            strategy_id: Some(self.strategy_id),
            exchange: "NSE".to_owned(),
            instrument: "NIFTY".to_owned(),
            account_id: Some(self.account_id),
            lots: "10".to_owned(),
            max_loss: String::new(),
            start_setting: "enter_at_once".to_owned(),
            alert_after_secs: 90,
            square_off_after_secs: 300,
            hedge_on: true,
            hedge_distance: "3".to_owned(),
            hedge_buy_at: "15:15".to_owned(),
            hedge_sell_at: "09:16".to_owned(),
            roll_at: "13:30".to_owned(),
            mode: "paper".to_owned(),
            live_order_type: "limit".to_owned(),
            live_limit_room: "1".to_owned(),
            live_retry_after_secs: 10,
            live_retries_at_best: 1,
        }
    }

    pub async fn start_run(&self) -> Uuid {
        self.start_run_with(self.form("NIFTY ADC TF #1")).await
    }

    pub async fn start_run_with(&self, form: RunForm) -> Uuid {
        self.app.engine.runs().start_run(form).await.unwrap_or_else(|p| panic!("{p:?}"))
    }

    /// Posts the strategy's message for the 1-minute candle starting at `candle_start`, the side held since then after
    /// `previous`; returns its decision number.
    pub async fn post_side_after(&self, side: &str, previous: &str, candle_start: &str) -> i64 {
        let mut body = message(&self.strategy, "NIFTY", side, candle_start, &self.secret);
        body["previous_side"] = previous.into();
        let (status, reply) = self.app.post(&body).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["result"], "accepted", "{reply}");
        reply["decision_id"].as_i64().unwrap()
    }

    pub async fn post_side(&self, side: &str, candle_start: &str) -> i64 {
        self.post_side_after(side, "Flat", candle_start).await
    }

    /// Posts the strategy's message for the candle starting at `candle_start`: `side`, held since the candle starting at
    /// `since` after `previous`. Returns its decision number.
    pub async fn post_held(&self, side: &str, previous: &str, since: &str, candle_start: &str) -> i64 {
        let mut body = message(&self.strategy, "NIFTY", side, candle_start, &self.secret);
        body["previous_side"] = previous.into();
        body["side_since"] = candle(since).into();
        let (status, reply) = self.app.post(&body).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["result"], "accepted", "{reply}");
        reply["decision_id"].as_i64().unwrap()
    }

    /// Posts the strategy's message for the candle starting at `candle_start` on `day`: `side`, held since the candle
    /// starting at `since` (on `since_day`) after `previous`. Returns its decision number.
    pub async fn post_on(&self, day: Date, side: &str, previous: &str, since: (Date, &str), candle_start: &str) -> i64 {
        let mut body = message(&self.strategy, "NIFTY", side, candle_start, &self.secret);
        body["previous_side"] = previous.into();
        body["side_since"] = candle_on(since.0, since.1).into();
        body["candle_time"] = candle_on(day, candle_start).into();
        let (status, reply) = self.app.post(&body).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["result"], "accepted", "{reply}");
        reply["decision_id"].as_i64().unwrap()
    }

    /// Waits until the run has decided the message and nothing it started on it is still under way, sending prices
    /// meanwhile; returns the run's action and reason.
    pub async fn settle(&self, run_id: Uuid, decision_id: i64) -> (String, String) {
        let deadline = Instant::now() + RUN_WAIT;
        let decided = loop {
            let decided: Option<(String, String)> =
                sqlx::query_as("SELECT action, reason FROM run_decision WHERE run_id = $1 AND decision_id = $2")
                    .bind(run_id)
                    .bind(decision_id)
                    .fetch_optional(&mut self.app.db().await)
                    .await
                    .unwrap();
            if let Some(decided) = decided {
                break decided;
            }
            assert!(Instant::now() < deadline, "the run did not decide message D-{decision_id}");
            self.fake.push_ticks();
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        // The decision is stored before the card is published (K-79): a card from before this message shows nothing under
        // way either, and a test that moved on by it would send the next message while the orders are still out.
        self.wait_card(run_id, "nothing under way", |card| {
            card.signal.decision_id.is_some_and(|shown| shown >= decision_id)
                && card.decision_id.is_none()
                && card.preparing.is_none()
        })
        .await;
        decided
    }

    /// Stops the engine, moves the clock to `at` while it is stopped, and starts it again.
    pub async fn restart_at(self, at: Timestamp) -> Self {
        let Self { app, fake, account_id, strategy_id, strategy, secret } = self;
        let clock = Arc::clone(&app.clock);
        let (app, ()) = app.restart_with(move || clock.set(at)).await;
        Self { app, fake, account_id, strategy_id, strategy, secret }
    }

    /// A new trading day's morning: the pretend XTS lists `day`'s contracts, Market Data logs in at 08:25 and takes the
    /// day's list at 08:30, and at 08:50 the owner does the account's daily login.
    pub async fn morning(&self, day: Date) {
        self.morning_without_login(day).await;
        self.app.set_clock(ist_timestamp(day, time(8, 50, 0, 0)));
        self.log_in_again().await;
    }

    /// [`Paper::morning`] before the owner has done the account's daily login: yesterday's session no longer counts.
    pub async fn morning_without_login(&self, day: Date) {
        self.fake.set_dataset(Dataset::standard(day));
        let market_data = self.app.engine.market_data();
        self.app.set_clock(ist_timestamp(day, time(8, 25, 0, 0)));
        wait_until("Market Data's morning login", || {
            matches!(market_data.status().connection, Connection::Connected { .. })
        })
        .await;
        self.app.set_clock(ist_timestamp(day, time(8, 30, 0, 0)));
        wait_until("the day's instrument list", || {
            let status = market_data.status();
            matches!(status.list, ListView::InUse { trading_day, .. } if trading_day == day)
                && matches!(status.stream, StreamView::Connected { .. })
        })
        .await;
        subscriptions_sent(&self.app).await;
    }

    /// Moves the clock on until every subscription request has gone out.
    pub async fn subscriptions_sent(&self) {
        subscriptions_sent(&self.app).await;
    }

    /// Waits until Market Data is logged in again and every subscription has gone out on the new stream.
    pub async fn market_data_streams_again(&self) {
        let market_data = self.app.engine.market_data();
        wait_until("Market Data streams again", || {
            let status = market_data.status();
            matches!(status.connection, Connection::Connected { .. })
                && matches!(status.stream, StreamView::Connected { .. })
        })
        .await;
        subscriptions_sent(&self.app).await;
    }

    /// Edit on Client accounts: the account logs in with its key and secret, and the app does it by itself (brief ALG-25).
    pub async fn log_in_by_itself(&self) {
        let edit = EditAccount {
            account_id: self.account_id,
            name: "CLIENT-04".to_owned(),
            server: self.fake.server_address(),
            api_version: None,
            login_method: Some("key_and_secret".to_owned()),
            log_in_by_itself: Some(true),
            key: None,
            secret: None,
            return_url: RETURN_URL.to_owned(),
            algo: None,
        };
        let started = self.app.engine.accounts().edit(edit).await.unwrap();
        assert!(started.is_none(), "today's session stays");
    }

    /// Waits until the account is logged in by a login the app made after `since`.
    pub async fn app_logged_in_after(&self, since: Timestamp) {
        let accounts = self.app.engine.accounts();
        wait_until("the app logged the account in", || {
            accounts.status().accounts.iter().any(|a| a.logged_in_by_app && a.logged_in_at > Some(since))
        })
        .await;
    }

    /// The day's broker login again, on the pretend broker page.
    pub async fn log_in_again(&self) {
        let accounts = self.app.engine.accounts();
        let start =
            accounts.log_in(self.account_id).await.unwrap().window.expect("the login window opens the broker's page");
        let returned = self.fake.return_address(start.page(), INVESTOR.user_id).unwrap();
        accounts.login_returned(start.login_id, returned).await.unwrap();
        let account_id = self.account_id;
        wait_until("the account logged in again", || {
            accounts.status().accounts.iter().any(|a| a.account_id == account_id && a.state == AccountState::LoggedIn)
        })
        .await;
    }

    /// After a restart: the test key store is in memory and has forgotten every key, as the system store would if its
    /// entries were taken out. The owner types the Market Data keys and the account's keys again, logs in, and gives the
    /// strategy a new secret code (TradingView's alert then sends the new one).
    pub async fn keys_again(&mut self) {
        let market_data = self.app.engine.market_data();
        let set_up = SetUp {
            provider: "xts".to_owned(),
            server: self.fake.server_address(),
            key: Secret::new(KEY),
            secret: Secret::new(SECRET),
        };
        market_data.set_up(set_up).await.unwrap_or_else(|problem| panic!("Market Data set-up failed: {problem:?}"));
        wait_until("Market Data connected again with today's list", || {
            let status = market_data.status();
            matches!(status.connection, Connection::Connected { .. })
                && matches!(status.stream, StreamView::Connected { .. })
                && matches!(status.list, ListView::InUse { .. })
        })
        .await;
        subscriptions_sent(&self.app).await;

        let accounts = self.app.engine.accounts();
        let edit = EditAccount {
            account_id: self.account_id,
            name: "CLIENT-04".to_owned(),
            server: self.fake.server_address(),
            api_version: None,
            login_method: None,
            log_in_by_itself: None,
            key: Some(Secret::new(INVESTOR.key)),
            secret: Some(Secret::new(INVESTOR.secret)),
            return_url: RETURN_URL.to_owned(),
            algo: None,
        };
        let started = accounts.edit(edit).await.unwrap().expect("new keys start a login");
        let start = started.window.expect("the login window opens the broker's page");
        let returned = self.fake.return_address(start.page(), INVESTOR.user_id).unwrap();
        accounts.login_returned(start.login_id, returned).await.unwrap();
        let account_id = self.account_id;
        wait_until("the account logged in with its keys typed again", || {
            accounts.status().accounts.iter().any(|a| a.account_id == account_id && a.state == AccountState::LoggedIn)
        })
        .await;

        let strategies = self.app.engine.strategies();
        strategies.new_code(self.strategy_id).await.unwrap_or_else(|problem| panic!("{problem:?}"));
        let code = strategies.secret_code(self.strategy_id).await.unwrap_or_else(|problem| panic!("{problem:?}"));
        code.expose().clone_into(&mut self.secret);
    }

    /// The run's decision on a message: its action and reason. TradingView gets its answer before the run has decided,
    /// so the decision is waited for.
    pub async fn run_decision(&self, decision_id: i64) -> (String, String) {
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let decided = sqlx::query_as("SELECT action, reason FROM run_decision WHERE decision_id = $1")
                .bind(decision_id)
                .fetch_optional(&mut self.app.db().await)
                .await
                .unwrap();
            if let Some(decided) = decided {
                return decided;
            }
            assert!(Instant::now() < deadline, "no run decided message D-{decision_id}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The price stream is lost and connected again a second later, and the first request has brought back part of
    /// NIFTY's strikes: gives when the next one goes (rule P5: 10 seconds later).
    pub async fn half_the_strikes_stream(&self) -> Timestamp {
        let market_data = self.app.engine.market_data();
        self.fake.drop_streams();
        wait_until("the stream lost", || matches!(market_data.status().stream, StreamView::Reconnecting { .. })).await;
        self.app.set_clock(self.app.now().checked_add(SECOND).unwrap());
        wait_until("part of NIFTY's strikes", || market_data.status().subscriptions.in_use == 100).await;
        market_data.status().requests.expect("the rest of NIFTY's strikes waits").next_at
    }

    pub fn card(&self, run_id: Uuid) -> RunCard {
        let published = self.app.engine.runs().published();
        published.runs.into_iter().find(|card| card.run_id == run_id).expect("the run has a card")
    }

    /// Waits until the run's card passes `test`, sending no prices.
    pub async fn wait_card_quietly(&self, run_id: Uuid, what: &str, test: impl Fn(&RunCard) -> bool) -> RunCard {
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let card = self.card(run_id);
            if test(&card) {
                return card;
            }
            if Instant::now() >= deadline {
                self.fail(run_id, &format!("{what}: the card is still")).await;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Waits until the run's card passes `test`, sending prices meanwhile as a market would.
    pub async fn wait_card(&self, run_id: Uuid, what: &str, test: impl Fn(&RunCard) -> bool) -> RunCard {
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let card = self.card(run_id);
            if test(&card) {
                return card;
            }
            if Instant::now() >= deadline {
                self.fail(run_id, &format!("{what}: the card is still")).await;
            }
            self.fake.push_ticks();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Waits until the run's card passes `test` while the clock moves on a second at a time, as a running clock would:
    /// at each second a run tries again what it could not do at the last one (rule D7).
    pub async fn wait_card_ticking(&self, run_id: Uuid, what: &str, test: impl Fn(&RunCard) -> bool) -> RunCard {
        let deadline = Instant::now() + RUN_WAIT * 3;
        loop {
            let second_ends = Instant::now() + Duration::from_millis(500);
            while Instant::now() < second_ends {
                let card = self.card(run_id);
                if test(&card) {
                    return card;
                }
                self.fake.push_ticks();
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let at = self.app.now().checked_add(SECOND).unwrap();
            if Instant::now() >= deadline {
                self.fail(run_id, &format!("{what} by {at}: the card is still")).await;
            }
            self.prices_at(at).await;
        }
    }

    /// Fails the test with the run's card and what the run did: its events, each with its details (a failed step's
    /// words among them), its paper orders with their fills and cancels, and the prices of the contracts it holds.
    pub async fn fail(&self, run_id: Uuid, what: &str) -> ! {
        let card = self.card(run_id);
        let mut story = vec![format!("{what} {card:#?}"), format!("The clock: {}", self.app.now())];
        // K-48: how long a new connection to the test database takes to open right now.
        let opening = Instant::now();
        let connection = try_admin_connection(&self.app.database).await;
        story.push(format!("A new database connection took {:?} to open", opening.elapsed()));
        match connection {
            Ok(mut db) => {
                let events: Result<Vec<String>, _> = sqlx::query_scalar(
                    "SELECT format('  %s %s (%s) -> %s %s', at, event, coalesce(reason, ''), state_after, details) \
                       FROM run_event WHERE run_id = $1 ORDER BY event_id",
                )
                .bind(run_id)
                .fetch_all(&mut db)
                .await;
                story.push("The run's events:".to_owned());
                story.extend(events.unwrap_or_else(|e| vec![format!("  not read: {e}")]));
                let intents: Result<Vec<String>, _> = sqlx::query_scalar(
                    "SELECT format('  %s %s %s: %s (decision %s)', created_at, operation, step, outcome, decision_id) \
                       FROM order_intent WHERE run_id = $1 ORDER BY created_at, decision_id",
                )
                .bind(run_id)
                .fetch_all(&mut db)
                .await;
                story.push("The run's order intents:".to_owned());
                story.extend(intents.unwrap_or_else(|e| vec![format!("  not read: {e}")]));
                let orders: Result<Vec<String>, _> = sqlx::query_scalar(
                    "SELECT format('  %s %s %s %s (attempt %s): filled at %s, cancelled: %s', o.sent_at, o.side, \
                            o.units, o.symbol, o.attempt, coalesce(f.price::text, 'no'), coalesce(c.reason, 'no')) \
                       FROM paper_order o LEFT JOIN paper_fill f ON f.order_id = o.order_id \
                       LEFT JOIN paper_cancel c ON c.order_id = o.order_id \
                      WHERE o.run_id = $1 ORDER BY o.sent_at, o.created_at",
                )
                .bind(run_id)
                .fetch_all(&mut db)
                .await;
                story.push("The run's paper orders:".to_owned());
                story.extend(orders.unwrap_or_else(|e| vec![format!("  not read: {e}")]));
            }
            Err(e) => story.push(format!("The run's events could not be read: {e}")),
        }
        let prices = self.app.engine.market_data().shared_prices();
        story.push("The prices of the contracts it holds:".to_owned());
        for line in &card.positions {
            let contract = InstrumentRef { segment: Segment::NseFo, instrument_id: line.instrument_id };
            story.push(format!("  {}: {:?}", line.contract, prices.get(&contract)));
        }
        story.push("The app log's warnings and errors of the last minute, and its lines about the run (the tests share one log):".to_owned());
        story.extend(recent_log_lines(run_id));
        panic!("{}", story.join("\n"))
    }

    /// Waits until the run has sent `count` paper orders, sending no prices.
    pub async fn wait_orders(&self, run_id: Uuid, count: usize) -> Vec<OrderRow> {
        let deadline = Instant::now() + RUN_WAIT;
        loop {
            let orders = self.orders(run_id).await;
            if orders.len() >= count {
                return orders;
            }
            assert!(Instant::now() < deadline, "{count} orders: only {orders:#?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The reasons of the run's cancelled paper orders, oldest first.
    pub async fn cancels(&self, run_id: Uuid) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT c.reason FROM paper_cancel c JOIN paper_order o USING (order_id) WHERE o.run_id = $1 \
              ORDER BY o.sent_at, c.at",
        )
        .bind(run_id)
        .fetch_all(&mut self.app.db().await)
        .await
        .unwrap()
    }

    pub async fn orders(&self, run_id: Uuid) -> Vec<OrderRow> {
        sqlx::query_as(
            "SELECT o.decision_id, o.purpose, o.option_type, o.side::text, o.units, o.child_number, o.strike::text, \
                    o.expiry::text, o.instrument_id, o.attempt, f.price::text \
               FROM paper_order o LEFT JOIN paper_fill f ON f.order_id = o.order_id \
              WHERE o.run_id = $1 ORDER BY o.sent_at, o.created_at",
        )
        .bind(run_id)
        .fetch_all(&mut self.app.db().await)
        .await
        .unwrap()
    }

    /// The pretend touchline's last price of an order's contract, in paise (its LTP does not move between ticks).
    pub fn last_price_paise(&self, order: &OrderRow) -> i64 {
        let dataset = self.fake.dataset();
        let id = u64::try_from(order.instrument_id).unwrap();
        let contract = dataset.contracts().into_iter().find(|c| c.id == id).expect("the order's contract is listed");
        let underlying = &dataset.underlyings[contract.underlying];
        premium_paise(&contract, underlying.spot_paise, dataset.trading_day)
    }

    /// The runs' decisions on a message as the Dashboard lists them.
    pub async fn decision_lines(&self, decision_id: i64) -> Vec<RunDecisionLine> {
        let snapshot = self.app.engine.dashboard().await.unwrap();
        let receipt =
            snapshot.receipts.into_iter().find(|r| r.decision_id == Some(decision_id)).expect("the message is listed");
        receipt.decision.expect("the message has its decision").runs
    }

    /// Today's counts on TradingView alerts > Received.
    pub async fn received_counts(&self) -> ReceivedCounts {
        self.app.engine.received(&ReceivedQuery::default()).await.unwrap().counts
    }
}

/// Lets the subscription requests that wait go (rule P5: at least 10 seconds apart): moves the clock to each one's time
/// until none waits.
async fn subscriptions_sent(app: &TestApp) {
    let market_data = app.engine.market_data();
    let deadline = Instant::now() + RUN_WAIT;
    while let Some(requests) = market_data.status().requests {
        if requests.next_at > app.now() {
            app.set_clock(requests.next_at);
        }
        assert!(Instant::now() < deadline, "subscription requests still wait: {requests:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Waits for the message's decision as the screens get it once its run's order intent is written (brief ALG-8 B8).
pub async fn wait_for_outcome(
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
    decision_id: i64,
) -> RunDecisionLine {
    let waiting = async {
        loop {
            if let Ok(EngineEvent::Decision { decision_id: id, decision }) = events.recv().await
                && id == decision_id
                && let Some(line) = decision.runs.into_iter().find(|line| line.outcome.is_some())
            {
                return line;
            }
        }
    };
    tokio::time::timeout(RUN_WAIT, waiting).await.expect("the decision is sent again with its outcome")
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OrderRow {
    pub decision_id: i64,
    pub purpose: String,
    pub option_type: String,
    pub side: String,
    pub units: i32,
    pub child_number: i32,
    pub strike: String,
    pub expiry: String,
    pub instrument_id: i64,
    pub attempt: i32,
    pub price: Option<String>,
}

impl OrderRow {
    pub fn leg(&self) -> (&str, &str, i32) {
        (self.side.as_str(), self.option_type.as_str(), self.units)
    }

    pub fn price(&self) -> Decimal {
        self.price.as_deref().expect("the paper order filled").parse().unwrap()
    }
}

/// A candle of `day` as messages write it, by its start ("11:23" on 11 Dec is 2026-12-11T11:23:00+05:30).
pub fn candle_on(day: Date, start: &str) -> String {
    format!("{day}T{start}:00+05:30")
}

pub async fn wait_until(what: &str, test: impl Fn() -> bool) {
    let deadline = Instant::now() + RUN_WAIT;
    while !test() {
        assert!(Instant::now() < deadline, "{what}: not yet");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub fn paise(paise: i64) -> Decimal {
    Decimal::new(paise, 2)
}

/// The shared app log's warnings and errors of the last minute, and its lines about `run_id` from then: the last 120,
/// each cut to 400 characters.
fn recent_log_lines(run_id: Uuid) -> Vec<String> {
    let Some(folder) = engine::platform::logging::folder() else {
        return vec!["  no app log".to_owned()];
    };
    let newest = std::fs::read_dir(&folder).ok().and_then(|entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.starts_with("app.") && name.ends_with(".log")
            })
            .max_by_key(|entry| entry.metadata().and_then(|metadata| metadata.modified()).ok())
    });
    let Some(text) = newest.and_then(|file| std::fs::read_to_string(file.path()).ok()) else {
        return vec![format!("  no app log could be read in {}", folder.display())];
    };
    let since = Timestamp::now().checked_sub(jiff::SignedDuration::from_secs(60)).unwrap();
    let run = run_id.to_string();
    let mut lines: Vec<String> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(line).ok())
        .filter(|fields| {
            let text_of = |key: &str| fields.get(key).and_then(serde_json::Value::as_str);
            let recent = text_of("ts").and_then(|ts| ts.parse::<Timestamp>().ok()).is_some_and(|ts| ts >= since);
            let loud = matches!(text_of("level"), Some("WARN" | "ERROR"));
            recent && (loud || text_of("run_id") == Some(run.as_str()))
        })
        .map(|mut fields| {
            let mut take = |key: &str| match fields.remove(key) {
                Some(serde_json::Value::String(text)) => text,
                _ => String::new(),
            };
            let head = [take("ts"), take("level"), take("event"), take("message")].join(" ");
            for same_everywhere in ["environment", "service", "mode", "version"] {
                fields.remove(same_everywhere);
            }
            let rest = serde_json::Value::Object(fields).to_string();
            format!("  {head} {}", rest.chars().take(400).collect::<String>())
        })
        .collect();
    let older = lines.len().saturating_sub(120);
    lines.drain(..older);
    lines
}
