//! The roll log (plan p.22, p.17-18; brief ALG-8b E7): every roll time action on an expiry day for a run holding the
//! expiring contract, newest first: from (expiry, strike, the closing prices, what the closed legs booked), to (the
//! next expiry, the strike chosen again, the opening prices, the call and put difference), lots, spot and the outcome.

use std::collections::HashMap;

use domain::trades::{Part, PartKind, RunTrades, Trade};
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::orders::chosen_row;
use super::records::{AccountRecords, RunName, label_of, optional_decimal, read_spots};
use super::{HistoryQuery, PAGE_ROWS, SortBy};
use crate::accounts::words::ist_date;
use crate::brokers::paper::Fill;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RollLog {
    pub account_id: Uuid,
    pub from: Date,
    pub to: Date,
    pub runs: Vec<RunName>,
    pub rows: Vec<RollRow>,
    pub total: u32,
    pub page: u32,
    pub page_rows: u32,
}

/// One roll time action (rule E7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RollRow {
    pub decision_id: i64,
    pub at: Timestamp,
    pub run_id: Uuid,
    pub run_label: String,
    pub trade: Option<u32>,
    pub direction: Option<&'static str>,
    pub from: Option<RollSide>,
    pub to: Option<RollSide>,
    pub lots: Option<u32>,
    pub units: Option<u32>,
    pub spot: Option<Decimal>,
    /// What made the decision: `timer` at the roll time, `message` at the run's next message.
    pub trigger: Option<String>,
    /// `rolled`, `rolled_at_next_message`, `not_rolled_no_prices`, `not_rolled_margin_short`,
    /// `not_rolled_margin_not_checked`, `squared_off_rolls_stopped`, `not_completed` or `under_way`.
    pub outcome: &'static str,
    /// Why it was not rolled, in the records' words; for a margin short, what was missing.
    pub detail: Option<String>,
    pub missing: Option<Decimal>,
}

/// The legs a roll closed or opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RollSide {
    pub expiry: Date,
    pub strike: Decimal,
    pub call_price: Option<Decimal>,
    pub put_price: Option<Decimal>,
    /// What the closed legs booked (from) for the trade.
    pub booked: Option<Decimal>,
    /// The chosen strike's call and put prices and their difference when it was chosen again (to).
    pub chosen_call: Option<Decimal>,
    pub chosen_put: Option<Decimal>,
    pub difference: Option<Decimal>,
}

/// One roll time decision before it is laid out.
struct RollFacts {
    run_id: Uuid,
    decision_id: i64,
    at: Timestamp,
    /// The opening's intent outcome; `None` for a square-off because rolls were stopped.
    outcome: Option<String>,
    expiry: Option<Date>,
    strike: Option<Decimal>,
    table: Option<serde_json::Value>,
    spot: Option<Decimal>,
    required: Option<Decimal>,
    available: Option<Decimal>,
    freed: Option<Decimal>,
    detail: Option<String>,
    trigger: Option<String>,
}

