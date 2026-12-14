//! The order plan of a synthetic future (plan p.14-16 "How a trade is placed" and "When and in what order orders go
//! out", safety rules 2, 5, 7 and 11; addendum C.7; brief ALG-4 D1-D6, decision 0026).
//!
//! Which legs, in which order, split into which child orders. Order type, timing, retries and the fill check need the
//! broker's order rules and come with the order placement brief.

use crate::side::Direction;

/// The two option types a synthetic future is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionType {
    /// CE: gains when the price rises.
    Call,
    /// PE: gains when the price falls.
    Put,
}

impl OptionType {
    /// The exchange's name: "CE" or "PE".
    pub const fn as_str(self) -> &'static str {
        match self {
            OptionType::Call => "CE",
            OptionType::Put => "PE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderSide {
    Buy,
    Sell,
}

impl OrderSide {
    pub const fn as_str(self) -> &'static str {
        match self {
            OrderSide::Buy => "buy",
            OrderSide::Sell => "sell",
        }
    }
}

/// One order of a synthetic future: which option, bought or sold. Both legs share the strike, expiry and quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Leg {
    pub option: OptionType,
    pub side: OrderSide,
}

/// The legs that open a `direction` position, the Buy order first (rules D1, D2): Long = Buy CE, then Sell PE;
/// Short = Buy PE, then Sell CE. A bought option needs less margin and lowers the margin of the sold one.
pub const fn legs_to_open(direction: Direction) -> [Leg; 2] {
    match direction {
        Direction::Long => [
            Leg { option: OptionType::Call, side: OrderSide::Buy },
            Leg { option: OptionType::Put, side: OrderSide::Sell },
        ],
        Direction::Short => [
            Leg { option: OptionType::Put, side: OrderSide::Buy },
            Leg { option: OptionType::Call, side: OrderSide::Sell },
        ],
    }
}

/// The legs that square off a held `direction` position, the Buy order first here too (rule D3, decision 0026): buy
/// back the sold option, then sell the bought one, so a sold option is never left on its own.
pub const fn legs_to_close(direction: Direction) -> [Leg; 2] {
    match direction {
        Direction::Long => [
            Leg { option: OptionType::Put, side: OrderSide::Buy },
            Leg { option: OptionType::Call, side: OrderSide::Sell },
        ],
        Direction::Short => [
            Leg { option: OptionType::Call, side: OrderSide::Buy },
            Leg { option: OptionType::Put, side: OrderSide::Sell },
        ],
    }
}

/// The bought leg of a `direction` entry: the one left alone when the sell leg fails, and squared off then (A7).
pub const fn bought_leg(direction: Direction) -> Leg {
    legs_to_open(direction)[0]
}

/// The day's numbers of one contract from the broker's instrument list (safety rule 12): nothing is typed by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractSize {
    /// Units in one lot.
    pub lot_size: u32,
    /// The instrument list's freeze quantity, in units.
    pub freeze_quantity: u32,
}

/// Why a quantity cannot be planned. The run then trades nothing new and alerts (addendum C.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum QuantityError {
    #[error("the quantity is zero lots")]
    NoLots,
    #[error("the instrument list gives a lot size of zero")]
    LotSizeZero,
    #[error("the freeze quantity is below one lot, so no order can be placed")]
    FreezeBelowOneLot,
    #[error("the quantity is too large to count in units")]
    TooLarge,
}

impl QuantityError {
    /// The stable reason code stored with the order intent.
    pub const fn as_str(self) -> &'static str {
        match self {
            QuantityError::NoLots => "no_lots",
            QuantityError::LotSizeZero => "lot_size_zero",
            QuantityError::FreezeBelowOneLot => "freeze_below_one_lot",
            QuantityError::TooLarge => "quantity_too_large",
        }
    }
}

impl ContractSize {
    /// The largest child order in whole lots: below the freeze quantity (plan p.15 "split into several orders below
    /// the exchange's freeze quantity"), so at most the freeze quantity minus 1 unit (decision 0026). NIFTY: freeze
    /// quantity 1,801 and lot 65 give 1,800 units, so 27 lots (1,755 units).
    pub fn largest_child_lots(&self) -> Result<u32, QuantityError> {
        if self.lot_size == 0 {
            return Err(QuantityError::LotSizeZero);
        }
        match self.freeze_quantity.saturating_sub(1) / self.lot_size {
            0 => Err(QuantityError::FreezeBelowOneLot),
            lots => Ok(lots),
        }
    }

    /// Units in `lots` lots (rule D6).
    pub fn units(&self, lots: u32) -> Result<u32, QuantityError> {
        lots.checked_mul(self.lot_size).ok_or(QuantityError::TooLarge)
    }
}

