//! What the Market Data screen's price cards and the header's tickers show (rules P1-P4, P7 and H3; the approved
//! Market Data preview of 2026-12-14). Built on request from the price book and what the service publishes, outside
//! the service task, so a screen that asks every second never waits behind a login or a download. In memory only
//! (rule P8).

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::Serialize;

use domain::instruments::{
    ExpirySeries, Instrument, InstrumentKey, SpotSource, UnderlyingKind, stream_strikes, strike_window,
};
use domain::market_time::{MarketMoment, SPOT_CLOSE, TradingCalendar, ist_timestamp};
use domain::prices::{MAX_CLOCK_LEAD, SpotFreshness, spot_freshness};
use domain::strike::{LastTrade, PLAN_STRIKE_WINDOW_PERCENT, StrikeQuote, StrikeSettings, atm_strike, choose_strike};

use super::plan::spot_ref;
use super::prices::{FeedStats, PriceBook};
use crate::brokers::xts::quotes::Touchline;
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::instruments::daily::DayList;

/// Up to this age a spot shows as "Fresh"; older, up to 60 s, as "N s old" (the approved Spot prices card).
const FRESH_FOR: SignedDuration = SignedDuration::from_secs(10);
/// The PC clock counts as in step with the exchange while price times lead their arrival by at most 1 s; XTS gives
/// whole seconds, so an exact clock reads between -1 s and 0.
const CLOCK_IN_STEP_AHEAD: SignedDuration = SignedDuration::from_secs(1);
/// Price updates that arrive more than 2 s after their exchange time point at a fast PC clock or a slow feed.
const CLOCK_IN_STEP_LATE: SignedDuration = SignedDuration::from_secs(2);
/// The header spot the Stream card's "Last candle" is worked out from.
const CANDLE_SPOT: &str = "NIFTY 50";

/// A picked instrument as the price views need it; published by the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickWindow {
    pub key: InstrumentKey,
    pub kind: Option<UnderlyingKind>,
    pub spot: Option<SpotSource>,
    /// Where its option window was placed (rule P4); `None` until every strike of it streams (rule P5). It stays once
    /// the stream or the session is lost, so the screen keeps the last prices.
    pub placed_at: Option<Decimal>,
    /// Whether every strike of its window streams, or did when the stream was lost (rule P5).
    pub is_complete: bool,
}

/// What the views are built from.
#[derive(Clone, Copy)]
pub(super) struct ViewInput<'a> {
    pub now: Timestamp,
    pub calendar: &'a TradingCalendar,
    pub list: Option<&'a DayList>,
    pub header_spots: &'a [SpotSource],
    pub picks: &'a [PickWindow],
    pub prices: &'a PriceBook,
}

/// The Market Data screen's price cards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PricesView {
    pub at: Timestamp,
    pub market_open: bool,
    /// When the market opens next, while it is closed.
    pub next_open: Option<Timestamp>,
    pub feed: FeedView,
    /// The header's spots first, then the picked instruments' own spots.
    pub spots: Vec<SpotRow>,
    /// Each picked instrument whose option window streams, in pick order.
    pub windows: Vec<WindowView>,
}

/// The header's tickers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TickersView {
    pub at: Timestamp,
    pub market_open: bool,
    pub tickers: Vec<SpotRow>,
}

/// The Stream card's figures (rule H3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedView {
    /// When the last stream update arrived, on the PC clock.
    pub last_tick_at: Option<Timestamp>,
    pub updates_last_minute: u32,
    /// Nothing picked streams its window: only spots stream.
    pub spot_only: bool,
    /// Updates dropped as older or repeated (rule P6).
    pub dropped: u64,
    pub clock: ClockView,
    pub last_candle: Option<CandleView>,
}

/// The last finished 1-minute candle of NIFTY 50: the minute before the one its newest update falls in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CandleView {
    pub name: String,
    pub minute: Timestamp,
}

/// The PC clock against the exchange's price times (rule P7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ClockView {
    /// No price update in the last 10 s to compare with, as when the market is closed.
    NotChecked,
    /// Within 1 s of the exchange.
    Within,
    /// The PC clock is behind: price times run `seconds` ahead of it. More than 5 s: prices count as stale.
    Behind { seconds: i64, too_far: bool },
    /// Updates arrive `seconds` after their exchange time: the PC clock is ahead, or the feed is slow.
    Late { seconds: i64 },
}

