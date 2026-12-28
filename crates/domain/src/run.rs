//! Strategy run states and "match the side" (plan p.8-10 and p.18-20, decisions 6, 14, 18, 19 and 20; addendum C.2,
//! C.3, C.13 and C.14; brief ALG-4 A1-A13 and E1-E5, decision 0026).
//!
//! A run is a small state machine. Each input (a message, a fill, a failure, a timer, an owner's action) gives a
//! [`Transition`]: the run's next state, the event to log and, when orders are needed, the [`Step`] the engine must
//! carry out next. The engine sends that step's orders, waits until the broker confirms them, and reports back with
//! [`Run::on_step_filled`] or [`Run::on_step_failed`]; only then does the next step start (rule A6). Paper and live
//! use these same rules; only the broker adapter differs (addendum C.11).

use jiff::civil::{Date, Time};

use crate::expiry::is_roll_due;
use crate::hedge::{HedgeMode, HedgeSettings};
use crate::market_time::MarketMoment;
use crate::side::{Direction, Side};

/// Whether a run follows its strategy's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Following,
    Paused(PauseReason),
    /// A stopped run opens nothing more.
    Stopped(StopReason),
}

impl RunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            RunStatus::Following => "following",
            RunStatus::Paused(_) => "paused",
            RunStatus::Stopped(_) => "stopped",
        }
    }
}

/// Why a run is paused. It stays paused until the owner resumes it (plan p.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseReason {
    /// The owner pressed "Pause signals".
    ByOwner,
    /// A leg was rejected or did not fill (safety rules 3-5).
    OrderFailed,
    /// The margin check found too little margin, so no order was sent (safety rule 1).
    MarginShort,
    /// The broker did not answer the margin check at all: its session has ended, or a live run's margin available could
    /// not be read, so no order was sent (brief ALG-8 C6, PICK 11). A calculator that gives no figure does not pause a
    /// run (decision 0047).
    MarginNotChecked,
    /// Messages stayed missing past the square-off limit (rule F3).
    SignalsMissing,
    /// The owner checked the run's positions (brief ALG-8 F4, PICK 27): it waits for Resume or Stop & square off.
    PositionsChecked,
    /// The owner's Modify is squaring the run off; the engine then saves the new settings and starts it again (flow
    /// answer 8; brief ALG-8 F2, PICK 26).
    Modifying,
}

impl PauseReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            PauseReason::ByOwner => "by_owner",
            PauseReason::OrderFailed => "order_failed",
            PauseReason::MarginShort => "margin_short",
            PauseReason::MarginNotChecked => "margin_not_checked",
            PauseReason::SignalsMissing => "signals_missing",
            PauseReason::PositionsChecked => "positions_checked",
            PauseReason::Modifying => "modifying",
        }
    }
}

/// Why a run stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The owner pressed "Stop & square off".
    ByOwner,
    /// The loss reached the run's max loss (safety rule 8).
    MaxLoss,
}

impl StopReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            StopReason::ByOwner => "by_owner",
            StopReason::MaxLoss => "max_loss",
        }
    }
}

/// The two legs the broker has confirmed as filled (rule A3: a position counts as held only when filled).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Legs {
    None,
    Held { direction: Direction, expiry: Date },
}

impl Legs {
    pub const fn direction(self) -> Option<Direction> {
        match self {
            Legs::None => None,
            Legs::Held { direction, .. } => Some(direction),
        }
    }
}

/// The overnight hedge the broker has confirmed as filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hedge {
    None,
    Held { protects: Direction, bought_on: Date },
}

impl Hedge {
    pub const fn is_held(self) -> bool {
        matches!(self, Hedge::Held { .. })
    }

    /// Whether the hedge was bought on `date`: a hedge bought at 15:15 today follows the position's changes until the
    /// close (rule E4); last night's hedge is left alone until its 09:16 sale (rule E5).
    fn was_bought_on(self, date: Date) -> bool {
        matches!(self, Hedge::Held { bought_on, .. } if bought_on == date)
    }
}

/// Why a run cannot tell what it holds. It then opens nothing and acts on nothing until the position is checked
/// (addendum C.13); that check comes with the reconciliation brief.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    /// A square-off was not confirmed, so nothing new was opened (rule A6).
    SquareOffNotConfirmed,
    /// The lone leg of a failed entry could not be squared off (rule A7).
    LoneLegNotClosed,
    /// A hedge order did not fill as planned.
    HedgeNotConfirmed,
    /// Some orders filled partly, or their outcome is unknown (addendum C.9).
    OrdersUnclear,
    /// A fill or a failure was reported that the run did not expect.
    UnexpectedReport,
    /// Orders were out when the app stopped, so what they did is not known (brief ALG-8 G1, PICK 30).
    OrdersOutAtRestart,
    /// The run's record and what the paper ledger holds for it differ (brief ALG-8 G1, G2; plan safety rules 6, 15).
    RecordNotMatched,
    /// A paper line still open at 15:30 on its expiry day was settled at its intrinsic value (brief ALG-8 D8, PICK 17).
    SettledAtExpiry,
    /// A live leg still open at 15:30 on its expiry day is left to the exchange's settlement (brief ALG-9 C14, PICK 108).
    LeftToSettlement,
    /// The broker's net position in a contract the run holds differs from what the account's live runs hold (brief
    /// ALG-9 E1 to E3; Q-23: the owner corrects it in Check positions, never an automatic trade).
    BrokerDiffers,
    /// The broker session ended while the run's live orders were out, so what they did is not known (brief ALG-9 C13,
    /// PICK 107).
    SessionEnded,
}

impl Attention {
    pub const fn as_str(self) -> &'static str {
        match self {
            Attention::SquareOffNotConfirmed => "square_off_not_confirmed",
            Attention::LoneLegNotClosed => "lone_leg_not_closed",
            Attention::HedgeNotConfirmed => "hedge_not_confirmed",
            Attention::OrdersUnclear => "orders_unclear",
            Attention::UnexpectedReport => "unexpected_report",
            Attention::OrdersOutAtRestart => "orders_out_at_restart",
            Attention::RecordNotMatched => "record_not_matched",
            Attention::SettledAtExpiry => "settled_at_expiry",
            Attention::LeftToSettlement => "left_to_settlement",
            Attention::BrokerDiffers => "broker_differs",
            Attention::SessionEnded => "session_ended",
        }
    }
}

