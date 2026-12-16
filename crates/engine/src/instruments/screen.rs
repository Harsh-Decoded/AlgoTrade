//! What the Instruments screen shows (approved preview, docs/design/screens/instruments; rules L4-L8, I1-I3 and
//! P5): every instrument of today's list with its spot, lot size, freeze quantity, strike gap, nearest expiry and
//! status; the details of one instrument with every expiry and what picking it costs in subscriptions; the trading
//! calendar; the changes since the last list. Built from what the Market Data service published, so reading the
//! screen never waits for the service.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;

use domain::calendar::CalendarWarning;
use domain::instruments::{
    ExpiryKind, Instrument, InstrumentKey, InstrumentSummary, ListChange, PickedStream, SubscriptionBudget,
    UnderlyingKind, check_instrument, expiry_kinds, subscription_need,
};
use domain::market_time::CalendarDay;
use domain::strike::PLAN_STRIKE_WINDOW_PERCENT;

use crate::brokers::xts::{InstrumentRef, Segment};
use crate::instruments::calendar::Calendar;
use crate::instruments::daily::DayList;
use crate::market_data::{NeedView, PickView, PriceBook, Published, Readiness, SubscriptionsView};

/// The Instruments screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstrumentsView {
    /// Today's list, when one is in use.
    pub list: Option<ListSummary>,
    /// The last list before today, for "the last list, from Fri 11 Dec 2026, is not used for trading today".
    pub last_list_day: Option<Date>,
    pub connected: bool,
    pub subscriptions: SubscriptionsView,
    /// Picked instruments first (oldest pick first), then the others by name.
    pub rows: Vec<InstrumentRow>,
    pub changes: ChangesView,
    pub calendar: CalendarView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListSummary {
    pub trading_day: Date,
    pub downloaded_at: Timestamp,
    pub instruments: u32,
    pub instruments_nse: u32,
    pub instruments_bse: u32,
}

/// One instrument in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstrumentRow {
    pub exchange: &'static str,
    pub name: String,
    pub kind: &'static str,
    /// The latest spot price known (streamed, or quoted at most a minute ago while the screen is open).
    pub spot: Option<Decimal>,
    /// Of the expiry new trades use today (or the nearest).
    pub lot_size: Option<u32>,
    /// A different lot size of a later expiry (rule L4): shown as "65 → 75".
    pub lot_size_later: Option<u32>,
    pub freeze_quantity: Option<u32>,
    pub strike_gap: Option<Decimal>,
    pub nearest_expiry: Option<Date>,
    /// The nearest expiry falls on a weekend or a holiday of the calendar (rule L7).
    pub nearest_expiry_closed: bool,
    pub picked: bool,
    pub status: RowStatus,
}

/// The status column: ready, not tradable today, or not picked (rules I3 and L7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RowStatus {
    NotPicked,
    /// Not picked and not tradable today: picking it streams only its spot.
    NotTradable {
        reasons: Vec<String>,
    },
    Picked {
        readiness: Readiness,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangesView {
    /// The day of the list the changes are counted from.
    pub previous_day: Option<Date>,
    pub rows: Vec<ChangeRow>,
}

/// One change since the last list (rule L8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeRow {
    pub exchange: &'static str,
    pub name: String,
    /// `instrument_added`, `instrument_gone`, `lot_size`, `freeze_quantity`, `strike_gap`, `expiries_added` or
    /// `expiries_gone`.
    pub change: &'static str,
    /// For lot size and freeze quantity changes that start from one expiry on.
    pub from_expiry: Option<Date>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub expiries: Vec<Date>,
    pub picked: bool,
}

