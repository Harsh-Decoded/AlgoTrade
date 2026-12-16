//! The day's instrument list (brief ALG-5 rules L1-L8, I1, P4 and P5; decision 0027).
//!
//! Every trading morning the broker's list gives each instrument's option contracts: lot size, freeze quantity,
//! strikes and expiry dates (plan p.16 and p.18, safety rule 12). Nothing here is typed in by hand. The Market Data
//! adapter reads the broker's rows into a [`ListInput`]; from there this module builds the list, checks each
//! instrument, works out which prices stream and how many subscriptions they take, and what changed since the last
//! list.

use std::fmt;

use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::orders::{ContractSize, OptionType};

mod changes;
mod contracts;
mod list;
mod window;

pub use changes::{ExpirySummary, InstrumentSummary, ListChange, changes, summarize};
pub use contracts::{ContractIndex, ContractName};
pub use list::{
    ExpiryKind, ExpiryRole, ExpirySeries, Instrument, InstrumentList, InstrumentProblem, ListInput, ListRejected,
    ListedOption, StrikePair, TodaysExpiries, build_list, check_instrument, expiry_kinds,
};
pub use window::{
    EXTRA_STRIKES_EACH_SIDE, PickCheck, PickedStream, SUBSCRIPTIONS_PER_RUN, SubscriptionBudget, SubscriptionNeed,
    stream_strikes, strike_window, subscription_need, window_needs_move,
};

/// The exchanges whose F&O segments v1 trades (decision 0001). Their cash segments give the spot prices (rule L2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Exchange {
    Nse,
    Bse,
}

impl Exchange {
    /// The name stored and shown on screen: "NSE" or "BSE".
    pub const fn as_str(self) -> &'static str {
        match self {
            Exchange::Nse => "NSE",
            Exchange::Bse => "BSE",
        }
    }

    /// Reads the stored name back: "NSE" or "BSE".
    pub fn parse(text: &str) -> Option<Self> {
        [Exchange::Nse, Exchange::Bse].into_iter().find(|exchange| exchange.as_str() == text)
    }
}

impl fmt::Display for Exchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An instrument with options, named as the list names it: NIFTY on NSE, SENSEX on BSE, RELIANCE on NSE.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstrumentKey {
    pub exchange: Exchange,
    pub name: String,
}

impl InstrumentKey {
    pub fn new(exchange: Exchange, name: impl Into<String>) -> Self {
        Self { exchange, name: name.into() }
    }
}

impl fmt::Display for InstrumentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.exchange)
    }
}

/// Whether an instrument is an index or a stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnderlyingKind {
    Index,
    Stock,
}

impl UnderlyingKind {
    /// The stable name stored with the day's summary.
    pub const fn as_str(self) -> &'static str {
        match self {
            UnderlyingKind::Index => "index",
            UnderlyingKind::Stock => "stock",
        }
    }
}

/// Where an instrument's spot price comes from (rule P1): an index's own value from the exchange's index list, or a
/// stock's price in the exchange's cash segment.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpotSource {
    /// The exchange whose cash segment publishes it.
    pub exchange: Exchange,
    /// The Market Data provider's id of the index or stock, used to subscribe to its price.
    pub instrument_id: u64,
    /// As the provider names it, such as "NIFTY 50" or "RELIANCE".
    pub name: String,
}

/// One option contract as the day's list gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionContract {
    /// The Market Data provider's id of the contract, used to subscribe to its prices.
    pub instrument_id: u64,
    /// The exchange's trading symbol, such as "NIFTY2621725700PE".
    pub symbol: String,
    pub expiry: Date,
    pub strike: Decimal,
    pub option: OptionType,
    /// Lot size and freeze quantity, read per contract (rule L4).
    pub size: ContractSize,
    pub tick_size: Decimal,
}

/// A count of rows or contracts as stored: counts never come near `u32::MAX`, so a larger one is capped there.
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Test data shared by this module's tests: NIFTY and SENSEX as the brief's examples give them.
#[cfg(test)]
pub(crate) mod samples {
    use jiff::civil::{Date, date};
    use rust_decimal::Decimal;

    use super::*;

    pub fn nifty() -> InstrumentKey {
        InstrumentKey::new(Exchange::Nse, "NIFTY")
    }

    pub fn sensex() -> InstrumentKey {
        InstrumentKey::new(Exchange::Bse, "SENSEX")
    }

    pub fn nifty_spot() -> SpotSource {
        SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() }
    }

    pub fn sensex_spot() -> SpotSource {
        SpotSource { exchange: Exchange::Bse, instrument_id: 26065, name: "SENSEX".to_owned() }
    }

    /// NIFTY's contract numbers in the XTS documents' example row: lot size 65, freeze quantity 1,801.
    pub const NIFTY_SIZE: ContractSize = ContractSize { lot_size: 65, freeze_quantity: 1801 };

    pub const SENSEX_SIZE: ContractSize = ContractSize { lot_size: 20, freeze_quantity: 1001 };

    /// The call and the put at every strike from `low` to `high`, `gap` apart, for one expiry.
    pub fn options(
        instrument: &InstrumentKey,
        spot: &SpotSource,
        expiry: Date,
        (low, high, gap): (i64, i64, i64),
        size: ContractSize,
    ) -> Vec<ListedOption> {
        let mut rows = Vec::new();
        let mut strike = low;
        while strike <= high {
            for option in [OptionType::Call, OptionType::Put] {
                rows.push(option_row(instrument, spot, expiry, Decimal::from(strike), option, size));
            }
            strike += gap;
        }
        rows
    }

    pub fn option_row(
        instrument: &InstrumentKey,
        spot: &SpotSource,
        expiry: Date,
        strike: Decimal,
        option: OptionType,
        size: ContractSize,
    ) -> ListedOption {
        let id_base = u64::try_from(i32::from(expiry.month()) * 100 + i32::from(expiry.day())).unwrap() * 1_000_000;
        let strike_id = u64::try_from(strike.trunc().mantissa()).unwrap();
        let contract = OptionContract {
            instrument_id: id_base + strike_id * 2 + u64::from(option == OptionType::Put),
            symbol: format!("{}{expiry}{strike}{}", instrument.name, option.as_str()),
            expiry,
            strike,
            option,
            size,
            tick_size: Decimal::new(5, 2),
        };
        ListedOption { instrument: instrument.clone(), kind: UnderlyingKind::Index, spot: Some(spot.clone()), contract }
    }

    /// NIFTY on Mon 14 Dec 2026 (the screen previews' day): weekly expiries on Tuesdays, the monthly on 29 Dec, strikes
    /// 50 apart from 20,000 to 28,000.
    pub fn nifty_rows() -> Vec<ListedOption> {
        let mut rows = Vec::new();
        for expiry in [date(2026, 12, 15), date(2026, 12, 22), date(2026, 12, 29), date(2027, 1, 5)] {
            rows.extend(options(&nifty(), &nifty_spot(), expiry, (20_000, 28_000, 50), NIFTY_SIZE));
        }
        rows
    }

    /// SENSEX on Mon 14 Dec 2026: weekly expiries on Thursdays, strikes 100 apart from 70,000 to 90,000.
    pub fn sensex_rows() -> Vec<ListedOption> {
        let mut rows = Vec::new();
        for expiry in [date(2026, 12, 17), date(2026, 12, 24), date(2026, 12, 31)] {
            rows.extend(options(&sensex(), &sensex_spot(), expiry, (70_000, 90_000, 100), SENSEX_SIZE));
        }
        rows
    }
}
