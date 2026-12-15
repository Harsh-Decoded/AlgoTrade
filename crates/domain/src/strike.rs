//! Strike choice (plan p.15 "Choosing the strike", decision 7; addendum D.4; brief ALG-4 B1-B6, decision 0026).
//!
//! The strike is the one whose call and put last traded closest to each other, looking only at strikes within 4% of
//! ATM. The choice returns the whole table it looked at, so every chosen strike can be explained later. A trade time
//! more than 5 s ahead of the PC clock counts as stale (brief ALG-5 rule P7, PICK 11), because the 60 seconds are
//! measured on that clock.

use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

use crate::prices::is_ahead_of_clock;

/// The plan's window: only strikes within 4% of the ATM strike are looked at (decision 7).
pub const PLAN_STRIKE_WINDOW_PERCENT: Decimal = Decimal::from_parts(4, 0, 0, false, 0);

/// The owner's answer to Q-8 (decision 0026): a strike counts only if its call and its put both traded within the
/// last 60 seconds, because an old price on a quiet strike can fake a small difference.
pub const MAX_PRICE_AGE: SignedDuration = SignedDuration::from_secs(60);

/// The strike choice settings of a run (addendum C.12), with the plan's and the owner's values as defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrikeSettings {
    pub window_percent: Decimal,
    pub max_price_age: SignedDuration,
}

impl Default for StrikeSettings {
    fn default() -> Self {
        Self { window_percent: PLAN_STRIKE_WINDOW_PERCENT, max_price_age: MAX_PRICE_AGE }
    }
}

/// The last trade of one option: its price (LTP) and when the exchange says it traded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastTrade {
    pub price: Decimal,
    pub at: Timestamp,
}

/// One listed strike of the chosen expiry, with the last trades of its call (CE) and its put (PE), if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrikeQuote {
    pub strike: Decimal,
    pub call: Option<LastTrade>,
    pub put: Option<LastTrade>,
}

/// What the choice made of one strike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrikeVerdict {
    Chosen,
    /// Inside the window with fresh prices, but another strike's difference was smaller.
    NotSmallest,
    OutsideWindow,
    NoCall,
    NoPut,
    /// The call's last trade is older than the price age limit.
    CallTooOld,
    /// The put's last trade is older than the price age limit.
    PutTooOld,
    /// The call's trade time is more than 5 s ahead of the PC clock (rule P7): check the PC clock.
    CallAheadOfClock,
    /// The put's trade time is more than 5 s ahead of the PC clock (rule P7): check the PC clock.
    PutAheadOfClock,
}

impl StrikeVerdict {
    /// The stable name stored with the strike table and shown on screen.
    pub const fn as_str(self) -> &'static str {
        match self {
            StrikeVerdict::Chosen => "chosen",
            StrikeVerdict::NotSmallest => "not_smallest",
            StrikeVerdict::OutsideWindow => "outside_window",
            StrikeVerdict::NoCall => "no_call",
            StrikeVerdict::NoPut => "no_put",
            StrikeVerdict::CallTooOld => "call_too_old",
            StrikeVerdict::PutTooOld => "put_too_old",
            StrikeVerdict::CallAheadOfClock => "call_ahead_of_clock",
            StrikeVerdict::PutAheadOfClock => "put_ahead_of_clock",
        }
    }
}

/// One row of the table the choice looked at (addendum D.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrikeRow {
    pub strike: Decimal,
    pub call: Option<LastTrade>,
    pub put: Option<LastTrade>,
    /// |CE LTP - PE LTP|, for strikes inside the window with fresh prices.
    pub difference: Option<Decimal>,
    pub verdict: StrikeVerdict,
}

/// The result of a strike choice: the chosen strike, if any, and the whole table behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrikeChoice {
    pub spot: Decimal,
    /// The listed strike nearest to spot; `None` only when no strike is listed.
    pub atm: Option<Decimal>,
    /// `None` when no strike qualifies: then no trade is opened (brief B5, addendum C.13).
    pub chosen: Option<Decimal>,
    /// Every listed strike, lowest first.
    pub rows: Vec<StrikeRow>,
}

