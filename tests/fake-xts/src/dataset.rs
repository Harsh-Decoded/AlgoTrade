//! The pretend instrument list: made-up contracts written in the row shapes of the XTS documents (option rows of 23
//! fields, equity rows of 22), and made-up prices that follow the spot so the call and put nearest to it are closest
//! in price, as on a real option chain.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::{Date, Weekday, date};

/// Seconds from 1970-01-01 UTC to 1980-01-01 00:00:00 IST, where XTS times start on NSE.
const NSE_EPOCH_UNIX_SECONDS: i64 = 315_513_000;
/// Seconds from 1970-01-01 UTC to 1970-01-01 00:00:00 IST, where the owner's broker starts them on BSE (2026-12-22).
const BSE_EPOCH_UNIX_SECONDS: i64 = -19_800;

/// A price's time as the owner's broker gives it: whole seconds since 1 January, 00:00:00 IST, of 1980 on NSE and of
/// 1970 on BSE.
pub fn xts_seconds(exchange: Exchange, at: Timestamp) -> i64 {
    at.as_second()
        - match exchange {
            Exchange::Nse => NSE_EPOCH_UNIX_SECONDS,
            Exchange::Bse => BSE_EPOCH_UNIX_SECONDS,
        }
}

/// Made-up data: the exchange holidays of 2026 and 2027, so pretend expiries move the way real ones do.
const HOLIDAYS: [(i16, i8, i8); 26] = [
    (2026, 1, 15),
    (2026, 1, 26),
    (2026, 3, 3),
    (2026, 3, 26),
    (2026, 3, 31),
    (2026, 4, 3),
    (2026, 4, 14),
    (2026, 5, 1),
    (2026, 5, 28),
    (2026, 6, 26),
    (2026, 9, 14),
    (2026, 10, 2),
    (2026, 10, 20),
    (2026, 11, 10),
    (2026, 11, 24),
    (2026, 12, 25),
    (2027, 1, 26),
    (2027, 3, 10),
    (2027, 3, 22),
    (2027, 3, 26),
    (2027, 4, 14),
    (2027, 4, 15),
    (2027, 4, 19),
    (2027, 5, 17),
    (2027, 6, 16),
    (2027, 10, 29),
];

/// The two exchanges and their XTS segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Exchange {
    Nse,
    Bse,
}

impl Exchange {
    /// The F&O segment's name and number.
    pub const fn fo(self) -> (&'static str, u16) {
        match self {
            Exchange::Nse => ("NSEFO", 2),
            Exchange::Bse => ("BSEFO", 12),
        }
    }

    /// The cash segment's name and number.
    pub const fn cash(self) -> (&'static str, u16) {
        match self {
            Exchange::Nse => ("NSECM", 1),
            Exchange::Bse => ("BSECM", 11),
        }
    }
}

/// Where an underlying's spot comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    /// An index of the exchange's index list, such as "NIFTY 50" with id 26000.
    Index { name: String, id: u64 },
    /// A stock's cash-segment row: its exchange instrument id and XTS's long instrument id.
    Stock { id: u64, long_id: i64 },
}

/// One underlying with options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Underlying {
    pub name: String,
    pub exchange: Exchange,
    pub spot: Spot,
    /// The opening spot, in paise.
    pub spot_paise: i64,
    pub lot_size: u32,
    pub freeze_quantity: u32,
    /// Rupees between neighbouring strikes.
    pub strike_gap: i64,
    /// Strikes are listed this many percent either side of the opening spot.
    pub strike_range_percent: i64,
    pub expiries: Vec<Date>,
    /// A new lot size from a given expiry on, as when the exchange changes it.
    pub lot_change: Option<(Date, u32)>,
}

/// One option contract of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contract {
    pub segment: u16,
    pub id: u64,
    /// The underlying's place in [`Dataset::underlyings`].
    pub underlying: usize,
    pub expiry: Date,
    /// In rupees.
    pub strike: i64,
    pub is_call: bool,
    pub lot_size: u32,
    pub freeze_quantity: u32,
}

/// The day's pretend list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dataset {
    pub trading_day: Date,
    pub underlyings: Vec<Underlying>,
    /// Lines added to the list as they are, such as rows that cannot be read.
    pub extra_rows: Vec<String>,
}

