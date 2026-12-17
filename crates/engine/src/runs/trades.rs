//! Each run's trades (brief ALG-8b E1, E2, F1; decision 0032): the domain's grouping of a run's fills into trades
//! ([`RunTrades`]), worked out from what part 8a stores. The runs service builds it at start-up and keeps it up to date
//! as fills come in, so the run card's open trade counts only its own units (F1); the records screens replay the same
//! records through the same grouping (Trade history).

use std::collections::HashMap;

use domain::run::{Operation, Step};
use domain::side::Direction;
use domain::trades::{ExitReason, FillContract, FillRole, LegsClosedFor, OpenedBy, RunTrades, TradeFill};
use jiff::Timestamp;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::record::parse_square_off_reason;
use crate::brokers::paper::{self, Fill};

/// What the records say a fill's order was for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredRole {
    /// The paper order's purpose: `leg`, `hedge` or `leftover`; `None` for a settlement.
    pub purpose: Option<String>,
    /// The order intent's operation and step (`Operation::as_str`, `Step::as_str`).
    pub operation: Option<String>,
    pub step: Option<String>,
    /// Why a square-off happened, from the run's event when it started (`SquareOffReason::as_str`).
    pub square_off_reason: Option<String>,
    /// The roll time squared the position off because rolls were stopped (brief ALG-8 PICK 39).
    pub rolls_stopped: bool,
}

/// Check positions took the paper ledger's lines as the run's position (brief ALG-8 F4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Take {
    pub run_id: Uuid,
    pub at: Timestamp,
    pub decision_id: i64,
}

/// What the records say about a run's square-offs and takes.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    /// The reason of each square-off, by run and decision.
    pub square_offs: HashMap<(Uuid, i64), String>,
    /// The square-offs the roll time made because rolls were stopped, with when it decided (the roll log, brief
    /// ALG-8b E7).
    pub rolls_stopped: HashMap<(Uuid, i64), Timestamp>,
    /// Oldest first.
    pub takes: Vec<Take>,
}

/// A fill's role as the runs service knows it when the step's fills come in: the step and the operation under way.
pub fn live_role(step: Step, operation: Option<Operation>) -> FillRole {
    match step {
        Step::OpenLegs(direction) => match operation {
            Some(Operation::Reverse(_)) => FillRole::OpensTrade(direction, OpenedBy::Reverse),
            Some(Operation::Roll(_)) => FillRole::OpensRollLegs,
            _ => FillRole::OpensTrade(direction, OpenedBy::Entry),
        },
        Step::CloseLegs(_) => FillRole::ClosesLegs(match operation {
            Some(Operation::SquareOff(reason)) => LegsClosedFor::Exit(ExitReason::SquaredOff(reason)),
            Some(Operation::Reverse(_)) => LegsClosedFor::Exit(ExitReason::Reversed),
            Some(Operation::Roll(_)) => LegsClosedFor::Roll,
            _ => LegsClosedFor::Exit(ExitReason::Unclear),
        }),
        Step::CloseLoneLeg(_) => FillRole::ClosesLoneLeg,
        Step::BuyHedge(_) => FillRole::BuysHedge,
        Step::SellHedge => FillRole::SellsHedge,
        Step::CloseLeftovers => FillRole::ClosesLeftovers,
    }
}

/// A stored fill's role, from its order intent's operation and step (a settlement has no order).
pub fn stored_role(fill: &Fill, stored: &StoredRole) -> FillRole {
    if fill.kind == "expiry_settlement" {
        return FillRole::Settles;
    }
    let operation = stored.operation.as_deref().unwrap_or_default();
    match stored.step.as_deref().unwrap_or_default() {
        "open_legs" => match operation {
            "enter_long" => FillRole::OpensTrade(Direction::Long, OpenedBy::Entry),
            "enter_short" => FillRole::OpensTrade(Direction::Short, OpenedBy::Entry),
            "reverse_to_long" => FillRole::OpensTrade(Direction::Long, OpenedBy::Reverse),
            "reverse_to_short" => FillRole::OpensTrade(Direction::Short, OpenedBy::Reverse),
            "roll" => FillRole::OpensRollLegs,
            _ => FillRole::Other,
        },
        "close_legs" => match operation {
            "square_off" if stored.rolls_stopped => FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::RollsStopped)),
            "square_off" => FillRole::ClosesLegs(LegsClosedFor::Exit(
                stored
                    .square_off_reason
                    .as_deref()
                    .and_then(parse_square_off_reason)
                    .map_or(ExitReason::Unclear, ExitReason::SquaredOff),
            )),
            "reverse_to_long" | "reverse_to_short" => FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::Reversed)),
            "roll" => FillRole::ClosesLegs(LegsClosedFor::Roll),
            _ => FillRole::Other,
        },
        "close_lone_leg" => FillRole::ClosesLoneLeg,
        "buy_hedge" => FillRole::BuysHedge,
        "sell_hedge" => FillRole::SellsHedge,
        "close_leftovers" => FillRole::ClosesLeftovers,
        _ => FillRole::Other,
    }
}

