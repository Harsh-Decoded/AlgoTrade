//! Carrying out one step's live orders at the broker (brief ALG-9 C1 to C13; decision 0037; Q-22): every child order in
//! the plan's order (the whole Buy leg before the Sell leg, rule C1), each written to the database before it is sent
//! (C11), sent on the run's client account session (C2) at most 10 order calls a second per account (C10), followed in
//! the account's order book and trade book (C5) until it fills in full or the run's Retry after passes, then cancelled
//! and sent again for what is missing: at the new best price as many times as the run says, then once more with 2% room
//! (C6). Every order is a limit order: NSE takes no market orders from apps (brief ALG-23 L1, decision 0048). A try
//! that finds no fresh price sends nothing and counts as not filled (ALG-23 L6). A rejection is never sent again (C7);
//! an order whose outcome is not known is looked up by its tag and never sent again (C8); a session that ends while
//! orders are out, or anything the books do not settle, makes the run need attention, never a guess (C13; addendum
//! C.9). A development build sends only to the pretend XTS on this computer (C12). The run's rules know nothing of
//! this: the step's report is what a paper step reports (addendum C.11).
//!
//! The order book and the trade book count in units, as the broker's net positions do (rule Y8; the owner's broker,
//! 2026-12-23), while Place Order takes lots, as the document says: UNVERIFIED until the broker answers (Q-24).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use domain::expiry::has_stopped_trading;
use domain::live::limit_price;
use domain::orders::{OptionType, OrderSide};
use domain::run::Attention;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool, Row};
use tokio::sync::Mutex;
use tokio::time::Instant;
use uuid::Uuid;

use super::executor::{PlannedOrder, StepJob, StepReport, leftover, wait_for_price, write_trying_again};
use super::words;
use crate::accounts::{Accounts, BrokerAccess};
use crate::brokers::paper::Fill;
use crate::brokers::xts::Segment;
use crate::brokers::xts::book::BrokerOrder;
use crate::brokers::xts::orders::{BrokerTrade, CancelOutcome, OrderRequest, PlaceOutcome, order_body};
use crate::brokers::xts::rest::XtsError;
use crate::clock::{Clock, start_of_market_day};
use crate::events::{EngineEvent, EventBus};
use crate::market_data::prices::PriceBook;
use crate::platform::db;

/// C12 (PICK 106): a development build (tests, scripts, `just run`) sends live orders only to the pretend XTS on this
/// computer. Only an installed (release) copy can send a real order.
pub const DEVELOPMENT_BUILD: bool = cfg!(debug_assertions);
/// C10 (PICK 104): the broker's limit on order calls (place and cancel) per account.
const ORDER_CALLS_PER_SECOND: usize = 10;
const ONE_SECOND: Duration = Duration::from_secs(1);
/// C8 (PICK 103): how long an order whose outcome is not known is looked for in the order book by its tag.
const LOOK_UP_FOR: Duration = Duration::from_secs(10);
/// How long a cancel may take to show in the order book, and the trade book to show what the order book says filled.
const BOOKS_SETTLE_IN: Duration = Duration::from_secs(10);
/// The event of a live record's write that is tried again (Q-20 applies, C11).
const LIVE_WRITE_RETRIED: &str = "live.write_retried";

/// The tools the live order route uses: one per runs service, shared by every live step.
#[derive(Clone)]
pub struct Live {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub prices: Arc<PriceBook>,
    pub bus: EventBus,
    pub accounts: Accounts,
    desks: Arc<StdMutex<HashMap<Uuid, Arc<Desk>>>>,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").finish_non_exhaustive()
    }
}

impl Live {
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>, prices: Arc<PriceBook>, bus: EventBus, accounts: Accounts) -> Self {
        Self { pool, clock, prices, bus, accounts, desks: Arc::default() }
    }

    /// The account's desk: its order-call throttle and the books its runs follow their orders in (C5, C10).
    fn desk(&self, account_id: Uuid) -> Arc<Desk> {
        let mut desks = self.desks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(desks.entry(account_id).or_insert_with(|| Arc::new(Desk::new(Arc::clone(&self.clock)))))
    }
}

/// One client account's order calls and books, shared by all its live runs.
#[derive(Debug)]
struct Desk {
    clock: Arc<dyn Clock>,
    /// When each of the last order calls went out, oldest first (C10).
    calls: Mutex<VecDeque<Instant>>,
    /// The books as last read; one read serves every run waiting for it (C5).
    books: Mutex<Arc<Books>>,
}

impl Desk {
    fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock, calls: Mutex::default(), books: Mutex::default() }
    }

    /// Waits until an order call may go out (C10): at most 10 in any second, in arrival order.
    async fn order_call_turn(&self) {
        let mut calls = self.calls.lock().await;
        loop {
            let now = Instant::now();
            while calls.front().is_some_and(|at| now.duration_since(*at) >= ONE_SECOND) {
                calls.pop_front();
            }
            if calls.len() < ORDER_CALLS_PER_SECOND {
                calls.push_back(now);
                return;
            }
            let oldest = calls.front().copied().unwrap_or(now);
            tokio::time::sleep((oldest + ONE_SECOND).saturating_duration_since(now)).await;
        }
    }

    /// The books read after the read numbered `seen`: the account's order book and trade book are read again (each at
    /// most once a second, the client's pacing) unless another run's wait already brought a newer read. That a session
    /// had ended is never passed on from such a read: the account may have been logged in again since (brief ALG-25 J3),
    /// and an order sent on the new session must be followed. Nothing read on an earlier market day is used: the broker
    /// may give that day's order numbers again (K-84).
    async fn books_after(&self, access: &BrokerAccess, seen: u64) -> Arc<Books> {
        let today = start_of_market_day(self.clock.now());
        let mut books = self.books.lock().await;
        if books.day != Some(today) {
            *books = Arc::new(Books { read: books.read, day: Some(today), ..Books::default() });
        } else if books.read > seen && !matches!(books.problem, Some(ReadProblem::SessionEnded(_))) {
            return Arc::clone(&books);
        }
        let orders = access.client.order_book(&access.api).await;
        let trades = match &orders {
            Ok(_) => Some(access.client.trade_book(&access.api).await),
            Err(_) => None,
        };
        let mut next = Books::clone(&books);
        next.read += 1;
        next.problem = None;
        match (orders, trades) {
            (Ok((orders, _)), Some(Ok((trades, _)))) => next.merge(orders, trades),
            (Err(e), _) | (_, Some(Err(e))) => next.problem = Some(ReadProblem::of(e)),
            (Ok(_), None) => {}
        }
        *books = Arc::new(next);
        Arc::clone(&books)
    }
}

