//! The records screens (plan p.22; brief ALG-8b; decision 0032): Orders, Trades and Trade history with its roll log,
//! read from what the strategy runs store (part 8a); no table of their own. Since part 9b (decision 0039) they read the
//! paper and the live runs together, each row with the mode it was made in, and take a Mode filter; live rows come only
//! from what the app stored of the broker's answers (rule A5): nothing here calls the broker. Positions is worked out
//! from the runs' cards, which the window already follows. The Event log's decisions and chains (brief ALG-8c C1 to C4;
//! decision 0033) are read from the same rows. Read-only: nothing here sends, changes or cancels an order or changes a
//! run (rule A2; 8a H1). Each read logs its duration at DEBUG (standard 8.4) and nothing to the audit log (reading
//! changes nothing).

pub mod chain;
pub mod fills;
pub mod history;
pub mod orders;
pub mod records;
pub mod rolls;
pub mod words;

use std::sync::Arc;
use std::time::Instant;

use domain::market_time::ist_timestamp;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

pub use chain::{DecisionChain, DecisionsPage, DecisionsQuery};
pub use fills::{FillsSummary, TradeFillRow, TradesPage};
pub use history::{TradeDetail, TradeHistory};
pub use orders::{OrderRow, OrdersPage};
pub use rolls::RollLog;

use crate::accounts::words::ist_date;
use crate::brokers::paper;
use crate::clock::Clock;
use crate::instruments::calendar::Calendar;
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::problem::Problem;
use crate::runs::Runs;

/// Rows a page shows (rule A4; PICK 42).
pub const PAGE_ROWS: i64 = 100;

/// The column a list is sorted by (rule A4; PICK 42): its time by default, newest first. A list sorts by the columns
/// it has and by its time for any other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    /// Sent (Orders), filled (Trades), exit (Trade history), the roll time (roll log).
    #[default]
    Time,
    /// The run's number, then newest first.
    Run,
    /// Orders.
    Latency,
    /// Trades.
    Price,
    /// Trade history.
    Entry,
    Pnl,
    Points,
}

/// Orders and Trades: one IST trading day of one client account (rules C5, D4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayQuery {
    pub account_id: Uuid,
    /// Today (IST) when left out.
    pub day: Option<Date>,
    pub run_id: Option<Uuid>,
    /// Only one decision's rows (rule A6).
    pub decision_id: Option<i64>,
    /// Orders only: `open`, `filled`, `part_filled`, `not_filled`, `cancelled`, `rejected` or `not_found` (9b C3).
    pub status: Option<String>,
    /// The Mode filter (9b rule A2): `paper` or `live`; both when left out.
    pub mode: Option<TradingMode>,
    /// From 0.
    pub page: Option<u32>,
    #[serde(default)]
    pub sort: SortBy,
    /// Oldest (or smallest) first; newest first by default.
    #[serde(default)]
    pub ascending: bool,
}

/// Trade history and the roll log: a date range of one client account (rule E5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQuery {
    pub account_id: Uuid,
    /// The earlier of the paper period's first day and the first live order's day when left out (9b PICK 134).
    pub from: Option<Date>,
    /// Today (IST) when left out.
    pub to: Option<Date>,
    pub run_id: Option<Uuid>,
    /// `long` or `short`.
    pub side: Option<String>,
    /// `profit` or `loss`.
    pub result: Option<String>,
    /// The Mode filter (9b rule A2): `paper` or `live`; both when left out.
    pub mode: Option<TradingMode>,
    pub page: Option<u32>,
    #[serde(default)]
    pub sort: SortBy,
    /// Oldest (or smallest) first; newest first by default.
    #[serde(default)]
    pub ascending: bool,
}

/// `ASC` or `DESC` for a list's SQL.
const fn direction(ascending: bool) -> &'static str {
    if ascending { "ASC" } else { "DESC" }
}

/// The records screens' reads. Cheap to make: it holds handles only.
#[derive(Debug, Clone)]
pub struct Reporting {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    calendar: Arc<Calendar>,
    runs: Runs,
}