impl Dataset {
    /// NIFTY, SENSEX, BANKNIFTY and RELIANCE at the brief's sample prices, with weekly and monthly expiries from
    /// `trading_day` on.
    pub fn standard(trading_day: Date) -> Self {
        let tuesdays = || merged(weekly(trading_day, Weekday::Tuesday, 4), monthly(trading_day, Weekday::Tuesday, 3));
        let thursdays = merged(weekly(trading_day, Weekday::Thursday, 4), monthly(trading_day, Weekday::Thursday, 3));
        let index = |name: &str, id| Spot::Index { name: name.to_owned(), id };
        let underlyings = vec![
            Underlying {
                name: "NIFTY".to_owned(),
                exchange: Exchange::Nse,
                spot: index("NIFTY 50", 26000),
                spot_paise: 2_423_865,
                lot_size: 65,
                freeze_quantity: 1801,
                strike_gap: 50,
                strike_range_percent: 10,
                expiries: tuesdays(),
                lot_change: None,
            },
            Underlying {
                name: "SENSEX".to_owned(),
                exchange: Exchange::Bse,
                spot: index("SENSEX", 26065),
                spot_paise: 7_991_240,
                lot_size: 20,
                freeze_quantity: 1001,
                strike_gap: 100,
                strike_range_percent: 10,
                expiries: thursdays,
                lot_change: None,
            },
            Underlying {
                name: "BANKNIFTY".to_owned(),
                exchange: Exchange::Nse,
                spot: index("NIFTY BANK", 26001),
                spot_paise: 5_286_130,
                lot_size: 30,
                freeze_quantity: 601,
                strike_gap: 100,
                strike_range_percent: 10,
                expiries: monthly(trading_day, Weekday::Tuesday, 3),
                lot_change: None,
            },
            Underlying {
                name: "RELIANCE".to_owned(),
                exchange: Exchange::Nse,
                spot: Spot::Stock { id: 2885, long_id: 1_100_100_002_885 },
                spot_paise: 145_230,
                lot_size: 500,
                freeze_quantity: 20001,
                strike_gap: 10,
                strike_range_percent: 10,
                expiries: monthly(trading_day, Weekday::Tuesday, 3),
                lot_change: None,
            },
        ];
        Self { trading_day, underlyings, extra_rows: Vec::new() }
    }

    /// The underlying named `name`.
    pub fn underlying_mut(&mut self, name: &str) -> Option<&mut Underlying> {
        self.underlyings.iter_mut().find(|u| u.name == name)
    }

    /// Every option contract, in a fixed order, so ids stay the same for the same list.
    pub fn contracts(&self) -> Vec<Contract> {
        let mut contracts = Vec::new();
        let mut next_id = HashMap::from([(Exchange::Nse, 35_000_u64), (Exchange::Bse, 800_000_u64)]);
        for (index, underlying) in self.underlyings.iter().enumerate() {
            for &expiry in &underlying.expiries {
                let lot_size = match underlying.lot_change {
                    Some((from, lot)) if expiry >= from => lot,
                    _ => underlying.lot_size,
                };
                for strike in strikes(underlying) {
                    for is_call in [true, false] {
                        let id = next_id.entry(underlying.exchange).or_default();
                        *id += 1;
                        contracts.push(Contract {
                            segment: underlying.exchange.fo().1,
                            id: *id,
                            underlying: index,
                            expiry,
                            strike,
                            is_call,
                            lot_size,
                            freeze_quantity: underlying.freeze_quantity,
                        });
                    }
                }
            }
        }
        contracts
    }

    /// The instrument list text of the segments named, as the master call answers it.
    pub fn master_text(&self, segments: &[&str]) -> String {
        let mut rows = Vec::new();
        for underlying in &self.underlyings {
            if let Spot::Stock { id, long_id } = underlying.spot {
                rows.push(cash_row(underlying, id, long_id));
            }
            rows.push(future_row(underlying, self.trading_day));
        }
        rows.extend(
            self.contracts().iter().map(|contract| option_row(&self.underlyings[contract.underlying], contract)),
        );
        rows.retain(|row| segments.iter().any(|segment| row.split('|').next() == Some(segment)));
        rows.extend(self.extra_rows.iter().cloned());
        rows.join("\n")
    }

    /// An exchange's index list entries, such as "NIFTY 50_26000".
    pub fn index_list(&self, exchange: Exchange) -> Vec<String> {
        let mut list: Vec<String> = match exchange {
            Exchange::Nse => vec!["INDIA VIX_26002".to_owned(), "NIFTY IT_26003".to_owned()],
            Exchange::Bse => vec!["BANKEX_26118".to_owned()],
        };
        for underlying in self.underlyings.iter().filter(|u| u.exchange == exchange) {
            if let Spot::Index { name, id } = &underlying.spot {
                list.insert(0, format!("{name}_{id}"));
            }
        }
        list
    }

