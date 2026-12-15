//! Building the day's list from the broker's rows and checking each instrument (rules L1-L7; PICK 5, 6 and 7).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jiff::civil::Date;
use rust_decimal::Decimal;
use thiserror::Error;

use super::window::stream_strikes;
use super::{InstrumentKey, OptionContract, SpotSource, UnderlyingKind, count};
use crate::expiry::{ExpiryChoice, expiry_for_new_trade};
use crate::market_time::{CalendarDay, TradingCalendar};
use crate::orders::{ContractSize, OptionType, QuantityError};

/// One option row of the broker's list, as the Market Data adapter read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedOption {
    pub instrument: InstrumentKey,
    pub kind: UnderlyingKind,
    /// The spot the adapter found for the row's underlying (rule L2); `None` when neither the index list nor the cash
    /// segment holds it.
    pub spot: Option<SpotSource>,
    pub contract: OptionContract,
}

/// Everything the adapter read from one download of the list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListInput {
    pub options: Vec<ListedOption>,
    /// Rows that could not be read, counted per instrument where the row still names one (rule L7).
    pub bad_rows: BTreeMap<InstrumentKey, u32>,
    /// Rows that could not be read and name no instrument.
    pub unattributed_bad_rows: u32,
}

/// Why a downloaded list is not used. The next try is 2 minutes later (rule L3).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ListRejected {
    #[error("the list holds no option contracts")]
    NoOptions,
    #[error("the list still holds {instrument} contracts that expired on {expiry}, so it is an old list")]
    OldList { instrument: InstrumentKey, expiry: Date },
}

impl ListRejected {
    /// The stable reason code stored with the download.
    pub const fn code(&self) -> &'static str {
        match self {
            ListRejected::NoOptions => "no_options",
            ListRejected::OldList { .. } => "old_list",
        }
    }
}

/// The call and the put listed at one strike of one expiry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrikePair {
    pub call: Option<OptionContract>,
    pub put: Option<OptionContract>,
}

impl StrikePair {
    /// The options listed at this strike: the call, then the put.
    pub fn options(&self) -> impl Iterator<Item = &OptionContract> {
        self.call.iter().chain(self.put.iter())
    }

    fn slot(&mut self, option: OptionType) -> &mut Option<OptionContract> {
        match option {
            OptionType::Call => &mut self.call,
            OptionType::Put => &mut self.put,
        }
    }
}

/// The contracts of one expiry of an instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpirySeries {
    pub expiry: Date,
    /// Every listed strike, lowest first, with its call and put.
    pub strikes: BTreeMap<Decimal, StrikePair>,
}

impl ExpirySeries {
    /// The lot size and freeze quantity of this expiry's contracts (rule L4 reads them per contract); `None` when the
    /// contracts disagree.
    pub fn size(&self) -> Option<ContractSize> {
        self.shared(|contract| contract.size)
    }

    /// The tick size of this expiry's contracts; `None` when they disagree.
    pub fn tick_size(&self) -> Option<Decimal> {
        self.shared(|contract| contract.tick_size)
    }

    /// The listed strikes, lowest first.
    pub fn listed_strikes(&self) -> Vec<Decimal> {
        self.strikes.keys().copied().collect()
    }

    /// How many options are listed at `strikes`.
    pub fn options_at(&self, strikes: &[Decimal]) -> u32 {
        let options = strikes.iter().filter_map(|strike| self.strikes.get(strike)).map(|pair| pair.options().count());
        count(options.sum())
    }

    /// The strike gap shown on screen (rule L5, PICK 7): the smallest step between neighbouring listed strikes near
    /// spot, that is among the strikes that stream (rule P4). Without a spot, or with fewer than two strikes near it,
    /// the smallest step of all listed strikes. `None` with fewer than two strikes listed. The rules never use it:
    /// they work on the listed strikes.
    pub fn strike_gap(&self, spot: Option<Decimal>, window_percent: Decimal) -> Option<Decimal> {
        let strikes = self.listed_strikes();
        let near = spot.map(|spot| stream_strikes(&strikes, spot, window_percent)).filter(|near| near.len() >= 2);
        smallest_step(near.unwrap_or(&strikes))
    }

