//! The runs service: one task that owns every strategy run (standard 5.24). It decides each run's answer to a message,
//! prepares openings, sends each step's orders through the executor on the run's route (the paper ledger, or the broker
//! for a live run, brief ALG-9 B6), applies what the route reports back, and saves every change with its event (rule
//! G3; addendum D.1). Timers live in `timers.rs`, the match with the broker in `broker.rs`, the owner's actions in
//! `owner.rs`, what the screens read in `cards.rs`.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::decision::{RunDecision, RunNoAction, Wait};
use domain::expiry::has_stopped_trading;
use domain::instruments::InstrumentKey;
use domain::market_time::MarketMoment;
use domain::orders::{Leg, OptionType, OrderSide, bought_leg, legs_to_close, legs_to_open, plan_orders, split_lots};
use domain::paper::{MarginCheck, check_margin};
use domain::run::{
    Legs, MarginRefusal, NotPlacedReason, Operation, RunEvent, RunStatus, Step, StepFailure, Transition,
};
use domain::side::{Direction, Side};
use domain::start::side_begun_at;
use domain::trades::RunTrades;
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;
use uuid::Uuid;

use super::cards::{LastMatch, Published};
use super::executor::{self, Paper, PlannedOrder, Route, StepJob, StepReport};
use super::ledger::{self, Ledger};
use super::live::Live;
use super::opening::{self, IntentDraft, MarginNeeded, Markets, Opening, OpeningKind, OpeningRequest};
use super::record::{Contract, Extras, HeldHedge, HeldLegs, KeptMessage, LastMessage, OpenTrade, Prepared, RunRecord};
use super::settings::RunSettings;
use super::store::{self, DecisionRow, EventRow, IntentRow, RecordRow, Snapshots, Switch};
use super::trades;
use super::words;
use super::{Command, MessageFacts, RunsDeps};
use crate::accounts::words::rupees;
use crate::audit::{self, AuditEntry};
use crate::brokers::paper::{self, Period, Purpose};
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::events::{EngineEvent, NoticeLink};
use crate::instruments::daily::DayList;
use crate::market_data::LightLevel;
use crate::market_data::status::Connection;
use crate::platform::config::TradingMode;

/// I6 (PICK 34): each reason alerts once per run in this long.
const NOTICE_GAP: jiff::SignedDuration = jiff::SignedDuration::from_mins(10);
/// How long a stop waits for steps under way to finish.
const STEP_DRAIN: Duration = Duration::from_secs(8);
/// How long reading a message's decision again for the screens may take (standard 9.4).
const DECISION_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// One run as the service holds it.
#[derive(Debug)]
pub(super) struct Entry {
    pub settings: RunSettings,
    pub record: RunRecord,
    pub revision: i64,
    /// The record could not be saved; it is saved again at the next tick.
    pub dirty: bool,
    pub preparing: Option<Preparing>,
    /// An executor task is sending the current step's orders.
    pub stepping: bool,
    /// When the message or timer that started the operation under way came, for the orders' latency (rule C10).
    pub op_started: Option<Instant>,
    /// When each reason last alerted (rule I6).
    pub notices: HashMap<&'static str, Timestamp>,
    /// The watch said late (rule D5).
    pub late: bool,
    /// Its open P&L is unknown (rule E6); alerted once when it turns unknown.
    pub pnl_unknown: bool,
    /// Why the step that just failed failed, in the broker's words, for its alert (brief ALG-9 C7).
    pub failure_words: Option<String>,
    /// The trading day whose expiring contracts are done with (rule D8, brief ALG-24 N6).
    pub expiry_done_on: Option<jiff::civil::Date>,
    /// Since when lines that expired today wait for the spot price they are settled at (rule D8).
    pub settlement_waits_since: Option<Timestamp>,
}

impl Entry {
    pub fn run_id(&self) -> Uuid {
        self.settings.run_id
    }

    pub fn extras(&self) -> &Extras {
        &self.record.extras
    }

    pub fn is_busy(&self) -> bool {
        self.preparing.is_some() || self.record.run.operation().is_some()
    }
}

/// An opening being prepared (rule C4, C5): the expiry and the strike from live prices, and the broker's margin
/// calculator. The run's state does not change until it ends.
#[derive(Debug)]
pub(super) struct Preparing {
    pub id: u64,
    pub trigger: Trigger,
    pub kind: OpeningKind,
    pub decision_id: i64,
    pub trace_id: Uuid,
    pub since: Timestamp,
    abort: AbortHandle,
}

/// What the margin check says of a prepared opening (rules C6, Y1, Y2).
enum MarginVerdict {
    Enough {
        required: Decimal,
        available: Decimal,
    },
    Short {
        required: Decimal,
        available: Decimal,
        freed: Decimal,
        missing: Decimal,
    },
    /// No check could be made, and why: the opening goes ahead without it (decision 0047).
    NotKnown(String),
    /// The money available is not known: nothing is placed (rule E6).
    NoMoney(String),
}

/// What asked for the opening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Trigger {
    /// A message (or a kept one at 09:15) whose side opens a position.
    Message {
        side: Side,
        alert_id: Option<Uuid>,
    },
    RollTime,
    HedgeBuyTime,
    /// The hedge buy step that follows filled legs after the buy time (rule E4): already part of the run's work.
    MidOperation,
}

/// A finished task.
#[derive(Debug)]
pub(super) enum Done {
    Prepared {
        run_id: Uuid,
        id: u64,
        opening: Box<Opening>,
    },
    Step {
        report: StepReport,
    },
    /// A client account's net positions read from the broker for the match (brief ALG-9 E1, E2).
    Broker(Box<super::broker::PositionsRead>),
}

/// Work that follows a change, handled after it in the same turn of the loop.
#[derive(Debug)]
pub(super) enum FollowUp {
    Dispatch {
        run_id: Uuid,
        step: Step,
    },
    /// The step failed before any of its orders went out; it alerts (rule I6). Skipped if the run has moved on.
    Fail {
        run_id: Uuid,
        step: Step,
        failure: StepFailure,
        detail: String,
    },
    /// A hedge buy that was still being prepared when an action or a stop came first: nothing was sent, so it is
    /// dropped without an alert of its own. Skipped if the run has moved on.
    Drop {
        run_id: Uuid,
        step: Step,
        detail: String,
    },
    Restart {
        run_id: Uuid,
    },
}

/// Why a change happened: its decision number, trace id and details for the event.
#[derive(Debug, Clone)]
pub(super) struct Why {
    pub decision_id: Option<i64>,
    pub trace_id: Uuid,
    pub details: Value,
}

impl Why {
    pub fn new(decision_id: Option<i64>, trace_id: Uuid) -> Self {
        Self { decision_id, trace_id, details: json!({}) }
    }

    pub fn with(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
}

/// Market Data as the runs read it at each turn.
#[derive(Debug, Clone)]
pub(super) struct MarketNow {
    pub list: Option<Arc<DayList>>,
    pub connected: bool,
    /// The Data light is red: open P&L is unknown (rule E6).
    pub data_down: bool,
}

pub(super) struct Service {
    pub deps: RunsDeps,
    commands: mpsc::Receiver<Command>,
    pub(super) done_tx: mpsc::UnboundedSender<Done>,
    done_rx: mpsc::UnboundedReceiver<Done>,
    pub runs: Vec<Entry>,
    /// Each account's paper period in use (rule E9).
    pub periods: HashMap<Uuid, Period>,
    pub ledger: Ledger,
    /// Each run's fills grouped into trades (brief ALG-8b E1, E2), kept with the ledger: the run card's open trade
    /// counts only its own units (F1).
    pub trades: HashMap<Uuid, RunTrades>,
    pub switch: Switch,
    pub snapshots: HashMap<Uuid, Snapshots>,
    /// The day `snapshots` was read for: "last close" means the newest snapshot before it.
    pub snapshots_day: jiff::civil::Date,
    pub followups: VecDeque<FollowUp>,
    published: watch::Sender<Published>,
    pub markets: Markets,
    paper: Paper,
    /// The live order route (brief ALG-9 C1 to C13), shared by every live step.
    pub live: Live,
    /// Whether live trading is on (brief ALG-9 A1).
    pub live_switch: store::LiveSwitch,
    /// The match of each client account's live runs with the broker (brief ALG-9 E1 to E6).
    pub broker: super::broker::BrokerMatches,
    next_preparation: u64,
    pub market: MarketNow,
    /// The minute whose match is done (rule G2).
    pub matched_minute: Option<Timestamp>,
    /// The last match of the runs' records with the ledger, at start-up or a minute (Positions' "Last match").
    pub last_match: Option<LastMatch>,
    held_sent: Option<(BTreeSet<InstrumentRef>, u32)>,
    /// Something changed that the screens show: an event goes to the window.
    pub changed: bool,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service").field("runs", &self.runs.len()).finish_non_exhaustive()
    }
}

impl Service {
    /// Reads every run and the ledger, and matches each run's record with the ledger before any message (rule G1).
    pub async fn start(
        deps: RunsDeps,
        commands: mpsc::Receiver<Command>,
    ) -> Result<(Self, watch::Receiver<Published>), sqlx::Error> {
        let (done_tx, done_rx) = mpsc::unbounded_channel();
        let (published, receiver) = watch::channel(Published::default());
        let markets = Markets {
            market_data: deps.market_data.clone(),
            accounts: deps.accounts.clone(),
            calendar: Arc::clone(&deps.calendar),
            clock: Arc::clone(&deps.clock),
        };
        let paper = Paper {
            pool: deps.pool.clone(),
            clock: Arc::clone(&deps.clock),
            prices: deps.market_data.shared_prices(),
            bus: deps.bus.clone(),
        };
        let live = Live::new(
            deps.pool.clone(),
            Arc::clone(&deps.clock),
            deps.market_data.shared_prices(),
            deps.bus.clone(),
            deps.accounts.clone(),
        );
        let mut service = Self {
            market: MarketNow { list: None, connected: false, data_down: true },
            deps,
            commands,
            done_tx,
            done_rx,
            runs: Vec::new(),
            periods: HashMap::new(),
            ledger: Ledger::default(),
            trades: HashMap::new(),
            switch: Switch::default(),
            snapshots: HashMap::new(),
            snapshots_day: jiff::civil::Date::default(),
            followups: VecDeque::new(),
            published,
            markets,
            paper,
            live,
            live_switch: store::LiveSwitch::default(),
            broker: super::broker::BrokerMatches::default(),
            next_preparation: 0,
            matched_minute: None,
            last_match: None,
            held_sent: None,
            changed: true,
        };
        service.load().await?;
        service.refresh_market();
        service.start_up_match().await;
        service.start_up_snapshots().await;
        service.publish();
        Ok((service, receiver))
    }