    /// Adds a contract that expired the day before the trading day, as in yesterday's list (rule L3).
    pub fn with_expired_contract(mut self) -> Self {
        let yesterday = self.trading_day.yesterday().unwrap_or(self.trading_day);
        if let Some(nifty) = self.underlying_mut("NIFTY") {
            nifty.expiries.insert(0, yesterday);
        }
        self
    }
}

/// The opening premium of a contract at `spot_paise`, in paise: what it is worth now plus time value that shrinks
/// away from the money, on the 0.05 tick. A call and a put of one strike differ by spot minus strike.
pub fn premium_paise(contract: &Contract, spot_paise: i64, trading_day: Date) -> i64 {
    let strike_paise = contract.strike * 100;
    let intrinsic = if contract.is_call { spot_paise - strike_paise } else { strike_paise - spot_paise }.max(0);
    let days = (contract.expiry - trading_day).get_days().max(0) + 1;
    let at_the_money = spot_paise / 250 * i64::from(isqrt(days));
    let distance = (spot_paise - strike_paise).abs();
    let time_value = (at_the_money - distance / 3).max(500);
    (intrinsic + time_value) / 5 * 5
}

fn isqrt(n: i32) -> i32 {
    let mut root = 0;
    while (root + 1) * (root + 1) <= n {
        root += 1;
    }
    root
}

fn strikes(underlying: &Underlying) -> Vec<i64> {
    let spot = underlying.spot_paise / 100;
    let gap = underlying.strike_gap.max(1);
    let low = (spot - spot * underlying.strike_range_percent / 100) / gap * gap;
    let high = (spot + spot * underlying.strike_range_percent / 100) / gap * gap;
    (0..).map(|step| low + step * gap).take_while(|strike| *strike <= high).collect()
}

fn option_row(underlying: &Underlying, contract: &Contract) -> String {
    let (segment, _) = underlying.exchange.fo();
    let name = &underlying.name;
    let kind = if contract.is_call { "CE" } else { "PE" };
    let option_type = if contract.is_call { 3 } else { 4 };
    let expiry = contract.expiry;
    let symbol =
        format!("{name}{}{:02}{:02}{}{kind}", expiry.year() % 100, expiry.month(), expiry.day(), contract.strike);
    let (series, underlying_id, index_name) = match &underlying.spot {
        Spot::Index { name, .. } => ("OPTIDX", -1, name.as_str()),
        Spot::Stock { long_id, .. } => ("OPTSTK", *long_id, ""),
    };
    let display = format!("{name} {} {kind} {}", expiry.strftime("%d%b%Y").to_string().to_uppercase(), contract.strike);
    format!(
        "{segment}|{id}|2|{name}|{symbol}|{series}|{name}-{series}|{long}|{band_high}|0.05|{freeze}|0.05|{lot}|1|\
         {underlying_id}|{index_name}|{expiry}T14:30:00|{strike}|{option_type}|{display}|1|1|{symbol}",
        id = contract.id,
        long = 2_600_000_000_000_u64 + contract.id,
        band_high = contract.strike / 5,
        freeze = contract.freeze_quantity,
        lot = contract.lot_size,
        strike = contract.strike,
    )
}

fn future_row(underlying: &Underlying, trading_day: Date) -> String {
    let (segment, _) = underlying.exchange.fo();
    let name = &underlying.name;
    let expiry = underlying.expiries.iter().copied().find(|e| *e >= trading_day).unwrap_or(trading_day);
    format!(
        "{segment}|9{id}|1|{name}|{name}FUT|FUTIDX|{name}-FUTIDX|2700000000001|0|0|{freeze}|0.1|{lot}|1|-1|{name}|\
         {expiry}T14:30:00|{name} FUT|1|1|{name}FUT",
        id = underlying.spot_paise % 1000,
        freeze = underlying.freeze_quantity,
        lot = underlying.lot_size,
    )
}

fn cash_row(underlying: &Underlying, id: u64, long_id: i64) -> String {
    let (segment, _) = underlying.exchange.cash();
    let name = &underlying.name;
    let band_high = underlying.spot_paise * 11 / 1000;
    let band_low = underlying.spot_paise * 9 / 1000;
    format!(
        "{segment}|{id}|8|{name}|{name}-EQ|EQ|{name}-EQ|{long_id}|{band_high}|{band_low}|100000|0.1|1|1|{name}|\
         INE000000000|1|1|{name} PRETEND LTD-EQ|0|-1|-1"
    )
}

