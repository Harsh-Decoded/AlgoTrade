//! A run's saved record (brief ALG-8 G3): the rules' state ([`Run`]) and what the engine keeps beside it (the
//! contracts held, the opening prepared for the operation under way, the start gate, the signal card, the waits).
//! It is rewritten with every change, so a restart starts from it.

use domain::instruments::OptionContract;
use domain::orders::{ContractSize, OptionType};
use domain::run::{
    Attention, Hedge, Legs, Operation, PauseReason, Run, RunSnapshot, RunStatus, SquareOffReason, Step, StopReason,
    WorkSnapshot,
};
use domain::side::{Direction, Side};
use domain::start::StartGate;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brokers::xts::{InstrumentRef, Segment};

/// A contract the run trades, as the day's list gave it when its orders were planned. Held contracts keep these
/// details, so they can be closed even if a later list no longer holds them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    /// `NSEFO` or `BSEFO`.
    pub segment: String,
    pub instrument_id: u64,
    pub symbol: String,
    pub expiry: Date,
    pub strike: Decimal,
    /// `call` or `put`.
    pub option: String,
    pub lot_size: u32,
    pub freeze_quantity: u32,
}

impl Contract {
    pub fn of(contract: &OptionContract, segment: Segment) -> Self {
        Self {
            segment: segment.name().to_owned(),
            instrument_id: contract.instrument_id,
            symbol: contract.symbol.clone(),
            expiry: contract.expiry,
            strike: contract.strike,
            option: option_name(contract.option).to_owned(),
            lot_size: contract.size.lot_size,
            freeze_quantity: contract.size.freeze_quantity,
        }
    }

    pub fn segment(&self) -> Option<Segment> {
        Segment::from_name(&self.segment)
    }

    pub fn instrument(&self) -> Option<InstrumentRef> {
        self.segment().map(|segment| InstrumentRef { segment, instrument_id: self.instrument_id })
    }

    pub fn option_type(&self) -> OptionType {
        if self.option == "put" { OptionType::Put } else { OptionType::Call }
    }

    pub const fn size(&self) -> ContractSize {
        ContractSize { lot_size: self.lot_size, freeze_quantity: self.freeze_quantity }
    }

    /// Such as "NIFTY 29 Dec 24250 CE".
    pub fn short_name(&self, instrument: &str) -> String {
        format!(
            "{instrument} {} {} {}",
            self.expiry.strftime("%-d %b"),
            self.strike.normalize(),
            self.option_type().as_str()
        )
    }
}

pub const fn option_name(option: OptionType) -> &'static str {
    match option {
        OptionType::Call => "call",
        OptionType::Put => "put",
    }
}

/// The two legs the run holds (both filled, rule A3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldLegs {
    pub call: Contract,
    pub put: Contract,
    /// Units of each leg, as filled.
    pub units: u32,
    pub lots: u32,
    /// The margin calculator's figure when the legs were opened (E8, PICK 23); `None` when it gave none (rule Y3).
    pub margin: Option<Decimal>,
}

/// The hedge the run holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldHedge {
    pub contract: Contract,
    pub units: u32,
    pub lots: u32,
    pub margin: Option<Decimal>,
}

/// What the opening of the operation under way was prepared with (brief ALG-8 C5): its contracts, chosen before any
/// order went out, and the margin it needed when the calculator gave a figure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Prepared {
    Legs { call: Contract, put: Contract, lots: u32, units: u32, margin: Option<Decimal>, intent_id: uuid::Uuid },
    Hedge { contract: Contract, lots: u32, units: u32, margin: Option<Decimal>, intent_id: uuid::Uuid },
}

impl Prepared {
    pub const fn margin(&self) -> Option<Decimal> {
        match self {
            Prepared::Legs { margin, .. } | Prepared::Hedge { margin, .. } => *margin,
        }
    }
}

/// The open trade (brief ALG-8 E2, E3): from the entry's fills until the position is squared off; a roll is not a new
/// trade. Its P&L comes from the run's trades (brief ALG-8b E2, F1; `domain::trades::RunTrades`), so a record saved by
/// part 8a with the run's booked P&L at the entry still reads: that figure is no longer used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTrade {
    pub direction: String,
    pub entered_at: Timestamp,
    /// Spot when the entry's legs were filled (PICK 19); `None` if spot had no price then.
    pub entry_spot: Option<Decimal>,
}

/// The newest message the run got, for its signal card (brief ALG-8 I1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastMessage {
    pub side: String,
    pub side_since: Timestamp,
    pub side_since_price: Decimal,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
    pub decision_id: i64,
}

