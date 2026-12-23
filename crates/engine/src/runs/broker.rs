//! The match of each client account's live runs with the broker's net positions (brief ALG-9 E1 to E6; plan p.20 safety
//! rule 6, p.21 rule 15; addendum C.10, D.5; Q-23). At start-up, before any of the account's live runs acts, and every
//! minute in market hours: per contract, the broker's net quantity against the sum of what the account's live runs hold
//! (paper runs never count, B7). A contract in which a live run has orders out sits out that minute. A difference is
//! read once more 2 seconds later before it counts (the broker's positions can trail its fills by a moment); then the
//! live runs holding that contract need attention and act on nothing, and an alert names the account, the contract and
//! both quantities. The owner corrects it in Check positions: the app never trades on a difference (Q-23). A position no
//! live run holds is the broker's own ("Not from" the app on the screens), alerted once a day per contract and changing
//! no run (E4).
//! Every result is stored. Check positions on a live run (E5) shows, per contract the run trades, what it holds beside
//! what the broker holds for it, and brings its record to the broker's before it takes or squares off.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use domain::instruments::ContractIndex;
use domain::market_time::MarketMoment;
use domain::run::{Attention, RunStatus};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use domain::orders::OrderSide;
use rust_decimal::Decimal;

use super::service::{Done, Service};
use super::{cards, ledger, live};
use crate::accounts::BrokerAccess;
use crate::brokers::paper::{Fill, Line};
use crate::brokers::xts::Segment;
use crate::brokers::xts::book::BrokerPosition;
use crate::brokers::xts::rest::XtsError;
use crate::events::{EngineEvent, NoticeLink};
use crate::instruments::daily::DayList;
use crate::platform::db;

/// E2 (PICK 110): a difference is read once more this long after the first read before it counts.
const SECOND_READ_AFTER: Duration = Duration::from_secs(2);
/// A start-up match whose read failed is asked again after this long.
const START_UP_AGAIN_AFTER: jiff::SignedDuration = jiff::SignedDuration::from_secs(5);

/// Each client account's match with the broker.
#[derive(Debug, Default)]
pub struct BrokerMatches {
    accounts: HashMap<Uuid, AccountMatch>,
}

#[derive(Debug, Default)]
struct AccountMatch {
    /// E1: the account's start-up match is done; its live runs act only after it.
    started: bool,
    /// A read (first or second) is under way.
    reading: bool,
    /// When the last first read was asked.
    asked_at: Option<Timestamp>,
    /// The minute whose match was asked (E2).
    minute: Option<Timestamp>,
    /// What the screens show (E6).
    last: Option<BrokerMatchView>,
    /// E4: the contracts alerted as not placed by the app, by day.
    alerted: HashSet<(Date, ContractKey)>,
}

impl BrokerMatches {
    /// Whether the account's start-up match is done (E1).
    pub fn started(&self, account_id: Uuid) -> bool {
        self.accounts.get(&account_id).is_some_and(|account| account.started)
    }

    /// Every account's last match, by account name.
    pub fn views(&self) -> Vec<BrokerMatchView> {
        let mut views: Vec<BrokerMatchView> =
            self.accounts.values().filter_map(|account| account.last.clone()).collect();
        views.sort_by(|a, b| a.account_name.cmp(&b.account_name));
        views
    }

    /// The account's last match.
    pub fn view_of(&self, account_id: Uuid) -> Option<&BrokerMatchView> {
        self.accounts.get(&account_id).and_then(|account| account.last.as_ref())
    }
}

/// Which match a read is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    StartUp,
    Minute,
}

impl MatchKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            MatchKind::StartUp => "start_up",
            MatchKind::Minute => "minute",
        }
    }
}

/// A contract as the broker names it: its exchange segment and instrument id.
pub type ContractKey = (String, u64);

/// A client account's net positions read for the match.
#[derive(Debug)]
pub struct PositionsRead {
    pub account_id: Uuid,
    pub kind: MatchKind,
    /// The contracts that differed in the first read; `None` for a first read (E2).
    pub differed: Option<BTreeSet<ContractKey>>,
    pub positions: Result<Vec<BrokerPosition>, String>,
}