/// One group of orders. The engine carries it out and waits until the broker confirms it before the next one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Open both legs in this direction, the Buy order first, in the expiry a new trade uses today and on a freshly
    /// chosen strike.
    OpenLegs(Direction),
    /// Square off both held legs, the Buy order first.
    CloseLegs(Direction),
    /// Sell back the bought leg of an entry in this direction whose sell leg failed (rule A7).
    CloseLoneLeg(Direction),
    /// Buy the overnight hedge of a position in this direction.
    BuyHedge(Direction),
    /// Sell the hedge held.
    SellHedge,
    /// Square off whatever the paper ledger holds for the run, after the owner checked its positions (brief ALG-8 F4):
    /// lines sold short are bought back first, then bought lines are sold.
    CloseLeftovers,
}

impl Step {
    pub const fn as_str(self) -> &'static str {
        match self {
            Step::OpenLegs(_) => "open_legs",
            Step::CloseLegs(_) => "close_legs",
            Step::CloseLoneLeg(_) => "close_lone_leg",
            Step::BuyHedge(_) => "buy_hedge",
            Step::SellHedge => "sell_hedge",
            Step::CloseLeftovers => "close_leftovers",
        }
    }

    /// Whether the step only closes something. Closing steps still run when new orders are stopped or the run is
    /// paused or stopped.
    const fn only_closes(self) -> bool {
        matches!(self, Step::CloseLegs(_) | Step::CloseLoneLeg(_) | Step::SellHedge | Step::CloseLeftovers)
    }
}

/// Why a run squares off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SquareOffReason {
    FlatSignal,
    /// An opposite side arrived while new orders were stopped: the old position closes, nothing new opens (Q-10).
    OppositeSignal,
    SignalsMissing,
    MaxLoss,
    ByOwner,
    /// New orders were stopped during a reverse or a roll, after its old legs had started closing.
    NewOrdersStopped,
    /// An entry's sell leg failed, so its bought leg is squared off (rule A7).
    LegFailed,
    /// The owner's Modify squares the run off before its new settings are saved (flow answer 8).
    Modify,
}

impl SquareOffReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            SquareOffReason::FlatSignal => "flat_signal",
            SquareOffReason::OppositeSignal => "opposite_signal",
            SquareOffReason::SignalsMissing => "signals_missing",
            SquareOffReason::MaxLoss => "max_loss",
            SquareOffReason::ByOwner => "by_owner",
            SquareOffReason::NewOrdersStopped => "new_orders_stopped",
            SquareOffReason::LegFailed => "leg_failed",
            SquareOffReason::Modify => "modify",
        }
    }
}

/// What a run's orders are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Enter(Direction),
    /// Stop-and-reverse into this direction.
    Reverse(Direction),
    SquareOff(SquareOffReason),
    /// The expiry-day roll of a position in this direction (rule C2).
    Roll(Direction),
    BuyHedge,
    SellHedge,
}

impl Operation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Operation::Enter(Direction::Long) => "enter_long",
            Operation::Enter(Direction::Short) => "enter_short",
            Operation::Reverse(Direction::Long) => "reverse_to_long",
            Operation::Reverse(Direction::Short) => "reverse_to_short",
            Operation::SquareOff(_) => "square_off",
            Operation::Roll(_) => "roll",
            Operation::BuyHedge => "buy_hedge",
            Operation::SellHedge => "sell_hedge",
        }
    }
}

/// Whether a timed action still runs while new orders are stopped: the owner picks this in the kill switch dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimedAction {
    StillRuns,
    Stopped,
}

/// The kill switch as it stands for one run (addendum C.14, brief A11). The engine combines the global switch and the
/// run's own switch into this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderGate {
    Open,
    /// Nothing new opens. A Flat signal still squares off and an opposite signal only closes the old position (Q-10);
    /// square-offs for max loss and missing signals still happen; the 15:15 hedge buy and the 13:30 roll run as chosen.
    NewOrdersStopped {
        hedge_buy: TimedAction,
        roll: TimedAction,
    },
}

impl OrderGate {
    /// Whether a hedge buy may go out: always while new orders are allowed, and while stopped if the owner left it on.
    pub const fn allows_hedge_buy(self) -> bool {
        matches!(self, OrderGate::Open | OrderGate::NewOrdersStopped { hedge_buy: TimedAction::StillRuns, .. })
    }

    /// Whether a roll may open its new legs: always while new orders are allowed, and while stopped if the owner left
    /// it on.
    pub const fn allows_roll(self) -> bool {
        matches!(self, OrderGate::Open | OrderGate::NewOrdersStopped { roll: TimedAction::StillRuns, .. })
    }
}

/// What the broker confirmed for the current step: every order of it filled in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filled {
    LegsOpened {
        expiry: Date,
    },
    LegsClosed,
    LoneLegClosed,
    HedgeBought,
    HedgeSold,
    /// Every line the ledger held for the run is squared off (brief ALG-8 F4).
    LeftoversClosed,
}

/// Why the current step did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepFailure {
    /// The margin check found too little margin, so no order of the step was sent (safety rule 1). Reported for a
    /// step that opens (open legs, buy hedge), or for the first step of a reverse or a roll before any of its orders.
    MarginShort,
    /// The orders could not be placed (for example no strike qualified, rule B5), were rejected, or did not fill in
    /// full even after the retries (safety rules 3-5).
    NotFilled(Leftover),
}

/// What a failed step left behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leftover {
    /// No order of the step filled at all.
    Nothing,
    /// Opening legs: the Buy leg filled, in full or in part, and the Sell leg not at all.
    BoughtLegOnly,
    /// Some orders filled partly in another way, or the outcome is not known.
    Unclear,
}

/// The state of a run in words (brief A1; addendum F.7: a position is never shown as held while its orders are
/// pending). The run's [`RunStatus`] (following, paused, stopped) is shown beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Flat,
    EnteringLong,
    Long,
    EnteringShort,
    Short,
    SquaringOff,
    Reversing,
    Rolling,
    NeedsAttention,
}

impl RunState {
    pub const fn as_str(self) -> &'static str {
        match self {
            RunState::Flat => "flat",
            RunState::EnteringLong => "entering_long",
            RunState::Long => "long",
            RunState::EnteringShort => "entering_short",
            RunState::Short => "short",
            RunState::SquaringOff => "squaring_off",
            RunState::Reversing => "reversing",
            RunState::Rolling => "rolling",
            RunState::NeedsAttention => "needs_attention",
        }
    }
}

/// Why a message was not followed (rule A3, A10, addendum C.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    OrdersPending,
    RunPaused,
    RunStopped,
    NeedsAttention,
    NewOrdersStopped,
}