/// The account's books as the app has read them today.
#[derive(Debug, Clone, Default)]
struct Books {
    /// Grows with each read, over the days too: a wait knows by it which read is new.
    read: u64,
    /// The market day they were read on; each day starts with empty books.
    day: Option<Timestamp>,
    /// By the broker's order number.
    orders: HashMap<String, BrokerOrder>,
    /// Each order's executions by the broker's trade number: an execution counts once.
    trades: HashMap<String, BTreeMap<String, BrokerTrade>>,
    /// Why the latest read gave nothing new.
    problem: Option<ReadProblem>,
}

impl Books {
    /// Out-of-order or repeated rows change nothing: an execution counts once and a finished order never goes back
    /// to open (brief EDGE CASES).
    fn merge(&mut self, orders: Vec<BrokerOrder>, trades: Vec<BrokerTrade>) {
        for order in orders {
            let finished = self.orders.get(&order.order_id).is_some_and(|old| status_of(&old.status).is_finished());
            if !finished || status_of(&order.status).is_finished() {
                self.orders.insert(order.order_id.clone(), order);
            }
        }
        for trade in trades {
            self.trades.entry(trade.broker_order_id.clone()).or_default().insert(trade.trade_number.clone(), trade);
        }
    }

    fn by_tag(&self, tag: &str) -> Option<&BrokerOrder> {
        self.orders.values().find(|order| order.tag == tag)
    }