/// One spot price (rule P1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpotRow {
    /// "NIFTY 50".
    pub name: String,
    /// "NSE" or "BSE".
    pub exchange: &'static str,
    /// "index" or "stock".
    pub kind: &'static str,
    /// Shown in the header.
    pub header: bool,
    /// The picked instruments it is the spot of.
    pub picked_for: Vec<String>,
    pub price: Option<Decimal>,
    pub close: Option<Decimal>,
    pub change: Option<Decimal>,
    /// Rounded to 2 decimals.
    pub change_percent: Option<Decimal>,
    /// The exchange time of its latest update.
    pub updated_at: Option<Timestamp>,
    pub state: SpotState,
}

/// How fresh a spot is (rules P3 and P7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SpotState {
    NoPrice,
    /// The market is closed: the price is the close.
    Closed,
    /// The first minute after the open, before the first update of the day.
    Opening,
    Fresh,
    /// Updated `seconds` ago: more than 10 s, at most 60 s.
    Aging {
        seconds: i64,
    },
    /// From 15:30 to 15:45: spot stands still while the options trade; this is its last price (brief ALG-24 N5).
    Ended,
    Stale,
    AheadOfClock,
}

/// A picked instrument's option window (rules P2 and P4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WindowView {
    pub exchange: &'static str,
    pub name: String,
    pub spot_name: String,
    pub spot: Option<Decimal>,
    pub spot_state: SpotState,
    /// Nearest first.
    pub expiries: Vec<ExpiryWindow>,
}

/// One expiry's window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExpiryWindow {
    pub expiry: Date,
    /// "new_trades", "expiring_today" or "expiring_next_trading_day".
    pub role: Option<&'static str>,
    /// New trades use this expiry today, so the rules would choose a strike in it.
    pub chooses: bool,
    /// The listed strike nearest to spot.
    pub atm: Option<Decimal>,
    /// The listed strikes at the ends of the 4% window around ATM.
    pub window_low: Option<Decimal>,
    pub window_high: Option<Decimal>,
    /// The listed strikes at the ends of what streams.
    pub streaming_low: Option<Decimal>,
    pub streaming_high: Option<Decimal>,
    pub strikes: u32,
    pub options: u32,
    /// The strike the rules would choose now; `None` when none qualifies or this expiry is not for new trades.
    pub chosen: Option<Decimal>,
    /// Every streamed strike, lowest first.
    pub rows: Vec<StrikeRowView>,
}

/// One streamed strike.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StrikeRowView {
    pub strike: Decimal,
    pub call: Option<TradeView>,
    pub put: Option<TradeView>,
    /// |CE LTP - PE LTP| whenever both prices are known; whether the rules may use it is in `verdict`.
    pub difference: Option<Decimal>,
    /// The strike choice's verdict (rules B1-B6, P2, P7), such as "chosen" or "put_too_old".
    pub verdict: &'static str,
}

/// An option's last trade: its price and the exchange time of the trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TradeView {
    pub price: Decimal,
    pub at: Timestamp,
}

pub(super) fn prices_view(input: &ViewInput<'_>) -> PricesView {
    let moment = input.calendar.moment(input.now);
    let market_open = moment.is_market_open();
    let feed = input.prices.feed(input.now);
    let spots = spot_rows(input, &moment);
    let windows: Vec<WindowView> = input.picks.iter().filter_map(|pick| window_view(input, &moment, pick)).collect();
    PricesView {
        at: input.now,
        market_open,
        next_open: (!market_open).then(|| input.calendar.next_open(input.now)),
        feed: feed_view(input, &feed, windows.is_empty()),
        spots,
        windows,
    }
}

pub(super) fn tickers_view(input: &ViewInput<'_>) -> TickersView {
    let moment = input.calendar.moment(input.now);
    let tickers =
        input.header_spots.iter().map(|spot| spot_row(input, &moment, spot, UnderlyingKind::Index, true)).collect();
    TickersView { at: input.now, market_open: moment.is_market_open(), tickers }
}

/// The PC clock from the price times of the last 10 s (rule P7).
pub fn clock_view(lead: Option<SignedDuration>) -> ClockView {
    let Some(lead) = lead else { return ClockView::NotChecked };
    if lead > CLOCK_IN_STEP_AHEAD {
        return ClockView::Behind { seconds: whole_seconds(lead), too_far: lead > MAX_CLOCK_LEAD };
    }
    if lead < -CLOCK_IN_STEP_LATE {
        return ClockView::Late { seconds: whole_seconds(-lead) };
    }
    ClockView::Within
}

/// Rounded to the nearest second.
fn whole_seconds(duration: SignedDuration) -> i64 {
    duration.round(jiff::Unit::Second).map_or_else(|_| duration.as_secs(), |rounded| rounded.as_secs())
}

