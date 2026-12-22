//! XTS Market Data API v2.0 (Symphony Fintech; the owner's RISHI-STE/XTS-API-Docs, notes in docs/xts/): REST for the
//! login, the daily instrument list, quotes and subscriptions, and Socket.IO for the price stream (brief ALG-5 rules
//! K3, K6, L1-L3, P1 and P5). What the documents leave unclear is marked UNVERIFIED and is checked against a short
//! recording made on the owner's PC.
//!
//! The JSON server (/apimarketdata), not the binary one (/apibinarymarketdata): on the owner's broker the binary server
//! sends prices only as binary packets, which AlgoTrade does not read, and the JSON server sends them as
//! `1501-json-full` (the owner's probe of 2026-12-22, decision 0043).

use serde::Serialize;

use domain::instruments::Exchange;

pub mod book;
pub mod interactive;
pub mod margin;
pub mod master;
pub mod orders;
pub mod quotes;
pub mod rest;
pub mod socket;

/// The API's path on the server: XTS's JSON Market Data server (decision 0043).
pub const API_PATH: &str = "/apimarketdata";

/// The exchange segments AlgoTrade reads, as XTS numbers and names them (its ClientConfig answer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Segment {
    /// NSE cash segment: index values and stock prices (spot).
    NseCash,
    /// NSE F&O.
    NseFo,
    /// BSE cash segment.
    BseCash,
    /// BSE F&O.
    BseFo,
}

impl Segment {
    pub const ALL: [Segment; 4] = [Segment::NseFo, Segment::BseFo, Segment::NseCash, Segment::BseCash];

    pub const fn code(self) -> u16 {
        match self {
            Segment::NseCash => 1,
            Segment::NseFo => 2,
            Segment::BseCash => 11,
            Segment::BseFo => 12,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Segment::NseCash => "NSECM",
            Segment::NseFo => "NSEFO",
            Segment::BseCash => "BSECM",
            Segment::BseFo => "BSEFO",
        }
    }

    pub fn from_code(code: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|segment| segment.code() == code)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|segment| segment.name() == name)
    }

    pub const fn exchange(self) -> Exchange {
        match self {
            Segment::NseCash | Segment::NseFo => Exchange::Nse,
            Segment::BseCash | Segment::BseFo => Exchange::Bse,
        }
    }

    /// The cash segment of `exchange`, where its spot prices come from (rule P1).
    pub const fn cash(exchange: Exchange) -> Self {
        match exchange {
            Exchange::Nse => Segment::NseCash,
            Exchange::Bse => Segment::BseCash,
        }
    }

    /// The F&O segment of `exchange`.
    pub const fn fo(exchange: Exchange) -> Self {
        match exchange {
            Exchange::Nse => Segment::NseFo,
            Exchange::Bse => Segment::BseFo,
        }
    }
}

/// One instrument as XTS addresses it for quotes and subscriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct InstrumentRef {
    pub segment: Segment,
    pub instrument_id: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_have_the_numbers_and_names_of_the_xts_documents() {
        let table: Vec<_> = Segment::ALL.iter().map(|s| (s.name(), s.code())).collect();
        assert_eq!(table, [("NSEFO", 2), ("BSEFO", 12), ("NSECM", 1), ("BSECM", 11)]);
        assert_eq!(Segment::from_code(11), Some(Segment::BseCash));
        assert_eq!(Segment::from_name("NSEFO"), Some(Segment::NseFo));
        assert_eq!(Segment::from_name("NSECD"), None, "currency is not read (decision 0001)");
        assert_eq!(Segment::cash(Exchange::Bse), Segment::BseCash);
        assert_eq!(Segment::fo(Exchange::Nse).exchange(), Exchange::Nse);
    }
}
