//! Strategy runs (brief ALG-8 part 8a, decision 0031; brief ALG-9 part 9a, decision 0037): one strategy on one
//! instrument for one client account, following its strategy's messages with paper orders that fill at the best bid
//! or ask (Q-16), or, for a run the owner made Live, real orders at the broker on its account's session, with the timed
//! actions (the 09:15 match of a kept message, the 09:16 hedge sale, the roll, the 15:15 hedge buy), the missing-signal
//! watch, max loss, the minute match with the paper ledger and with the broker's positions, and the owner's actions:
//! Pause signals, Modify, Stop & square off, Check positions, Stop new orders, Square off everything and the Live
//! switch.
//!
//! One service task owns every run (standard 5.24): messages, timer ticks, finished preparations, finished steps and
//! the owner's actions are handled one at a time, in the order they arrive (brief ALG-8 edge cases: "each run handles
//! its events one at a time"). The rules themselves are the domain's ([`domain::run::Run`]), which know no paper or
//! live; this module prepares openings (strike, expiry, the broker's margin calculator), sends each step's orders
//! through the route of the run's mode ([`executor::Route`]: the paper ledger, or [`live`] for the broker), keeps the
//! ledger of every run's fills and saves everything. Only a Live run's orders reach the broker's order calls.

pub mod executor;
pub mod fills;
pub mod ledger;
pub mod live;
pub mod opening;
pub mod plan;
pub mod record;
mod service;
pub mod settings;
pub mod store;
pub mod trades;
pub mod view;
pub mod words;

mod broker;
mod cards;
mod owner;
mod timers;

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::decision::RunDecision;
use domain::side::Side;
use jiff::Timestamp;
use rust_decimal::Decimal;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub use broker::{BrokerCheck, BrokerMatchView, BrokerShare, ContractMatch};
pub use cards::{
    LastMatch, LedgerCard, LightView, MoneyView, PositionLine, Published, RunCard, ScheduledAction, SignalView,
    SwitchView,
};
pub use fills::{FillRow, FillsPage};
pub use plan::RunPlan;
pub use settings::{FieldErrors, RunForm};
pub use view::{PositionsCheck, RunDetail};

use crate::accounts::Accounts;
use crate::brokers::paper;
use crate::clock::Clock;
use crate::events::EventBus;
use crate::instruments::calendar::Calendar;
use crate::market_data::MarketData;
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::problem::Problem;

/// How long an owner's action may wait for the service.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the decision worker waits for the runs' decisions on a message. The runs act on it whatever happens; a
/// message they have not answered by then keeps no decision of its own until the next start-up (rule B7).
const MESSAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long shutdown waits for the service (it lets steps under way finish for a few seconds).
const STOP_TIMEOUT: Duration = Duration::from_secs(15);
/// The most event lines a run's detail shows.
const EVENT_LINES: i64 = 300;

/// What the service needs.
#[derive(Debug, Clone)]
pub struct RunsDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub calendar: Arc<Calendar>,
    pub bus: EventBus,
    pub mode: TradingMode,
    pub market_data: MarketData,
    pub accounts: Accounts,
}

/// An accepted message, as the decision worker passes it to the runs (rule B1).
#[derive(Debug, Clone)]
pub struct MessageFacts {
    pub alert_id: Uuid,
    pub decision_id: i64,
    pub trace_id: Uuid,
    pub alert_row_id: Uuid,
    pub side: Side,
    pub side_since: Timestamp,
    pub side_since_price: Decimal,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
    /// When it arrived, for the latency of each decision and order (rule C10).
    pub received: Instant,
}

/// The handle the engine keeps. Cheap to clone; every clone talks to the same service.
#[derive(Debug, Clone)]
pub struct Runs {
    commands: mpsc::Sender<Command>,
    published: watch::Receiver<Published>,
    pool: PgPool,
    /// For the New strategy run panel, worked out outside the service.
    markets: opening::Markets,
}

