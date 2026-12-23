//! Paper trading (plan p.6 "in paper mode every step is the same, except that fills are virtual", p.22 "virtual money
//! balance and simulated fills"; brief ALG-8 C7, D8, E1 to E9; Q-16, decision 0031): the fill price, the paper
//! ledger's lines and money, the settlement at expiry, and the figures the screens show beside them.
//!
//! Profit/loss here is before charges, like the broker's MTM (answer Q-9).

use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

use crate::orders::{OptionType, OrderSide};
use crate::prices::is_ahead_of_clock;
use crate::side::Direction;

/// PICK 12: a paper order fills at a best bid or ask that changed within this long.
pub const QUOTE_MAX_AGE: SignedDuration = SignedDuration::from_secs(60);

/// The best bid and ask of one contract, as the price stream last gave them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BestPrices {
    pub bid: Option<Decimal>,
    pub ask: Option<Decimal>,
    /// The exchange time of the update that brought them.
    pub updated_at: Option<Timestamp>,
}

/// Q-16 (PICK 12): a paper buy fills at the best ask and a paper sell at the best bid, like a market order, when that
/// quote changed in the last 60 seconds and has a price on that side. `None`: the order stays open and fills at the
/// first quote update that has one.
pub fn paper_fill_price(side: OrderSide, quote: &BestPrices, now: Timestamp) -> Option<Decimal> {
    let updated_at = quote.updated_at?;
    if now.duration_since(updated_at) > QUOTE_MAX_AGE || is_ahead_of_clock(updated_at, now) {
        return None;
    }
    let price = match side {
        OrderSide::Buy => quote.ask,
        OrderSide::Sell => quote.bid,
    }?;
    (price > Decimal::ZERO).then_some(price)
}

/// One line of the paper ledger: a contract held by one run, from its fills. Units are signed: more than zero when
/// bought, less than zero when sold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LedgerLine {
    pub units: i64,
    /// The average price of the open units; zero when nothing is open.
    pub average_price: Decimal,
    /// What closing fills have booked (brief ALG-8 E1).
    pub booked: Decimal,
}

impl LedgerLine {
    /// The line after a fill. A fill in the line's direction adds at the average price; a fill against it books
    /// (price - average) for a bought line or (average - price) for a sold one, per unit closed; a fill larger than
    /// the open units opens the rest the other way at the fill's price.
    #[must_use]
    pub fn with_fill(self, side: OrderSide, units: u32, price: Decimal) -> Self {
        let signed = match side {
            OrderSide::Buy => i64::from(units),
            OrderSide::Sell => -i64::from(units),
        };
        if self.units == 0 || self.units.signum() == signed.signum() {
            let held = Decimal::from(self.units.unsigned_abs());
            let added = Decimal::from(units);
            let average = (self.average_price * held + price * added) / (held + added);
            return Self { units: self.units + signed, average_price: average, booked: self.booked };
        }
        let closed = self.units.unsigned_abs().min(u64::from(units));
        let per_unit = if self.units > 0 { price - self.average_price } else { self.average_price - price };
        let booked = self.booked + per_unit * Decimal::from(closed);
        let units_after = self.units + signed;
        let average_price = match units_after.signum() {
            0 => Decimal::ZERO,
            sign if sign == self.units.signum() => self.average_price,
            _ => price,
        };
        Self { units: units_after, average_price, booked }
    }

    pub const fn is_open(&self) -> bool {
        self.units != 0
    }

    /// The side the open units were traded on, if any.
    pub const fn side(&self) -> Option<OrderSide> {
        match self.units {
            0 => None,
            units if units > 0 => Some(OrderSide::Buy),
            _ => Some(OrderSide::Sell),
        }
    }

    /// The open profit/loss at `last_price` (brief ALG-8 E1): a bought line gains (LTP - average) x units, a sold one
    /// (average - LTP) x units.
    pub fn open_profit_loss(&self, last_price: Decimal) -> Decimal {
        (last_price - self.average_price) * Decimal::from(self.units)
    }
}

/// The money of one client account's paper ledger (brief ALG-8 E7, PICK 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerMoney {
    /// The paper money set for the period.
    pub money: Decimal,
    /// What closed lines booked in the period.
    pub booked: Decimal,
    /// The open lines' profit/loss now; `None` when a price is missing (rule G3): then the balance is unknown too.
    pub open: Option<Decimal>,
    /// The margin blocked by open positions and hedges (E8).
    pub blocked: Decimal,
}

impl LedgerMoney {
    /// Money + booked + open.
    pub fn balance(&self) -> Option<Decimal> {
        self.open.map(|open| self.money + self.booked + open)
    }