/// ATM: the listed strike nearest to spot (plan key words). Spot exactly halfway between two strikes: the higher one
/// (decision 0026, PICK 1).
pub fn atm_strike(spot: Decimal, strikes: impl IntoIterator<Item = Decimal>) -> Option<Decimal> {
    strikes.into_iter().min_by(|a, b| (*a - spot).abs().cmp(&(*b - spot).abs()).then_with(|| b.cmp(a)))
}

/// Chooses the strike for a new synthetic future (rules B1-B6). `quotes` are the listed strikes of the chosen expiry
/// and `now` is the time of the choice, which the price age is measured from.
pub fn choose_strike(spot: Decimal, quotes: &[StrikeQuote], now: Timestamp, settings: &StrikeSettings) -> StrikeChoice {
    let atm = atm_strike(spot, quotes.iter().map(|q| q.strike));
    let mut rows: Vec<StrikeRow> = match atm {
        Some(atm) => quotes.iter().map(|q| judge(q, atm, now, settings)).collect(),
        None => Vec::new(),
    };
    rows.sort_by_key(|row| row.strike);

    // Smallest difference; equal differences: the strike nearer to spot; still equal: the lower strike (PICK 2).
    let chosen = rows
        .iter()
        .filter_map(|row| row.difference.map(|difference| (difference, (row.strike - spot).abs(), row.strike)))
        .min()
        .map(|(_, _, strike)| strike);
    if let Some(chosen) = chosen {
        for row in rows.iter_mut().filter(|row| row.strike == chosen) {
            row.verdict = StrikeVerdict::Chosen;
        }
    }
    StrikeChoice { spot, atm, chosen, rows }
}

fn judge(quote: &StrikeQuote, atm: Decimal, now: Timestamp, settings: &StrikeSettings) -> StrikeRow {
    let window = atm * settings.window_percent / Decimal::ONE_HUNDRED;
    let verdict = if (quote.strike - atm).abs() > window {
        Some(StrikeVerdict::OutsideWindow)
    } else {
        match (quote.call, quote.put) {
            (None, _) => Some(StrikeVerdict::NoCall),
            (_, None) => Some(StrikeVerdict::NoPut),
            (Some(call), _) if is_too_old(call, now, settings) => Some(StrikeVerdict::CallTooOld),
            (_, Some(put)) if is_too_old(put, now, settings) => Some(StrikeVerdict::PutTooOld),
            (Some(call), _) if is_ahead_of_clock(call.at, now) => Some(StrikeVerdict::CallAheadOfClock),
            (_, Some(put)) if is_ahead_of_clock(put.at, now) => Some(StrikeVerdict::PutAheadOfClock),
            (Some(_), Some(_)) => None,
        }
    };
    let difference = match (verdict, quote.call, quote.put) {
        (None, Some(call), Some(put)) => Some((call.price - put.price).abs()),
        _ => None,
    };
    StrikeRow {
        strike: quote.strike,
        call: quote.call,
        put: quote.put,
        difference,
        verdict: verdict.unwrap_or(StrikeVerdict::NotSmallest),
    }
}

