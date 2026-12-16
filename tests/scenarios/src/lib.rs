//! Scenario simulation suite (addendum G.4). A replay walks one strategy run through whole trading days with the real
//! trading rules and a pretend broker, and records every event, signal light and order, so a test can check a day's
//! outcome end to end.
//!
//! The replay follows the contract the rules expect from the engine:
//! - each message goes to the run when it is received; one kept while the market was closed goes to the run again
//!   at the next 09:15 (rule A9);
//! - every 30 seconds the timers (hedge sale, roll, hedge buy) and the missing-signal watch are checked; the rules
//!   themselves decide whether anything is due;
//! - each step the run starts is sent at once, and the pretend broker fills it at once, unless the scenario scripted
//!   a failure for it.
//!
//! This is the start of the suite: prices, the margin check and the broker's fill reports arrive with their briefs.

use std::collections::VecDeque;

use domain::expiry::expiry_for_new_trade;
use domain::hedge::HedgeSettings;
use domain::market_time::{MarketMoment, TradingCalendar};
use domain::orders::{ChildOrder, ContractSize, legs_to_close, legs_to_open, plan_orders};
use domain::run::{Filled, OrderGate, Run, RunEvent, RunState, RunStatus, Step, StepFailure, Transition};
use domain::side::Side;
use domain::watch::{SignalWatch, WatchSettings, check_signals};
use jiff::civil::{Date, Time};
use jiff::{SignedDuration, Timestamp};

/// How often the replay checks the timers and the missing-signal watch.
pub const TICK: SignedDuration = SignedDuration::from_secs(30);

/// The fixed setup of one replay.
#[derive(Debug, Clone)]
pub struct Scenario {
    pub calendar: TradingCalendar,
    /// The expiries in the day's instrument list.
    pub expiries: Vec<Date>,
    pub contract: ContractSize,
    /// The run's quantity in lots.
    pub lots: u32,
    pub hedge: HedgeSettings,
    pub roll_at: Time,
    /// The run's missing-signal watch, or `None` when a scenario is not about it.
    pub watch: Option<WatchSettings>,
}

/// Something that happens during a replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A message from the run's strategy, received at that moment.
    Message(Side),
    /// The max loss check says the limit is reached.
    MaxLossReached,
    StopAndSquareOff,
    Pause,
    Resume,
    /// The kill switch changes to this gate.
    Gate(OrderGate),
    /// The next step the run starts fails this way at the pretend broker.
    FailNextStep(StepFailure),
}

/// The run's signal light (plan p.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Green,
    Red,
}

/// A step sent to the pretend broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub at: Timestamp,
    pub step: Step,
    /// The expiry used by a step that opens something: the expiry a new trade uses that day (rules C1, C5).
    pub expiry: Option<Date>,
    /// The child orders of a step that opens or closes both legs, in sending order (rules D1-D5).
    pub orders: Vec<ChildOrder>,
}

/// One line of a replay's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    /// A run event (timer checks that found nothing to do are left out), with the state and status after it.
    Event {
        at: Timestamp,
        event: RunEvent,
        state: RunState,
        status: RunStatus,
    },
    Sent(Sent),
    /// The signal light changed.
    Light {
        at: Timestamp,
        light: Light,
    },
}

/// What a replay produced.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub run: Run,
    pub records: Vec<Record>,
}

impl Outcome {
    /// The steps sent, in order.
    pub fn sent(&self) -> Vec<&Sent> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::Sent(sent) => Some(sent),
                _ => None,
            })
            .collect()
    }

    /// The run's events, in order.
    pub fn events(&self) -> Vec<(Timestamp, RunEvent)> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::Event { at, event, .. } => Some((*at, *event)),
                _ => None,
            })
            .collect()
    }

    /// The signal light's changes, in order.
    pub fn lights(&self) -> Vec<(Timestamp, Light)> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::Light { at, light } => Some((*at, *light)),
                _ => None,
            })
            .collect()
    }
}

/// A replay in progress. Build it with [`Replay::new`] and run it with [`Replay::until`].
#[derive(Debug)]
pub struct Replay {
    scenario: Scenario,
    run: Run,
    gate: OrderGate,
    now: Timestamp,
    inputs: VecDeque<(Timestamp, Input)>,
    kept: Option<Side>,
    last_message_at: Option<Timestamp>,
    watching_since: Timestamp,
    light: Light,
    failures: VecDeque<StepFailure>,
    records: Vec<Record>,
}

impl Replay {
    /// A new run, started at `started_at` and holding nothing, with the scenario's inputs (in any order).
    pub fn new(
        scenario: Scenario,
        started_at: Timestamp,
        inputs: impl IntoIterator<Item = (Timestamp, Input)>,
    ) -> Self {
        let mut inputs: Vec<(Timestamp, Input)> = inputs.into_iter().collect();
        inputs.sort_by_key(|(at, _)| *at);
        Self {
            scenario,
            run: Run::new(),
            gate: OrderGate::Open,
            now: started_at,
            inputs: inputs.into(),
            kept: None,
            last_message_at: None,
            watching_since: started_at,
            light: Light::Green,
            failures: VecDeque::new(),
            records: Vec::new(),
        }
    }