    /// Balance - blocked: what the margin check measures an opening against (brief ALG-8 C6).
    pub fn available(&self) -> Option<Decimal> {
        self.balance().map(|balance| balance - self.blocked)
    }
}

/// What the margin check before an opening says (safety rule 1; decision 0047).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginCheck {
    Enough,
    /// What is missing.
    Short(Decimal),
    /// The money available alone does not cover the opening, and what the old legs free is not known: they were opened
    /// without a margin figure.
    CannotTell,
}

/// The margin check (brief ALG-8 C6, PICK 11): the money available, plus, for a reverse or a roll, the margin the old
/// legs free, against what the broker's calculator says the opening needs. `freed` is `None` when it is not known
/// (brief ALG-19).
pub fn check_margin(required: Decimal, available: Decimal, freed: Option<Decimal>) -> MarginCheck {
    let missing = required - (available + freed.unwrap_or_default());
    match freed {
        _ if missing <= Decimal::ZERO => MarginCheck::Enough,
        Some(_) => MarginCheck::Short(missing),
        None => MarginCheck::CannotTell,
    }
}

/// D8 (PICK 17): what an option is worth at expiry from the last spot price: a call spot - strike, a put strike - spot,
/// never below zero.
pub fn intrinsic_value(option: OptionType, strike: Decimal, spot: Decimal) -> Decimal {
    let value = match option {
        OptionType::Call => spot - strike,
        OptionType::Put => strike - spot,
    };
    value.max(Decimal::ZERO)
}

/// E3 (PICK 19): points since entry: spot now minus spot when the entry's legs were filled, the other way round for a
/// Short. Kept through rolls (the direction and entry price stay the same, plan p.18).
pub fn points_since_entry(direction: Direction, entry_spot: Decimal, spot_now: Decimal) -> Decimal {
    match direction {
        Direction::Long => spot_now - entry_spot,
        Direction::Short => entry_spot - spot_now,
    }
}

