//! Trades (plan p.18, p.22, p.24; brief ALG-8b rules E1 to E8 and F1; decision 0032): which trade each of a run's
//! fills belongs to, worked out from the fills in the order they happened.
//!
//! A trade is one side held by one run (E1, PICK 53). It starts with the fills that open a Long or a Short (an entry,
//! the new side of a reverse, or a position taken by Check positions) and ends when its legs are squared off. A roll
//! stays inside the trade (plan p.18: "A roll is not a new signal. The strategy's direction and entry price stay the
//! same"). The open units of each line belong to the trade whose fill opened them, and a fill that closes units books
//! their profit/loss to the trade that owns them (E2, PICK 54). So last night's hedge, sold at 09:16 after a reverse
//! at the 09:15 open, counts in the trade it was bought for, and every rupee a run books is in exactly one trade, or
//! outside any trade for units that no trade owns (E3).
//!
//! Each line is worked out by average cost exactly as the paper ledger does ([`LedgerLine`]), so what the trades book
//! adds up to what the ledger booked. Profit/loss is before charges (Q-9).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::hedge::hedge_option;
use crate::market_time::{TradingCalendar, market_time_zone};
use crate::orders::{OptionType, OrderSide};
use crate::paper::LedgerLine;
use crate::run::SquareOffReason;
use crate::side::Direction;

/// The contract a fill traded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillContract {
    /// The exchange's id of the contract: a run has one line per contract.
    pub instrument_id: u64,
    pub option: OptionType,
    pub expiry: Date,
    pub strike: Decimal,
}

/// A fill as the grouping reads it. Fills are given in the order they happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeFill {
    pub at: Timestamp,
    /// The decision whose operation sent the order, or the settlement's own decision.
    pub decision_id: i64,
    pub role: FillRole,
    pub contract: FillContract,
    pub side: OrderSide,
    pub units: u32,
    pub price: Decimal,
}

/// What a fill's order was for (its order intent's operation and step), or a settlement, which has no order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRole {
    /// The legs of an entry or of a reverse's new side: a trade in this direction starts with them.
    OpensTrade(Direction, OpenedBy),
    /// A roll's new legs: the trade goes on in the next expiry.
    OpensRollLegs,
    /// The held legs squared off, ending the trade or for a roll.
    ClosesLegs(LegsClosedFor),
    /// An entry's bought leg sold back because its sell leg failed (rule A7).
    ClosesLoneLeg,
    BuysHedge,
    SellsHedge,
    /// Check positions squared off what the paper ledger held for the run (brief ALG-8 F4).
    ClosesLeftovers,
    /// A line still open at 15:30 on its expiry day, settled at its intrinsic value (brief ALG-8 D8).
    Settles,
    /// An order whose purpose the records do not name: its units go with the trade not yet ended (or no trade), and it
    /// starts and ends nothing.
    Other,
}

/// Why a step squared off the held legs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegsClosedFor {
    /// The trade ends, for this reason.
    Exit(ExitReason),
    /// A roll: the trade goes on in the new legs.
    Roll,
}

/// How a trade began (E1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    Entry,
    /// The new side of a stop-and-reverse.
    Reverse,
    /// Check positions took what the paper ledger held as the run's position (brief ALG-8 F4).
    PositionTaken,
}

impl OpenedBy {
    pub const fn as_str(self) -> &'static str {
        match self {
            OpenedBy::Entry => "entry",
            OpenedBy::Reverse => "reverse",
            OpenedBy::PositionTaken => "position_taken",
        }
    }
}

/// Why a trade ended (E1, E4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    /// Squared off for this reason (a Flat message, missing signals, max loss, Stop & square off, Modify, an opposite
    /// message while new orders are stopped).
    SquaredOff(SquareOffReason),
    /// The roll time squared the position off because rolls were stopped (brief ALG-8 PICK 39).
    RollsStopped,
    /// The old side of a stop-and-reverse.
    Reversed,
    /// The entry's sell leg failed and its bought leg was squared off (rule A7; E3).
    EntryFailed,
    /// Check positions squared off what was left, or took the ledger's lines as a new trade (brief ALG-8 F4).
    CheckPositions,
    /// Legs still open at 15:30 on their expiry day were settled at their intrinsic value (brief ALG-8 D8).
    SettledAtExpiry,
    /// A roll squared off the expiring legs and its new legs did not fill.
    RollNotCompleted,
    /// A new trade began while this one still held legs (the rules never do this); what it held stays with it.
    Unclear,
}

impl ExitReason {
    /// The stable name used by the screens.
    pub const fn as_str(self) -> &'static str {
        match self {
            ExitReason::SquaredOff(reason) => reason.as_str(),
            ExitReason::RollsStopped => "rolls_stopped",
            ExitReason::Reversed => "reversed",
            ExitReason::EntryFailed => "entry_failed",
            ExitReason::CheckPositions => "check_positions",
            ExitReason::SettledAtExpiry => "settled_at_expiry",
            ExitReason::RollNotCompleted => "roll_not_completed",
            ExitReason::Unclear => "unclear",
        }
    }
}

/// When and why a trade ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    /// The fill that squared off its last leg (or the moment Check positions acted).
    pub at: Timestamp,
    pub decision_id: i64,
    pub reason: ExitReason,
}

/// What a part of a trade was (E6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Entry,
    /// A roll's expiring legs squared off.
    RollClose,
    /// A roll's new legs.
    RollOpen,
    HedgeBuy,
    HedgeSale,
    Exit,
    LoneLegClose,
    /// Squared off by Check positions.
    Leftovers,
    Settlement,
    /// Check positions took the ledger's lines as the run's position.
    Taken,
    /// Fills of an order whose purpose the records do not name.
    Other,
}