    fn shared<T: PartialEq>(&self, field: impl Fn(&OptionContract) -> T) -> Option<T> {
        let mut values = self.strikes.values().flat_map(StrikePair::options).map(field);
        let first = values.next()?;
        values.all(|value| value == first).then_some(first)
    }
}

fn smallest_step(strikes: &[Decimal]) -> Option<Decimal> {
    strikes.windows(2).map(|pair| pair[1] - pair[0]).min()
}

/// One instrument of the day's list: an index or a stock with options (rule I1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instrument {
    pub key: InstrumentKey,
    pub kind: UnderlyingKind,
    /// Where its spot price comes from (rule L2); `None` when the adapter found none.
    pub spot: Option<SpotSource>,
    /// Every listed expiry, nearest first.
    pub expiries: BTreeMap<Date, ExpirySeries>,
    /// Its rows that could not be read, and contracts listed twice with different numbers.
    pub bad_rows: u32,
}

impl Instrument {
    /// The listed expiry dates, nearest first.
    pub fn expiry_dates(&self) -> Vec<Date> {
        self.expiries.keys().copied().collect()
    }

    /// The expiries that matter on `today` (ALG-4 rule C1, rule P4).
    pub fn todays_expiries(&self, today: Date, calendar: &TradingCalendar) -> TodaysExpiries {
        TodaysExpiries::new(today, &self.expiry_dates(), calendar)
    }

    /// How many option contracts it lists.
    pub fn contracts(&self) -> u32 {
        let contracts = self.expiries.values().flat_map(|series| series.strikes.values()).map(|p| p.options().count());
        count(contracts.sum())
    }
}

/// The day's instrument list: every instrument with options in NSE F&O and BSE F&O (rules L1, L2 and I1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentList {
    /// The trading day it was downloaded for.
    pub trading_day: Date,
    pub instruments: BTreeMap<InstrumentKey, Instrument>,
    /// Every row that could not be read, and contracts listed twice with different numbers.
    pub skipped_rows: u32,
}

impl InstrumentList {
    pub fn get(&self, key: &InstrumentKey) -> Option<&Instrument> {
        self.instruments.get(key)
    }

    /// How many option contracts it lists.
    pub fn contracts(&self) -> u32 {
        self.instruments.values().map(Instrument::contracts).fold(0, u32::saturating_add)
    }
}

/// Builds the day's list from the adapter's rows (rules L1-L4 and L6): instruments, their expiries as listed, their
/// strikes with call and put. A list that still holds contracts that expired before `trading_day` is yesterday's
/// list, and a list without options is no list: both are refused and tried again (rule L3, PICK 5).
///
/// A contract listed twice with different numbers counts as a bad row of its instrument, because which row is right
/// cannot be told (rule L7: the instrument is not tradable today). An exact repeat of a row changes nothing.
pub fn build_list(trading_day: Date, input: ListInput) -> Result<InstrumentList, ListRejected> {
    let ListInput { options, mut bad_rows, unattributed_bad_rows } = input;
    if options.is_empty() {
        return Err(ListRejected::NoOptions);
    }
    let oldest = options.iter().filter(|row| row.contract.expiry < trading_day).min_by_key(|row| row.contract.expiry);
    if let Some(old) = oldest {
        return Err(ListRejected::OldList { instrument: old.instrument.clone(), expiry: old.contract.expiry });
    }

    let mut instruments: BTreeMap<InstrumentKey, Instrument> = BTreeMap::new();
    for ListedOption { instrument: key, kind, spot, contract } in options {
        let instrument = instruments.entry(key.clone()).or_insert_with(|| Instrument {
            key: key.clone(),
            kind,
            spot: None,
            expiries: BTreeMap::new(),
            bad_rows: 0,
        });
        if instrument.spot.is_none() {
            instrument.spot = spot;
        }
        let expiry = contract.expiry;
        let series =
            instrument.expiries.entry(expiry).or_insert_with(|| ExpirySeries { expiry, strikes: BTreeMap::new() });
        let slot = series.strikes.entry(contract.strike).or_default().slot(contract.option);
        match slot {
            None => *slot = Some(contract),
            Some(listed) if *listed == contract => {}
            Some(_) => *bad_rows.entry(key).or_default() += 1,
        }
    }

    let mut skipped_rows = unattributed_bad_rows;
    for (key, rows) in bad_rows {
        skipped_rows = skipped_rows.saturating_add(rows);
        if let Some(instrument) = instruments.get_mut(&key) {
            instrument.bad_rows = instrument.bad_rows.saturating_add(rows);
        }
    }
    Ok(InstrumentList { trading_day, instruments, skipped_rows })
}