pub async fn read(
    pool: &PgPool,
    query: &HistoryQuery,
    runs: Vec<RunName>,
    (from_day, to_day): (Date, Date),
    (from, to): (Timestamp, Timestamp),
) -> Result<RollLog, sqlx::Error> {
    let run_ids: Vec<Uuid> = runs
        .iter()
        .map(|run| run.run_id)
        .filter(|run_id| query.run_id.is_none_or(|picked| picked == *run_id))
        .collect();
    let records = AccountRecords::read(pool, &run_ids).await?;
    let rows = sqlx::query(
        "SELECT run_id, decision_id, created_at, outcome, expiry, strike::text AS strike, strike_table, \
                spot::text AS spot, margin_required::text AS required, margin_available::text AS available, \
                margin_freed::text AS freed, margin_detail \
           FROM order_intent WHERE run_id = ANY($1) AND created_at >= $2 AND created_at < $3 \
            AND operation = 'roll' AND step = 'open_legs' ORDER BY created_at",
    )
    .bind(&run_ids)
    .bind(jiff_sqlx::Timestamp::from(from))
    .bind(jiff_sqlx::Timestamp::from(to))
    .fetch_all(pool)
    .await?;
    let mut facts = Vec::with_capacity(rows.len());
    for row in rows {
        facts.push(RollFacts {
            run_id: row.try_get("run_id")?,
            decision_id: row.try_get("decision_id")?,
            at: row.try_get::<jiff_sqlx::Timestamp, _>("created_at")?.to_jiff(),
            outcome: Some(row.try_get("outcome")?),
            expiry: row.try_get::<Option<jiff_sqlx::Date>, _>("expiry")?.map(|date| date.to_jiff()),
            strike: optional_decimal(&row, "strike")?,
            table: row.try_get("strike_table")?,
            spot: optional_decimal(&row, "spot")?,
            required: optional_decimal(&row, "required")?,
            available: optional_decimal(&row, "available")?,
            freed: optional_decimal(&row, "freed")?,
            detail: row.try_get("margin_detail")?,
            trigger: None,
        });
    }
    for (&(run_id, decision_id), &at) in &records.marks.rolls_stopped {
        if run_ids.contains(&run_id) && at >= from && at < to {
            facts.push(RollFacts {
                run_id,
                decision_id,
                at,
                outcome: None,
                expiry: None,
                strike: None,
                table: None,
                spot: None,
                required: None,
                available: None,
                freed: None,
                detail: None,
                trigger: None,
            });
        }
    }
    facts.sort_by_key(|fact| fact.at);
    let decisions: Vec<i64> = facts.iter().map(|fact| fact.decision_id).collect();
    let spots = read_spots(pool, &run_ids, &decisions).await?;
    let triggers = read_triggers(pool, &run_ids, &decisions).await?;
    for fact in &mut facts {
        fact.trigger = triggers.get(&(fact.run_id, fact.decision_id)).cloned();
    }
    let mut laid_out = Vec::with_capacity(facts.len());
    let mut tried: HashMap<(Uuid, Date), bool> = HashMap::new();
    for fact in &facts {
        let day = ist_date(fact.at);
        let earlier_not_placed = tried.get(&(fact.run_id, day)).copied().unwrap_or(false);
        let row = roll_row(fact, &records, &runs, &spots, earlier_not_placed);
        if fact.outcome.as_deref().is_some_and(|outcome| outcome != "placed") {
            tried.insert((fact.run_id, day), true);
        }
        laid_out.push(row);
    }
    // Rule A4: newest first by default; by run, the runs in the order asked, each run's newest first.
    let run_number = |run_id: Uuid| runs.iter().find(|run| run.run_id == run_id).map(|run| run.run_number);
    let asked = |order: std::cmp::Ordering| if query.ascending { order } else { order.reverse() };
    laid_out.sort_by(|a, b| match query.sort {
        SortBy::Run => asked(run_number(a.run_id).cmp(&run_number(b.run_id))).then_with(|| b.at.cmp(&a.at)),
        _ => asked(a.at.cmp(&b.at)),
    });
    let page = query.page.unwrap_or(0);
    let total = u32::try_from(laid_out.len()).unwrap_or(u32::MAX);
    let start = usize::try_from(i64::from(page) * PAGE_ROWS).unwrap_or(usize::MAX);
    let rows = laid_out.into_iter().skip(start).take(usize::try_from(PAGE_ROWS).unwrap_or(100)).collect();
    Ok(RollLog {
        account_id: query.account_id,
        from: from_day,
        to: to_day,
        runs,
        rows,
        total,
        page,
        page_rows: u32::try_from(PAGE_ROWS).unwrap_or(100),
    })
}

fn roll_row(
    fact: &RollFacts,
    records: &AccountRecords,
    runs: &[RunName],
    spots: &HashMap<(Uuid, i64, String), Decimal>,
    earlier_not_placed: bool,
) -> RollRow {
    let run_trades = records.trades_of(fact.run_id);
    let trade = run_trades.and_then(|trades| trade_at(trades, fact));
    let parts_of = |kind: PartKind| -> Vec<&Part> {
        trade.map_or_else(Vec::new, |trade| {
            trade.parts.iter().filter(|part| part.kind == kind && part.decision_id == fact.decision_id).collect()
        })
    };
    let (closed, opened) = if fact.outcome.is_none() {
        (parts_of(PartKind::Exit), Vec::new())
    } else {
        (parts_of(PartKind::RollClose), parts_of(PartKind::RollOpen))
    };
    let closed_fills = fills_of(records, fact.run_id, &closed);
    let opened_fills = fills_of(records, fact.run_id, &opened);
    let from = side_of(&closed_fills, Some(closed.iter().map(|part| part.booked).sum()))
        .or_else(|| trade.and_then(|trade| held_before(records, fact.run_id, trade, fact.at)));
    let mut to = side_of(&opened_fills, None).or_else(|| {
        Some(RollSide {
            expiry: fact.expiry?,
            strike: fact.strike?,
            call_price: None,
            put_price: None,
            booked: None,
            chosen_call: None,
            chosen_put: None,
            difference: None,
        })
    });
    if let (Some(to), Some(table)) = (to.as_mut(), fact.table.as_ref())
        && let Some((call, put, difference)) = chosen_row(table, fact.strike)
    {
        to.chosen_call = call;
        to.chosen_put = put;
        to.difference = difference;
    }
    let units_of = |fills: &[&Fill]| -> Option<(u32, Option<u32>)> {
        let first = fills.first()?;
        let units: u32 =
            fills.iter().filter(|fill| fill.instrument_id == first.instrument_id).map(|fill| fill.units).sum();
        Some((units, first.lot_size.filter(|size| *size > 0).map(|size| units / size)))
    };
    let sized = units_of(&opened_fills).or_else(|| units_of(&closed_fills));
    let (outcome, detail) = outcome_of(fact, !opened_fills.is_empty(), !closed_fills.is_empty(), earlier_not_placed);
    let missing = match (fact.outcome.as_deref(), fact.required, fact.available) {
        (Some("margin_short"), Some(required), Some(available)) => {
            Some((required - available - fact.freed.unwrap_or_default()).max(Decimal::ZERO))
        }
        _ => None,
    };
    let spot = spots
        .get(&(fact.run_id, fact.decision_id, "open_legs".to_owned()))
        .or_else(|| spots.get(&(fact.run_id, fact.decision_id, "close_legs".to_owned())))
        .copied()
        .or(fact.spot);
    RollRow {
        decision_id: fact.decision_id,
        at: fact.at,
        run_id: fact.run_id,
        run_label: label_of(runs, fact.run_id),
        trade: trade.map(|trade| trade.number),
        direction: trade.map(|trade| trade.direction.as_str()),
        from,
        to: if fact.outcome.is_none() { None } else { to },
        lots: sized.and_then(|(_, lots)| lots),
        units: sized.map(|(units, _)| units),
        spot,
        trigger: fact.trigger.clone(),
        outcome,
        detail,
        missing,
    }
}