/// "At most 60 s old" includes 60 s itself (Q-8).
fn is_too_old(trade: LastTrade, now: Timestamp, settings: &StrikeSettings) -> bool {
    now.duration_since(trade.at) > settings.max_price_age
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    use super::*;

    fn now() -> Timestamp {
        "2026-12-14T05:30:00Z".parse().unwrap()
    }

    fn trade(price: Decimal, seconds_ago: i64) -> Option<LastTrade> {
        Some(LastTrade { price, at: now() - SignedDuration::from_secs(seconds_ago) })
    }

    fn quote(strike: Decimal, call: Decimal, put: Decimal) -> StrikeQuote {
        StrikeQuote { strike, call: trade(call, 1), put: trade(put, 1) }
    }

    /// The plan's example (p.15): NIFTY at 24,238.
    fn plan_table() -> Vec<StrikeQuote> {
        vec![
            quote(dec!(24150), dec!(245.10), dec!(140.20)),
            quote(dec!(24200), dec!(215.80), dec!(159.50)),
            quote(dec!(24250), dec!(189.60), dec!(176.35)),
            quote(dec!(24300), dec!(164.90), dec!(201.70)),
            quote(dec!(24350), dec!(141.20), dec!(227.95)),
        ]
    }

    #[test]
    fn plan_example_nifty_at_24238_chooses_24250_with_a_difference_of_13_25() {
        let choice = choose_strike(dec!(24238), &plan_table(), now(), &StrikeSettings::default());
        assert_eq!(choice.atm, Some(dec!(24250)));
        assert_eq!(choice.chosen, Some(dec!(24250)));
        let differences: Vec<_> = choice.rows.iter().map(|row| row.difference.unwrap()).collect();
        assert_eq!(differences, [dec!(104.90), dec!(56.30), dec!(13.25), dec!(36.80), dec!(86.75)]);
        let verdicts: Vec<_> = choice.rows.iter().map(|row| row.verdict).collect();
        assert_eq!(verdicts[2], StrikeVerdict::Chosen);
        assert_eq!(verdicts.iter().filter(|v| **v == StrikeVerdict::NotSmallest).count(), 4);
    }

    #[test]
    fn atm_is_the_listed_strike_nearest_to_spot() {
        let strikes = [dec!(24200), dec!(24250), dec!(24300)];
        assert_eq!(atm_strike(dec!(24238), strikes), Some(dec!(24250)), "plan key words: 24,238 -> 24250");
        assert_eq!(atm_strike(dec!(24210), strikes), Some(dec!(24200)));
        assert_eq!(atm_strike(dec!(24238), []), None);
    }

    #[test]
    fn spot_exactly_halfway_takes_the_higher_strike_as_atm() {
        assert_eq!(atm_strike(dec!(24225), [dec!(24200), dec!(24250)]), Some(dec!(24250)));
        assert_eq!(atm_strike(dec!(24225), [dec!(24250), dec!(24200)]), Some(dec!(24250)), "order does not matter");
    }

    #[test]
    fn looks_only_at_strikes_within_4_percent_of_atm_including_the_edge() {
        // ATM 25000: 4% = 1000 points, so 24000 and 26000 are inside and 23950 is outside.
        let quotes = [
            quote(dec!(23950), dec!(1100), dec!(1100)),
            quote(dec!(24000), dec!(1010), dec!(1000)),
            quote(dec!(25000), dec!(300), dec!(250)),
            quote(dec!(26000), dec!(1000), dec!(1005)),
        ];
        let choice = choose_strike(dec!(25000), &quotes, now(), &StrikeSettings::default());
        assert_eq!(choice.rows[0].verdict, StrikeVerdict::OutsideWindow, "the equal prices at 23950 do not count");
        assert_eq!(choice.chosen, Some(dec!(26000)), "difference 5 at the window's edge");
    }

    #[test]
    fn skips_a_strike_without_a_call_or_a_put() {
        let quotes = [
            StrikeQuote { strike: dec!(24200), call: None, put: trade(dec!(150), 1) },
            StrikeQuote { strike: dec!(24250), call: trade(dec!(180), 1), put: None },
            quote(dec!(24300), dec!(160), dec!(200)),
        ];
        let choice = choose_strike(dec!(24250), &quotes, now(), &StrikeSettings::default());
        assert_eq!(choice.rows[0].verdict, StrikeVerdict::NoCall);
        assert_eq!(choice.rows[1].verdict, StrikeVerdict::NoPut);
        assert_eq!(choice.chosen, Some(dec!(24300)));
    }

    #[test]
    fn a_price_counts_only_if_it_traded_in_the_last_60_seconds() {
        let quotes = [
            StrikeQuote { strike: dec!(24200), call: trade(dec!(170), 61), put: trade(dec!(170), 1) },
            StrikeQuote { strike: dec!(24250), call: trade(dec!(180), 1), put: trade(dec!(180), 61) },
            StrikeQuote { strike: dec!(24300), call: trade(dec!(160), 60), put: trade(dec!(190), 60) },
        ];
        let choice = choose_strike(dec!(24250), &quotes, now(), &StrikeSettings::default());
        assert_eq!(choice.rows[0].verdict, StrikeVerdict::CallTooOld, "a stale call faking a zero difference");
        assert_eq!(choice.rows[1].verdict, StrikeVerdict::PutTooOld);
        assert_eq!(choice.chosen, Some(dec!(24300)), "exactly 60 s old still counts");
    }

    #[test]
    fn p7_a_trade_time_more_than_5_seconds_ahead_of_the_pc_clock_does_not_count() {
        let quotes = [
            StrikeQuote { strike: dec!(24200), call: trade(dec!(170), -6), put: trade(dec!(170), 1) },
            StrikeQuote { strike: dec!(24250), call: trade(dec!(180), 1), put: trade(dec!(180), -6) },
            StrikeQuote { strike: dec!(24300), call: trade(dec!(160), -5), put: trade(dec!(190), 1) },
        ];
        let choice = choose_strike(dec!(24250), &quotes, now(), &StrikeSettings::default());
        assert_eq!(choice.rows[0].verdict, StrikeVerdict::CallAheadOfClock, "6 s ahead: check the PC clock");
        assert_eq!(choice.rows[1].verdict, StrikeVerdict::PutAheadOfClock);
        assert_eq!(choice.chosen, Some(dec!(24300)), "5 s ahead still counts");
        assert_eq!(StrikeVerdict::CallAheadOfClock.as_str(), "call_ahead_of_clock");
        assert_eq!(StrikeVerdict::PutAheadOfClock.as_str(), "put_ahead_of_clock");
    }

    #[test]
    fn equal_differences_go_to_the_strike_nearer_to_spot_then_the_lower_one() {
        let nearer = [quote(dec!(24200), dec!(200), dec!(190)), quote(dec!(24300), dec!(150), dec!(160))];
        let choice = choose_strike(dec!(24280), &nearer, now(), &StrikeSettings::default());
        assert_eq!(choice.chosen, Some(dec!(24300)), "24300 is 20 points from spot, 24200 is 80");

        let equally_near = [quote(dec!(24200), dec!(200), dec!(190)), quote(dec!(24300), dec!(150), dec!(160))];
        let choice = choose_strike(dec!(24250), &equally_near, now(), &StrikeSettings::default());
        assert_eq!(choice.chosen, Some(dec!(24200)), "both 50 points away: the lower strike");
    }

    #[test]
    fn no_trade_when_no_strike_qualifies_and_the_table_says_why() {
        let quotes = [StrikeQuote { strike: dec!(24250), call: trade(dec!(180), 300), put: trade(dec!(175), 1) }];
        let choice = choose_strike(dec!(24250), &quotes, now(), &StrikeSettings::default());
        assert_eq!(choice.chosen, None);
        assert_eq!(choice.rows[0].verdict, StrikeVerdict::CallTooOld);
        assert_eq!(choose_strike(dec!(24250), &[], now(), &StrikeSettings::default()).chosen, None);
    }

    proptest! {
        /// A chosen strike is always inside the window, priced fresh (neither older than 60 s nor more than 5 s ahead
        /// of the clock), and has the smallest difference of the table.
        #[test]
        fn a_chosen_strike_is_inside_the_window_fresh_and_smallest(
            spot in 20_000i64..30_000,
            prices in proptest::collection::vec((1i64..50_000, 1i64..50_000, -10i64..120, -10i64..120), 1..40),
        ) {
            let quotes: Vec<StrikeQuote> = prices
                .iter()
                .enumerate()
                .map(|(i, (call, put, call_age, put_age))| StrikeQuote {
                    strike: Decimal::from(19_000 + 50 * i64::try_from(i).unwrap() * 5),
                    call: trade(Decimal::new(*call, 2), *call_age),
                    put: trade(Decimal::new(*put, 2), *put_age),
                })
                .collect();
            let settings = StrikeSettings::default();
            let choice = choose_strike(Decimal::from(spot), &quotes, now(), &settings);
            if let Some(chosen) = choice.chosen {
                let atm = choice.atm.unwrap();
                prop_assert!((chosen - atm).abs() <= atm * dec!(4) / dec!(100));
                let row = choice.rows.iter().find(|row| row.strike == chosen).unwrap();
                for trade in [row.call.unwrap(), row.put.unwrap()] {
                    prop_assert!(now().duration_since(trade.at) <= MAX_PRICE_AGE);
                    prop_assert!(trade.at.duration_since(now()) <= crate::prices::MAX_CLOCK_LEAD);
                }
                let smallest = choice.rows.iter().filter_map(|row| row.difference).min().unwrap();
                prop_assert_eq!(row.difference, Some(smallest));
            } else {
                prop_assert!(choice.rows.iter().all(|row| row.difference.is_none()));
            }
        }
    }
}
