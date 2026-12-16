//! Carrying out one step's paper orders (brief ALG-8 C1, C7 to C10; PICKs 12 to 14): every child order in the plan's
//! order (the whole Buy leg before the Sell leg), each written to the database before it "goes out", filled at once
//! at the best ask (a buy) or bid (a sell) when the quote is fresh, otherwise at the first quote update with a price on
//! its side; 10 seconds after it is sent the fill check cancels an unfilled order and sends it once more, and a second
//! miss fails the step. Nothing here reaches the broker (rule H1).

use std::sync::Arc;
use std::time::Instant;

use domain::orders::OrderSide;
use domain::paper::{BestPrices, paper_fill_price};
use domain::run::{Leftover, Step};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use super::record::Contract;
use crate::brokers::paper::{self, Fill, PaperOrder, Purpose};
use crate::clock::Clock;
use crate::events::{EngineEvent, EventBus};
use crate::market_data::prices::PriceBook;

/// Rule C8 (PICK 13): the fill check comes this long after an order is sent.
pub const FILL_CHECK: SignedDuration = SignedDuration::from_secs(10);
/// One cancel and resend, then the leg has failed.
const ATTEMPTS: u8 = 2;

/// One child order to send.
#[derive(Debug, Clone)]
pub struct PlannedOrder {
    pub contract: Contract,
    pub side: OrderSide,
    pub units: u32,
    pub child_number: u32,
    pub purpose: Purpose,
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

/// Sends every order of the step, one at a time, and reports.
pub async fn execute(paper: &Paper, job: &StepJob) -> StepReport {
    let mut report = StepReport {
        run_id: job.run_id,
        step: job.step,
        fills: Vec::new(),
        failed: None,
        failure_detail: None,
        orders_sent: 0,
    };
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
fn leftover(job: &StepJob, index: usize, fills: &[Fill]) -> Leftover {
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
        let order = PaperOrder {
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
        // Rule C9: written before it goes out; a database that cannot take it means the order is not sent.
        let mut conn = paper.pool.acquire().await.map_err(|e| format!("the order could not be written: {e}"))?;
        paper::write_order(&mut conn, &order).await.map_err(|e| format!("the order could not be written: {e}"))?;
        drop(conn);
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
        match wait_for_price(paper, instrument, planned.side, deadline).await {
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
                let mut conn = paper.pool.acquire().await.map_err(|e| format!("the fill could not be written: {e}"))?;
                paper::write_fill(&mut conn, &fill, job.trace_id)
                    .await
                    .map_err(|e| format!("the fill could not be written: {e}"))?;
                paper.bus.publish(EngineEvent::Records);
                tracing::info!(event = "paper.filled", order_id = %order.order_id, decision_id = job.decision_id, price = %price, units = planned.units, "Paper order filled");
                return Ok(fill);
            }
            None => {
                let at = paper.clock.now();
                if let Ok(mut conn) = paper.pool.acquire().await {
                    match paper::write_cancel(&mut conn, order.order_id, at, "not_filled_at_check").await {
                        Ok(()) => paper.bus.publish(EngineEvent::Records),
                        Err(e) => {
                            tracing::error!(event = "order.cancel_not_written", order_id = %order.order_id, error = %e, "Could not write the cancel");
                        }
                    }
                }
                if attempt < ATTEMPTS {
                    tracing::warn!(event = "order.retried", order_id = %order.order_id, decision_id = job.decision_id, "Not filled at the fill check: cancelled and sent once more");
                } else {
                    tracing::warn!(event = "order.not_filled", order_id = %order.order_id, decision_id = job.decision_id, "Not filled after the second fill check");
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

/// Q-16 (rule C7, PICK 12): the best ask for a buy or the best bid for a sell, from a quote changed in the last 60
/// seconds; otherwise the first quote update with a price on that side, until `deadline`.
async fn wait_for_price(
    paper: &Paper,
    instrument: crate::brokers::xts::InstrumentRef,
    side: OrderSide,
    deadline: Timestamp,
) -> Option<(Decimal, Option<Timestamp>)> {
    let mut changes = paper.prices.changes();
    loop {
        if let Some(touchline) = paper.prices.get(&instrument) {
            let quote = BestPrices { bid: touchline.bid, ask: touchline.ask, updated_at: touchline.updated_at };
            if let Some(price) = paper_fill_price(side, &quote, paper.clock.now()) {
                return Some((price, touchline.updated_at));
            }
        }
        if paper.clock.now() >= deadline {
            return None;
        }
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return None;
                }
            }
            () = paper.clock.sleep_until(deadline) => {}
        }
    }
}