/// The trading calendar card (rules C1-C5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CalendarView {
    pub today: Date,
    /// `trading`, `weekend`, `holiday` or `unknown`.
    pub today_kind: &'static str,
    pub today_holiday: Option<String>,
    pub next_trading_day: Date,
    /// Picked instruments that expire on the next trading day (today is the trading day before their expiry).
    pub expiring_next_trading_day: Vec<String>,
    pub next_holiday: Option<HolidayView>,
    /// Oldest first.
    pub years: Vec<YearView>,
    pub warnings: Vec<WarningView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HolidayView {
    pub date: Date,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct YearView {
    pub year: i16,
    pub holidays: Vec<HolidayView>,
    pub sources: Vec<String>,
    pub approved_on: Date,
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WarningView {
    YearMissing { year: i16 },
    DayUnknown { date: Date },
}

/// One instrument's details panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstrumentDetails {
    pub exchange: &'static str,
    pub name: String,
    pub kind: &'static str,
    pub spot: Option<SpotView>,
    pub lot_size: Option<u32>,
    /// A later expiry with another lot size: "(75 from the 23 Feb 2027 expiry)".
    pub lot_size_change: Option<SizeChange>,
    pub freeze_quantity: Option<u32>,
    /// The largest order below the freeze quantity, in whole lots (ALG-4 rule D4).
    pub largest_order: Option<LargestOrder>,
    pub strike_gap: Option<Decimal>,
    pub tick_size: Option<Decimal>,
    /// "weekly and monthly", "monthly" or "weekly".
    pub expiry_kinds: &'static str,
    /// Every listed expiry, nearest first.
    pub expiries: Vec<ExpiryRow>,
    /// Why it cannot be traded today (rule L7); empty when it can.
    pub problems: Vec<String>,
    pub pick: Option<PickView>,
    /// For an instrument not picked: what picking it would stream and whether that fits (PICK 3).
    pub picking: Option<PickPreview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpotView {
    pub value: Option<Decimal>,
    /// As the provider names it, such as "NIFTY 50".
    pub name: String,
    pub exchange: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SizeChange {
    pub lot_size: u32,
    pub from_expiry: Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LargestOrder {
    pub lots: u32,
    pub units: u32,
}

/// One expiry of an instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExpiryRow {
    pub expiry: Date,
    pub kind: &'static str,
    pub lot_size: Option<u32>,
    pub freeze_quantity: Option<u32>,
    pub strikes: u32,
    /// `new_trades`, `expiring_today` or `expiring_next_trading_day`.
    pub role: Option<&'static str>,
    /// `weekend` or `holiday` when the expiry falls on a closed day (rule L7).
    pub closed: Option<&'static str>,
    pub holiday_name: Option<String>,
    /// Its lot size differs from the expiry new trades use today (rule L4).
    pub lot_size_differs: bool,
}

/// What picking an instrument would take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PickPreview {
    pub need: Option<NeedView>,
    /// Free for it with every picked instrument at its busiest; `None` while the limit is unknown.
    pub free: Option<u32>,
    pub limit: Option<u32>,
    pub fits: bool,
}

/// What the views are built from.
#[derive(Debug, Clone, Copy)]
pub struct ScreenInput<'a> {
    pub published: &'a Published,
    pub prices: &'a PriceBook,
    pub calendar: &'a Calendar,
    pub now: Timestamp,
}

impl ScreenInput<'_> {
    fn today(&self) -> Date {
        self.calendar.trading.moment(self.now).date
    }

    fn spot_price(&self, instrument: &Instrument) -> Option<Decimal> {
        let spot = instrument.spot.as_ref()?;
        let reference = InstrumentRef { segment: Segment::cash(spot.exchange), instrument_id: spot.instrument_id };
        self.prices.get(&reference).map(|touchline| touchline.last_price)
    }

    fn pick(&self, key: &InstrumentKey) -> Option<&PickView> {
        self.published.status.picks.iter().find(|pick| pick.exchange == key.exchange.as_str() && pick.name == key.name)
    }
}