/// Why an instrument cannot be traded today (rule L7, PICK 6). The other instruments of the list are unaffected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentProblem {
    /// Neither the index list nor the cash segment gives its spot (rule L2).
    NoSpot,
    /// Some of its rows could not be read.
    BadRows { count: u32 },
    /// The contracts of one expiry disagree on lot size or freeze quantity.
    SizesDisagree { expiry: Date },
    /// One expiry's lot size is zero, or its freeze quantity leaves no order of one lot (ALG-4 rule D4).
    BadSize { expiry: Date, error: QuantityError },
    /// An expiry falls on a weekend or a holiday of the trading calendar: the list or the calendar is wrong.
    ExpiryOnClosedDay { expiry: Date, day: CalendarDay },
    /// No expiry is left for new trades today (ALG-4 rule C1).
    NoExpiryForNewTrades,
}

impl InstrumentProblem {
    /// The stable reason code stored with the day's summary and named in the alert.
    pub const fn code(&self) -> &'static str {
        match self {
            InstrumentProblem::NoSpot => "no_spot",
            InstrumentProblem::BadRows { .. } => "bad_rows",
            InstrumentProblem::SizesDisagree { .. } => "sizes_disagree",
            InstrumentProblem::BadSize { error, .. } => error.as_str(),
            InstrumentProblem::ExpiryOnClosedDay { .. } => "expiry_on_closed_day",
            InstrumentProblem::NoExpiryForNewTrades => "no_expiry_for_new_trades",
        }
    }
}

impl fmt::Display for InstrumentProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstrumentProblem::NoSpot => f.write_str("neither the index list nor the cash segment gives its spot"),
            InstrumentProblem::BadRows { count } => write!(f, "{count} of its rows in the list could not be read"),
            InstrumentProblem::SizesDisagree { expiry } => {
                write!(f, "the {expiry} contracts disagree on lot size or freeze quantity")
            }
            InstrumentProblem::BadSize { expiry, error } => write!(f, "the {expiry} contracts: {error}"),
            InstrumentProblem::ExpiryOnClosedDay { expiry, day } => {
                let day = if *day == CalendarDay::Holiday { "a holiday" } else { "a weekend" };
                write!(f, "expiry {expiry} falls on {day} in the trading calendar: the list or the calendar is wrong")
            }
            InstrumentProblem::NoExpiryForNewTrades => f.write_str("no expiry is left for new trades today"),
        }
    }
}

