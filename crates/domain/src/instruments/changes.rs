//! What the database keeps per instrument and day, and what changed since the last list (rules L8 and L9; PICK 9).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::list::{ExpiryKind, Instrument, InstrumentProblem, check_instrument, expiry_kinds};
use super::{InstrumentKey, UnderlyingKind, count};
use crate::market_time::TradingCalendar;
use crate::orders::ContractSize;

/// What the database keeps about one instrument for one day (rule L9): the screens and the next day's changes read
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentSummary {
    pub key: InstrumentKey,
    pub kind: UnderlyingKind,
    /// The spot's name, such as "NIFTY 50"; `None` when the list gives no spot.
    pub spot_name: Option<String>,
    /// The strike gap shown for the instrument that day: that of the expiry new trades used, else of the nearest
    /// expiry (rule L5, PICK 7).
    pub strike_gap: Option<Decimal>,
    /// Every listed expiry, nearest first.
    pub expiries: Vec<ExpirySummary>,
    /// Why it was not tradable that day (rule L7); empty when it was.
    pub problems: Vec<InstrumentProblem>,
}

/// One listed expiry of an instrument's day summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpirySummary {
    pub expiry: Date,
    pub kind: ExpiryKind,
    /// `None` when the expiry's contracts disagree on lot size or freeze quantity.
    pub size: Option<ContractSize>,
    pub tick_size: Option<Decimal>,
    pub strikes: u32,
    /// The smallest step between neighbouring strikes near spot (rule L5, PICK 7).
    pub strike_gap: Option<Decimal>,
}

impl InstrumentSummary {
    pub fn expiry(&self, date: Date) -> Option<&ExpirySummary> {
        self.expiries.iter().find(|summary| summary.expiry == date)
    }
}

/// Summarises one instrument of the list for `today` (rule L9). `spot` is its spot price when known, for the strike
/// gap near spot.
pub fn summarize(
    instrument: &Instrument,
    spot: Option<Decimal>,
    today: Date,
    calendar: &TradingCalendar,
    window_percent: Decimal,
) -> InstrumentSummary {
    let kinds = expiry_kinds(instrument.expiries.keys().copied());
    let expiries: Vec<ExpirySummary> = instrument
        .expiries
        .values()
        .map(|series| ExpirySummary {
            expiry: series.expiry,
            kind: kinds.get(&series.expiry).copied().unwrap_or(ExpiryKind::Monthly),
            size: series.size(),
            tick_size: series.tick_size(),
            strikes: count(series.strikes.len()),
            strike_gap: series.strike_gap(spot, window_percent),
        })
        .collect();
    let shown = instrument.todays_expiries(today, calendar).new_trades.map(|choice| choice.expiry);
    let shown = shown.and_then(|date| expiries.iter().find(|e| e.expiry == date)).or(expiries.first());
    InstrumentSummary {
        key: instrument.key.clone(),
        kind: instrument.kind,
        spot_name: instrument.spot.as_ref().map(|spot| spot.name.clone()),
        strike_gap: shown.and_then(|summary| summary.strike_gap),
        problems: check_instrument(instrument, today, calendar),
        expiries,
    }
}

/// Something that changed since the last list (rule L8): shown on the Instruments screen and logged as
/// `instrument_list.changed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListChange {
    InstrumentAdded {
        instrument: InstrumentKey,
    },
    InstrumentGone {
        instrument: InstrumentKey,
    },
    /// The lot size differs from `from_expiry` on (rule L4); `every_expiry` when every expiry changed alike.
    LotSize {
        instrument: InstrumentKey,
        from_expiry: Date,
        every_expiry: bool,
        before: u32,
        after: u32,
    },
    /// The freeze quantity differs from `from_expiry` on; `every_expiry` when every expiry changed alike.
    FreezeQuantity {
        instrument: InstrumentKey,
        from_expiry: Date,
        every_expiry: bool,
        before: u32,
        after: u32,
    },
    StrikeGap {
        instrument: InstrumentKey,
        before: Decimal,
        after: Decimal,
    },
    ExpiriesAdded {
        instrument: InstrumentKey,
        expiries: Vec<Date>,
    },
    /// Expiries the last list held, on or after today, that today's list does not: moved or withdrawn.
    ExpiriesGone {
        instrument: InstrumentKey,
        expiries: Vec<Date>,
    },
}

impl ListChange {
    pub fn instrument(&self) -> &InstrumentKey {
        match self {
            ListChange::InstrumentAdded { instrument }
            | ListChange::InstrumentGone { instrument }
            | ListChange::LotSize { instrument, .. }
            | ListChange::FreezeQuantity { instrument, .. }
            | ListChange::StrikeGap { instrument, .. }
            | ListChange::ExpiriesAdded { instrument, .. }
            | ListChange::ExpiriesGone { instrument, .. } => instrument,
        }
    }

