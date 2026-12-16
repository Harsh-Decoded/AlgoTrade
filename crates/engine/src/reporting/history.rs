//! Trade history (plan p.22: "Each finished trade: entry, exit, side, profit/loss"; p.18; flow B5.2; brief ALG-8b E1 to
//! E6, E8): one client account's finished trades in a date range (by default its paper period in use), newest exit
//! first, with a results card per run, the totals of what is shown, the line that ties every booked rupee to the paper
//! ledger (E2), and what made one trade's P&L (E6).

use std::collections::HashMap;

use domain::side::Direction;
use domain::trades::{Lasted, OpenedBy, Part, PartKind, RunTrades, Trade, lasted};
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, RunName, label_of, optional_decimal, read_spots};
use super::{HistoryQuery, PAGE_ROWS, SortBy, words};
use crate::brokers::paper::{Fill, Period};
use crate::instruments::calendar::Calendar;
use crate::runs::Published;
use crate::runs::ledger::Ledger;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeHistory {
    pub account_id: Uuid,
    /// The paper period in use: its number and when it began.
    pub period: Option<PeriodView>,
    pub from: Date,
    pub to: Date,
    pub runs: Vec<RunName>,
    /// One card per run, in the order of Running strategies (rule E5).
    pub results: Vec<RunResult>,
    /// The totals of the trades the filters match (rule E5).
    pub summary: HistorySummary,
    /// Every booked rupee in exactly one trade (rule E2), when the range is the whole paper period.
    pub tie: Option<Tie>,
    /// Newest exit first, 100 a page.
    pub rows: Vec<TradeRow>,
    /// Lines squared off by Check positions that belonged to no trade (rule E3), in the range.
    pub outside: Vec<OutsideRow>,
    pub total: u32,
    pub page: u32,
    pub page_rows: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PeriodView {
    pub number: i32,
    pub started_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunResult {
    pub run_id: Uuid,
    pub run_label: String,
    pub finished: u32,
    pub won: u32,
    pub lost: u32,
    pub pnl: Decimal,
    /// The open trade now, as Running strategies works it out (rule E5): its number and side.
    pub open_trade: Option<u32>,
    pub open_direction: Option<String>,
    /// Its P&L now; `None` while unknown.
    pub open_pnl: Option<Decimal>,
    pub has_open_trade: bool,
    /// What the run is doing now, such as "Paused · margin short".
    pub now_words: String,
    pub status: &'static str,
    pub stopped_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HistorySummary {
    pub trades: u32,
    pub won: u32,
    pub lost: u32,
    pub pnl: Decimal,
    pub average: Option<Decimal>,
    pub best: Option<Decimal>,
    pub worst: Option<Decimal>,
}

/// Rule E2: the finished trades plus what the open trades have booked (plus what units of no trade booked) equal the
/// paper ledger's booked P&L since the period began.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tie {
    pub finished: Decimal,
    pub inside_open: Decimal,
    pub outside: Decimal,
    pub ledger: Decimal,
    pub since: Timestamp,
}

/// One finished trade (rule E4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeRow {
    pub run_id: Uuid,
    pub run_label: String,
    pub number: u32,
    /// `long` or `short`.
    pub direction: &'static str,
    /// `entry`, `reverse` or `position_taken`.
    pub opened_by: &'static str,
    pub entry_decision: i64,
    pub entered_at: Timestamp,
    pub entry_spot: Option<Decimal>,
    pub exited_at: Timestamp,
    pub exit_spot: Option<Decimal>,
    pub exit_decision: i64,
    /// `ExitReason::as_str`.
    pub exit_reason: &'static str,
    pub exit_words: String,
    /// Max loss stopped the run (rule E4: "· the run stopped").
    pub run_stopped: bool,
    pub lasted: LastedView,
    pub rolls: u32,
    pub hedges: u32,
    pub hedges_pnl: Decimal,
    pub points: Option<Decimal>,
    pub pnl: Decimal,
    /// Its hedge is still held after it ended (sold at the next sale time): its P&L is so far.
    pub hedge_still_held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LastedView {
    pub hours: Option<i64>,
    pub minutes: Option<i64>,
    pub trading_days: Option<u32>,
}

/// What units of no trade did (rule E3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutsideRow {
    pub run_id: Uuid,
    pub run_label: String,
    pub at: Timestamp,
    pub decision_id: i64,
    /// `leftovers` (Check positions squared them off) or `settlement`.
    pub kind: &'static str,
    pub pnl: Decimal,
}

/// What made one trade's P&L, in time order (rule E6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeDetail {
    pub trade: TradeSummary,
    pub steps: Vec<StepView>,
}