impl PartKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            PartKind::Entry => "entry",
            PartKind::RollClose => "roll_close",
            PartKind::RollOpen => "roll_open",
            PartKind::HedgeBuy => "hedge_buy",
            PartKind::HedgeSale => "hedge_sale",
            PartKind::Exit => "exit",
            PartKind::LoneLegClose => "lone_leg_close",
            PartKind::Leftovers => "leftovers",
            PartKind::Settlement => "settlement",
            PartKind::Taken => "taken",
            PartKind::Other => "other",
        }
    }

    const fn of(role: FillRole) -> Self {
        match role {
            FillRole::OpensTrade(..) => PartKind::Entry,
            FillRole::OpensRollLegs => PartKind::RollOpen,
            FillRole::ClosesLegs(LegsClosedFor::Roll) => PartKind::RollClose,
            FillRole::ClosesLegs(LegsClosedFor::Exit(_)) => PartKind::Exit,
            FillRole::ClosesLoneLeg => PartKind::LoneLegClose,
            FillRole::BuysHedge => PartKind::HedgeBuy,
            FillRole::SellsHedge => PartKind::HedgeSale,
            FillRole::ClosesLeftovers => PartKind::Leftovers,
            FillRole::Settles => PartKind::Settlement,
            FillRole::Other => PartKind::Other,
        }
    }
}

/// One fill's share in a part: the fill's number (the order [`RunTrades::apply`] got it in, from 0), what it booked
/// for this trade, and whether that share was of hedge units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillShare {
    pub fill: usize,
    pub booked: Decimal,
    pub hedge: bool,
}

/// The fills of one decision doing one thing for a trade, such as an entry's legs or a hedge's sale (E6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    pub decision_id: i64,
    pub first_at: Timestamp,
    pub last_at: Timestamp,
    pub fills: Vec<FillShare>,
    pub booked: Decimal,
}

impl Part {
    fn new(kind: PartKind, decision_id: i64, at: Timestamp) -> Self {
        Self { kind, decision_id, first_at: at, last_at: at, fills: Vec::new(), booked: Decimal::ZERO }
    }
}

/// One trade of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trade {
    /// 1, 2, 3 in the order the run's trades began (PICK 53).
    pub number: u32,
    pub direction: Direction,
    pub opened_by: OpenedBy,
    /// The decision whose orders opened it.
    pub entry_decision: i64,
    /// Its first fill.
    pub opened_at: Timestamp,
    /// When both legs were held: the last fill of its opening (E4), or when Check positions took the position.
    pub entered_at: Timestamp,
    /// `None` while it is open.
    pub exit: Option<Exit>,
    /// What its own fills booked: its legs, the legs its rolls closed and its hedges (E2).
    pub booked: Decimal,
    /// The part of `booked` its hedges booked (E4: shown beside the trade, already inside its P&L).
    pub hedges_booked: Decimal,
    pub parts: Vec<Part>,
    /// Its newest fill: where it ends when a roll's new legs never come.
    last_fill_at: Timestamp,
    /// Its roll's expiring legs are squared off and the new legs are not in yet.
    awaiting_roll_legs: bool,
}

impl Trade {
    pub fn legs_booked(&self) -> Decimal {
        self.booked - self.hedges_booked
    }

    /// The rolls made inside it.
    pub fn rolls(&self) -> usize {
        self.parts.iter().filter(|part| part.kind == PartKind::RollOpen).count()
    }

    /// The hedges bought for it.
    pub fn hedges(&self) -> usize {
        self.parts.iter().filter(|part| part.kind == PartKind::HedgeBuy).count()
    }

    pub const fn is_finished(&self) -> bool {
        self.exit.is_some()
    }
}

/// Units of a line that belong to one trade (or to none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Holding {
    trade: Option<usize>,
    /// Signed like the line: above zero bought, below zero sold.
    units: i64,
    is_hedge: bool,
}

/// One contract of the run: the paper ledger's line, and who owns its open units.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TradeLine {
    contract: FillContract,
    ledger: LedgerLine,
    /// Oldest first; together they hold exactly the line's open units.
    holdings: Vec<Holding>,
}

impl TradeLine {
    const fn new(contract: FillContract) -> Self {
        Self {
            contract,
            ledger: LedgerLine { units: 0, average_price: Decimal::ZERO, booked: Decimal::ZERO },
            holdings: Vec::new(),
        }
    }

    /// Takes `closed` units out of the holdings: the acting trade's first (its hedge units first when a hedge is sold,
    /// its leg units first otherwise), then the others, oldest first. Returns who gave how many units.
    fn take(&mut self, closed: u64, acting: Option<usize>, hedge_first: bool) -> Vec<(Option<usize>, u64, bool)> {
        let rank = |holding: &Holding| match acting {
            Some(trade) if holding.trade == Some(trade) && holding.is_hedge == hedge_first => 0,
            Some(trade) if holding.trade == Some(trade) => 1,
            _ => 2,
        };
        let mut order: Vec<usize> = (0..self.holdings.len()).collect();
        order.sort_by_key(|&at| rank(&self.holdings[at]));
        let mut left = closed;
        let mut taken = Vec::new();
        for at in order {
            if left == 0 {
                break;
            }
            let holding = &mut self.holdings[at];
            let units = holding.units.unsigned_abs().min(left);
            left -= units;
            holding.units -= holding.units.signum() * i64::try_from(units).unwrap_or(i64::MAX);
            taken.push((holding.trade, units, holding.is_hedge));
        }
        self.holdings.retain(|holding| holding.units != 0);
        taken
    }

    /// Adds opened units to their owner's holding.
    fn add(&mut self, trade: Option<usize>, units: i64, is_hedge: bool) {
        match self.holdings.iter_mut().find(|holding| holding.trade == trade && holding.is_hedge == is_hedge) {
            Some(holding) => holding.units += units,
            None => self.holdings.push(Holding { trade, units, is_hedge }),
        }
    }
}

/// The trades of one run, kept up to date fill by fill.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunTrades {
    trades: Vec<Trade>,
    /// The trade that has not ended, if any.
    current: Option<usize>,
    lines: BTreeMap<u64, TradeLine>,
    /// What units of no trade did (E3: "lines squared off by Check positions that belong to no trade").
    outside: Vec<Part>,
    fills_applied: usize,
}

impl RunTrades {
    pub fn new() -> Self {
        Self::default()
    }

    /// The run's trades, in the order they began.
    pub fn trades(&self) -> &[Trade] {
        &self.trades
    }

    /// The trade that has not ended, if any.
    pub fn open_trade(&self) -> Option<&Trade> {
        self.current.map(|at| &self.trades[at])
    }

    /// What units that belong to no trade did, in time order.
    pub fn outside(&self) -> &[Part] {
        &self.outside
    }

    /// Everything the run's lines booked: the trades' and the outside parts' booked P&L add up to it.
    pub fn booked(&self) -> Decimal {
        self.lines.values().map(|line| line.ledger.booked).sum()
    }

