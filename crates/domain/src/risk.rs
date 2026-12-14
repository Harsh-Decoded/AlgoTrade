//! Maximum loss (safety rule 8; brief ALG-4 G1-G3, decision 0026). An optional loss limit in rupees per run: when the
//! run's profit/loss since it started (booked plus open, legs and hedge) reaches minus the limit, the run squares off
//! everything, including the hedge, and stops (see [`crate::run::Run::on_max_loss_reached`]).
//!
//! Profit/loss here is before brokerage and taxes, like the broker's MTM (owner's answer to Q-9).

use rust_decimal::Decimal;

use crate::orders::OrderSide;

/// A run's loss limit in rupees: always more than zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaxLoss(Decimal);

/// The limit given is zero or negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the max loss must be more than zero rupees")]
pub struct MaxLossError;

impl MaxLoss {
    pub fn new(rupees: Decimal) -> Result<Self, MaxLossError> {
        if rupees > Decimal::ZERO { Ok(Self(rupees)) } else { Err(MaxLossError) }
    }

    pub fn rupees(self) -> Decimal {
        self.0
    }
}

/// The open profit/loss of a run, or `Unknown` when a price needed for it is missing or stale (rule G3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenProfitLoss {
    Known(Decimal),
    Unknown,
}

/// One open position line (a leg or the hedge) with its last price, if one is usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenLine {
    pub side: OrderSide,
    pub units: u32,
    pub average_price: Decimal,
    pub last_price: Option<Decimal>,
}

/// The profit/loss of one open line at `last_price`: a bought option gains when its price rises, a sold one when it
/// falls.
pub fn line_profit_loss(side: OrderSide, units: u32, average_price: Decimal, last_price: Decimal) -> Decimal {
    let per_unit = match side {
        OrderSide::Buy => last_price - average_price,
        OrderSide::Sell => average_price - last_price,
    };
    per_unit * Decimal::from(units)
}

/// The open profit/loss of all open lines. Unknown as soon as one line has no usable price: a guessed price could
/// hide a real loss (rule G3).
pub fn open_profit_loss(lines: &[OpenLine]) -> OpenProfitLoss {
    lines
        .iter()
        .try_fold(Decimal::ZERO, |total, line| {
            line.last_price.map(|last| total + line_profit_loss(line.side, line.units, line.average_price, last))
        })
        .map_or(OpenProfitLoss::Unknown, OpenProfitLoss::Known)
}

/// What the max loss check says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxLossCheck {
    /// The run has no limit.
    NoLimit,
    /// Below the limit; `used` is the loss so far in rupees (zero while in profit), shown as the max-loss usage.
    Within { used: Decimal },
    /// The loss has reached the limit: square off everything and stop (rule G1).
    Reached,
    /// The open profit/loss is unknown: alert and open nothing new, but no square-off on a guess (rule G3, addendum
    /// C.13).
    Unknown,
}

impl MaxLossCheck {
    /// The stable name stored with the run's events.
    pub const fn as_str(self) -> &'static str {
        match self {
            MaxLossCheck::NoLimit => "no_limit",
            MaxLossCheck::Within { .. } => "within",
            MaxLossCheck::Reached => "reached",
            MaxLossCheck::Unknown => "unknown",
        }
    }
}

/// Checks the run's profit/loss since it started (`booked` plus `open`) against its limit (rules G1-G3). "Reaches"
/// includes a loss exactly equal to the limit.
pub fn check_max_loss(limit: Option<MaxLoss>, booked: Decimal, open: OpenProfitLoss) -> MaxLossCheck {
    let Some(limit) = limit else {
        return MaxLossCheck::NoLimit;
    };
    let OpenProfitLoss::Known(open) = open else {
        return MaxLossCheck::Unknown;
    };
    let loss = -(booked + open);
    if loss >= limit.rupees() { MaxLossCheck::Reached } else { MaxLossCheck::Within { used: loss.max(Decimal::ZERO) } }
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    fn limit(rupees: Decimal) -> Option<MaxLoss> {
        Some(MaxLoss::new(rupees).unwrap())
    }

    #[test]
    fn a_limit_must_be_more_than_zero() {
        assert!(MaxLoss::new(dec!(40000)).is_ok());
        assert_eq!(MaxLoss::new(dec!(0)), Err(MaxLossError));
        assert_eq!(MaxLoss::new(dec!(-1)), Err(MaxLossError));
    }

    #[test]
    fn a_bought_option_gains_when_its_price_rises_and_a_sold_one_when_it_falls() {
        assert_eq!(line_profit_loss(OrderSide::Buy, 5005, dec!(182.40), dec!(190.40)), dec!(40040.00));
        assert_eq!(line_profit_loss(OrderSide::Sell, 5005, dec!(176.35), dec!(170.35)), dec!(30030.00));
        assert_eq!(line_profit_loss(OrderSide::Sell, 65, dec!(100), dec!(101.50)), dec!(-97.50));
    }

    #[test]
    fn open_profit_loss_adds_every_line_including_the_hedge() {
        let lines = [
            OpenLine { side: OrderSide::Buy, units: 65, average_price: dec!(189.60), last_price: Some(dec!(199.60)) },
            OpenLine { side: OrderSide::Sell, units: 65, average_price: dec!(176.35), last_price: Some(dec!(167.35)) },
            OpenLine { side: OrderSide::Buy, units: 65, average_price: dec!(12.00), last_price: Some(dec!(10.00)) },
        ];
        assert_eq!(open_profit_loss(&lines), OpenProfitLoss::Known(dec!(1105.00)));
    }

    #[test]
    fn open_profit_loss_is_unknown_when_any_price_is_missing() {
        let lines = [
            OpenLine { side: OrderSide::Buy, units: 65, average_price: dec!(189.60), last_price: Some(dec!(199.60)) },
            OpenLine { side: OrderSide::Sell, units: 65, average_price: dec!(176.35), last_price: None },
        ];
        assert_eq!(open_profit_loss(&lines), OpenProfitLoss::Unknown);
        assert_eq!(open_profit_loss(&[]), OpenProfitLoss::Known(dec!(0)), "nothing open");
    }

    #[test]
    fn max_loss_is_reached_when_booked_plus_open_reaches_minus_the_limit() {
        let open = |rupees| OpenProfitLoss::Known(rupees);
        assert_eq!(
            check_max_loss(limit(dec!(40000)), dec!(-25000), open(dec!(-14999))),
            MaxLossCheck::Within { used: dec!(39999) }
        );
        assert_eq!(check_max_loss(limit(dec!(40000)), dec!(-25000), open(dec!(-15000))), MaxLossCheck::Reached);
        assert_eq!(check_max_loss(limit(dec!(40000)), dec!(10000), open(dec!(-50001))), MaxLossCheck::Reached);
        assert_eq!(
            check_max_loss(limit(dec!(40000)), dec!(5000), open(dec!(1000))),
            MaxLossCheck::Within { used: dec!(0) }
        );
    }

    #[test]
    fn no_limit_means_no_stop() {
        assert_eq!(check_max_loss(None, dec!(-1000000), OpenProfitLoss::Known(dec!(-1))), MaxLossCheck::NoLimit);
    }

    #[test]
    fn unknown_open_profit_loss_never_triggers_a_square_off_on_a_guess() {
        assert_eq!(check_max_loss(limit(dec!(40000)), dec!(-39999), OpenProfitLoss::Unknown), MaxLossCheck::Unknown);
    }
}