/// The Instruments screen.
pub fn instruments_view(input: &ScreenInput<'_>) -> InstrumentsView {
    let status = &input.published.status;
    let list = input.published.list.as_deref();
    let mut rows: Vec<InstrumentRow> = list.map(|list| rows(input, list)).unwrap_or_default();
    let pick_order = |row: &InstrumentRow| {
        status.picks.iter().position(|pick| pick.exchange == row.exchange && pick.name == row.name)
    };
    rows.sort_by(|a, b| match (pick_order(a), pick_order(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => (&a.name, a.exchange).cmp(&(&b.name, b.exchange)),
    });
    let last_list_day = match &status.list {
        crate::market_data::ListView::InUse { previous_day, .. } => *previous_day,
        crate::market_data::ListView::NotNeeded { last_list_day }
        | crate::market_data::ListView::Waiting { last_list_day, .. }
        | crate::market_data::ListView::Failing { last_list_day, .. } => *last_list_day,
        crate::market_data::ListView::Downloading { .. } => None,
    };
    InstrumentsView {
        list: list.map(list_summary),
        last_list_day,
        connected: matches!(status.connection, crate::market_data::Connection::Connected { .. }),
        subscriptions: status.subscriptions,
        rows,
        changes: changes_view(list, status),
        calendar: calendar_view(input),
    }
}

fn list_summary(list: &DayList) -> ListSummary {
    let count = |exchange| list.list.instruments.keys().filter(|key| key.exchange == exchange).count();
    ListSummary {
        trading_day: list.trading_day,
        downloaded_at: list.downloaded_at,
        instruments: u32::try_from(list.list.instruments.len()).unwrap_or(u32::MAX),
        instruments_nse: u32::try_from(count(domain::instruments::Exchange::Nse)).unwrap_or(u32::MAX),
        instruments_bse: u32::try_from(count(domain::instruments::Exchange::Bse)).unwrap_or(u32::MAX),
    }
}

fn rows(input: &ScreenInput<'_>, list: &DayList) -> Vec<InstrumentRow> {
    let today = input.today();
    list.list
        .instruments
        .values()
        .map(|instrument| {
            let summary = list.summaries.get(&instrument.key);
            let shown = shown_expiry(instrument, today, input);
            let size = shown.and_then(|expiry| instrument.expiries.get(&expiry)).and_then(|series| series.size());
            let later = size.and_then(|size| {
                instrument
                    .expiries
                    .values()
                    .filter(|series| Some(series.expiry) > shown)
                    .filter_map(|series| series.size())
                    .find(|other| other.lot_size != size.lot_size)
                    .map(|other| other.lot_size)
            });
            let nearest = instrument.expiries.range(today..).next().map(|(expiry, _)| *expiry);
            let closed = nearest.is_some_and(|expiry| {
                matches!(input.calendar.trading.day(expiry), CalendarDay::Weekend | CalendarDay::Holiday)
            });
            let picked = input.pick(&instrument.key);
            let status = match picked {
                Some(pick) => RowStatus::Picked { readiness: pick.readiness.clone() },
                None => {
                    let problems = check_instrument(instrument, today, &input.calendar.trading);
                    if problems.is_empty() {
                        RowStatus::NotPicked
                    } else {
                        RowStatus::NotTradable { reasons: problems.iter().map(ToString::to_string).collect() }
                    }
                }
            };
            InstrumentRow {
                exchange: instrument.key.exchange.as_str(),
                name: instrument.key.name.clone(),
                kind: kind(instrument.kind),
                spot: input.spot_price(instrument),
                lot_size: size.map(|size| size.lot_size),
                lot_size_later: later,
                freeze_quantity: size.map(|size| size.freeze_quantity),
                strike_gap: strike_gap(instrument, summary, shown, input),
                nearest_expiry: nearest,
                nearest_expiry_closed: closed,
                picked: picked.is_some(),
                status,
            }
        })
        .collect()
}

/// The expiry whose numbers the screen shows: the one new trades use today, else the nearest (rule L4).
fn shown_expiry(instrument: &Instrument, today: Date, input: &ScreenInput<'_>) -> Option<Date> {
    let todays = instrument.todays_expiries(today, &input.calendar.trading);
    todays.new_trades.map(|choice| choice.expiry).or_else(|| instrument.expiries.range(today..).next().map(|(d, _)| *d))
}

/// The strike gap near spot now (PICK 7), or as summarised at download when spot is not known.
fn strike_gap(
    instrument: &Instrument,
    summary: Option<&InstrumentSummary>,
    shown: Option<Date>,
    input: &ScreenInput<'_>,
) -> Option<Decimal> {
    let series = shown.and_then(|expiry| instrument.expiries.get(&expiry))?;
    match input.spot_price(instrument) {
        Some(spot) => series.strike_gap(Some(spot), PLAN_STRIKE_WINDOW_PERCENT),
        None => summary
            .and_then(|summary| summary.strike_gap)
            .or_else(|| series.strike_gap(None, PLAN_STRIKE_WINDOW_PERCENT)),
    }
}

fn kind(kind: UnderlyingKind) -> &'static str {
    match kind {
        UnderlyingKind::Index => "index",
        UnderlyingKind::Stock => "stock",
    }
}