    /// The units the trade book shows filled for an order.
    fn traded_units(&self, broker_order_id: &str) -> i64 {
        self.trades.get(broker_order_id).map_or(0, |trades| trades.values().map(|trade| trade.quantity).sum())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ReadProblem {
    SessionEnded(String),
    Failed(String),
}

impl ReadProblem {
    fn of(error: XtsError) -> Self {
        match error {
            XtsError::SessionEnded { description, .. } => ReadProblem::SessionEnded(description),
            other => ReadProblem::Failed(other.to_string()),
        }
    }
}

/// An order's status in the broker's words, as the app follows it (the document's Order Status list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OrderStatus {
    /// New, Open, PendingNew, Replaced, PendingReplace, PendingCancel and any the app does not know.
    Open,
    PartFilled,
    Filled,
    Cancelled,
    Rejected,
}

impl OrderStatus {
    const fn is_finished(self) -> bool {
        matches!(self, OrderStatus::Filled | OrderStatus::Cancelled | OrderStatus::Rejected)
    }
}

fn status_of(text: &str) -> OrderStatus {
    match text.trim().to_ascii_lowercase().as_str() {
        "filled" => OrderStatus::Filled,
        "partiallyfilled" => OrderStatus::PartFilled,
        "cancelled" | "canceled" => OrderStatus::Cancelled,
        "rejected" => OrderStatus::Rejected,
        _ => OrderStatus::Open,
    }
}

/// Why a child order stopped short of filling in full.
enum ChildEnd {
    /// The leg has failed: the rules act (C6, C7; safety rule 5).
    Failed(String),
    /// What the orders did is not known: the run needs attention (C8, C13).
    CannotTell(Attention, String),
}

/// Sends every order of the step, one at a time, and reports, as the paper route does.
pub async fn execute(live: &Live, job: &StepJob) -> StepReport {
    let mut report = StepReport::new(job);
    let access = live.accounts.watch().borrow().sessions.get(&job.account_id).cloned();
    let Some(access) = access else {
        report.failed = Some(domain::run::Leftover::Nothing);
        report.failure_detail =
            Some("the broker session ended before the orders went out: nothing was sent".to_owned());
        return report;
    };
    let desk = live.desk(job.account_id);
    for (index, planned) in job.orders.iter().enumerate() {
        match child(live, job, &access, &desk, planned, &mut report).await {
            Ok(()) => {}
            Err(ChildEnd::Failed(detail)) => {
                report.failed = Some(leftover(job, index, &report.fills));
                report.failure_detail = Some(detail);
                return report;
            }
            Err(ChildEnd::CannotTell(attention, detail)) => {
                report.cannot_tell = Some(attention);
                report.failure_detail = Some(detail);
                return report;
            }
        }
    }
    report
}

/// One child order through its tries (C6): what is missing after each check goes again, until it is filled in full or
/// every try is used.
async fn child(
    live: &Live,
    job: &StepJob,
    access: &BrokerAccess,
    desk: &Desk,
    planned: &PlannedOrder,
    report: &mut StepReport,
) -> Result<(), ChildEnd> {
    let lot_size = planned.contract.lot_size.max(1);
    let mut rest = planned.units / lot_size;
    let orders = job.live_orders;
    let mut tries = 0;
    let mut not_priced = None;
    while let Some(room_percent) = orders.room_of_try(tries + 1) {
        if tries > 0 {
            tracing::warn!(event = "live.order.retried", mode = "live", decision_id = job.decision_id, run_number = job.run_number, symbol = %planned.contract.symbol, missing_lots = rest, room_percent = %room_percent, "Not filled in full by its check: what is missing goes again");
        }
        tries += 1;
        match price_limit(live, job, planned, room_percent).await {
            Ok((limit, best)) => {
                not_priced = None;
                let ask = Try { number: tries, at_most: orders.tries_at_most(), lots: rest, limit, best };
                let filled = one_try(live, job, access, desk, planned, &ask, report).await?;
                rest -= filled.min(rest);
            }
            Err(why) => {
                not_priced = Some(why);
                tracing::warn!(event = "live.order.not_priced", mode = "live", decision_id = job.decision_id, symbol = %planned.contract.symbol, try_number = tries, why = %why, "No limit price by the check: this try counts as not filled");
            }
        }
        if rest == 0 {
            return Ok(());
        }
    }
    // ALG-23 L6: the reason also says when the last try could not go out, and why.
    let last = not_priced.map(|why| format!("; the last try was not sent: {why}")).unwrap_or_default();
    Err(ChildEnd::Failed(format!(
        "{} {} was not filled in full after {tries} tries: {rest} of {} lots missing{last}",
        side_words(planned.side),
        planned.contract.short_name(""),
        planned.units / lot_size
    )))
}

/// One try of a child order.
struct Try {
    number: u32,
    at_most: u32,
    lots: u32,
    /// Its limit price (C4), and the best price it was worked out from.
    limit: Decimal,
    best: Decimal,
}

/// One priced try: written, sent, followed until it fills or its check, then cancelled for what is missing once the
/// broker confirms the cancel. Returns the lots it filled.
async fn one_try(
    live: &Live,
    job: &StepJob,
    access: &BrokerAccess,
    desk: &Desk,
    planned: &PlannedOrder,
    ask: &Try,
    report: &mut StepReport,
) -> Result<u32, ChildEnd> {
    let retry_after = Duration::from_secs(job.live_orders.retry_after_secs.into());
    let (algo_id, algo_category) = access.algo.order_fields();
    let mut request = OrderRequest {
        segment: planned.contract.segment.clone(),
        instrument_id: planned.contract.instrument_id,
        side: planned.side,
        lots: ask.lots,
        limit_price: ask.limit,
        tag: String::new(),
        algo_id,
        algo_category,
    };
    desk.order_call_turn().await;
    let order_id = Uuid::new_v4();
    let written_at = live.clock.now();
    if has_stopped_trading(planned.contract.expiry, written_at) {
        return Err(ChildEnd::Failed(words::stopped_trading(&planned.contract)));
    }
    // C11: written before it is sent; a database that does not take it within the tries (Q-20) means it is not sent.
    let written = write_trying_again(job, LIVE_WRITE_RETRIED, "live order", || {
        let pool = live.pool.clone();
        let dealer = access.api.dealer_client.clone();
        let row = OrderRow { order_id, written_at, job, planned, ask, dealer };
        let mut request = request.clone();
        async move {
            let mut conn = pool.acquire().await?;
            let tag = write_order(&mut conn, &row, &mut request).await?;
            Ok::<_, sqlx::Error>(tag)
        }
    })
    .await;
    request.tag = match written {
        Ok(tag) => tag,
        Err(e) => return Err(ChildEnd::Failed(format!("the live order could not be written: {}", db::describe(&e)))),
    };
    live.bus.publish(EngineEvent::Records);
    let what = order_words(planned, ask);
    // C12: a development build reaches only the pretend XTS on this computer.
    if DEVELOPMENT_BUILD && !access.api.api.is_this_computer() {
        let detail = format!(
            "not sent: a development build sends live orders only to the pretend XTS on this computer, not to {}",
            access.api.api.describe()
        );
        state(live, job, order_id, State::new("not_sent").detail(&detail)).await;
        tracing::error!(event = "live.order.not_sent", mode = "live", decision_id = job.decision_id, tag = %request.tag, "A development build refused a live order to a real broker");
        return Err(ChildEnd::Failed(format!("{what}: {detail}")));
    }
    let sent = Instant::now();
    tracing::info!(event = "live.order.sent", mode = "live", decision_id = job.decision_id, run_number = job.run_number, tag = %request.tag, symbol = %planned.contract.symbol, side = planned.side.as_str(), lots = ask.lots, order_type = "limit", limit = %ask.limit, best = %ask.best, try_number = ask.number, tries_at_most = ask.at_most, "Live order sent");
    let outcome = access.client.place_order(&access.api, &request).await;
    let answered_us = micros(sent.elapsed());
    let broker_order_id = match outcome {
        PlaceOutcome::Placed { broker_order_id } => {
            state(live, job, order_id, State::new("answered").broker(&broker_order_id).latency(answered_us)).await;
            tracing::info!(event = "live.order.answered", mode = "live", decision_id = job.decision_id, tag = %request.tag, broker_order_id = %broker_order_id, latency_us = answered_us, "The broker took the order");
            broker_order_id
        }
        PlaceOutcome::Rejected { reason } => {
            state(live, job, order_id, State::new("rejected").detail(&reason).latency(answered_us)).await;
            tracing::warn!(event = "live.order.rejected", mode = "live", decision_id = job.decision_id, tag = %request.tag, reason = %reason, "The broker rejected the order");
            return Err(ChildEnd::Failed(format!("the broker rejected {what}: {reason}")));
        }
        PlaceOutcome::SessionEnded { reason } => {
            let detail = format!("the broker session ended: {reason}");
            state(live, job, order_id, State::new("rejected").detail(&detail).latency(answered_us)).await;
            return Err(ChildEnd::CannotTell(Attention::SessionEnded, format!("{what}: {detail}")));
        }
        PlaceOutcome::Unknown { reason } => {
            state(live, job, order_id, State::new("outcome_unknown").detail(&reason)).await;
            tracing::warn!(event = "live.order.outcome_unknown", mode = "live", decision_id = job.decision_id, tag = %request.tag, reason = %reason, "No answer to the order: looking for it by its tag");
            match look_up(desk, access, &request.tag).await {
                Some(found) => {
                    state(live, job, order_id, State::new("found").broker(&found)).await;
                    found
                }
                None => {
                    state(live, job, order_id, State::new("not_found")).await;
                    let detail = format!(
                        "the outcome of {what} (tag {}) is not known: it is not in the order book. Check {} at the broker",
                        request.tag, access.account_name
                    );
                    return Err(ChildEnd::CannotTell(Attention::OrdersUnclear, detail));
                }
            }
        }
    };
    // C6: the run's Retry after counts on the app's clock, as the paper fill check does (ALG-8 C8).
    let check_at = live.clock.now() + SignedDuration::try_from(retry_after).unwrap_or(SignedDuration::from_secs(10));
    let followed = Followed {
        order_id,
        broker_order_id: &broker_order_id,
        tag: &request.tag,
        lots: ask.lots,
        lot_size: planned.contract.lot_size.max(1),
        sent,
    };
    follow(live, job, access, desk, planned, &followed, check_at, &what, report).await
}

/// C4: a try's limit price and the fresh best price it comes from, made worse by the try's room and rounded to the tick;
/// it waits for a price up to the check, as a paper order does (ALG-8 C7).
async fn price_limit(
    live: &Live,
    job: &StepJob,
    planned: &PlannedOrder,
    room_percent: Decimal,
) -> Result<(Decimal, Decimal), &'static str> {
    let instrument = planned.contract.instrument().ok_or("the contract's segment is not known")?;
    let deadline = live.clock.now() + SignedDuration::from_secs(job.live_orders.retry_after_secs.into());
    let (best, _) = wait_for_price(&live.prices, &live.clock, instrument, planned.side, deadline)
        .await
        .ok_or("no fresh price on its side")?;
    let tick = planned.tick.ok_or("the contract's tick size is not in today's list")?;
    let limit = limit_price(planned.side, best, room_percent, tick).ok_or("no usable price")?;
    Ok((limit, best))
}

