//! Which prices stream for a picked instrument and how many subscriptions they take (rules P4 and P5; PICK 2 and 3).

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::{Instrument, InstrumentKey, SpotSource, count};
use crate::market_time::TradingCalendar;
use crate::strike::atm_strike;

/// Two more listed strikes stream on each side of the window (PICK 2), so a small move of spot stays covered.
pub const EXTRA_STRIKES_EACH_SIDE: usize = 2;

/// An instrument's own spot price takes one subscription (rule P1).
const SPOT_SUBSCRIPTIONS: u32 = 1;

/// The strikes within `window_percent` of `atm`: the window the strike choice looks at (plan p.15, decision 7).
pub fn strike_window(atm: Decimal, window_percent: Decimal) -> RangeInclusive<Decimal> {
    let half_width = atm * window_percent / Decimal::ONE_HUNDRED;
    (atm - half_width)..=(atm + half_width)
}

/// The strikes that stream for one expiry (rule P4): every listed strike within the window of ATM (the listed strike
/// nearest to spot), and 2 more listed strikes on each side. `strikes` are the listed strikes, lowest first.
pub fn stream_strikes(strikes: &[Decimal], spot: Decimal, window_percent: Decimal) -> &[Decimal] {
    let Some(atm) = atm_strike(spot, strikes.iter().copied()) else {
        return &[];
    };
    let window = strike_window(atm, window_percent);
    let first_inside = strikes.partition_point(|strike| strike < window.start());
    let after_inside = strikes.partition_point(|strike| strike <= window.end());
    let from = first_inside.saturating_sub(EXTRA_STRIKES_EACH_SIDE);
    let to = after_inside.saturating_add(EXTRA_STRIKES_EACH_SIDE).min(strikes.len());
    &strikes[from..to]
}

/// Rule P4: the window follows spot. The strikes that stream were placed around the spot `placed_at`; they move once
/// the strike choice's window around today's ATM (the listed strike nearest to `spot`) reaches a listed strike that does
/// not stream. The 2 extra strikes each side (PICK 2) let a small move stay covered, so a spot that wavers between two
/// strikes does not subscribe and unsubscribe again and again. `strikes` are the listed strikes, lowest first.
pub fn window_needs_move(strikes: &[Decimal], placed_at: Decimal, spot: Decimal, window_percent: Decimal) -> bool {
    let streamed = stream_strikes(strikes, placed_at, window_percent);
    let Some(atm) = atm_strike(spot, strikes.iter().copied()) else {
        return false;
    };
    let window = strike_window(atm, window_percent);
    strikes.iter().filter(|strike| window.contains(*strike)).any(|strike| streamed.binary_search(strike).is_err())
}

/// How many subscriptions an instrument takes (rule P5): its spot, plus every streamed call and put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionNeed {
    /// Today: the window of each expiry that streams today (one expiry, or two on the trading day before an expiry
    /// and on expiry day).
    pub today: u32,
    /// On a day when one expiry streams: the window of the expiry new trades use today.
    pub normal: u32,
    /// How many strikes that window holds.
    pub normal_strikes: u32,
    /// On the busiest day, when two neighbouring expiries stream at once (PICK 3).
    pub busiest: u32,
}

/// Counts what `instrument` streams with spot at `spot` (rule P4), today and on its busiest day (rule P5, PICK 3).
pub fn subscription_need(
    instrument: &Instrument,
    spot: Decimal,
    today: Date,
    calendar: &TradingCalendar,
    window_percent: Decimal,
) -> SubscriptionNeed {
    // (strikes, options) in the window of one expiry.
    let window = |expiry: &Date| -> (u32, u32) {
        instrument.expiries.get(expiry).map_or((0, 0), |series| {
            let strikes = series.listed_strikes();
            let streamed = stream_strikes(&strikes, spot, window_percent);
            (count(streamed.len()), series.options_at(streamed))
        })
    };
    let todays = instrument.todays_expiries(today, calendar);
    let today_options = todays.streamed().iter().map(|expiry| window(expiry).1).fold(0, u32::saturating_add);
    let (normal_strikes, normal_options) = todays.new_trades.map_or((0, 0), |choice| window(&choice.expiry));
    let upcoming: Vec<u32> = instrument.expiries.range(today..).map(|(expiry, _)| window(expiry).1).collect();
    let busiest_pair = upcoming.windows(2).map(|pair| pair[0].saturating_add(pair[1])).max();
    let busiest_options = busiest_pair.or(upcoming.first().copied()).unwrap_or(0).max(today_options);
    SubscriptionNeed {
        today: SPOT_SUBSCRIPTIONS.saturating_add(today_options),
        normal: SPOT_SUBSCRIPTIONS.saturating_add(normal_options),
        normal_strikes,
        busiest: SPOT_SUBSCRIPTIONS.saturating_add(busiest_options),
    }
}