    /// Whether a trade still holds units of any line, such as an ended trade whose hedge is sold at 09:16.
    pub fn still_holds(&self, trade: usize) -> bool {
        self.lines.values().any(|line| line.holdings.iter().any(|holding| holding.trade == Some(trade)))
    }

    /// The number of the trade a contract's open units belong to (the oldest, when two share it), such as last night's
    /// hedge still held by the trade that ended at the 09:15 open (brief ALG-8b B4). `None` when the contract is not
    /// held or its units belong to no trade (E3).
    pub fn holder(&self, instrument_id: u64) -> Option<u32> {
        let line = self.lines.get(&instrument_id)?;
        let trade = line.holdings.iter().find_map(|holding| holding.trade)?;
        self.trades.get(trade).map(|trade| trade.number)
    }

    /// The open profit/loss of a trade's own units at their last prices (E2, F1): `None` when one has no price (8a
    /// rule E6: unknown rather than a guess).
    pub fn open_profit_loss(&self, trade: usize, last_price: impl Fn(u64) -> Option<Decimal>) -> Option<Decimal> {
        let mut total = Decimal::ZERO;
        for line in self.lines.values() {
            for holding in line.holdings.iter().filter(|holding| holding.trade == Some(trade)) {
                let price = last_price(line.contract.instrument_id)?;
                total += (price - line.ledger.average_price) * Decimal::from(holding.units);
            }
        }
        Some(total)
    }

    /// What a trade has made so far, as the run card shows it (F1): what its own fills booked plus the open
    /// profit/loss of its own units at their last prices. `None` when there is no such trade or one of its units has
    /// no price.
    pub fn profit_loss(&self, trade: usize, last_price: impl Fn(u64) -> Option<Decimal>) -> Option<Decimal> {
        Some(self.trades.get(trade)?.booked + self.open_profit_loss(trade, last_price)?)
    }

    /// Adds the next fill; returns its number (the order fills came in, from 0), which the trades' parts name.
    pub fn apply(&mut self, fill: &TradeFill) -> usize {
        let number = self.fills_applied;
        self.fills_applied += 1;
        if !matches!(fill.role, FillRole::OpensRollLegs | FillRole::ClosesLegs(LegsClosedFor::Roll)) {
            self.finish_unfinished_roll();
        }
        let acting = self.acting_trade(fill);
        let line = self.lines.entry(fill.contract.instrument_id).or_insert_with(|| TradeLine::new(fill.contract));
        let before = line.ledger;
        line.ledger = before.with_fill(fill.side, fill.units, fill.price);
        let booked = line.ledger.booked - before.booked;
        let signed = match fill.side {
            OrderSide::Buy => 1,
            OrderSide::Sell => -1,
        };
        let is_closing = before.units != 0 && before.units.signum() != signed;
        let closed = if is_closing { before.units.unsigned_abs().min(u64::from(fill.units)) } else { 0 };
        let shares = line.take(closed, acting, fill.role == FillRole::SellsHedge);
        let opened = u64::from(fill.units) - closed;
        let opens_hedge = fill.role == FillRole::BuysHedge;
        if opened > 0 {
            line.add(acting, signed * i64::try_from(opened).unwrap_or(i64::MAX), opens_hedge);
        }
        // Each owner's share is (price - average) per unit closed, as the ledger books it; the last share takes what is
        // left so that the shares always add up to the ledger's figure exactly.
        let per_unit =
            if before.units > 0 { fill.price - before.average_price } else { before.average_price - fill.price };
        let mut left = booked;
        let count = shares.len();
        for (at, (owner, units, is_hedge)) in shares.into_iter().enumerate() {
            let share = if at + 1 == count { left } else { per_unit * Decimal::from(units) };
            left -= share;
            self.record(owner, fill, FillShare { fill: number, booked: share, hedge: is_hedge });
        }
        if opened > 0 {
            self.record(acting, fill, FillShare { fill: number, booked: Decimal::ZERO, hedge: opens_hedge });
        }
        self.after_fill(fill, acting);
        number
    }

    /// Check positions took what the paper ledger holds as the run's position (brief ALG-8 F4): the trade not yet
    /// ended ends there, and a whole position (both legs, maybe its hedge) becomes a new trade (E1).
    pub fn take_position(&mut self, at: Timestamp, decision_id: i64) {
        self.finish_unfinished_roll();
        if let Some(current) = self.current {
            self.end(current, Exit { at, decision_id, reason: ExitReason::CheckPositions });
        }
        let Some((direction, taken)) = self.whole_position() else {
            return;
        };
        let trade = self.begin(direction, OpenedBy::PositionTaken, decision_id, at);
        for (instrument_id, is_hedge) in taken {
            if let Some(line) = self.lines.get_mut(&instrument_id) {
                line.holdings = vec![Holding { trade: Some(trade), units: line.ledger.units, is_hedge }];
            }
        }
        self.trades[trade].parts.push(Part::new(PartKind::Taken, decision_id, at));
    }

    /// Ends the trade not yet ended if its roll squared off the expiring legs and the new ones never came (the engine
    /// calls this when the run holds no legs and nothing is under way); it ends at its last fill.
    pub fn finish_unfinished_roll(&mut self) {
        let Some(current) = self.current else {
            return;
        };
        let trade = &self.trades[current];
        if !trade.awaiting_roll_legs || self.holds_legs(current) {
            return;
        }
        let decision_id = trade.parts.last().map_or(trade.entry_decision, |part| part.decision_id);
        let exit = Exit { at: trade.last_fill_at, decision_id, reason: ExitReason::RollNotCompleted };
        self.end(current, exit);
    }

    /// Which trade a fill acts for: the trade an opening starts or goes on with, the hedge's own trade for its sale,
    /// the trade not yet ended for the rest; none for a square-off of whatever is held.
    fn acting_trade(&mut self, fill: &TradeFill) -> Option<usize> {
        match fill.role {
            FillRole::OpensTrade(direction, opened_by) => {
                if let Some(current) = self.current {
                    let trade = &self.trades[current];
                    if trade.entry_decision == fill.decision_id && trade.opened_by == opened_by {
                        return Some(current);
                    }
                    self.end(current, Exit { at: fill.at, decision_id: fill.decision_id, reason: ExitReason::Unclear });
                }
                Some(self.begin(direction, opened_by, fill.decision_id, fill.at))
            }
            FillRole::OpensRollLegs
            | FillRole::ClosesLegs(_)
            | FillRole::ClosesLoneLeg
            | FillRole::BuysHedge
            | FillRole::Other => self.current,
            FillRole::SellsHedge => self.hedge_owner(fill.contract.instrument_id).or(self.current),
            FillRole::ClosesLeftovers | FillRole::Settles => None,
        }
    }