/// Checks one instrument for `today` (rule L7): spot found, every row read, lot size above zero and freeze quantity
/// leaving an order of at least one lot for every expiry, every expiry a trading day in the calendar, and an expiry
/// for new trades. An empty answer means tradable today. A weekday no calendar file covers passes the expiry check:
/// the calendar cannot tell (rule C5 keeps such days from opening anything new).
pub fn check_instrument(instrument: &Instrument, today: Date, calendar: &TradingCalendar) -> Vec<InstrumentProblem> {
    let mut problems = Vec::new();
    if instrument.spot.is_none() {
        problems.push(InstrumentProblem::NoSpot);
    }
    if instrument.bad_rows > 0 {
        problems.push(InstrumentProblem::BadRows { count: instrument.bad_rows });
    }
    for series in instrument.expiries.values() {
        let expiry = series.expiry;
        match series.size().map(|size| size.largest_child_lots()) {
            None => problems.push(InstrumentProblem::SizesDisagree { expiry }),
            Some(Err(error)) => problems.push(InstrumentProblem::BadSize { expiry, error }),
            Some(Ok(_)) => {}
        }
        let day = calendar.day(expiry);
        if matches!(day, CalendarDay::Weekend | CalendarDay::Holiday) {
            problems.push(InstrumentProblem::ExpiryOnClosedDay { expiry, day });
        }
    }
    if instrument.todays_expiries(today, calendar).new_trades.is_none() {
        problems.push(InstrumentProblem::NoExpiryForNewTrades);
    }
    problems
}

/// The expiries that matter today (ALG-4 rule C1; rule P4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TodaysExpiries {
    /// The expiry new trades and the 15:15 hedge use today, and why; `None` when the list has none.
    pub new_trades: Option<ExpiryChoice>,
    /// On expiry day and on the trading day before it: the expiring contract, which holds positions until the 13:30
    /// roll.
    pub expiring: Option<Date>,
}

impl TodaysExpiries {
    pub fn new(today: Date, expiries: &[Date], calendar: &TradingCalendar) -> Self {
        let nearest = expiries.iter().copied().filter(|expiry| *expiry >= today).min();
        let expiring = nearest.filter(|expiry| *expiry == today || calendar.previous_trading_day(*expiry) == today);
        Self { new_trades: expiry_for_new_trade(today, expiries, calendar), expiring }
    }

    /// The expiries whose window streams today, nearest first (rule P4).
    pub fn streamed(&self) -> Vec<Date> {
        let dates: BTreeSet<Date> = self.expiring.into_iter().chain(self.new_trades.map(|c| c.expiry)).collect();
        dates.into_iter().collect()
    }

    /// What `expiry` is today, for the Instruments screen.
    pub fn role(&self, expiry: Date, today: Date) -> Option<ExpiryRole> {
        if self.new_trades.is_some_and(|choice| choice.expiry == expiry) {
            Some(ExpiryRole::NewTrades)
        } else if self.expiring == Some(expiry) {
            Some(if expiry == today { ExpiryRole::ExpiringToday } else { ExpiryRole::ExpiringNextTradingDay })
        } else {
            None
        }
    }
}

/// What an expiry is today, as the Instruments screen labels it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryRole {
    /// New trades and the hedge use it today.
    NewTrades,
    /// It expires today: positions in it are rolled at 13:30.
    ExpiringToday,
    /// It expires on the next trading day, so new trades already use the next one.
    ExpiringNextTradingDay,
}

impl ExpiryRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            ExpiryRole::NewTrades => "new_trades",
            ExpiryRole::ExpiringToday => "expiring_today",
            ExpiryRole::ExpiringNextTradingDay => "expiring_next_trading_day",
        }
    }
}

/// Weekly or monthly, as the screens label an expiry. The list does not say; the last listed expiry of a calendar
/// month is that month's monthly expiry. A label only: no rule depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryKind {
    Weekly,
    Monthly,
}

impl ExpiryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ExpiryKind::Weekly => "weekly",
            ExpiryKind::Monthly => "monthly",
        }
    }
}