/// A paper fill as the grouping reads it.
pub fn trade_fill(fill: &Fill, role: FillRole) -> TradeFill {
    TradeFill {
        at: fill.filled_at,
        decision_id: fill.decision_id,
        role,
        contract: FillContract {
            instrument_id: fill.instrument_id,
            option: fill.option,
            expiry: fill.expiry,
            strike: fill.strike,
        },
        side: fill.side,
        units: fill.units,
        price: fill.price,
    }
}

/// What each of the runs' order fills was for, by fill.
pub async fn read_roles(pool: &PgPool, run_ids: &[Uuid]) -> Result<HashMap<Uuid, StoredRole>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT f.fill_id, o.purpose, i.operation, i.step FROM paper_fill f \
           JOIN paper_order o ON o.order_id = f.order_id JOIN order_intent i ON i.intent_id = o.intent_id \
          WHERE f.run_id = ANY($1)",
    )
    .bind(run_ids)
    .fetch_all(pool)
    .await?;
    let mut roles = HashMap::with_capacity(rows.len());
    for row in rows {
        let role = StoredRole {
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

/// Every fill of the runs, paper and live, oldest first: a run's trades are replayed from both (brief ALG-9 B5; part 9b
/// rule E1).
pub async fn read_all_fills(pool: &PgPool, run_ids: &[Uuid]) -> Result<Vec<Fill>, sqlx::Error> {
    let mut fills = paper::read_fills(pool, paper::FillFilter::Runs(run_ids)).await?;
    fills.extend(super::live::read_fills(pool, run_ids).await?);
    fills.sort_by_key(|fill| fill.filled_at);
    Ok(fills)
}

/// What each of the runs' order fills was for, paper and live.
pub async fn read_all_roles(pool: &PgPool, run_ids: &[Uuid]) -> Result<HashMap<Uuid, StoredRole>, sqlx::Error> {
    let mut roles = read_roles(pool, run_ids).await?;
    roles.extend(super::live::read_roles(pool, run_ids).await?);
    Ok(roles)
}

/// The runs' square-off reasons and takes, and which square-offs the roll time made because rolls were stopped.
pub async fn read_marks(pool: &PgPool, run_ids: &[Uuid]) -> Result<Marks, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT run_id, decision_id, event, reason, at FROM run_event \
          WHERE run_id = ANY($1) AND event IN ('run.position_taken', 'run.squaring_off') ORDER BY at, event_id",
    )
    .bind(run_ids)
    .fetch_all(pool)
    .await?;
    let mut marks = Marks::default();
    let mut stopped_new_orders = Vec::new();
    for row in rows {
        let run_id: Uuid = row.try_get("run_id")?;
        let decision_id: Option<i64> = row.try_get("decision_id")?;
        let reason: Option<String> = row.try_get("reason")?;
        if row.try_get::<String, _>("event")? == "run.position_taken" {
            let at = row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff();
            // As the service does when the owner's decision could not be written.
            marks.takes.push(Take { run_id, at, decision_id: decision_id.unwrap_or_default() });
            continue;
        }
        // A square-off with no decision number names no fills.
        let Some(decision_id) = decision_id else {
            continue;
        };
        if reason.as_deref() == Some("new_orders_stopped") {
            stopped_new_orders.push(decision_id);
        }
        if let Some(reason) = reason {
            marks.square_offs.entry((run_id, decision_id)).or_insert(reason);
        }
    }
    if !stopped_new_orders.is_empty() {
        let rows = sqlx::query(
            "SELECT run_id, decision_id, decided_at FROM run_decision \
              WHERE decision_id = ANY($1) AND run_id = ANY($2) AND asked = 'roll_time' AND reason = 'rolls_stopped'",
        )
        .bind(&stopped_new_orders)
        .bind(run_ids)
        .fetch_all(pool)
        .await?;
        for row in rows {
            let at = row.try_get::<jiff_sqlx::Timestamp, _>("decided_at")?.to_jiff();
            marks.rolls_stopped.insert((row.try_get("run_id")?, row.try_get("decision_id")?), at);
        }
    }
    Ok(marks)
}

/// Each run's trades replayed from the records.
#[derive(Debug, Clone, Default)]
pub struct Replayed {
    pub trades: HashMap<Uuid, RunTrades>,
    /// Each run's fills, as positions in the replayed slice, in the order the grouping took them: a part's
    /// [`domain::trades::FillShare::fill`] is a position in this list.
    pub order: HashMap<Uuid, Vec<usize>>,
}

