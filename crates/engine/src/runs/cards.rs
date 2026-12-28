//! What the screens read about the runs (brief ALG-8 I1 to I4, I7, E1 to E8, D9; addendum F.2, F.5 to F.7; brief ALG-9
//! A1, E6, G1, G5): each run's card with its mode, the Stop new orders switch, the Live switch, each client account's
//! paper ledger and match with the broker, and the day's schedule. Worked out by the service after every change and
//! every second, from its own state, the ledger of fills and the price book; never read from the database, so the
//! screens never wait for it.

use domain::hedge::{HedgeMode, hedge_option};
use domain::market_time::{MARKET_CLOSE, MARKET_OPEN, MarketMoment, SPOT_CLOSE, ist_timestamp};
use domain::orders::{OptionType, OrderSide};
use domain::paper::{LedgerMoney, points_since_entry, todays_profit_loss};
use domain::risk::{MaxLossCheck, OpenProfitLoss, check_max_loss, line_profit_loss};
use domain::run::{Hedge, Legs, OrderGate, PauseReason, RunState, RunStatus, TimedAction};
use domain::side::Direction;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

use super::broker::BrokerMatchView;
use super::opening::{OpeningKind, PRICE_WAIT};
use super::record::{Contract, Prepared, parse_direction};
use super::service::{Entry, Service, Trigger};
use super::settings::minute_text;
use super::store::{LiveSwitch, MatchRow};
use super::words;
use crate::accounts::AccountState;
use crate::brokers::paper::Line;
use crate::runs::ledger;

/// Everything the screens show about the runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Published {
    /// When it was worked out; `None` before the service has started.
    pub at: Option<Timestamp>,
    /// Runs that are not stopped first, by number; then stopped ones, most recently stopped first.
    pub runs: Vec<RunCard>,
    pub switch: SwitchView,
    /// One paper ledger per client account (E7).
    pub ledgers: Vec<LedgerCard>,
    /// Every run's timed actions still to come, soonest first (the Dashboard's schedule; the status bar shows the
    /// first, D9).
    pub schedule: Vec<ScheduledAction>,
    pub market_open: bool,
    /// The last match of the runs' records with the paper ledger, at start-up or each minute (rules G1, G2;
    /// Positions' "Last match", brief ALG-8b B5). The runs it found not matched need attention.
    pub last_match: Option<LastMatch>,
    /// Whether live trading is on (brief ALG-9 A1): the header's switch.
    pub live_switch: LiveSwitch,
    /// Each client account's last match with the broker (E6): Interactive API's Position match card.
    pub broker_matches: Vec<BrokerMatchView>,
}

/// One match of the runs' records with the paper ledger that checked at least one run (rules G1, G2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastMatch {
    pub at: Timestamp,
    /// `start_up` or `minute`.
    pub kind: &'static str,
    /// The runs whose record and ledger lines agreed.
    pub matched: Vec<Uuid>,
    /// The runs they did not agree for (or that had orders out at start-up): each needs attention.
    pub not_matched: Vec<Uuid>,
}

impl LastMatch {
    pub(super) fn of(rows: &[MatchRow]) -> Option<Self> {
        let first = rows.first()?;
        let (matched, not_matched): (Vec<&MatchRow>, Vec<&MatchRow>) = rows.iter().partition(|row| row.matched);
        Some(Self {
            at: first.at,
            kind: first.kind,
            matched: matched.iter().map(|row| row.run_id).collect(),
            not_matched: not_matched.iter().map(|row| row.run_id).collect(),
        })
    }
}

/// One run (rule I1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunCard {
    pub run_id: Uuid,
    /// The run's tag on its orders (rule C9).
    pub run_number: i32,
    pub label: String,
    /// `paper` or `live` (brief ALG-9 B1).
    pub mode: &'static str,
    /// A live run's orders (B9, G1); `None` for a paper run.
    pub live_orders: Option<LiveOrdersView>,
    /// A live run's last match with the broker (E6): "Matches the broker · 11:24:00"; `None` for a paper run.
    pub broker_match: Option<BrokerMatchLine>,
    pub strategy_id: Uuid,
    pub strategy_name: String,
    pub candle_minutes: i64,
    pub alert_row_id: Uuid,
    /// `NSE` or `BSE`.
    pub exchange: &'static str,
    pub instrument: String,
    pub account_id: Uuid,
    pub account_name: String,
    pub lots: u32,
    /// The day's lot size (or the held legs'), when known.
    pub lot_size: Option<u32>,
    /// Lots x lot size (rule A4).
    pub units: Option<u32>,
    pub settings: SettingsView,
    pub started_at: Timestamp,
    pub stopped_at: Option<Timestamp>,
    /// `following`, `paused` or `stopped`.
    pub status: &'static str,
    /// The pause or stop reason, such as `margin_short`.
    pub status_reason: Option<&'static str>,
    pub status_words: String,
    /// The rules' state, such as `entering_long` (rule A1).
    pub state: &'static str,
    /// Such as "Entering Long (waiting for fills)" (rule I2; addendum F.7).
    pub state_words: String,
    /// The operation under way, such as `reverse_to_short`.
    pub operation: Option<&'static str>,
    pub attention: Option<AttentionView>,
    /// What the run waits for before it can send an order (rule A11).
    pub waiting: Option<WaitView>,
    /// An opening being prepared: the strike from live prices and the margin (Q-17).
    pub preparing: Option<PreparingView>,
    /// A change not made for want of fresh prices; the light stays red until the next message (rule I3).
    pub not_placed_at: Option<Timestamp>,
    /// PICK 40: a roll that was not made waits for the run's next message.
    pub roll_waits_for_message: bool,
    /// A hedge buy that was not made waits for the run's next message.
    pub hedge_buy_waits_for_message: bool,
    /// Modify's settings are saved once the run has squared off (rule F2).
    pub modify_pending: bool,
    pub light: LightView,
    pub signal: SignalView,
    pub money: MoneyView,
    /// What the paper ledger holds for the run, legs first, then the hedge, then anything else; and the opening's
    /// contracts still waiting for their fills.
    pub positions: Vec<PositionLine>,
    /// The open P&L of the lines; `None` while unknown (rule E6).
    pub positions_open: Option<Decimal>,
    /// The margin the run blocks on its paper ledger (E8).
    pub margin_blocked: Decimal,
    /// Something it holds or is opening went ahead without a margin figure, so it blocks nothing for it (rule Y3).
    pub margin_not_known: bool,
    /// The decision number of the operation under way.
    pub decision_id: Option<i64>,
    pub schedule: Vec<ScheduledAction>,
}