impl IgnoreReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            IgnoreReason::OrdersPending => "orders_pending",
            IgnoreReason::RunPaused => "run_paused",
            IgnoreReason::RunStopped => "run_stopped",
            IgnoreReason::NeedsAttention => "needs_attention",
            IgnoreReason::NewOrdersStopped => "new_orders_stopped",
        }
    }
}

/// Why a timer or an owner's action changed nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NothingReason {
    NotDue,
    NothingHeld,
    OrdersPending,
    NotFollowing,
    NotPaused,
    NeedsAttention,
    RunStopped,
    AlreadyStopped,
    HedgeOff,
    HedgeHeld,
    NoOvernightHedge,
    /// The owner chose in the kill switch dialog that this timed action does not run.
    StoppedByOwnerChoice,
    NothingToStop,
    /// Check positions is for a run that needs attention (brief ALG-8 F4).
    NoAttentionNeeded,
    /// A run starts again only after its Modify has squared it off.
    NotModifying,
}

impl NothingReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            NothingReason::NotDue => "not_due",
            NothingReason::NothingHeld => "nothing_held",
            NothingReason::OrdersPending => "orders_pending",
            NothingReason::NotFollowing => "not_following",
            NothingReason::NotPaused => "not_paused",
            NothingReason::NeedsAttention => "needs_attention",
            NothingReason::RunStopped => "run_stopped",
            NothingReason::AlreadyStopped => "already_stopped",
            NothingReason::HedgeOff => "hedge_off",
            NothingReason::HedgeHeld => "hedge_held",
            NothingReason::NoOvernightHedge => "no_overnight_hedge",
            NothingReason::StoppedByOwnerChoice => "stopped_by_owner_choice",
            NothingReason::NothingToStop => "nothing_to_stop",
            NothingReason::NoAttentionNeeded => "no_attention_needed",
            NothingReason::NotModifying => "not_modifying",
        }
    }
}

/// Why the orders of an opening were not placed (Q-17, brief ALG-8 C4). Nothing was sent, so the run keeps what it
/// holds; it is not paused, and its next message tries again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotPlacedReason {
    /// No strike qualified within 10 seconds of checking on every price update, or the hedge had no spot price (rule
    /// B5, Q-17).
    PricesMissing,
    /// The day's instrument list does not hold what the orders need: the instrument, the expiry, the contracts or a
    /// usable lot size (addendum C.13).
    ContractsMissing,
}

impl NotPlacedReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            NotPlacedReason::PricesMissing => "prices_missing",
            NotPlacedReason::ContractsMissing => "contracts_missing",
        }
    }
}

/// Why the margin check before an opening refused it (safety rule 1; brief ALG-8 C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginRefusal {
    /// The margin needed is more than the margin available.
    Short,
    /// The broker's session has ended, or a live run's margin available could not be read (decision 0047: a calculator
    /// that gives no figure refuses nothing).
    NotChecked,
}

impl MarginRefusal {
    pub const fn pause_reason(self) -> PauseReason {
        match self {
            MarginRefusal::Short => PauseReason::MarginShort,
            MarginRefusal::NotChecked => PauseReason::MarginNotChecked,
        }
    }
}

/// What happened, for the run's event log (addendum D.1, D.2). [`RunEvent::name`] is a stable event name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEvent {
    /// The message's side is what the run already holds (rules A2, A8).
    SideAlreadyHeld,
    MessageIgnored(IgnoreReason),
    /// The message arrived while the market was closed; the engine keeps the latest one and passes it to the run
    /// again at the next open (rule A9).
    MessageKept,
    Started(Operation),
    /// The step's orders filled and the operation goes on.
    StepFilled(Step),
    Finished(Operation),
    /// The current step failed and left nothing open (safety rules 1, 3-5): the run is paused, or stays stopped.
    StepFailed(PauseReason),
    /// An entry's sell leg failed: the bought leg is being squared off and the run is paused (rule A7).
    ClosingLoneLeg,
    /// The 09:16 hedge sale waits until the orders in progress finish.
    HedgeSaleQueued,
    /// New orders were stopped: steps not yet started that would open something were dropped.
    NewOrdersStopped,
    Paused(PauseReason),
    Resumed,
    Stopped(StopReason),
    NeedsAttention(Attention),
    NothingToDo(NothingReason),
    /// The orders of an opening could not be placed: nothing was sent and the run keeps what it holds (Q-17).
    NotPlaced(NotPlacedReason),
    /// The margin check before an opening refused it: nothing was sent, the run keeps what it holds and pauses (safety
    /// rule 1; brief ALG-8 C6).
    MarginRefused(MarginRefusal),
    /// The owner took what the paper ledger holds as the run's record (brief ALG-8 F4).
    PositionTaken,
    /// The run starts again with its new settings after Modify squared it off (flow answer 8).
    Restarted,
}

impl RunEvent {
    /// The stable event name used in logs and stored with the run's history.
    pub const fn name(self) -> &'static str {
        match self {
            RunEvent::SideAlreadyHeld => "run.no_action",
            RunEvent::MessageIgnored(_) => "run.message_ignored",
            RunEvent::MessageKept => "run.message_kept",
            RunEvent::Started(operation) => started_name(operation),
            RunEvent::StepFilled(_) => "run.step_filled",
            RunEvent::Finished(operation) => finished_name(operation),
            RunEvent::StepFailed(_) => "run.step_failed",
            RunEvent::ClosingLoneLeg => "run.closing_lone_leg",
            RunEvent::HedgeSaleQueued => "run.hedge_sale_queued",
            RunEvent::NewOrdersStopped => "run.new_orders_stopped",
            RunEvent::Paused(_) => "run.paused",
            RunEvent::Resumed => "run.resumed",
            RunEvent::Stopped(_) => "run.stopped",
            RunEvent::NeedsAttention(_) => "run.needs_attention",
            RunEvent::NothingToDo(_) => "run.nothing_to_do",
            RunEvent::NotPlaced(_) => "run.not_placed",
            RunEvent::MarginRefused(_) => "run.margin_refused",
            RunEvent::PositionTaken => "run.position_taken",
            RunEvent::Restarted => "run.restarted",
        }
    }

    /// The stable reason code stored with the event, where it has one.
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            RunEvent::SideAlreadyHeld => Some("same_side"),
            RunEvent::MessageIgnored(reason) => Some(reason.as_str()),
            RunEvent::MessageKept => Some("market_closed"),
            RunEvent::Started(Operation::SquareOff(reason)) | RunEvent::Finished(Operation::SquareOff(reason)) => {
                Some(reason.as_str())
            }
            RunEvent::StepFilled(step) => Some(step.as_str()),
            RunEvent::StepFailed(reason) | RunEvent::Paused(reason) => Some(reason.as_str()),
            RunEvent::Stopped(reason) => Some(reason.as_str()),
            RunEvent::NeedsAttention(attention) => Some(attention.as_str()),
            RunEvent::NothingToDo(reason) => Some(reason.as_str()),
            RunEvent::NotPlaced(reason) => Some(reason.as_str()),
            RunEvent::MarginRefused(refusal) => Some(refusal.pause_reason().as_str()),
            _ => None,
        }
    }

    /// Whether the owner is alerted (in the app and on the desktop, decision 0011).
    pub const fn alerts_owner(self) -> bool {
        matches!(
            self,
            RunEvent::StepFailed(_)
                | RunEvent::ClosingLoneLeg
                | RunEvent::Paused(PauseReason::SignalsMissing)
                | RunEvent::Stopped(StopReason::MaxLoss)
                | RunEvent::NeedsAttention(_)
                | RunEvent::NotPlaced(_)
                | RunEvent::MarginRefused(_)
                | RunEvent::Started(Operation::SquareOff(SquareOffReason::SignalsMissing | SquareOffReason::MaxLoss))
        )
    }
}