/// C8: an order whose outcome is not known, looked for in the order book by its tag for 10 seconds.
async fn look_up(desk: &Desk, access: &BrokerAccess, tag: &str) -> Option<String> {
    let until = Instant::now() + LOOK_UP_FOR;
    let mut seen = 0;
    while Instant::now() < until {
        let books = desk.books_after(access, seen).await;
        seen = books.read;
        if let Some(order) = books.by_tag(tag) {
            return Some(order.order_id.clone());
        }
        if matches!(books.problem, Some(ReadProblem::SessionEnded(_))) {
            return None;
        }
    }
    None
}

/// An order at the broker being followed.
struct Followed<'a> {
    order_id: Uuid,
    broker_order_id: &'a str,
    tag: &'a str,
    lots: u32,
    lot_size: u32,
    sent: Instant,
}

impl Followed<'_> {
    /// What was ordered, in the books' units.
    fn units(&self) -> i64 {
        i64::from(self.lots) * i64::from(self.lot_size)
    }

    /// Rule Y8: the lots in the units the books show filled. `Err` (rule Y9): they are not whole lots, or more than was
    /// ordered, so what the order did is not known.
    fn lots_in(&self, units: i64) -> Result<u32, String> {
        if units > self.units() {
            return Err(format!("the broker shows {units} units filled for an order of {}", self.units()));
        }
        if units % i64::from(self.lot_size) != 0 {
            return Err(format!("the broker shows {units} units filled, not whole lots of {}", self.lot_size));
        }
        Ok(self.whole_lots_in(units))
    }

    /// The whole lots in the units filled so far, for the order's own line while it is still out.
    fn whole_lots_in(&self, units: i64) -> u32 {
        u32::try_from(units / i64::from(self.lot_size)).unwrap_or(0)
    }
}