/// What the decision worker, the screens and the tray ask the service to do.
#[derive(Debug)]
pub(crate) enum Command {
    Message {
        message: MessageFacts,
        reply: oneshot::Sender<Vec<RunDecision>>,
    },
    NewRun {
        form: RunForm,
        trace_id: Uuid,
        reply: oneshot::Sender<Result<Uuid, Problem>>,
    },
    Modify {
        run_id: Uuid,
        form: RunForm,
        trace_id: Uuid,
        reply: Reply,
    },
    Pause {
        run_id: Uuid,
        trace_id: Uuid,
        reply: Reply,
    },
    Resume {
        run_id: Uuid,
        trace_id: Uuid,
        reply: Reply,
    },
    StopRun {
        run_id: Uuid,
        trace_id: Uuid,
        reply: Reply,
    },
    CheckPositions {
        run_id: Uuid,
        broker: Option<broker::BrokerView>,
        reply: oneshot::Sender<Result<PositionsCheck, Problem>>,
    },
    TakePosition {
        run_id: Uuid,
        broker: Option<broker::BrokerView>,
        trace_id: Uuid,
        reply: Reply,
    },
    SquareOffLeftovers {
        run_id: Uuid,
        broker: Option<broker::BrokerView>,
        trace_id: Uuid,
        reply: Reply,
    },
    StopNewOrders {
        hedge_buys_run: bool,
        rolls_run: bool,
        trace_id: Uuid,
        reply: Reply,
    },
    AllowNewOrders {
        trace_id: Uuid,
        reply: Reply,
    },
    SquareOffEverything {
        trace_id: Uuid,
        reply: Reply,
    },
    SetPaperMoney {
        account_id: Uuid,
        money: String,
        trace_id: Uuid,
        reply: Reply,
    },
    NewPeriod {
        account_id: Uuid,
        money: String,
        trace_id: Uuid,
        reply: Reply,
    },
    TurnOnLive {
        typed: String,
        trace_id: Uuid,
        reply: Reply,
    },
    TurnOffLive {
        trace_id: Uuid,
        reply: Reply,
    },
    Stop {
        reply: oneshot::Sender<()>,
    },
}

pub(crate) type Reply = oneshot::Sender<Result<(), Problem>>;

impl Runs {
    /// Starts the service: reads every run, matches each run's saved record with the paper ledger before any message
    /// is acted on (rule G1), and takes the missed close snapshots (rule E4). Fails only when the database cannot be
    /// read.
    pub async fn start(deps: RunsDeps) -> Result<(Self, JoinHandle<()>), sqlx::Error> {
        let (commands, receiver) = mpsc::channel(64);
        let pool = deps.pool.clone();
        let markets = opening::Markets {
            market_data: deps.market_data.clone(),
            accounts: deps.accounts.clone(),
            calendar: Arc::clone(&deps.calendar),
            clock: Arc::clone(&deps.clock),
        };
        let (service, published) = service::Service::start(deps, receiver).await?;
        let task = tokio::spawn(service.run());
        Ok((Self { commands, published, pool, markets }, task))
    }

    /// The runs as last published (every second, and after every change).
    pub fn published(&self) -> Published {
        self.published.borrow().clone()
    }

    /// Changes of the published state.
    pub fn watch(&self) -> watch::Receiver<Published> {
        self.published.clone()
    }

    /// Each run's decision on an accepted message (rule B1); empty when the message reaches no run that is not
    /// stopped. `None` when the service did not answer: the message then waits without a decision (rule B7).
    pub async fn decide(&self, message: MessageFacts) -> Option<Vec<RunDecision>> {
        let (reply, answer) = oneshot::channel();
        self.commands.send(Command::Message { message, reply }).await.ok()?;
        tokio::time::timeout(MESSAGE_TIMEOUT, answer).await.ok()?.ok()
    }

    /// The New strategy run panel for the form as it stands: what the run will do and what it waits for. Reads only;
    /// may ask the broker's margin calculator (3 seconds at most).
    pub async fn plan(&self, form: &RunForm) -> Result<RunPlan, Problem> {
        plan::work_out(&self.pool, &self.markets, &self.published(), form).await
    }

    /// "Start run" (rules A1 to A13): the new run's id, or the problem (field errors in its detail).
    pub async fn start_run(&self, form: RunForm) -> Result<Uuid, Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(Command::NewRun { form, trace_id, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// "Save" in Modify (rule F2): squares the run off, saves the settings and starts it again.
    pub async fn modify(&self, run_id: Uuid, form: RunForm) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::Modify { run_id, form, trace_id, reply }).await
    }