    async fn load(&mut self) -> Result<(), sqlx::Error> {
        let pool = self.deps.pool.clone();
        match store::mark_unsent_at_start_up(&pool, self.now()).await {
            Ok(0) => {}
            Ok(written) => {
                tracing::warn!(
                    event = "order.intent_unsent",
                    decisions = written,
                    "Decisions to trade that sent nothing before the app stopped, recorded as not placed"
                );
            }
            // Only the Result shown for those messages depends on it: the runs start without it.
            Err(e) => {
                tracing::warn!(event = "order.intent_unsent_not_written", error = %e, "Could not record the decisions that sent nothing before the app stopped")
            }
        }
        match store::cancel_orders_out_at_start_up(&pool, self.now()).await {
            Ok(0) => {}
            Ok(cancelled) => {
                tracing::warn!(
                    event = "order.cancelled_at_start_up",
                    orders = cancelled,
                    "Paper orders out when the app stopped, cancelled"
                );
            }
            // The runs that sent them need attention whether or not this is written (rule G1).
            Err(e) => {
                tracing::warn!(event = "order.cancel_at_start_up_not_written", error = %e, "Could not cancel the paper orders out when the app stopped")
            }
        }
        self.switch = store::read_switch(&pool).await?;
        self.live_switch = store::read_live_switch(&pool).await?;
        self.periods = paper::current_periods(&pool).await?;
        let today = self.moment().date;
        self.snapshots = store::snapshots(&pool, today).await?;
        self.snapshots_day = today;
        let now = self.now();
        for (settings, saved) in store::load_runs(&pool).await? {
            let (record, revision) = match saved.map(|saved| (RunRecord::from_json(saved.state), saved.revision)) {
                Some((Ok(record), revision)) => (record, revision),
                Some((Err(why), revision)) => {
                    tracing::error!(event = "run.record_unreadable", run_id = %settings.run_id, reason = %why, "A run's saved record cannot be read");
                    let run = domain::run::Run::new().on_cannot_tell(domain::run::Attention::RecordNotMatched).run;
                    (RunRecord { run, extras: Extras::default() }, revision)
                }
                None => (RunRecord { run: domain::run::Run::new(), extras: Extras::default() }, 0),
            };
            let mut entry = Entry {
                settings,
                record,
                revision,
                dirty: false,
                preparing: None,
                stepping: false,
                op_started: None,
                notices: HashMap::new(),
                late: false,
                pnl_unknown: false,
                failure_words: None,
                expiry_done_on: None,
                settlement_waits_since: None,
            };
            // PICK 16: after a restart the watch counts from the start-up.
            entry.record.extras.watching_since = Some(now);
            self.runs.push(entry);
        }
        let run_ids: Vec<Uuid> = self.runs.iter().map(Entry::run_id).collect();
        let fills = trades::read_all_fills(&pool, &run_ids).await?;
        self.ledger = Ledger::from_fills(&fills);
        let roles = trades::read_all_roles(&pool, &run_ids).await?;
        let marks = trades::read_marks(&pool, &run_ids).await?;
        self.trades = trades::replay(&fills, &roles, &marks).trades;
        tracing::info!(event = "run.loaded", runs = self.runs.len(), fills = fills.len(), "Strategy runs read");
        Ok(())
    }

    pub async fn run(mut self) {
        let mut next_tick = second_after(self.now());
        loop {
            let clock = Arc::clone(&self.deps.clock);
            tokio::select! {
                command = self.commands.recv() => {
                    self.refresh_market();
                    match command {
                        Some(Command::Stop { reply }) => {
                            self.stop().await;
                            let _ = reply.send(());
                            break;
                        }
                        Some(command) => self.handle(command).await,
                        None => break,
                    }
                }
                Some(done) = self.done_rx.recv() => {
                    self.refresh_market();
                    self.on_done(done).await;
                }
                () = clock.sleep_until(next_tick) => {
                    self.refresh_market();
                    let moment = self.moment();
                    self.on_tick(&moment).await;
                    next_tick = next_tick_after(moment.at, self.now());
                }
            }
            self.drain().await;
            self.publish();
        }
        tracing::info!(event = "run.service_stopped", "Strategy runs stopped");
    }

    pub fn now(&self) -> Timestamp {
        self.deps.clock.now()
    }

    pub fn moment(&self) -> MarketMoment {
        self.deps.calendar.trading.moment(self.now())
    }

    pub fn index_of(&self, run_id: Uuid) -> Option<usize> {
        self.runs.iter().position(|entry| entry.run_id() == run_id)
    }

    pub fn refresh_market(&mut self) {
        let published = self.deps.market_data.published();
        self.market = MarketNow {
            list: published.list.clone(),
            connected: matches!(published.status.connection, Connection::Connected { .. }),
            data_down: published.status.light.level == LightLevel::Error,
        };
    }

    /// What a run waits for before it sends any order (rule A11), on a trading day.
    pub fn waits_for(&self, settings: &RunSettings, moment: &MarketMoment) -> Option<Wait> {
        if !self.market.connected {
            return Some(Wait::MarketData);
        }
        let list_is_today = self.market.list.as_ref().is_some_and(|list| list.trading_day == moment.date);
        if moment.is_trading_day && !list_is_today {
            return Some(Wait::InstrumentList);
        }
        if !self.deps.accounts.watch().borrow().sessions.contains_key(&settings.account_id) {
            return Some(Wait::BrokerLogin);
        }
        if settings.mode.is_live() {
            // Brief ALG-9 E1: a live run acts once its account's start-up match with the broker is done.
            return (!self.broker.started(settings.account_id)).then_some(Wait::BrokerMatch);
        }
        if !self.periods.contains_key(&settings.account_id) {
            return Some(Wait::PaperMoney);
        }
        None
    }

    async fn handle(&mut self, command: Command) {
        match command {
            Command::Message { message, reply } => {
                let decisions = self.on_message(&message).await;
                let _ = reply.send(decisions);
            }
            Command::Stop { reply } => {
                let _ = reply.send(());
            }
            other => self.handle_owner(other).await,
        }
    }