/// C5, C6: follows the order until it fills in full or its check; then the rest is cancelled and, once the broker
/// confirms it, what filled is written. Returns the lots filled.
#[allow(clippy::too_many_arguments)]
async fn follow(
    live: &Live,
    job: &StepJob,
    access: &BrokerAccess,
    desk: &Desk,
    planned: &PlannedOrder,
    order: &Followed<'_>,
    check_at: Timestamp,
    what: &str,
    report: &mut StepReport,
) -> Result<u32, ChildEnd> {
    let mut seen = 0;
    let mut last_status = None;
    // Whether the app's own cancel ended it (and wrote it cancelled); otherwise the exchange may have.
    let mut cancelled_by_app = false;
    let mut books = loop {
        let books = desk.books_after(access, seen).await;
        seen = books.read;
        if let Some(ReadProblem::SessionEnded(reason)) = &books.problem {
            return Err(session_ended(what, reason));
        }
        let status = books.orders.get(order.broker_order_id).map(|o| status_of(&o.status));
        if status != last_status {
            last_status = status;
            note_status(live, job, order, &books).await;
        }
        let traded = books.traded_units(order.broker_order_id);
        if status.is_some_and(OrderStatus::is_finished) || traded >= order.units() {
            break books;
        }
        if live.clock.now() >= check_at {
            cancelled_by_app = true;
            break cancel(live, job, access, desk, order, what).await?;
        }
    };
    // The trade book can trail the order book by a moment: what it says filled is waited for (never a guess). An order
    // it calls filled is filled for all that was ordered.
    let until = Instant::now() + BOOKS_SETTLE_IN;
    loop {
        let reported = books.orders.get(order.broker_order_id).map_or(0, |o| match status_of(&o.status) {
            OrderStatus::Filled => order.units(),
            _ => o.filled_quantity,
        });
        if books.traded_units(order.broker_order_id) >= reported {
            break;
        }
        if Instant::now() >= until {
            let detail = format!(
                "{what}: by the order book {reported} units are filled, but the trade book shows {}; check {} at the broker",
                books.traded_units(order.broker_order_id),
                access.account_name
            );
            return Err(ChildEnd::CannotTell(Attention::OrdersUnclear, detail));
        }
        books = desk.books_after(access, books.read).await;
    }
    let filled = order.lots_in(books.traded_units(order.broker_order_id)).map_err(|why| {
        let detail = format!("{what}: {why}; check {} at the broker", access.account_name);
        ChildEnd::CannotTell(Attention::OrdersUnclear, detail)
    })?;
    write_fills(live, job, planned, order, &books, report).await?;
    let latency = micros(order.sent.elapsed());
    let broker_order = books.orders.get(order.broker_order_id);
    let status = broker_order.map(|o| status_of(&o.status));
    let reason = broker_order.map(|o| o.reason.clone()).unwrap_or_default();
    if status == Some(OrderStatus::Rejected) {
        // C7, C11: the broker's risk check rejected it after taking it; written with its words, never sent again.
        let row = State::new("rejected").broker(order.broker_order_id).filled(filled).detail(&reason);
        state(live, job, order.order_id, row).await;
        tracing::warn!(event = "live.order.rejected", mode = "live", decision_id = job.decision_id, tag = %order.tag, reason = %reason, "The broker rejected the order");
        return Err(ChildEnd::Failed(format!("the broker rejected {what}: {reason}")));
    }
    if filled == order.lots {
        let row = State::new("filled").broker(order.broker_order_id).filled(filled).latency(latency);
        state(live, job, order.order_id, row).await;
        tracing::info!(event = "live.order.filled", mode = "live", decision_id = job.decision_id, tag = %order.tag, lots = filled, latency_us = latency, "Live order filled");
        return Ok(filled);
    }
    if status == Some(OrderStatus::Cancelled) && !cancelled_by_app {
        // EDGE CASES: cancelled at the exchange or the broker, not by the app; C6 goes on with what is missing.
        let row = State::new("cancelled").broker(order.broker_order_id).filled(filled).detail(&reason);
        state(live, job, order.order_id, row).await;
        tracing::warn!(event = "live.order.cancelled", mode = "live", decision_id = job.decision_id, tag = %order.tag, filled_lots = filled, reason = %reason, "The exchange cancelled the rest of the order");
    } else {
        tracing::warn!(event = "live.order.part_filled", mode = "live", decision_id = job.decision_id, tag = %order.tag, lots = filled, of = order.lots, "Live order not filled in full by its check");
    }
    Ok(filled)
}

/// The rest of an order not filled by its check is cancelled (C6); the order book decides what it did (C8).
async fn cancel(
    live: &Live,
    job: &StepJob,
    access: &BrokerAccess,
    desk: &Desk,
    order: &Followed<'_>,
    what: &str,
) -> Result<Arc<Books>, ChildEnd> {
    desk.order_call_turn().await;
    let outcome = access.client.cancel_order(&access.api, order.broker_order_id, order.tag).await;
    let detail = match &outcome {
        CancelOutcome::Sent => None,
        CancelOutcome::Refused { reason } | CancelOutcome::Unknown { reason } => Some(reason.clone()),
        CancelOutcome::SessionEnded { reason } => return Err(session_ended(what, reason)),
    };
    let mut row = State::new("cancel_sent").broker(order.broker_order_id);
    if let Some(detail) = &detail {
        row = row.detail(detail);
    }
    state(live, job, order.order_id, row).await;
    tracing::warn!(event = "live.order.cancel_sent", mode = "live", decision_id = job.decision_id, tag = %order.tag, answer = ?detail, "Not filled by its check: the rest is cancelled");
    let until = Instant::now() + BOOKS_SETTLE_IN;
    let mut seen = 0;
    loop {
        let books = desk.books_after(access, seen).await;
        seen = books.read;
        if let Some(ReadProblem::SessionEnded(reason)) = &books.problem {
            return Err(session_ended(what, reason));
        }
        let status = books.orders.get(order.broker_order_id).map(|o| status_of(&o.status));
        if status.is_some_and(OrderStatus::is_finished) {
            if status == Some(OrderStatus::Cancelled) {
                let filled = order.whole_lots_in(books.traded_units(order.broker_order_id));
                let row = State::new("cancelled").broker(order.broker_order_id).filled(filled);
                state(live, job, order.order_id, row).await;
                tracing::warn!(event = "live.order.cancelled", mode = "live", decision_id = job.decision_id, tag = %order.tag, filled_lots = filled, "Live order cancelled");
            }
            return Ok(books);
        }
        if Instant::now() >= until {
            let detail = format!(
                "{what}: its cancel was not confirmed within {} seconds, so what it does is not known; check {} at the broker",
                BOOKS_SETTLE_IN.as_secs(),
                access.account_name
            );
            return Err(ChildEnd::CannotTell(Attention::OrdersUnclear, detail));
        }
    }
}

/// A status the order book shows for the first time: written with the order (C11).
async fn note_status(live: &Live, job: &StepJob, order: &Followed<'_>, books: &Books) {
    let Some(broker) = books.orders.get(order.broker_order_id) else {
        return;
    };
    let name = match status_of(&broker.status) {
        OrderStatus::Open => "open",
        OrderStatus::PartFilled => "part_filled",
        // Filled, cancelled and rejected are written once what filled is known.
        _ => return,
    };
    let filled = order.whole_lots_in(books.traded_units(order.broker_order_id));
    let row = State::new(name).broker(order.broker_order_id).status(&broker.status).filled(filled);
    state(live, job, order.order_id, row).await;
}