/// A run's live orders (brief ALG-9 B9), with the Signal card's words (G1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveOrdersView {
    /// `limit` or `market`.
    pub order_type: &'static str,
    pub limit_room_percent: Decimal,
    pub retry_after_secs: u32,
    pub retries_at_best: u32,
    /// "Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room".
    pub words: String,
}

impl LiveOrdersView {
    pub fn of(orders: &domain::live::LiveOrders) -> Self {
        Self {
            order_type: orders.order_type.as_str(),
            limit_room_percent: orders.limit_room_percent,
            retry_after_secs: orders.retry_after_secs,
            retries_at_best: orders.retries_at_best,
            words: words::live_orders_short(orders),
        }
    }
}

/// A live run's Broker match line (E6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokerMatchLine {
    /// `matched`, `differs`, `not_read` or `waiting` (no match yet since the start).
    pub outcome: &'static str,
    pub at: Option<Timestamp>,
    /// "Matches the broker" and, on a difference, which contract.
    pub words: String,
}

/// A run's settings, for Modify and Start a copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettingsView {
    pub max_loss: Option<Decimal>,
    /// `enter_at_once` (On) or `wait_for_new_side` (Off).
    pub start_setting: &'static str,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
    pub hedge_on: bool,
    pub hedge_distance: Decimal,
    /// "15:15".
    pub hedge_buy_at: String,
    pub hedge_sell_at: String,
    pub roll_at: String,
    /// Its live orders, or the defaults Modify to Live shows (brief ALG-9 B9).
    pub live_orders: LiveOrdersView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttentionView {
    pub code: &'static str,
    pub words: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitView {
    pub code: &'static str,
    pub words: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreparingView {
    pub since: Timestamp,
    /// When it stops waiting for prices (10 seconds, Q-17).
    pub until: Timestamp,
    /// Such as "Reversing to Short".
    pub words: String,
    pub decision_id: i64,
}

/// The run's light, always with words (rule I3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LightView {
    /// `ok` (green), `warn` (amber), `error` (red) or `off` (grey).
    pub tone: &'static str,
    /// For the run's header, such as "Following · holds Long".
    pub words: String,
    /// For the list, such as "Long" or "Paused · margin short".
    pub short: String,
}

/// The signal card (addendum F.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SignalView {
    /// The last message's side (`long`, `short`, `flat`).
    pub side: Option<String>,
    pub side_since: Option<Timestamp>,
    pub side_since_price: Option<Decimal>,
    pub candle_time: Option<Timestamp>,
    pub received_at: Option<Timestamp>,
    pub decision_id: Option<i64>,
    /// The last message came while the market was closed and is matched at 09:15 (rule B5).
    pub kept: bool,
    /// `on_time`, `late`, `market_closed` or `off` (paused, stopped or needing attention).
    pub watch: &'static str,
    pub late_since: Option<Timestamp>,
    /// When the light turns red without a message, while on time in market hours.
    pub late_at: Option<Timestamp>,
    /// When the run squares off without a message.
    pub square_off_at: Option<Timestamp>,
}

/// The money card (rules E1 to E6), before charges. `None` is "unknown".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MoneyView {
    pub since_start: Option<Decimal>,
    pub booked: Decimal,
    pub open: Option<Decimal>,
    /// The open trade (E2): `None` without a trade, or while unknown.
    pub trade: Option<Decimal>,
    pub has_trade: bool,
    /// The run's number of the trade (brief ALG-8b E1: each run numbers its trades 1, 2, 3).
    pub trade_number: Option<u32>,
    pub trade_direction: Option<String>,
    pub trade_entered_at: Option<Timestamp>,
    /// Spot when the trade's legs were filled (rule E3), shown with the time it was entered.
    pub trade_entry_spot: Option<Decimal>,
    pub points_since_entry: Option<Decimal>,
    pub today: Option<Decimal>,
    pub max_loss: Option<Decimal>,
    /// The loss counted against the limit (zero while in profit).
    pub max_loss_used: Option<Decimal>,
    pub max_loss_percent: Option<u32>,
    /// A held contract has had no price, or Market Data is down (rule E6).
    pub unknown: bool,
}

/// One line of the run's position card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PositionLine {
    /// `call_leg`, `put_leg`, `hedge` or `other`.
    pub kind: &'static str,
    /// Such as "NIFTY 15 Dec 24250 CE".
    pub contract: String,
    pub instrument_id: u64,
    pub expiry: Date,
    pub strike: Decimal,
    /// `CE` or `PE`.
    pub option: &'static str,
    /// `bought` or `sold`.
    pub side: &'static str,
    pub lots: Option<u32>,
    pub units: u32,
    /// `None` while its orders wait for their fill.
    pub average_price: Option<Decimal>,
    pub last_price: Option<Decimal>,
    /// With no live price (Market Data down): the last price seen and the exchange time of that update, shown dimmed
    /// next to an unknown P&L (brief ALG-8b B2, K-39).
    pub seen_price: Option<Decimal>,
    pub seen_at: Option<Timestamp>,
    pub pnl: Option<Decimal>,
    /// The run's trade these units belong to (brief ALG-8b E1), such as last night's hedge still held by the trade
    /// that ended at the 09:15 open (B4); `None` for an order still waiting for its fill.
    pub trade: Option<u32>,
    /// An order of the opening under way that has not filled yet (addendum F.7).
    pub waiting: bool,
    /// The run needs attention and its record says it holds this, but the paper ledger does not (brief ALG-8b B5).
    pub missing: bool,
    /// A live run's: the units its client account holds at the broker in this contract at the last match (brief
    /// ALG-9 G1, "At the broker").
    pub broker_units: Option<i64>,
}

