//! Trade history (plan p.22: "Each finished trade: entry, exit, side, profit/loss"; p.18; flow B5.2; brief ALG-8b E1 to
//! E6, E8; brief ALG-9b E1 to E4): one client account's finished trades, paper and live, in a date range (by default
//! from the earlier of its paper period's first day and its first live order), newest exit first, each with its mode;
//! a results card per run with a line per mode it traded in, the totals per mode (never added together), the lines
//! that tie every booked rupee to the paper ledger and to the live runs' fills (E2), and what made one trade's P&L
//! (E6), a live trade's with each order's type, price, try and the broker's numbers.

use std::collections::HashMap;

use domain::side::Direction;
use domain::trades::{Lasted, OpenedBy, Part, PartKind, RunTrades, Trade, lasted};
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::records::{AccountRecords, FirstLive, RunName, label_of, optional_decimal, read_spots, room_percent};
use super::{HistoryQuery, PAGE_ROWS, SortBy, words};
use crate::brokers::paper::{Fill, Period};
use crate::instruments::calendar::Calendar;
use crate::platform::config::TradingMode;
use crate::runs::Published;
use crate::runs::ledger::Ledger;

/// The modes in the order the screens show them: live first (9b A3).
const MODES: [TradingMode; 2] = [TradingMode::Live, TradingMode::Paper];

