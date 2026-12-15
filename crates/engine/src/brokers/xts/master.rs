//! Reading the XTS instrument list (rules L1, L2, L4 and L6): the master rows of NSE and BSE F&O and cash, and the
//! index lists, into the domain's list input. Option rows give each contract's lot size, freeze quantity, strike and
//! expiry; an index option's spot is the index of the same name in its exchange's index list, a stock option's spot
//! its cash-segment row. A row that cannot be read is skipped and counted against its instrument where the row still
//! names one (rule L7).

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::Segment;
use domain::instruments::{
    Exchange, InstrumentKey, ListInput, ListedOption, OptionContract, SpotSource, UnderlyingKind,
};
use domain::orders::{ContractSize, OptionType};

/// XTS instrument types (ClientConfig).
const OPTIONS: &str = "2";
const EQUITY: &str = "8";
/// XTS option types: 3 is a call (CE), 4 a put (PE).
const CALL: &str = "3";
const PUT: &str = "4";
/// An option row has 23 fields; an equity row has 22, of which the first 18 are read (the documents' header formats).
const OPTION_FIELDS: usize = 23;
const EQUITY_FIELDS: usize = 18;
/// An index option names no underlying instrument id.
const NO_UNDERLYING: i64 = -1;
/// The cash series whose price is a stock's spot.
const EQUITY_SERIES: &str = "EQ";

/// One index of an exchange's index list, such as "NIFTY 50_26000".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: String,
    pub instrument_id: u64,
}

/// Reads one index list entry: the name, then `_` and the instrument id.
pub fn read_index_entry(text: &str) -> Option<IndexEntry> {
    let (name, id) = text.trim().rsplit_once('_')?;
    let name = name.trim();
    let instrument_id = id.trim().parse().ok()?;
    (!name.is_empty()).then(|| IndexEntry { name: name.to_owned(), instrument_id })
}

/// The index lists of the two cash segments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexLists {
    pub nse: Vec<IndexEntry>,
    pub bse: Vec<IndexEntry>,
}

impl IndexLists {
    fn of(&self, exchange: Exchange) -> &[IndexEntry] {
        match exchange {
            Exchange::Nse => &self.nse,
            Exchange::Bse => &self.bse,
        }
    }

    /// The index named `name` on `exchange`, ignoring letter case and spacing ("Nifty 50" is "NIFTY 50").
    pub fn find(&self, exchange: Exchange, name: &str) -> Option<SpotSource> {
        let wanted = index_name_key(name);
        self.of(exchange).iter().find(|entry| index_name_key(&entry.name) == wanted).map(|entry| SpotSource {
            exchange,
            instrument_id: entry.instrument_id,
            name: entry.name.clone(),
        })
    }
}

fn index_name_key(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase()
}

/// A cash-segment equity row: a stock's spot.
#[derive(Debug, Clone)]
struct CashRow {
    exchange: Exchange,
    exchange_instrument_id: u64,
    /// XTS's long InstrumentID, which a stock option names as its underlying.
    instrument_id: i64,
    name: String,
    series: String,
}

/// An option row before its spot is found.
#[derive(Debug, Clone)]
struct OptionRow {
    instrument: InstrumentKey,
    underlying: Underlying,
    contract: OptionContract,
}

#[derive(Debug, Clone)]
enum Underlying {
    Index { name: String },
    Stock { instrument_id: i64 },
}

/// Why a row was skipped, kept short for the count's log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowProblem {
    Fields,
    Number,
    Expiry,
    OptionType,
    Scaled,
}