/// An account's match as the screens show it (E6; Interactive API's Position match card, plan p.22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokerMatchView {
    pub account_id: Uuid,
    pub account_name: String,
    pub at: Timestamp,
    /// `start_up` or `minute`.
    pub kind: &'static str,
    /// `matched`, `differs` or `not_read`.
    pub outcome: &'static str,
    /// The contracts the account's live runs hold or the broker shows: the runs' first.
    pub contracts: Vec<ContractMatch>,
    /// Why the positions could not be read.
    pub detail: Option<String>,
}

/// One contract of a match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractMatch {
    pub segment: String,
    pub instrument_id: u64,
    /// "NIFTY 22 Dec 24300 PE", or the broker's symbol for a contract no run holds.
    pub contract: String,
    /// The broker's net quantity, in units.
    pub broker_units: i64,
    /// What the account's live runs hold, summed, in units.
    pub runs_units: i64,
    /// The live runs holding it, by number.
    pub runs: Vec<i32>,
    /// `matches`, `differs`, `not_from_app` or `sat_out` (a live run's orders were out in it, PICK 110).
    pub state: &'static str,
    /// Units in one lot, from the runs' lines or the day's list; `None` for a contract the list does not hold (9b B5).
    pub lot_size: Option<u32>,
}

/// A live run's account positions, read at the broker for Check positions (E5) outside the service's loop.
#[derive(Debug, Clone)]
pub struct BrokerView {
    pub read_at: Timestamp,
    pub positions: Vec<BrokerPosition>,
}

/// The broker's side of a live run's Check positions (E5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokerCheck {
    pub read_at: Timestamp,
    /// Each contract the run trades: its open lines and the contracts its record names.
    pub rows: Vec<BrokerShare>,
    /// The account's other live runs holding these contracts, by label: the broker's figures here are less what they
    /// hold.
    pub others: Vec<String>,
}

/// One contract of a live run's Check positions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokerShare {
    /// "NIFTY 22 Dec 24300 PE".
    pub contract: String,
    pub instrument_id: u64,
    /// What the run's fills hold, in units.
    pub run_units: i64,
    /// The broker's net quantity less what the account's other live runs hold in it, in units.
    pub broker_units: i64,
}

/// What the account's live runs hold in one contract.
#[derive(Debug, Default)]
struct Held {
    units: i64,
    runs: Vec<(usize, i32)>,
    name: String,
    lot_size: Option<u32>,
}

impl Service {
    /// Every tick: each account with a live run is matched with the broker once it is logged in (E1, asked again every
    /// few seconds while its read fails), then every minute in market hours (E2).
    pub(super) fn match_with_broker(&mut self, moment: &MarketMoment) {
        let second = moment.at.as_second();
        let minute = Timestamp::from_second(second - second.rem_euclid(60)).unwrap_or(moment.at);
        let accounts: BTreeSet<Uuid> = self
            .runs
            .iter()
            .filter(|entry| {
                entry.settings.mode.is_live() && !matches!(entry.record.run.status(), RunStatus::Stopped(_))
            })
            .map(|entry| entry.settings.account_id)
            .collect();
        for account_id in accounts {
            let Some(access) = self.deps.accounts.watch().borrow().sessions.get(&account_id).cloned() else {
                continue;
            };
            let state = self.broker.accounts.entry(account_id).or_default();
            if state.reading {
                continue;
            }
            let kind = if state.started {
                if !moment.is_market_open() || state.minute == Some(minute) {
                    continue;
                }
                state.minute = Some(minute);
                MatchKind::Minute
            } else {
                if state.asked_at.is_some_and(|at| moment.at < at + START_UP_AGAIN_AFTER) {
                    continue;
                }
                MatchKind::StartUp
            };
            state.reading = true;
            state.asked_at = Some(moment.at);
            self.read_positions(account_id, access, kind, None);
        }
    }