fn changes_view(list: Option<&DayList>, status: &crate::market_data::MarketDataStatus) -> ChangesView {
    let Some(list) = list else {
        return ChangesView { previous_day: None, rows: Vec::new() };
    };
    let picked: BTreeSet<(&str, &str)> = status.picks.iter().map(|pick| (pick.exchange, pick.name.as_str())).collect();
    let rows = list
        .changes
        .iter()
        .map(|change| {
            let key = change.instrument();
            let mut row = ChangeRow {
                exchange: key.exchange.as_str(),
                name: key.name.clone(),
                change: change.code(),
                from_expiry: None,
                before: None,
                after: None,
                expiries: Vec::new(),
                picked: picked.contains(&(key.exchange.as_str(), key.name.as_str())),
            };
            match change {
                ListChange::InstrumentAdded { .. } | ListChange::InstrumentGone { .. } => {}
                ListChange::LotSize { from_expiry, every_expiry, before, after, .. }
                | ListChange::FreezeQuantity { from_expiry, every_expiry, before, after, .. } => {
                    row.from_expiry = (!every_expiry).then_some(*from_expiry);
                    row.before = Some(before.to_string());
                    row.after = Some(after.to_string());
                }
                ListChange::StrikeGap { before, after, .. } => {
                    row.before = Some(before.to_string());
                    row.after = Some(after.to_string());
                }
                ListChange::ExpiriesAdded { expiries, .. } | ListChange::ExpiriesGone { expiries, .. } => {
                    row.expiries.clone_from(expiries);
                }
            }
            row
        })
        .collect();
    ChangesView { previous_day: list.previous_day, rows }
}

/// The trading calendar card.
pub fn calendar_view(input: &ScreenInput<'_>) -> CalendarView {
    let today = input.today();
    let calendar = input.calendar;
    let today_kind = match calendar.trading.day(today) {
        CalendarDay::Trading => "trading",
        CalendarDay::Weekend => "weekend",
        CalendarDay::Holiday => "holiday",
        CalendarDay::Unknown => "unknown",
    };
    let next_trading_day = calendar.trading.next_trading_day(today);
    let expiring_next_trading_day = match input.published.list.as_deref() {
        Some(list) => input
            .published
            .status
            .picks
            .iter()
            .filter(|pick| {
                list.list.instruments.values().any(|instrument| {
                    instrument.key.name == pick.name
                        && instrument.key.exchange.as_str() == pick.exchange
                        && instrument.expiries.contains_key(&next_trading_day)
                })
            })
            .map(|pick| pick.name.clone())
            .collect(),
        None => Vec::new(),
    };
    let next_holiday = calendar
        .years
        .iter()
        .flat_map(|year| &year.holidays)
        .filter(|holiday| holiday.date > today)
        .min_by_key(|holiday| holiday.date)
        .map(|holiday| HolidayView { date: holiday.date, name: holiday.name.clone() });
    CalendarView {
        today,
        today_kind,
        today_holiday: calendar.holiday(today).map(|holiday| holiday.name.clone()),
        next_trading_day,
        expiring_next_trading_day,
        next_holiday,
        years: calendar
            .years
            .iter()
            .map(|year| YearView {
                year: year.year,
                holidays: year
                    .holidays
                    .iter()
                    .map(|holiday| HolidayView { date: holiday.date, name: holiday.name.clone() })
                    .collect(),
                sources: year.sources.clone(),
                approved_on: year.approved_on,
                decision: year.decision.clone(),
            })
            .collect(),
        warnings: calendar
            .warnings(today)
            .into_iter()
            .map(|warning| match warning {
                CalendarWarning::YearMissing { year } => WarningView::YearMissing { year },
                CalendarWarning::DayUnknown { date } => WarningView::DayUnknown { date },
            })
            .collect(),
    }
}