/// Writes each execution of the order once (by its trade number) and adds it to the step's fills (C5, C9).
async fn write_fills(
    live: &Live,
    job: &StepJob,
    planned: &PlannedOrder,
    order: &Followed<'_>,
    books: &Books,
    report: &mut StepReport,
) -> Result<(), ChildEnd> {
    let Some(trades) = books.trades.get(order.broker_order_id) else {
        return Ok(());
    };
    let now = live.clock.now();
    for trade in trades.values() {
        let units = u32::try_from(trade.quantity).unwrap_or(0);
        let fill = Fill {
            fill_id: Uuid::new_v4(),
            kind: "order",
            order_id: Some(order.order_id),
            run_id: job.run_id,
            decision_id: job.decision_id,
            account_id: job.account_id,
            period_id: Uuid::nil(),
            segment: planned.contract.segment(),
            instrument_id: planned.contract.instrument_id,
            symbol: planned.contract.symbol.clone(),
            expiry: planned.contract.expiry,
            strike: planned.contract.strike,
            option: planned.contract.option_type(),
            side: planned.side,
            units,
            lot_size: Some(planned.contract.lot_size),
            price: trade.price,
            quote_at: None,
            spot: None,
            filled_at: trade.at.unwrap_or(now),
        };
        let written = write_trying_again(job, LIVE_WRITE_RETRIED, "live fill", || {
            let (pool, fill, trade_number, trace_id) =
                (live.pool.clone(), fill.clone(), trade.trade_number.clone(), job.trace_id);
            async move { write_fill(&mut *pool.acquire().await?, &fill, Some(&trade_number), trace_id).await }
        })
        .await;
        if let Err(e) = written {
            let detail = format!(
                "the broker filled {} but the fill (trade {}) could not be written: {}",
                planned.contract.symbol,
                trade.trade_number,
                db::describe(&e)
            );
            return Err(ChildEnd::CannotTell(Attention::OrdersUnclear, detail));
        }
        live.bus.publish(EngineEvent::Records);
        tracing::info!(event = "live.filled", mode = "live", decision_id = job.decision_id, tag = %order.tag, trade_number = %trade.trade_number, units, price = %trade.price, "Live execution");
        report.fills.push(fill);
    }
    Ok(())
}

fn session_ended(what: &str, reason: &str) -> ChildEnd {
    ChildEnd::CannotTell(
        Attention::SessionEnded,
        format!("{what}: the broker session ended while it was out ({reason})"),
    )
}

/// "Buy NIFTY 22 Dec 24300 CE (1 lot, limit 184.30 (best ask 182.45), try 1 of 3)", for the event log and alerts.
fn order_words(planned: &PlannedOrder, ask: &Try) -> String {
    let lots = super::words::lots_words(u64::from(ask.lots));
    let touch = match planned.side {
        OrderSide::Buy => "ask",
        OrderSide::Sell => "bid",
    };
    format!(
        "{} {} ({lots}, limit {} (best {touch} {}), try {} of {})",
        side_words(planned.side),
        planned.contract.symbol,
        ask.limit,
        ask.best,
        ask.number,
        ask.at_most
    )
}

const fn side_words(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "Buy",
        OrderSide::Sell => "Sell",
    }
}

fn micros(elapsed: Duration) -> i64 {
    i64::try_from(elapsed.as_micros()).unwrap_or(i64::MAX)
}

/// What a live order row needs.
struct OrderRow<'a> {
    order_id: Uuid,
    /// On the app's clock, as its states and fills are (standard 5.15; part 9b: the records screens' day).
    written_at: Timestamp,
    job: &'a StepJob,
    planned: &'a PlannedOrder,
    ask: &'a Try,
    dealer: Option<String>,
}

/// Writes a live order before it is sent, with its tag "R<run>-<order>" (C11, PICK 105) and the request as it will
/// be sent (it carries no token or key). Returns the tag.
async fn write_order(
    conn: &mut PgConnection,
    row: &OrderRow<'_>,
    request: &mut OrderRequest,
) -> Result<String, sqlx::Error> {
    let number: i64 = sqlx::query_scalar("SELECT nextval('live_order_number_seq')").fetch_one(&mut *conn).await?;
    request.tag = format!("R{}-{number}", row.job.run_number);
    let body = order_body(request, row.dealer.as_deref());
    let contract = &row.planned.contract;
    let latency_us = micros(row.job.started.elapsed());
    sqlx::query(
        "INSERT INTO live_order (order_id, tag, run_id, run_number, decision_id, intent_id, account_id, purpose, \
         child_number, try_number, tries_at_most, order_type, exchange_segment, instrument_id, symbol, expiry, strike, \
         option_type, side, lots, lot_size, limit_price, best_price, request, written_at, latency_us, mode, trace_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'limit', $12, $13, $14, $15, $16::numeric, $17, \
         $18::order_side, $19, $20, $21::numeric, $22::numeric, $23, $24, $25, 'live', $26)",
    )
    .bind(row.order_id)
    .bind(&request.tag)
    .bind(row.job.run_id)
    .bind(row.job.run_number)
    .bind(row.job.decision_id)
    .bind(row.job.intent_id)
    .bind(row.job.account_id)
    .bind(row.planned.purpose.as_str())
    .bind(i32::try_from(row.planned.child_number).unwrap_or(i32::MAX))
    .bind(i32::try_from(row.ask.number).unwrap_or(i32::MAX))
    .bind(i32::try_from(row.ask.at_most).unwrap_or(i32::MAX))
    .bind(&contract.segment)
    .bind(i64::try_from(contract.instrument_id).unwrap_or(i64::MAX))
    .bind(&contract.symbol)
    .bind(jiff_sqlx::Date::from(contract.expiry))
    .bind(contract.strike.to_string())
    .bind(&contract.option)
    .bind(row.planned.side.as_str())
    .bind(i32::try_from(row.ask.lots).unwrap_or(i32::MAX))
    .bind(i32::try_from(contract.lot_size).unwrap_or(i32::MAX))
    .bind(row.ask.limit.to_string())
    .bind(row.ask.best.to_string())
    .bind(&body)
    .bind(jiff_sqlx::Timestamp::from(row.written_at))
    .bind(latency_us)
    .bind(row.job.trace_id)
    .execute(&mut *conn)
    .await?;
    Ok(request.tag.clone())
}