/// Splits `lots` into child orders of at most `largest` lots: full-size children first, then the rest (decision
/// 0026, PICK 3). 77 lots with 27 at most: 27, 27, 23.
pub fn split_lots(lots: u32, largest: u32) -> Vec<u32> {
    if largest == 0 {
        return Vec::new();
    }
    let mut children = vec![largest; usize::try_from(lots / largest).unwrap_or(usize::MAX)];
    if !lots.is_multiple_of(largest) {
        children.push(lots % largest);
    }
    children
}

/// One order to send: a part of one leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildOrder {
    pub leg: Leg,
    /// 1, 2, 3 ... within its leg; sent with the order so each part can be traced (addendum D.1).
    pub number: u32,
    pub lots: u32,
    pub units: u32,
}

/// The orders for two legs of `lots` lots each: every child of the first leg, then every child of the second (rule
/// D5: the whole Buy leg goes before the Sell leg). Pass [`legs_to_open`] or [`legs_to_close`].
pub fn plan_orders(legs: [Leg; 2], lots: u32, contract: ContractSize) -> Result<Vec<ChildOrder>, QuantityError> {
    if lots == 0 {
        return Err(QuantityError::NoLots);
    }
    let largest = contract.largest_child_lots()?;
    contract.units(lots)?;
    let children = split_lots(lots, largest);
    let mut orders = Vec::with_capacity(children.len() * 2);
    for leg in legs {
        for (number, child_lots) in (1..).zip(&children) {
            orders.push(ChildOrder { leg, number, lots: *child_lots, units: contract.units(*child_lots)? });
        }
    }
    Ok(orders)
}

/// The quantity of a roll: the same number of lots in the next expiry (decision 0026). When the next expiry's lot
/// size differs, the units change and the run alerts the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RollQuantity {
    pub lots: u32,
    pub units_before: u32,
    pub units_after: u32,
}

impl RollQuantity {
    pub fn new(lots: u32, expiring: ContractSize, next: ContractSize) -> Result<Self, QuantityError> {
        Ok(Self { lots, units_before: expiring.units(lots)?, units_after: next.units(lots)? })
    }