    /// Reads the account's net positions off the service's loop (at most once a second, the client's pacing).
    fn read_positions(
        &self,
        account_id: Uuid,
        access: BrokerAccess,
        kind: MatchKind,
        differed: Option<BTreeSet<ContractKey>>,
    ) {
        let done = self.done_tx.clone();
        tokio::spawn(async move {
            if differed.is_some() {
                tokio::time::sleep(SECOND_READ_AFTER).await;
            }
            let positions = access.client.positions(&access.api).await.map_err(|error| not_read(&error));
            let read = PositionsRead { account_id, kind, differed, positions };
            let _ = done.send(Done::Broker(Box::new(read)));
        });
    }

    /// A read came back: it is compared, read once more on a difference (E2), and the result stored and acted on.
    pub(super) async fn on_broker_read(&mut self, read: PositionsRead) {
        let account_id = read.account_id;
        let now = self.now();
        let account_name = self.account_name_of(account_id);
        if let Some(state) = self.broker.accounts.get_mut(&account_id) {
            state.reading = false;
        }
        self.changed = true;
        let positions = match read.positions {
            Ok(positions) => positions,
            Err(detail) => {
                tracing::warn!(event = "match.broker.not_read", mode = "live", account_id = %account_id, kind = read.kind.as_str(), detail = %detail, "The broker's positions could not be read for the match");
                let state = self.broker.accounts.entry(account_id).or_default();
                let contracts = state.last.as_ref().map(|last| last.contracts.clone()).unwrap_or_default();
                state.last = Some(BrokerMatchView {
                    account_id,
                    account_name,
                    at: now,
                    kind: read.kind.as_str(),
                    outcome: "not_read",
                    contracts,
                    detail: Some(detail),
                });
                return;
            }
        };
        let held = self.live_holdings(account_id);
        let sat_out = self.contracts_with_orders_out(account_id);
        let mut contracts = compare(&held, &positions, &sat_out);
        name_from_list(&mut contracts, self.market.list.as_deref().map(DayList::contracts));
        let differing: BTreeSet<ContractKey> = contracts
            .iter()
            .filter(|contract| contract.state == "differs")
            .map(|contract| (contract.segment.clone(), contract.instrument_id))
            .collect();
        if read.differed.is_none() && !differing.is_empty() {
            // E2: read once more before it counts.
            if let Some(access) = self.deps.accounts.watch().borrow().sessions.get(&account_id).cloned() {
                if let Some(state) = self.broker.accounts.get_mut(&account_id) {
                    state.reading = true;
                }
                tracing::info!(event = "match.broker.read_again", mode = "live", account_id = %account_id, contracts = differing.len(), "A difference with the broker: read again before it counts");
                self.read_positions(account_id, access, read.kind, Some(differing));
                return;
            }
        }
        let first = read.differed.unwrap_or_else(|| differing.clone());
        for contract in &mut contracts {
            if contract.state == "differs" && !first.contains(&(contract.segment.clone(), contract.instrument_id)) {
                // Differs only in this read: the next minute's match reads it twice.
                contract.state = "matches";
            }
        }
        let counted: Vec<&ContractMatch> = contracts.iter().filter(|contract| contract.state == "differs").collect();
        let not_from_app: Vec<&ContractMatch> =
            contracts.iter().filter(|contract| contract.state == "not_from_app").collect();
        let matched = counted.is_empty();
        let trace_id = Uuid::new_v4();
        let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        let compared = contracts.iter().filter(|contract| contract.state != "sat_out").count();
        let detail = (!matched || !not_from_app.is_empty()).then(|| json!({ "contracts": contracts }));
        self.write_broker_match(BrokerMatchRow {
            at: now,
            kind: read.kind.as_str(),
            account_id,
            matched,
            contracts: count(compared),
            differences: count(counted.len()),
            sat_out: count(contracts.iter().filter(|contract| contract.state == "sat_out").count()),
            not_from_app: count(not_from_app.len()),
            detail,
            trace_id,
        })
        .await;
        tracing::info!(event = "match.broker.done", mode = "live", account_id = %account_id, kind = read.kind.as_str(), matched, contracts = compared, differences = counted.len(), not_from_app = not_from_app.len(), "Match with the broker's positions");
        let differences: Vec<(ContractKey, ContractMatch)> = counted
            .iter()
            .map(|contract| ((contract.segment.clone(), contract.instrument_id), (*contract).clone()))
            .collect();
        let foreign: Vec<ContractMatch> = not_from_app.into_iter().cloned().collect();
        let state = self.broker.accounts.entry(account_id).or_default();
        state.started = true;
        state.last = Some(BrokerMatchView {
            account_id,
            account_name: account_name.clone(),
            at: now,
            kind: read.kind.as_str(),
            outcome: if matched { "matched" } else { "differs" },
            contracts,
            detail: None,
        });
        self.alert_not_from_app(account_id, &account_name, &foreign);
        for (key, contract) in differences {
            self.broker_differs(&account_name, &key, &contract, &held, trace_id).await;
        }
    }