/// Reads the master text and the index lists into the list input (rules L1 and L2). Futures, spreads and segments
/// AlgoTrade does not read are passed over without counting.
pub fn read_master(master: &str, indices: &IndexLists) -> ListInput {
    let mut options = Vec::new();
    let mut cash = Vec::new();
    let mut input = ListInput::default();
    for line in master.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split('|').map(str::trim).collect();
        let Some(segment) = fields.first().and_then(|name| Segment::from_name(name)) else {
            continue;
        };
        match (segment, fields.get(2).copied()) {
            (Segment::NseFo | Segment::BseFo, Some(OPTIONS)) => match read_option(segment.exchange(), &fields) {
                Ok(row) => options.push(row),
                Err(_) => count_bad_row(&mut input, segment.exchange(), &fields),
            },
            (Segment::NseCash | Segment::BseCash, Some(EQUITY)) => {
                if let Some(row) = read_cash(segment.exchange(), &fields) {
                    cash.push(row);
                }
            }
            _ => {}
        }
    }
    let stocks = StockSpots::new(cash);
    input.options = options
        .into_iter()
        .map(|row| {
            let exchange = row.instrument.exchange;
            let (kind, spot) = match &row.underlying {
                Underlying::Index { name } => (UnderlyingKind::Index, indices.find(exchange, name)),
                Underlying::Stock { instrument_id } => {
                    (UnderlyingKind::Stock, stocks.find(exchange, *instrument_id, &row.instrument.name))
                }
            };
            ListedOption { instrument: row.instrument, kind, spot, contract: row.contract }
        })
        .collect();
    input
}

/// A bad option row counts against the instrument it names, or against none when not even the name can be read.
fn count_bad_row(input: &mut ListInput, exchange: Exchange, fields: &[&str]) {
    match fields.get(3).filter(|name| !name.is_empty()) {
        Some(name) => *input.bad_rows.entry(InstrumentKey::new(exchange, *name)).or_default() += 1,
        None => input.unattributed_bad_rows += 1,
    }
}

fn read_option(exchange: Exchange, fields: &[&str]) -> Result<OptionRow, RowProblem> {
    if fields.len() < OPTION_FIELDS || fields[3].is_empty() || fields[4].is_empty() {
        return Err(RowProblem::Fields);
    }
    let instrument_id: u64 = parse(fields[1])?;
    let freeze_quantity: u32 = parse(fields[10])?;
    let tick_size: Decimal = parse(fields[11])?;
    let lot_size: u32 = parse(fields[12])?;
    let multiplier: Decimal = parse(fields[13])?;
    let underlying_id: i64 = parse(fields[14])?;
    let strike: Decimal = parse(fields[17])?;
    let numerator: Decimal = parse(fields[20])?;
    let denominator: Decimal = parse(fields[21])?;
    // Prices scaled by a multiplier or a fraction would need converting before any rule could use them.
    if multiplier != Decimal::ONE || numerator != Decimal::ONE || denominator != Decimal::ONE {
        return Err(RowProblem::Scaled);
    }
    let option = match fields[18] {
        CALL => OptionType::Call,
        PUT => OptionType::Put,
        _ => return Err(RowProblem::OptionType),
    };
    // "2026-02-17T14:30:00": the date part is the expiry date (brief ALG-5, XTS choices).
    let expiry = fields[16].split('T').next().and_then(|day| day.parse::<Date>().ok()).ok_or(RowProblem::Expiry)?;
    let underlying = if underlying_id == NO_UNDERLYING {
        Underlying::Index { name: fields[15].to_owned() }
    } else {
        Underlying::Stock { instrument_id: underlying_id }
    };
    Ok(OptionRow {
        instrument: InstrumentKey::new(exchange, fields[3]),
        underlying,
        contract: OptionContract {
            instrument_id,
            symbol: fields[4].to_owned(),
            expiry,
            strike,
            option,
            size: ContractSize { lot_size, freeze_quantity },
            tick_size,
        },
    })
}

fn read_cash(exchange: Exchange, fields: &[&str]) -> Option<CashRow> {
    if fields.len() < EQUITY_FIELDS || fields[3].is_empty() {
        return None;
    }
    Some(CashRow {
        exchange,
        exchange_instrument_id: fields[1].parse().ok()?,
        instrument_id: fields[7].parse().ok()?,
        name: fields[3].to_owned(),
        series: fields[5].to_owned(),
    })
}

fn parse<T: FromStr>(text: &str) -> Result<T, RowProblem> {
    text.parse().map_err(|_| RowProblem::Number)
}