/// A finished trade in the range, with its run and mode.
type Finished<'a> = (Uuid, &'a Trade, TradingMode);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeHistory {
    pub account_id: Uuid,
    /// The paper period in use: its number and when it began.
    pub period: Option<PeriodView>,
    /// The account's first live order (9b E3: "NIFTY ADC TF #2 went live on Thu 17 Dec").
    pub first_live: Option<FirstLive>,
    pub from: Date,
    pub to: Date,
    pub runs: Vec<RunName>,
    /// One card per run, in the order of Running strategies (rule E5), for the mode picked.
    pub results: Vec<RunResult>,
    /// The totals of the trades the filters match, one per mode shown, live first: never added together (rule E5; 9b
    /// E2).
    pub summaries: Vec<HistorySummary>,
    /// Every booked rupee in exactly one trade, per mode (rule E2; 9b E2): paper when the range is the whole paper
    /// period, live when it reaches back to the first live order.
    pub ties: Vec<Tie>,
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

impl TradeHistory {
    /// The totals of one mode, when shown.
    pub fn summary(&self, mode: TradingMode) -> Option<&HistorySummary> {
        self.summaries.iter().find(|summary| summary.mode == mode)
    }

    /// The tie of one mode, when shown.
    pub fn tie(&self, mode: TradingMode) -> Option<&Tie> {
        self.ties.iter().find(|tie| tie.mode == mode)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunResult {
    pub run_id: Uuid,
    pub run_label: String,
    /// Its mode now (9b A1).
    pub mode: TradingMode,
    /// Its finished trades in the range, one line per mode it traded in, and its mode now, live first (9b E2).
    pub lines: Vec<ResultLine>,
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

/// A run's finished trades of one mode (9b E2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResultLine {
    pub mode: TradingMode,
    pub finished: u32,
    pub won: u32,
    pub lost: u32,
    pub pnl: Decimal,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HistorySummary {
    pub mode: TradingMode,
    pub trades: u32,
    pub won: u32,
    pub lost: u32,
    pub pnl: Decimal,
    pub average: Option<Decimal>,
    pub best: Option<Decimal>,
    pub worst: Option<Decimal>,
}

/// Rule E2: the finished trades plus what the open trades have booked (plus what units of no trade booked) equal the
/// paper ledger's booked P&L since the period began; 9b E2: a live one equals what the live runs' fills booked since the
/// first live order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tie {
    pub mode: TradingMode,
    pub finished: Decimal,
    pub inside_open: Decimal,
    pub outside: Decimal,
    /// The paper ledger's booked P&L in the period, or the live fills' booked P&L.
    pub ledger: Decimal,
    pub since: Timestamp,
}

/// One finished trade (rule E4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TradeRow {
    pub run_id: Uuid,
    pub run_label: String,
    /// Paper or live: all its fills have one (9b E1).
    pub mode: TradingMode,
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
    pub mode: TradingMode,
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
    pub mode: TradingMode,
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
    /// A live opening: the margin available at the broker when it was checked (9b E4).
    pub margin_available: Option<Decimal>,
    /// An opening sent without a margin figure (rule Y2).
    pub margin_not_known: bool,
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
    /// `ask`, `bid` or `expiry`; a live leg `execution` (the broker's), or `taken` (by Check positions, 9a E5).
    pub quote: &'static str,
    /// What this trade booked on it.
    pub booked: Decimal,
    pub decision_id: i64,
    /// It squares off a line the trade held (an exit, a roll's expiring legs, a hedge's sale): a buy here buys back.
    pub closes: bool,
    /// A live leg's orders in time order, each with the broker's numbers (9b E4).
    pub orders: Vec<LegOrder>,
}

/// One live order of a leg, as the app sent it and the broker filled it (9b E4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LegOrder {
    /// `limit` or `market`.
    pub order_type: String,
    pub limit_price: Option<Decimal>,
    /// The best ask (a buy) or bid (a sell) the limit came from.
    pub best_price: Option<Decimal>,
    /// How far the limit stood from that price, in % ("limit 184.30 from the best ask 182.45 + 1%").
    pub room_percent: Option<Decimal>,
    pub try_number: u32,
    pub tries_at_most: u32,
    pub broker_order_id: Option<String>,
    /// The broker's executions of it in this leg.
    pub trade_numbers: Vec<String>,
}

/// The facts a history needs beside the records.
#[derive(Debug)]
pub struct Inputs<'a> {
    pub runs: Vec<RunName>,
    pub published: &'a Published,
    pub period: Option<&'a Period>,
    pub first_live: Option<FirstLive>,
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
    let mut finished: Vec<Finished<'_>> = Vec::new();
    for run in &inputs.runs {
        let Some(run_trades) = records.trades_of(run.run_id) else {
            continue;
        };
        for trade in run_trades.trades() {
            if trade.exit.is_some_and(|exit| in_range(exit.at)) {
                finished.push((run.run_id, trade, records.trade_mode(run.run_id, trade).unwrap_or(run.mode)));
            }
        }
    }
    finished.sort_by(|a, b| b.1.exit.map(|exit| exit.at).cmp(&a.1.exit.map(|exit| exit.at)));
    let decisions: Vec<i64> = finished
        .iter()
        .flat_map(|(_, trade, _)| [trade.entry_decision, trade.exit.map_or(0, |exit| exit.decision_id)])
        .collect();
    let spots = read_spots(pool, &run_ids, &decisions).await?;
    let results = results_of(&inputs, &finished, query.mode);
    let modes = modes_shown(&results, query);
    let shown: Vec<&Finished<'_>> = finished
        .iter()
        .filter(|(run_id, trade, mode)| {
            query.run_id.is_none_or(|picked| picked == *run_id)
                && query.mode.is_none_or(|picked| picked == *mode)
                && query.side.as_deref().is_none_or(|side| side == trade.direction.as_str())
                && match query.result.as_deref() {
                    Some("profit") => trade.booked > Decimal::ZERO,
                    Some("loss") => trade.booked < Decimal::ZERO,
                    _ => true,
                }
        })
        .collect();
    let summaries = modes
        .iter()
        .map(|mode| summary_of(*mode, shown.iter().filter(|(_, _, of)| of == mode).map(|(_, trade, _)| trade.booked)))
        .collect();
    let shown = sorted(shown, query, &inputs.runs, &spots);
    let page = query.page.unwrap_or(0);
    let start = usize::try_from(i64::from(page) * PAGE_ROWS).unwrap_or(usize::MAX);
    let rows = shown
        .iter()
        .skip(start)
        .take(usize::try_from(PAGE_ROWS).unwrap_or(100))
        .map(|(run_id, trade, mode)| {
            let run_trades = records.trades_of(*run_id).expect("a finished trade's run has trades");
            trade_row((*run_id, trade, *mode), run_trades, &inputs, &spots)
        })
        .collect();
    let outside = outside_rows(&records, &inputs, query);
    let ties = modes.iter().filter_map(|mode| tie_of(&records, &inputs, query.run_id, *mode)).collect();
    Ok(TradeHistory {
        account_id: query.account_id,
        period: inputs.period.map(|period| PeriodView { number: period.number, started_at: period.started_at }),
        first_live: inputs.first_live.clone(),
        from: inputs.from,
        to: inputs.to,
        results,
        summaries,
        ties,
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
    mut shown: Vec<&'a Finished<'a>>,
    query: &HistoryQuery,
    runs: &[RunName],
    spots: &HashMap<(Uuid, i64, String), Decimal>,
) -> Vec<&'a Finished<'a>> {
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
    (run_id, trade, mode): (Uuid, &Trade, TradingMode),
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
        mode,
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

fn summary_of(mode: TradingMode, pnls: impl Iterator<Item = Decimal>) -> HistorySummary {
    let pnls: Vec<Decimal> = pnls.collect();
    let total: Decimal = pnls.iter().sum();
    let count = u32::try_from(pnls.len()).unwrap_or(u32::MAX);
    HistorySummary {
        mode,
        trades: count,
        won: u32::try_from(pnls.iter().filter(|pnl| **pnl > Decimal::ZERO).count()).unwrap_or(u32::MAX),
        lost: u32::try_from(pnls.iter().filter(|pnl| **pnl < Decimal::ZERO).count()).unwrap_or(u32::MAX),
        pnl: total,
        average: (count > 0).then(|| (total / Decimal::from(count)).round_dp(2)),
        best: pnls.iter().copied().max(),
        worst: pnls.iter().copied().min(),
    }
}

/// Rule E5: a card per run with its finished trades in the range and what it does now; 9b E2: a line per mode it
/// traded in and its mode now, for the mode picked. A run with no line in the mode picked has no card.
fn results_of(inputs: &Inputs<'_>, finished: &[Finished<'_>], picked: Option<TradingMode>) -> Vec<RunResult> {
    inputs
        .runs
        .iter()
        .filter_map(|run| {
            let lines: Vec<ResultLine> = MODES
                .into_iter()
                .filter(|mode| picked.is_none_or(|picked| picked == *mode))
                .filter_map(|mode| {
                    let pnls: Vec<Decimal> = finished
                        .iter()
                        .filter(|(run_id, _, of)| *run_id == run.run_id && *of == mode)
                        .map(|(_, trade, _)| trade.booked)
                        .collect();
                    (mode == run.mode || !pnls.is_empty()).then(|| {
                        let summary = summary_of(mode, pnls.into_iter());
                        ResultLine {
                            mode,
                            finished: summary.trades,
                            won: summary.won,
                            lost: summary.lost,
                            pnl: summary.pnl,
                        }
                    })
                })
                .collect();
            if lines.is_empty() {
                return None;
            }
            let card = inputs.published.runs.iter().find(|card| card.run_id == run.run_id);
            Some(RunResult {
                run_id: run.run_id,
                run_label: run.label.clone(),
                mode: run.mode,
                lines,
                open_trade: card.and_then(|card| card.money.trade_number),
                open_direction: card.and_then(|card| card.money.trade_direction.clone()),
                open_pnl: card.and_then(|card| card.money.trade),
                has_open_trade: card.is_some_and(|card| card.money.has_trade),
                now_words: card.map_or_else(String::new, |card| card.light.short.clone()),
                status: card.map_or("stopped", |card| card.status),
                stopped_at: card.and_then(|card| card.stopped_at),
            })
        })
        .collect()
}

/// 9b E2: the modes with a totals line: the one picked, else those of the result lines (of the run picked, if one is),
/// live first; paper when there is none (8b).
fn modes_shown(results: &[RunResult], query: &HistoryQuery) -> Vec<TradingMode> {
    if let Some(mode) = query.mode {
        return vec![mode];
    }
    let modes: Vec<TradingMode> = MODES
        .into_iter()
        .filter(|mode| {
            results
                .iter()
                .filter(|result| query.run_id.is_none_or(|picked| picked == result.run_id))
                .any(|result| result.lines.iter().any(|line| line.mode == *mode))
        })
        .collect();
    if modes.is_empty() { vec![TradingMode::Paper] } else { modes }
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
            let mode =
                part.fills.iter().find_map(|share| records.fill(run.run_id, share.fill)).map_or(run.mode, Fill::mode);
            if query.mode.is_some_and(|picked| picked != mode) {
                continue;
            }
            rows.push(OutsideRow {
                run_id: run.run_id,
                run_label: run.label.clone(),
                mode,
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
/// lines in the ledger are its own, so its booked P&L is what its fills booked). 9b E2: the live one when the range
/// reaches back to the account's first live order, from the live fills (they belong to no paper period: the nil one).
fn tie_of(records: &AccountRecords, inputs: &Inputs<'_>, run: Option<Uuid>, mode: TradingMode) -> Option<Tie> {
    let (period_id, since) = match mode {
        TradingMode::Paper => inputs.period.map(|period| (period.period_id, period.started_at))?,
        TradingMode::Live => (Uuid::nil(), inputs.first_live.as_ref()?.at),
    };
    let (from, to) = inputs.bounds;
    let in_period = |fill: &Fill| fill.period_id == period_id;
    let last = records.fills.iter().filter(|fill| in_period(fill)).map(|fill| fill.filled_at).max();
    if from > since || to <= last.unwrap_or(from) {
        return None;
    }
    let of_run = |run_id: Uuid| run.is_none_or(|picked| picked == run_id);
    let mut ledger = Ledger::default();
    for fill in records.fills.iter().filter(|fill| of_run(fill.run_id) && fill.mode() == mode) {
        ledger.apply(fill);
    }
    let ledger = ledger.booked_of_period(period_id);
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
    Some(Tie { mode, finished, inside_open, outside, ledger, since })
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
    let run = runs.iter().find(|run| run.run_id == run_id);
    let mode = records.trade_mode(run_id, trade).unwrap_or_else(|| run.map_or(TradingMode::Paper, |run| run.mode));
    let decisions: Vec<i64> = trade.parts.iter().map(|part| part.decision_id).collect();
    let spots = read_spots(pool, &[run_id], &decisions).await?;
    let margins = opening_margins(pool, run_id, &decisions).await?;
    let live_fills: Vec<Uuid> = trade
        .parts
        .iter()
        .flat_map(|part| &part.fills)
        .filter_map(|share| records.fill(run_id, share.fill))
        .filter(|fill| fill.mode().is_live())
        .map(|fill| fill.fill_id)
        .collect();
    let live_orders = live_orders_of(pool, &live_fills).await?;
    let instrument = run.map(|run| run.instrument.clone()).unwrap_or_default();
    let mut steps: Vec<StepView> = Vec::new();
    let mut hedges = 0;
    for part in &trade.parts {
        let legs = legs_of(&records, (run_id, part), &instrument, &live_orders);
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
            step.margin = step.margin.or(margin.and_then(|(required, _)| required));
            step.margin_available = step.margin_available.or(margin.and_then(|(_, available)| available));
            step.margin_not_known |= margin.is_some_and(|(required, _)| required.is_none());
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
            margin: margin.and_then(|(required, _)| required),
            margin_available: margin.and_then(|(_, available)| available),
            margin_not_known: margin.is_some_and(|(required, _)| required.is_none()),
            booked: part.booked,
        });
    }
    let entry_spot = entry_spot(run_id, trade, &spots);
    let exit_spot = exit_spot(run_id, trade, &spots);
    Ok(Some(TradeDetail {
        trade: TradeSummary {
            run_id,
            run_label: label_of(runs, run_id),
            mode,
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

/// The live order behind each live execution (9b E4), by fill: the order, the broker's trade number and the order's
/// facts.
type LiveOrders = HashMap<Uuid, (Uuid, String, LegOrder)>;

/// A part's fills, one line per contract and side; a live line with its orders (9b E4).
fn legs_of(
    records: &AccountRecords,
    (run_id, part): (Uuid, &Part),
    instrument: &str,
    live: &LiveOrders,
) -> Vec<LegView> {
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
            let mut orders: Vec<(Uuid, LegOrder)> = Vec::new();
            for (fill, _) in &fills {
                let Some((order_id, trade_number, order)) = live.get(&fill.fill_id) else {
                    continue;
                };
                match orders.iter_mut().find(|(known, _)| known == order_id) {
                    Some((_, known)) => known.trade_numbers.push(trade_number.clone()),
                    None => {
                        let mut order = order.clone();
                        order.trade_numbers.push(trade_number.clone());
                        orders.push((*order_id, order));
                    }
                }
            }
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
                quote: match (is_settlement, first.kind, first.mode(), is_buy) {
                    (true, ..) => "expiry",
                    (false, "adjustment", ..) => "taken",
                    (false, _, TradingMode::Live, _) => "execution",
                    (false, _, TradingMode::Paper, true) => "ask",
                    (false, _, TradingMode::Paper, false) => "bid",
                },
                booked: fills.iter().map(|(_, booked)| *booked).sum(),
                decision_id: first.decision_id,
                closes,
                orders: orders.into_iter().map(|(_, order)| order).collect(),
            }
        })
        .collect()
}

/// A settlement's spot (rule D8).
fn legs_spot(records: &AccountRecords, run_id: Uuid, part: &Part) -> Option<Decimal> {
    part.fills.iter().find_map(|share| records.fill(run_id, share.fill).and_then(|fill| fill.spot))
}

/// The margin each opening of the trade needed and had (its order intent), by decision; what it needed is `None` when
/// it was sent without a margin figure (rule Y2).
async fn opening_margins(
    pool: &PgPool,
    run_id: Uuid,
    decisions: &[i64],
) -> Result<HashMap<i64, (Option<Decimal>, Option<Decimal>)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT decision_id, margin_required::text AS required, margin_available::text AS available \
           FROM order_intent \
          WHERE run_id = $1 AND decision_id = ANY($2) AND step = 'open_legs' AND outcome = 'placed'",
    )
    .bind(run_id)
    .bind(decisions)
    .fetch_all(pool)
    .await?;
    let mut margins = HashMap::new();
    for row in rows {
        let margin = (optional_decimal(&row, "required")?, optional_decimal(&row, "available")?);
        margins.insert(row.try_get("decision_id")?, margin);
    }
    Ok(margins)
}

/// 9b E4: the live order behind each live execution, with the broker's order number (its newest) and trade number.
async fn live_orders_of(pool: &PgPool, fill_ids: &[Uuid]) -> Result<LiveOrders, sqlx::Error> {
    if fill_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT f.fill_id, f.trade_number, o.order_id, o.order_type, o.limit_price::text AS limit_price, \
                o.best_price::text AS best_price, o.try_number, o.tries_at_most, \
                (SELECT s.broker_order_id FROM live_order_state s WHERE s.order_id = o.order_id \
                    AND s.broker_order_id IS NOT NULL ORDER BY s.state_id DESC LIMIT 1) AS broker_order_id \
           FROM live_fill f JOIN live_order o ON o.order_id = f.order_id WHERE f.fill_id = ANY($1)",
    )
    .bind(fill_ids)
    .fetch_all(pool)
    .await?;
    let mut orders = HashMap::new();
    for row in rows {
        let (limit_price, best_price) = (optional_decimal(&row, "limit_price")?, optional_decimal(&row, "best_price")?);
        let order = LegOrder {
            order_type: row.try_get("order_type")?,
            limit_price,
            best_price,
            room_percent: room_percent(limit_price, best_price),
            try_number: u32::try_from(row.try_get::<i32, _>("try_number")?).unwrap_or(1),
            tries_at_most: u32::try_from(row.try_get::<i32, _>("tries_at_most")?).unwrap_or(1),
            broker_order_id: row.try_get("broker_order_id")?,
            trade_numbers: Vec::new(),
        };
        orders.insert(row.try_get("fill_id")?, (row.try_get("order_id")?, row.try_get("trade_number")?, order));
    }
    Ok(orders)
}
