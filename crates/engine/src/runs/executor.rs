//! Carrying out one step's orders through the run's order route (brief ALG-9 B6: one small port at the broker boundary,
//! standard 3.3): paper (here) or live (`live.rs`). Paper orders (brief ALG-8 C1, C7 to C10; PICKs 12 to 14): every
//! child order in the plan's order (the whole Buy leg before the Sell leg), each written to the database before it
//! "goes out", filled at once at the best ask (a buy) or bid (a sell) when the quote is fresh, otherwise at the first
//! quote update with a price on its side; 10 seconds after it is sent the fill check cancels an unfilled order and
//! sends it once more, and a second miss fails the step. A write the database does not take is tried again for up to
//! 10 seconds (Q-20). Nothing on the paper route reaches the broker (rule H1).

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::expiry::has_stopped_trading;
use domain::live::LiveOrders;
use domain::orders::OrderSide;
use domain::paper::{BestPrices, paper_fill_price};
use domain::run::{Attention, Leftover, Step};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use super::record::Contract;
use super::words;
use crate::brokers::paper::{self, Fill, PaperOrder, Purpose};
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::market_data::prices::PriceBook;
use crate::platform::db;

/// Rule C8 (PICK 13): the fill check comes this long after an order is sent.
pub const FILL_CHECK: SignedDuration = SignedDuration::from_secs(10);
/// One cancel and resend, then the leg has failed.
const ATTEMPTS: u8 = 2;
/// Q-20 (the owner, 2026-12-16): a paper order, fill or cancel that the database does not take is tried again for up to
/// this long; an order or a fill still not written then fails its step. Nothing goes out that is not written (rule C9).
pub const WRITE_TRIES_FOR: Duration = Duration::from_secs(10);
/// The pause after a failed write; it doubles after each one up to [`LONGEST_WRITE_PAUSE`] (standard 9.5).
const FIRST_WRITE_PAUSE: Duration = Duration::from_millis(250);
/// The longest pause between two tries, so a database that is back is used within about a second.
const LONGEST_WRITE_PAUSE: Duration = Duration::from_secs(1);

/// One child order to send.
#[derive(Debug, Clone)]
pub struct PlannedOrder {
    pub contract: Contract,
    pub side: OrderSide,
    pub units: u32,
    pub child_number: u32,
    pub purpose: Purpose,
    /// The contract's tick size from today's list, for a live limit's price (brief ALG-9 C4); unused on paper.
    pub tick: Option<Decimal>,
}

/// A step's orders and what they belong to.
#[derive(Debug, Clone)]
pub struct StepJob {
    pub run_id: Uuid,
    pub run_number: i32,
    pub account_id: Uuid,
    pub period_id: Uuid,
    pub decision_id: i64,
    pub intent_id: Uuid,
    pub trace_id: Uuid,
    pub step: Step,
    /// When the message or timer that started the operation came, for each order's latency (rule C10).
    pub started: Instant,
    pub orders: Vec<PlannedOrder>,
    /// A live run's order settings (brief ALG-9 B9); unused on paper.
    pub live_orders: LiveOrders,
}

/// What the step did.
#[derive(Debug, Clone)]
pub struct StepReport {
    pub run_id: Uuid,
    pub step: Step,
    /// Every fill, in order.
    pub fills: Vec<Fill>,
    /// `None` when every order filled in full; otherwise what the failure left behind.
    pub failed: Option<Leftover>,
    /// Why it failed, in words for the event log.
    pub failure_detail: Option<String>,
    pub orders_sent: u32,
    /// What the orders did is not known (a live order's unknown outcome, a session that ended with orders out, brief
    /// ALG-9 C8, C13): the run needs attention for this reason, whatever filled.
    pub cannot_tell: Option<Attention>,
}

impl StepReport {
    pub fn new(job: &StepJob) -> Self {
        Self {
            run_id: job.run_id,
            step: job.step,
            fills: Vec::new(),
            failed: None,
            failure_detail: None,
            orders_sent: 0,
            cannot_tell: None,
        }
    }
}

/// Where a run's orders go (brief ALG-9 B6): the paper ledger or the broker, by the run's mode.
#[derive(Debug, Clone)]
pub enum Route {
    Paper(Paper),
    Live(super::live::Live),
}

/// Sends every order of the step through its route and reports.
pub async fn execute(route: &Route, job: &StepJob) -> StepReport {
    match route {
        Route::Paper(paper) => execute_paper(paper, job).await,
        Route::Live(live) => super::live::execute(live, job).await,
    }
}

/// The tools the executor uses.
#[derive(Debug, Clone)]
pub struct Paper {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub prices: Arc<PriceBook>,
    /// Told of each order, fill and cancel written, so the records screens read again (brief ALG-8b A5).
    pub bus: EventBus,
}