    /// "Pause signals" (rule F1).
    pub async fn pause(&self, run_id: Uuid) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::Pause { run_id, trace_id, reply }).await
    }

    /// "Resume" (rule F1).
    pub async fn resume(&self, run_id: Uuid) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::Resume { run_id, trace_id, reply }).await
    }

    /// "Stop & square off" (rule F3).
    pub async fn stop_run(&self, run_id: Uuid) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::StopRun { run_id, trace_id, reply }).await
    }

    /// "Check positions" (rule F4): what the paper ledger holds for the run, and whether it can be taken as the record;
    /// for a live run, beside what the broker holds for it, read first (brief ALG-9 E5).
    pub async fn check_positions(&self, run_id: Uuid) -> Result<PositionsCheck, Problem> {
        let trace_id = Uuid::new_v4();
        let broker = self.broker_view(run_id, trace_id).await?;
        let (reply, answer) = oneshot::channel();
        self.send(Command::CheckPositions { run_id, broker, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// Check positions: "Take it as the run's record" (rule F4; a live run takes the broker's, E5).
    pub async fn take_position(&self, run_id: Uuid) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let broker = self.broker_view(run_id, trace_id).await?;
        let (reply, answer) = oneshot::channel();
        self.send(Command::TakePosition { run_id, broker, trace_id, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// Check positions: "Square off what the ledger holds" (rule F4; a live run what the broker holds for it, E5).
    pub async fn square_off_leftovers(&self, run_id: Uuid) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let broker = self.broker_view(run_id, trace_id).await?;
        let (reply, answer) = oneshot::channel();
        self.send(Command::SquareOffLeftovers { run_id, broker, trace_id, reply }, trace_id).await?;
        wait(answer, trace_id).await
    }

    /// "Turn on live trading" (brief ALG-9 A1): only with LIVE typed.
    pub async fn turn_on_live(&self, typed: String) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::TurnOnLive { typed, trace_id, reply }).await
    }

    /// "Turn off live trading" (A3): refused while a run is Live.
    pub async fn turn_off_live(&self) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::TurnOffLive { trace_id, reply }).await
    }

    /// E5: a live run's client account positions at the broker, read before Check positions or its actions (at most
    /// once a second, the client's pacing); `None` for a paper run, or a run the service does not know (it answers).
    async fn broker_view(&self, run_id: Uuid, trace_id: Uuid) -> Result<Option<broker::BrokerView>, Problem> {
        let Some(card) = self.published().runs.into_iter().find(|card| card.run_id == run_id) else {
            return Ok(None);
        };
        if card.mode != TradingMode::Live.as_str() {
            return Ok(None);
        }
        let access = self.markets.accounts.watch().borrow().sessions.get(&card.account_id).cloned();
        let Some(access) = access else {
            return Err(Problem::new(
                409,
                "runs.broker_not_logged_in",
                format!("Log {} in first: Check positions reads its positions at the broker.", card.account_name),
                trace_id,
            ));
        };
        let read_at = self.markets.clock.now();
        let (positions, skipped) = access.client.positions(&access.api).await.map_err(|error| {
            tracing::warn!(event = "match.broker.not_read", mode = "live", run_id = %run_id, error = %error, trace_id = %trace_id.simple(), "The broker's positions could not be read for Check positions");
            Problem::new(
                503,
                "runs.broker_unreadable",
                format!("{}’s positions could not be read at the broker ({error}). Try again in a moment.", card.account_name),
                trace_id,
            )
        })?;
        if skipped > 0 {
            tracing::warn!(event = "match.broker.rows_skipped", mode = "live", run_id = %run_id, skipped, "Some of the broker's position rows could not be read");
        }
        Ok(Some(broker::BrokerView { read_at, positions }))
    }

    /// "Stop new orders" (rule F5), with the owner's choice for the hedge buys and the rolls.
    pub async fn stop_new_orders(&self, hedge_buys_run: bool, rolls_run: bool) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::StopNewOrders { hedge_buys_run, rolls_run, trace_id, reply }).await
    }

    /// "Allow new orders" (rule F5).
    pub async fn allow_new_orders(&self) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::AllowNewOrders { trace_id, reply }).await
    }

    /// "Square off everything" (rule F6), only while new orders are stopped.
    pub async fn square_off_everything(&self) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::SquareOffEverything { trace_id, reply }).await
    }

    /// "Set paper money" for an account without a paper ledger yet (rule E9).
    pub async fn set_paper_money(&self, account_id: Uuid, money: String) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::SetPaperMoney { account_id, money, trace_id, reply }).await
    }

    /// "Start a new paper period" (rule E9), only while nothing is open on the account's paper ledger.
    pub async fn new_period(&self, account_id: Uuid, money: String) -> Result<(), Problem> {
        self.ask(|trace_id, reply| Command::NewPeriod { account_id, money, trace_id, reply }).await
    }

    /// The Paper trading screen's simulated fills of the account's paper period in use, newest first (rule E7).
    pub async fn fills(&self, account_id: Uuid) -> Result<FillsPage, Problem> {
        let periods = paper::current_periods(&self.pool).await.map_err(|e| unreadable(&e))?;
        let Some(period) = periods.get(&account_id) else {
            return Ok(FillsPage { account_id, period: None, rows: Vec::new(), more: false });
        };
        let newest = paper::newest_fills(&self.pool, period.period_id, fills::FILL_LIMIT + 1)
            .await
            .map_err(|e| unreadable(&e))?;
        Ok(fills::page(account_id, Some(period.number), &newest, &self.published()))
    }

    /// One run with its event log, for Running strategies.
    pub async fn detail(&self, run_id: Uuid) -> Result<RunDetail, Problem> {
        let card =
            self.published().runs.into_iter().find(|card| card.run_id == run_id).ok_or_else(|| not_found(run_id))?;
        let events = store::read_events(&self.pool, run_id, EVENT_LINES).await.map_err(|e| unreadable(&e))?;
        // Brief ALG-9 G1: its live orders (also from before a Modify to Paper), each with the broker's order number,
        // among its events.
        let orders = store::read_live_order_lines(&self.pool, run_id, EVENT_LINES).await.map_err(|e| unreadable(&e))?;
        Ok(view::detail(card, &events, &orders, EVENT_LINES))
    }

    /// Stops the service (standard 9.8): no new work; steps under way get a few seconds to finish; every record is
    /// saved. Calling it again does nothing.
    pub async fn stop(&self) {
        let (reply, answer) = oneshot::channel();
        if self.commands.send(Command::Stop { reply }).await.is_ok() {
            let _ = tokio::time::timeout(STOP_TIMEOUT, answer).await;
        }
    }

    async fn send(&self, command: Command, trace_id: Uuid) -> Result<(), Problem> {
        self.commands.send(command).await.map_err(|_| unavailable(trace_id))
    }

    async fn ask(&self, command: impl FnOnce(Uuid, Reply) -> Command) -> Result<(), Problem> {
        let trace_id = Uuid::new_v4();
        let (reply, answer) = oneshot::channel();
        self.send(command(trace_id, reply), trace_id).await?;
        wait(answer, trace_id).await
    }
}