    /// E3: the live runs holding the contract need attention and alert; no order is sent for the difference (Q-23).
    async fn broker_differs(
        &mut self,
        account_name: &str,
        key: &ContractKey,
        contract: &ContractMatch,
        held: &BTreeMap<ContractKey, Held>,
        trace_id: Uuid,
    ) {
        tracing::warn!(event = "match.broker.difference", mode = "live", account = %account_name, contract = %contract.contract, runs_units = contract.runs_units, broker_units = contract.broker_units, trace_id = %trace_id.simple(), "The broker's position differs from what the live runs hold");
        let Some(holding) = held.get(key) else {
            return;
        };
        for (index, _) in &holding.runs {
            let index = *index;
            if self.runs[index].record.run.attention().is_some() {
                continue;
            }
            let text = format!(
                "At the broker {account_name} holds {} units of {}; the live runs hold {}. The run acts on nothing and no order is sent: correct it in Check positions.",
                contract.broker_units, contract.contract, contract.runs_units
            );
            self.notify(index, "broker_differs", "differs from the broker", text);
            let detail = json!({
                "account": account_name,
                "contract": contract.contract,
                "instrument_id": contract.instrument_id,
                "broker_units": contract.broker_units,
                "runs_units": contract.runs_units,
                "runs": contract.runs,
            });
            self.cannot_tell(index, Attention::BrokerDiffers, "match", detail).await;
        }
    }

    /// E4 (PICK 111): a broker position no live run holds alerts once a day per contract and changes no run.
    fn alert_not_from_app(&mut self, account_id: Uuid, account_name: &str, contracts: &[ContractMatch]) {
        let today = self.moment().date;
        let now = self.now();
        for contract in contracts {
            let key = (today, (contract.segment.clone(), contract.instrument_id));
            let Some(state) = self.broker.accounts.get_mut(&account_id) else {
                return;
            };
            if !state.alerted.insert(key) {
                continue;
            }
            tracing::warn!(event = "match.broker.not_from_app", mode = "live", account = %account_name, contract = %contract.contract, broker_units = contract.broker_units, "A broker position no live run holds");
            // Decision 0022: no product name in the code; the screens say "Not from <product>".
            let title = format!("{account_name} (LIVE): a position this app did not place");
            let text = format!(
                "The broker shows {} units of {}, which no live run holds. It is not counted as any strategy's position and no run is changed.",
                contract.broker_units, contract.contract
            );
            let link = NoticeLink { label: "Open Interactive API".to_owned(), href: "/interactive-api".to_owned() };
            self.deps.bus.publish(EngineEvent::Notice { level: "warn", title, text, at: now, link: Some(link) });
        }
    }