/// Stock spots: the cash row a stock option names by its long instrument id (UNVERIFIED), or else the cash row of the
/// same name in the EQ series on the same exchange.
struct StockSpots {
    by_id: HashMap<i64, CashRow>,
    by_name: BTreeMap<(Exchange, String), CashRow>,
}

impl StockSpots {
    fn new(rows: Vec<CashRow>) -> Self {
        let mut by_name = BTreeMap::new();
        for row in rows.iter().filter(|row| row.series == EQUITY_SERIES) {
            by_name.insert((row.exchange, row.name.clone()), row.clone());
        }
        Self { by_id: rows.into_iter().map(|row| (row.instrument_id, row)).collect(), by_name }
    }

    fn find(&self, exchange: Exchange, underlying_id: i64, name: &str) -> Option<SpotSource> {
        let row = self
            .by_id
            .get(&underlying_id)
            .filter(|row| row.exchange == exchange)
            .or_else(|| self.by_name.get(&(exchange, name.to_owned())))?;
        Some(SpotSource { exchange, instrument_id: row.exchange_instrument_id, name: row.name.clone() })
    }
}

#[cfg(test)]
mod tests {
    use domain::instruments::build_list;
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::*;

    /// The documents' option row (one line), and its futures and equity rows.
    const NIFTY_PUT: &str = "NSEFO|48225|2|NIFTY|NIFTY2621725700PE|OPTIDX|NIFTY-OPTIDX|2604800048225|588|114.5|1801|0.05|65|1|-1|Nifty 50|2026-02-17T14:30:00|25700|4|NIFTY 17FEB2026 PE 25700|1|1|NIFTY2621725700PE";
    const NIFTY_FUTURE: &str = "NSEFO|49229|1|NIFTY|NIFTY26JANFUT|FUTIDX|NIFTY-FUTIDX|2602700049229|28369.8|23211.8|1801|0.1|65|1|-1|Nifty 50|2026-01-27T14:30:00|NIFTY 27JAN2026|1|1|NIFTY26JANFUT";
    const RELIANCE_EQ: &str = "NSECM|2885|8|RELIANCE|RELIANCE-EQ|EQ|RELIANCE-EQ|1100100002885|1598|1307.6|67662|0.1|1|1|RELIANCE|INE002A01018|1|1|RELIANCE INDUSTRIES LTD-EQ|0|-1|-1";

    fn indices() -> IndexLists {
        let nse = ["NIFTY 50_26000", "NIFTY BANK_26001", "INDIA VIX_26002"];
        IndexLists { nse: nse.iter().filter_map(|e| read_index_entry(e)).collect(), bse: vec![] }
    }

    fn reliance_option(strike: &str, option_type: &str) -> String {
        format!(
            "NSEFO|1{strike}{option_type}|2|RELIANCE|RELIANCE26DEC{strike}CE|OPTSTK|RELIANCE-OPTSTK|2612900001|90|10|20001|0.05|500|1|1100100002885||2026-12-29T14:30:00|{strike}|{option_type}|RELIANCE 29DEC2026 CE {strike}|1|1|RELIANCE26DEC{strike}CE"
        )
    }