    /// What a fill ends or changes for the trades.
    fn after_fill(&mut self, fill: &TradeFill, acting: Option<usize>) {
        let exit = |reason| Exit { at: fill.at, decision_id: fill.decision_id, reason };
        match fill.role {
            FillRole::OpensTrade(..) => {
                if let Some(trade) = acting {
                    self.trades[trade].entered_at = fill.at;
                }
            }
            FillRole::OpensRollLegs => {
                if let Some(trade) = acting {
                    self.trades[trade].awaiting_roll_legs = false;
                }
            }
            FillRole::ClosesLegs(LegsClosedFor::Roll) => {
                if let Some(trade) = acting.filter(|&trade| !self.holds_legs(trade)) {
                    self.trades[trade].awaiting_roll_legs = true;
                }
            }
            FillRole::ClosesLegs(LegsClosedFor::Exit(reason)) => self.end_without_legs(acting, exit(reason)),
            FillRole::ClosesLoneLeg => self.end_without_legs(acting, exit(ExitReason::EntryFailed)),
            FillRole::ClosesLeftovers => self.end_without_legs(self.current, exit(ExitReason::CheckPositions)),
            FillRole::Settles => self.end_without_legs(self.current, exit(ExitReason::SettledAtExpiry)),
            FillRole::BuysHedge | FillRole::SellsHedge | FillRole::Other => {}
        }
    }

    /// Ends the trade not yet ended once it holds no leg units.
    fn end_without_legs(&mut self, trade: Option<usize>, exit: Exit) {
        if let Some(trade) = trade.filter(|&trade| self.current == Some(trade) && !self.holds_legs(trade)) {
            self.end(trade, exit);
        }
    }

    fn begin(&mut self, direction: Direction, opened_by: OpenedBy, decision_id: i64, at: Timestamp) -> usize {
        let number = u32::try_from(self.trades.len() + 1).unwrap_or(u32::MAX);
        self.trades.push(Trade {
            number,
            direction,
            opened_by,
            entry_decision: decision_id,
            opened_at: at,
            entered_at: at,
            exit: None,
            booked: Decimal::ZERO,
            hedges_booked: Decimal::ZERO,
            parts: Vec::new(),
            last_fill_at: at,
            awaiting_roll_legs: false,
        });
        let trade = self.trades.len() - 1;
        self.current = Some(trade);
        trade
    }

    fn end(&mut self, trade: usize, exit: Exit) {
        let ended = &mut self.trades[trade];
        ended.exit = Some(exit);
        ended.awaiting_roll_legs = false;
        if self.current == Some(trade) {
            self.current = None;
        }
    }

    /// Adds a fill's share to its owner's part of the fill's kind (or to the outside parts).
    fn record(&mut self, owner: Option<usize>, fill: &TradeFill, share: FillShare) {
        let kind = PartKind::of(fill.role);
        let parts = match owner {
            Some(trade) => {
                let trade = &mut self.trades[trade];
                trade.booked += share.booked;
                if share.hedge {
                    trade.hedges_booked += share.booked;
                }
                trade.last_fill_at = fill.at;
                &mut trade.parts
            }
            None => &mut self.outside,
        };
        let part = match parts.last_mut() {
            Some(part) if part.kind == kind && part.decision_id == fill.decision_id => part,
            _ => {
                parts.push(Part::new(kind, fill.decision_id, fill.at));
                parts.last_mut().expect("a part was just added")
            }
        };
        part.last_at = fill.at;
        part.booked += share.booked;
        part.fills.push(share);
    }

    /// Whether a trade still holds units of a leg (not of a hedge).
    fn holds_legs(&self, trade: usize) -> bool {
        self.lines
            .values()
            .any(|line| line.holdings.iter().any(|holding| holding.trade == Some(trade) && !holding.is_hedge))
    }

    /// The trade a hedge line's units were bought for.
    fn hedge_owner(&self, instrument_id: u64) -> Option<usize> {
        let holdings = &self.lines.get(&instrument_id)?.holdings;
        holdings
            .iter()
            .find(|holding| holding.is_hedge && holding.trade.is_some())
            .or_else(|| holdings.iter().find(|holding| holding.trade.is_some()))
            .and_then(|holding| holding.trade)
    }

    /// The open lines when they make a whole position: both legs with the same strike, expiry and quantity, and maybe a
    /// bought hedge of the same quantity on the side that protects them (as Check positions requires, brief ALG-8 F4).
    /// Returns the direction and each line with whether it is the hedge.
    fn whole_position(&self) -> Option<(Direction, Vec<(u64, bool)>)> {
        let open: Vec<&TradeLine> = self.lines.values().filter(|line| line.ledger.units != 0).collect();
        if open.is_empty() || open.len() > 3 {
            return None;
        }
        for call in open.iter().filter(|line| line.contract.option == OptionType::Call) {
            let Some(put) = open.iter().find(|put| {
                put.contract.option == OptionType::Put
                    && put.contract.expiry == call.contract.expiry
                    && put.contract.strike == call.contract.strike
                    && put.ledger.units == -call.ledger.units
            }) else {
                continue;
            };
            let direction = if call.ledger.units > 0 { Direction::Long } else { Direction::Short };
            let legs = [(call.contract.instrument_id, false), (put.contract.instrument_id, false)];
            let rest: Vec<&&TradeLine> = open
                .iter()
                .filter(|line| {
                    line.contract.instrument_id != call.contract.instrument_id
                        && line.contract.instrument_id != put.contract.instrument_id
                })
                .collect();
            match rest.as_slice() {
                [] => return Some((direction, legs.to_vec())),
                [hedge]
                    if hedge.ledger.units == call.ledger.units.abs()
                        && hedge.contract.option == hedge_option(direction) =>
                {
                    let mut lines = legs.to_vec();
                    lines.push((hedge.contract.instrument_id, true));
                    return Some((direction, lines));
                }
                _ => {}
            }
        }
        None
    }
}