/// One state of a live order (C11).
struct State<'a> {
    name: &'static str,
    broker_order_id: Option<&'a str>,
    broker_status: Option<&'a str>,
    filled_lots: Option<u32>,
    detail: Option<&'a str>,
    latency_us: Option<i64>,
}

impl<'a> State<'a> {
    const fn new(name: &'static str) -> Self {
        Self { name, broker_order_id: None, broker_status: None, filled_lots: None, detail: None, latency_us: None }
    }

    const fn broker(mut self, broker_order_id: &'a str) -> Self {
        self.broker_order_id = Some(broker_order_id);
        self
    }

    const fn status(mut self, status: &'a str) -> Self {
        self.broker_status = Some(status);
        self
    }

    const fn filled(mut self, lots: u32) -> Self {
        self.filled_lots = Some(lots);
        self
    }

    const fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    const fn latency(mut self, latency_us: i64) -> Self {
        self.latency_us = Some(latency_us);
        self
    }
}

/// Writes a state; one the database does not take is logged (the order and its fills are what count).
async fn state(live: &Live, job: &StepJob, order_id: Uuid, row: State<'_>) {
    let detail = row.detail.map(|detail| detail.chars().take(400).collect::<String>());
    let broker_order_id = row.broker_order_id.map(|id| id.chars().take(40).collect::<String>());
    let broker_status = row.broker_status.map(|status| status.chars().take(40).collect::<String>());
    let result = sqlx::query(
        "INSERT INTO live_order_state (order_id, at, state, broker_order_id, broker_status, filled_lots, detail, \
         latency_us, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(order_id)
    .bind(jiff_sqlx::Timestamp::from(live.clock.now()))
    .bind(row.name)
    .bind(broker_order_id)
    .bind(broker_status)
    .bind(row.filled_lots.map(|lots| i32::try_from(lots).unwrap_or(i32::MAX)))
    .bind(detail)
    .bind(row.latency_us)
    .bind(job.trace_id)
    .execute(&live.pool)
    .await;
    match result {
        Ok(_) => live.bus.publish(EngineEvent::Records),
        Err(e) => {
            tracing::error!(event = "live.order.state_not_written", mode = "live", order_id = %order_id, state = row.name, error = %e, "Could not write a live order's state");
        }
    }
}

/// Writes one live fill: an execution (its trade number once per order) or an adjustment (brief ALG-9 E5).
pub async fn write_fill(
    conn: &mut PgConnection,
    fill: &Fill,
    trade_number: Option<&str>,
    trace_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO live_fill (fill_id, kind, order_id, trade_number, run_id, decision_id, account_id, \
         exchange_segment, instrument_id, symbol, expiry, strike, option_type, side, units, lot_size, price, filled_at, \
         mode, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::numeric, $13, $14::order_side, $15, \
         $16, round($17::numeric, 2), $18, 'live', $19) ON CONFLICT (order_id, trade_number) DO NOTHING",
    )
    .bind(fill.fill_id)
    .bind(fill.kind)
    .bind(fill.order_id)
    .bind(trade_number)
    .bind(fill.run_id)
    .bind(fill.decision_id)
    .bind(fill.account_id)
    .bind(fill.segment.map(Segment::name))
    .bind(i64::try_from(fill.instrument_id).unwrap_or(i64::MAX))
    .bind(&fill.symbol)
    .bind(jiff_sqlx::Date::from(fill.expiry))
    .bind(fill.strike.to_string())
    .bind(super::record::option_name(fill.option))
    .bind(fill.side.as_str())
    .bind(i32::try_from(fill.units).unwrap_or(i32::MAX))
    .bind(fill.lot_size.map(|size| i32::try_from(size).unwrap_or(i32::MAX)))
    .bind(fill.price.to_string())
    .bind(jiff_sqlx::Timestamp::from(fill.filled_at))
    .bind(trace_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// The runs' live fills, oldest first, as fills the ledger and the trades read (period nil: they belong to no paper
/// period, so paper money never counts them).
pub async fn read_fills(pool: &PgPool, run_ids: &[Uuid]) -> Result<Vec<Fill>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT fill_id, kind, order_id, run_id, decision_id, account_id, exchange_segment, instrument_id, symbol, \
         expiry, strike::text AS strike, option_type, side::text AS side, units, lot_size, price::text AS price, \
         filled_at FROM live_fill WHERE run_id = ANY($1) ORDER BY filled_at, created_at",
    )
    .bind(run_ids)
    .fetch_all(pool)
    .await?;
    let decimal = |row: &sqlx::postgres::PgRow, name: &str| -> Result<Decimal, sqlx::Error> {
        row.try_get::<String, _>(name)?.parse().map_err(|e| sqlx::Error::Decode(Box::new(e)))
    };
    let mut fills = Vec::with_capacity(rows.len());
    for row in &rows {
        let kind = if row.try_get::<String, _>("kind")? == "adjustment" { "adjustment" } else { "order" };
        fills.push(Fill {
            fill_id: row.try_get("fill_id")?,
            kind,
            order_id: row.try_get("order_id")?,
            run_id: row.try_get("run_id")?,
            decision_id: row.try_get("decision_id")?,
            account_id: row.try_get("account_id")?,
            period_id: Uuid::nil(),
            segment: Segment::from_name(&row.try_get::<String, _>("exchange_segment")?),
            instrument_id: u64::try_from(row.try_get::<i64, _>("instrument_id")?).unwrap_or_default(),
            symbol: row.try_get("symbol")?,
            expiry: row.try_get::<jiff_sqlx::Date, _>("expiry")?.to_jiff(),
            strike: decimal(row, "strike")?,
            option: if row.try_get::<String, _>("option_type")? == "put" { OptionType::Put } else { OptionType::Call },
            side: if row.try_get::<String, _>("side")? == "buy" { OrderSide::Buy } else { OrderSide::Sell },
            units: u32::try_from(row.try_get::<i32, _>("units")?).unwrap_or_default(),
            lot_size: u32::try_from(row.try_get::<i32, _>("lot_size")?).ok(),
            price: decimal(row, "price")?,
            quote_at: None,
            spot: None,
            filled_at: row.try_get::<jiff_sqlx::Timestamp, _>("filled_at")?.to_jiff(),
        });
    }
    Ok(fills)
}