    /// What each live run on the account holds, by contract, from its fills (C9).
    fn live_holdings(&self, account_id: Uuid) -> BTreeMap<ContractKey, Held> {
        let mut held: BTreeMap<ContractKey, Held> = BTreeMap::new();
        for (index, entry) in self.runs.iter().enumerate() {
            if entry.settings.account_id != account_id || !entry.settings.mode.is_live() {
                continue;
            }
            for line in self.ledger.open_lines_of(entry.run_id()) {
                let Some(segment) = line.segment else { continue };
                let holding = held.entry((segment.name().to_owned(), line.instrument_id)).or_default();
                holding.units += line.units;
                holding.runs.push((index, entry.settings.run_number));
                holding.lot_size = holding.lot_size.or(line.lot_size);
                if holding.name.is_empty() {
                    holding.name = format!(
                        "{} {} {} {}",
                        entry.settings.instrument.name,
                        line.expiry.strftime("%-d %b"),
                        line.strike.normalize(),
                        line.option.as_str()
                    );
                }
            }
        }
        held
    }

    /// The contracts in which a live run on the account may have orders out: those of a run sending a step or
    /// preparing an opening (PICK 110).
    fn contracts_with_orders_out(&self, account_id: Uuid) -> BTreeSet<ContractKey> {
        let mut out = BTreeSet::new();
        for entry in &self.runs {
            let busy = entry.stepping || entry.preparing.is_some();
            if entry.settings.account_id != account_id || !entry.settings.mode.is_live() || !busy {
                continue;
            }
            for contract in entry.extras().held_contracts() {
                out.insert((contract.segment.clone(), contract.instrument_id));
            }
            for line in self.ledger.open_lines_of(entry.run_id()) {
                if let Some(segment) = line.segment {
                    out.insert((segment.name().to_owned(), line.instrument_id));
                }
            }
        }
        out
    }

    /// E5: per contract the run trades (its open lines and the contracts its record names), what it holds beside the
    /// broker's net quantity less what the account's other live runs hold; and the run's lines as the broker's figures
    /// would make them, for what can be taken.
    pub(super) fn broker_check(&self, index: usize, view: &BrokerView) -> (BrokerCheck, Vec<Line>) {
        let entry = &self.runs[index];
        let run_id = entry.run_id();
        let account_id = entry.settings.account_id;
        let instrument = &entry.settings.instrument.name;
        let mut lines: Vec<Line> = self.ledger.open_lines_of(run_id).into_iter().cloned().collect();
        for contract in entry.extras().held_contracts() {
            if lines.iter().all(|line| line.instrument_id != contract.instrument_id) {
                lines.push(Line {
                    run_id,
                    account_id,
                    segment: contract.segment(),
                    instrument_id: contract.instrument_id,
                    symbol: contract.symbol.clone(),
                    expiry: contract.expiry,
                    strike: contract.strike,
                    option: contract.option_type(),
                    lot_size: Some(contract.lot_size),
                    units: 0,
                    average_price: Decimal::ZERO,
                    booked: Decimal::ZERO,
                });
            }
        }
        let mut others = BTreeSet::new();
        let mut rows = Vec::new();
        let mut broker_lines = Vec::new();
        for line in &lines {
            let segment = line.segment.map(|segment| segment.name().to_owned()).unwrap_or_default();
            let broker_net: i64 = view
                .positions
                .iter()
                .filter(|position| position.instrument_id == line.instrument_id && position.segment == segment)
                .map(|position| position.net_quantity)
                .sum();
            let mut held_by_others = 0;
            for other in &self.runs {
                if other.run_id() == run_id || other.settings.account_id != account_id || !other.settings.mode.is_live()
                {
                    continue;
                }
                if let Some(other_line) = self.ledger.open_line(other.run_id(), line.instrument_id) {
                    held_by_others += other_line.units;
                    others.insert(other.settings.label.clone());
                }
            }
            let broker_units = broker_net - held_by_others;
            rows.push(BrokerShare {
                contract: cards::line_name(instrument, line),
                instrument_id: line.instrument_id,
                run_units: line.units,
                broker_units,
            });
            broker_lines.push(Line { units: broker_units, ..line.clone() });
        }
        (BrokerCheck { read_at: view.read_at, rows, others: others.into_iter().collect() }, broker_lines)
    }