/// Labels each of an instrument's listed expiries weekly or monthly.
pub fn expiry_kinds(expiries: impl IntoIterator<Item = Date>) -> BTreeMap<Date, ExpiryKind> {
    let dates: BTreeSet<Date> = expiries.into_iter().collect();
    let month = |date: &Date| (date.year(), date.month());
    dates
        .iter()
        .map(|date| {
            let later_same_month = dates.range(date..).nth(1).is_some_and(|next| month(next) == month(date));
            (*date, if later_same_month { ExpiryKind::Weekly } else { ExpiryKind::Monthly })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::expiry::ExpiryReason;
    use crate::instruments::samples::*;
    use crate::instruments::{Exchange, OptionContract};
    use crate::strike::PLAN_STRIKE_WINDOW_PERCENT;

    fn monday() -> Date {
        date(2026, 12, 14)
    }

    fn input(options: Vec<ListedOption>) -> ListInput {
        ListInput { options, ..ListInput::default() }
    }

    fn list(options: Vec<ListedOption>) -> InstrumentList {
        build_list(monday(), input(options)).unwrap()
    }

    /// The XTS documents' example option row, as the adapter reads it.
    fn documents_row() -> ListedOption {
        let contract = OptionContract {
            instrument_id: 48225,
            symbol: "NIFTY2621725700PE".to_owned(),
            expiry: date(2026, 2, 17),
            strike: dec!(25700),
            option: OptionType::Put,
            size: NIFTY_SIZE,
            tick_size: dec!(0.05),
        };
        ListedOption { instrument: nifty(), kind: UnderlyingKind::Index, spot: Some(nifty_spot()), contract }
    }

    #[test]
    fn l1_the_documents_row_gives_instrument_48225_lot_65_freeze_1801_expiry_17_feb_2026_strike_25700_pe() {
        let day = date(2026, 2, 16);
        let list = build_list(day, input(vec![documents_row()])).unwrap();
        let nifty = list.get(&nifty()).unwrap();
        let series = &nifty.expiries[&date(2026, 2, 17)];
        let put = series.strikes[&dec!(25700)].put.as_ref().unwrap();
        assert_eq!(put.instrument_id, 48225);
        assert_eq!(series.size(), Some(ContractSize { lot_size: 65, freeze_quantity: 1801 }));
        assert_eq!(series.tick_size(), Some(dec!(0.05)));
        assert!(series.strikes[&dec!(25700)].call.is_none());
        assert_eq!((list.trading_day, list.contracts(), list.skipped_rows), (day, 1, 0));
    }

    #[test]
    fn l1_the_list_groups_contracts_by_instrument_expiry_and_strike() {
        let mut rows = nifty_rows();
        rows.extend(sensex_rows());
        let list = list(rows);
        assert_eq!(list.instruments.len(), 2);
        let nifty = list.get(&nifty()).unwrap();
        assert_eq!(
            nifty.expiry_dates(),
            [date(2026, 12, 15), date(2026, 12, 22), date(2026, 12, 29), date(2027, 1, 5)]
        );
        assert_eq!(nifty.expiries[&date(2026, 12, 22)].strikes.len(), 161, "20,000 to 28,000, 50 apart");
        assert_eq!(nifty.contracts(), 4 * 161 * 2);
        assert_eq!(nifty.spot, Some(nifty_spot()));
        assert_eq!(list.get(&sensex()).unwrap().expiries.len(), 3);
        assert_eq!(list.contracts(), 4 * 161 * 2 + 3 * 201 * 2);
    }

    #[test]
    fn l3_a_list_still_holding_contracts_that_expired_before_today_is_an_old_list() {
        // Tuesday's list read on Wednesday still holds the contracts that expired on Tuesday 15 Dec.
        let refused = build_list(date(2026, 12, 16), input(nifty_rows())).unwrap_err();
        assert_eq!(refused, ListRejected::OldList { instrument: nifty(), expiry: date(2026, 12, 15) });
        assert_eq!(refused.code(), "old_list");
        assert_eq!(
            refused.to_string(),
            "the list still holds NIFTY (NSE) contracts that expired on 2026-12-15, so it is an old list"
        );
        assert!(build_list(date(2026, 12, 15), input(nifty_rows())).is_ok(), "contracts expiring today are listed");
    }

    #[test]
    fn l3_a_list_without_option_contracts_is_refused() {
        let refused = build_list(monday(), ListInput { unattributed_bad_rows: 12, ..ListInput::default() });
        assert_eq!(refused.unwrap_err().code(), "no_options");
    }

    #[test]
    fn l4_lot_size_and_freeze_quantity_are_read_per_expiry() {
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_000, 24_500, 50), NIFTY_SIZE);
        let new_lot = ContractSize { lot_size: 75, freeze_quantity: 1801 };
        rows.extend(options(&nifty(), &nifty_spot(), date(2027, 2, 23), (24_000, 24_500, 50), new_lot));
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        assert_eq!(nifty.expiries[&date(2026, 12, 22)].size(), Some(NIFTY_SIZE));
        assert_eq!(nifty.expiries[&date(2027, 2, 23)].size(), Some(new_lot));
        assert!(check_instrument(&nifty, monday(), &TradingCalendar::default()).is_empty());
    }

    #[test]
    fn l5_the_strike_gap_is_the_smallest_step_between_listed_strikes_near_spot() {
        // 100 apart low down, 50 apart from 23,050 up, and an odd pair 10 apart far above.
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (21_500, 23_000, 100), NIFTY_SIZE);
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 12, 22), (23_050, 25_500, 50), NIFTY_SIZE));
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 12, 22), (27_000, 27_010, 10), NIFTY_SIZE));
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        let series = &nifty.expiries[&date(2026, 12, 22)];
        let window = PLAN_STRIKE_WINDOW_PERCENT;
        assert_eq!(series.strike_gap(Some(dec!(24238.65)), window), Some(dec!(50)), "the odd pair is far away");
        assert_eq!(series.strike_gap(Some(dec!(22000)), window), Some(dec!(100)));
        assert_eq!(series.strike_gap(Some(dec!(26800)), window), Some(dec!(10)), "near the odd pair");
        assert_eq!(series.strike_gap(None, window), Some(dec!(10)), "without spot: all listed strikes");
    }

    #[test]
    fn l5_one_listed_strike_has_no_gap() {
        let rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_250, 24_250, 50), NIFTY_SIZE);
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        assert_eq!(nifty.expiries[&date(2026, 12, 22)].strike_gap(Some(dec!(24238.65)), dec!(4)), None);
    }

    #[test]
    fn l6_expiries_are_taken_as_listed_and_a_moved_expiry_is_followed() {
        // Brief acceptance: a list expiry of Mon 2 Mar 2026 (moved from the Holi holiday on Tue 3 Mar 2026); the
        // trading day before it is Fri 27 Feb, when new trades already use the next expiry.
        let calendar = TradingCalendar::new([date(2026, 3, 3)]);
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 3, 2), (24_000, 24_500, 50), NIFTY_SIZE);
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 3, 10), (24_000, 24_500, 50), NIFTY_SIZE));
        let nifty = build_list(date(2026, 2, 27), input(rows)).unwrap().instruments.remove(&nifty()).unwrap();
        let friday = nifty.todays_expiries(date(2026, 2, 27), &calendar);
        assert_eq!(friday.expiring, Some(date(2026, 3, 2)));
        assert_eq!(
            friday.new_trades.map(|c| (c.expiry, c.reason)),
            Some((date(2026, 3, 10), ExpiryReason::DayBeforeExpiry))
        );
        assert!(check_instrument(&nifty, date(2026, 2, 27), &calendar).is_empty(), "Monday 2 Mar is open");
    }

    #[test]
    fn l7_an_instrument_that_passes_every_check_is_tradable() {
        let nifty = list(nifty_rows()).instruments.remove(&nifty()).unwrap();
        assert_eq!(check_instrument(&nifty, monday(), &TradingCalendar::default()), vec![]);
    }

    #[test]
    fn l7_an_instrument_without_a_spot_is_not_tradable() {
        let mut rows = nifty_rows();
        rows.iter_mut().for_each(|row| row.spot = None);
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        let problems = check_instrument(&nifty, monday(), &TradingCalendar::default());
        assert_eq!(problems, vec![InstrumentProblem::NoSpot]);
        assert_eq!(problems[0].to_string(), "neither the index list nor the cash segment gives its spot");
    }

    #[test]
    fn l7_bad_rows_are_skipped_counted_and_make_their_instrument_not_tradable() {
        let mut rows = nifty_rows();
        rows.extend(sensex_rows());
        let input = ListInput { options: rows, bad_rows: BTreeMap::from([(sensex(), 2)]), unattributed_bad_rows: 3 };
        let list = build_list(monday(), input).unwrap();
        assert_eq!(list.skipped_rows, 5);
        let calendar = TradingCalendar::default();
        assert_eq!(check_instrument(list.get(&nifty()).unwrap(), monday(), &calendar), vec![], "the others carry on");
        assert_eq!(
            check_instrument(list.get(&sensex()).unwrap(), monday(), &calendar),
            vec![InstrumentProblem::BadRows { count: 2 }]
        );
    }

    #[test]
    fn l7_a_contract_listed_twice_with_different_numbers_is_a_bad_row_and_an_exact_repeat_is_not() {
        let mut rows = nifty_rows();
        let repeat = rows[0].clone();
        let mut conflicting = rows[1].clone();
        conflicting.contract.instrument_id += 7;
        rows.push(repeat);
        rows.push(conflicting);
        let list = list(rows);
        assert_eq!(list.skipped_rows, 1);
        let nifty = list.get(&nifty()).unwrap();
        assert_eq!(nifty.bad_rows, 1);
        assert_eq!(nifty.contracts(), 4 * 161 * 2, "the first row stays");
    }

    #[test]
    fn l7_a_lot_size_of_zero_or_a_freeze_quantity_below_one_order_makes_it_not_tradable() {
        let zero = ContractSize { lot_size: 0, freeze_quantity: 1801 };
        let tight = ContractSize { lot_size: 65, freeze_quantity: 65 };
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_000, 24_500, 50), zero);
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 12, 29), (24_000, 24_500, 50), tight));
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        let problems = check_instrument(&nifty, monday(), &TradingCalendar::default());
        assert_eq!(
            problems,
            vec![
                InstrumentProblem::BadSize { expiry: date(2026, 12, 22), error: QuantityError::LotSizeZero },
                InstrumentProblem::BadSize { expiry: date(2026, 12, 29), error: QuantityError::FreezeBelowOneLot },
            ]
        );
        assert_eq!(problems[0].code(), "lot_size_zero");
        assert_eq!(problems[1].code(), "freeze_below_one_lot");
        assert_eq!(
            problems[1].to_string(),
            "the 2026-12-29 contracts: the freeze quantity is below one lot, so no order can be placed"
        );
    }

    #[test]
    fn l7_contracts_of_one_expiry_that_disagree_on_size_make_it_not_tradable() {
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_000, 24_500, 50), NIFTY_SIZE);
        rows[3].contract.size.lot_size = 75;
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        assert_eq!(nifty.expiries[&date(2026, 12, 22)].size(), None);
        assert_eq!(
            check_instrument(&nifty, monday(), &TradingCalendar::default()),
            vec![InstrumentProblem::SizesDisagree { expiry: date(2026, 12, 22) }]
        );
    }

    #[test]
    fn l7_an_expiry_on_a_calendar_holiday_or_weekend_makes_it_not_tradable() {
        // The screen preview's example: an expiry on Fri 25 Dec 2026, Christmas.
        let calendar = TradingCalendar::new([date(2026, 12, 25)]);
        let mut rows = options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_000, 24_500, 50), NIFTY_SIZE);
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 12, 25), (24_000, 24_500, 50), NIFTY_SIZE));
        rows.extend(options(&nifty(), &nifty_spot(), date(2026, 12, 26), (24_000, 24_500, 50), NIFTY_SIZE));
        let nifty = list(rows).instruments.remove(&nifty()).unwrap();
        let problems = check_instrument(&nifty, monday(), &calendar);
        assert_eq!(
            problems,
            vec![
                InstrumentProblem::ExpiryOnClosedDay { expiry: date(2026, 12, 25), day: CalendarDay::Holiday },
                InstrumentProblem::ExpiryOnClosedDay { expiry: date(2026, 12, 26), day: CalendarDay::Weekend },
            ]
        );
        assert_eq!(
            problems[0].to_string(),
            "expiry 2026-12-25 falls on a holiday in the trading calendar: the list or the calendar is wrong"
        );
    }

    #[test]
    fn l7_an_expiry_on_a_day_no_calendar_file_covers_passes() {
        let calendar = crate::calendar::build_calendar(&[]).unwrap();
        let nifty = list(nifty_rows()).instruments.remove(&nifty()).unwrap();
        let problems = check_instrument(&nifty, monday(), &calendar);
        assert!(!problems.iter().any(|p| p.code() == "expiry_on_closed_day"), "{problems:?}");
    }

    #[test]
    fn l7_no_expiry_left_for_new_trades_makes_it_not_tradable() {
        // Expiry day with no later expiry listed.
        let rows = options(&nifty(), &nifty_spot(), date(2026, 12, 15), (24_000, 24_500, 50), NIFTY_SIZE);
        let nifty = build_list(date(2026, 12, 15), input(rows)).unwrap().instruments.remove(&nifty()).unwrap();
        assert_eq!(
            check_instrument(&nifty, date(2026, 12, 15), &TradingCalendar::default()),
            vec![InstrumentProblem::NoExpiryForNewTrades]
        );
    }

    #[test]
    fn p4_on_the_trading_day_before_expiry_the_expiring_and_the_next_expiry_stream() {
        let nifty = list(nifty_rows()).instruments.remove(&nifty()).unwrap();
        let calendar = TradingCalendar::default();
        let monday = nifty.todays_expiries(monday(), &calendar);
        assert_eq!(monday.streamed(), [date(2026, 12, 15), date(2026, 12, 22)]);
        assert_eq!(monday.role(date(2026, 12, 15), date(2026, 12, 14)), Some(ExpiryRole::ExpiringNextTradingDay));
        assert_eq!(monday.role(date(2026, 12, 22), date(2026, 12, 14)), Some(ExpiryRole::NewTrades));
        assert_eq!(monday.role(date(2026, 12, 29), date(2026, 12, 14)), None);

        let tuesday = nifty.todays_expiries(date(2026, 12, 15), &calendar);
        assert_eq!(tuesday.streamed(), [date(2026, 12, 15), date(2026, 12, 22)]);
        assert_eq!(tuesday.role(date(2026, 12, 15), date(2026, 12, 15)), Some(ExpiryRole::ExpiringToday));

        let thursday = nifty.todays_expiries(date(2026, 12, 17), &calendar);
        assert_eq!(thursday.streamed(), [date(2026, 12, 22)], "a normal day: one expiry");
        assert_eq!(thursday.expiring, None);
    }

    #[test]
    fn the_last_listed_expiry_of_a_month_is_its_monthly_expiry() {
        let kinds = expiry_kinds([
            date(2026, 12, 15),
            date(2026, 12, 22),
            date(2026, 12, 29),
            date(2027, 1, 5),
            date(2027, 1, 26),
            date(2027, 3, 30),
        ]);
        let labels: Vec<_> = kinds.values().map(|kind| kind.as_str()).collect();
        assert_eq!(labels, ["weekly", "weekly", "monthly", "weekly", "monthly", "monthly"]);
    }

    #[test]
    fn the_codes_and_roles_have_stable_names() {
        assert_eq!(InstrumentProblem::NoSpot.code(), "no_spot");
        assert_eq!(InstrumentProblem::BadRows { count: 1 }.code(), "bad_rows");
        assert_eq!(InstrumentProblem::NoExpiryForNewTrades.code(), "no_expiry_for_new_trades");
        assert_eq!(ExpiryRole::ExpiringNextTradingDay.as_str(), "expiring_next_trading_day");
        assert_eq!(Exchange::Bse.as_str(), "BSE");
        assert_eq!(UnderlyingKind::Stock.as_str(), "stock");
    }
}