/// What each live order fill was for, by fill (the trades' grouping, as `trades::read_roles` does for paper).
pub async fn read_roles(
    pool: &PgPool,
    run_ids: &[Uuid],
) -> Result<HashMap<Uuid, super::trades::StoredRole>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT f.fill_id, o.purpose, i.operation, i.step FROM live_fill f \
           JOIN live_order o ON o.order_id = f.order_id JOIN order_intent i ON i.intent_id = o.intent_id \
          WHERE f.run_id = ANY($1)",
    )
    .bind(run_ids)
    .fetch_all(pool)
    .await?;
    let mut roles = HashMap::with_capacity(rows.len());
    for row in rows {
        let role = super::trades::StoredRole {
            purpose: row.try_get("purpose")?,
            operation: row.try_get("operation")?,
            step: row.try_get("step")?,
            square_off_reason: None,
            rolls_stopped: false,
        };
        roles.insert(row.try_get::<Uuid, _>("fill_id")?, role);
    }
    Ok(roles)
}

/// The runs with live orders out when the app stopped (brief ALG-9 E1): written, but with no state that ends them.
pub async fn runs_with_orders_out(pool: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT o.run_id FROM live_order o WHERE NOT EXISTS (SELECT 1 FROM live_order_state s \
          WHERE s.order_id = o.order_id AND s.state IN ('filled', 'cancelled', 'rejected', 'not_sent', 'not_found'))",
    )
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;
    use crate::clock::SystemClock;

    fn order(id: &str, status: &str, filled: i64) -> BrokerOrder {
        BrokerOrder {
            order_id: id.to_owned(),
            segment: "NSEFO".to_owned(),
            instrument_id: 35_234,
            side: Some(OrderSide::Buy),
            order_type: "Limit".to_owned(),
            product: "NRML".to_owned(),
            price: Some(dec!(184.30)),
            stop_price: None,
            quantity: 27 * 65,
            filled_quantity: filled,
            average_price: None,
            status: status.to_owned(),
            placed_at: None,
            reason: String::new(),
            tag: "R12-48213".to_owned(),
        }
    }

    fn trade(order: &str, number: &str, units: i64) -> BrokerTrade {
        BrokerTrade {
            broker_order_id: order.to_owned(),
            trade_number: number.to_owned(),
            tag: "R12-48213".to_owned(),
            segment: "NSEFO".to_owned(),
            instrument_id: 35_234,
            side: Some(OrderSide::Buy),
            quantity: units,
            price: dec!(182.45),
            at: None,
        }
    }

    #[test]
    fn c5_an_execution_counts_once_and_a_finished_order_never_goes_back_to_open() {
        let mut books = Books::default();
        books.merge(vec![order("1", "PartiallyFilled", 1170)], vec![trade("1", "a", 650), trade("1", "b", 520)]);
        books.merge(vec![order("1", "Cancelled", 1170)], vec![trade("1", "b", 520), trade("1", "a", 650)]);
        // An older row read late: the order stays cancelled.
        books.merge(vec![order("1", "New", 0)], vec![trade("1", "a", 650)]);
        assert_eq!(books.traded_units("1"), 1170);
        assert_eq!(status_of(&books.orders["1"].status), OrderStatus::Cancelled);
        assert_eq!(books.by_tag("R12-48213").map(|o| o.order_id.as_str()), Some("1"));
        assert!(books.by_tag("R12-1").is_none());
    }

    #[test]
    fn y8_the_books_units_count_as_lots_and_y9_only_as_whole_lots_of_what_was_ordered() {
        let order = Followed {
            order_id: Uuid::nil(),
            broker_order_id: "1",
            tag: "R12-1",
            lots: 3,
            lot_size: 65,
            sent: Instant::now(),
        };
        assert_eq!(order.units(), 195);
        assert_eq!((order.lots_in(0), order.lots_in(65), order.lots_in(195)), (Ok(0), Ok(1), Ok(3)));
        assert_eq!(order.lots_in(40), Err("the broker shows 40 units filled, not whole lots of 65".to_owned()));
        assert_eq!(order.lots_in(260), Err("the broker shows 260 units filled for an order of 195".to_owned()));
        assert_eq!(order.whole_lots_in(150), 2, "the order's own line counts whole lots while it is out");
    }

    #[test]
    fn c5_the_documents_statuses_are_followed_and_any_other_counts_as_open() {
        assert_eq!(status_of("Filled"), OrderStatus::Filled);
        assert_eq!(status_of("PartiallyFilled"), OrderStatus::PartFilled);
        assert_eq!(status_of("Canceled"), OrderStatus::Cancelled);
        assert_eq!(status_of("Rejected"), OrderStatus::Rejected);
        for open in ["New", "Open", "PendingNew", "Replaced", "PendingReplace", "PendingCancel", "Something"] {
            assert_eq!(status_of(open), OrderStatus::Open, "{open}");
        }
    }

    #[tokio::test]
    async fn c10_an_eleventh_order_call_in_one_second_waits_its_turn() {
        let desk = Desk::new(Arc::new(SystemClock));
        let started = Instant::now();
        for _ in 0..10 {
            desk.order_call_turn().await;
        }
        assert!(started.elapsed() < ONE_SECOND, "ten calls waited {:?}", started.elapsed());
        desk.order_call_turn().await;
        assert!(started.elapsed() >= ONE_SECOND, "the eleventh went after {:?}", started.elapsed());
    }
}