/// A picked instrument's share of the subscriptions (rule P5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedStream {
    pub instrument: InstrumentKey,
    pub spot: SpotSource,
    pub need: SubscriptionNeed,
}

/// The answer to a pick (PICK 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickCheck {
    /// What the instrument needs at its busiest, its spot included.
    pub needs: u32,
    /// What is free for it while every other picked instrument is at its busiest; `None` while the limit is unknown.
    pub free: Option<u32>,
}

impl PickCheck {
    /// Whether the pick fits. With the limit unknown it is allowed, and a subscription the broker refuses makes the
    /// instrument not ready.
    pub fn fits(&self) -> bool {
        self.free.is_none_or(|free| self.needs <= free)
    }
}

/// The subscriptions counted against the Market Data key's limit (rule P5, PICK 3).
#[derive(Debug, Clone, Copy)]
pub struct SubscriptionBudget<'a> {
    /// The spots that stream whatever is picked: NIFTY 50 and SENSEX for the header.
    pub header_spots: &'a [SpotSource],
    /// The picked instruments, in the order they were picked.
    pub picked: &'a [PickedStream],
    /// The key's limit, once known (XTS reports how many are left after each subscription).
    pub limit: Option<u32>,
    /// Strategy runs that are not stopped: each keeps room for its held contracts (brief ALG-8 J2, PICK 36).
    pub runs: u32,
}

/// Brief ALG-8 J2 (PICK 36): held legs and hedges always stream, also when spot has moved them out of the window, so
/// each run that is not stopped counts this many more subscriptions in the busiest case: its two legs and its hedge.
pub const SUBSCRIPTIONS_PER_RUN: u32 = 3;

impl SubscriptionBudget<'_> {
    /// Every picked instrument at its busiest at once, plus the header spots (PICK 3).
    pub fn busiest_total(&self) -> u32 {
        total(self.header_spots, self.picked.iter(), |need| need.busiest).saturating_add(self.held_room())
    }

    /// The room kept for the runs' held contracts (PICK 36).
    pub fn held_room(&self) -> u32 {
        self.runs.saturating_mul(SUBSCRIPTIONS_PER_RUN)
    }

    /// Whether one more run fits at the busiest (brief ALG-8 J2): `Err` holds how many it needs and how many are free.
    pub fn check_new_run(&self) -> Result<(), (u32, u32)> {
        let Some(limit) = self.limit else {
            return Ok(());
        };
        let free = limit.saturating_sub(self.busiest_total());
        if free >= SUBSCRIPTIONS_PER_RUN { Ok(()) } else { Err((SUBSCRIPTIONS_PER_RUN, free)) }
    }

    /// What streams today: the header spots and every picked instrument's spot and windows.
    pub fn today_total(&self) -> u32 {
        total(self.header_spots, self.picked.iter(), |need| need.today)
    }

    /// Checks a new pick against the busiest case (PICK 3): it fits when every picked instrument, the new one
    /// included, can stream at its busiest at once. Nothing streams half a window.
    pub fn check_pick(&self, new: &PickedStream) -> PickCheck {
        let with_new = total(self.header_spots, self.picked.iter().chain([new]), |need| need.busiest)
            .saturating_add(self.held_room());
        let taken_by_others = with_new.saturating_sub(new.need.busiest);
        PickCheck { needs: new.need.busiest, free: self.limit.map(|limit| limit.saturating_sub(taken_by_others)) }
    }

    /// How many picked instruments, in pick order, fit the limit at their busiest. When the busiest total grows past
    /// the limit later (more strikes listed, a lower limit), the instruments picked last stop streaming and are not
    /// ready; the others keep streaming.
    pub fn fitting_picks(&self) -> usize {
        let Some(limit) = self.limit else {
            return self.picked.len();
        };
        (0..=self.picked.len())
            .rev()
            .find(|n| {
                total(self.header_spots, self.picked[..*n].iter(), |need| need.busiest).saturating_add(self.held_room())
                    <= limit
            })
            .unwrap_or(0)
    }
}