    /// E5 (PICK 112): before a live run's Check positions takes or squares off, the run's fills are brought to what
    /// the broker holds for it with adjustment fills; no order is sent. Units the broker no longer holds come off at the
    /// line's average price (they book nothing: their real price is not known); units it holds more go on at the
    /// contract's last price. Written first, then the ledger takes them. `Err` says why nothing was changed.
    pub(super) async fn adjust_to_broker(
        &mut self,
        index: usize,
        target: &[Line],
        decision_id: i64,
        trace_id: Uuid,
    ) -> Result<(), String> {
        let run_id = self.runs[index].run_id();
        let now = self.now();
        let mut fills = Vec::new();
        for want in target {
            let have = self.ledger.open_line(run_id, want.instrument_id);
            let held = have.map_or(0, |line| line.units);
            let change = want.units - held;
            if change == 0 {
                continue;
            }
            let reduces = held != 0 && want.units.signum() != -held.signum() && want.units.abs() < held.abs();
            let price = if reduces {
                have.map(|line| line.average_price)
            } else {
                ledger::last_price(want, self.deps.market_data.prices(), self.market.data_down)
                    .or_else(|| have.map(|line| line.average_price).filter(|price| *price > Decimal::ZERO))
            };
            let Some(price) = price else {
                return Err(format!(
                    "{} has no price to put the broker's units on the run's record: try again once Market Data gives one.",
                    cards::line_name(&self.runs[index].settings.instrument.name, want)
                ));
            };
            fills.push(Fill {
                fill_id: Uuid::new_v4(),
                kind: "adjustment",
                order_id: None,
                run_id,
                decision_id,
                account_id: want.account_id,
                period_id: Uuid::nil(),
                segment: want.segment,
                instrument_id: want.instrument_id,
                symbol: want.symbol.clone(),
                expiry: want.expiry,
                strike: want.strike,
                option: want.option,
                side: if change > 0 { OrderSide::Buy } else { OrderSide::Sell },
                units: u32::try_from(change.unsigned_abs()).unwrap_or(u32::MAX),
                lot_size: want.lot_size,
                price,
                quote_at: None,
                spot: None,
                filled_at: now,
            });
        }
        if fills.is_empty() {
            return Ok(());
        }
        let written: Result<(), sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            for fill in &fills {
                live::write_fill(&mut tx, fill, None, trace_id).await?;
            }
            tx.commit().await
        }
        .await;
        written.map_err(|e| {
            format!("the broker's units could not be written on the run's record: {}", db::describe(&e))
        })?;
        let run_trades = self.trades.entry(run_id).or_default();
        for fill in &fills {
            self.ledger.apply(fill);
            run_trades.apply(&super::trades::trade_fill(fill, domain::trades::FillRole::Other));
            tracing::warn!(event = "live.record_adjusted", mode = "live", run_id = %run_id, symbol = %fill.symbol, side = fill.side.as_str(), units = fill.units, price = %fill.price, trace_id = %trace_id.simple(), "The run's record was brought to the broker's position");
        }
        self.deps.bus.publish(EngineEvent::Records);
        Ok(())
    }

    fn account_name_of(&self, account_id: Uuid) -> String {
        self.runs
            .iter()
            .find(|entry| entry.settings.account_id == account_id)
            .map(|entry| entry.settings.account_name.clone())
            .unwrap_or_default()
    }

    async fn write_broker_match(&self, row: BrokerMatchRow) {
        let result = sqlx::query(
            "INSERT INTO broker_match (at, kind, account_id, matched, contracts, differences, sat_out, not_from_app, \
             detail, trace_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(jiff_sqlx::Timestamp::from(row.at))
        .bind(row.kind)
        .bind(row.account_id)
        .bind(row.matched)
        .bind(row.contracts)
        .bind(row.differences)
        .bind(row.sat_out)
        .bind(row.not_from_app)
        .bind(&row.detail)
        .bind(row.trace_id)
        .execute(&self.deps.pool)
        .await;
        if let Err(e) = result {
            tracing::error!(event = "match.broker.not_written", mode = "live", account_id = %row.account_id, error = %e, "Could not store the match with the broker");
        }
    }
}