    /// The stable name stored and logged with the change.
    pub const fn code(&self) -> &'static str {
        match self {
            ListChange::InstrumentAdded { .. } => "instrument_added",
            ListChange::InstrumentGone { .. } => "instrument_gone",
            ListChange::LotSize { .. } => "lot_size",
            ListChange::FreezeQuantity { .. } => "freeze_quantity",
            ListChange::StrikeGap { .. } => "strike_gap",
            ListChange::ExpiriesAdded { .. } => "expiries_added",
            ListChange::ExpiriesGone { .. } => "expiries_gone",
        }
    }

    /// Whether the change raises an alert when its instrument is picked (rule L8, PICK 9; an instrument gone from the
    /// list is not tradable).
    pub const fn alerts_when_picked(&self) -> bool {
        matches!(
            self,
            ListChange::LotSize { .. } | ListChange::FreezeQuantity { .. } | ListChange::InstrumentGone { .. }
        )
    }
}

impl fmt::Display for ListChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let instrument = self.instrument();
        let from =
            |every: bool, expiry: &Date| if every { String::new() } else { format!(" from the {expiry} expiry") };
        match self {
            ListChange::InstrumentAdded { .. } => write!(f, "{instrument}: added to the list"),
            ListChange::InstrumentGone { .. } => write!(f, "{instrument}: gone from the list"),
            ListChange::LotSize { from_expiry, every_expiry, before, after, .. } => {
                write!(f, "{instrument}: lot size {before} to {after}{}", from(*every_expiry, from_expiry))
            }
            ListChange::FreezeQuantity { from_expiry, every_expiry, before, after, .. } => {
                write!(f, "{instrument}: freeze quantity {before} to {after}{}", from(*every_expiry, from_expiry))
            }
            ListChange::StrikeGap { before, after, .. } => write!(f, "{instrument}: strike gap {before} to {after}"),
            ListChange::ExpiriesAdded { expiries, .. } => write!(f, "{instrument}: expiries added {}", dates(expiries)),
            ListChange::ExpiriesGone { expiries, .. } => write!(f, "{instrument}: expiries gone {}", dates(expiries)),
        }
    }
}

fn dates(dates: &[Date]) -> String {
    dates.iter().map(Date::to_string).collect::<Vec<_>>().join(", ")
}

/// What changed from the `previous` list's summaries to today's (rule L8), instrument by instrument. Expiries that
/// simply passed are not changes.
pub fn changes(previous: &[InstrumentSummary], current: &[InstrumentSummary], today: Date) -> Vec<ListChange> {
    let before: BTreeMap<&InstrumentKey, &InstrumentSummary> = previous.iter().map(|s| (&s.key, s)).collect();
    let now: BTreeMap<&InstrumentKey, &InstrumentSummary> = current.iter().map(|s| (&s.key, s)).collect();
    let keys: BTreeSet<&InstrumentKey> = before.keys().chain(now.keys()).copied().collect();
    let mut changes = Vec::new();
    for key in keys {
        let instrument = key.clone();
        match (before.get(key), now.get(key)) {
            (None, Some(_)) => changes.push(ListChange::InstrumentAdded { instrument }),
            (Some(_), None) => changes.push(ListChange::InstrumentGone { instrument }),
            (Some(old), Some(new)) => changes.extend(instrument_changes(old, new, today)),
            (None, None) => {}
        }
    }
    changes
}

fn instrument_changes(old: &InstrumentSummary, new: &InstrumentSummary, today: Date) -> Vec<ListChange> {
    let instrument = || new.key.clone();
    let mut changes = Vec::new();
    for (from_expiry, every_expiry, before, after) in size_changes(old, new, |size| size.lot_size) {
        changes.push(ListChange::LotSize { instrument: instrument(), from_expiry, every_expiry, before, after });
    }
    for (from_expiry, every_expiry, before, after) in size_changes(old, new, |size| size.freeze_quantity) {
        changes.push(ListChange::FreezeQuantity { instrument: instrument(), from_expiry, every_expiry, before, after });
    }
    if let (Some(before), Some(after)) = (old.strike_gap, new.strike_gap)
        && before != after
    {
        changes.push(ListChange::StrikeGap { instrument: instrument(), before, after });
    }
    let listed = |summary: &InstrumentSummary| summary.expiries.iter().map(|e| e.expiry).collect::<BTreeSet<_>>();
    let (was, is) = (listed(old), listed(new));
    let added: Vec<Date> = is.difference(&was).copied().collect();
    if !added.is_empty() {
        changes.push(ListChange::ExpiriesAdded { instrument: instrument(), expiries: added });
    }
    let gone: Vec<Date> = was.difference(&is).copied().filter(|expiry| *expiry >= today).collect();
    if !gone.is_empty() {
        changes.push(ListChange::ExpiriesGone { instrument: instrument(), expiries: gone });
    }
    changes
}