/// One instrument's details; `None` when today's list does not hold it.
pub fn instrument_details(input: &ScreenInput<'_>, key: &InstrumentKey) -> Option<InstrumentDetails> {
    let list = input.published.list.as_deref()?;
    let instrument = list.list.get(key)?;
    let today = input.today();
    let calendar = &input.calendar.trading;
    let shown = shown_expiry(instrument, today, input);
    let shown_series = shown.and_then(|expiry| instrument.expiries.get(&expiry));
    let size = shown_series.and_then(|series| series.size());
    let todays = instrument.todays_expiries(today, calendar);
    let kinds = expiry_kinds(instrument.expiries.keys().copied());
    let expiries: Vec<ExpiryRow> = instrument
        .expiries
        .range(today..)
        .map(|(expiry, series)| {
            let day = calendar.day(*expiry);
            let series_size = series.size();
            ExpiryRow {
                expiry: *expiry,
                kind: kinds.get(expiry).copied().unwrap_or(ExpiryKind::Monthly).as_str(),
                lot_size: series_size.map(|s| s.lot_size),
                freeze_quantity: series_size.map(|s| s.freeze_quantity),
                strikes: u32::try_from(series.strikes.len()).unwrap_or(u32::MAX),
                role: todays.role(*expiry, today).map(|role| role.as_str()),
                closed: match day {
                    CalendarDay::Weekend => Some("weekend"),
                    CalendarDay::Holiday => Some("holiday"),
                    CalendarDay::Trading | CalendarDay::Unknown => None,
                },
                holiday_name: input.calendar.holiday(*expiry).map(|holiday| holiday.name.clone()),
                lot_size_differs: matches!((series_size, size), (Some(a), Some(b)) if a.lot_size != b.lot_size),
            }
        })
        .collect();
    let lot_size_change = size.and_then(|size| {
        expiries
            .iter()
            .find(|row| row.lot_size.is_some_and(|lot| lot != size.lot_size) && Some(row.expiry) > shown)
            .map(|row| SizeChange { lot_size: row.lot_size.unwrap_or_default(), from_expiry: row.expiry })
    });
    let largest_order = size.and_then(|size| {
        let lots = size.largest_child_lots().ok()?;
        Some(LargestOrder { lots, units: size.units(lots).ok()? })
    });
    let weekly = kinds.values().any(|kind| *kind == ExpiryKind::Weekly);
    let monthly = kinds.values().any(|kind| *kind == ExpiryKind::Monthly);
    let problems: Vec<String> = check_instrument(instrument, today, calendar).iter().map(ToString::to_string).collect();
    let pick = input.pick(key).cloned();
    let picking = if pick.is_none() { Some(pick_preview(input, instrument, today, problems.is_empty())) } else { None };
    Some(InstrumentDetails {
        exchange: key.exchange.as_str(),
        name: key.name.clone(),
        kind: kind(instrument.kind),
        spot: instrument.spot.as_ref().map(|spot| SpotView {
            value: input.spot_price(instrument),
            name: spot.name.clone(),
            exchange: spot.exchange.as_str(),
        }),
        lot_size: size.map(|size| size.lot_size),
        lot_size_change,
        freeze_quantity: size.map(|size| size.freeze_quantity),
        largest_order,
        strike_gap: strike_gap(instrument, list.summaries.get(key), shown, input),
        tick_size: shown_series.and_then(|series| series.tick_size()),
        expiry_kinds: match (weekly, monthly) {
            (true, true) => "weekly and monthly",
            (true, false) => "weekly",
            _ => "monthly",
        },
        expiries,
        problems,
        pick,
        picking,
    })
}

/// What picking `instrument` would stream, at today's spot, and whether it fits the limit with every picked
/// instrument at its busiest (PICK 3). A not tradable instrument would stream only its spot.
fn pick_preview(input: &ScreenInput<'_>, instrument: &Instrument, today: Date, tradable: bool) -> PickPreview {
    let limit = input.published.status.subscriptions.limit;
    let need = match (tradable, input.spot_price(instrument)) {
        (true, Some(spot)) => {
            Some(subscription_need(instrument, spot, today, &input.calendar.trading, PLAN_STRIKE_WINDOW_PERCENT))
        }
        (false, _) => {
            Some(domain::instruments::SubscriptionNeed { today: 1, normal: 1, normal_strikes: 0, busiest: 1 })
        }
        (true, None) => None,
    };
    let Some((need, spot)) = need.zip(instrument.spot.clone()) else {
        return PickPreview { need: need.map(Into::into), free: None, limit, fits: true };
    };
    let new = PickedStream { instrument: instrument.key.clone(), spot, need };
    let budget = SubscriptionBudget {
        header_spots: &input.published.header_spots,
        picked: &input.published.pick_streams,
        limit,
        runs: input.published.runs,
    };
    let check = budget.check_pick(&new);
    PickPreview { need: Some(need.into()), free: check.free, limit, fits: check.fits() }
}