/// Replays the fills (oldest first, as `paper::read_fills` reads them) and the takes into each run's trades.
pub fn replay(fills: &[Fill], roles: &HashMap<Uuid, StoredRole>, marks: &Marks) -> Replayed {
    let mut replayed = Replayed::default();
    let mut takes = marks.takes.iter().peekable();
    for (at, fill) in fills.iter().enumerate() {
        while let Some(take) = takes.next_if(|take| take.at < fill.filled_at) {
            replayed.trades.entry(take.run_id).or_default().take_position(take.at, take.decision_id);
        }
        let mut stored = roles.get(&fill.fill_id).cloned().unwrap_or_default();
        stored.square_off_reason = marks.square_offs.get(&(fill.run_id, fill.decision_id)).cloned();
        stored.rolls_stopped = marks.rolls_stopped.contains_key(&(fill.run_id, fill.decision_id));
        replayed.trades.entry(fill.run_id).or_default().apply(&trade_fill(fill, stored_role(fill, &stored)));
        replayed.order.entry(fill.run_id).or_default().push(at);
    }
    for take in takes {
        replayed.trades.entry(take.run_id).or_default().take_position(take.at, take.decision_id);
    }
    replayed
}

#[cfg(test)]
mod tests {
    use domain::run::SquareOffReason;

    use super::*;

    fn stored(operation: &str, step: &str) -> StoredRole {
        StoredRole {
            purpose: Some("leg".to_owned()),
            operation: Some(operation.to_owned()),
            step: Some(step.to_owned()),
            square_off_reason: None,
            rolls_stopped: false,
        }
    }

    fn order_fill() -> Fill {
        Fill {
            fill_id: Uuid::new_v4(),
            kind: "order",
            order_id: Some(Uuid::new_v4()),
            run_id: Uuid::new_v4(),
            decision_id: 5092,
            account_id: Uuid::nil(),
            period_id: Uuid::nil(),
            segment: None,
            instrument_id: 1,
            symbol: "NIFTY".to_owned(),
            expiry: jiff::civil::date(2026, 12, 15),
            strike: rust_decimal::Decimal::from(24150),
            option: domain::orders::OptionType::Call,
            side: domain::orders::OrderSide::Buy,
            units: 65,
            lot_size: Some(65),
            price: rust_decimal::Decimal::from(141),
            quote_at: None,
            spot: None,
            filled_at: "2026-12-15T03:45:04Z".parse().unwrap(),
        }
    }

    #[test]
    fn e1_stored_operations_and_steps_name_each_fills_role() {
        let fill = order_fill();
        let role = |operation: &str, step: &str| stored_role(&fill, &stored(operation, step));
        assert_eq!(role("enter_long", "open_legs"), FillRole::OpensTrade(Direction::Long, OpenedBy::Entry));
        assert_eq!(role("reverse_to_short", "open_legs"), FillRole::OpensTrade(Direction::Short, OpenedBy::Reverse));
        assert_eq!(
            role("reverse_to_short", "close_legs"),
            FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::Reversed))
        );
        assert_eq!(role("roll", "open_legs"), FillRole::OpensRollLegs);
        assert_eq!(role("roll", "close_legs"), FillRole::ClosesLegs(LegsClosedFor::Roll));
        assert_eq!(role("square_off", "sell_hedge"), FillRole::SellsHedge);
        assert_eq!(role("enter_long", "close_lone_leg"), FillRole::ClosesLoneLeg);
        assert_eq!(role("square_off", "close_leftovers"), FillRole::ClosesLeftovers);
        assert_eq!(role("buy_hedge", "buy_hedge"), FillRole::BuysHedge);
        assert_eq!(role("square_off", "close_legs"), FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::Unclear)));
        let mut flat = stored("square_off", "close_legs");
        flat.square_off_reason = Some("flat_signal".to_owned());
        let exit = LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::FlatSignal));
        assert_eq!(stored_role(&fill, &flat), FillRole::ClosesLegs(exit));
        flat.rolls_stopped = true;
        assert_eq!(stored_role(&fill, &flat), FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::RollsStopped)));
        assert_eq!(role("something_new", "open_legs"), FillRole::Other);
        let settlement = Fill { kind: "expiry_settlement", order_id: None, ..order_fill() };
        assert_eq!(stored_role(&settlement, &StoredRole::default()), FillRole::Settles);
    }

    #[test]
    fn f1_the_live_service_names_the_same_roles_from_the_operation_under_way() {
        let long = Direction::Long;
        assert_eq!(
            live_role(Step::OpenLegs(long), Some(Operation::Reverse(long))),
            FillRole::OpensTrade(long, OpenedBy::Reverse)
        );
        assert_eq!(live_role(Step::OpenLegs(long), Some(Operation::Roll(long))), FillRole::OpensRollLegs);
        assert_eq!(
            live_role(Step::CloseLegs(long), Some(Operation::Roll(long))),
            FillRole::ClosesLegs(LegsClosedFor::Roll)
        );
        let max_loss = Operation::SquareOff(SquareOffReason::MaxLoss);
        assert_eq!(
            live_role(Step::CloseLegs(long), Some(max_loss)),
            FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::MaxLoss)))
        );
        assert_eq!(live_role(Step::SellHedge, Some(max_loss)), FillRole::SellsHedge);
    }
}