/// Rule J1: refuses a change to `what` (an instrument, a strategy, an alert row or a client account) while a run
/// that is not stopped uses it; the refusal names the runs.
pub async fn refuse_if_used(pool: &PgPool, using: store::Using<'_>, what: &str, trace_id: Uuid) -> Result<(), Problem> {
    let labels = store::runs_using(pool, using).await.map_err(|e| {
        tracing::warn!(event = "run.records_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not check which runs use it");
        let detail = format!("Could not check which strategy runs use {what}: {}. Nothing was changed.", db::describe(&e));
        Problem::new(503, "runs.records_unavailable", detail, trace_id)
    })?;
    let Some((last, others)) = labels.split_last() else {
        return Ok(());
    };
    let detail = if others.is_empty() {
        format!("{what} is used by the strategy run {last}. Stop that run on Running strategies first.")
    } else {
        format!(
            "{what} is used by the strategy runs {} and {last}. Stop those runs on Running strategies first.",
            others.join(", ")
        )
    };
    Err(Problem::new(409, "runs.in_use", detail, trace_id))
}

async fn wait<T>(answer: oneshot::Receiver<Result<T, Problem>>, trace_id: Uuid) -> Result<T, Problem> {
    match tokio::time::timeout(COMMAND_TIMEOUT, answer).await {
        Ok(Ok(result)) => result,
        _ => Err(unavailable(trace_id)),
    }
}

fn unavailable(trace_id: Uuid) -> Problem {
    Problem::new(503, "runs.unavailable", "The strategy runs are busy or stopping. Try again in a moment.", trace_id)
}

fn not_found(run_id: Uuid) -> Problem {
    Problem::new(404, "runs.not_found", format!("There is no strategy run {run_id}."), Uuid::new_v4())
}

fn unreadable(e: &sqlx::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "run.records_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not read the run's records");
    Problem::new(
        503,
        "runs.records_unavailable",
        format!("Could not read the run’s records: {}.", db::describe(e)),
        trace_id,
    )
}