/// Sends every paper order of the step, one at a time, and reports.
async fn execute_paper(paper: &Paper, job: &StepJob) -> StepReport {
    let mut report = StepReport::new(job);
    for (index, planned) in job.orders.iter().enumerate() {
        match send_with_retry(paper, job, planned, &mut report).await {
            Ok(fill) => report.fills.push(fill),
            Err(detail) => {
                report.failed = Some(leftover(job, index, &report.fills));
                report.failure_detail = Some(detail);
                return report;
            }
        }
    }
    report
}

/// What a failure at order `index` leaves: an opening's Buy leg alone, nothing, or something unclear.
pub(super) fn leftover(job: &StepJob, index: usize, fills: &[Fill]) -> Leftover {
    if fills.is_empty() {
        return Leftover::Nothing;
    }
    let only_buys_filled = fills.iter().all(|fill| fill.side == OrderSide::Buy);
    let failed_on_sell_leg_start = job.orders.get(index).is_some_and(|order| order.side == OrderSide::Sell)
        && job.orders[..index].iter().all(|order| order.side == OrderSide::Buy);
    let failed_within_buy_leg = job.orders.get(index).is_some_and(|order| order.side == OrderSide::Buy);
    match job.step {
        Step::OpenLegs(_) if only_buys_filled && (failed_on_sell_leg_start || failed_within_buy_leg) => {
            Leftover::BoughtLegOnly
        }
        _ => Leftover::Unclear,
    }
}

async fn send_with_retry(
    paper: &Paper,
    job: &StepJob,
    planned: &PlannedOrder,
    report: &mut StepReport,
) -> Result<Fill, String> {
    let instrument = planned.contract.instrument().ok_or("the contract’s segment is unknown")?;
    for attempt in 1..=ATTEMPTS {
        if has_stopped_trading(planned.contract.expiry, paper.clock.now()) {
            return Err(words::stopped_trading(&planned.contract));
        }
        let mut order = PaperOrder {
            order_id: Uuid::new_v4(),
            run_id: job.run_id,
            run_number: job.run_number,
            decision_id: job.decision_id,
            intent_id: job.intent_id,
            account_id: job.account_id,
            period_id: job.period_id,
            purpose: planned.purpose,
            child_number: planned.child_number,
            attempt,
            contract: planned.contract.clone(),
            side: planned.side,
            units: planned.units,
            sent_at: paper.clock.now(),
            latency_us: i64::try_from(job.started.elapsed().as_micros()).unwrap_or(i64::MAX),
            trace_id: job.trace_id,
        };
        // Rule C9: written before it goes out; a database that does not take it within the tries (Q-20) means the
        // order is not sent. It goes out when it is written, so each try stamps its own moment.
        write_trying_again(job, PAPER_WRITE_RETRIED, "order", || {
            order.sent_at = paper.clock.now();
            order.latency_us = i64::try_from(job.started.elapsed().as_micros()).unwrap_or(i64::MAX);
            let (pool, order) = (paper.pool.clone(), order.clone());
            async move { paper::write_order(&mut *pool.acquire().await?, &order).await }
        })
        .await
        .map_err(|e| not_written("order", &e))?;
        paper.bus.publish(EngineEvent::Records);
        report.orders_sent += 1;
        tracing::info!(
            event = "order.sent",
            order_id = %order.order_id,
            decision_id = job.decision_id,
            run_number = job.run_number,
            symbol = %planned.contract.symbol,
            side = planned.side.as_str(),
            units = planned.units,
            child = planned.child_number,
            attempt,
            latency_us = order.latency_us,
            "Paper order sent"
        );
        let deadline = order.sent_at + FILL_CHECK;
        match wait_for_price(&paper.prices, &paper.clock, instrument, planned.side, deadline).await {
            Some((price, quote_at)) => {
                let fill = Fill {
                    fill_id: Uuid::new_v4(),
                    kind: "order",
                    order_id: Some(order.order_id),
                    run_id: job.run_id,
                    decision_id: job.decision_id,
                    account_id: job.account_id,
                    period_id: job.period_id,
                    segment: planned.contract.segment(),
                    instrument_id: planned.contract.instrument_id,
                    symbol: planned.contract.symbol.clone(),
                    expiry: planned.contract.expiry,
                    strike: planned.contract.strike,
                    option: planned.contract.option_type(),
                    side: planned.side,
                    units: planned.units,
                    lot_size: Some(planned.contract.lot_size),
                    price,
                    quote_at,
                    spot: None,
                    filled_at: paper.clock.now(),
                };
                write_trying_again(job, PAPER_WRITE_RETRIED, "fill", || {
                    let (pool, fill, trace_id) = (paper.pool.clone(), fill.clone(), job.trace_id);
                    async move { paper::write_fill(&mut *pool.acquire().await?, &fill, trace_id).await }
                })
                .await
                .map_err(|e| not_written("fill", &e))?;
                paper.bus.publish(EngineEvent::Records);
                tracing::info!(event = "paper.filled", order_id = %order.order_id, decision_id = job.decision_id, price = %price, units = planned.units, "Paper order filled");
                return Ok(fill);
            }
            None => {
                let at = paper.clock.now();
                let cancel = || {
                    let (pool, order_id) = (paper.pool.clone(), order.order_id);
                    async move {
                        paper::write_cancel(&mut *pool.acquire().await?, order_id, at, "not_filled_at_check").await
                    }
                };
                match write_trying_again(job, PAPER_WRITE_RETRIED, "cancel", cancel).await {
                    Ok(()) => paper.bus.publish(EngineEvent::Records),
                    Err(e) => {
                        tracing::error!(event = "order.cancel_not_written", order_id = %order.order_id, error = %e, "Could not write the cancel");
                    }
                }
                if attempt < ATTEMPTS && !has_stopped_trading(planned.contract.expiry, paper.clock.now()) {
                    tracing::warn!(event = "order.retried", order_id = %order.order_id, decision_id = job.decision_id, "Not filled at the fill check: cancelled and sent once more");
                } else {
                    tracing::warn!(event = "order.not_filled", order_id = %order.order_id, decision_id = job.decision_id, "Not filled at its last fill check");
                }
            }
        }
    }
    Err(format!(
        "{} {} {} was not filled: no {} in the live quote",
        planned.side.as_str(),
        planned.units,
        planned.contract.symbol,
        match planned.side {
            OrderSide::Buy => "ask",
            OrderSide::Sell => "bid",
        }
    ))
}