/// `count` weekly expiries on `weekday`, from the first one on or after `from`, moved before any holiday.
fn weekly(from: Date, weekday: Weekday, count: usize) -> Vec<Date> {
    let first = from.nth_weekday(0, weekday).ok().filter(|d| *d >= from).unwrap_or(from);
    let first = if first.weekday() == weekday { first } else { from.nth_weekday(1, weekday).unwrap_or(from) };
    (0..count)
        .filter_map(|week| first.checked_add(jiff::Span::new().weeks(i64::try_from(week).unwrap_or(0))).ok())
        .map(before_holidays)
        .filter(|d| *d >= from)
        .collect()
}

/// `count` monthly expiries: the last `weekday` of each month from `from`'s month on, moved before any holiday.
fn monthly(from: Date, weekday: Weekday, count: usize) -> Vec<Date> {
    let mut expiries = Vec::new();
    let mut month = from.first_of_month();
    while expiries.len() < count {
        let expiry = before_holidays(month.last_of_month().nth_weekday(-1, weekday).unwrap_or(month));
        if expiry >= from {
            expiries.push(expiry);
        }
        month = month.checked_add(jiff::Span::new().months(1)).unwrap_or(month);
    }
    expiries
}

fn before_holidays(mut day: Date) -> Date {
    let holidays: Vec<Date> = HOLIDAYS.iter().map(|&(y, m, d)| date(y, m, d)).collect();
    while holidays.contains(&day) || matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday) {
        day = day.yesterday().unwrap_or(day);
    }
    day
}

fn merged(mut a: Vec<Date>, b: Vec<Date>) -> Vec<Date> {
    a.extend(b);
    a.sort();
    a.dedup();
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_times_count_from_1980_on_nse_and_from_1970_on_bse_in_ist() {
        let at: Timestamp = "2026-01-21T09:57:49Z".parse().unwrap();
        let nse = xts_seconds(Exchange::Nse, at);
        assert_eq!(nse, 1_453_476_469, "the documents' subscription answer: 21 Jan 2026 15:27:49 IST");
        assert_eq!(
            xts_seconds(Exchange::Bse, at) - nse,
            315_532_800,
            "exactly ten years, as the owner's screen showed"
        );
    }

    #[test]
    fn the_standard_list_has_weekly_and_monthly_expiries_moved_before_holidays() {
        let dataset = Dataset::standard(date(2026, 12, 14));
        let nifty = &dataset.underlyings[0].expiries;
        assert_eq!(
            nifty,
            &[
                date(2026, 12, 15),
                date(2026, 12, 22),
                date(2026, 12, 29),
                date(2027, 1, 5),
                date(2027, 1, 25),
                date(2027, 2, 23)
            ]
        );
        let sensex = &dataset.underlyings[1].expiries;
        assert_eq!(sensex[0], date(2026, 12, 17));
        assert_eq!(dataset.underlyings[2].expiries, [date(2026, 12, 29), date(2027, 1, 25), date(2027, 2, 23)]);
    }

    #[test]
    fn strikes_cover_the_range_around_the_opening_spot() {
        let dataset = Dataset::standard(date(2026, 12, 14));
        let nifty = strikes(&dataset.underlyings[0]);
        assert_eq!((nifty[0], *nifty.last().unwrap()), (21800, 26650));
        assert!(nifty.windows(2).all(|pair| pair[1] - pair[0] == 50));
    }

    #[test]
    fn call_minus_put_is_spot_minus_strike() {
        let dataset = Dataset::standard(date(2026, 12, 14));
        let contracts = dataset.contracts();
        let at = |strike, is_call| {
            let contract =
                contracts.iter().find(|c| c.underlying == 0 && c.strike == strike && c.is_call == is_call).unwrap();
            premium_paise(contract, 2_423_865, dataset.trading_day)
        };
        assert_eq!(at(24250, true) - at(24250, false), -1_135, "24238.65 - 24250 = -11.35");
        assert!(at(24250, true) > 0 && at(26000, true) >= 500);
    }

    #[test]
    fn the_master_text_holds_only_the_segments_asked_for() {
        let dataset = Dataset::standard(date(2026, 12, 14));
        let fo = dataset.master_text(&["NSEFO"]);
        assert!(fo.lines().all(|line| line.starts_with("NSEFO|")));
        let first_option = fo.lines().find(|line| line.split('|').nth(2) == Some("2")).unwrap();
        assert_eq!(first_option.split('|').count(), 23);
        let cash = dataset.master_text(&["NSECM"]);
        assert_eq!(cash.lines().next().unwrap().split('|').count(), 22);
        assert!(dataset.index_list(Exchange::Nse).contains(&"NIFTY 50_26000".to_owned()));
        assert_eq!(dataset.index_list(Exchange::Bse)[0], "SENSEX_26065");
    }
}