/// A spot's freshness for the screens (rules P3 and P7).
pub fn spot_state(moment: &MarketMoment, touchline: Option<&Touchline>) -> SpotState {
    let Some(touchline) = touchline else { return SpotState::NoPrice };
    match spot_freshness(moment, touchline.updated_at) {
        SpotFreshness::MarketClosed => SpotState::Closed,
        SpotFreshness::Opening => SpotState::Opening,
        SpotFreshness::Ended => SpotState::Ended,
        SpotFreshness::Stale => SpotState::Stale,
        SpotFreshness::AheadOfClock => SpotState::AheadOfClock,
        SpotFreshness::Fresh => {
            let age = touchline.updated_at.map_or(SignedDuration::ZERO, |at| moment.at.duration_since(at));
            if age <= FRESH_FOR { SpotState::Fresh } else { SpotState::Aging { seconds: age.as_secs() } }
        }
    }
}

fn spot_rows(input: &ViewInput<'_>, moment: &MarketMoment) -> Vec<SpotRow> {
    let mut rows: Vec<SpotRow> =
        input.header_spots.iter().map(|spot| spot_row(input, moment, spot, UnderlyingKind::Index, true)).collect();
    for pick in input.picks {
        let Some(spot) = &pick.spot else { continue };
        let at = rows.iter().position(|row| row.exchange == spot.exchange.as_str() && row.name == spot.name);
        let index = at.unwrap_or_else(|| {
            rows.push(spot_row(input, moment, spot, pick.kind.unwrap_or(UnderlyingKind::Stock), false));
            rows.len() - 1
        });
        rows[index].picked_for.push(pick.key.name.clone());
    }
    rows
}

fn spot_row(
    input: &ViewInput<'_>,
    moment: &MarketMoment,
    spot: &SpotSource,
    kind: UnderlyingKind,
    header: bool,
) -> SpotRow {
    let touchline = input.prices.get(&spot_ref(spot));
    let price = touchline.as_ref().map(|t| t.last_price);
    let close = touchline.as_ref().and_then(|t| t.close).filter(|close| !close.is_zero());
    let change = price.zip(close).map(|(price, close)| price - close);
    let change_percent = change.zip(close).map(|(change, close)| (change / close * Decimal::ONE_HUNDRED).round_dp(2));
    SpotRow {
        name: spot.name.clone(),
        exchange: spot.exchange.as_str(),
        kind: kind.as_str(),
        header,
        picked_for: Vec::new(),
        price,
        close,
        change,
        change_percent,
        updated_at: touchline.as_ref().and_then(|t| t.updated_at),
        state: spot_state(moment, touchline.as_ref()),
    }
}

fn window_view(input: &ViewInput<'_>, moment: &MarketMoment, pick: &PickWindow) -> Option<WindowView> {
    let placed_at = pick.placed_at?;
    let spot = pick.spot.as_ref()?;
    let instrument = input.list?.list.get(&pick.key)?;
    let touchline = input.prices.get(&spot_ref(spot));
    let spot_price = touchline.as_ref().map(|t| t.last_price);
    let today = input.list.map_or(moment.date, |list| list.trading_day);
    let todays = instrument.todays_expiries(today, input.calendar);
    let expiries = todays
        .streamed()
        .into_iter()
        .filter_map(|expiry| {
            let series = instrument.expiries.get(&expiry)?;
            let chooses = todays.new_trades.is_some_and(|choice| choice.expiry == expiry);
            let role = todays.role(expiry, today).map(domain::instruments::ExpiryRole::as_str);
            Some(expiry_window(input, instrument, series, (placed_at, spot_price.unwrap_or(placed_at)), chooses, role))
        })
        .collect();
    Some(WindowView {
        exchange: pick.key.exchange.as_str(),
        name: pick.key.name.clone(),
        spot_name: spot.name.clone(),
        spot: spot_price,
        spot_state: spot_state(moment, touchline.as_ref()),
        expiries,
    })
}