/// A message that arrived while the market was closed: matched at the next 09:15 (rule B5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptMessage {
    pub side: String,
    pub decision_id: i64,
    pub alert_id: uuid::Uuid,
    pub received_at: Timestamp,
}

/// Everything the engine saves for a run beside the rules' state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extras {
    /// `None`: the start setting lets every side in; otherwise a side must have begun at or after this time
    /// (brief ALG-8 A6, PICK 3) until the first one does.
    pub waits_for_side_begun_from: Option<Timestamp>,
    pub legs: Option<HeldLegs>,
    pub hedge: Option<HeldHedge>,
    pub prepared: Vec<Prepared>,
    /// The decision number of the operation under way.
    pub decision_id: Option<i64>,
    /// PICK 40: a roll that found no strike waits for the run's next message.
    pub roll_waits_for_message: bool,
    /// I3: a change not made for want of fresh prices keeps the light red until the next message.
    pub not_placed_at: Option<Timestamp>,
    pub trade: Option<OpenTrade>,
    pub last_message: Option<LastMessage>,
    pub kept_message: Option<KeptMessage>,
    /// When the missing-signal watch counts from (the start, a resume or the start-up; PICK 16).
    pub watching_since: Option<Timestamp>,
    /// Q-17 for the hedge buy: one not placed (or refused for margin) waits for the run's next message or a resume.
    #[serde(default)]
    pub hedge_buy_waits_for_message: bool,
    /// The trace id of the operation under way, shared by its decision, intents, orders and fills.
    #[serde(default)]
    pub trace_id: Option<uuid::Uuid>,
    /// Modify's new settings (rule F2): saved once the run has squared off, then the run starts again.
    #[serde(default)]
    pub pending_settings: Option<super::settings::PendingSettings>,
    /// The instrument's lot size in the last list the run saw: a change alerts (rule A4).
    #[serde(default)]
    pub lot_size_seen: Option<u32>,
    /// What the run had booked, every mode counted, when its mode last changed (brief ALG-9 B5): its money since start
    /// counts from there.
    #[serde(default)]
    pub booked_before: Option<rust_decimal::Decimal>,
}

impl Extras {
    pub fn start_gate(&self) -> StartGate {
        match self.waits_for_side_begun_from {
            None => StartGate::Open,
            Some(at) => StartGate::WaitsForSideBegunFrom(at),
        }
    }

    /// The contracts the run holds, which always stream (brief ALG-8 J2).
    pub fn held_contracts(&self) -> Vec<&Contract> {
        let legs = self.legs.iter().flat_map(|legs| [&legs.call, &legs.put]);
        let hedge = self.hedge.iter().map(|hedge| &hedge.contract);
        let prepared = self.prepared.iter().flat_map(|prepared| match prepared {
            Prepared::Legs { call, put, .. } => vec![call, put],
            Prepared::Hedge { contract, .. } => vec![contract],
        });
        legs.chain(hedge).chain(prepared).collect()
    }

    /// The margin of each thing the run holds or is opening: its legs, its hedge, and an opening being filled; `None`
    /// for one the calculator gave no figure for.
    fn margins(&self) -> impl Iterator<Item = Option<Decimal>> {
        let legs = self.legs.iter().map(|legs| legs.margin);
        let hedge = self.hedge.iter().map(|hedge| hedge.margin);
        legs.chain(hedge).chain(self.prepared.iter().map(Prepared::margin))
    }

    /// The margin the run blocks on its account's paper ledger (E8). What was opened without a figure blocks nothing
    /// (rule Y3).
    pub fn margin_blocked(&self) -> Decimal {
        self.margins().flatten().sum()
    }

    /// Whether something the run holds or is opening went ahead without a margin figure (rule Y3).
    pub fn margin_not_known(&self) -> bool {
        self.margins().any(|margin| margin.is_none())
    }

    /// The prepared legs of the opening under way, if any.
    pub fn prepared_legs(&self) -> Option<&Prepared> {
        self.prepared.iter().find(|prepared| matches!(prepared, Prepared::Legs { .. }))
    }

    /// The prepared hedge of the opening under way, if any.
    pub fn prepared_hedge(&self) -> Option<&Prepared> {
        self.prepared.iter().find(|prepared| matches!(prepared, Prepared::Hedge { .. }))
    }
}

/// A run's whole saved state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub run: Run,
    pub extras: Extras,
}