/// A trade, finished or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeSummary {
    pub run_id: Uuid,
    pub run_label: String,
    pub number: u32,
    pub direction: &'static str,
    pub opened_by: &'static str,
    pub entered_at: Timestamp,
    pub entry_spot: Option<Decimal>,
    pub exited_at: Option<Timestamp>,
    pub exit_spot: Option<Decimal>,
    pub exit_words: Option<String>,
    pub booked: Decimal,
    pub hedges_pnl: Decimal,
}

/// One step of a trade: its entry, a roll, a hedge, its exit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepView {
    /// `entry`, `taken`, `roll`, `hedge`, `exit`, `other`.
    pub kind: &'static str,
    /// Hedges are numbered 1, 2, 3 in the trade.
    pub number: Option<u32>,
    pub decisions: Vec<i64>,
    pub at: Timestamp,
    pub until: Timestamp,
    pub legs: Vec<LegView>,
    pub spot: Option<Decimal>,
    /// An opening's margin (rule E6).
    pub margin: Option<Decimal>,
    pub booked: Decimal,
}

/// One contract and side of a step, however many orders it took.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LegView {
    pub contract: String,
    /// `bought`, `sold`, or at expiry `settled_bought` (a sold line bought back) or `settled_sold` (rule D2).
    pub side: &'static str,
    pub lots: Option<u32>,
    /// Each order's lots, when more than one.
    pub order_lots: Vec<u32>,
    pub units: u32,
    /// Units-weighted, to the paisa.
    pub price: Decimal,
    /// `ask`, `bid` or `expiry`.
    pub quote: &'static str,
    /// What this trade booked on it.
    pub booked: Decimal,
    pub decision_id: i64,
    /// It squares off a line the trade held (an exit, a roll's expiring legs, a hedge's sale): a buy here buys back.
    pub closes: bool,
}

/// The facts a history needs beside the records.
#[derive(Debug)]
pub struct Inputs<'a> {
    pub runs: Vec<RunName>,
    pub published: &'a Published,
    pub period: Option<&'a Period>,
    pub calendar: &'a Calendar,
    pub from: Date,
    pub to: Date,
    /// The IST bounds of `from` and the day after `to`.
    pub bounds: (Timestamp, Timestamp),
}

pub async fn read(pool: &PgPool, query: &HistoryQuery, inputs: Inputs<'_>) -> Result<TradeHistory, sqlx::Error> {
    let run_ids: Vec<Uuid> = inputs.runs.iter().map(|run| run.run_id).collect();
    let records = AccountRecords::read(pool, &run_ids).await?;
    let (from, to) = inputs.bounds;
    let in_range = |at: Timestamp| at >= from && at < to;
    let mut finished: Vec<(Uuid, &Trade)> = Vec::new();
    for run in &inputs.runs {
        let Some(run_trades) = records.trades_of(run.run_id) else {
            continue;
        };
        for trade in run_trades.trades() {
            if trade.exit.is_some_and(|exit| in_range(exit.at)) {
                finished.push((run.run_id, trade));
            }
        }
    }
    finished.sort_by(|a, b| b.1.exit.map(|exit| exit.at).cmp(&a.1.exit.map(|exit| exit.at)));
    let decisions: Vec<i64> = finished
        .iter()
        .flat_map(|(_, trade)| [trade.entry_decision, trade.exit.map_or(0, |exit| exit.decision_id)])
        .collect();
    let spots = read_spots(pool, &run_ids, &decisions).await?;
    let results = results_of(&inputs, &finished);
    let shown: Vec<&(Uuid, &Trade)> = finished
        .iter()
        .filter(|(run_id, trade)| {
            query.run_id.is_none_or(|picked| picked == *run_id)
                && query.side.as_deref().is_none_or(|side| side == trade.direction.as_str())
                && match query.result.as_deref() {
                    Some("profit") => trade.booked > Decimal::ZERO,
                    Some("loss") => trade.booked < Decimal::ZERO,
                    _ => true,
                }
        })
        .collect();
    let summary = summary_of(shown.iter().map(|(_, trade)| trade.booked));
    let shown = sorted(shown, query, &inputs.runs, &spots);
    let page = query.page.unwrap_or(0);
    let start = usize::try_from(i64::from(page) * PAGE_ROWS).unwrap_or(usize::MAX);
    let rows = shown
        .iter()
        .skip(start)
        .take(usize::try_from(PAGE_ROWS).unwrap_or(100))
        .map(|(run_id, trade)| {
            let run_trades = records.trades_of(*run_id).expect("a finished trade's run has trades");
            trade_row(*run_id, trade, run_trades, &inputs, &spots)
        })
        .collect();
    let outside = outside_rows(&records, &inputs, query);
    let tie = tie_of(&records, &inputs, query.run_id);
    Ok(TradeHistory {
        account_id: query.account_id,
        period: inputs.period.map(|period| PeriodView { number: period.number, started_at: period.started_at }),
        from: inputs.from,
        to: inputs.to,
        results,
        summary,
        tie,
        rows,
        outside,
        total: u32::try_from(shown.len()).unwrap_or(u32::MAX),
        page,
        page_rows: u32::try_from(PAGE_ROWS).unwrap_or(100),
        runs: inputs.runs,
    })
}