/// One stored match (addendum D.5).
struct BrokerMatchRow {
    at: Timestamp,
    kind: &'static str,
    account_id: Uuid,
    matched: bool,
    contracts: i32,
    differences: i32,
    sat_out: i32,
    not_from_app: i32,
    detail: Option<Value>,
    trace_id: Uuid,
}

/// Why the broker's positions could not be read, in the words the screens show.
pub(super) fn not_read(error: &XtsError) -> String {
    match error {
        XtsError::SessionEnded { description, .. } => format!("the broker session ended ({description})"),
        XtsError::BadAnswer(problem) => problem.clone(),
        other => other.to_string(),
    }
}

/// E2, E4: per contract, the broker's net quantity against what the live runs hold; contracts with orders out sit out.
/// The runs' contracts come first, then the broker's others.
fn compare(
    held: &BTreeMap<ContractKey, Held>,
    positions: &[BrokerPosition],
    sat_out: &BTreeSet<ContractKey>,
) -> Vec<ContractMatch> {
    let mut broker: BTreeMap<ContractKey, (i64, Option<String>)> = BTreeMap::new();
    for position in positions {
        let entry = broker.entry((position.segment.clone(), position.instrument_id)).or_insert((0, None));
        entry.0 += position.net_quantity;
        if entry.1.is_none() {
            entry.1.clone_from(&position.symbol);
        }
    }
    let mut contracts = Vec::new();
    for (key, holding) in held {
        let broker_units = broker.get(key).map_or(0, |(units, _)| *units);
        let state = if sat_out.contains(key) {
            "sat_out"
        } else if broker_units == holding.units {
            "matches"
        } else {
            "differs"
        };
        let mut runs: Vec<i32> = holding.runs.iter().map(|(_, number)| *number).collect();
        runs.sort_unstable();
        runs.dedup();
        contracts.push(ContractMatch {
            segment: key.0.clone(),
            instrument_id: key.1,
            contract: holding.name.clone(),
            broker_units,
            runs_units: holding.units,
            runs,
            state,
            lot_size: holding.lot_size,
        });
    }
    for (key, (units, symbol)) in &broker {
        if held.contains_key(key) || *units == 0 {
            continue;
        }
        contracts.push(ContractMatch {
            segment: key.0.clone(),
            instrument_id: key.1,
            contract: symbol.clone().unwrap_or_else(|| format!("{} {}", key.0, key.1)),
            broker_units: *units,
            runs_units: 0,
            runs: Vec::new(),
            state: if sat_out.contains(key) { "sat_out" } else { "not_from_app" },
            lot_size: None,
        });
    }
    contracts
}

