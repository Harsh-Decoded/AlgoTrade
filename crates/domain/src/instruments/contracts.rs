//! Naming the contracts of the broker's order book and positions (brief ALG-6 rule C3). The broker names a contract
//! by its exchange segment and instrument id; the day's list says which option that is, such as NIFTY 22 Dec 2026
//! 24300 PE, and its lot size, so a quantity can be shown in lots too (addendum F.5).

use std::collections::HashMap;

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::{Exchange, InstrumentKey, InstrumentList, StrikePair};
use crate::orders::OptionType;

/// One option contract of the day's list, as the screens name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractName {
    pub instrument: InstrumentKey,
    pub expiry: Date,
    pub strike: Decimal,
    pub option: OptionType,
    /// Units in one lot of this contract (rule L4 reads it per contract).
    pub lot_size: u32,
}

/// The day's option contracts by exchange and instrument id. The ids are the broker's exchange instrument ids, the
/// same in the Market Data and Interactive APIs; an exchange's F&O segment never lists one id twice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractIndex {
    contracts: HashMap<(Exchange, u64), ContractName>,
}

impl ContractIndex {
    pub fn new(list: &InstrumentList) -> Self {
        let mut contracts = HashMap::new();
        for instrument in list.instruments.values() {
            for series in instrument.expiries.values() {
                for contract in series.strikes.values().flat_map(StrikePair::options) {
                    let name = ContractName {
                        instrument: instrument.key.clone(),
                        expiry: contract.expiry,
                        strike: contract.strike,
                        option: contract.option,
                        lot_size: contract.size.lot_size,
                    };
                    contracts.insert((instrument.key.exchange, contract.instrument_id), name);
                }
            }
        }
        Self { contracts }
    }

    /// The contract with this id in `exchange`'s F&O segment, if the day's list holds it.
    pub fn get(&self, exchange: Exchange, instrument_id: u64) -> Option<&ContractName> {
        self.contracts.get(&(exchange, instrument_id))
    }

    pub fn len(&self) -> usize {
        self.contracts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.contracts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::super::samples::{
        NIFTY_SIZE, SENSEX_SIZE, nifty, nifty_rows, nifty_spot, option_row, sensex, sensex_rows, sensex_spot,
    };
    use super::super::{ListInput, build_list};
    use super::*;

    fn list() -> InstrumentList {
        let mut options = nifty_rows();
        options.extend(sensex_rows());
        build_list(date(2026, 12, 14), ListInput { options, ..ListInput::default() }).unwrap()
    }

    #[test]
    fn c3_names_a_broker_contract_from_the_days_list() {
        let list = list();
        let index = ContractIndex::new(&list);
        assert_eq!(index.len(), usize::try_from(list.contracts()).unwrap());
        let put = option_row(&nifty(), &nifty_spot(), date(2026, 12, 22), dec!(24300), OptionType::Put, NIFTY_SIZE);
        let name = index.get(Exchange::Nse, put.contract.instrument_id).unwrap();
        assert_eq!(name.instrument, nifty());
        assert_eq!((name.expiry, name.strike, name.option), (date(2026, 12, 22), dec!(24300), OptionType::Put));
        assert_eq!(name.lot_size, 65);
    }

    #[test]
    fn c3_a_contract_is_looked_up_in_its_own_exchange() {
        let index = ContractIndex::new(&list());
        let call =
            option_row(&sensex(), &sensex_spot(), date(2026, 12, 17), dec!(80000), OptionType::Call, SENSEX_SIZE);
        let id = call.contract.instrument_id;
        let name = index.get(Exchange::Bse, id).unwrap();
        assert_eq!((name.instrument.clone(), name.lot_size), (sensex(), 20));
        assert!(index.get(Exchange::Nse, id).is_none(), "NSE lists no contract with that id");
        assert!(index.get(Exchange::Bse, 1).is_none(), "an id the list does not hold");
    }
}