/// Distinct spots once each (a picked index's spot may be a header spot too), plus each picked window.
fn total<'a>(
    header_spots: &'a [SpotSource],
    picked: impl Iterator<Item = &'a PickedStream> + Clone,
    need: impl Fn(&SubscriptionNeed) -> u32,
) -> u32 {
    let spots: BTreeSet<&SpotSource> = header_spots.iter().chain(picked.clone().map(|pick| &pick.spot)).collect();
    let windows = picked.map(|pick| need(&pick.need).saturating_sub(SPOT_SUBSCRIPTIONS)).fold(0, u32::saturating_add);
    count(spots.len()).saturating_add(windows)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::{SignedDuration, Timestamp};
    use rust_decimal_macros::dec;

    use super::*;
    use crate::instruments::samples::*;
    use crate::instruments::{Exchange, InstrumentList, ListInput, build_list};
    use crate::orders::ContractSize;
    use crate::strike::{
        LastTrade, PLAN_STRIKE_WINDOW_PERCENT, StrikeQuote, StrikeSettings, StrikeVerdict, choose_strike,
    };

    fn monday() -> Date {
        date(2026, 12, 14)
    }

    fn banknifty() -> InstrumentKey {
        InstrumentKey::new(Exchange::Nse, "BANKNIFTY")
    }

    fn banknifty_spot() -> SpotSource {
        SpotSource { exchange: Exchange::Nse, instrument_id: 26009, name: "NIFTY BANK".to_owned() }
    }

    /// NIFTY, SENSEX and BANKNIFTY (monthly expiries only, strikes 100 apart) on Mon 14 Dec 2026.
    fn sample_list() -> InstrumentList {
        let mut rows = nifty_rows();
        rows.extend(sensex_rows());
        let size = ContractSize { lot_size: 30, freeze_quantity: 901 };
        for expiry in [date(2026, 12, 29), date(2027, 1, 25), date(2027, 2, 23)] {
            rows.extend(options(&banknifty(), &banknifty_spot(), expiry, (45_000, 60_000, 100), size));
        }
        build_list(monday(), ListInput { options: rows, ..ListInput::default() }).unwrap()
    }

    fn need(key: &InstrumentKey, spot: Decimal) -> SubscriptionNeed {
        let list = sample_list();
        subscription_need(list.get(key).unwrap(), spot, monday(), &TradingCalendar::default(), dec!(4))
    }

    fn picked(key: InstrumentKey, spot: SpotSource, need: SubscriptionNeed) -> PickedStream {
        PickedStream { instrument: key, spot, need }
    }

    fn nifty_stream() -> PickedStream {
        picked(nifty(), nifty_spot(), need(&nifty(), dec!(24238.65)))
    }

    fn sensex_stream() -> PickedStream {
        picked(sensex(), sensex_spot(), need(&sensex(), dec!(79912.40)))
    }

    fn header() -> Vec<SpotSource> {
        vec![nifty_spot(), sensex_spot()]
    }

    #[test]
    fn p4_nifty_at_24238_65_streams_the_strikes_from_23200_to_25300() {
        // Brief acceptance: ATM 24250; 4% of it is 970, so 23,280 to 25,220 holds 23,300 to 25,200; two more strikes
        // each side give 23,200 to 25,300: 43 strikes.
        let list = sample_list();
        let series = &list.get(&nifty()).unwrap().expiries[&date(2026, 12, 22)];
        let strikes = series.listed_strikes();
        let streamed = stream_strikes(&strikes, dec!(24238.65), PLAN_STRIKE_WINDOW_PERCENT);
        assert_eq!((streamed.first(), streamed.last()), (Some(&dec!(23200)), Some(&dec!(25300))));
        assert_eq!(streamed.len(), 43);
        assert_eq!(series.options_at(streamed), 86);
    }

    #[test]
    fn p4_the_window_stops_at_the_last_listed_strikes() {
        let strikes: Vec<Decimal> = (0..10).map(|i| Decimal::from(24_000 + 50 * i)).collect();
        let streamed = stream_strikes(&strikes, dec!(24010), dec!(4));
        assert_eq!(streamed, &strikes[..], "4% reaches past both ends of a short list");
        assert!(stream_strikes(&[], dec!(24010), dec!(4)).is_empty());
    }

    #[test]
    fn p4_the_stream_window_is_the_strike_choice_window_plus_two_strikes_each_side() {
        let now: Timestamp = "2026-12-14T05:30:00Z".parse().unwrap();
        let fresh = Some(LastTrade { price: dec!(100), at: now - SignedDuration::from_secs(1) });
        let quotes: Vec<StrikeQuote> =
            (0..=60).map(|i| StrikeQuote { strike: Decimal::from(23_000 + 50 * i), call: fresh, put: fresh }).collect();
        let strikes: Vec<Decimal> = quotes.iter().map(|q| q.strike).collect();
        let spot = dec!(24238.65);
        let choice = choose_strike(spot, &quotes, now, &StrikeSettings::default());
        let looked_at: Vec<Decimal> = choice
            .rows
            .iter()
            .filter(|row| row.verdict != StrikeVerdict::OutsideWindow)
            .map(|row| row.strike)
            .collect();
        let streamed = stream_strikes(&strikes, spot, PLAN_STRIKE_WINDOW_PERCENT);
        assert_eq!(&streamed[EXTRA_STRIKES_EACH_SIDE..streamed.len() - EXTRA_STRIKES_EACH_SIDE], &looked_at[..]);
    }

    #[test]
    fn p4_the_window_follows_spot_once_the_4_percent_window_reaches_a_strike_that_does_not_stream() {
        // Strikes 50 apart; placed at 24,238.65 the window streams 23,200 to 25,300 (ATM 24250, 4% window 23,300 to
        // 25,200). The window moves when today's 4% window needs 25,350 or 23,150.
        let strikes: Vec<Decimal> = (0..=80).map(|i| Decimal::from(22_500 + 50 * i)).collect();
        let placed = dec!(24238.65);
        let moved = |spot| window_needs_move(&strikes, placed, spot, PLAN_STRIKE_WINDOW_PERCENT);
        assert!(!moved(dec!(24238.65)));
        assert!(!moved(dec!(24290)), "ATM 24300: window 23,328 to 25,272, all streaming");
        assert!(!moved(dec!(24340)), "ATM 24350: window 23,376 to 25,324, all streaming");
        assert!(moved(dec!(24390)), "ATM 24400: window up to 25,376 needs 25,350");
        assert!(!moved(dec!(24160)), "ATM 24150: window from 23,184 needs nothing below 23,200");
        assert!(moved(dec!(24120)), "ATM 24100: window from 23,136 needs 23,150");
    }

    #[test]
    fn p4_a_spot_wavering_between_two_strikes_does_not_move_the_window() {
        let strikes: Vec<Decimal> = (0..=80).map(|i| Decimal::from(22_500 + 50 * i)).collect();
        let placed = dec!(24224.90);
        for spot in [dec!(24225.10), dec!(24224.90), dec!(24225.10)] {
            assert!(!window_needs_move(&strikes, placed, spot, PLAN_STRIKE_WINDOW_PERCENT));
        }
        assert!(!window_needs_move(&[], placed, dec!(25000), PLAN_STRIKE_WINDOW_PERCENT), "nothing listed");
    }

    #[test]
    fn p5_nifty_needs_173_on_the_day_before_its_expiry_and_87_on_a_normal_day() {
        // Mon 14 Dec 2026 is the trading day before NIFTY's 15 Dec expiry: 15 Dec and 22 Dec both stream.
        let nifty = need(&nifty(), dec!(24238.65));
        assert_eq!(nifty, SubscriptionNeed { today: 173, normal: 87, normal_strikes: 43, busiest: 173 });
    }

    #[test]
    fn p5_sensex_needs_135_today_and_up_to_269() {
        // ATM 79,900; 4% is 3,196, so 76,800 to 83,000 plus two strikes each side: 67 strikes.
        let sensex = need(&sensex(), dec!(79912.40));
        assert_eq!(sensex, SubscriptionNeed { today: 135, normal: 135, normal_strikes: 67, busiest: 269 });
    }

    #[test]
    fn p5_banknifty_needs_95_today_and_up_to_189_on_the_day_before_its_expiry() {
        // The screen preview: "47 strikes x 2, plus spot", "up to 189 on the day before its expiry".
        let banknifty = need(&banknifty(), dec!(52861.30));
        assert_eq!(banknifty, SubscriptionNeed { today: 95, normal: 95, normal_strikes: 47, busiest: 189 });
    }

    #[test]
    fn p5_with_a_limit_of_350_and_nifty_picked_sensex_is_refused_needing_269_with_177_free() {
        let picked = [nifty_stream()];
        let header = header();
        let budget = SubscriptionBudget { header_spots: &header, picked: &picked, limit: Some(350), runs: 0 };
        let check = budget.check_pick(&sensex_stream());
        assert_eq!(check, PickCheck { needs: 269, free: Some(177) });
        assert!(!check.fits());
        assert_eq!(budget.busiest_total(), 174, "NIFTY at its busiest and the SENSEX header spot");
    }

    #[test]
    fn p5_with_nifty_and_sensex_picked_banknifty_needs_189_and_58_of_500_are_free() {
        let picked = [nifty_stream(), sensex_stream()];
        let header = header();
        let budget = SubscriptionBudget { header_spots: &header, picked: &picked, limit: Some(500), runs: 0 };
        assert_eq!(budget.busiest_total(), 442);
        assert_eq!(budget.today_total(), 308, "the header spots, NIFTY's two expiries and SENSEX's one");
        let banknifty = picked_banknifty();
        assert_eq!(budget.check_pick(&banknifty), PickCheck { needs: 189, free: Some(58) });
        let roomy = SubscriptionBudget { limit: Some(1000), ..budget };
        assert!(roomy.check_pick(&banknifty).fits());
    }

    fn picked_banknifty() -> PickedStream {
        picked(banknifty(), banknifty_spot(), need(&banknifty(), dec!(52861.30)))
    }

    #[test]
    fn p5_a_pick_that_exactly_fills_the_limit_fits() {
        let picked = [nifty_stream()];
        let header = header();
        let budget = SubscriptionBudget { header_spots: &header, picked: &picked, limit: Some(442), runs: 0 };
        assert!(budget.check_pick(&sensex_stream()).fits());
        let one_short = SubscriptionBudget { limit: Some(441), ..budget };
        assert!(!one_short.check_pick(&sensex_stream()).fits());
    }

    #[test]
    fn p5_with_the_limit_unknown_a_pick_is_allowed() {
        let picked = [nifty_stream(), sensex_stream()];
        let header = header();
        let budget = SubscriptionBudget { header_spots: &header, picked: &picked, limit: None, runs: 0 };
        let check = budget.check_pick(&picked_banknifty());
        assert_eq!(check.free, None);
        assert!(check.fits());
        assert_eq!(budget.fitting_picks(), 2);
    }

    #[test]
    fn p5_when_the_busiest_total_outgrows_the_limit_the_instruments_picked_last_stop_streaming() {
        let picked = [nifty_stream(), sensex_stream(), picked_banknifty()];
        let header = header();
        let fits = |limit| {
            SubscriptionBudget { header_spots: &header, picked: &picked, limit: Some(limit), runs: 0 }.fitting_picks()
        };
        assert_eq!(fits(631), 3, "442 plus BANKNIFTY's spot and window");
        assert_eq!(fits(630), 2, "BANKNIFTY, picked last, stops");
        assert_eq!(fits(441), 1, "SENSEX no longer fits either");
        assert_eq!(fits(173), 0, "the header spots alone take 2 of 173");
    }

    #[test]
    fn j2_pick_36_each_run_keeps_room_for_three_and_a_run_that_does_not_fit_cannot_start() {
        let picked = [nifty_stream(), sensex_stream()];
        let header = header();
        let budget = SubscriptionBudget { header_spots: &header, picked: &picked, limit: Some(448), runs: 2 };
        assert_eq!(budget.held_room(), 6, "two legs and a hedge for each run");
        assert_eq!(budget.busiest_total(), 442 + 6);
        assert_eq!(budget.check_new_run(), Err((3, 0)), "a third run needs 3 and none are free");
        assert_eq!(SubscriptionBudget { limit: Some(451), ..budget }.check_new_run(), Ok(()));
        assert_eq!(SubscriptionBudget { limit: None, ..budget }.check_new_run(), Ok(()), "limit not known yet");
        // The runs' room counts when a pick is checked, and an instrument picked last stops first.
        assert!(!budget.check_pick(&picked_banknifty()).fits());
        assert_eq!(budget.fitting_picks(), 2);
        assert_eq!(SubscriptionBudget { limit: Some(447), ..budget }.fitting_picks(), 1);
    }
}