/// Rule A4: newest exit first by default; by entry, run, P&L or points when picked. By run: the runs in the order
/// asked, each run's newest exit first. A trade without points (a position taken by Check positions) goes last.
fn sorted<'a>(
    mut shown: Vec<&'a (Uuid, &'a Trade)>,
    query: &HistoryQuery,
    runs: &[RunName],
    spots: &HashMap<(Uuid, i64, String), Decimal>,
) -> Vec<&'a (Uuid, &'a Trade)> {
    let exit_at = |trade: &Trade| trade.exit.map(|exit| exit.at);
    let run_number = |run_id: Uuid| runs.iter().find(|run| run.run_id == run_id).map(|run| run.run_number);
    let points_of = |run_id: Uuid, trade: &Trade| {
        points(trade.direction, entry_spot(run_id, trade, spots), exit_spot(run_id, trade, spots))
    };
    let asked = |order: std::cmp::Ordering| if query.ascending { order } else { order.reverse() };
    shown.sort_by(|a, b| match query.sort {
        SortBy::Entry => asked(a.1.entered_at.cmp(&b.1.entered_at)),
        SortBy::Run => asked(run_number(a.0).cmp(&run_number(b.0))).then_with(|| exit_at(b.1).cmp(&exit_at(a.1))),
        SortBy::Pnl => asked(a.1.booked.cmp(&b.1.booked)),
        SortBy::Points => match (points_of(a.0, a.1), points_of(b.0, b.1)) {
            (Some(a_points), Some(b_points)) => asked(a_points.cmp(&b_points)),
            (a_points, b_points) => a_points.is_none().cmp(&b_points.is_none()),
        },
        _ => asked(exit_at(a.1).cmp(&exit_at(b.1))),
    });
    shown
}

fn trade_row(
    run_id: Uuid,
    trade: &Trade,
    run_trades: &RunTrades,
    inputs: &Inputs<'_>,
    spots: &HashMap<(Uuid, i64, String), Decimal>,
) -> TradeRow {
    let exit = trade.exit.expect("finished trades only");
    let entry_spot = entry_spot(run_id, trade, spots);
    let exit_spot = exit_spot(run_id, trade, spots);
    let index = usize::try_from(trade.number).unwrap_or(1).saturating_sub(1);
    TradeRow {
        run_id,
        run_label: label_of(&inputs.runs, run_id),
        number: trade.number,
        direction: trade.direction.as_str(),
        opened_by: trade.opened_by.as_str(),
        entry_decision: trade.entry_decision,
        entered_at: trade.entered_at,
        entry_spot,
        exited_at: exit.at,
        exit_spot,
        exit_decision: exit.decision_id,
        exit_reason: exit.reason.as_str(),
        exit_words: words::exit_words(exit.reason, trade.direction),
        run_stopped: exit.reason.as_str() == "max_loss",
        lasted: lasted_view(lasted(trade.entered_at, exit.at, &inputs.calendar.trading)),
        rolls: u32::try_from(trade.rolls()).unwrap_or(u32::MAX),
        hedges: u32::try_from(trade.hedges()).unwrap_or(u32::MAX),
        hedges_pnl: trade.hedges_booked,
        points: points(trade.direction, entry_spot, exit_spot),
        pnl: trade.booked,
        hedge_still_held: run_trades.still_holds(index),
    }
}