/// How long a finished trade lasted (E4, PICK 56).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lasted {
    /// Entered and exited on the same day (IST).
    Within { hours: i64, minutes: i64 },
    /// Trading days counted from the entry day to the exit day, both included.
    TradingDays(u32),
}

/// PICK 56: hours and minutes within a day, otherwise the trading days from the entry day to the exit day.
pub fn lasted(entered_at: Timestamp, exited_at: Timestamp, calendar: &TradingCalendar) -> Lasted {
    let zone = market_time_zone();
    let entry_day = entered_at.to_zoned_datetime(zone.clone()).date();
    let exit_day = exited_at.to_zoned_datetime(zone).date();
    if entry_day >= exit_day {
        let minutes = exited_at.duration_since(entered_at).as_secs().max(0) / 60;
        return Lasted::Within { hours: minutes / 60, minutes: minutes % 60 };
    }
    let mut days = 0;
    let mut day = entry_day;
    while day <= exit_day {
        if calendar.is_trading_day(day) {
            days += 1;
        }
        match day.tomorrow() {
            Ok(next) => day = next,
            Err(_) => break,
        }
    }
    Lasted::TradingDays(days)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::market_time::ist_timestamp;

    /// NIFTY's lot (65 units): 46 lots, as NIFTY EMA Band #1 trades in the previews' story.
    const UNITS: u32 = 46 * 65;

    fn at(day: Date, hour: i8, minute: i8, second: i8) -> Timestamp {
        ist_timestamp(day, jiff::civil::time(hour, minute, second, 0))
    }

    fn contract(instrument_id: u64, option: OptionType, expiry: Date, strike: Decimal) -> FillContract {
        FillContract { instrument_id, option, expiry, strike }
    }

    fn fill(
        at: Timestamp,
        decision_id: i64,
        role: FillRole,
        contract: FillContract,
        side: OrderSide,
        price: Decimal,
    ) -> TradeFill {
        TradeFill { at, decision_id, role, contract, side, units: UNITS, price }
    }

    // The story of the approved previews (docs/design/screens/trade-history): NIFTY EMA Band #1's trade 3, Long in
    // 15 Dec 24150, with three overnight hedges, reversed to Short at the 09:15 open on Tue 15 Dec.
    const THU: Date = date(2026, 12, 10);
    const FRI: Date = date(2026, 12, 11);
    const MON: Date = date(2026, 12, 14);
    const TUE: Date = date(2026, 12, 15);

    fn ce_15_24150() -> FillContract {
        contract(1, OptionType::Call, TUE, dec!(24150))
    }

    fn pe_15_24150() -> FillContract {
        contract(2, OptionType::Put, TUE, dec!(24150))
    }

    fn pe_22_24300() -> FillContract {
        contract(5, OptionType::Put, date(2026, 12, 22), dec!(24300))
    }

    fn ce_22_24300() -> FillContract {
        contract(6, OptionType::Call, date(2026, 12, 22), dec!(24300))
    }

    /// Trade 3 and the reverse into trade 4, then last night's hedge sold at 09:16.
    fn ema_band_story() -> Vec<TradeFill> {
        let long = FillRole::OpensTrade(Direction::Long, OpenedBy::Reverse);
        let short = FillRole::OpensTrade(Direction::Short, OpenedBy::Reverse);
        let reversed = FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::Reversed));
        let hedge_1 = contract(3, OptionType::Put, TUE, dec!(23450));
        let hedge_2 = contract(4, OptionType::Put, TUE, dec!(23500));
        let hedge_3 = contract(7, OptionType::Put, date(2026, 12, 22), dec!(23500));
        vec![
            fill(at(THU, 14, 5, 12), 2803, long, ce_15_24150(), OrderSide::Buy, dec!(141.20)),
            fill(at(THU, 14, 5, 12), 2803, long, pe_15_24150(), OrderSide::Sell, dec!(124.65)),
            fill(at(THU, 15, 15, 2), 2917, FillRole::BuysHedge, hedge_1, OrderSide::Buy, dec!(9.05)),
            fill(at(FRI, 9, 16, 1), 3037, FillRole::SellsHedge, hedge_1, OrderSide::Sell, dec!(6.25)),
            fill(at(FRI, 15, 15, 2), 3355, FillRole::BuysHedge, hedge_2, OrderSide::Buy, dec!(6.40)),
            fill(at(MON, 9, 16, 1), 4411, FillRole::SellsHedge, hedge_2, OrderSide::Sell, dec!(4.15)),
            fill(at(MON, 15, 15, 2), 4988, FillRole::BuysHedge, hedge_3, OrderSide::Buy, dec!(21.30)),
            fill(at(TUE, 9, 15, 3), 5092, reversed, pe_15_24150(), OrderSide::Buy, dec!(3.10)),
            fill(at(TUE, 9, 15, 4), 5092, reversed, ce_15_24150(), OrderSide::Sell, dec!(129.65)),
            fill(at(TUE, 9, 15, 4), 5092, short, pe_22_24300(), OrderSide::Buy, dec!(194.50)),
            fill(at(TUE, 9, 15, 4), 5092, short, ce_22_24300(), OrderSide::Sell, dec!(196.05)),
            fill(at(TUE, 9, 16, 1), 5099, FillRole::SellsHedge, hedge_3, OrderSide::Sell, dec!(17.55)),
        ]
    }

    fn replay(fills: &[TradeFill]) -> RunTrades {
        let mut trades = RunTrades::new();
        for fill in fills {
            trades.apply(fill);
        }
        trades
    }

    #[test]
    fn e2_pick_54_a_hedge_belongs_to_the_trade_it_was_bought_for_also_when_sold_after_that_trade_ended() {
        let trades = replay(&ema_band_story());
        let [long, short] = trades.trades() else { panic!("two trades: {trades:#?}") };
        // The approved preview's trade 3: legs +3,28,900.00 (CE -34,534.50, PE +3,63,434.50), hedges -8,372.00,
        // -6,727.50 and -11,212.50, the last sold at 09:16 after the trade ended.
        assert_eq!((long.number, long.direction, long.opened_by), (1, Direction::Long, OpenedBy::Reverse));
        assert_eq!(long.legs_booked(), dec!(328900.00));
        assert_eq!(long.hedges_booked, dec!(-26312.00));
        assert_eq!(long.booked, dec!(302588.00));
        assert_eq!(long.hedges(), 3);
        assert_eq!(long.rolls(), 0);
        assert_eq!(long.entered_at, at(THU, 14, 5, 12));
        assert_eq!(long.exit, Some(Exit { at: at(TUE, 9, 15, 4), decision_id: 5092, reason: ExitReason::Reversed }));
        assert!(!trades.still_holds(0), "the hedge is sold: nothing of trade 3 is left");
        assert_eq!(
            long.parts.last().map(|part| (part.kind, part.decision_id, part.booked)),
            Some((PartKind::HedgeSale, 5099, dec!(-11212.50)))
        );
        assert_eq!(
            (short.number, short.direction, short.booked, short.exit),
            (2, Direction::Short, Decimal::ZERO, None)
        );
        assert_eq!(trades.open_trade().map(|trade| trade.number), Some(2));
        assert_eq!(trades.booked(), dec!(302588.00), "every booked rupee is in a trade");
    }

    #[test]
    fn f1_the_open_trade_counts_only_its_own_units() {
        // Brief ALG-8b F1: at 11:24:31 the run card shows trade 4 at -1,06,294.50 (PE 179.20, CE 216.30), not
        // -1,17,507.00 (which counted the hedge sold at 09:16 in it).
        let trades = replay(&ema_band_story());
        let ltp = |instrument_id: u64| match instrument_id {
            5 => Some(dec!(179.20)),
            6 => Some(dec!(216.30)),
            _ => None,
        };
        assert_eq!(trades.open_profit_loss(1, ltp), Some(dec!(-106294.50)));
        // Before 09:16 the hedge is still held, by trade 3: its price does not count in trade 4.
        let before_the_sale = replay(&ema_band_story()[..11]);
        assert_eq!(before_the_sale.open_profit_loss(1, ltp), Some(dec!(-106294.50)));
        assert_eq!(before_the_sale.open_profit_loss(0, ltp), None, "trade 3's hedge has no price here");
        assert!(before_the_sale.still_holds(0));
        assert!(before_the_sale.trades()[0].is_finished(), "trade 3 ended at the reverse, its hedge still held");
        // Rule E6: a missing price makes the open trade unknown.
        assert_eq!(trades.open_profit_loss(1, |id| (id == 5).then_some(dec!(179.20))), None);
    }

    #[test]
    fn b4_last_nights_hedge_still_held_after_the_reverse_at_the_open_belongs_to_the_trade_it_was_bought_for() {
        // Brief ALG-8b B4: between 09:15:04 and 09:16 Positions lists the hedge as trade 3's (here trade 1, as this
        // story numbers them), the new legs as trade 4's (here 2).
        let before_the_sale = replay(&ema_band_story()[..11]);
        assert_eq!(before_the_sale.holder(7), Some(1), "last night's hedge");
        assert_eq!((before_the_sale.holder(5), before_the_sale.holder(6)), (Some(2), Some(2)), "the new legs");
        assert_eq!(before_the_sale.holder(1), None, "the old legs are squared off");
        assert_eq!(replay(&ema_band_story()).holder(7), None, "sold at 09:16");
    }

    #[test]
    fn e1_plan_p18_a_roll_stays_inside_the_trade() {
        let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
        let roll_close = FillRole::ClosesLegs(LegsClosedFor::Roll);
        let flat = FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::FlatSignal)));
        let ce_22 = contract(11, OptionType::Call, date(2026, 12, 22), dec!(24350));
        let pe_22 = contract(12, OptionType::Put, date(2026, 12, 22), dec!(24350));
        let trades = replay(&[
            fill(at(FRI, 10, 0, 2), 100, entry, ce_15_24150(), OrderSide::Buy, dec!(150)),
            fill(at(FRI, 10, 0, 2), 100, entry, pe_15_24150(), OrderSide::Sell, dec!(140)),
            fill(at(TUE, 13, 30, 0), 200, roll_close, pe_15_24150(), OrderSide::Buy, dec!(1.10)),
            fill(at(TUE, 13, 30, 0), 200, roll_close, ce_15_24150(), OrderSide::Sell, dec!(160)),
            fill(at(TUE, 13, 30, 0), 200, FillRole::OpensRollLegs, ce_22, OrderSide::Buy, dec!(186.80)),
            fill(at(TUE, 13, 30, 0), 200, FillRole::OpensRollLegs, pe_22, OrderSide::Sell, dec!(201.95)),
            fill(at(TUE, 14, 0, 2), 300, flat, pe_22, OrderSide::Buy, dec!(190)),
            fill(at(TUE, 14, 0, 2), 300, flat, ce_22, OrderSide::Sell, dec!(196.80)),
        ]);
        let [trade] = trades.trades() else { panic!("one trade: {trades:#?}") };
        assert_eq!((trade.rolls(), trade.entered_at), (1, at(FRI, 10, 0, 2)), "the entry is kept through the roll");
        let rolled = (dec!(160) - dec!(150) + dec!(140) - dec!(1.10)) * Decimal::from(UNITS);
        let exited = (dec!(196.80) - dec!(186.80) + dec!(201.95) - dec!(190)) * Decimal::from(UNITS);
        assert_eq!(trade.booked, rolled + exited);
        let kinds: Vec<PartKind> = trade.parts.iter().map(|part| part.kind).collect();
        assert_eq!(kinds, [PartKind::Entry, PartKind::RollClose, PartKind::RollOpen, PartKind::Exit]);
        let reason = trade.exit.map(|exit| exit.reason);
        assert_eq!(reason, Some(ExitReason::SquaredOff(SquareOffReason::FlatSignal)));
    }

    #[test]
    fn a_roll_whose_new_legs_never_fill_ends_the_trade_at_its_last_fill() {
        let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
        let roll_close = FillRole::ClosesLegs(LegsClosedFor::Roll);
        let mut trades = replay(&[
            fill(at(FRI, 10, 0, 2), 100, entry, ce_15_24150(), OrderSide::Buy, dec!(150)),
            fill(at(FRI, 10, 0, 2), 100, entry, pe_15_24150(), OrderSide::Sell, dec!(140)),
            fill(at(TUE, 13, 30, 0), 200, roll_close, pe_15_24150(), OrderSide::Buy, dec!(1.10)),
            fill(at(TUE, 13, 30, 1), 200, roll_close, ce_15_24150(), OrderSide::Sell, dec!(160)),
        ]);
        assert!(trades.open_trade().is_some(), "between the roll's two steps the trade goes on");
        trades.finish_unfinished_roll();
        let exit = trades.trades()[0].exit;
        assert_eq!(exit, Some(Exit { at: at(TUE, 13, 30, 1), decision_id: 200, reason: ExitReason::RollNotCompleted }));
        assert!(trades.open_trade().is_none());
    }

    #[test]
    fn e3_an_entry_that_never_held_is_a_trade_that_ended_entry_failed_with_its_lone_legs_loss() {
        let entry = FillRole::OpensTrade(Direction::Short, OpenedBy::Entry);
        let trades = replay(&[
            fill(at(MON, 11, 5, 2), 4900, entry, pe_15_24150(), OrderSide::Buy, dec!(120)),
            fill(at(MON, 11, 5, 26), 4900, FillRole::ClosesLoneLeg, pe_15_24150(), OrderSide::Sell, dec!(118.40)),
        ]);
        let [trade] = trades.trades() else { panic!("one trade") };
        assert_eq!(trade.booked, dec!(-1.60) * Decimal::from(UNITS));
        let exit = trade.exit.expect("ended");
        assert_eq!((exit.reason, exit.decision_id, exit.at), (ExitReason::EntryFailed, 4900, at(MON, 11, 5, 26)));
    }

    #[test]
    fn e3_check_positions_squares_off_what_is_left_and_units_of_no_trade_are_their_own_row() {
        let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
        let flat = FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::FlatSignal)));
        let stray = contract(9, OptionType::Call, TUE, dec!(24500));
        let trades = replay(&[
            fill(at(MON, 10, 0, 2), 10, entry, ce_15_24150(), OrderSide::Buy, dec!(150)),
            fill(at(MON, 10, 0, 2), 10, entry, pe_15_24150(), OrderSide::Sell, dec!(140)),
            // The square-off's CE sale fills; its PE buy-back does not (the run needs attention).
            fill(at(MON, 11, 0, 2), 20, flat, ce_15_24150(), OrderSide::Sell, dec!(155)),
            // A roll's new leg with no trade to go to: it belongs to no trade.
            fill(at(MON, 11, 0, 3), 21, FillRole::OpensRollLegs, stray, OrderSide::Buy, dec!(10)),
            fill(at(MON, 11, 30, 0), 30, FillRole::ClosesLeftovers, pe_15_24150(), OrderSide::Buy, dec!(141)),
            fill(at(MON, 11, 30, 0), 30, FillRole::ClosesLeftovers, stray, OrderSide::Sell, dec!(12)),
        ]);
        // The CE sale did not end the trade (its PE was still held): the "stray" roll leg had a trade to go to.
        let [trade] = trades.trades() else { panic!("one trade: {trades:#?}") };
        let exit = trade.exit.expect("Check positions ended it");
        assert_eq!((exit.reason, exit.decision_id), (ExitReason::CheckPositions, 30));
        assert_eq!(trade.booked, (dec!(5) - dec!(1) + dec!(2)) * Decimal::from(UNITS));
        assert!(trades.outside().is_empty());

        let outside_any = replay(&[
            fill(at(MON, 11, 0, 3), 21, FillRole::OpensRollLegs, stray, OrderSide::Buy, dec!(10)),
            fill(at(MON, 11, 30, 0), 30, FillRole::ClosesLeftovers, stray, OrderSide::Sell, dec!(12)),
        ]);
        assert!(outside_any.trades().is_empty());
        let [opened, squared_off] = outside_any.outside() else { panic!("two parts outside any trade") };
        assert_eq!((opened.kind, opened.decision_id, opened.booked), (PartKind::RollOpen, 21, Decimal::ZERO));
        let booked = dec!(2) * Decimal::from(UNITS);
        assert_eq!((squared_off.kind, squared_off.decision_id, squared_off.booked), (PartKind::Leftovers, 30, booked));
    }

    #[test]
    fn pick_17_legs_settled_at_expiry_end_the_trade() {
        let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
        let trades = replay(&[
            fill(at(MON, 10, 0, 2), 10, entry, ce_15_24150(), OrderSide::Buy, dec!(150)),
            fill(at(MON, 10, 0, 2), 10, entry, pe_15_24150(), OrderSide::Sell, dec!(140)),
            fill(at(TUE, 15, 30, 0), 40, FillRole::Settles, ce_15_24150(), OrderSide::Sell, dec!(138.95)),
            fill(at(TUE, 15, 30, 0), 40, FillRole::Settles, pe_15_24150(), OrderSide::Buy, dec!(0)),
        ]);
        let exit = trades.trades()[0].exit.expect("ended");
        assert_eq!((exit.reason, exit.at), (ExitReason::SettledAtExpiry, at(TUE, 15, 30, 0)));
        assert_eq!(trades.trades()[0].booked, (dec!(-11.05) + dec!(140)) * Decimal::from(UNITS));
    }

    #[test]
    fn e1_a_position_taken_by_check_positions_is_a_new_trade_and_ends_the_one_before() {
        let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
        let hedge = contract(3, OptionType::Put, TUE, dec!(23450));
        let mut trades = replay(&[
            fill(at(MON, 10, 0, 2), 10, entry, ce_15_24150(), OrderSide::Buy, dec!(150)),
            fill(at(MON, 10, 0, 2), 10, entry, pe_15_24150(), OrderSide::Sell, dec!(140)),
            fill(at(MON, 15, 15, 2), 11, FillRole::BuysHedge, hedge, OrderSide::Buy, dec!(9)),
        ]);
        trades.take_position(at(MON, 15, 40, 0), 12);
        let [old, taken] = trades.trades() else { panic!("two trades: {trades:#?}") };
        assert_eq!(old.exit.map(|exit| (exit.reason, exit.decision_id)), Some((ExitReason::CheckPositions, 12)));
        assert_eq!((taken.number, taken.direction, taken.opened_by), (2, Direction::Long, OpenedBy::PositionTaken));
        assert_eq!(taken.entered_at, at(MON, 15, 40, 0));
        let ltp = |id: u64| {
            Some(match id {
                1 => dec!(151),
                2 => dec!(139),
                _ => dec!(10),
            })
        };
        assert_eq!(trades.open_profit_loss(1, ltp), Some(dec!(3) * Decimal::from(UNITS)), "both legs and the hedge");
        assert_eq!(trades.open_profit_loss(0, ltp), Some(Decimal::ZERO), "the old trade holds nothing now");
        // The hedge sale books to the taken trade, which owns the hedge now.
        trades.apply(&fill(at(TUE, 9, 16, 1), 13, FillRole::SellsHedge, hedge, OrderSide::Sell, dec!(7)));
        assert_eq!(trades.trades()[1].hedges_booked, dec!(-2) * Decimal::from(UNITS));
    }

    #[test]
    fn pick_53_each_run_numbers_its_trades_in_the_order_they_begin() {
        let flat = FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::FlatSignal)));
        let mut fills = Vec::new();
        for (number, decision) in [(1, 10), (2, 20), (3, 30)] {
            let entry = FillRole::OpensTrade(Direction::Long, OpenedBy::Entry);
            let opened = at(MON, 10, number, 0);
            let closed = at(MON, 11, number, 0);
            fills.push(fill(opened, decision, entry, ce_15_24150(), OrderSide::Buy, dec!(150)));
            fills.push(fill(opened, decision, entry, pe_15_24150(), OrderSide::Sell, dec!(140)));
            fills.push(fill(closed, decision + 1, flat, pe_15_24150(), OrderSide::Buy, dec!(140)));
            fills.push(fill(closed, decision + 1, flat, ce_15_24150(), OrderSide::Sell, dec!(150)));
        }
        let trades = replay(&fills);
        let numbers: Vec<(u32, i64)> =
            trades.trades().iter().map(|trade| (trade.number, trade.entry_decision)).collect();
        assert_eq!(numbers, [(1, 10), (2, 20), (3, 30)]);
        assert!(trades.trades().iter().all(Trade::is_finished));
    }

    #[test]
    fn pick_56_lasted_is_hours_and_minutes_within_a_day_otherwise_trading_days_from_entry_to_exit() {
        let calendar = TradingCalendar::default();
        // The previews' story: 11:05:14 to 14:45:02 the same day; Thu 10 Dec to Tue 15 Dec.
        assert_eq!(lasted(at(MON, 11, 5, 14), at(MON, 14, 45, 2), &calendar), Lasted::Within { hours: 3, minutes: 39 });
        assert_eq!(lasted(at(THU, 14, 5, 12), at(TUE, 9, 15, 4), &calendar), Lasted::TradingDays(4));
        assert_eq!(lasted(at(date(2026, 12, 9), 13, 55, 4), at(THU, 14, 5, 12), &calendar), Lasted::TradingDays(2));
        let holiday = TradingCalendar::new([MON]);
        assert_eq!(lasted(at(FRI, 10, 0, 0), at(TUE, 10, 0, 0), &holiday), Lasted::TradingDays(2));
    }

    /// Any role, contract and side: the shares the trades book always add up to the ledger's figure.
    fn any_fill() -> impl Strategy<Value = (u8, u64, bool, u32, i64)> {
        (0u8..13, 1u64..5, any::<bool>(), 1u32..6, 100i64..20_000)
    }

    fn role_of(code: u8) -> FillRole {
        match code {
            0 => FillRole::OpensTrade(Direction::Long, OpenedBy::Entry),
            1 => FillRole::OpensTrade(Direction::Short, OpenedBy::Reverse),
            2 => FillRole::OpensRollLegs,
            3 => FillRole::ClosesLegs(LegsClosedFor::Roll),
            4 => FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::Reversed)),
            5 => FillRole::ClosesLoneLeg,
            6 => FillRole::BuysHedge,
            7 => FillRole::SellsHedge,
            8 => FillRole::ClosesLeftovers,
            9 => FillRole::Settles,
            10 => FillRole::Other,
            _ => FillRole::ClosesLegs(LegsClosedFor::Exit(ExitReason::SquaredOff(SquareOffReason::MaxLoss))),
        }
    }

    proptest! {
        #[test]
        fn e2_every_booked_rupee_is_in_exactly_one_trade_or_outside_any(
            fills in proptest::collection::vec(any_fill(), 1..60),
            takes in proptest::collection::vec(0usize..60, 0..3),
        ) {
            let mut trades = RunTrades::new();
            let start = at(MON, 9, 15, 0);
            for (number, (role, instrument, buys, lots, paise)) in fills.into_iter().enumerate() {
                if takes.contains(&number) {
                    trades.take_position(start, 1);
                }
                let option = if instrument % 2 == 0 { OptionType::Put } else { OptionType::Call };
                let side = if buys { OrderSide::Buy } else { OrderSide::Sell };
                let decision = i64::try_from(number / 3).unwrap();
                let traded = TradeFill {
                    at: start,
                    decision_id: decision,
                    role: role_of(role),
                    contract: contract(instrument, option, TUE, dec!(24150)),
                    side,
                    units: lots * 65,
                    price: Decimal::new(paise, 2),
                };
                trades.apply(&traded);
            }
            // An average price can have more digits than a decimal keeps (28), so sums of the same bookings in another
            // order can differ far below a paisa; the screens show paise.
            let same = |a: Decimal, b: Decimal| (a - b).abs() < dec!(0.000001);
            let in_trades: Decimal = trades.trades().iter().map(|trade| trade.booked).sum();
            let outside: Decimal = trades.outside().iter().map(|part| part.booked).sum();
            prop_assert!(same(in_trades + outside, trades.booked()), "{} + {} != {}", in_trades, outside, trades.booked());
            let parts: Decimal = trades.trades().iter().flat_map(|trade| &trade.parts).map(|part| part.booked).sum();
            prop_assert!(same(parts, in_trades), "a trade's parts add up to its P&L");
            for line in trades.lines.values() {
                let held: i64 = line.holdings.iter().map(|holding| holding.units).sum();
                prop_assert_eq!(held, line.ledger.units, "the holdings hold exactly the line's open units");
            }
            prop_assert!(trades.trades().iter().filter(|trade| !trade.is_finished()).count() <= 1, "one open trade at most");
        }
    }
}