/// One field of the contract size (lot size or freeze quantity), compared expiry by expiry: each of today's expiries
/// against the last list's value for the same expiry, or for a newly listed expiry against the nearest expiry before
/// it (else after it). Each distinct change is reported once, from the first expiry it applies to, as
/// (from expiry, every expiry changed alike, before, after).
fn size_changes(
    old: &InstrumentSummary,
    new: &InstrumentSummary,
    field: fn(&ContractSize) -> u32,
) -> Vec<(Date, bool, u32, u32)> {
    let was: BTreeMap<Date, u32> =
        old.expiries.iter().filter_map(|e| e.size.as_ref().map(|size| (e.expiry, field(size)))).collect();
    let mut compared = 0_usize;
    let mut differences: Vec<(Date, u32, u32)> = Vec::new();
    for expiry in &new.expiries {
        let Some(after) = expiry.size.as_ref().map(field) else {
            continue;
        };
        let before = was
            .range(..=expiry.expiry)
            .next_back()
            .or_else(|| was.range(expiry.expiry..).next())
            .map(|(_, value)| *value);
        let Some(before) = before else {
            continue;
        };
        compared += 1;
        if before != after {
            differences.push((expiry.expiry, before, after));
        }
    }
    let mut seen = BTreeSet::new();
    let distinct: Vec<(Date, u32, u32)> =
        differences.iter().copied().filter(|(_, before, after)| seen.insert((*before, *after))).collect();
    let every_expiry = distinct.len() == 1 && differences.len() == compared;
    distinct.into_iter().map(|(from, before, after)| (from, every_expiry, before, after)).collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::instruments::samples::*;
    use crate::instruments::{Exchange, ListInput, ListedOption, build_list};

    fn friday() -> Date {
        date(2026, 12, 11)
    }

    fn monday() -> Date {
        date(2026, 12, 14)
    }

    fn summaries(day: Date, rows: Vec<ListedOption>) -> Vec<InstrumentSummary> {
        let list = build_list(day, ListInput { options: rows, ..ListInput::default() }).unwrap();
        let calendar = TradingCalendar::default();
        list.instruments.values().map(|i| summarize(i, None, day, &calendar, dec!(4))).collect()
    }

    fn nifty_with(expiries: &[(Date, ContractSize)]) -> Vec<ListedOption> {
        let mut rows = Vec::new();
        for (expiry, size) in expiries {
            rows.extend(options(&nifty(), &nifty_spot(), *expiry, (24_000, 24_500, 50), *size));
        }
        rows
    }

    #[test]
    fn l9_the_day_summary_keeps_each_expiry_with_its_kind_size_strikes_and_gap() {
        let summary = summaries(monday(), nifty_rows()).remove(0);
        assert_eq!(summary.key, nifty());
        assert_eq!(summary.kind, UnderlyingKind::Index);
        assert_eq!(summary.spot_name.as_deref(), Some("NIFTY 50"));
        assert_eq!(summary.strike_gap, Some(dec!(50)));
        assert_eq!(summary.problems, vec![]);
        let monthly = summary.expiry(date(2026, 12, 29)).unwrap();
        assert_eq!(monthly.kind, ExpiryKind::Monthly);
        assert_eq!(monthly.size, Some(NIFTY_SIZE));
        assert_eq!((monthly.strikes, monthly.strike_gap, monthly.tick_size), (161, Some(dec!(50)), Some(dec!(0.05))));
        assert_eq!(summary.expiry(date(2026, 12, 22)).unwrap().kind, ExpiryKind::Weekly);
    }

    #[test]
    fn l9_the_day_summary_keeps_the_reasons_an_instrument_was_not_tradable() {
        let mut rows = nifty_rows();
        rows.iter_mut().for_each(|row| row.spot = None);
        let summary = summaries(monday(), rows).remove(0);
        assert_eq!((summary.spot_name, summary.problems), (None, vec![InstrumentProblem::NoSpot]));
    }

    #[test]
    fn l8_the_same_list_twice_has_no_changes() {
        let list = summaries(monday(), nifty_rows());
        assert_eq!(changes(&list, &list, monday()), vec![]);
    }

    #[test]
    fn l8_a_lot_size_change_from_a_newly_listed_expiry_is_reported_once_from_that_expiry() {
        // The screen preview: NIFTY's lot size changes from 65 to 75 from the Tue 23 Feb 2027 expiry.
        let new_lot = ContractSize { lot_size: 75, freeze_quantity: 1801 };
        let before =
            summaries(friday(), nifty_with(&[(date(2026, 12, 15), NIFTY_SIZE), (date(2027, 1, 26), NIFTY_SIZE)]));
        let after = summaries(
            monday(),
            nifty_with(&[
                (date(2026, 12, 15), NIFTY_SIZE),
                (date(2027, 1, 26), NIFTY_SIZE),
                (date(2027, 2, 23), new_lot),
            ]),
        );
        let found = changes(&before, &after, monday());
        assert_eq!(
            found,
            vec![
                ListChange::LotSize {
                    instrument: nifty(),
                    from_expiry: date(2027, 2, 23),
                    every_expiry: false,
                    before: 65,
                    after: 75,
                },
                ListChange::ExpiriesAdded { instrument: nifty(), expiries: vec![date(2027, 2, 23)] },
            ]
        );
        assert!(found[0].alerts_when_picked());
        assert!(!found[1].alerts_when_picked());
        assert_eq!(found[0].to_string(), "NIFTY (NSE): lot size 65 to 75 from the 2027-02-23 expiry");
        assert_eq!(changes(&after, &after, date(2026, 12, 15)), vec![], "the next day: nothing new");
    }

    #[test]
    fn l8_a_freeze_quantity_change_on_every_expiry_is_one_change() {
        // The screen preview: FINNIFTY's freeze quantity 1,801 to 1,561.
        let finnifty = InstrumentKey::new(Exchange::Nse, "FINNIFTY");
        let old = ContractSize { lot_size: 60, freeze_quantity: 1801 };
        let new = ContractSize { lot_size: 60, freeze_quantity: 1561 };
        let rows = |size| {
            let mut rows = options(&finnifty, &nifty_spot(), date(2026, 12, 29), (23_000, 24_000, 50), size);
            rows.extend(options(&finnifty, &nifty_spot(), date(2027, 1, 26), (23_000, 24_000, 50), size));
            rows
        };
        let found = changes(&summaries(friday(), rows(old)), &summaries(monday(), rows(new)), monday());
        assert_eq!(
            found,
            vec![ListChange::FreezeQuantity {
                instrument: finnifty,
                from_expiry: date(2026, 12, 29),
                every_expiry: true,
                before: 1801,
                after: 1561,
            }]
        );
        assert_eq!(found[0].to_string(), "FINNIFTY (NSE): freeze quantity 1801 to 1561");
    }

    #[test]
    fn l8_instruments_added_and_gone_are_reported() {
        let before = summaries(friday(), nifty_rows());
        let after = summaries(monday(), sensex_rows());
        let found = changes(&before, &after, monday());
        assert_eq!(
            found,
            vec![
                ListChange::InstrumentGone { instrument: nifty() },
                ListChange::InstrumentAdded { instrument: sensex() },
            ]
        );
        assert!(found[0].alerts_when_picked());
        assert_eq!(found[1].code(), "instrument_added");
    }

    #[test]
    fn l8_an_expiry_that_passed_is_not_a_change_but_one_moved_is() {
        // Friday's list held 15 Dec (still ahead on Monday) and 8 Dec (passed); Monday's list moved 15 Dec to 16 Dec.
        let before = summaries(
            date(2026, 12, 8),
            nifty_with(&[(date(2026, 12, 8), NIFTY_SIZE), (date(2026, 12, 15), NIFTY_SIZE)]),
        );
        let after = summaries(monday(), nifty_with(&[(date(2026, 12, 16), NIFTY_SIZE)]));
        assert_eq!(
            changes(&before, &after, monday()),
            vec![
                ListChange::ExpiriesAdded { instrument: nifty(), expiries: vec![date(2026, 12, 16)] },
                ListChange::ExpiriesGone { instrument: nifty(), expiries: vec![date(2026, 12, 15)] },
            ]
        );
    }

    #[test]
    fn l8_a_strike_gap_change_is_reported() {
        let rows = |gap| options(&nifty(), &nifty_spot(), date(2026, 12, 22), (24_000, 25_000, gap), NIFTY_SIZE);
        let found = changes(&summaries(friday(), rows(50)), &summaries(monday(), rows(100)), monday());
        assert_eq!(found, vec![ListChange::StrikeGap { instrument: nifty(), before: dec!(50), after: dec!(100) }]);
        assert_eq!(found[0].code(), "strike_gap");
    }
}