/// A timed action still to come (rule D9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScheduledAction {
    pub at: Timestamp,
    pub run_id: Uuid,
    pub label: String,
    /// `kept_message`, `hedge_sale`, `roll`, `hedge_buy`.
    pub kind: &'static str,
    pub what: String,
    /// Due already, waiting for the run to be able to send (rule D7) or for its next message (PICK 40).
    pub waits: bool,
}

/// The Stop new orders switch (rule F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SwitchView {
    /// `allowed` or `stopped`.
    pub new_orders: &'static str,
    pub hedge_buys_run: bool,
    pub rolls_run: bool,
    pub since: Option<Timestamp>,
}

impl Default for SwitchView {
    fn default() -> Self {
        Self { new_orders: "allowed", hedge_buys_run: true, rolls_run: true, since: None }
    }
}

/// One client account's paper ledger (rules E7 to E9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LedgerCard {
    pub account_id: Uuid,
    pub account_name: String,
    pub mode: &'static str,
    /// `None` until paper money is set.
    pub period: Option<PeriodView>,
    pub booked: Decimal,
    pub open: Option<Decimal>,
    pub balance: Option<Decimal>,
    pub blocked: Decimal,
    pub available: Option<Decimal>,
    /// Runs on the account that are not stopped.
    pub runs: u32,
    pub open_lines: u32,
    /// A new period can start only while nothing is open (E9).
    pub can_start_new_period: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PeriodView {
    pub number: i32,
    pub money: Decimal,
    pub started_at: Timestamp,
}