fn expiry_window(
    input: &ViewInput<'_>,
    instrument: &Instrument,
    series: &ExpirySeries,
    (placed_at, spot): (Decimal, Decimal),
    chooses: bool,
    role: Option<&'static str>,
) -> ExpiryWindow {
    let strikes = series.listed_strikes();
    let streamed = stream_strikes(&strikes, placed_at, PLAN_STRIKE_WINDOW_PERCENT);
    let segment = Segment::fo(instrument.key.exchange);
    let trade = |contract: Option<&domain::instruments::OptionContract>| -> Option<LastTrade> {
        let touchline = input.prices.get(&InstrumentRef { segment, instrument_id: contract?.instrument_id })?;
        Some(LastTrade { price: touchline.last_price, at: touchline.last_traded_at? })
    };
    let quotes: Vec<StrikeQuote> = streamed
        .iter()
        .map(|strike| {
            let pair = series.strikes.get(strike);
            StrikeQuote {
                strike: *strike,
                call: trade(pair.and_then(|pair| pair.call.as_ref())),
                put: trade(pair.and_then(|pair| pair.put.as_ref())),
            }
        })
        .collect();
    let choice = choose_strike(spot, &quotes, input.now, &StrikeSettings::default());
    let atm = atm_strike(spot, strikes.iter().copied());
    let in_window: Vec<Decimal> = atm.map_or_else(Vec::new, |atm| {
        let window = strike_window(atm, PLAN_STRIKE_WINDOW_PERCENT);
        strikes.iter().filter(|strike| window.contains(*strike)).copied().collect()
    });
    let view = |trade: Option<LastTrade>| trade.map(|trade| TradeView { price: trade.price, at: trade.at });
    let rows = choice
        .rows
        .iter()
        .map(|row| StrikeRowView {
            strike: row.strike,
            call: view(row.call),
            put: view(row.put),
            difference: row.call.zip(row.put).map(|(call, put)| (call.price - put.price).abs()),
            verdict: row.verdict.as_str(),
        })
        .collect();
    ExpiryWindow {
        expiry: series.expiry,
        role,
        chooses,
        atm,
        window_low: in_window.first().copied(),
        window_high: in_window.last().copied(),
        streaming_low: streamed.first().copied(),
        streaming_high: streamed.last().copied(),
        strikes: u32::try_from(streamed.len()).unwrap_or(u32::MAX),
        options: series.options_at(streamed),
        chosen: choice.chosen.filter(|_| chooses),
        rows,
    }
}

fn feed_view(input: &ViewInput<'_>, feed: &FeedStats, spot_only: bool) -> FeedView {
    let last_candle = input.header_spots.iter().find(|spot| spot.name == CANDLE_SPOT).and_then(|spot| {
        let updated_at = input.prices.get(&spot_ref(spot))?.updated_at?;
        // The day's last candle ends at 15:30, also when the closing price comes some minutes later.
        let day = input.calendar.moment(updated_at).date;
        let second = updated_at.min(ist_timestamp(day, SPOT_CLOSE)).as_second();
        let minute = Timestamp::from_second(second - second.rem_euclid(60) - 60).ok()?;
        Some(CandleView { name: spot.name.clone(), minute })
    });
    FeedView {
        last_tick_at: feed.last_tick_at,
        updates_last_minute: feed.updates_last_minute,
        spot_only,
        dropped: input.prices.dropped(),
        clock: clock_view(feed.clock_lead),
        last_candle,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Time, date};
    use rust_decimal_macros::dec;

    use super::*;

    fn moment(time: &str) -> MarketMoment {
        TradingCalendar::default().moment(ist_timestamp(date(2026, 12, 14), time.parse::<Time>().unwrap()))
    }

    fn touchline(updated: &str) -> Touchline {
        Touchline {
            instrument: InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 },
            last_price: dec!(24238.65),
            last_traded_at: None,
            updated_at: Some(ist_timestamp(date(2026, 12, 14), updated.parse::<Time>().unwrap())),
            close: Some(dec!(24137.25)),
            bid: None,
            ask: None,
        }
    }

    #[test]
    fn p3_a_spot_shows_fresh_up_to_10_seconds_then_its_age_then_stale() {
        let price = touchline("11:24:31");
        assert_eq!(spot_state(&moment("11:24:35"), Some(&price)), SpotState::Fresh);
        assert_eq!(spot_state(&moment("11:25:12"), Some(&price)), SpotState::Aging { seconds: 41 });
        assert_eq!(spot_state(&moment("11:25:32"), Some(&price)), SpotState::Stale);
        assert_eq!(spot_state(&moment("15:45:00"), Some(&price)), SpotState::Closed);
        assert_eq!(spot_state(&moment("15:44:59"), Some(&touchline("15:29:59"))), SpotState::Ended, "brief ALG-24 N5");
        assert_eq!(spot_state(&moment("11:24:35"), None), SpotState::NoPrice);
    }

    #[test]
    fn p7_the_pc_clock_is_within_1_second_behind_by_more_or_updates_arrive_late() {
        assert_eq!(clock_view(None), ClockView::NotChecked);
        assert_eq!(clock_view(Some(SignedDuration::from_millis(-482))), ClockView::Within);
        assert_eq!(clock_view(Some(SignedDuration::from_secs(3))), ClockView::Behind { seconds: 3, too_far: false });
        assert_eq!(clock_view(Some(SignedDuration::from_secs(7))), ClockView::Behind { seconds: 7, too_far: true });
        assert_eq!(clock_view(Some(SignedDuration::from_millis(-4_200))), ClockView::Late { seconds: 4 });
    }
}