    /// Rule B1: every run of the message's strategy on its instrument that is not stopped decides on its own.
    async fn on_message(&mut self, message: &MessageFacts) -> Vec<RunDecision> {
        let indexes: Vec<usize> = self
            .runs
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.settings.alert_row_id == message.alert_row_id
                    && !matches!(entry.record.run.status(), RunStatus::Stopped(_))
            })
            .map(|(index, _)| index)
            .collect();
        let mut decisions = Vec::with_capacity(indexes.len());
        for index in indexes {
            let decision = self.decide_message(index, message).await;
            decisions.push(decision);
        }
        decisions
    }

    async fn decide_message(&mut self, index: usize, message: &MessageFacts) -> RunDecision {
        let now = self.now();
        let moment = self.moment();
        let entry = &mut self.runs[index];
        let extras = &mut entry.record.extras;
        let kept_before = extras.kept_message.clone();
        extras.last_message = Some(LastMessage {
            side: message.side.as_str().to_owned(),
            side_since: message.side_since,
            side_since_price: message.side_since_price,
            candle_time: message.candle_time,
            received_at: message.received_at,
            decision_id: message.decision_id,
        });
        // I3: the red light of a change not made lasts until the next message.
        extras.not_placed_at = None;
        entry.late = false;
        let pending = Trigger::Message { side: message.side, alert_id: Some(message.alert_id) };
        let decision = self
            .decide_side(index, &pending, &moment, message.decision_id, message.trace_id, Some(message.received))
            .await;
        let kept = KeptMessage {
            side: message.side.as_str().to_owned(),
            decision_id: message.decision_id,
            alert_id: message.alert_id,
            received_at: message.received_at,
        };
        let decision = match decision {
            RunDecision::NoAction(RunNoAction::MarketClosed) => {
                self.runs[index].record.extras.kept_message = Some(kept);
                decision
            }
            // Brief ALG-24 N9: no other message comes after the last candle's, so one that cannot act now is kept too,
            // and recorded like one that came later. Why it could not act stands in the run's event log.
            RunDecision::NoAction(RunNoAction::Waiting(_) | RunNoAction::OrdersPending) if !moment.is_spot_open() => {
                self.keep_last_message(index, kept, message.trace_id).await;
                RunDecision::NoAction(RunNoAction::MarketClosed)
            }
            RunDecision::NoAction(RunNoAction::OrdersPending) => decision,
            _ => {
                self.runs[index].record.extras.kept_message = None;
                decision
            }
        };
        if self.runs[index].extras().kept_message != kept_before {
            // The record was saved with the message's event, before this changed: a restart before 09:15 needs it too.
            self.save(index, None, false, None).await;
        }
        let entry = &self.runs[index];
        let latency_us = i64::try_from(message.received.elapsed().as_micros()).unwrap_or(i64::MAX);
        let row = DecisionRow {
            decision_id: message.decision_id,
            run_id: entry.run_id(),
            trigger: "message",
            alert_id: Some(message.alert_id),
            held: entry.record.run.state().as_str(),
            asked: message.side.as_str().to_owned(),
            action: decision.action(),
            reason: decision.reason(),
            decided_at: now,
            latency_us: Some(latency_us),
            mode: entry.settings.mode,
            trace_id: message.trace_id,
        };
        tracing::info!(
            event = "run.decided",
            run_id = %row.run_id,
            run_number = entry.settings.run_number,
            decision_id = row.decision_id,
            action = row.action,
            reason = row.reason,
            latency_us,
            "Run decided on the message"
        );
        self.write_decision(&row).await;
        decision
    }

    /// The last candle's message could not be traded when it came (brief ALG-24 N9): it is kept for 09:15 like one that
    /// came with the market closed, and the event log says so.
    async fn keep_last_message(&mut self, index: usize, kept: KeptMessage, trace_id: Uuid) {
        let why = Why::new(Some(kept.decision_id), trace_id);
        self.runs[index].record.extras.kept_message = Some(kept);
        self.note(index, "run.message_kept", Some("last_message"), why).await;
    }

    /// A side from a message (or a kept one): the domain's answer, after the start setting (rule A6), the waits (rule
    /// A11) and, for an opening, its preparation (rule C5). Returns the run's decision.
    pub async fn decide_side(
        &mut self,
        index: usize,
        trigger: &Trigger,
        moment: &MarketMoment,
        decision_id: i64,
        trace_id: Uuid,
        received: Option<Instant>,
    ) -> RunDecision {
        let Trigger::Message { side, .. } = trigger else {
            return RunDecision::NoAction(RunNoAction::OrdersPending);
        };
        let side = *side;
        let why = Why::new(Some(decision_id), trace_id).with(json!({ "side": side.as_str() }));
        if self.runs[index].preparing.is_some() {
            // The opening under way counts as orders out (rule B3).
            self.note(index, "run.message_ignored", Some("orders_pending"), why).await;
            return RunDecision::NoAction(RunNoAction::OrdersPending);
        }
        let gate = self.switch.gate;
        let entry = &self.runs[index];
        let t = entry.record.run.on_signal(side, moment, gate);
        let Some(decision) = RunDecision::of_signal(t.event) else {
            return RunDecision::NoAction(RunNoAction::OrdersPending);
        };
        if t.start.is_none() {
            if matches!(entry.record.run.status(), RunStatus::Following) && t.event == RunEvent::SideAlreadyHeld {
                // A message the run follows lets a roll or hedge buy that was not placed try again (PICK 40).
                let extras = &mut self.runs[index].record.extras;
                extras.roll_waits_for_message = false;
                extras.hedge_buy_waits_for_message = false;
            }
            self.apply(index, t, why).await;
            return decision;
        }
        // Rule A6 (PICK 3): with the start setting Off, a side that began before the run started is not entered.
        let gate_open = match &self.runs[index].record.last_message_since(entry_candle(&self.runs[index])) {
            Some(begun) => self.runs[index].record.extras.start_gate().admits(*begun),
            None => true,
        };
        if !gate_open {
            self.note(index, "run.side_began_before_start", Some("side_began_before_start"), why).await;
            return RunDecision::NoAction(RunNoAction::SideBeganBeforeStart);
        }
        self.runs[index].record.extras.waits_for_side_begun_from = None;
        let extras = &mut self.runs[index].record.extras;
        extras.roll_waits_for_message = false;
        extras.hedge_buy_waits_for_message = false;
        if let Some(wait) = self.waits_for(&self.runs[index].settings, moment) {
            self.note(index, "run.waiting", Some(wait.as_str()), why).await;
            return RunDecision::NoAction(RunNoAction::Waiting(wait));
        }
        match opening_of(&t) {
            Some(kind) => {
                self.runs[index].op_started = Some(received.unwrap_or_else(Instant::now));
                self.start_preparation(index, trigger.clone(), kind, moment.at, decision_id, trace_id).await;
            }
            None => {
                self.runs[index].op_started = Some(received.unwrap_or_else(Instant::now));
                self.apply(index, t, why).await;
            }
        }
        decision
    }

    /// Starts preparing an opening asked for at `since` (rule C5): nothing changes in the run until it ends.
    pub async fn start_preparation(
        &mut self,
        index: usize,
        trigger: Trigger,
        kind: OpeningKind,
        since: Timestamp,
        decision_id: i64,
        trace_id: Uuid,
    ) {
        let entry = &self.runs[index];
        let request = OpeningRequest {
            kind,
            instrument: entry.settings.instrument.clone(),
            account_id: entry.settings.account_id,
            lots: entry.settings.lots,
            hedge_distance: entry.settings.hedge.distance_percent,
            live: entry.settings.mode.is_live(),
        };
        self.next_preparation += 1;
        let id = self.next_preparation;
        let run_id = entry.run_id();
        let markets = self.markets.clone();
        let done = self.done_tx.clone();
        let task = tokio::spawn(async move {
            let opening = opening::prepare(&markets, &request).await;
            let _ = done.send(Done::Prepared { run_id, id, opening: Box::new(opening) });
        });
        tracing::info!(
            event = "prices.waiting",
            run_id = %run_id,
            decision_id,
            "Choosing the strike from live prices and asking the broker's margin calculator"
        );
        self.runs[index].preparing =
            Some(Preparing { id, trigger, kind, decision_id, trace_id, since, abort: task.abort_handle() });
        self.changed = true;
    }

    /// Drops an opening being prepared (an owner's action, max loss or missing signals came first). Nothing was sent.
    pub async fn cancel_preparation(&mut self, index: usize, reason: &'static str) -> Option<Trigger> {
        let preparing = self.runs[index].preparing.take()?;
        preparing.abort.abort();
        let why = Why::new(Some(preparing.decision_id), preparing.trace_id);
        self.note(index, "run.preparation_dropped", Some(reason), why).await;
        if preparing.trigger == Trigger::MidOperation
            && let Some(step) = self.runs[index].record.run.current_step()
        {
            let detail = format!("the hedge was not bought: {}", reason.replace('_', " "));
            self.followups.push_back(FollowUp::Drop { run_id: self.runs[index].run_id(), step, detail });
        }
        Some(preparing.trigger)
    }

    async fn on_done(&mut self, done: Done) {
        match done {
            Done::Prepared { run_id, id, opening } => self.on_prepared(run_id, id, *opening).await,
            Done::Step { report } => self.on_step_done(report).await,
            Done::Broker(read) => self.on_broker_read(*read).await,
        }
    }

    async fn on_prepared(&mut self, run_id: Uuid, id: u64, opening: Opening) {
        let Some(index) = self.index_of(run_id) else {
            return;
        };
        let Some(preparing) = self.runs[index].preparing.take_if(|preparing| preparing.id == id) else {
            return;
        };
        self.changed = true;
        if preparing.trigger == Trigger::MidOperation {
            self.finish_mid_operation(index, &preparing, opening).await;
        } else {
            self.finish_opening(index, &preparing, opening).await;
        }
    }

    /// The moment an opening under preparation is decided at again: when its message came, so one that came by 15:32
    /// is still traded a few seconds later (brief ALG-24 N9); a timer's opening must still be due now.
    pub fn moment_of(&self, preparing: &Preparing) -> MarketMoment {
        match preparing.trigger {
            Trigger::Message { .. } => self.deps.calendar.trading.moment(preparing.since),
            _ => self.moment(),
        }
    }

    /// An opening that was prepared before its operation (rule C5): decided again with the switch as it is now, then
    /// started if its margin fits (rule C6) or is not known (rule Y2), or not placed (Q-17), or refused for margin.
    async fn finish_opening(&mut self, index: usize, preparing: &Preparing, opening: Opening) {
        let moment = self.moment_of(preparing);
        let gate = self.switch.gate;
        let entry = &self.runs[index];
        let run = &entry.record.run;
        let t = match &preparing.trigger {
            Trigger::Message { side, .. } => run.on_signal(*side, &moment, gate),
            Trigger::RollTime => run.on_roll_time(&moment, entry.settings.roll_at, gate),
            Trigger::HedgeBuyTime => run.on_hedge_buy_time(&moment, &entry.settings.hedge, gate),
            Trigger::MidOperation => return,
        };
        let why = Why::new(Some(preparing.decision_id), preparing.trace_id);
        let operation = t.run.operation();
        if opening_of(&t) != Some(preparing.kind) {
            // New orders were stopped or the market closed while it was prepared: what is left is done without it.
            let intent = draft_of(&opening);
            self.write_intent(
                index,
                preparing,
                intent,
                "not_placed",
                Some("decided again: the opening is no longer due".to_owned()),
                (None, None),
            )
            .await;
            self.apply(index, t, why).await;
            return;
        }
        let mode = self.runs[index].settings.mode;
        match opening {
            Opening::Priced { prepared, needed, broker_available, intent } => {
                let freed = self.freed_by(index, operation);
                let available = self.available_for(index, broker_available);
                match self.margin_verdict(index, &needed, available, freed) {
                    MarginVerdict::Enough { required, available } => {
                        self.write_intent(index, preparing, intent, "placed", None, (Some(available), freed)).await;
                        tracing::info!(event = "margin.checked", mode = mode.as_str(), decision_id = preparing.decision_id, required = %required, available = %available, freed = ?freed, "The margin fits");
                        self.runs[index].record.extras.prepared.push(*prepared);
                        let details = json!({ "margin_required": required, "margin_available": available, "margin_freed": freed });
                        self.apply(index, t, why.with(details)).await;
                    }
                    MarginVerdict::NotKnown(no_figure) => {
                        self.note_margin_not_known(index, preparing, &no_figure);
                        let details = json!({ "margin_not_known": no_figure });
                        self.write_intent(index, preparing, intent, "placed", Some(no_figure), (available, freed))
                            .await;
                        self.runs[index].record.extras.prepared.push(*prepared);
                        self.apply(index, t, why.with(details)).await;
                    }
                    MarginVerdict::Short { required, available, freed, missing } => {
                        self.write_intent(
                            index,
                            preparing,
                            intent,
                            "margin_short",
                            None,
                            (Some(available), Some(freed)),
                        )
                        .await;
                        tracing::warn!(event = "margin.short", mode = mode.as_str(), decision_id = preparing.decision_id, required = %required, available = %available, missing = %missing, "Margin short");
                        self.after_timer_refusal(index, preparing);
                        let t = self.runs[index].record.run.on_margin_refused(MarginRefusal::Short);
                        let details = json!({ "margin_required": required, "margin_available": available, "margin_freed": freed, "missing": missing });
                        let text = format!(
                            "{} needs {} of margin; {} is available. {} is missing. Nothing was sent and the run is paused.",
                            words::operation_words(operation.unwrap_or(Operation::BuyHedge)),
                            rupees(required),
                            rupees(available + freed),
                            rupees(missing)
                        );
                        self.notify(index, "margin_short", "Margin short", text);
                        self.apply(index, t, why.with(details)).await;
                    }
                    MarginVerdict::NoMoney(detail) => {
                        self.write_intent(index, preparing, intent, "not_placed", Some(detail.clone()), (None, freed))
                            .await;
                        self.not_placed(index, preparing, NotPlacedReason::PricesMissing, detail).await;
                    }
                }
            }
            Opening::NotPlaced { reason, detail, intent } => {
                self.write_intent(index, preparing, intent, "not_placed", Some(detail.clone()), (None, None)).await;
                self.not_placed(index, preparing, reason, detail).await;
            }
            Opening::MarginNotChecked { detail, intent } => {
                self.write_intent(index, preparing, intent, "margin_not_checked", Some(detail.clone()), (None, None))
                    .await;
                tracing::warn!(event = "margin.not_checked", decision_id = preparing.decision_id, detail = %detail, "The margin could not be checked");
                self.after_timer_refusal(index, preparing);
                let t = self.runs[index].record.run.on_margin_refused(MarginRefusal::NotChecked);
                let text = format!("{}. Nothing was sent and the run is paused.", capitalised(&detail));
                self.notify(index, "margin_not_checked", "Margin could not be checked", text);
                self.apply(index, t, why.with(json!({ "detail": detail }))).await;
            }
        }
    }

    /// PICK 40: a roll or hedge buy that was refused waits for the run's next message (or a resume), so it is not
    /// asked again every second.
    fn after_timer_refusal(&mut self, index: usize, preparing: &Preparing) {
        let extras = &mut self.runs[index].record.extras;
        match preparing.trigger {
            Trigger::RollTime => extras.roll_waits_for_message = true,
            Trigger::HedgeBuyTime => extras.hedge_buy_waits_for_message = true,
            _ => {}
        }
    }

    /// Q-17 (rules C4, D3): nothing could be placed; the run keeps what it holds, alerts, and its next message tries
    /// again; from 15:30 none comes that day, so the last one is kept for 09:15 (brief ALG-24 N9).
    async fn not_placed(&mut self, index: usize, preparing: &Preparing, reason: NotPlacedReason, detail: String) {
        tracing::warn!(event = "prices.missing", decision_id = preparing.decision_id, reason = reason.as_str(), detail = %detail, "Nothing placed");
        self.after_timer_refusal(index, preparing);
        let now = self.now();
        self.runs[index].record.extras.not_placed_at = Some(now);
        let t = self.runs[index].record.run.on_opening_not_placed(reason);
        let what = match preparing.trigger {
            Trigger::RollTime => "The roll was not made",
            Trigger::HedgeBuyTime => "The hedge was not bought",
            _ => "The change was not made",
        };
        let last_message = self.last_message_of(index, preparing);
        let then = match last_message {
            Some(_) => "it tries again at 09:15",
            None => "its next message tries again",
        };
        let text = format!("{what}: {detail}. The run keeps what it holds; {then}.");
        self.notify(index, reason.as_str(), "Nothing placed", text);
        let why = Why::new(Some(preparing.decision_id), preparing.trace_id).with(json!({ "detail": detail }));
        self.apply(index, t, why).await;
        if let Some(kept) = last_message {
            self.keep_last_message(index, kept, preparing.trace_id).await;
        }
    }

    /// The message whose opening was prepared, if it is the day's last: spot has closed and no newer one was kept.
    fn last_message_of(&self, index: usize, preparing: &Preparing) -> Option<KeptMessage> {
        let Trigger::Message { side, alert_id: Some(alert_id) } = preparing.trigger else {
            return None;
        };
        let extras = self.runs[index].extras();
        let message = extras.last_message.as_ref().filter(|message| message.decision_id == preparing.decision_id)?;
        (!self.moment().is_spot_open()).then(|| KeptMessage {
            side: side.as_str().to_owned(),
            decision_id: preparing.decision_id,
            alert_id,
            received_at: message.received_at,
        })
    }

    /// The hedge buy after filled legs (rule E4), prepared once the legs were filled.
    async fn finish_mid_operation(&mut self, index: usize, preparing: &Preparing, opening: Opening) {
        let run_id = self.runs[index].run_id();
        let Some(step) = self.runs[index].record.run.current_step() else {
            return;
        };
        match opening {
            Opening::Priced { prepared, needed, broker_available, intent } => {
                let available = self.available_for(index, broker_available);
                let verdict = self.margin_verdict(index, &needed, available, Some(Decimal::ZERO));
                match verdict {
                    MarginVerdict::Enough { .. } | MarginVerdict::NotKnown(_) => {
                        let no_figure = match verdict {
                            MarginVerdict::NotKnown(no_figure) => Some(no_figure),
                            _ => None,
                        };
                        if let Some(no_figure) = &no_figure {
                            self.note_margin_not_known(index, preparing, no_figure);
                        }
                        self.write_intent(index, preparing, intent, "placed", no_figure, (available, None)).await;
                        self.runs[index].record.extras.prepared.push(*prepared);
                        if let Some(step) = self.runs[index].record.run.current_step() {
                            self.followups.push_back(FollowUp::Dispatch { run_id, step });
                        }
                    }
                    MarginVerdict::Short { required, available, missing, .. } => {
                        self.write_intent(index, preparing, intent, "margin_short", None, (Some(available), None))
                            .await;
                        let text = format!(
                            "The hedge needs {} of margin; {} is available. {} is missing. It was not bought and the run is paused.",
                            rupees(required),
                            rupees(available),
                            rupees(missing)
                        );
                        self.notify(index, "margin_short", "Margin short", text);
                        let detail = format!("margin short: {} missing", rupees(missing));
                        self.followups.push_back(FollowUp::Fail {
                            run_id,
                            step,
                            failure: StepFailure::MarginShort,
                            detail,
                        });
                    }
                    MarginVerdict::NoMoney(detail) => {
                        self.write_intent(index, preparing, intent, "not_placed", Some(detail.clone()), (None, None))
                            .await;
                        let failure = StepFailure::NotFilled(domain::run::Leftover::Nothing);
                        self.followups.push_back(FollowUp::Fail { run_id, step, failure, detail });
                    }
                }
            }
            Opening::NotPlaced { detail, intent, .. } | Opening::MarginNotChecked { detail, intent } => {
                self.write_intent(index, preparing, intent, "not_placed", Some(detail.clone()), (None, None)).await;
                let failure = StepFailure::NotFilled(domain::run::Leftover::Nothing);
                let detail = format!("the hedge was not bought: {detail}");
                self.followups.push_back(FollowUp::Fail { run_id, step, failure, detail });
            }
        }
    }

    /// The margin check before an opening (rules C6, Y1, Y2): the calculator's figure against what is available and what
    /// the legs it closes free. Without a figure there is no check and the opening goes ahead, on paper and on live
    /// (decision 0047).
    fn margin_verdict(
        &self,
        index: usize,
        needed: &MarginNeeded,
        available: Option<Decimal>,
        freed: Option<Decimal>,
    ) -> MarginVerdict {
        let required = match needed {
            MarginNeeded::NotKnown(why) => return MarginVerdict::NotKnown(why.clone()),
            MarginNeeded::Figure(required) => *required,
        };
        let Some(available) = available else {
            return MarginVerdict::NoMoney(match self.runs[index].settings.mode {
                TradingMode::Live => "the broker’s net margin available was not read".to_owned(),
                TradingMode::Paper => {
                    "the paper ledger’s open P&L is unknown, so its available money is too".to_owned()
                }
            });
        };
        match check_margin(required, available, freed) {
            MarginCheck::Enough => MarginVerdict::Enough { required, available },
            MarginCheck::Short(missing) => {
                MarginVerdict::Short { required, available, freed: freed.unwrap_or_default(), missing }
            }
            MarginCheck::CannotTell => MarginVerdict::NotKnown(format!(
                "{} needed and {} available, but what the legs it closes free is not known",
                rupees(required),
                rupees(available)
            )),
        }
    }

    /// The margin the legs a reverse or a roll closes free (rule C5). Legs opened without a figure free nothing on paper,
    /// where nothing was blocked for them (rule Y3); on live what they free is not known (rule Y7).
    fn freed_by(&self, index: usize, operation: Option<Operation>) -> Option<Decimal> {
        let entry = &self.runs[index];
        match (operation, &entry.extras().legs) {
            (Some(Operation::Reverse(_) | Operation::Roll(_)), Some(legs)) => {
                legs.margin.or((!entry.settings.mode.is_live()).then_some(Decimal::ZERO))
            }
            _ => Some(Decimal::ZERO),
        }
    }

    /// The app log's line for an opening that goes ahead without the margin check (rule Y2).
    fn note_margin_not_known(&self, index: usize, preparing: &Preparing, no_figure: &str) {
        tracing::warn!(event = "margin.not_known", mode = self.runs[index].settings.mode.as_str(), run_id = %self.runs[index].run_id(), decision_id = preparing.decision_id, reason = %no_figure, "No margin figure: the opening goes ahead without the margin check");
    }

    /// What an opening of the run may use: the paper ledger's available money (paper), or the broker's net margin
    /// available read with the calculator less what the account's other live openings under way will use (live, brief
    /// ALG-9 C3: the broker does not count an order before it fills).
    fn available_for(&self, index: usize, broker_available: Option<Decimal>) -> Option<Decimal> {
        let entry = &self.runs[index];
        let account_id = entry.settings.account_id;
        match entry.settings.mode {
            TradingMode::Paper => self.available_of(account_id),
            TradingMode::Live => {
                let pending: Decimal = self
                    .runs
                    .iter()
                    .filter(|other| {
                        other.run_id() != entry.run_id()
                            && other.settings.account_id == account_id
                            && other.settings.mode.is_live()
                    })
                    .flat_map(|other| other.extras().prepared.iter())
                    .filter_map(Prepared::margin)
                    .sum();
                broker_available.map(|available| available - pending)
            }
        }
    }

    /// What the run booked since it started in its mode (brief ALG-9 B5): a change of mode starts its money afresh, so
    /// paper and real money never add up.
    pub fn booked_since_start(&self, entry: &Entry) -> Decimal {
        let booked_before = entry.extras().booked_before.unwrap_or_default();
        domain::live::booked_since_start(self.ledger.booked_of_run(entry.run_id()), booked_before)
    }

    /// The paper ledger's available money on an account (rule E7): money + booked + open - blocked, counting the
    /// account's paper runs only (brief ALG-9 B7: live money is the broker's); `None` without a period or while open
    /// P&L is unknown.
    pub fn available_of(&self, account_id: Uuid) -> Option<Decimal> {
        let period = self.periods.get(&account_id)?;
        let paper_runs: BTreeSet<Uuid> = self
            .runs
            .iter()
            .filter(|entry| entry.settings.account_id == account_id && !entry.settings.mode.is_live())
            .map(Entry::run_id)
            .collect();
        let lines: Vec<&paper::Line> = self
            .ledger
            .open_lines_of_account(account_id)
            .into_iter()
            .filter(|line| paper_runs.contains(&line.run_id))
            .collect();
        let open = match ledger::open_profit_loss_of(&lines, self.deps.market_data.prices(), self.market.data_down) {
            domain::risk::OpenProfitLoss::Known(open) => open,
            domain::risk::OpenProfitLoss::Unknown => return None,
        };
        let blocked: Decimal = self
            .runs
            .iter()
            .filter(|entry| paper_runs.contains(&entry.run_id()))
            .map(|entry| entry.extras().margin_blocked())
            .sum();
        Some(period.money + self.ledger.booked_of_period(period.period_id) + open - blocked)
    }

    /// Applies a transition: the run's new state, its event and record saved together (rule G3), the owner alerted
    /// when the rules say so, and the next step queued.
    pub async fn apply(&mut self, index: usize, t: Transition, why: Why) {
        self.apply_audited(index, t, why, None).await;
    }

    /// [`Service::apply`] with the owner's audit entry written in the same transaction (addendum D.3).
    pub async fn apply_audited(&mut self, index: usize, t: Transition, why: Why, audit: Option<AuditEntry>) {
        let event = t.event;
        self.change(index, t, why, audit.as_ref()).await;
        if event.alerts_owner() && !matches!(event, RunEvent::MarginRefused(_) | RunEvent::NotPlaced(_)) {
            self.notify_event(index, event);
        }
    }

    /// The change itself, without alerting: the new state, its event, record and audit entry saved together, and the
    /// next step queued.
    async fn change(&mut self, index: usize, t: Transition, why: Why, audit: Option<&AuditEntry>) {
        let now = self.now();
        let entry = &mut self.runs[index];
        let before = entry.record.run.state();
        let was_stopped = matches!(entry.record.run.status(), RunStatus::Stopped(_));
        entry.record.run = t.run;
        let run = &entry.record.run;
        if matches!(t.event, RunEvent::Started(_)) {
            entry.record.extras.decision_id = why.decision_id;
            entry.record.extras.trace_id = Some(why.trace_id);
            entry.op_started.get_or_insert_with(Instant::now);
        }
        prune_prepared(&mut entry.record.extras, run);
        if run.operation().is_none() {
            let extras = &mut entry.record.extras;
            extras.decision_id = None;
            extras.trace_id = None;
            extras.prepared.clear();
            entry.op_started = None;
            if run.legs() == Legs::None {
                extras.trade = None;
                // A roll whose new legs never came ends its trade at its last fill (brief ALG-8b E1).
                if let Some(run_trades) = self.trades.get_mut(&entry.settings.run_id) {
                    run_trades.finish_unfinished_roll();
                }
            }
        }
        let stopped_now = !was_stopped && matches!(run.status(), RunStatus::Stopped(_));
        if stopped_now {
            entry.settings.stopped_at = Some(now);
        }
        let event = EventRow {
            run_id: entry.run_id(),
            decision_id: why.decision_id,
            at: now,
            event: t.event.name(),
            reason: t.event.reason(),
            state_before: before.as_str(),
            state_after: run.state().as_str(),
            status_after: super::record::status_text(run.status()),
            details: why.details.clone(),
            mode: entry.settings.mode,
            trace_id: why.trace_id,
        };
        tracing::info!(
            event = t.event.name(),
            mode = entry.settings.mode.as_str(),
            run_id = %event.run_id,
            run_number = entry.settings.run_number,
            decision_id = why.decision_id,
            reason = t.event.reason(),
            state_before = before.as_str(),
            state_after = event.state_after,
            "Run changed"
        );
        let ready_to_restart = run.is_ready_to_restart() && entry.record.extras.pending_settings.is_some();
        let run_id = entry.run_id();
        self.save(index, Some(&event), stopped_now, audit).await;
        if let Some(step) = t.start {
            self.followups.push_back(FollowUp::Dispatch { run_id, step });
        }
        if ready_to_restart {
            self.followups.push_back(FollowUp::Restart { run_id });
        }
        self.changed = true;
    }

    /// Records an event that changes nothing in the run (a message not followed, an opening dropped).
    pub async fn note(&mut self, index: usize, event: &'static str, reason: Option<&'static str>, why: Why) {
        let state = self.runs[index].record.run.state().as_str();
        let row = EventRow {
            run_id: self.runs[index].run_id(),
            decision_id: why.decision_id,
            at: self.now(),
            event,
            reason,
            state_before: state,
            state_after: state,
            status_after: super::record::status_text(self.runs[index].record.run.status()),
            details: why.details,
            mode: self.runs[index].settings.mode,
            trace_id: why.trace_id,
        };
        tracing::info!(event, mode = row.mode.as_str(), run_id = %row.run_id, decision_id = row.decision_id, reason, "Run noted");
        self.save(index, Some(&row), false, None).await;
        self.changed = true;
    }

    /// Saves the run's record (and an event and an audit entry with it) in one transaction (addendum D.3). A failure
    /// leaves the record marked to be saved again at the next tick; the event and the audit entry are then only in the
    /// app log.
    pub async fn save(
        &mut self,
        index: usize,
        event: Option<&EventRow>,
        stopped_now: bool,
        audit: Option<&AuditEntry>,
    ) {
        let entry = &mut self.runs[index];
        entry.revision += 1;
        let state = entry.record.to_json();
        let status = match entry.record.run.status() {
            RunStatus::Following => "following",
            RunStatus::Paused(_) => "paused",
            RunStatus::Stopped(_) => "stopped",
        };
        let row = RecordRow {
            status,
            run_state: entry.record.run.state().as_str(),
            state: &state,
            revision: entry.revision,
            saved_at: self.deps.clock.now(),
        };
        let run_id = entry.run_id();
        let stopped_at = entry.settings.stopped_at;
        let result: Result<(), sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            if let Some(event) = event {
                store::write_event(&mut tx, event).await?;
            }
            store::save_record(&mut tx, run_id, &row).await?;
            if stopped_now && let Some(at) = stopped_at {
                store::mark_stopped(&mut tx, run_id, at).await?;
            }
            if let Some(audit) = audit {
                audit::record(&mut tx, audit).await?;
            }
            tx.commit().await
        }
        .await;
        // The trade grouping's marks (a square-off's reason, a position taken) change what the records screens show.
        if result.is_ok() && event.is_some_and(|event| matches!(event.event, "run.squaring_off" | "run.position_taken"))
        {
            self.deps.bus.publish(EngineEvent::Records);
        }
        let entry = &mut self.runs[index];
        match result {
            Ok(()) => entry.dirty = false,
            Err(e) => {
                entry.dirty = true;
                tracing::error!(event = "run.save_failed", run_id = %run_id, audit = audit.map(|entry| entry.event), error = %e, "Could not save the run's record; trying again at the next tick");
            }
        }
    }

    /// A decision that is not a message's (a timer, an owner's action, the start-up or the minute match): a new number,
    /// written with what the run held and what it does (rule B1; addendum D.2). `None` while the database cannot give
    /// a number: nothing that needs one can be sent then, so the caller tries again later.
    pub async fn record_decision(
        &mut self,
        index: usize,
        trigger: &'static str,
        asked: &str,
        decision: (&'static str, &'static str),
    ) -> Option<Why> {
        let decision_id = match store::next_decision_id(&self.deps.pool).await {
            Ok(decision_id) => decision_id,
            Err(e) => {
                tracing::error!(event = "run.decision_not_written", run_id = %self.runs[index].run_id(), trigger, error = %e, "No decision number");
                return None;
            }
        };
        let trace_id = Uuid::new_v4();
        let entry = &self.runs[index];
        let (action, reason) = decision;
        let row = DecisionRow {
            decision_id,
            run_id: entry.run_id(),
            trigger,
            alert_id: None,
            held: entry.record.run.state().as_str(),
            asked: asked.to_owned(),
            action,
            reason,
            decided_at: self.now(),
            latency_us: None,
            mode: entry.settings.mode,
            trace_id,
        };
        tracing::info!(event = "run.decided", mode = row.mode.as_str(), run_id = %row.run_id, run_number = entry.settings.run_number, decision_id, trigger, asked, action, reason, "Run decided");
        self.write_decision(&row).await;
        Some(Why::new(Some(decision_id), trace_id))
    }

    pub async fn write_decision(&self, row: &DecisionRow) {
        let result = match self.deps.pool.acquire().await {
            Ok(mut conn) => store::write_decision(&mut conn, row).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::error!(event = "run.decision_not_written", run_id = %row.run_id, decision_id = row.decision_id, error = %e, "Could not write the run's decision");
        }
    }

    /// Writes an order intent (addendum D.1, D.4).
    async fn write_intent(
        &self,
        index: usize,
        preparing: &Preparing,
        intent: IntentDraft,
        outcome: &'static str,
        detail: Option<String>,
        (available, freed): (Option<Decimal>, Option<Decimal>),
    ) {
        let entry = &self.runs[index];
        let (operation, step) = match preparing.kind {
            OpeningKind::Legs(direction) => {
                (opening_operation(&preparing.trigger, &entry.record.run, direction), "open_legs")
            }
            OpeningKind::Hedge(_) => ("buy_hedge", "buy_hedge"),
        };
        let row = IntentRow {
            intent_id: intent.intent_id,
            run_id: entry.run_id(),
            decision_id: preparing.decision_id,
            operation,
            step,
            outcome,
            expiry: intent.expiry.map(|choice| choice.expiry),
            expiry_reason: intent.expiry.map(|choice| choice.reason.as_str()),
            spot: intent.spot,
            strike: intent.strike,
            strike_table: intent.strike_table,
            margin_required: intent.margin_required,
            margin_available: available,
            margin_freed: freed,
            margin_detail: detail.or(intent.margin_detail),
            planned_orders: Value::Array(intent.planned_orders),
            created_at: Some(self.now()),
            mode: entry.settings.mode,
            trace_id: preparing.trace_id,
        };
        self.insert_intent(&row).await;
    }

    async fn insert_intent(&self, row: &IntentRow) -> bool {
        let result = match self.deps.pool.acquire().await {
            Ok(mut conn) => store::write_intent(&mut conn, row).await,
            Err(e) => Err(e),
        };
        tracing::info!(event = "order.intent", mode = row.mode.as_str(), run_id = %row.run_id, decision_id = row.decision_id, intent_id = %row.intent_id, outcome = row.outcome, step = row.step, "Order intent");
        match result {
            Ok(()) => {
                self.deps.bus.publish(EngineEvent::Records);
                self.send_decision_again(row.decision_id);
                true
            }
            Err(e) => {
                tracing::error!(event = "order.intent_not_written", run_id = %row.run_id, error = %e, "Could not write the order intent");
                false
            }
        }
    }

    /// Brief ALG-8 B8: a message's Result says Traded once a run sent orders on it, or why none went out, so its
    /// decision is sent to the screens again once an operation's order intent is written. Read off the order path, in
    /// its own task; a timer's or an owner's decision has no message and sends nothing.
    fn send_decision_again(&self, decision_id: i64) {
        let pool = self.deps.pool.clone();
        let bus = self.deps.bus.clone();
        tokio::spawn(async move {
            match tokio::time::timeout(DECISION_READ_TIMEOUT, message_decision_once_recorded(&pool, decision_id)).await
            {
                Ok(Ok(Some(decision))) => bus.publish(EngineEvent::Decision { decision_id, decision }),
                Ok(Ok(None)) => {}
                Ok(Err(e)) => {
                    tracing::warn!(event = "decision.not_read", decision_id, error = %e, "Could not read the decision again for the screens");
                }
                Err(_) => {
                    tracing::warn!(
                        event = "decision.not_read",
                        decision_id,
                        "Reading the decision again for the screens took too long"
                    );
                }
            }
        });
    }

    /// Handles the work that follows the changes of this turn.
    pub async fn drain(&mut self) {
        while let Some(followup) = self.followups.pop_front() {
            match followup {
                FollowUp::Dispatch { run_id, step } => self.dispatch(run_id, step).await,
                FollowUp::Fail { run_id, step, failure, detail } => {
                    let Some(index) = self.step_still_current(run_id, step) else { continue };
                    let t = self.runs[index].record.run.on_step_failed(failure);
                    let why = self.operation_why(index).with(json!({ "detail": detail }));
                    self.apply(index, t, why).await;
                }
                FollowUp::Drop { run_id, step, detail } => {
                    let Some(index) = self.step_still_current(run_id, step) else { continue };
                    let t = self.runs[index]
                        .record
                        .run
                        .on_step_failed(StepFailure::NotFilled(domain::run::Leftover::Nothing));
                    let why = self.operation_why(index).with(json!({ "detail": detail }));
                    self.change(index, t, why, None).await;
                }
                FollowUp::Restart { run_id } => self.restart_after_modify(run_id).await,
            }
        }
        self.send_held().await;
    }

    /// The run's index while `step` is still its current step and none of its orders are out.
    fn step_still_current(&self, run_id: Uuid, step: Step) -> Option<usize> {
        let index = self.index_of(run_id)?;
        let entry = &self.runs[index];
        (entry.record.run.current_step() == Some(step) && !entry.stepping && entry.preparing.is_none()).then_some(index)
    }

    /// The decision number and trace id of the operation under way.
    fn operation_why(&self, index: usize) -> Why {
        let extras = self.runs[index].extras();
        Why::new(extras.decision_id, extras.trace_id.unwrap_or_else(Uuid::new_v4))
    }

    /// Sends the current step's orders (rule C1), unless the run waits (rule A11: the tick sends them once it can) or
    /// the step needs its opening prepared first (the hedge buy after filled legs).
    pub async fn dispatch(&mut self, run_id: Uuid, step: Step) {
        let Some(index) = self.index_of(run_id) else {
            return;
        };
        let moment = self.moment();
        let entry = &self.runs[index];
        if entry.stepping || entry.preparing.is_some() || entry.record.run.current_step() != Some(step) {
            return;
        }
        if self.waits_for(&entry.settings, &moment).is_some() {
            return;
        }
        let decision_id = match entry.extras().decision_id {
            Some(decision_id) => decision_id,
            None => match store::next_decision_id(&self.deps.pool).await {
                Ok(decision_id) => {
                    self.runs[index].record.extras.decision_id = Some(decision_id);
                    decision_id
                }
                Err(e) => {
                    tracing::error!(event = "run.dispatch_waits", run_id = %run_id, error = %e, "No decision number for the step; trying again at the next tick");
                    return;
                }
            },
        };
        let trace_id = *self.runs[index].record.extras.trace_id.get_or_insert_with(Uuid::new_v4);
        if let Step::BuyHedge(direction) = step
            && self.runs[index].extras().prepared_hedge().is_none()
        {
            let kind = OpeningKind::Hedge(direction);
            self.start_preparation(index, Trigger::MidOperation, kind, moment.at, decision_id, trace_id).await;
            return;
        }
        let entry = &self.runs[index];
        let mode = entry.settings.mode;
        // A live run's fills belong to no paper period (brief ALG-9 B7).
        let period_id = match mode {
            TradingMode::Live => Uuid::nil(),
            TradingMode::Paper => match self.periods.get(&entry.settings.account_id) {
                Some(period) => period.period_id,
                None => return,
            },
        };
        let (mut orders, intent_id) = match self.plan_step(index, step) {
            Ok(planned) => planned,
            Err(detail) => {
                tracing::error!(event = "order.not_planned", run_id = %run_id, step = step.as_str(), detail = %detail, "The step's orders cannot be planned");
                let failure = StepFailure::NotFilled(domain::run::Leftover::Nothing);
                self.followups.push_back(FollowUp::Fail { run_id, step, failure, detail });
                return;
            }
        };
        if let Some(ended) = orders.iter().find(|order| has_stopped_trading(order.contract.expiry, moment.at)) {
            // Brief ALG-24 N6: a step under way at 15:30 sends nothing more in a contract that expired today.
            let detail = words::stopped_trading(&ended.contract);
            tracing::warn!(event = "order.not_sent", run_id = %run_id, step = step.as_str(), detail = %detail, "The step's contract no longer trades");
            let failure = StepFailure::NotFilled(domain::run::Leftover::Nothing);
            self.followups.push_back(FollowUp::Fail { run_id, step, failure, detail });
            return;
        }
        for order in &mut orders {
            order.tick = self.tick_of(&entry.settings.instrument, &order.contract);
        }
        let intent_id = match intent_id {
            Some(intent_id) => intent_id,
            None => {
                let row = IntentRow {
                    intent_id: Uuid::new_v4(),
                    run_id,
                    decision_id,
                    operation: entry.record.run.operation().map_or("square_off", Operation::as_str),
                    step: step.as_str(),
                    outcome: "placed",
                    planned_orders: Value::Array(orders.iter().map(planned_json).collect()),
                    created_at: Some(self.now()),
                    mode,
                    trace_id,
                    ..IntentRow::default()
                };
                if !self.insert_intent(&row).await {
                    // Rule C9: nothing goes out that is not written; the tick tries again.
                    return;
                }
                row.intent_id
            }
        };
        let entry = &mut self.runs[index];
        let job = StepJob {
            run_id,
            run_number: entry.settings.run_number,
            account_id: entry.settings.account_id,
            period_id,
            decision_id,
            intent_id,
            trace_id,
            step,
            started: entry.op_started.unwrap_or_else(Instant::now),
            orders,
            live_orders: entry.settings.live_orders,
        };
        entry.stepping = true;
        // Brief ALG-9 B6: only where the orders go differs; a paper run's route never reaches the broker.
        let route = match mode {
            TradingMode::Live => Route::Live(self.live.clone()),
            TradingMode::Paper => Route::Paper(self.paper.clone()),
        };
        let done = self.done_tx.clone();
        tokio::spawn(async move {
            let report = executor::execute(&route, &job).await;
            let _ = done.send(Done::Step { report });
        });
    }

    /// The contract's tick size from today's list, for a live limit's price (brief ALG-9 C4).
    fn tick_of(&self, instrument: &InstrumentKey, contract: &Contract) -> Option<Decimal> {
        let listed = self.market.list.as_ref()?.list.get(instrument)?;
        let pair = listed.expiries.get(&contract.expiry)?.strikes.get(&contract.strike)?;
        let listed_contract =
            if contract.option_type() == OptionType::Call { pair.call.as_ref() } else { pair.put.as_ref() };
        listed_contract.filter(|listed| listed.instrument_id == contract.instrument_id).map(|listed| listed.tick_size)
    }

    /// The step's child orders in the plan's order (rule C1) and, for an opening, its intent.
    fn plan_step(&self, index: usize, step: Step) -> Result<(Vec<PlannedOrder>, Option<Uuid>), String> {
        let entry = &self.runs[index];
        let extras = entry.extras();
        let run_id = entry.run_id();
        match step {
            Step::OpenLegs(direction) => {
                let Some(Prepared::Legs { call, put, lots, intent_id, .. }) = extras.prepared_legs() else {
                    return Err("the opening was not prepared".to_owned());
                };
                Ok((legs_orders(legs_to_open(direction), call, put, *lots)?, Some(*intent_id)))
            }
            Step::CloseLegs(direction) => {
                let legs = extras.legs.as_ref().ok_or("the run’s record has no legs to close")?;
                Ok((legs_orders(legs_to_close(direction), &legs.call, &legs.put, legs.lots)?, None))
            }
            Step::CloseLoneLeg(direction) => {
                let Some(Prepared::Legs { call, put, .. }) = extras.prepared_legs() else {
                    return Err("the entry’s contracts are not known".to_owned());
                };
                let leg = bought_leg(direction);
                let contract = if leg.option == OptionType::Call { call } else { put };
                let units = self.ledger.open_line(run_id, contract.instrument_id).map_or(0, |line| line.units);
                let units = u32::try_from(units).map_err(|_| "the bought leg is not open as bought")?;
                if units == 0 {
                    return Err("the bought leg holds nothing".to_owned());
                }
                Ok((children_for(contract, OrderSide::Sell, units, Purpose::Leg), None))
            }
            Step::BuyHedge(_) => {
                let Some(Prepared::Hedge { contract, units, intent_id, .. }) = extras.prepared_hedge() else {
                    return Err("the hedge was not prepared".to_owned());
                };
                Ok((children_for(contract, OrderSide::Buy, *units, Purpose::Hedge), Some(*intent_id)))
            }
            Step::SellHedge => {
                let hedge = extras.hedge.as_ref().ok_or("the run’s record has no hedge to sell")?;
                Ok((children_for(&hedge.contract, OrderSide::Sell, hedge.units, Purpose::Hedge), None))
            }
            Step::CloseLeftovers => {
                let mut lines = self.ledger.open_lines_of(run_id);
                // Rule C1: what was sold is bought back first.
                lines.sort_by_key(|line| line.units > 0);
                let mut orders = Vec::new();
                for line in lines {
                    let contract = self
                        .contract_of_line(&entry.settings.instrument, line)
                        .ok_or("a line’s contract is not known")?;
                    let (side, units) =
                        if line.units > 0 { (OrderSide::Sell, line.units) } else { (OrderSide::Buy, -line.units) };
                    let units = u32::try_from(units).map_err(|_| "a line is too large")?;
                    orders.extend(children_for(&contract, side, units, Purpose::Leftover));
                }
                if orders.is_empty() {
                    return Err("the paper ledger holds nothing for the run".to_owned());
                }
                Ok((orders, None))
            }
        }
    }

    /// A ledger line's contract, with its freeze quantity from today's list (or one lot per order when the list no
    /// longer has it).
    pub fn contract_of_line(&self, instrument: &InstrumentKey, line: &paper::Line) -> Option<Contract> {
        let segment = line.segment?;
        let lot_size = line.lot_size?;
        let freeze_quantity = self
            .market
            .list
            .as_ref()
            .and_then(|list| list.list.get(instrument))
            .and_then(|listed| listed.expiries.get(&line.expiry))
            .and_then(|series| series.strikes.get(&line.strike))
            .and_then(|pair| if line.option == OptionType::Call { pair.call.as_ref() } else { pair.put.as_ref() })
            .filter(|contract| contract.instrument_id == line.instrument_id)
            .map_or(lot_size.saturating_add(1), |contract| contract.size.freeze_quantity);
        Some(Contract {
            segment: segment.name().to_owned(),
            instrument_id: line.instrument_id,
            symbol: line.symbol.clone(),
            expiry: line.expiry,
            strike: line.strike,
            option: super::record::option_name(line.option).to_owned(),
            lot_size,
            freeze_quantity,
        })
    }

    /// A step's report: the ledger takes its fills, the record its contracts, and the rules what was filled (or what
    /// failed).
    async fn on_step_done(&mut self, report: StepReport) {
        let Some(index) = self.index_of(report.run_id) else {
            return;
        };
        self.runs[index].stepping = false;
        // The fills belong to the operation under way, before the report changes it (brief ALG-8b E1, E2).
        let role = trades::live_role(report.step, self.runs[index].record.run.operation());
        let run_trades = self.trades.entry(report.run_id).or_default();
        for fill in &report.fills {
            self.ledger.apply(fill);
            run_trades.apply(&trades::trade_fill(fill, role));
        }
        let now = self.now();
        let moment = self.moment();
        let decision_id = self.runs[index].extras().decision_id;
        let trace_id = self.runs[index].extras().trace_id.unwrap_or_else(Uuid::new_v4);
        // Spot when the step's fills came in: Trade history's entry and exit spot and the roll log's (brief ALG-8b E4,
        // E7).
        let spot = self.spot_of(index);
        let details = json!({
            "step": report.step.as_str(),
            "orders_sent": report.orders_sent,
            "fills": fills_summary(&report.fills, &self.runs[index].settings.instrument.name),
            "detail": report.failure_detail,
            "spot": spot,
        });
        let why = Why::new(decision_id, trace_id).with(details);
        if self.runs[index].record.run.current_step() != Some(report.step) {
            let t = self.runs[index].record.run.on_cannot_tell(domain::run::Attention::UnexpectedReport);
            self.apply(index, t, why).await;
            return;
        }
        if let Some(attention) = report.cannot_tell {
            // Brief ALG-9 C8, C13: what the live orders did is not known; what filled is in the run's lines, and the
            // owner settles the rest in Check positions. Never a guess.
            tracing::warn!(event = "live.step_unclear", mode = "live", run_id = %report.run_id, step = report.step.as_str(), attention = attention.as_str(), detail = report.failure_detail.as_deref().unwrap_or_default(), "What a live step's orders did is not known");
            let detail = report.failure_detail.clone().unwrap_or_default();
            self.notify(
                index,
                attention.as_str(),
                "orders not known",
                format!("{detail}. The run acts on nothing until you open Check positions."),
            );
            let t = self.runs[index].record.run.on_cannot_tell(attention);
            self.apply(index, t, why).await;
            return;
        }
        let Some(leftover) = report.failed else {
            let filled = self.record_fill(index, report.step, now, spot);
            let gate = self.switch.gate;
            let entry = &self.runs[index];
            let t = entry.record.run.on_step_filled(filled, &moment, &entry.settings.hedge, gate);
            self.apply(index, t, why).await;
            return;
        };
        let extras = &mut self.runs[index].record.extras;
        match (report.step, leftover) {
            // The lone leg's square-off needs the entry's contracts; otherwise the opening is over.
            (Step::OpenLegs(_), domain::run::Leftover::BoughtLegOnly) => {}
            (Step::OpenLegs(_), _) => extras.prepared.retain(|prepared| !matches!(prepared, Prepared::Legs { .. })),
            (Step::BuyHedge(_), _) => extras.prepared.retain(|prepared| !matches!(prepared, Prepared::Hedge { .. })),
            _ => {}
        }
        tracing::warn!(event = "order.not_filled", run_id = %report.run_id, step = report.step.as_str(), detail = report.failure_detail.as_deref().unwrap_or_default(), "A step did not fill in full");
        if self.runs[index].settings.mode.is_live() {
            self.runs[index].failure_words.clone_from(&report.failure_detail);
        }
        let t = self.runs[index].record.run.on_step_failed(StepFailure::NotFilled(leftover));
        self.apply(index, t, why).await;
        self.runs[index].failure_words = None;
    }

    /// What a filled step changes in the record beside the rules' state (rules E2, E3, E8).
    fn record_fill(&mut self, index: usize, step: Step, now: Timestamp, spot: Option<Decimal>) -> domain::run::Filled {
        use domain::run::Filled;
        let operation = self.runs[index].record.run.operation();
        let extras = &mut self.runs[index].record.extras;
        match step {
            Step::OpenLegs(direction) => {
                let position = extras.prepared.iter().position(|prepared| matches!(prepared, Prepared::Legs { .. }));
                let mut expiry = None;
                if let Some(Prepared::Legs { call, put, lots, units, margin, .. }) =
                    position.map(|at| extras.prepared.remove(at))
                {
                    expiry = Some(call.expiry);
                    extras.legs = Some(HeldLegs { call, put, units, lots, margin });
                }
                let is_new_trade = !matches!(operation, Some(Operation::Roll(_))) || extras.trade.is_none();
                if is_new_trade {
                    extras.trade =
                        Some(OpenTrade { direction: direction.as_str().to_owned(), entered_at: now, entry_spot: spot });
                }
                Filled::LegsOpened { expiry: expiry.unwrap_or_else(|| crate::accounts::words::ist_date(now)) }
            }
            Step::CloseLegs(_) => {
                extras.legs = None;
                Filled::LegsClosed
            }
            Step::CloseLoneLeg(_) => {
                extras.prepared.retain(|prepared| !matches!(prepared, Prepared::Legs { .. }));
                Filled::LoneLegClosed
            }
            Step::BuyHedge(_) => {
                let position = extras.prepared.iter().position(|prepared| matches!(prepared, Prepared::Hedge { .. }));
                if let Some(Prepared::Hedge { contract, lots, units, margin, .. }) =
                    position.map(|at| extras.prepared.remove(at))
                {
                    extras.hedge = Some(HeldHedge { contract, units, lots, margin });
                }
                Filled::HedgeBought
            }
            Step::SellHedge => {
                extras.hedge = None;
                Filled::HedgeSold
            }
            Step::CloseLeftovers => {
                extras.legs = None;
                extras.hedge = None;
                extras.trade = None;
                extras.prepared.clear();
                Filled::LeftoversClosed
            }
        }
    }

    /// The instrument's spot price now, when Market Data has a usable one.
    pub fn spot_of(&self, index: usize) -> Option<Decimal> {
        let list = self.market.list.as_ref()?;
        let instrument = list.list.get(&self.runs[index].settings.instrument)?;
        let spot = instrument.spot.as_ref()?;
        let touchline = self
            .deps
            .market_data
            .prices()
            .get(&InstrumentRef { segment: Segment::cash(spot.exchange), instrument_id: spot.instrument_id })?;
        (touchline.last_price > Decimal::ZERO).then_some(touchline.last_price)
    }

    /// The held and prepared contracts of every run always stream (rule J2); Market Data hears whenever they change.
    async fn send_held(&mut self) {
        let mut held = BTreeSet::new();
        for entry in &self.runs {
            for contract in entry.extras().held_contracts() {
                if let Some(instrument) = contract.instrument() {
                    held.insert(instrument);
                }
            }
            for line in self.ledger.open_lines_of(entry.run_id()) {
                if let Some(instrument) = line.instrument() {
                    held.insert(instrument);
                }
            }
        }
        let runs = u32::try_from(
            self.runs.iter().filter(|entry| !matches!(entry.record.run.status(), RunStatus::Stopped(_))).count(),
        )
        .unwrap_or(u32::MAX);
        let now = (held, runs);
        if self.held_sent.as_ref() != Some(&now) {
            self.deps.market_data.hold(now.0.clone(), now.1).await;
            self.held_sent = Some(now);
        }
    }

    /// Rule I6 (PICK 34): an alert that names the run, instrument and PAPER, once per reason per run in 10 minutes.
    pub fn notify(&mut self, index: usize, reason: &'static str, what: &str, text: String) {
        let now = self.now();
        let entry = &mut self.runs[index];
        if entry.notices.get(reason).is_some_and(|last| now < *last + NOTICE_GAP) {
            return;
        }
        entry.notices.insert(reason, now);
        // Brief ALG-9 G2: an alert about a live run names LIVE and its client account.
        let title = match entry.settings.mode {
            TradingMode::Paper => {
                format!("{} on {} (PAPER): {what}", entry.settings.label, entry.settings.instrument.name)
            }
            TradingMode::Live => format!(
                "{} on {} (LIVE, {}): {what}",
                entry.settings.label, entry.settings.instrument.name, entry.settings.account_name
            ),
        };
        let link = NoticeLink { label: "Open the run".to_owned(), href: format!("/running?run={}", entry.run_id()) };
        self.deps.bus.publish(EngineEvent::Notice { level: "error", title, text, at: now, link: Some(link) });
    }

    fn notify_event(&mut self, index: usize, event: RunEvent) {
        // Brief ALG-9 C7, ALG-23 L6: a live order's failure says what the broker said, or why nothing was sent.
        let broker_said = self.runs[index]
            .failure_words
            .as_ref()
            .map_or_else(String::new, |words| format!(" {}.", capitalised(words)));
        let (reason, what, text): (&'static str, &str, String) = match event {
            RunEvent::StepFailed(reason) => (
                reason.as_str(),
                "an order failed",
                format!("The run is paused: {}.{broker_said}", words::pause_words(reason)),
            ),
            RunEvent::ClosingLoneLeg => (
                "order_failed",
                "entry failed",
                format!(
                    "The Sell leg did not fill: the bought leg is being squared off and the run is paused.{broker_said}"
                ),
            ),
            RunEvent::Paused(reason) => (
                reason.as_str(),
                "signals missing",
                "No message came in time: legs and hedge are squared off and the run is paused.".to_owned(),
            ),
            RunEvent::Stopped(reason) => {
                (reason.as_str(), "max loss reached", "Everything is squared off and the run is stopped.".to_owned())
            }
            RunEvent::NeedsAttention(attention) => (
                attention.as_str(),
                "needs attention",
                format!("{}{broker_said} Open Check positions on the run.", words::attention_words(attention)),
            ),
            RunEvent::Started(Operation::SquareOff(reason)) => {
                (reason.as_str(), words::square_off_words(reason), "Legs and hedge are being squared off.".to_owned())
            }
            _ => return,
        };
        self.notify(index, reason, what, text);
    }

    /// Publishes the runs for the screens, and sends them to the window when anything but the time changed.
    pub fn publish(&mut self) {
        let next = self.cards();
        let differs = {
            let current = self.published.borrow();
            current.runs != next.runs
                || current.ledgers != next.ledgers
                || current.schedule != next.schedule
                || current.switch != next.switch
                || current.market_open != next.market_open
                || current.last_match != next.last_match
                || current.live_switch != next.live_switch
                || current.broker_matches != next.broker_matches
        };
        if differs || self.changed {
            self.changed = false;
            self.deps.bus.publish(EngineEvent::Runs { runs: Box::new(next.clone()) });
        }
        self.published.send_replace(next);
    }

    /// Stops: no new work; preparations dropped (nothing was sent); steps under way get a few seconds; records saved.
    async fn stop(&mut self) {
        for entry in &mut self.runs {
            if let Some(preparing) = entry.preparing.take() {
                preparing.abort.abort();
            }
        }
        let deadline = Instant::now() + STEP_DRAIN;
        while self.runs.iter().any(|entry| entry.stepping) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                tracing::warn!(
                    event = "run.stop_with_orders_out",
                    "Steps were still sending orders at the stop; those runs need attention at the next start"
                );
                break;
            }
            match tokio::time::timeout(left, self.done_rx.recv()).await {
                Ok(Some(Done::Step { report })) => self.on_step_done(report).await,
                Ok(Some(Done::Prepared { .. } | Done::Broker(_))) => {}
                Ok(None) | Err(_) => break,
            }
            // Only what is already under way finishes: no new step goes out after a stop.
            self.followups.retain(|followup| !matches!(followup, FollowUp::Dispatch { .. }));
            while let Some(followup) = self.followups.pop_front() {
                if let FollowUp::Fail { run_id, step, failure, detail } = followup
                    && let Some(index) = self.step_still_current(run_id, step)
                {
                    let t = self.runs[index].record.run.on_step_failed(failure);
                    let why = self.operation_why(index).with(json!({ "detail": detail }));
                    self.apply(index, t, why).await;
                    self.followups.retain(|followup| !matches!(followup, FollowUp::Dispatch { .. }));
                }
            }
        }
        for index in 0..self.runs.len() {
            if self.runs[index].dirty {
                self.save(index, None, false, None).await;
            }
        }
    }
}