/// Spot when the trade's legs were filled (8a PICK 19); unknown for a position taken by Check positions.
fn entry_spot(run_id: Uuid, trade: &Trade, spots: &HashMap<(Uuid, i64, String), Decimal>) -> Option<Decimal> {
    if trade.opened_by == OpenedBy::PositionTaken {
        return None;
    }
    spots.get(&(run_id, trade.entry_decision, "open_legs".to_owned())).copied()
}

/// Spot when its legs were squared off.
fn exit_spot(run_id: Uuid, trade: &Trade, spots: &HashMap<(Uuid, i64, String), Decimal>) -> Option<Decimal> {
    let exit = trade.exit?;
    ["close_legs", "close_lone_leg", "close_leftovers"]
        .iter()
        .find_map(|step| spots.get(&(run_id, exit.decision_id, (*step).to_owned())).copied())
}

/// Rule E4: exit spot minus entry spot; a Short the other way.
fn points(direction: Direction, entry: Option<Decimal>, exit: Option<Decimal>) -> Option<Decimal> {
    let (entry, exit) = (entry?, exit?);
    Some(match direction {
        Direction::Long => exit - entry,
        Direction::Short => entry - exit,
    })
}

fn lasted_view(lasted: Lasted) -> LastedView {
    match lasted {
        Lasted::Within { hours, minutes } => {
            LastedView { hours: Some(hours), minutes: Some(minutes), trading_days: None }
        }
        Lasted::TradingDays(days) => LastedView { hours: None, minutes: None, trading_days: Some(days) },
    }
}

fn summary_of(pnls: impl Iterator<Item = Decimal>) -> HistorySummary {
    let pnls: Vec<Decimal> = pnls.collect();
    let total: Decimal = pnls.iter().sum();
    let count = u32::try_from(pnls.len()).unwrap_or(u32::MAX);
    HistorySummary {
        trades: count,
        won: u32::try_from(pnls.iter().filter(|pnl| **pnl > Decimal::ZERO).count()).unwrap_or(u32::MAX),
        lost: u32::try_from(pnls.iter().filter(|pnl| **pnl < Decimal::ZERO).count()).unwrap_or(u32::MAX),
        pnl: total,
        average: (count > 0).then(|| (total / Decimal::from(count)).round_dp(2)),
        best: pnls.iter().copied().max(),
        worst: pnls.iter().copied().min(),
    }
}

/// Rule E5: a card per run with its finished trades in the range and what it does now.
fn results_of(inputs: &Inputs<'_>, finished: &[(Uuid, &Trade)]) -> Vec<RunResult> {
    inputs
        .runs
        .iter()
        .map(|run| {
            let summary =
                summary_of(finished.iter().filter(|(run_id, _)| *run_id == run.run_id).map(|(_, t)| t.booked));
            let card = inputs.published.runs.iter().find(|card| card.run_id == run.run_id);
            RunResult {
                run_id: run.run_id,
                run_label: run.label.clone(),
                finished: summary.trades,
                won: summary.won,
                lost: summary.lost,
                pnl: summary.pnl,
                open_trade: card.and_then(|card| card.money.trade_number),
                open_direction: card.and_then(|card| card.money.trade_direction.clone()),
                open_pnl: card.and_then(|card| card.money.trade),
                has_open_trade: card.is_some_and(|card| card.money.has_trade),
                now_words: card.map_or_else(String::new, |card| card.light.short.clone()),
                status: card.map_or("stopped", |card| card.status),
                stopped_at: card.and_then(|card| card.stopped_at),
            }
        })
        .collect()
}