impl Reporting {
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>, calendar: Arc<Calendar>, runs: Runs) -> Self {
        Self { pool, clock, calendar, runs }
    }

    /// Orders (rules C1 to C5).
    pub async fn orders(&self, query: &DayQuery) -> Result<OrdersPage, Problem> {
        let started = Instant::now();
        let day = query.day.unwrap_or_else(|| ist_date(self.clock.now()));
        let runs = records::runs_of(&self.runs.published(), query.account_id);
        let page =
            orders::read(&self.pool, query, day, day_bounds(day, day), runs).await.map_err(|e| unreadable(&e))?;
        log_read("orders", started, page.rows.len());
        Ok(page)
    }

    /// Trades (rules D1 to D4).
    pub async fn fills(&self, query: &DayQuery) -> Result<TradesPage, Problem> {
        let started = Instant::now();
        let day = query.day.unwrap_or_else(|| ist_date(self.clock.now()));
        let runs = records::runs_of(&self.runs.published(), query.account_id);
        let page = fills::read(&self.pool, query, day, day_bounds(day, day), runs).await.map_err(|e| unreadable(&e))?;
        log_read("trades", started, page.rows.len());
        Ok(page)
    }

    /// Trade history's finished trades (rules E1 to E5).
    pub async fn trade_history(&self, query: &HistoryQuery) -> Result<TradeHistory, Problem> {
        let started = Instant::now();
        let published = self.runs.published();
        let runs = records::runs_of(&published, query.account_id);
        let period = paper::current_periods(&self.pool).await.map_err(|e| unreadable(&e))?.remove(&query.account_id);
        let first_live = records::first_live(&self.pool, query.account_id, &runs).await.map_err(|e| unreadable(&e))?;
        let (from, to) = self.range(query, period.as_ref(), first_live.as_ref());
        let inputs = history::Inputs {
            runs,
            published: &published,
            period: period.as_ref(),
            first_live,
            calendar: &self.calendar,
            from,
            to,
            bounds: day_bounds(from, to),
        };
        let history = history::read(&self.pool, query, inputs).await.map_err(|e| unreadable(&e))?;
        log_read("trade_history", started, history.rows.len());
        Ok(history)
    }

    /// What made one trade's P&L (rule E6).
    pub async fn trade_detail(&self, account_id: Uuid, run_id: Uuid, number: u32) -> Result<TradeDetail, Problem> {
        let started = Instant::now();
        let runs = records::runs_of(&self.runs.published(), account_id);
        if !runs.iter().any(|run| run.run_id == run_id) {
            return Err(not_found(run_id, number));
        }
        let detail = history::detail(&self.pool, &runs, run_id, number).await.map_err(|e| unreadable(&e))?;
        log_read("trade_detail", started, detail.as_ref().map_or(0, |detail| detail.steps.len()));
        detail.ok_or_else(|| not_found(run_id, number))
    }

    /// The roll log (rule E7).
    pub async fn roll_log(&self, query: &HistoryQuery) -> Result<RollLog, Problem> {
        let started = Instant::now();
        let runs = records::runs_of(&self.runs.published(), query.account_id);
        let period = paper::current_periods(&self.pool).await.map_err(|e| unreadable(&e))?.remove(&query.account_id);
        let first_live = records::first_live(&self.pool, query.account_id, &runs).await.map_err(|e| unreadable(&e))?;
        let (from, to) = self.range(query, period.as_ref(), first_live.as_ref());
        let log =
            rolls::read(&self.pool, query, runs, (from, to), day_bounds(from, to)).await.map_err(|e| unreadable(&e))?;
        log_read("roll_log", started, log.rows.len());
        Ok(log)
    }

    /// The Event log: one IST day's decisions, newest first (brief ALG-8c C1).
    pub async fn decisions(&self, query: &DecisionsQuery) -> Result<DecisionsPage, Problem> {
        let started = Instant::now();
        let day = query.day.unwrap_or_else(|| ist_date(self.clock.now()));
        let page = chain::decisions(&self.pool, query, day, day_bounds(day, day)).await.map_err(|e| unreadable(&e))?;
        log_read("decisions", started, page.rows.len());
        Ok(page)
    }

    /// One decision's whole chain (brief ALG-8c C2 to C4).
    pub async fn chain(&self, decision_id: i64) -> Result<DecisionChain, Problem> {
        let started = Instant::now();
        let chain = chain::chain(&self.pool, decision_id).await.map_err(|e| unreadable(&e))?;
        log_read("chain", started, chain.as_ref().map_or(0, |chain| chain.steps.len()));
        chain.ok_or_else(|| {
            Problem::new(404, "records.decision_not_found", format!("No decision D-{decision_id}."), Uuid::new_v4())
        })
    }

    /// PICK 57 and 9b PICK 134: from the earlier of the paper period's first day and the first live order's day by
    /// default, up to today.
    fn range(
        &self,
        query: &HistoryQuery,
        period: Option<&paper::Period>,
        first_live: Option<&records::FirstLive>,
    ) -> (Date, Date) {
        let today = ist_date(self.clock.now());
        let paper_from = period.map(|period| ist_date(period.started_at));
        let live_from = first_live.map(|first| ist_date(first.at));
        let default_from = match (paper_from, live_from) {
            (Some(paper), Some(live)) => Some(paper.min(live)),
            (paper, live) => paper.or(live),
        };
        let from = query.from.or(default_from).unwrap_or(today);
        let to = query.to.unwrap_or(today).max(from);
        (from, to)
    }
}

/// From the start of `from` to the start of the day after `to`, in IST (addendum C.8).
pub(crate) fn day_bounds(from: Date, to: Date) -> (Timestamp, Timestamp) {
    let end = to.tomorrow().unwrap_or(to);
    (ist_timestamp(from, Time::midnight()), ist_timestamp(end, Time::midnight()))
}

fn log_read(read: &'static str, started: Instant, rows: usize) {
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::debug!(event = "records.read", read, rows, duration_ms, "Records read");
}

fn unreadable(e: &sqlx::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "records.unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the records");
    Problem::new(503, "records.unavailable", format!("Could not read the records: {}.", db::describe(e)), trace_id)
}

fn not_found(run_id: Uuid, number: u32) -> Problem {
    Problem::new(404, "records.trade_not_found", format!("The run {run_id} has no trade {number}."), Uuid::new_v4())
}