const fn started_name(operation: Operation) -> &'static str {
    match operation {
        Operation::Enter(Direction::Long) => "run.entering_long",
        Operation::Enter(Direction::Short) => "run.entering_short",
        Operation::Reverse(Direction::Long) => "run.reversing_to_long",
        Operation::Reverse(Direction::Short) => "run.reversing_to_short",
        Operation::SquareOff(_) => "run.squaring_off",
        Operation::Roll(_) => "run.rolling",
        Operation::BuyHedge => "run.buying_hedge",
        Operation::SellHedge => "run.selling_hedge",
    }
}

const fn finished_name(operation: Operation) -> &'static str {
    match operation {
        Operation::Enter(Direction::Long) | Operation::Reverse(Direction::Long) | Operation::Roll(Direction::Long) => {
            "run.held_long"
        }
        Operation::Enter(Direction::Short)
        | Operation::Reverse(Direction::Short)
        | Operation::Roll(Direction::Short) => "run.held_short",
        Operation::SquareOff(_) => "run.flat",
        Operation::BuyHedge => "run.hedge_held",
        Operation::SellHedge => "run.hedge_sold",
    }
}

/// The result of one input: the run's next state, the event to log and the step to start now, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Transition {
    pub run: Run,
    pub event: RunEvent,
    pub start: Option<Step>,
}

/// A run as saved (brief ALG-8 G3): every part of its state, so a restart starts from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSnapshot {
    pub status: RunStatus,
    pub legs: Legs,
    pub hedge: Hedge,
    pub work: Option<WorkSnapshot>,
    pub attention: Option<Attention>,
}

/// The orders in progress as saved: what they are for, the step being carried out and the steps still to come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkSnapshot {
    pub operation: Operation,
    pub current: Step,
    pub next: Vec<Step>,
}

/// Orders in progress: the step being carried out and the steps still to come, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Work {
    operation: Operation,
    current: Step,
    next: Vec<Step>,
}

/// One strategy run's state (addendum C.2). Change it only through the `on_*` methods and the owner's actions, each of
/// which returns a [`Transition`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    status: RunStatus,
    legs: Legs,
    hedge: Hedge,
    work: Option<Work>,
    attention: Option<Attention>,
}

impl Default for Run {
    fn default() -> Self {
        Self::new()
    }
}

impl Run {
    /// A new run: following its strategy and holding nothing. Its first Long or Short message opens that side at once
    /// (rule A5, decision 6).
    pub const fn new() -> Self {
        Self { status: RunStatus::Following, legs: Legs::None, hedge: Hedge::None, work: None, attention: None }
    }

    pub const fn status(&self) -> RunStatus {
        self.status
    }

    pub const fn legs(&self) -> Legs {
        self.legs
    }

    pub const fn hedge(&self) -> Hedge {
        self.hedge
    }

    pub const fn attention(&self) -> Option<Attention> {
        self.attention
    }

    /// The step whose orders are in progress, if any.
    pub fn current_step(&self) -> Option<Step> {
        self.work.as_ref().map(|work| work.current)
    }

    /// The steps that follow the current one, in order.
    pub fn next_steps(&self) -> &[Step] {
        self.work.as_ref().map_or(&[], |work| work.next.as_slice())
    }

    pub fn operation(&self) -> Option<Operation> {
        self.work.as_ref().map(|work| work.operation)
    }

    /// The run's state in words (brief A1). Legs count as held only once filled, so while leg orders are pending the
    /// state says what is under way (addendum F.7); a pending hedge order alone does not change it.
    pub fn state(&self) -> RunState {
        if self.attention.is_some() {
            return RunState::NeedsAttention;
        }
        if let Some(work) = &self.work {
            let is_legs_step = |step: &Step| matches!(step, Step::OpenLegs(_) | Step::CloseLegs(_));
            let legs_pending = is_legs_step(&work.current) || work.next.iter().any(is_legs_step);
            match (work.operation, work.current) {
                (Operation::SquareOff(_), _) | (_, Step::CloseLoneLeg(_)) => return RunState::SquaringOff,
                (Operation::Reverse(_), _) if legs_pending => return RunState::Reversing,
                (Operation::Roll(_), _) if legs_pending => return RunState::Rolling,
                (Operation::Enter(Direction::Long), _) if legs_pending => return RunState::EnteringLong,
                (Operation::Enter(Direction::Short), _) if legs_pending => return RunState::EnteringShort,
                _ => {}
            }
        }
        match self.legs.direction() {
            None => RunState::Flat,
            Some(Direction::Long) => RunState::Long,
            Some(Direction::Short) => RunState::Short,
        }
    }