/// The event of a paper record's write that is tried again.
const PAPER_WRITE_RETRIED: &str = "paper.write_retried";

/// Writes one order record (Q-20): `write` makes one try, on a connection of its own from the pool; a try the database
/// does not take is logged as `event` and made again after a pause, until it is written or [`WRITE_TRIES_FOR`] has
/// passed. `what` names the record in the log.
pub(super) async fn write_trying_again<Try, T>(
    job: &StepJob,
    event: &'static str,
    what: &'static str,
    mut write: impl FnMut() -> Try,
) -> Result<T, sqlx::Error>
where
    Try: Future<Output = Result<T, sqlx::Error>>,
{
    let deadline = Instant::now() + WRITE_TRIES_FOR;
    let mut pause = FIRST_WRITE_PAUSE;
    let mut tries: u32 = 1;
    loop {
        let error = match write().await {
            Ok(written) => return Ok(written),
            Err(error) => error,
        };
        let now = Instant::now();
        if now >= deadline {
            return Err(error);
        }
        tracing::warn!(event, what, decision_id = job.decision_id, run_number = job.run_number, tries, error = %error, "Could not write the {what}; trying again");
        tokio::time::sleep(with_jitter(pause).min(deadline.saturating_duration_since(now))).await;
        pause = (pause * 2).min(LONGEST_WRITE_PAUSE);
        tries += 1;
    }
}

/// Up to a quarter of `pause` more, so writes that failed together do not all try again at once (standard 9.5).
fn with_jitter(pause: Duration) -> Duration {
    let quarter = u64::try_from(pause.as_millis() / 4).unwrap_or(0);
    pause + Duration::from_millis(rand::random_range(0..=quarter))
}

/// The step's failure when a record could not be written, in words for the event log (standard 9.10).
fn not_written(what: &str, error: &sqlx::Error) -> String {
    format!("the {what} could not be written (tried for {} s): {}", WRITE_TRIES_FOR.as_secs(), db::describe(error))
}

/// Q-16 (rule C7, PICK 12; brief ALG-9 C4): the best ask for a buy or the best bid for a sell, from a quote changed in
/// the last 60 seconds; otherwise the first quote update with a price on that side, until `deadline`.
pub(super) async fn wait_for_price(
    prices: &PriceBook,
    clock: &Arc<dyn Clock>,
    instrument: crate::brokers::xts::InstrumentRef,
    side: OrderSide,
    deadline: Timestamp,
) -> Option<(Decimal, Option<Timestamp>)> {
    let mut changes = prices.changes();
    loop {
        if let Some(touchline) = prices.get(&instrument) {
            let quote = BestPrices { bid: touchline.bid, ask: touchline.ask, updated_at: touchline.updated_at };
            if let Some(price) = paper_fill_price(side, &quote, clock.now()) {
                return Some((price, touchline.updated_at));
            }
        }
        if clock.now() >= deadline {
            return None;
        }
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return None;
                }
            }
            () = clock.sleep_until(deadline) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q20_a_pause_gets_at_most_a_quarter_more() {
        for _ in 0..100 {
            let paused = with_jitter(Duration::from_secs(1));
            assert!(paused >= Duration::from_secs(1) && paused <= Duration::from_millis(1250), "{paused:?}");
        }
    }
}