    /// Whether the units change, which the owner is alerted about.
    pub fn units_change(&self) -> bool {
        self.units_before != self.units_after
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const NIFTY: ContractSize = ContractSize { lot_size: 65, freeze_quantity: 1801 };

    #[test]
    fn a_long_buys_the_call_first_then_sells_the_put() {
        let [first, second] = legs_to_open(Direction::Long);
        assert_eq!((first.option, first.side), (OptionType::Call, OrderSide::Buy));
        assert_eq!((second.option, second.side), (OptionType::Put, OrderSide::Sell));
    }

    #[test]
    fn a_short_buys_the_put_first_then_sells_the_call() {
        let [first, second] = legs_to_open(Direction::Short);
        assert_eq!((first.option, first.side), (OptionType::Put, OrderSide::Buy));
        assert_eq!((second.option, second.side), (OptionType::Call, OrderSide::Sell));
    }

    #[test]
    fn squaring_off_buys_back_the_sold_option_first() {
        let [first, second] = legs_to_close(Direction::Long);
        assert_eq!((first.option, first.side), (OptionType::Put, OrderSide::Buy), "buy back the sold put");
        assert_eq!((second.option, second.side), (OptionType::Call, OrderSide::Sell), "then sell the bought call");
        let [first, second] = legs_to_close(Direction::Short);
        assert_eq!((first.option, first.side), (OptionType::Call, OrderSide::Buy));
        assert_eq!((second.option, second.side), (OptionType::Put, OrderSide::Sell));
    }

    #[test]
    fn closing_undoes_each_opening_order() {
        for direction in [Direction::Long, Direction::Short] {
            let opened = legs_to_open(direction);
            for closing in legs_to_close(direction) {
                let undone = opened.iter().find(|leg| leg.option == closing.option).unwrap();
                assert_ne!(undone.side, closing.side, "{direction}: {:?}", closing.option);
            }
        }
    }

    #[test]
    fn the_largest_child_is_below_the_freeze_quantity_in_whole_lots() {
        assert_eq!(NIFTY.largest_child_lots(), Ok(27), "1,800 units at most: 27 lots = 1,755");
        let exact = ContractSize { lot_size: 75, freeze_quantity: 1800 };
        assert_eq!(exact.largest_child_lots(), Ok(23), "1,799 units at most: never the freeze quantity itself");
        let tiny = ContractSize { lot_size: 65, freeze_quantity: 65 };
        assert_eq!(tiny.largest_child_lots(), Err(QuantityError::FreezeBelowOneLot));
        let broken = ContractSize { lot_size: 0, freeze_quantity: 1801 };
        assert_eq!(broken.largest_child_lots(), Err(QuantityError::LotSizeZero));
    }

    #[test]
    fn plan_quantity_77_lots_of_65_is_sent_as_27_27_and_23_lots_per_leg() {
        let orders = plan_orders(legs_to_open(Direction::Long), 77, NIFTY).unwrap();
        let summary: Vec<_> = orders.iter().map(|o| (o.leg.option, o.leg.side, o.number, o.lots, o.units)).collect();
        assert_eq!(
            summary,
            [
                (OptionType::Call, OrderSide::Buy, 1, 27, 1755),
                (OptionType::Call, OrderSide::Buy, 2, 27, 1755),
                (OptionType::Call, OrderSide::Buy, 3, 23, 1495),
                (OptionType::Put, OrderSide::Sell, 1, 27, 1755),
                (OptionType::Put, OrderSide::Sell, 2, 27, 1755),
                (OptionType::Put, OrderSide::Sell, 3, 23, 1495),
            ]
        );
        assert_eq!(orders.iter().filter(|o| o.leg.side == OrderSide::Buy).map(|o| o.units).sum::<u32>(), 5005);
    }

    #[test]
    fn a_quantity_within_the_limit_is_one_order_per_leg() {
        let orders = plan_orders(legs_to_open(Direction::Short), 1, NIFTY).unwrap();
        assert_eq!(orders.len(), 2);
        assert_eq!((orders[0].lots, orders[0].units), (1, 65));
    }

    #[test]
    fn refuses_zero_lots_and_impossible_contract_numbers() {
        assert_eq!(plan_orders(legs_to_open(Direction::Long), 0, NIFTY), Err(QuantityError::NoLots));
        let tiny = ContractSize { lot_size: 65, freeze_quantity: 30 };
        assert_eq!(plan_orders(legs_to_open(Direction::Long), 1, tiny), Err(QuantityError::FreezeBelowOneLot));
        let huge = ContractSize { lot_size: 1_000_000, freeze_quantity: u32::MAX };
        assert_eq!(plan_orders(legs_to_open(Direction::Long), 5_000, huge), Err(QuantityError::TooLarge));
    }

    #[test]
    fn a_roll_keeps_the_lots_and_flags_a_change_of_units() {
        let same = RollQuantity::new(77, NIFTY, NIFTY).unwrap();
        assert!(!same.units_change());
        let changed = RollQuantity::new(77, ContractSize { lot_size: 75, freeze_quantity: 1801 }, NIFTY).unwrap();
        assert_eq!((changed.lots, changed.units_before, changed.units_after), (77, 5775, 5005));
        assert!(changed.units_change());
    }

    proptest! {
        /// A split always adds up to the whole quantity, in whole lots, with no child above the largest order and the
        /// full-size children first.
        #[test]
        fn a_split_adds_up_to_the_quantity_with_no_child_above_the_largest(
            lots in 1u32..5_000,
            lot_size in 1u32..2_000,
            freeze_quantity in 1u32..20_000,
        ) {
            let contract = ContractSize { lot_size, freeze_quantity };
            match plan_orders(legs_to_open(Direction::Long), lots, contract) {
                Ok(orders) => {
                    let largest = contract.largest_child_lots().unwrap();
                    for leg in legs_to_open(Direction::Long) {
                        let children: Vec<_> = orders.iter().filter(|o| o.leg == leg).collect();
                        prop_assert_eq!(children.iter().map(|o| o.lots).sum::<u32>(), lots);
                        prop_assert!(children.iter().all(|o| o.lots >= 1 && o.lots <= largest));
                        prop_assert!(children.iter().all(|o| o.units == o.lots * lot_size));
                        prop_assert!(children.iter().all(|o| o.units < freeze_quantity));
                        prop_assert!(children.windows(2).all(|pair| pair[0].lots >= pair[1].lots));
                    }
                    let first_sell = orders.iter().position(|o| o.leg.side == OrderSide::Sell).unwrap();
                    prop_assert!(orders[..first_sell].iter().all(|o| o.leg.side == OrderSide::Buy));
                    prop_assert!(orders[first_sell..].iter().all(|o| o.leg.side == OrderSide::Sell));
                }
                Err(error) => prop_assert!(matches!(
                    error,
                    QuantityError::FreezeBelowOneLot | QuantityError::TooLarge
                )),
            }
        }
    }
}