/// Rule E3: what units of no trade booked, in the range.
fn outside_rows(records: &AccountRecords, inputs: &Inputs<'_>, query: &HistoryQuery) -> Vec<OutsideRow> {
    let (from, to) = inputs.bounds;
    let mut rows = Vec::new();
    for run in &inputs.runs {
        if query.run_id.is_some_and(|picked| picked != run.run_id) {
            continue;
        }
        let Some(run_trades) = records.trades_of(run.run_id) else {
            continue;
        };
        for part in run_trades.outside() {
            if part.booked.is_zero() || part.first_at < from || part.first_at >= to {
                continue;
            }
            rows.push(OutsideRow {
                run_id: run.run_id,
                run_label: run.label.clone(),
                at: part.first_at,
                decision_id: part.decision_id,
                kind: if part.kind == PartKind::Settlement { "settlement" } else { "leftovers" },
                pnl: part.booked,
            });
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows
}

/// Rule E2: shown when the range covers the whole paper period in use; with a run picked, that run's own figures (its
/// lines in the ledger are its own, so its booked P&L is what its fills booked).
fn tie_of(records: &AccountRecords, inputs: &Inputs<'_>, run: Option<Uuid>) -> Option<Tie> {
    let period = inputs.period?;
    let (from, to) = inputs.bounds;
    if from > period.started_at || to <= records.fills.last().map_or(from, |fill| fill.filled_at) {
        return None;
    }
    let of_run = |run_id: Uuid| run.is_none_or(|picked| picked == run_id);
    let in_period = |fill: &Fill| fill.period_id == period.period_id;
    let mut ledger = Ledger::default();
    for fill in records.fills.iter().filter(|fill| of_run(fill.run_id)) {
        ledger.apply(fill);
    }
    let ledger = ledger.booked_of_period(period.period_id);
    let (mut finished, mut inside_open, mut outside) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for (run_id, run_trades) in records.replayed.trades.iter().filter(|(run_id, _)| of_run(**run_id)) {
        let booked_in_period = |part: &Part| -> Decimal {
            part.fills
                .iter()
                .filter(|share| records.fill(*run_id, share.fill).is_some_and(in_period))
                .map(|share| share.booked)
                .sum()
        };
        for trade in run_trades.trades() {
            let booked: Decimal = trade.parts.iter().map(booked_in_period).sum();
            if trade.is_finished() {
                finished += booked;
            } else {
                inside_open += booked;
            }
        }
        outside += run_trades.outside().iter().map(booked_in_period).sum::<Decimal>();
    }
    Some(Tie { finished, inside_open, outside, ledger, since: period.started_at })
}

/// Rule E6: one trade's steps, from its parts.
pub async fn detail(
    pool: &PgPool,
    runs: &[RunName],
    run_id: Uuid,
    number: u32,
) -> Result<Option<TradeDetail>, sqlx::Error> {
    let records = AccountRecords::read(pool, &[run_id]).await?;
    let Some(trade) =
        records.trades_of(run_id).and_then(|trades| trades.trades().get(usize::try_from(number).ok()?.checked_sub(1)?))
    else {
        return Ok(None);
    };
    let decisions: Vec<i64> = trade.parts.iter().map(|part| part.decision_id).collect();
    let spots = read_spots(pool, &[run_id], &decisions).await?;
    let margins = opening_margins(pool, run_id, &decisions).await?;
    let instrument = runs.iter().find(|run| run.run_id == run_id).map(|run| run.instrument.clone()).unwrap_or_default();
    let mut steps: Vec<StepView> = Vec::new();
    let mut hedges = 0;
    for part in &trade.parts {
        let legs = legs_of(&records, run_id, part, &instrument);
        let step_spot = |step: &str| spots.get(&(run_id, part.decision_id, step.to_owned())).copied();
        let (kind, spot, margin) = match part.kind {
            PartKind::Entry => ("entry", step_spot("open_legs"), margins.get(&part.decision_id).copied()),
            PartKind::Taken => ("taken", None, None),
            PartKind::RollClose => ("roll", step_spot("close_legs"), None),
            PartKind::RollOpen => ("roll", step_spot("open_legs"), margins.get(&part.decision_id).copied()),
            PartKind::HedgeBuy | PartKind::HedgeSale => ("hedge", None, None),
            PartKind::Exit | PartKind::LoneLegClose | PartKind::Leftovers => {
                ("exit", step_spot("close_legs").or_else(|| step_spot("close_lone_leg")), None)
            }
            PartKind::Settlement => ("exit", legs_spot(&records, run_id, part), None),
            PartKind::Other => ("other", None, None),
        };
        // A roll's two parts are one step; a hedge's sale joins the step of its buy (rule E6).
        let joins = steps.iter_mut().rev().find(|step| match part.kind {
            PartKind::RollOpen => step.kind == "roll" && step.decisions.contains(&part.decision_id),
            PartKind::HedgeSale => step.kind == "hedge" && !step.legs.iter().any(|leg| leg.side == "sold"),
            _ => false,
        });
        if let Some(step) = joins {
            if !step.decisions.contains(&part.decision_id) {
                step.decisions.push(part.decision_id);
            }
            step.until = part.last_at;
            step.legs.extend(legs);
            step.booked += part.booked;
            step.spot = step.spot.or(spot);
            step.margin = step.margin.or(margin);
            continue;
        }
        let number = (part.kind == PartKind::HedgeBuy).then(|| {
            hedges += 1;
            hedges
        });
        steps.push(StepView {
            kind,
            number,
            decisions: vec![part.decision_id],
            at: part.first_at,
            until: part.last_at,
            legs,
            spot,
            margin,
            booked: part.booked,
        });
    }
    let entry_spot = entry_spot(run_id, trade, &spots);
    let exit_spot = exit_spot(run_id, trade, &spots);
    Ok(Some(TradeDetail {
        trade: TradeSummary {
            run_id,
            run_label: label_of(runs, run_id),
            number: trade.number,
            direction: trade.direction.as_str(),
            opened_by: trade.opened_by.as_str(),
            entered_at: trade.entered_at,
            entry_spot,
            exited_at: trade.exit.map(|exit| exit.at),
            exit_spot,
            exit_words: trade.exit.map(|exit| words::exit_words(exit.reason, trade.direction)),
            booked: trade.booked,
            hedges_pnl: trade.hedges_booked,
        },
        steps,
    }))
}

/// A contract and side's fills in a part, each with what it booked for the trade.
type LegFills<'a> = (u64, bool, Vec<(&'a Fill, Decimal)>);