    /// A message from the run's strategy (rules A2-A5, A9-A11). The side is used as received (rule A13). The last
    /// candle's message is still traded until 15:32; later ones are kept for the next open (brief ALG-24 N9).
    pub fn on_signal(&self, side: Side, moment: &MarketMoment, gate: OrderGate) -> Transition {
        if let Some(reason) = self.reason_to_ignore_messages() {
            return self.unchanged(RunEvent::MessageIgnored(reason));
        }
        if !moment.takes_messages() {
            return self.unchanged(RunEvent::MessageKept);
        }
        let operation = match (self.legs.direction(), Direction::of(side)) {
            (None, None) => return self.unchanged(RunEvent::SideAlreadyHeld),
            (Some(held), Some(wanted)) if held == wanted => return self.unchanged(RunEvent::SideAlreadyHeld),
            (None, Some(wanted)) => Operation::Enter(wanted),
            (Some(_), None) => Operation::SquareOff(SquareOffReason::FlatSignal),
            (Some(_), Some(wanted)) => Operation::Reverse(wanted),
        };
        let operation = match (gate, operation) {
            (OrderGate::NewOrdersStopped { .. }, Operation::Enter(_)) => {
                return self.unchanged(RunEvent::MessageIgnored(IgnoreReason::NewOrdersStopped));
            }
            (OrderGate::NewOrdersStopped { .. }, Operation::Reverse(_)) => {
                Operation::SquareOff(SquareOffReason::OppositeSignal)
            }
            (_, operation) => operation,
        };
        // A hedge bought today follows the change: closed after the old legs, before any new ones (rule E4, PICK 5).
        // Last night's hedge is left alone until its 09:16 sale (rule E5).
        let close = self.legs.direction().map(Step::CloseLegs);
        let sell_hedge = self.hedge.was_bought_on(moment.date).then_some(Step::SellHedge);
        let open = match operation {
            Operation::Enter(direction) | Operation::Reverse(direction) => Some(Step::OpenLegs(direction)),
            _ => None,
        };
        let steps = close.into_iter().chain(sell_hedge).chain(open).collect();
        self.start(operation, steps, RunEvent::SideAlreadyHeld)
    }

    /// The broker confirmed every order of the current step. The run moves on to the next step; when none is left and
    /// the hedge window is open, a run that now holds legs without a hedge buys it ("a new entry buys its hedge once
    /// its legs are filled", rule E4).
    pub fn on_step_filled(
        &self,
        filled: Filled,
        moment: &MarketMoment,
        hedge_settings: &HedgeSettings,
        gate: OrderGate,
    ) -> Transition {
        let Some(work) = &self.work else {
            return self.needs_attention(Attention::UnexpectedReport);
        };
        let mut run = self.clone();
        match (work.current, filled) {
            (Step::OpenLegs(direction), Filled::LegsOpened { expiry }) => run.legs = Legs::Held { direction, expiry },
            (Step::CloseLegs(_), Filled::LegsClosed) => run.legs = Legs::None,
            // The lone leg was never counted as held (rule A3), so nothing held changes.
            (Step::CloseLoneLeg(_), Filled::LoneLegClosed) => {}
            (Step::BuyHedge(protects), Filled::HedgeBought) => {
                run.hedge = Hedge::Held { protects, bought_on: moment.date };
            }
            (Step::SellHedge, Filled::HedgeSold) => run.hedge = Hedge::None,
            (Step::CloseLeftovers, Filled::LeftoversClosed) => {
                run.legs = Legs::None;
                run.hedge = Hedge::None;
            }
            _ => return self.needs_attention(Attention::UnexpectedReport),
        }
        run.advance(work, moment, hedge_settings, gate)
    }

    /// The current step did not complete (safety rules 1, 3, 4 and 5; rules A6, A7). When it left nothing open, or
    /// only an entry's bought leg, the run pauses and alerts ("if something goes wrong, it stops and alerts instead of
    /// guessing", plan p.19); when what it holds is no longer certain, it needs attention.
    pub fn on_step_failed(&self, failure: StepFailure) -> Transition {
        let Some(work) = &self.work else {
            return self.needs_attention(Attention::UnexpectedReport);
        };
        // Safety rule 1: the margin is checked before an entry, a roll or a hedge, so before a step that opens
        // something or before the first step of a reverse or a roll.
        let checks_margin = matches!(work.current, Step::OpenLegs(_) | Step::BuyHedge(_))
            || matches!(
                (work.operation, work.current),
                (Operation::Reverse(_) | Operation::Roll(_), Step::CloseLegs(_))
            );
        match (failure, work.current) {
            (StepFailure::MarginShort, _) if checks_margin => self.after_failure(work, PauseReason::MarginShort, None),
            (StepFailure::NotFilled(Leftover::Nothing), Step::OpenLegs(_) | Step::BuyHedge(_)) => {
                self.after_failure(work, PauseReason::OrderFailed, None)
            }
            (StepFailure::NotFilled(Leftover::BoughtLegOnly), Step::OpenLegs(direction)) => {
                self.after_failure(work, PauseReason::OrderFailed, Some(Step::CloseLoneLeg(direction)))
            }
            (StepFailure::MarginShort, _) => self.needs_attention(Attention::UnexpectedReport),
            (StepFailure::NotFilled(_), Step::CloseLegs(_)) => self.needs_attention(Attention::SquareOffNotConfirmed),
            (StepFailure::NotFilled(_), Step::CloseLoneLeg(_)) => self.needs_attention(Attention::LoneLegNotClosed),
            (StepFailure::NotFilled(_), Step::BuyHedge(_) | Step::SellHedge) => {
                self.needs_attention(Attention::HedgeNotConfirmed)
            }
            (StepFailure::NotFilled(_), Step::OpenLegs(_)) => self.needs_attention(Attention::OrdersUnclear),
            (StepFailure::NotFilled(_), Step::CloseLeftovers) => self.needs_attention(Attention::SquareOffNotConfirmed),
        }
    }