/// E4 (PICK 20): today's profit/loss of a run: its profit/loss since start now, minus what it was at the last close
/// (the 15:30 snapshot, or the next start-up's). A run started today has no snapshot: all of it is today's.
pub fn todays_profit_loss(since_start_now: Decimal, at_last_close: Option<Decimal>) -> Decimal {
    since_start_now - at_last_close.unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn quote(bid: Option<Decimal>, ask: Option<Decimal>, updated_at: &str) -> BestPrices {
        BestPrices { bid, ask, updated_at: Some(at(updated_at)) }
    }

    #[test]
    fn q16_a_paper_buy_fills_at_the_best_ask_and_a_sell_at_the_best_bid() {
        let now = at("2026-12-14T04:31:02Z");
        let fresh = quote(Some(dec!(171.25)), Some(dec!(171.60)), "2026-12-14T04:31:01Z");
        assert_eq!(paper_fill_price(OrderSide::Buy, &fresh, now), Some(dec!(171.60)));
        assert_eq!(paper_fill_price(OrderSide::Sell, &fresh, now), Some(dec!(171.25)));
    }

    #[test]
    fn pick_12_no_fill_without_a_price_on_that_side_or_from_a_quote_older_than_60_seconds() {
        let now = at("2026-12-14T04:31:02Z");
        let no_bid = quote(None, Some(dec!(171.60)), "2026-12-14T04:31:01Z");
        assert_eq!(paper_fill_price(OrderSide::Sell, &no_bid, now), None);
        let zero_bid = quote(Some(Decimal::ZERO), Some(dec!(171.60)), "2026-12-14T04:31:01Z");
        assert_eq!(paper_fill_price(OrderSide::Sell, &zero_bid, now), None);
        let old = quote(Some(dec!(171.25)), Some(dec!(171.60)), "2026-12-14T04:30:01Z");
        assert_eq!(paper_fill_price(OrderSide::Buy, &old, now), None, "61 s old");
        let just_in_time = quote(Some(dec!(171.25)), Some(dec!(171.60)), "2026-12-14T04:30:02Z");
        assert_eq!(paper_fill_price(OrderSide::Buy, &just_in_time, now), Some(dec!(171.60)), "60 s old");
        let ahead = quote(Some(dec!(171.25)), Some(dec!(171.60)), "2026-12-14T04:31:08Z");
        assert_eq!(paper_fill_price(OrderSide::Buy, &ahead, now), None, "more than 5 s ahead of the PC clock");
        let untimed = BestPrices { bid: Some(dec!(1)), ask: Some(dec!(1)), updated_at: None };
        assert_eq!(paper_fill_price(OrderSide::Buy, &untimed, now), None);
    }

    #[test]
    fn e1_a_bought_line_books_sell_minus_average_and_a_sold_line_average_minus_buy() {
        // 77 lots of 65 = 5,005 units, bought in children at different prices.
        let bought = LedgerLine::default()
            .with_fill(OrderSide::Buy, 1755, dec!(171.60))
            .with_fill(OrderSide::Buy, 1755, dec!(171.60))
            .with_fill(OrderSide::Buy, 1495, dec!(171.70));
        assert_eq!(bought.units, 5005);
        assert_eq!(bought.side(), Some(OrderSide::Buy));
        assert_eq!(bought.open_profit_loss(dec!(180)), (dec!(180) - bought.average_price) * dec!(5005));
        let closed = bought.with_fill(OrderSide::Sell, 5005, dec!(180));
        assert!(!closed.is_open());
        assert_eq!(closed.average_price, Decimal::ZERO);
        assert_eq!(closed.booked.round_dp(2), ((dec!(180) - bought.average_price) * dec!(5005)).round_dp(2));
        let sold = LedgerLine::default().with_fill(OrderSide::Sell, 65, dec!(150));
        assert_eq!(sold.open_profit_loss(dec!(140)), dec!(650), "a sold option gains when its price falls");
        assert_eq!(sold.with_fill(OrderSide::Buy, 65, dec!(140)).booked, dec!(650));
    }

    #[test]
    fn a_fill_larger_than_the_open_units_opens_the_rest_the_other_way() {
        let line =
            LedgerLine::default().with_fill(OrderSide::Buy, 65, dec!(100)).with_fill(OrderSide::Sell, 130, dec!(110));
        assert_eq!((line.units, line.average_price, line.booked), (-65, dec!(110), dec!(650)));
        let partly =
            LedgerLine::default().with_fill(OrderSide::Buy, 130, dec!(100)).with_fill(OrderSide::Sell, 65, dec!(90));
        assert_eq!((partly.units, partly.average_price, partly.booked), (65, dec!(100), dec!(-650)));
    }

    #[test]
    fn e7_balance_is_money_booked_and_open_and_available_takes_off_the_blocked_margin() {
        let money = LedgerMoney {
            money: dec!(20000000),
            booked: dec!(-125000),
            open: Some(dec!(57166.75)),
            blocked: dec!(7140600),
        };
        assert_eq!(money.balance(), Some(dec!(19932166.75)));
        assert_eq!(money.available(), Some(dec!(12791566.75)));
        let unknown = LedgerMoney { open: None, ..money };
        assert_eq!((unknown.balance(), unknown.available()), (None, None), "rule G3: no guess");
    }

    #[test]
    fn c6_the_paper_margin_check_names_what_is_missing() {
        // The brief's example: ₹71,40,600 needed, ₹62,95,166.75 available: ₹8,45,433.25 missing.
        let check = |freed: Decimal| check_margin(dec!(7140600), dec!(6295166.75), Some(freed));
        assert_eq!(check(Decimal::ZERO), MarginCheck::Short(dec!(845433.25)));
        assert_eq!(check(dec!(845433.25)), MarginCheck::Enough, "freed margin counts");
    }

    #[test]
    fn y7_without_what_the_old_legs_free_only_enough_money_can_be_told() {
        assert_eq!(check_margin(dec!(118000), dec!(120000), None), MarginCheck::Enough, "enough without it");
        assert_eq!(check_margin(dec!(118000), dec!(20000), None), MarginCheck::CannotTell, "never a guess");
    }

    #[test]
    fn d8_pick_17_intrinsic_value_at_expiry_never_goes_below_zero() {
        assert_eq!(intrinsic_value(OptionType::Call, dec!(24250), dec!(24310.40)), dec!(60.40));
        assert_eq!(intrinsic_value(OptionType::Put, dec!(24250), dec!(24310.40)), Decimal::ZERO);
        assert_eq!(intrinsic_value(OptionType::Put, dec!(24250), dec!(24200)), dec!(50));
    }

    #[test]
    fn e3_points_since_entry_count_the_way_the_position_gains() {
        assert_eq!(points_since_entry(Direction::Long, dec!(24180.55), dec!(24262.30)), dec!(81.75));
        assert_eq!(points_since_entry(Direction::Short, dec!(24180.55), dec!(24262.30)), dec!(-81.75));
    }

    #[test]
    fn e4_todays_profit_loss_is_the_change_since_the_last_close() {
        assert_eq!(todays_profit_loss(dec!(52300), Some(dec!(40000))), dec!(12300));
        assert_eq!(todays_profit_loss(dec!(-2500), None), dec!(-2500), "a run started today");
    }
}