    /// Replays every tick from the start up to and including `end`.
    pub fn until(mut self, end: Timestamp) -> Outcome {
        while self.now <= end {
            self.tick();
            self.now += TICK;
        }
        Outcome { run: self.run, records: self.records }
    }

    fn moment(&self, at: Timestamp) -> MarketMoment {
        self.scenario.calendar.moment(at)
    }

    fn tick(&mut self) {
        let now = self.now;
        let moment = self.moment(now);
        if moment.is_market_open()
            && let Some(side) = self.kept.take()
        {
            let transition = self.run.on_signal(side, &moment, self.gate);
            self.apply(transition, now);
        }
        while let Some((at, input)) = self.inputs.front().copied().filter(|(at, _)| *at <= now) {
            self.inputs.pop_front();
            self.input(at, input);
        }
        let hedge = self.scenario.hedge;
        let sell = self.run.on_hedge_sell_time(&moment, &hedge);
        self.apply(sell, now);
        let roll = self.run.on_roll_time(&moment, self.scenario.roll_at, self.gate);
        self.apply(roll, now);
        let buy = self.run.on_hedge_buy_time(&moment, &hedge, self.gate);
        self.apply(buy, now);
        self.watch(&moment);
    }

    fn input(&mut self, at: Timestamp, input: Input) {
        let moment = self.moment(at);
        let transition = match input {
            Input::Message(side) => {
                self.last_message_at = Some(at);
                let transition = self.run.on_signal(side, &moment, self.gate);
                if transition.event == RunEvent::MessageKept {
                    self.kept = Some(side);
                }
                transition
            }
            Input::MaxLossReached => self.run.on_max_loss_reached(),
            Input::StopAndSquareOff => self.run.stop_and_square_off(),
            Input::Pause => self.run.pause(),
            Input::Resume => {
                self.watching_since = at;
                self.run.resume()
            }
            Input::Gate(gate) => {
                self.gate = gate;
                self.run.on_new_orders_stopped(gate)
            }
            Input::FailNextStep(failure) => {
                self.failures.push_back(failure);
                return;
            }
        };
        self.apply(transition, at);
    }

    /// The missing-signal watch (rules F1-F5): only while the run follows messages.
    fn watch(&mut self, moment: &MarketMoment) {
        let Some(settings) = self.scenario.watch else {
            return;
        };
        if self.run.status() != RunStatus::Following {
            return;
        }
        let verdict = check_signals(self.last_message_at, self.watching_since, moment, &settings);
        let light = match verdict {
            SignalWatch::MarketClosed => return,
            SignalWatch::OnTime => Light::Green,
            SignalWatch::Late { .. } | SignalWatch::SquareOffDue { .. } => Light::Red,
        };
        if light != self.light {
            self.light = light;
            self.records.push(Record::Light { at: moment.at, light });
        }
        if let SignalWatch::SquareOffDue { .. } = verdict {
            let transition = self.run.on_signals_missing();
            self.apply(transition, moment.at);
        }
    }

    /// Records a transition and carries out its steps with the pretend broker, one after the other.
    fn apply(&mut self, transition: Transition, at: Timestamp) {
        let mut transition = transition;
        loop {
            if !matches!(transition.event, RunEvent::NothingToDo(_)) {
                let (state, status) = (transition.run.state(), transition.run.status());
                self.records.push(Record::Event { at, event: transition.event, state, status });
            }
            self.run = transition.run;
            let Some(step) = transition.start else {
                return;
            };
            let moment = self.moment(at);
            let expiry = self.send(step, &moment);
            transition = match self.failures.pop_front() {
                Some(failure) => self.run.on_step_failed(failure),
                None => self.run.on_step_filled(filled(step, expiry), &moment, &self.scenario.hedge, self.gate),
            };
        }
    }

    /// Sends `step` to the pretend broker and records it. Returns the expiry it opened in, if it opens something.
    fn send(&mut self, step: Step, moment: &MarketMoment) -> Option<Date> {
        let expiry = match step {
            Step::OpenLegs(_) | Step::BuyHedge(_) => {
                let choice = expiry_for_new_trade(moment.date, &self.scenario.expiries, &self.scenario.calendar);
                Some(choice.expect("the scenario lists an expiry for every new trade").expiry)
            }
            _ => None,
        };
        let legs = match step {
            Step::OpenLegs(direction) => Some(legs_to_open(direction)),
            Step::CloseLegs(direction) => Some(legs_to_close(direction)),
            _ => None,
        };
        let orders = legs.map_or_else(Vec::new, |legs| {
            plan_orders(legs, self.scenario.lots, self.scenario.contract)
                .expect("the scenario's quantity can be planned")
        });
        self.records.push(Record::Sent(Sent { at: moment.at, step, expiry, orders }));
        expiry
    }
}

/// The fill the pretend broker reports when every order of `step` filled.
fn filled(step: Step, expiry: Option<Date>) -> Filled {
    match step {
        Step::OpenLegs(_) => Filled::LegsOpened { expiry: expiry.expect("opening legs always has an expiry") },
        Step::CloseLegs(_) => Filled::LegsClosed,
        Step::CloseLoneLeg(_) => Filled::LoneLegClosed,
        Step::BuyHedge(_) => Filled::HedgeBought,
        Step::SellHedge => Filled::HedgeSold,
        Step::CloseLeftovers => Filled::LeftoversClosed,
    }
}