/// The JSON stored in `run_record.state`.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    status: String,
    legs: Option<SavedLegs>,
    hedge: Option<SavedHedge>,
    work: Option<SavedWork>,
    attention: Option<String>,
    extras: Extras,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedLegs {
    direction: String,
    expiry: Date,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedHedge {
    protects: String,
    bought_on: Date,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedWork {
    operation: String,
    current: String,
    next: Vec<String>,
}

impl RunRecord {
    pub fn to_json(&self) -> Value {
        let snapshot = self.run.snapshot();
        let saved = Saved {
            status: status_text(snapshot.status),
            legs: match snapshot.legs {
                Legs::None => None,
                Legs::Held { direction, expiry } => {
                    Some(SavedLegs { direction: direction.as_str().to_owned(), expiry })
                }
            },
            hedge: match snapshot.hedge {
                Hedge::None => None,
                Hedge::Held { protects, bought_on } => {
                    Some(SavedHedge { protects: protects.as_str().to_owned(), bought_on })
                }
            },
            work: snapshot.work.map(|work| SavedWork {
                operation: operation_text(work.operation),
                current: step_text(work.current),
                next: work.next.into_iter().map(step_text).collect(),
            }),
            attention: snapshot.attention.map(|attention| attention.as_str().to_owned()),
            extras: self.extras.clone(),
        };
        serde_json::to_value(saved).unwrap_or(Value::Null)
    }

    /// Reads a saved record back; `Err` names what could not be read (the run then needs attention, rule G1).
    pub fn from_json(value: Value) -> Result<Self, String> {
        let saved: Saved = serde_json::from_value(value).map_err(|e| format!("the saved record is unreadable: {e}"))?;
        let bad = |what: &str, text: &str| format!("the saved record has an unknown {what} \"{text}\"");
        let status = parse_status(&saved.status).ok_or_else(|| bad("status", &saved.status))?;
        let legs = match saved.legs {
            None => Legs::None,
            Some(legs) => Legs::Held {
                direction: parse_direction(&legs.direction).ok_or_else(|| bad("direction", &legs.direction))?,
                expiry: legs.expiry,
            },
        };
        let hedge = match saved.hedge {
            None => Hedge::None,
            Some(hedge) => Hedge::Held {
                protects: parse_direction(&hedge.protects).ok_or_else(|| bad("direction", &hedge.protects))?,
                bought_on: hedge.bought_on,
            },
        };
        let work = match saved.work {
            None => None,
            Some(work) => Some(WorkSnapshot {
                operation: parse_operation(&work.operation).ok_or_else(|| bad("operation", &work.operation))?,
                current: parse_step(&work.current).ok_or_else(|| bad("step", &work.current))?,
                next: work
                    .next
                    .iter()
                    .map(|step| parse_step(step).ok_or_else(|| bad("step", step)))
                    .collect::<Result<_, _>>()?,
            }),
        };
        let attention = match saved.attention {
            None => None,
            Some(text) => Some(parse_attention(&text).ok_or_else(|| bad("attention", &text))?),
        };
        let run = Run::restore(RunSnapshot { status, legs, hedge, work, attention });
        Ok(Self { run, extras: saved.extras })
    }
}

pub fn status_text(status: RunStatus) -> String {
    match status {
        RunStatus::Following => "following".to_owned(),
        RunStatus::Paused(reason) => format!("paused:{}", reason.as_str()),
        RunStatus::Stopped(reason) => format!("stopped:{}", reason.as_str()),
    }
}

fn parse_status(text: &str) -> Option<RunStatus> {
    if text == "following" {
        return Some(RunStatus::Following);
    }
    if let Some(reason) = text.strip_prefix("paused:") {
        return PAUSE_REASONS.into_iter().find(|r| r.as_str() == reason).map(RunStatus::Paused);
    }
    let reason = text.strip_prefix("stopped:")?;
    [StopReason::ByOwner, StopReason::MaxLoss].into_iter().find(|r| r.as_str() == reason).map(RunStatus::Stopped)
}

const PAUSE_REASONS: [PauseReason; 7] = [
    PauseReason::ByOwner,
    PauseReason::OrderFailed,
    PauseReason::MarginShort,
    PauseReason::MarginNotChecked,
    PauseReason::SignalsMissing,
    PauseReason::PositionsChecked,
    PauseReason::Modifying,
];

const SQUARE_OFF_REASONS: [SquareOffReason; 8] = [
    SquareOffReason::FlatSignal,
    SquareOffReason::OppositeSignal,
    SquareOffReason::SignalsMissing,
    SquareOffReason::MaxLoss,
    SquareOffReason::ByOwner,
    SquareOffReason::NewOrdersStopped,
    SquareOffReason::LegFailed,
    SquareOffReason::Modify,
];

const ATTENTIONS: [Attention; 11] = [
    Attention::SquareOffNotConfirmed,
    Attention::LoneLegNotClosed,
    Attention::HedgeNotConfirmed,
    Attention::OrdersUnclear,
    Attention::UnexpectedReport,
    Attention::OrdersOutAtRestart,
    Attention::RecordNotMatched,
    Attention::SettledAtExpiry,
    Attention::LeftToSettlement,
    Attention::BrokerDiffers,
    Attention::SessionEnded,
];

/// A square-off reason as stored ([`SquareOffReason::as_str`]).
pub fn parse_square_off_reason(text: &str) -> Option<SquareOffReason> {
    SQUARE_OFF_REASONS.into_iter().find(|reason| reason.as_str() == text)
}

fn parse_attention(text: &str) -> Option<Attention> {
    ATTENTIONS.into_iter().find(|attention| attention.as_str() == text)
}

pub fn parse_direction(text: &str) -> Option<Direction> {
    Direction::of(Side::parse(text).ok()?)
}

/// An operation as saved; unlike [`Operation::as_str`] it keeps the square-off's reason and the roll's direction.
pub fn operation_text(operation: Operation) -> String {
    match operation {
        Operation::SquareOff(reason) => format!("square_off:{}", reason.as_str()),
        Operation::Roll(direction) => format!("roll:{}", direction.as_str()),
        other => other.as_str().to_owned(),
    }
}

fn parse_operation(text: &str) -> Option<Operation> {
    if let Some(reason) = text.strip_prefix("square_off:") {
        return SQUARE_OFF_REASONS.into_iter().find(|r| r.as_str() == reason).map(Operation::SquareOff);
    }
    if let Some(direction) = text.strip_prefix("roll:") {
        return parse_direction(direction).map(Operation::Roll);
    }
    let all = [
        Operation::Enter(Direction::Long),
        Operation::Enter(Direction::Short),
        Operation::Reverse(Direction::Long),
        Operation::Reverse(Direction::Short),
        Operation::BuyHedge,
        Operation::SellHedge,
    ];
    all.into_iter().find(|operation| operation.as_str() == text)
}

pub fn step_text(step: Step) -> String {
    match step {
        Step::OpenLegs(direction)
        | Step::CloseLegs(direction)
        | Step::CloseLoneLeg(direction)
        | Step::BuyHedge(direction) => {
            format!("{}:{}", step.as_str(), direction.as_str())
        }
        Step::SellHedge | Step::CloseLeftovers => step.as_str().to_owned(),
    }
}

fn parse_step(text: &str) -> Option<Step> {
    match text.split_once(':') {
        None => [Step::SellHedge, Step::CloseLeftovers].into_iter().find(|step| step.as_str() == text),
        Some((name, direction)) => {
            let direction = parse_direction(direction)?;
            [
                Step::OpenLegs(direction),
                Step::CloseLegs(direction),
                Step::CloseLoneLeg(direction),
                Step::BuyHedge(direction),
            ]
            .into_iter()
            .find(|step| step.as_str() == name)
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::market_time::{TradingCalendar, ist_timestamp};
    use domain::run::{Filled, OrderGate};
    use jiff::civil::{date, time};

    use super::*;

    #[test]
    fn g3_a_record_with_work_in_progress_reads_back_as_it_was_saved() {
        let calendar = TradingCalendar::new([]);
        let moment = calendar.moment(ist_timestamp(date(2026, 12, 15), time(10, 1, 2, 0)));
        let hedge = domain::hedge::HedgeSettings::default();
        let entered = Run::new().on_signal(Side::Long, &moment, OrderGate::Open).run;
        let held = entered
            .on_step_filled(Filled::LegsOpened { expiry: date(2026, 12, 29) }, &moment, &hedge, OrderGate::Open)
            .run;
        let reversing = held.on_signal(Side::Short, &moment, OrderGate::Open).run;
        let extras = Extras { decision_id: Some(5091), roll_waits_for_message: true, ..Extras::default() };
        let record = RunRecord { run: reversing.clone(), extras };
        let read = RunRecord::from_json(record.to_json()).unwrap();
        assert_eq!(read, record);
        let stopped = RunRecord { run: held.stop_and_square_off().run, extras: Extras::default() };
        assert_eq!(RunRecord::from_json(stopped.to_json()).unwrap(), stopped);
    }

    #[test]
    fn g1_a_record_that_cannot_be_read_says_why() {
        let mut json = RunRecord { run: Run::new(), extras: Extras::default() }.to_json();
        json["status"] = Value::String("dozing".to_owned());
        assert!(RunRecord::from_json(json).unwrap_err().contains("dozing"));
    }
}