impl RunRecord {
    /// When the side of the run's last message began (rule A6: its side_since candle's end).
    fn last_message_since(&self, candle: domain::strategy::CandleLength) -> Option<Timestamp> {
        let message = self.extras.last_message.as_ref()?;
        Some(side_begun_at(message.side_since, candle))
    }
}

fn entry_candle(entry: &Entry) -> domain::strategy::CandleLength {
    entry.settings.candle
}

/// The opening a transition's operation needs prepared first: new legs (an entry, a reverse or a roll) or a hedge.
pub(super) fn opening_of(t: &Transition) -> Option<OpeningKind> {
    let current = t.start?;
    let steps = std::iter::once(current).chain(t.run.next_steps().iter().copied());
    let mut kind = None;
    for step in steps {
        match step {
            Step::OpenLegs(direction) => return Some(OpeningKind::Legs(direction)),
            Step::BuyHedge(direction) if step == current => kind = Some(OpeningKind::Hedge(direction)),
            _ => {}
        }
    }
    kind
}

/// Drops a prepared opening the run's work no longer reaches (a stop or Stop new orders dropped its step): it no
/// longer blocks margin (E8). The entry's contracts stay while its lone leg is squared off.
fn prune_prepared(extras: &mut Extras, run: &domain::run::Run) {
    let steps: Vec<Step> = run.current_step().into_iter().chain(run.next_steps().iter().copied()).collect();
    let needs_legs = steps.iter().any(|step| matches!(step, Step::OpenLegs(_) | Step::CloseLoneLeg(_)));
    let needs_hedge = steps.iter().any(|step| matches!(step, Step::BuyHedge(_)));
    extras.prepared.retain(|prepared| match prepared {
        Prepared::Legs { .. } => needs_legs,
        Prepared::Hedge { .. } => needs_hedge,
    });
}