    /// The roll timer (rule C2): on expiry day from the roll time, a position still in the expiring contract is
    /// squared off and the same side is opened in the next expiry. It keeps working while the run is paused (A10).
    /// The engine calls this at the roll time, at start-up and after orders finish, until the contract stops trading at
    /// 15:30. While the owner
    /// has stopped the rolls with new orders (brief ALG-8 F5, PICK 39), the position is only squared off, so nothing is
    /// left to expire; the next message after Allow new orders opens the side again.
    pub fn on_roll_time(&self, moment: &MarketMoment, roll_at: Time, gate: OrderGate) -> Transition {
        if let Some(reason) = self.reason_to_skip_timed_action() {
            return self.unchanged(RunEvent::NothingToDo(reason));
        }
        let Legs::Held { direction, expiry } = self.legs else {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NothingHeld));
        };
        if !is_roll_due(expiry, moment, roll_at) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotDue));
        }
        if self.work.is_some() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::OrdersPending));
        }
        if !gate.allows_roll() {
            let steps = close_everything(Some(direction), self.hedge.was_bought_on(moment.date));
            let operation = Operation::SquareOff(SquareOffReason::NewOrdersStopped);
            return self.start(operation, steps, RunEvent::NothingToDo(NothingReason::NothingHeld));
        }
        let steps = vec![Step::CloseLegs(direction), Step::OpenLegs(direction)];
        self.start(Operation::Roll(direction), steps, RunEvent::NothingToDo(NothingReason::NothingHeld))
    }

    /// The hedge buy timer (rule E1): from the buy time until 15:30, a run holding legs without a hedge buys one.
    /// It keeps working while the run is paused (A10).
    pub fn on_hedge_buy_time(&self, moment: &MarketMoment, settings: &HedgeSettings, gate: OrderGate) -> Transition {
        if settings.mode == HedgeMode::Off {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::HedgeOff));
        }
        if let Some(reason) = self.reason_to_skip_timed_action() {
            return self.unchanged(RunEvent::NothingToDo(reason));
        }
        if !moment.is_timed_action_due(settings.buy_at) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotDue));
        }
        if self.work.is_some() {
            // The run buys it when those orders finish, if the window is still open (see `on_step_filled`).
            return self.unchanged(RunEvent::NothingToDo(NothingReason::OrdersPending));
        }
        let Some(direction) = self.legs.direction() else {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NothingHeld));
        };
        if self.hedge.is_held() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::HedgeHeld));
        }
        if !gate.allows_hedge_buy() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::StoppedByOwnerChoice));
        }
        self.start(Operation::BuyHedge, vec![Step::BuyHedge(direction)], RunEvent::NothingToDo(NothingReason::NotDue))
    }

    /// The hedge sell timer (rule E3): from the sell time, last night's hedge is sold. Selling only closes, so neither
    /// a pause nor stopped new orders hold it back. When orders are in progress, the sale follows them.
    pub fn on_hedge_sell_time(&self, moment: &MarketMoment, settings: &HedgeSettings) -> Transition {
        if self.attention.is_some() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NeedsAttention));
        }
        let is_overnight = matches!(self.hedge, Hedge::Held { bought_on, .. } if bought_on < moment.date);
        if !is_overnight {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NoOvernightHedge));
        }
        if !moment.is_timed_action_due(settings.sell_at) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotDue));
        }
        match &self.work {
            Some(work) if work.current == Step::SellHedge || work.next.contains(&Step::SellHedge) => {
                self.unchanged(RunEvent::NothingToDo(NothingReason::OrdersPending))
            }
            Some(_) => {
                let mut run = self.clone();
                if let Some(work) = run.work.as_mut() {
                    work.next.push(Step::SellHedge);
                }
                Transition { run, event: RunEvent::HedgeSaleQueued, start: None }
            }
            None => {
                self.start(Operation::SellHedge, vec![Step::SellHedge], RunEvent::NothingToDo(NothingReason::NotDue))
            }
        }
    }

    /// The missing-signal watch said "square off" (rule F3): square off the legs and the hedge, pause and alert. The
    /// run stays paused until the owner resumes it. When orders are in progress the engine asks again after them.
    pub fn on_signals_missing(&self) -> Transition {
        if self.status != RunStatus::Following {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotFollowing));
        }
        if self.work.is_some() && self.attention.is_none() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::OrdersPending));
        }
        let mut run = self.clone();
        run.status = RunStatus::Paused(PauseReason::SignalsMissing);
        if run.attention.is_some() {
            // It cannot square off what it cannot see (addendum C.13): it pauses and alerts.
            return Transition { run, event: RunEvent::Paused(PauseReason::SignalsMissing), start: None };
        }
        let steps = close_everything(run.legs.direction(), run.hedge.is_held());
        let operation = Operation::SquareOff(SquareOffReason::SignalsMissing);
        run.start(operation, steps, RunEvent::Paused(PauseReason::SignalsMissing))
    }

    /// The loss reached the run's max loss (rule G1): square off everything, including the hedge, and stop. It keeps
    /// working while the run is paused (A10) and while new orders are stopped.
    pub fn on_max_loss_reached(&self) -> Transition {
        self.stop(StopReason::MaxLoss, SquareOffReason::MaxLoss)
    }

    /// "Stop & square off" on this run (brief A11): legs and hedge are squared off, then the run is stopped.
    pub fn stop_and_square_off(&self) -> Transition {
        self.stop(StopReason::ByOwner, SquareOffReason::ByOwner)
    }

    /// "Pause signals" (plan p.23): messages are no longer followed and the missing-signal watch stops; an open
    /// position keeps its roll, hedge and max loss (rule A10).
    pub fn pause(&self) -> Transition {
        if self.status != RunStatus::Following {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotFollowing));
        }
        let mut run = self.clone();
        run.status = RunStatus::Paused(PauseReason::ByOwner);
        Transition { run, event: RunEvent::Paused(PauseReason::ByOwner), start: None }
    }

    /// The owner resumes a paused run: it follows messages again and matches the next one, as at start-up (rule A10,
    /// decision 6). A stopped run is not resumed.
    pub fn resume(&self) -> Transition {
        if !matches!(self.status, RunStatus::Paused(_)) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotPaused));
        }
        let mut run = self.clone();
        run.status = RunStatus::Following;
        Transition { run, event: RunEvent::Resumed, start: None }
    }

    /// Q-17 (brief ALG-8 C4, D3, PICK 40): the orders of an opening (an entry, a reverse, a roll or a hedge buy) could
    /// not be placed. The engine works out the strike, the contracts and the margin before it starts the operation, so
    /// nothing was sent: the run keeps what it holds and alerts. It is not paused; its next message tries again.
    pub fn on_opening_not_placed(&self, reason: NotPlacedReason) -> Transition {
        self.unchanged(RunEvent::NotPlaced(reason))
    }

    /// Safety rule 1 (brief ALG-8 C6, PICK 11): the margin check before an opening found too little margin, or could
    /// not be done. The engine checks before it starts the operation, so nothing was sent: the run keeps what it holds,
    /// pauses and alerts. A stopped run stays stopped.
    pub fn on_margin_refused(&self, refusal: MarginRefusal) -> Transition {
        if self.work.is_some() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::OrdersPending));
        }
        let mut run = self.clone();
        if !matches!(run.status, RunStatus::Stopped(_)) {
            run.status = RunStatus::Paused(refusal.pause_reason());
        }
        Transition { run, event: RunEvent::MarginRefused(refusal), start: None }
    }

    /// The engine cannot tell what the run holds (brief ALG-8 G1, G2 and D8): orders were out when the app stopped,
    /// the record and the paper ledger differ, or a line was settled at expiry. The run opens nothing and acts on
    /// nothing until the owner checks its positions (addendum C.13); work in progress is no longer followed.
    pub fn on_cannot_tell(&self, attention: Attention) -> Transition {
        self.needs_attention(attention)
    }

    /// Check positions (brief ALG-8 F4, PICK 27): the owner takes what the paper ledger holds for the run as its
    /// record, either a whole position (both legs with the same strike, expiry and quantity, with or without a hedge)
    /// or nothing; the engine checks which. The run then waits, paused, for Resume or Stop & square off, and its timers
    /// work again. Only for a run that needs attention; a stopped run can only take nothing.
    pub fn take_position(&self, legs: Legs, hedge: Hedge) -> Transition {
        if self.attention.is_none() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NoAttentionNeeded));
        }
        let is_stopped = matches!(self.status, RunStatus::Stopped(_));
        if is_stopped && (legs != Legs::None || hedge.is_held()) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::RunStopped));
        }
        let mut run = self.clone();
        run.legs = legs;
        run.hedge = hedge;
        run.work = None;
        run.attention = None;
        if !is_stopped {
            run.status = RunStatus::Paused(PauseReason::PositionsChecked);
        }
        Transition { run, event: RunEvent::PositionTaken, start: None }
    }

    /// Check positions (brief ALG-8 F4, PICK 27): squares off whatever the paper ledger holds for the run. The run is
    /// then flat and waits, paused, for Resume or Stop & square off (a stopped run stays stopped). Only for a run that
    /// needs attention.
    pub fn square_off_leftovers(&self) -> Transition {
        if self.attention.is_none() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NoAttentionNeeded));
        }
        let mut run = self.clone();
        run.work = None;
        run.attention = None;
        if !matches!(run.status, RunStatus::Stopped(_)) {
            run.status = RunStatus::Paused(PauseReason::PositionsChecked);
        }
        let operation = Operation::SquareOff(SquareOffReason::ByOwner);
        run.start(operation, vec![Step::CloseLeftovers], RunEvent::NothingToDo(NothingReason::NothingHeld))
    }

    /// Modify (flow answer 8; brief ALG-8 F2, PICK 26): no new orders for the run, and its legs and hedge are squared
    /// off (orders in progress finish first). Once it holds nothing and no orders are out, the engine saves the new
    /// settings and calls [`Run::restart`]. Refused while the run needs attention (its positions are checked first)
    /// or is stopped.
    pub fn modify(&self) -> Transition {
        if matches!(self.status, RunStatus::Stopped(_)) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::RunStopped));
        }
        if self.attention.is_some() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NeedsAttention));
        }
        let mut run = self.clone();
        run.status = RunStatus::Paused(PauseReason::Modifying);
        run.square_off_everything(SquareOffReason::Modify, RunEvent::Paused(PauseReason::Modifying))
    }

    /// Whether Modify has finished squaring the run off, so its new settings can be saved.
    pub fn is_ready_to_restart(&self) -> bool {
        self.status == RunStatus::Paused(PauseReason::Modifying)
            && self.work.is_none()
            && self.attention.is_none()
            && self.legs == Legs::None
            && !self.hedge.is_held()
    }

    /// The run starts again after Modify squared it off (flow answer 8): it follows messages and matches the next one,
    /// as a new run does (the engine applies the start setting again, brief ALG-8 A6).
    pub fn restart(&self) -> Transition {
        if !self.is_ready_to_restart() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NotModifying));
        }
        let mut run = self.clone();
        run.status = RunStatus::Following;
        Transition { run, event: RunEvent::Restarted, start: None }
    }

    /// What the run holds and does, to save with every change (brief ALG-8 G3) and read back at start-up.
    pub fn snapshot(&self) -> RunSnapshot {
        RunSnapshot {
            status: self.status,
            legs: self.legs,
            hedge: self.hedge,
            work: self.work.as_ref().map(|work| WorkSnapshot {
                operation: work.operation,
                current: work.current,
                next: work.next.clone(),
            }),
            attention: self.attention,
        }
    }

    /// The run as saved. A run saved with orders out is read back as it was; the engine then decides what that means
    /// (at start-up: it needs attention, brief ALG-8 G1).
    pub fn restore(snapshot: RunSnapshot) -> Self {
        Self {
            status: snapshot.status,
            legs: snapshot.legs,
            hedge: snapshot.hedge,
            work: snapshot.work.map(|work| Work { operation: work.operation, current: work.current, next: work.next }),
            attention: snapshot.attention,
        }
    }

    /// New orders were just stopped (brief A11). Steps not yet started that would open something are dropped: new legs
    /// of a reverse, or of a roll when the owner stopped rolls, and a hedge buy when the owner stopped hedge buys. The
    /// step in progress finishes, because recalling half-sent orders could leave a lone leg.
    pub fn on_new_orders_stopped(&self, gate: OrderGate) -> Transition {
        let (Some(work), OrderGate::NewOrdersStopped { .. }) = (&self.work, gate) else {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NothingToStop));
        };
        let keeps = |step: &Step| match step {
            Step::OpenLegs(_) => matches!(work.operation, Operation::Roll(_)) && gate.allows_roll(),
            Step::BuyHedge(_) => gate.allows_hedge_buy(),
            closing => closing.only_closes(),
        };
        let next: Vec<Step> = work.next.iter().copied().filter(keeps).collect();
        if next.len() == work.next.len() {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::NothingToStop));
        }
        let dropped_new_legs = work.next.iter().any(|step| matches!(step, Step::OpenLegs(_)))
            && !next.iter().any(|step| matches!(step, Step::OpenLegs(_)));
        let operation = match work.operation {
            Operation::Reverse(_) | Operation::Roll(_) if dropped_new_legs => {
                Operation::SquareOff(SquareOffReason::NewOrdersStopped)
            }
            operation => operation,
        };
        let mut run = self.clone();
        run.work = Some(Work { operation, current: work.current, next });
        Transition { run, event: RunEvent::NewOrdersStopped, start: None }
    }

    fn reason_to_ignore_messages(&self) -> Option<IgnoreReason> {
        match self.status {
            RunStatus::Stopped(_) => Some(IgnoreReason::RunStopped),
            RunStatus::Paused(_) => Some(IgnoreReason::RunPaused),
            RunStatus::Following if self.attention.is_some() => Some(IgnoreReason::NeedsAttention),
            RunStatus::Following if self.work.is_some() => Some(IgnoreReason::OrdersPending),
            RunStatus::Following => None,
        }
    }

    fn reason_to_skip_timed_action(&self) -> Option<NothingReason> {
        if matches!(self.status, RunStatus::Stopped(_)) {
            Some(NothingReason::RunStopped)
        } else if self.attention.is_some() {
            Some(NothingReason::NeedsAttention)
        } else {
            None
        }
    }

    fn stop(&self, reason: StopReason, square_off: SquareOffReason) -> Transition {
        if matches!(self.status, RunStatus::Stopped(_)) {
            return self.unchanged(RunEvent::NothingToDo(NothingReason::AlreadyStopped));
        }
        let mut run = self.clone();
        run.status = RunStatus::Stopped(reason);
        if run.attention.is_some() {
            return Transition { run, event: RunEvent::Stopped(reason), start: None };
        }
        run.square_off_everything(square_off, RunEvent::Stopped(reason))
    }

    /// Squares off everything the run holds, legs first, then the hedge. The step in progress finishes first; then
    /// everything held after it is squared off.
    fn square_off_everything(mut self, square_off: SquareOffReason, event: RunEvent) -> Transition {
        let operation = Operation::SquareOff(square_off);
        if let Some(work) = self.work.as_mut() {
            let (legs_after, hedge_after) = holdings_after(work.current, self.legs.direction(), self.hedge.is_held());
            work.operation = operation;
            work.next = close_everything(legs_after, hedge_after);
            return Transition { run: self, event, start: None };
        }
        // With nothing to square off, the status change alone is the transition.
        let steps = close_everything(self.legs.direction(), self.hedge.is_held());
        self.start(operation, steps, event)
    }

    /// After a step filled: the next step, or a hedge buy that has fallen due, or the end of the operation.
    fn advance(
        mut self,
        work: &Work,
        moment: &MarketMoment,
        hedge_settings: &HedgeSettings,
        gate: OrderGate,
    ) -> Transition {
        let mut next: Vec<Step> = work.next.iter().copied().filter(|step| self.can_do(*step)).collect();
        let current = if next.is_empty() {
            self.hedge_buy_due(moment, hedge_settings, gate).map(Step::BuyHedge)
        } else {
            Some(next.remove(0))
        };
        match current {
            Some(current) => {
                self.work = Some(Work { operation: work.operation, current, next });
                Transition { run: self, event: RunEvent::StepFilled(work.current), start: Some(current) }
            }
            None => {
                self.work = None;
                Transition { run: self, event: RunEvent::Finished(work.operation), start: None }
            }
        }
    }

    /// Whether a planned step still fits what the run holds now.
    fn can_do(&self, step: Step) -> bool {
        match step {
            Step::OpenLegs(_) => self.legs == Legs::None,
            Step::CloseLegs(direction) => self.legs.direction() == Some(direction),
            Step::CloseLoneLeg(_) => true,
            Step::BuyHedge(direction) => !self.hedge.is_held() && self.legs.direction() == Some(direction),
            Step::SellHedge => self.hedge.is_held(),
            Step::CloseLeftovers => true,
        }
    }

    /// The direction whose hedge is due now, if any: legs held without a hedge, the hedge on, its buy time passed
    /// today, the run not stopped and hedge buys not stopped by the owner. It belongs to the operation under way, so
    /// it goes on until the close: a reverse on the last candle's message buys its hedge too (brief ALG-24 N9).
    fn hedge_buy_due(&self, moment: &MarketMoment, settings: &HedgeSettings, gate: OrderGate) -> Option<Direction> {
        let due = settings.mode == HedgeMode::On
            && !matches!(self.status, RunStatus::Stopped(_))
            && !self.hedge.is_held()
            && moment.is_market_open()
            && moment.time >= settings.buy_at
            && gate.allows_hedge_buy();
        if due { self.legs.direction() } else { None }
    }

    fn start(&self, operation: Operation, steps: Vec<Step>, if_nothing: RunEvent) -> Transition {
        let mut steps = steps.into_iter();
        let Some(current) = steps.next() else {
            return self.unchanged(if_nothing);
        };
        let mut run = self.clone();
        run.work = Some(Work { operation, current, next: steps.collect() });
        Transition { run, event: RunEvent::Started(operation), start: Some(current) }
    }

    /// After a failed step that left nothing open, or only the bought leg that `lone_leg` squares off: the run pauses
    /// (a stopped run stays stopped) and goes on with the planned steps that only close something and still fit what
    /// it holds, such as the square-off a stop asked for or a queued 09:16 hedge sale.
    fn after_failure(&self, work: &Work, reason: PauseReason, lone_leg: Option<Step>) -> Transition {
        let mut run = self.clone();
        if !matches!(run.status, RunStatus::Stopped(_)) {
            run.status = RunStatus::Paused(reason);
        }
        let event = if lone_leg.is_some() { RunEvent::ClosingLoneLeg } else { RunEvent::StepFailed(reason) };
        let still_planned = work.next.iter().copied().filter(|step| step.only_closes() && run.can_do(*step));
        let mut steps = lone_leg.into_iter().chain(still_planned);
        let Some(current) = steps.next() else {
            run.work = None;
            return Transition { run, event, start: None };
        };
        // Only closing is left. A stop has already turned the work into its square-off; otherwise what is left is the
        // lone leg's square-off or a queued hedge sale.
        let operation = match work.operation {
            Operation::SquareOff(square_off) => Operation::SquareOff(square_off),
            _ if lone_leg.is_some() => Operation::SquareOff(SquareOffReason::LegFailed),
            _ => Operation::SellHedge,
        };
        run.work = Some(Work { operation, current, next: steps.collect() });
        Transition { run, event, start: Some(current) }
    }

    fn needs_attention(&self, attention: Attention) -> Transition {
        let mut run = self.clone();
        run.work = None;
        run.attention = Some(attention);
        Transition { run, event: RunEvent::NeedsAttention(attention), start: None }
    }

    fn unchanged(&self, event: RunEvent) -> Transition {
        Transition { run: self.clone(), event, start: None }
    }
}

/// The steps that square off everything held: the legs first, then the hedge (the same order as rule E4).
fn close_everything(legs: Option<Direction>, hedge_held: bool) -> Vec<Step> {
    legs.map(Step::CloseLegs).into_iter().chain(hedge_held.then_some(Step::SellHedge)).collect()
}

/// What the run will hold once `step` fills.
fn holdings_after(step: Step, legs: Option<Direction>, hedge_held: bool) -> (Option<Direction>, bool) {
    match step {
        Step::OpenLegs(direction) => (Some(direction), hedge_held),
        Step::CloseLegs(_) | Step::CloseLoneLeg(_) => (None, hedge_held),
        Step::BuyHedge(_) => (legs, true),
        Step::SellHedge => (legs, false),
        Step::CloseLeftovers => (None, false),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_alg8;