/// 9b B5: the broker's contracts no live run holds, named and sized from the day's list as Interactive API names them
/// ("NIFTY 22 Dec 24100 PE", 65 units a lot); one the list does not hold keeps the broker's symbol and no lot size.
fn name_from_list(contracts: &mut [ContractMatch], index: Option<&ContractIndex>) {
    let Some(index) = index else { return };
    for contract in contracts.iter_mut().filter(|contract| contract.runs.is_empty()) {
        let Some(segment) =
            Segment::from_name(&contract.segment).filter(|segment| matches!(segment, Segment::NseFo | Segment::BseFo))
        else {
            continue;
        };
        if let Some(name) = index.get(segment.exchange(), contract.instrument_id) {
            contract.contract = format!(
                "{} {} {} {}",
                name.instrument.name,
                name.expiry.strftime("%-d %b"),
                name.strike.normalize(),
                name.option.as_str()
            );
            contract.lot_size = Some(name.lot_size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(id: u64, units: i64) -> BrokerPosition {
        BrokerPosition {
            segment: "NSEFO".to_owned(),
            instrument_id: id,
            symbol: Some(format!("NIFTY{id}")),
            product: "NRML".to_owned(),
            net_quantity: units,
            buy_average: None,
            sell_average: None,
            mtm: None,
        }
    }

    fn held(entries: &[(u64, i64, &[i32])]) -> BTreeMap<ContractKey, Held> {
        entries
            .iter()
            .map(|(id, units, runs)| {
                let holding = Held {
                    units: *units,
                    runs: runs.iter().map(|number| (0, *number)).collect(),
                    name: format!("NIFTY {id}"),
                    lot_size: Some(65),
                };
                (("NSEFO".to_owned(), *id), holding)
            })
            .collect()
    }

    fn states(contracts: &[ContractMatch]) -> Vec<(u64, &'static str)> {
        contracts.iter().map(|contract| (contract.instrument_id, contract.state)).collect()
    }

    #[test]
    fn e2_two_runs_with_opposite_legs_in_one_contract_match_the_brokers_net_sum() {
        // Run 12 bought 65 of contract 1 and run 14 sold 65 of it: the broker nets them to nothing.
        let runs = held(&[(1, 0, &[12, 14]), (2, -65, &[12])]);
        let contracts = compare(&runs, &[position(2, -65)], &BTreeSet::new());
        assert_eq!(states(&contracts), [(1, "matches"), (2, "matches")]);
        assert_eq!(contracts[0].runs, [12, 14]);
    }

    #[test]
    fn q23_a_leg_the_broker_shows_at_zero_differs_with_both_quantities() {
        let runs = held(&[(1, 65, &[12]), (2, -65, &[12])]);
        let contracts = compare(&runs, &[position(1, 65)], &BTreeSet::new());
        assert_eq!(states(&contracts), [(1, "matches"), (2, "differs")]);
        assert_eq!((contracts[1].runs_units, contracts[1].broker_units, contracts[1].runs.clone()), (-65, 0, vec![12]));
    }

    #[test]
    fn e4_a_position_no_live_run_holds_is_not_from_algotrade_and_closed_ones_are_left_out() {
        let runs = held(&[(1, 65, &[12])]);
        let contracts = compare(&runs, &[position(1, 65), position(9, 75), position(8, 0)], &BTreeSet::new());
        assert_eq!(states(&contracts), [(1, "matches"), (9, "not_from_app")]);
        assert_eq!(contracts[1].contract, "NIFTY9");
    }

    #[test]
    fn b5_the_brokers_other_contract_is_named_and_sized_from_the_days_list() {
        use domain::instruments::{
            Exchange, InstrumentKey, ListInput, ListedOption, OptionContract, SpotSource, UnderlyingKind, build_list,
        };
        use domain::orders::{ContractSize, OptionType};
        use jiff::civil::date;
        use rust_decimal_macros::dec;

        let nifty = InstrumentKey::new(Exchange::Nse, "NIFTY");
        let spot = SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() };
        let option = ListedOption {
            instrument: nifty,
            kind: UnderlyingKind::Index,
            spot: Some(spot),
            contract: OptionContract {
                instrument_id: 9,
                symbol: "NIFTY2612224100PE".to_owned(),
                expiry: date(2026, 12, 22),
                strike: dec!(24100),
                option: OptionType::Put,
                size: ContractSize { lot_size: 65, freeze_quantity: 1801 },
                tick_size: dec!(0.05),
            },
        };
        let list = build_list(date(2026, 12, 17), ListInput { options: vec![option], ..ListInput::default() }).unwrap();
        let index = ContractIndex::new(&list);
        let runs = held(&[(1, 65, &[12])]);
        let mut contracts = compare(&runs, &[position(1, 65), position(9, 65), position(7, -75)], &BTreeSet::new());
        name_from_list(&mut contracts, Some(&index));
        let named: Vec<(&str, Option<u32>)> =
            contracts.iter().map(|contract| (contract.contract.as_str(), contract.lot_size)).collect();
        // the run's own contract keeps its name; one the list does not hold keeps the broker's symbol
        assert_eq!(named, [("NIFTY 1", Some(65)), ("NIFTY7", None), ("NIFTY 22 Dec 24100 PE", Some(65))]);
    }

    #[test]
    fn pick_110_a_contract_with_orders_out_sits_out() {
        let runs = held(&[(1, 65, &[12])]);
        let out = BTreeSet::from([("NSEFO".to_owned(), 1)]);
        assert_eq!(states(&compare(&runs, &[], &out)), [(1, "sat_out")]);
    }
}
