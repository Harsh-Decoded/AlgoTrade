//! Live runs through the whole engine against the pretend XTS (brief ALG-9 part 9a test plan; addendum G.3): the client
//! account's algo ID, the Live switch turned on as the owner does it, a live run of 1 lot started once its account's
//! start-up match with the broker is done (rule E1), and what the run placed at the pretend broker and wrote. A
//! development build sends live orders only to the pretend XTS on this computer (rule C12).

use std::time::{Duration, Instant};

use engine::accounts::{AlgoInput, EditAccount};
use engine::runs::{RunCard, RunForm};
use fake_xts::INVESTOR;
use uuid::Uuid;

use super::paper::{Paper, RETURN_URL};

/// Longer than the live route's 10-second waits on the books (brief ALG-9 C8).
const SETTLE_WAIT: Duration = Duration::from_secs(25);

/// One live order as the database holds it, with its last state and what it filled.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LiveOrderRow {
    pub tag: String,
    pub decision_id: i64,
    pub purpose: String,
    pub option_type: String,
    pub side: String,
    pub lots: i32,
    pub order_type: String,
    pub limit_price: Option<String>,
    pub best_price: Option<String>,
    pub try_number: i32,
    pub tries_at_most: i32,
    pub request: serde_json::Value,
    pub state: Option<String>,
    pub broker_order_id: Option<String>,
    pub filled_units: i64,
}

impl LiveOrderRow {
    /// ("buy", "call", 1): side, option and lots.
    pub fn leg(&self) -> (&str, &str, i32) {
        (self.side.as_str(), self.option_type.as_str(), self.lots)
    }
}

impl Paper {
    /// The owner's steps before a live run: the account's algo ID and category in its Live trading section (rule D1),
    /// then Turn on live trading with LIVE typed (rule A2).
    pub async fn go_live(&self) {
        self.set_algo("21001", "211").await;
        self.app.engine.runs().turn_on_live("LIVE".to_owned()).await.unwrap_or_else(|p| panic!("Live on: {p:?}"));
        assert!(self.app.engine.runs().published().live_switch.on, "the switch shows on");
        assert_eq!(INVESTOR.clients[0], "PRETEND01", "the investor key trades its own client");
    }

    /// The account's algo ID and category on Client accounts (rule D1); both empty leave it not set.
    pub async fn set_algo(&self, id: &str, category: &str) {
        let request = EditAccount {
            account_id: self.account_id,
            name: "CLIENT-04".to_owned(),
            server: self.fake.server_address(),
            api_version: None,
            login_method: None,
            log_in_by_itself: None,
            key: None,
            secret: None,
            return_url: RETURN_URL.to_owned(),
            algo: Some(AlgoInput { id: id.to_owned(), category: category.to_owned(), not_needed: false }),
        };
        self.app.engine.accounts().edit(request).await.unwrap_or_else(|p| panic!("the algo ID: {p:?}"));
    }

    /// The New strategy run form for a live run: 1 lot (plan p.27), the brief's live order defaults (limit with 1%
    /// room, retry after 10 s, 1 try at the new best price, then the last try with 2% room).
    pub fn live_form(&self, label: &str) -> RunForm {
        RunForm { mode: "live".to_owned(), lots: "1".to_owned(), ..self.form(label) }
    }

    /// Starts a live run, then moves the clock a second at a time until its account's start-up match with the broker
    /// is done (rule E1): before it, a live run acts on nothing.
    pub async fn start_live_run(&self, form: RunForm) -> Uuid {
        let run_id = self.start_run_with(form).await;
        self.wait_card_ticking(run_id, "matched with the broker at start-up", is_matched).await;
        run_id
    }

    /// The run's live orders, oldest first.
    pub async fn live_orders(&self, run_id: Uuid) -> Vec<LiveOrderRow> {
        sqlx::query_as(
            "SELECT o.tag, o.decision_id, o.purpose, o.option_type, o.side::text AS side, o.lots, o.order_type, \
                    o.limit_price::text AS limit_price, o.best_price::text AS best_price, o.try_number, \
                    o.tries_at_most, o.request, \
                    (SELECT s.state FROM live_order_state s WHERE s.order_id = o.order_id \
                      ORDER BY s.state_id DESC LIMIT 1) AS state, \
                    (SELECT s.broker_order_id FROM live_order_state s WHERE s.order_id = o.order_id \
                      AND s.broker_order_id IS NOT NULL ORDER BY s.state_id DESC LIMIT 1) AS broker_order_id, \
                    COALESCE((SELECT sum(f.units) FROM live_fill f WHERE f.order_id = o.order_id), 0) AS filled_units \
               FROM live_order o WHERE o.run_id = $1 ORDER BY o.written_at, o.created_at",
        )
        .bind(run_id)
        .fetch_all(&mut self.app.db().await)
        .await
        .unwrap()
    }

    /// Waits up to 25 seconds until the run's card passes `test`, sending prices meanwhile: what a live order did can
    /// take the route's own 10-second waits on the books (a cancel to show, a lost order to be found) to settle.
    pub async fn wait_card_settled(&self, run_id: Uuid, what: &str, test: impl Fn(&RunCard) -> bool) -> RunCard {
        let deadline = Instant::now() + SETTLE_WAIT;
        loop {
            let card = self.card(run_id);
            if test(&card) {
                return card;
            }
            if Instant::now() >= deadline {
                self.fail(run_id, &format!("{what}: the card is still")).await;
            }
            self.fake.push_ticks();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Waits until the run's `count`th live order is open at the broker as the app read it (its "open" or
    /// "part_filled" state): the app then follows it, its check counted from when the broker took it, so a test may
    /// move the clock past it.
    pub async fn wait_live_open(&self, run_id: Uuid, count: usize) {
        let deadline = Instant::now() + SETTLE_WAIT;
        loop {
            let orders = self.live_orders(run_id).await;
            let opened: Vec<bool> = {
                let mut db = self.app.db().await;
                let mut opened = Vec::new();
                for order in &orders {
                    let seen: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM live_order_state s JOIN live_order o USING (order_id)                           WHERE o.tag = $1 AND s.state IN ('open', 'part_filled'))",
                    )
                    .bind(&order.tag)
                    .fetch_one(&mut db)
                    .await
                    .unwrap();
                    opened.push(seen);
                }
                opened
            };
            if opened.len() >= count && opened[count - 1] {
                return;
            }
            if Instant::now() >= deadline {
                self.fail(run_id, &format!("live order {count} open at the broker: {orders:#?}")).await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// How many paper orders the run sent: a live run sends none (rule B1).
    pub async fn paper_order_count(&self, run_id: Uuid) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM paper_order WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&mut self.app.db().await)
            .await
            .unwrap()
    }
}

/// The run's card says its account matches the broker.
pub fn is_matched(card: &RunCard) -> bool {
    card.broker_match.as_ref().is_some_and(|line| line.outcome == "matched")
}