/// The operation an opening's intent records, named as the run's decision names it (addendum D.1), so the decision,
/// the intent and the card read alike: a roll, or the entry or reverse the opening is prepared for. The opening is
/// prepared before the operation starts, so the legs the run holds tell an entry from a reverse.
/// A message's decision as the screens show it, once the message's own decision row is written. The runs answer a
/// message before that row is stored, so an opening's order intent can be written first; reading too early would
/// leave the screens without the run's outcome. `None` for a timer's or an owner's decision, which has no message.
async fn message_decision_once_recorded(
    pool: &sqlx::PgPool,
    decision_id: i64,
) -> Result<Option<crate::events::DecisionSummary>, sqlx::Error> {
    const FIRST_PAUSE: Duration = Duration::from_millis(10);
    const LONGEST_PAUSE: Duration = Duration::from_millis(200);
    let mut pause = FIRST_PAUSE;
    loop {
        if let Some(summary) = crate::dashboard::decision_summary(pool, decision_id).await? {
            return Ok(Some(summary));
        }
        if !store::is_message_decision(pool, decision_id).await? {
            return Ok(None);
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

fn opening_operation(trigger: &Trigger, run: &domain::run::Run, direction: Direction) -> &'static str {
    let operation = match (trigger, run.operation(), run.legs()) {
        (Trigger::RollTime, _, _) => Operation::Roll(direction),
        (_, Some(operation), _) => operation,
        (_, None, Legs::Held { .. }) => Operation::Reverse(direction),
        (_, None, Legs::None) => Operation::Enter(direction),
    };
    operation.as_str()
}

fn draft_of(opening: &Opening) -> IntentDraft {
    match opening {
        Opening::Priced { intent, .. }
        | Opening::NotPlaced { intent, .. }
        | Opening::MarginNotChecked { intent, .. } => intent.clone(),
    }
}

/// Both legs' child orders, the Buy leg first (rule C1).
fn legs_orders(legs: [Leg; 2], call: &Contract, put: &Contract, lots: u32) -> Result<Vec<PlannedOrder>, String> {
    let children = plan_orders(legs, lots, call.size()).map_err(|e| e.to_string())?;
    Ok(children
        .into_iter()
        .map(|child| PlannedOrder {
            contract: if child.leg.option == OptionType::Call { call.clone() } else { put.clone() },
            side: child.leg.side,
            units: child.units,
            child_number: child.number,
            purpose: Purpose::Leg,
            tick: None,
        })
        .collect())
}

/// One contract's child orders for `units`, full-size children first, each below the freeze quantity (rule C1).
pub(super) fn children_for(contract: &Contract, side: OrderSide, units: u32, purpose: Purpose) -> Vec<PlannedOrder> {
    let lot_size = contract.lot_size.max(1);
    let largest = contract.size().largest_child_lots().unwrap_or(1);
    let order = |number: u32, units: u32| PlannedOrder {
        contract: contract.clone(),
        side,
        units,
        child_number: number,
        purpose,
        tick: None,
    };
    if !units.is_multiple_of(lot_size) {
        return vec![order(1, units)];
    }
    (1..).zip(split_lots(units / lot_size, largest)).map(|(number, lots)| order(number, lots * lot_size)).collect()
}

/// A step's fills for its event: one entry per contract and side, in the order they filled, with the child orders
/// counted and the average price (rule I1: "77 lots in 3 orders at 131.10").
fn fills_summary(fills: &[paper::Fill], instrument: &str) -> Vec<Value> {
    let mut groups: Vec<(u64, OrderSide, Vec<&paper::Fill>)> = Vec::new();
    for fill in fills {
        match groups.iter_mut().find(|(id, side, _)| *id == fill.instrument_id && *side == fill.side) {
            Some((_, _, group)) => group.push(fill),
            None => groups.push((fill.instrument_id, fill.side, vec![fill])),
        }
    }
    groups
        .into_iter()
        .map(|(_, side, group)| {
            let first = group[0];
            let units: u32 = group.iter().map(|fill| fill.units).sum();
            let value: Decimal = group.iter().map(|fill| fill.price * Decimal::from(fill.units)).sum();
            let price = if units == 0 { Decimal::ZERO } else { (value / Decimal::from(units)).round_dp(2) };
            let lots = first.lot_size.filter(|size| *size > 0 && units.is_multiple_of(*size)).map(|size| units / size);
            json!({
                "contract": format!("{instrument} {} {} {}", first.expiry.strftime("%-d %b"), first.strike.normalize(), first.option.as_str()),
                "symbol": first.symbol,
                "side": side.as_str(),
                "units": units,
                "lots": lots,
                "orders": group.len(),
                "price": price,
            })
        })
        .collect()
}

fn planned_json(order: &PlannedOrder) -> Value {
    json!({
        "symbol": order.contract.symbol,
        "option": order.contract.option_type().as_str(),
        "side": order.side.as_str(),
        "child": order.child_number,
        "units": order.units,
    })
}

/// The reply a closed channel cannot take is dropped: the asker has gone.
pub(super) fn answer<T>(reply: oneshot::Sender<T>, value: T) {
    let _ = reply.send(value);
}

/// "The broker rejected ...": a sentence's first letter in capitals.
fn capitalised(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// When the next tick is due after the tick worked out at `ticked_at`, which ended at `now`. Timers, the watch and max
/// loss are checked every second (PICK 16), so the next tick is at the whole second after the tick's own: a tick that
/// ran past that second (or a clock moved on meanwhile) is followed at once by the tick of the second it is now, not a
/// second later (K-40). A clock set back meanwhile is followed.
fn next_tick_after(ticked_at: Timestamp, now: Timestamp) -> Timestamp {
    second_after(ticked_at).min(second_after(now))
}

/// The whole second after `at`.
fn second_after(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second().saturating_add(1)).unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Timestamp {
        format!("2026-12-14T{time}Z").parse().unwrap()
    }

    #[test]
    fn pick_16_after_a_short_tick_the_next_one_is_at_the_next_whole_second() {
        assert_eq!(next_tick_after(at("07:33:00"), at("07:33:00.040")), at("07:33:01"));
        assert_eq!(next_tick_after(at("07:33:00.950"), at("07:33:00.990")), at("07:33:01"));
    }

    #[test]
    fn k40_a_tick_that_ran_past_the_next_second_is_followed_at_once_by_the_tick_of_the_second_it_is_now() {
        // 13:03:00 IST's tick ended at 13:03:30.020: the next tick is due at 13:03:01, which has passed, so it runs at
        // once, at 13:03:30; the next one after that is at 13:03:31.
        let next = next_tick_after(at("07:33:00"), at("07:33:30.020"));
        assert_eq!(next, at("07:33:01"));
        assert!(next <= at("07:33:30.020"));
        assert_eq!(next_tick_after(at("07:33:30.020"), at("07:33:30.060")), at("07:33:31"));
    }

    #[test]
    fn a_clock_set_back_during_a_tick_is_followed() {
        assert_eq!(next_tick_after(at("07:33:00"), at("06:33:00.500")), at("06:33:01"));
    }
}