impl Service {
    /// The runs as the screens show them now.
    pub fn cards(&self) -> Published {
        let moment = self.moment();
        let mut runs: Vec<RunCard> = self.runs.iter().map(|entry| self.card(entry, &moment)).collect();
        runs.sort_by(|a, b| match (a.stopped_at, b.stopped_at) {
            (None, None) => a.run_number.cmp(&b.run_number),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(a_at), Some(b_at)) => b_at.cmp(&a_at),
        });
        let mut schedule: Vec<ScheduledAction> = runs.iter().flat_map(|card| card.schedule.iter().cloned()).collect();
        schedule.sort_by_key(|action| action.at);
        Published {
            at: Some(moment.at),
            runs,
            switch: switch_view(self.switch.gate, self.switch.since),
            ledgers: self.ledger_cards(),
            schedule,
            market_open: moment.is_market_open(),
            last_match: self.last_match.clone(),
            live_switch: self.live_switch,
            broker_matches: self.broker.views(),
        }
    }

    fn card(&self, entry: &Entry, moment: &MarketMoment) -> RunCard {
        let settings = &entry.settings;
        let run = &entry.record.run;
        let extras = entry.extras();
        let status = run.status();
        let lot_size = extras.legs.as_ref().map(|legs| legs.call.lot_size).or_else(|| self.lot_size_of(entry));
        let waiting = match status {
            RunStatus::Stopped(_) => None,
            _ => self
                .waits_for(settings, moment)
                .map(|wait| WaitView { code: wait.as_str(), words: words::wait_words(wait, &settings.account_name) }),
        };
        let preparing = entry.preparing.as_ref().map(|preparing| PreparingView {
            since: preparing.since,
            until: preparing.since + PRICE_WAIT,
            words: preparing_words(entry, &preparing.trigger, preparing.kind),
            decision_id: preparing.decision_id,
        });
        let (positions, positions_open) = self.positions_of(entry);
        let money = self.money_of(entry, moment);
        let signal = signal_of(entry, moment);
        let light =
            light_of(entry, waiting.as_ref(), money.unknown && positions_open.is_none(), preparing.as_ref(), moment);
        let (status_name, status_reason) = match status {
            RunStatus::Following => ("following", None),
            RunStatus::Paused(reason) => ("paused", Some(reason.as_str())),
            RunStatus::Stopped(reason) => ("stopped", Some(reason.as_str())),
        };
        RunCard {
            run_id: entry.run_id(),
            run_number: settings.run_number,
            label: settings.label.clone(),
            mode: settings.mode.as_str(),
            live_orders: settings.mode.is_live().then(|| LiveOrdersView::of(&settings.live_orders)),
            broker_match: settings.mode.is_live().then(|| self.broker_match_line(entry)),
            strategy_id: settings.strategy_id,
            strategy_name: settings.strategy_name.clone(),
            candle_minutes: settings.candle.minutes(),
            alert_row_id: settings.alert_row_id,
            exchange: settings.instrument.exchange.as_str(),
            instrument: settings.instrument.name.clone(),
            account_id: settings.account_id,
            account_name: settings.account_name.clone(),
            lots: settings.lots,
            lot_size,
            units: lot_size.and_then(|size| size.checked_mul(settings.lots)),
            settings: SettingsView {
                max_loss: settings.max_loss.map(domain::risk::MaxLoss::rupees),
                start_setting: settings.start.as_str(),
                alert_after_secs: settings.watch.alert_after.as_secs(),
                square_off_after_secs: settings.watch.square_off_after.as_secs(),
                hedge_on: settings.hedge.mode == HedgeMode::On,
                hedge_distance: settings.hedge.distance_percent,
                hedge_buy_at: minute_text(settings.hedge.buy_at),
                hedge_sell_at: minute_text(settings.hedge.sell_at),
                roll_at: minute_text(settings.roll_at),
                live_orders: LiveOrdersView::of(&settings.live_orders),
            },
            started_at: settings.started_at,
            stopped_at: settings.stopped_at,
            status: status_name,
            status_reason,
            status_words: words::status_words(status),
            state: run.state().as_str(),
            state_words: words::state_words(run.state(), run.operation()),
            operation: run.operation().map(domain::run::Operation::as_str),
            attention: run
                .attention()
                .map(|attention| AttentionView { code: attention.as_str(), words: words::attention_words(attention) }),
            waiting,
            preparing,
            not_placed_at: extras.not_placed_at,
            roll_waits_for_message: extras.roll_waits_for_message,
            hedge_buy_waits_for_message: extras.hedge_buy_waits_for_message,
            modify_pending: extras.pending_settings.is_some(),
            light,
            signal,
            money,
            positions,
            positions_open,
            margin_blocked: extras.margin_blocked(),
            margin_not_known: extras.margin_not_known(),
            decision_id: extras.decision_id,
            schedule: self.schedule_of(entry, moment),
        }
    }

    /// The lot size of the instrument's nearest expiry in today's list.
    pub fn lot_size_of(&self, entry: &Entry) -> Option<u32> {
        let list = self.market.list.as_ref()?;
        let instrument = list.list.get(&entry.settings.instrument)?;
        instrument.expiries.values().find_map(|series| series.size()).map(|size| size.lot_size)
    }

    /// Rule C2: the expiry a new trade of the run would use on `day`, from the instrument's expiries in today's list.
    fn new_trade_expiry(&self, entry: &Entry, day: Date) -> Option<Date> {
        let list = self.market.list.as_ref()?;
        let instrument = list.list.get(&entry.settings.instrument)?;
        let expiries: Vec<Date> = instrument.expiries.keys().copied().collect();
        domain::expiry::expiry_for_new_trade(day, &expiries, &self.deps.calendar.trading).map(|choice| choice.expiry)
    }

    /// The paper ledger's lines for the run, named after what the record says they are.
    pub(super) fn positions_of(&self, entry: &Entry) -> (Vec<PositionLine>, Option<Decimal>) {
        let run_id = entry.run_id();
        let extras = entry.extras();
        let prices = self.deps.market_data.prices();
        let lines = self.ledger.open_lines_of(run_id);
        let open = match ledger::open_profit_loss_of(&lines, prices, self.market.data_down) {
            OpenProfitLoss::Known(open) => Some(open),
            OpenProfitLoss::Unknown => None,
        };
        let kind_of = |instrument_id: u64| {
            let is = |contract: &Contract| contract.instrument_id == instrument_id;
            let prepared_legs = extras.prepared_legs().and_then(|prepared| match prepared {
                Prepared::Legs { call, put, .. } => Some((call, put)),
                Prepared::Hedge { .. } => None,
            });
            if extras.legs.as_ref().is_some_and(|legs| is(&legs.call))
                || prepared_legs.is_some_and(|(call, _)| is(call))
            {
                "call_leg"
            } else if extras.legs.as_ref().is_some_and(|legs| is(&legs.put))
                || prepared_legs.is_some_and(|(_, put)| is(put))
            {
                "put_leg"
            } else if extras.hedge.as_ref().is_some_and(|hedge| is(&hedge.contract))
                || matches!(extras.prepared_hedge(), Some(Prepared::Hedge { contract, .. }) if is(contract))
            {
                "hedge"
            } else {
                "other"
            }
        };
        let instrument = &entry.settings.instrument.name;
        let run_trades = self.trades.get(&run_id);
        let mut rows: Vec<PositionLine> = lines
            .iter()
            .map(|line| {
                let last_price = ledger::last_price(line, prices, self.market.data_down);
                let seen = if last_price.is_none() { ledger::last_seen(line, prices) } else { None };
                let side = if line.units > 0 { OrderSide::Buy } else { OrderSide::Sell };
                let units = u32::try_from(line.units.unsigned_abs()).unwrap_or(u32::MAX);
                PositionLine {
                    kind: kind_of(line.instrument_id),
                    contract: line_name(instrument, line),
                    instrument_id: line.instrument_id,
                    expiry: line.expiry,
                    strike: line.strike,
                    option: line.option.as_str(),
                    side: side_name(side),
                    lots: line.lot_size.filter(|size| *size > 0 && units % size == 0).map(|size| units / size),
                    units,
                    average_price: Some(line.average_price),
                    last_price,
                    seen_price: seen.map(|(price, _)| price),
                    seen_at: seen.and_then(|(_, at)| at),
                    pnl: last_price.map(|last| line_profit_loss(side, units, line.average_price, last)),
                    trade: run_trades.and_then(|run_trades| run_trades.holder(line.instrument_id)),
                    waiting: false,
                    missing: false,
                    broker_units: None,
                }
            })
            .collect();
        // Addendum F.7: the opening's contracts still waiting for their fills show as waiting, never as held.
        if entry.stepping || entry.record.run.current_step().is_some() {
            for (contract, side, lots, units, kind) in pending_contracts(entry) {
                let filled = rows.iter().any(|row| row.instrument_id == contract.instrument_id);
                if !filled {
                    rows.push(PositionLine {
                        kind,
                        contract: contract.short_name(instrument),
                        instrument_id: contract.instrument_id,
                        expiry: contract.expiry,
                        strike: contract.strike,
                        option: contract.option_type().as_str(),
                        side: side_name(side),
                        lots: Some(lots),
                        units,
                        average_price: None,
                        last_price: None,
                        seen_price: None,
                        seen_at: None,
                        pnl: None,
                        trade: None,
                        waiting: true,
                        missing: false,
                        broker_units: None,
                    });
                }
            }
        }
        // Brief ALG-8b B5: a run that needs attention has nothing waiting; what its record says it holds and the paper
        // ledger does not is listed as missing.
        if entry.record.run.attention().is_some() {
            for row in rows.iter_mut().filter(|row| row.waiting) {
                row.waiting = false;
                row.missing = true;
            }
            for (contract, side, lots, units, kind) in record_contracts(entry) {
                if !rows.iter().any(|row| row.instrument_id == contract.instrument_id) {
                    rows.push(PositionLine {
                        kind,
                        contract: contract.short_name(instrument),
                        instrument_id: contract.instrument_id,
                        expiry: contract.expiry,
                        strike: contract.strike,
                        option: contract.option_type().as_str(),
                        side: side_name(side),
                        lots: Some(lots),
                        units,
                        average_price: None,
                        last_price: None,
                        seen_price: None,
                        seen_at: None,
                        pnl: None,
                        trade: None,
                        waiting: false,
                        missing: true,
                        broker_units: None,
                    });
                }
            }
        }
        // Call leg, put leg, hedge (brief ALG-8b B1), then lines the record does not name.
        let rank = |kind: &str| match kind {
            "call_leg" => 0,
            "put_leg" => 1,
            "hedge" => 2,
            _ => 3,
        };
        rows.sort_by_key(|row| rank(row.kind));
        // Brief ALG-9 G1: a live run's lines show what its account holds at the broker in each contract.
        if entry.settings.mode.is_live()
            && let Some(view) = self.broker.view_of(entry.settings.account_id)
        {
            for row in &mut rows {
                row.broker_units = view
                    .contracts
                    .iter()
                    .find(|contract| contract.instrument_id == row.instrument_id)
                    .map_or(Some(0), |contract| Some(contract.broker_units));
            }
        }
        (rows, open)
    }

    /// E6: "Matches the broker · 11:24:00", or what differs.
    fn broker_match_line(&self, entry: &Entry) -> BrokerMatchLine {
        let Some(view) = self.broker.view_of(entry.settings.account_id) else {
            return BrokerMatchLine {
                outcome: "waiting",
                at: None,
                words: "Not matched with the broker yet: it is matched once the client account is logged in".to_owned(),
            };
        };
        let run_number = entry.settings.run_number;
        let differing: Vec<&super::broker::ContractMatch> = view
            .contracts
            .iter()
            .filter(|contract| contract.state == "differs" && contract.runs.contains(&run_number))
            .collect();
        let (outcome, words) = match view.outcome {
            "not_read" => ("not_read", "The broker’s positions could not be read".to_owned()),
            _ if !differing.is_empty() => (
                "differs",
                differing
                    .iter()
                    .map(|contract| {
                        format!(
                            "{}: the runs hold {}, the broker {}",
                            contract.contract, contract.runs_units, contract.broker_units
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
            _ => ("matched", "Matches the broker".to_owned()),
        };
        BrokerMatchLine { outcome, at: Some(view.at), words }
    }

    /// The money card (rules E1 to E6).
    fn money_of(&self, entry: &Entry, moment: &MarketMoment) -> MoneyView {
        let run_id = entry.run_id();
        let settings = &entry.settings;
        let extras = entry.extras();
        let lines = self.ledger.open_lines_of(run_id);
        let open = ledger::open_profit_loss_of(&lines, self.deps.market_data.prices(), self.market.data_down);
        let booked = self.booked_since_start(entry);
        let open_known = match open {
            OpenProfitLoss::Known(open) => Some(open),
            OpenProfitLoss::Unknown => None,
        };
        let since_start = open_known.map(|open| booked + open);
        let trade = extras.trade.as_ref();
        // F1 (brief ALG-8b E2): the trade's own fills and units only, so last night's hedge sold at 09:16 after a change
        // at the open stays with the trade it was bought for. While a reverse is under way, or after a settlement at
        // expiry, the card's trade is the run's newest one, which has just ended.
        let prices = self.deps.market_data.prices();
        let data_down = self.market.data_down;
        let price_of = |instrument_id: u64| {
            self.ledger.open_line(run_id, instrument_id).and_then(|line| ledger::last_price(line, prices, data_down))
        };
        let newest = self.trades.get(&run_id).and_then(|run_trades| Some((run_trades, run_trades.trades().last()?)));
        let trade_profit_loss = newest.and_then(|(run_trades, newest)| {
            run_trades.profit_loss(usize::try_from(newest.number).ok()?.checked_sub(1)?, price_of)
        });
        let trade_direction = trade.and_then(|trade| parse_direction(&trade.direction));
        let points = match (trade.and_then(|trade| trade.entry_spot), trade_direction, self.spot_of_entry(entry)) {
            (Some(entry_spot), Some(direction), Some(spot_now)) => {
                Some(points_since_entry(direction, entry_spot, spot_now))
            }
            _ => None,
        };
        let (max_loss_used, max_loss_percent) = match check_max_loss(settings.max_loss, booked, open) {
            MaxLossCheck::Within { used } => (Some(used), settings.max_loss.map(|limit| percent(used, limit.rupees()))),
            MaxLossCheck::Reached => (Some(-(booked + open_known.unwrap_or_default())), Some(100)),
            MaxLossCheck::NoLimit | MaxLossCheck::Unknown => (None, None),
        };
        MoneyView {
            since_start,
            booked,
            open: open_known,
            trade: trade.and(trade_profit_loss),
            has_trade: trade.is_some(),
            trade_number: trade.and(newest.map(|(_, newest)| newest.number)),
            trade_direction: trade.map(|trade| trade.direction.clone()),
            trade_entered_at: trade.map(|trade| trade.entered_at),
            trade_entry_spot: trade.and_then(|trade| trade.entry_spot),
            points_since_entry: points,
            today: since_start.and_then(|since_start| self.today_of(entry, since_start, moment)),
            max_loss: settings.max_loss.map(domain::risk::MaxLoss::rupees),
            max_loss_used,
            max_loss_percent,
            unknown: open_known.is_none(),
        }
    }

    /// E4 (PICK 20): today's P&L against the last close's snapshot; a run started since that close counts all of it,
    /// also one whose mode changed since (brief ALG-9 B5: its money starts afresh).
    fn today_of(&self, entry: &Entry, since_start: Decimal, moment: &MarketMoment) -> Option<Decimal> {
        let last_close = self
            .snapshots
            .get(&entry.run_id())
            .and_then(|snapshots| snapshots.last_close)
            .filter(|snapshot| ist_timestamp(snapshot.trading_day, MARKET_CLOSE) >= entry.settings.started_at);
        match last_close {
            Some(snapshot) => snapshot.since_start.map(|at_close| todays_profit_loss(since_start, Some(at_close))),
            None => {
                let calendar = &self.deps.calendar.trading;
                let last_close_day = if moment.is_trading_day && moment.time >= MARKET_CLOSE {
                    moment.date
                } else {
                    calendar.previous_trading_day(moment.date)
                };
                let started_since = entry.settings.started_at >= ist_timestamp(last_close_day, MARKET_CLOSE);
                started_since.then(|| todays_profit_loss(since_start, None))
            }
        }
    }

    /// Spot now for the run's instrument (the card shows points since entry from it).
    fn spot_of_entry(&self, entry: &Entry) -> Option<Decimal> {
        self.index_of(entry.run_id()).and_then(|index| self.spot_of(index))
    }

    /// The run's timed actions still to come (rule D9).
    fn schedule_of(&self, entry: &Entry, moment: &MarketMoment) -> Vec<ScheduledAction> {
        let run = &entry.record.run;
        if matches!(run.status(), RunStatus::Stopped(_)) || run.attention().is_some() {
            return Vec::new();
        }
        let settings = &entry.settings;
        let extras = entry.extras();
        let calendar = &self.deps.calendar.trading;
        // The day whose timed actions are still to come: they end with spot at 15:30.
        let is_today = moment.is_trading_day && moment.time < SPOT_CLOSE;
        let day = if is_today { moment.date } else { calendar.next_trading_day(moment.date) };
        let next_day = calendar.next_trading_day(day);
        let waits = self.waits_for(settings, moment).is_some();
        let mut actions = Vec::new();
        let mut add = |date: Date, time: Time, kind: &'static str, what: String, held_back: bool| {
            let at = ist_timestamp(date, time);
            let due = at <= moment.at;
            actions.push(ScheduledAction {
                at: if due { moment.at } else { at },
                run_id: entry.run_id(),
                label: settings.label.clone(),
                kind,
                what,
                waits: held_back || (due && waits),
            });
        };
        if let Some(kept) = &extras.kept_message
            && !moment.is_spot_open()
        {
            let what = format!("Match the kept message ({})", side_words(&kept.side));
            add(day, MARKET_OPEN, "kept_message", what, false);
        }
        let sale_today = match run.hedge() {
            Hedge::Held { bought_on, .. } if bought_on < day => Some(day),
            Hedge::Held { .. } => Some(next_day),
            Hedge::None => None,
        };
        if let Some(sale_day) = sale_today {
            let name = extras.hedge.as_ref().map(|hedge| hedge.contract.short_name(&settings.instrument.name));
            let what = name.map_or_else(|| "Sell the hedge".to_owned(), |name| format!("Sell the hedge ({name})"));
            add(sale_day, settings.hedge.sell_at, "hedge_sale", what, false);
        }
        if let Legs::Held { direction, expiry } = run.legs() {
            let gate_stops_roll =
                matches!(self.switch.gate, OrderGate::NewOrdersStopped { roll: TimedAction::Stopped, .. });
            // Rule C2: on expiry day new trades use the next expiry, which is where the roll goes.
            let to = self
                .new_trade_expiry(entry, expiry)
                .map_or_else(|| "the next expiry".to_owned(), |next| next.strftime("%-d %b").to_string());
            if expiry == day {
                let what = if gate_stops_roll {
                    format!(
                        "Square off {} (expires today; rolls are stopped)",
                        legs_name(extras, &settings.instrument.name)
                    )
                } else if extras.roll_waits_for_message {
                    format!("Roll to {to}: waits for the next message (no strike at the roll time)")
                } else {
                    format!(
                        "Roll to {to}: square off {}, open {} in {to} on a strike chosen again, {}",
                        held_legs_words(extras),
                        words::direction_words(direction),
                        words::lots_words(u64::from(settings.lots))
                    )
                };
                add(day, settings.roll_at, "roll", what, extras.roll_waits_for_message);
            } else if expiry > day {
                // Rule D9 and the approved preview: the roll shows from the day the legs are entered, on its own day.
                let what = if gate_stops_roll {
                    format!(
                        "Square off {} (expiry day; rolls are stopped)",
                        legs_name(extras, &settings.instrument.name)
                    )
                } else {
                    format!("Roll to {to} (expiry day)")
                };
                add(expiry, settings.roll_at, "roll", what, false);
            }
            let hedge_buy_due = settings.hedge.mode == HedgeMode::On && !run.hedge().is_held();
            let gate_stops_hedge =
                matches!(self.switch.gate, OrderGate::NewOrdersStopped { hedge_buy: TimedAction::Stopped, .. });
            if hedge_buy_due && !gate_stops_hedge && matches!(run.status(), RunStatus::Following | RunStatus::Paused(_))
            {
                let what = if extras.hedge_buy_waits_for_message {
                    "Buy the hedge: waits for the next message".to_owned()
                } else {
                    let option = hedge_option(direction);
                    let place = if option == OptionType::Put { "below" } else { "above" };
                    // Rule C2: the hedge uses the expiry a new trade uses that day, named once the day's list has it.
                    let expiry =
                        self.new_trade_expiry(entry, day).map(|expiry| format!("{}, ", expiry.strftime("%-d %b")));
                    format!(
                        "Buy hedge: {} about {}% {place} spot, {}{}",
                        option.as_str(),
                        settings.hedge.distance_percent.normalize(),
                        expiry.unwrap_or_default(),
                        words::lots_words(u64::from(settings.lots))
                    )
                };
                add(day, settings.hedge.buy_at, "hedge_buy", what, extras.hedge_buy_waits_for_message);
                add(next_day, settings.hedge.sell_at, "hedge_sale", "Sell the hedge".to_owned(), false);
            }
        }
        actions.sort_by_key(|action| action.at);
        actions
    }

    /// One card per client account that is linked, has paper money or is used by a run (rules E7 to E9).
    fn ledger_cards(&self) -> Vec<LedgerCard> {
        let status = self.deps.accounts.status();
        let mut cards = Vec::new();
        for account in &status.accounts {
            let used = self.runs.iter().any(|entry| entry.settings.account_id == account.account_id);
            let has_period = self.periods.contains_key(&account.account_id);
            if matches!(account.state, AccountState::Unlinked) && !used && !has_period {
                continue;
            }
            cards.push(self.ledger_card(account.account_id, &account.name));
        }
        cards
    }

    fn ledger_card(&self, account_id: Uuid, name: &str) -> LedgerCard {
        let period = self.periods.get(&account_id);
        // Brief ALG-9 B7: the paper ledger counts the account's paper runs only; live money is the broker's.
        let paper_runs: std::collections::BTreeSet<Uuid> = self
            .runs
            .iter()
            .filter(|entry| entry.settings.account_id == account_id && !entry.settings.mode.is_live())
            .map(Entry::run_id)
            .collect();
        let lines: Vec<&Line> = self
            .ledger
            .open_lines_of_account(account_id)
            .into_iter()
            .filter(|line| paper_runs.contains(&line.run_id))
            .collect();
        let open = match ledger::open_profit_loss_of(&lines, self.deps.market_data.prices(), self.market.data_down) {
            OpenProfitLoss::Known(open) => Some(open),
            OpenProfitLoss::Unknown => None,
        };
        let blocked: Decimal = self
            .runs
            .iter()
            .filter(|entry| paper_runs.contains(&entry.run_id()))
            .map(|entry| entry.extras().margin_blocked())
            .sum();
        let booked = period.map_or(Decimal::ZERO, |period| self.ledger.booked_of_period(period.period_id));
        let money = period.map(|period| LedgerMoney { money: period.money, booked, open, blocked });
        let runs = self
            .runs
            .iter()
            .filter(|entry| {
                paper_runs.contains(&entry.run_id()) && !matches!(entry.record.run.status(), RunStatus::Stopped(_))
            })
            .count();
        let busy = self.runs.iter().any(|entry| paper_runs.contains(&entry.run_id()) && entry.is_busy());
        LedgerCard {
            account_id,
            account_name: name.to_owned(),
            mode: "paper",
            period: period.map(|period| PeriodView {
                number: period.number,
                money: period.money,
                started_at: period.started_at,
            }),
            booked,
            open,
            balance: money.and_then(|money| money.balance()),
            blocked,
            available: money.and_then(|money| money.available()),
            runs: u32::try_from(runs).unwrap_or(u32::MAX),
            open_lines: u32::try_from(lines.len()).unwrap_or(u32::MAX),
            can_start_new_period: lines.is_empty() && blocked.is_zero() && !busy,
        }
    }
}

/// The switch as the header shows it.
pub fn switch_view(gate: OrderGate, since: Option<Timestamp>) -> SwitchView {
    match gate {
        OrderGate::Open => SwitchView { since, ..SwitchView::default() },
        OrderGate::NewOrdersStopped { hedge_buy, roll } => SwitchView {
            new_orders: "stopped",
            hedge_buys_run: hedge_buy == TimedAction::StillRuns,
            rolls_run: roll == TimedAction::StillRuns,
            since,
        },
    }
}

/// The signal card's watch (rule D5).
fn signal_of(entry: &Entry, moment: &MarketMoment) -> SignalView {
    let extras = entry.extras();
    let run = &entry.record.run;
    let message = extras.last_message.as_ref();
    let watching = run.status() == RunStatus::Following && run.attention().is_none();
    let watch = if !watching {
        domain::watch::SignalWatch::MarketClosed
    } else {
        let since = extras.watching_since.unwrap_or(entry.settings.started_at);
        domain::watch::check_signals(message.map(|m| m.received_at), since, moment, &entry.settings.watch)
    };
    let (watch_name, late_since) = match watch {
        _ if !watching => ("off", None),
        domain::watch::SignalWatch::Late { since } | domain::watch::SignalWatch::SquareOffDue { since } => {
            ("late", Some(since))
        }
        other => (other.as_str(), None),
    };
    let counted_from =
        [Some(ist_timestamp(moment.date, MARKET_OPEN)), extras.watching_since, message.map(|m| m.received_at)]
            .into_iter()
            .flatten()
            .max();
    let open_now = watching && moment.is_spot_open();
    SignalView {
        side: message.map(|m| m.side.clone()),
        side_since: message.map(|m| m.side_since),
        side_since_price: message.map(|m| m.side_since_price),
        candle_time: message.map(|m| m.candle_time),
        received_at: message.map(|m| m.received_at),
        decision_id: message.map(|m| m.decision_id),
        kept: extras.kept_message.is_some(),
        watch: watch_name,
        late_since,
        late_at: counted_from.filter(|_| open_now).map(|from| from + entry.settings.watch.alert_after),
        square_off_at: counted_from.filter(|_| open_now).map(|from| from + entry.settings.watch.square_off_after),
    }
}

/// The run's light (rule I3, PICK 32).
fn light_of(
    entry: &Entry,
    waiting: Option<&WaitView>,
    pnl_unknown: bool,
    preparing: Option<&PreparingView>,
    moment: &MarketMoment,
) -> LightView {
    let run = &entry.record.run;
    let extras = entry.extras();
    let held = match run.legs().direction() {
        Some(direction) => words::direction_words(direction).to_owned(),
        None => "Flat".to_owned(),
    };
    let light = |tone: &'static str, words: String, short: String| LightView { tone, words, short };
    match run.status() {
        RunStatus::Stopped(reason) => {
            let why = if reason == domain::run::StopReason::MaxLoss { "max loss" } else { "by you" };
            return light("off", words::status_words(run.status()), format!("Stopped · {why}"));
        }
        _ if run.attention().is_some() => {
            let attention = run.attention().map_or("", words::attention_words);
            return light("error", format!("Needs attention: {attention}"), "Needs attention".to_owned());
        }
        RunStatus::Paused(
            reason @ (PauseReason::OrderFailed
            | PauseReason::MarginShort
            | PauseReason::MarginNotChecked
            | PauseReason::SignalsMissing),
        ) => {
            let why = format!("Paused · {}", words::pause_words(reason));
            return light("error", why.clone(), why);
        }
        _ => {}
    }
    if extras.not_placed_at.is_some() && preparing.is_none() {
        return light(
            "error",
            format!("Holds {held} · change not made: no fresh prices"),
            format!("{held} · change not made"),
        );
    }
    if entry.late {
        return light("error", format!("Holds {held} · signals late"), format!("{held} · signals late"));
    }
    if pnl_unknown {
        return light("error", format!("Holds {held} · P&L unknown"), format!("{held} · P&L unknown"));
    }
    if let Some(preparing) = preparing {
        return light(
            "warn",
            format!("{} · waiting for fresh prices", preparing.words),
            format!("{} · waiting for prices", preparing.words),
        );
    }
    if let Some(waiting) = waiting {
        return light("warn", waiting.words.clone(), format!("{held} · waiting"));
    }
    if let RunStatus::Paused(reason) = run.status() {
        // The approved preview: "Paused by you" in amber; the other pauses name their reason.
        let why = if reason == PauseReason::ByOwner {
            "Paused by you".to_owned()
        } else {
            format!("Paused · {}", words::pause_words(reason))
        };
        return light("warn", why.clone(), why);
    }
    if run.operation().is_some() {
        // The approved preview: "Reversing to Short · waiting for fills" over the run, "Reversing · waiting for fills"
        // in the list. The position rows keep addendum F.7's "Reversing to Short (waiting for fills)".
        let state = words::state_words(run.state(), run.operation());
        let doing = state.trim_end_matches(" (waiting for fills)");
        let short = match run.state() {
            RunState::Reversing => "Reversing",
            RunState::Rolling => "Rolling",
            _ => doing,
        };
        return light("warn", format!("{doing} · waiting for fills"), format!("{short} · waiting for fills"));
    }
    if extras.kept_message.is_some() {
        let now = if moment.is_market_open() { "Following ·" } else { "Market closed:" };
        return light("warn", format!("{now} the last message is matched at 09:15"), held);
    }
    let holds = if run.legs() == Legs::None { "Flat".to_owned() } else { format!("holds {held}") };
    light("ok", format!("Following · {holds}"), held)
}

/// Such as "Reversing to Short", for an opening being prepared.
fn preparing_words(entry: &Entry, trigger: &Trigger, kind: OpeningKind) -> String {
    match (trigger, kind) {
        (Trigger::RollTime, _) => "Rolling to the next expiry".to_owned(),
        (_, OpeningKind::Hedge(_)) => "Buying the hedge".to_owned(),
        (_, OpeningKind::Legs(direction)) if entry.record.run.legs() == Legs::None => {
            format!("Entering {}", words::direction_words(direction))
        }
        (_, OpeningKind::Legs(direction)) => format!("Reversing to {}", words::direction_words(direction)),
    }
}

/// The contracts of the opening under way: the prepared legs (Buy leg first) and hedge.
fn pending_contracts(entry: &Entry) -> Vec<(&Contract, OrderSide, u32, u32, &'static str)> {
    let mut pending = Vec::new();
    for prepared in &entry.extras().prepared {
        match prepared {
            Prepared::Legs { call, put, lots, units, .. } => {
                let direction = entry
                    .record
                    .run
                    .operation()
                    .and_then(|operation| match operation {
                        domain::run::Operation::Enter(direction)
                        | domain::run::Operation::Reverse(direction)
                        | domain::run::Operation::Roll(direction) => Some(direction),
                        _ => None,
                    })
                    .unwrap_or(Direction::Long);
                let (call_side, put_side) = match direction {
                    Direction::Long => (OrderSide::Buy, OrderSide::Sell),
                    Direction::Short => (OrderSide::Sell, OrderSide::Buy),
                };
                pending.push((call, call_side, *lots, *units, "call_leg"));
                pending.push((put, put_side, *lots, *units, "put_leg"));
            }
            Prepared::Hedge { contract, lots, units, .. } => {
                pending.push((contract, OrderSide::Buy, *lots, *units, "hedge"))
            }
        }
    }
    pending
}

/// What the run's record says it holds: its legs, on the sides of their direction, and its hedge (bought).
fn record_contracts(entry: &Entry) -> Vec<(&Contract, OrderSide, u32, u32, &'static str)> {
    let extras = entry.extras();
    let mut held = Vec::new();
    if let (Some(legs), Some(direction)) = (&extras.legs, entry.record.run.legs().direction()) {
        let (call_side, put_side) = match direction {
            Direction::Long => (OrderSide::Buy, OrderSide::Sell),
            Direction::Short => (OrderSide::Sell, OrderSide::Buy),
        };
        held.push((&legs.call, call_side, legs.lots, legs.units, "call_leg"));
        held.push((&legs.put, put_side, legs.lots, legs.units, "put_leg"));
    }
    if let Some(hedge) = &extras.hedge {
        held.push((&hedge.contract, OrderSide::Buy, hedge.lots, hedge.units, "hedge"));
    }
    held
}

fn legs_name(extras: &super::record::Extras, instrument: &str) -> String {
    extras.legs.as_ref().map_or_else(|| "the legs".to_owned(), |_| format!("{instrument} {}", held_legs_words(extras)))
}

/// The held legs by expiry and strike, as a run's own card names them: "15 Dec 24250".
fn held_legs_words(extras: &super::record::Extras) -> String {
    extras.legs.as_ref().map_or_else(
        || "the legs".to_owned(),
        |legs| format!("{} {}", legs.call.expiry.strftime("%-d %b"), legs.call.strike.normalize()),
    )
}

pub(super) fn line_name(instrument: &str, line: &Line) -> String {
    format!("{instrument} {} {} {}", line.expiry.strftime("%-d %b"), line.strike.normalize(), line.option.as_str())
}

const fn side_name(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "bought",
        OrderSide::Sell => "sold",
    }
}

fn side_words(side: &str) -> &'static str {
    match side {
        "long" => "Long",
        "short" => "Short",
        _ => "Flat",
    }
}

/// `used` of `limit` in whole percent, at most 100.
fn percent(used: Decimal, limit: Decimal) -> u32 {
    if limit <= Decimal::ZERO {
        return 0;
    }
    let percent = (used * Decimal::ONE_HUNDRED / limit).floor();
    u32::try_from(percent.mantissa().max(0)).unwrap_or(100).min(100)
}