/// Each decision's trigger, from its decision row.
async fn read_triggers(
    pool: &PgPool,
    run_ids: &[Uuid],
    decisions: &[i64],
) -> Result<HashMap<(Uuid, i64), String>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (run_id, decision_id) run_id, decision_id, trigger::text AS trigger FROM run_decision \
          WHERE run_id = ANY($1) AND decision_id = ANY($2) ORDER BY run_id, decision_id, decided_at",
    )
    .bind(run_ids)
    .bind(decisions)
    .fetch_all(pool)
    .await?;
    let mut triggers = HashMap::new();
    for row in rows {
        triggers.insert((row.try_get("run_id")?, row.try_get("decision_id")?), row.try_get("trigger")?);
    }
    Ok(triggers)
}

/// The trade the roll time acted for: the one with a part of its decision, else the one open then.
fn trade_at<'a>(trades: &'a RunTrades, fact: &RollFacts) -> Option<&'a Trade> {
    trades.trades().iter().find(|trade| trade.parts.iter().any(|part| part.decision_id == fact.decision_id)).or_else(
        || {
            trades
                .trades()
                .iter()
                .rev()
                .find(|trade| trade.opened_at <= fact.at && trade.exit.is_none_or(|exit| exit.at >= fact.at))
        },
    )
}

fn fills_of<'a>(records: &'a AccountRecords, run_id: Uuid, parts: &[&Part]) -> Vec<&'a Fill> {
    parts.iter().flat_map(|part| part.fills.iter()).filter_map(|share| records.fill(run_id, share.fill)).collect()
}

/// The call and put of some fills: the expiry and strike, and each one's units-weighted price.
fn side_of(fills: &[&Fill], booked: Option<Decimal>) -> Option<RollSide> {
    let first = fills.first()?;
    let price_of = |option: domain::orders::OptionType| -> Option<Decimal> {
        let legs: Vec<&&Fill> = fills.iter().filter(|fill| fill.option == option).collect();
        let units: u32 = legs.iter().map(|fill| fill.units).sum();
        (units > 0).then(|| {
            (legs.iter().map(|fill| fill.price * Decimal::from(fill.units)).sum::<Decimal>() / Decimal::from(units))
                .round_dp(2)
        })
    };
    Some(RollSide {
        expiry: first.expiry,
        strike: first.strike,
        call_price: price_of(domain::orders::OptionType::Call),
        put_price: price_of(domain::orders::OptionType::Put),
        booked,
        chosen_call: None,
        chosen_put: None,
        difference: None,
    })
}

/// A roll not made: the legs the trade held then, from its newest opening before it.
fn held_before(records: &AccountRecords, run_id: Uuid, trade: &Trade, at: Timestamp) -> Option<RollSide> {
    let opening = trade.parts.iter().rev().find(|part| {
        part.first_at <= at && matches!(part.kind, PartKind::Entry | PartKind::RollOpen | PartKind::Taken)
    })?;
    let fills = fills_of(records, run_id, &[opening]);
    let mut side = side_of(&fills, None)?;
    side.call_price = None;
    side.put_price = None;
    Some(side)
}

fn outcome_of(
    fact: &RollFacts,
    opened: bool,
    closed: bool,
    earlier_not_placed: bool,
) -> (&'static str, Option<String>) {
    match fact.outcome.as_deref() {
        None => ("squared_off_rolls_stopped", None),
        Some("placed") if opened && earlier_not_placed => ("rolled_at_next_message", None),
        Some("placed") if opened => ("rolled", None),
        Some("placed") if closed => ("not_completed", None),
        Some("placed") => ("under_way", None),
        Some("margin_short") => ("not_rolled_margin_short", None),
        Some("margin_not_checked") => ("not_rolled_margin_not_checked", fact.detail.clone()),
        Some(_) => ("not_rolled_no_prices", fact.detail.clone()),
    }
}