/// A part's fills, one line per contract and side.
fn legs_of(records: &AccountRecords, run_id: Uuid, part: &Part, instrument: &str) -> Vec<LegView> {
    let closes = matches!(
        part.kind,
        PartKind::RollClose
            | PartKind::HedgeSale
            | PartKind::Exit
            | PartKind::LoneLegClose
            | PartKind::Leftovers
            | PartKind::Settlement
    );
    let mut legs: Vec<LegFills<'_>> = Vec::new();
    for share in &part.fills {
        let Some(fill) = records.fill(run_id, share.fill) else {
            continue;
        };
        let is_buy = fill.side == domain::orders::OrderSide::Buy;
        match legs.iter_mut().find(|(id, buy, _)| *id == fill.instrument_id && *buy == is_buy) {
            Some((_, _, fills)) => fills.push((fill, share.booked)),
            None => legs.push((fill.instrument_id, is_buy, vec![(fill, share.booked)])),
        }
    }
    legs.into_iter()
        .map(|(_, is_buy, fills)| {
            let first = fills[0].0;
            let is_settlement = first.kind == "expiry_settlement";
            let units: u32 = fills.iter().map(|(fill, _)| fill.units).sum();
            let cost: Decimal = fills.iter().map(|(fill, _)| fill.price * Decimal::from(fill.units)).sum();
            let lots_of = |fill: &Fill| {
                fill.lot_size.filter(|size| *size > 0 && fill.units.is_multiple_of(*size)).map(|size| fill.units / size)
            };
            let order_lots: Option<Vec<u32>> = fills.iter().map(|(fill, _)| lots_of(fill)).collect();
            LegView {
                contract: words::contract(instrument, first.expiry, first.strike, first.option),
                side: match (is_settlement, is_buy) {
                    (true, true) => "settled_bought",
                    (true, false) => "settled_sold",
                    (false, true) => "bought",
                    (false, false) => "sold",
                },
                lots: order_lots.as_ref().map(|each| each.iter().sum()),
                order_lots: order_lots.filter(|each| each.len() > 1).unwrap_or_default(),
                units,
                price: if units == 0 { first.price } else { (cost / Decimal::from(units)).round_dp(2) },
                quote: match (is_settlement, is_buy) {
                    (true, _) => "expiry",
                    (false, true) => "ask",
                    (false, false) => "bid",
                },
                booked: fills.iter().map(|(_, booked)| *booked).sum(),
                decision_id: first.decision_id,
                closes,
            }
        })
        .collect()
}

/// A settlement's spot (rule D8).
fn legs_spot(records: &AccountRecords, run_id: Uuid, part: &Part) -> Option<Decimal> {
    part.fills.iter().find_map(|share| records.fill(run_id, share.fill).and_then(|fill| fill.spot))
}

/// The margin each opening of the trade needed (its order intent), by decision.
async fn opening_margins(pool: &PgPool, run_id: Uuid, decisions: &[i64]) -> Result<HashMap<i64, Decimal>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT decision_id, margin_required::text AS required FROM order_intent \
          WHERE run_id = $1 AND decision_id = ANY($2) AND step = 'open_legs' AND margin_required IS NOT NULL",
    )
    .bind(run_id)
    .bind(decisions)
    .fetch_all(pool)
    .await?;
    let mut margins = HashMap::new();
    for row in rows {
        if let Some(required) = optional_decimal(&row, "required")? {
            margins.insert(row.try_get("decision_id")?, required);
        }
    }
    Ok(margins)
}