    #[test]
    fn l1_reads_the_documents_option_row() {
        let input = read_master(NIFTY_PUT, &indices());
        assert_eq!(input.options.len(), 1);
        let row = &input.options[0];
        assert_eq!(row.instrument, InstrumentKey::new(Exchange::Nse, "NIFTY"));
        assert_eq!(row.kind, UnderlyingKind::Index);
        assert_eq!(
            row.spot,
            Some(SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() })
        );
        let contract = &row.contract;
        assert_eq!(contract.instrument_id, 48225);
        assert_eq!(contract.symbol, "NIFTY2621725700PE");
        assert_eq!(contract.expiry, date(2026, 2, 17));
        assert_eq!(contract.strike, dec!(25700));
        assert_eq!(contract.option, OptionType::Put);
        assert_eq!(contract.size, ContractSize { lot_size: 65, freeze_quantity: 1801 });
        assert_eq!(contract.tick_size, dec!(0.05));
    }

    #[test]
    fn l2_futures_and_other_segments_are_passed_over() {
        let text = format!("{NIFTY_FUTURE}\nNSECD|1|2|USDINR|x\n\n{NIFTY_PUT}\r\n");
        let input = read_master(&text, &indices());
        assert_eq!(input.options.len(), 1);
        assert_eq!((input.bad_rows.len(), input.unattributed_bad_rows), (0, 0));
    }

    #[test]
    fn l2_a_stock_options_spot_is_its_cash_row() {
        let text = format!("{RELIANCE_EQ}\n{}\n{}", reliance_option("1400", "3"), reliance_option("1400", "4"));
        let input = read_master(&text, &indices());
        assert_eq!(input.options.len(), 2);
        assert_eq!(input.options[0].kind, UnderlyingKind::Stock);
        assert_eq!(
            input.options[0].spot,
            Some(SpotSource { exchange: Exchange::Nse, instrument_id: 2885, name: "RELIANCE".to_owned() })
        );
    }

    #[test]
    fn l2_a_stock_option_without_the_linked_id_finds_its_spot_by_name_in_the_eq_series() {
        let row = reliance_option("1400", "3").replace("|1100100002885|", "|999|");
        let input = read_master(&format!("{RELIANCE_EQ}\n{row}"), &indices());
        assert_eq!(input.options[0].spot.as_ref().map(|s| s.instrument_id), Some(2885));
    }

    #[test]
    fn l2_an_index_missing_from_the_index_list_leaves_the_option_without_a_spot() {
        let row = NIFTY_PUT.replace("Nifty 50", "Nifty Next 50");
        assert_eq!(read_master(&row, &indices()).options[0].spot, None);
    }

    #[test]
    fn l7_bad_rows_are_counted_against_the_instrument_they_name() {
        let bad_lot = NIFTY_PUT.replace("|0.05|65|1|", "|0.05|lot|1|");
        let bad_type = NIFTY_PUT.replace("|25700|4|", "|25700|7|");
        let scaled = NIFTY_PUT.replace("|NIFTY 17FEB2026 PE 25700|1|1|", "|NIFTY 17FEB2026 PE 25700|1|100|");
        let bad_date = NIFTY_PUT.replace("2026-02-17T14:30:00", "17FEB2026");
        let short = "NSEFO|48226|2|NIFTY|NIFTY2621725750PE";
        let nameless = "NSEFO|48227|2||x";
        let text = [bad_lot.as_str(), &bad_type, &scaled, &bad_date, short, nameless, NIFTY_PUT].join("\n");
        let input = read_master(&text, &indices());
        assert_eq!(input.options.len(), 1);
        assert_eq!(input.bad_rows, BTreeMap::from([(InstrumentKey::new(Exchange::Nse, "NIFTY"), 5)]));
        assert_eq!(input.unattributed_bad_rows, 1);
    }

    #[test]
    fn reads_index_list_entries() {
        assert_eq!(
            read_index_entry("NIFTY 50_26000"),
            Some(IndexEntry { name: "NIFTY 50".to_owned(), instrument_id: 26000 })
        );
        assert_eq!(read_index_entry("NIFTY GS 11 15YR_26006").unwrap().name, "NIFTY GS 11 15YR");
        assert_eq!(read_index_entry("NIFTY 50"), None);
        assert_eq!(read_index_entry("_26000"), None);
    }

    #[test]
    fn index_names_match_ignoring_case_and_spacing() {
        let found = indices().find(Exchange::Nse, " Nifty   Bank ").unwrap();
        assert_eq!((found.instrument_id, found.name.as_str()), (26001, "NIFTY BANK"));
        assert_eq!(indices().find(Exchange::Bse, "NIFTY 50"), None, "each exchange has its own list");
    }

    #[test]
    fn the_read_rows_build_the_days_list() {
        let list = build_list(date(2026, 2, 16), read_master(NIFTY_PUT, &indices())).unwrap();
        assert_eq!(list.contracts(), 1);
    }
}
