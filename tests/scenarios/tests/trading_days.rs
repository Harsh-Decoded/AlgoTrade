//! Whole trading days and the plan's sample expiry week replayed through the trading rules (addendum G.2, G.4).

use domain::expiry::PLAN_ROLL_TIME;
use domain::hedge::HedgeSettings;
use domain::market_time::{TradingCalendar, ist_timestamp};
use domain::orders::{ContractSize, OptionType, OrderSide};
use domain::run::Leftover;
use domain::run::{
    IgnoreReason, Operation, OrderGate, PauseReason, RunEvent, RunState, RunStatus, SquareOffReason, Step, StepFailure,
    StopReason, TimedAction,
};
use domain::side::{Direction, Side};
use domain::watch::WatchSettings;
use jiff::civil::{Date, date, time};
use jiff::{SignedDuration, Timestamp};
use scenarios::{Input, Light, Outcome, Replay, Scenario};

const LONG: Direction = Direction::Long;
const SHORT: Direction = Direction::Short;
/// NIFTY in the plan's examples: lot 65; freeze quantity 1,801 as in the XTS documentation's example.
const NIFTY: ContractSize = ContractSize { lot_size: 65, freeze_quantity: 1801 };
/// The plan's sample expiry week (p.18): current expiry Tue 1 Dec 2026, next Tue 8 Dec 2026.
const EXPIRY: Date = date(2026, 12, 1);
const NEXT_EXPIRY: Date = date(2026, 12, 8);
const THU: Date = date(2026, 11, 26);
const FRI: Date = date(2026, 11, 27);
const MON: Date = date(2026, 11, 30);
const TUE: Date = EXPIRY;
const WED: Date = date(2026, 12, 2);

fn ist(day: Date, hour: i8, minute: i8, second: i8) -> Timestamp {
    ist_timestamp(day, time(hour, minute, second, 0))
}

/// ADC TF's watch defaults (plan p.10): red after 1 min 30 s, square off after 5 min.
fn adc_tf_watch() -> WatchSettings {
    WatchSettings { alert_after: SignedDuration::from_secs(90), square_off_after: SignedDuration::from_mins(5) }
}

/// EMA Band's watch defaults (plan p.10): red after 11 min, square off after 30 min.
fn ema_band_watch() -> WatchSettings {
    WatchSettings { alert_after: SignedDuration::from_mins(11), square_off_after: SignedDuration::from_mins(30) }
}

/// A NIFTY run of 77 lots (5,005 units, the plan's example) with the plan's default settings.
fn scenario(watch: Option<WatchSettings>) -> Scenario {
    Scenario {
        calendar: TradingCalendar::default(),
        expiries: vec![EXPIRY, NEXT_EXPIRY, date(2026, 12, 15)],
        contract: NIFTY,
        lots: 77,
        hedge: HedgeSettings::default(),
        roll_at: PLAN_ROLL_TIME,
        watch,
    }
}

fn message(day: Date, hour: i8, minute: i8, side: Side) -> (Timestamp, Input) {
    (ist(day, hour, minute, 0), Input::Message(side))
}

/// ADC TF's messages: one at every minute from `from` to `to`, both included, on `day`.
fn every_minute(day: Date, from: (i8, i8), to: (i8, i8), side: Side) -> Vec<(Timestamp, Input)> {
    let first = i16::from(from.0) * 60 + i16::from(from.1);
    let last = i16::from(to.0) * 60 + i16::from(to.1);
    (first..=last)
        .map(|minute| {
            let (hour, minute) = (i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap());
            message(day, hour, minute, side)
        })
        .collect()
}

/// EMA Band's messages for a whole day: each 10-minute candle close from 09:25 to 15:25, and the last candle's at
/// 15:30, when spot has just closed: it is still followed (brief ALG-24 N9).
fn ema_band_day(day: Date, side: Side) -> Vec<(Timestamp, Input)> {
    let mut messages: Vec<_> = (0..=36i16)
        .map(|candle| {
            let minute = 9 * 60 + 25 + 10 * candle;
            message(day, i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap(), side)
        })
        .collect();
    messages.push(message(day, 15, 30, side));
    messages
}

fn steps(outcome: &Outcome) -> Vec<(Timestamp, Step)> {
    outcome.sent().iter().map(|sent| (sent.at, sent.step)).collect()
}

fn count(outcome: &Outcome, event: RunEvent) -> usize {
    outcome.events().iter().filter(|(_, seen)| *seen == event).count()
}

#[test]
fn plan_example_the_app_starts_at_09_58_enters_long_at_the_10_00_close_reverses_at_10_41_and_squares_off_at_11_16() {
    // Plan p.8. The first message is the 10:00 candle's (received 10:01); Long until 10:40, Short from 10:41,
    // Flat from 11:16.
    let mut inputs = every_minute(THU, (10, 1), (10, 40), Side::Long);
    inputs.extend(every_minute(THU, (10, 41), (11, 15), Side::Short));
    inputs.extend(every_minute(THU, (11, 16), (11, 30), Side::Flat));
    let outcome = Replay::new(scenario(None), ist(THU, 9, 58, 0), inputs).until(ist(THU, 11, 30, 0));
    assert_eq!(
        steps(&outcome),
        [
            (ist(THU, 10, 1, 0), Step::OpenLegs(LONG)),
            (ist(THU, 10, 41, 0), Step::CloseLegs(LONG)),
            (ist(THU, 10, 41, 0), Step::OpenLegs(SHORT)),
            (ist(THU, 11, 16, 0), Step::CloseLegs(SHORT)),
        ]
    );
    assert_eq!(count(&outcome, RunEvent::SideAlreadyHeld), 39 + 34 + 14, "repeated sides change nothing");
    assert_eq!(outcome.run.state(), RunState::Flat);
}

#[test]
fn orders_go_buy_leg_first_split_below_the_freeze_quantity_in_the_expiry_of_the_day() {
    let inputs = [message(THU, 10, 1, Side::Long), message(THU, 10, 41, Side::Short)];
    let outcome = Replay::new(scenario(None), ist(THU, 9, 58, 0), inputs).until(ist(THU, 10, 45, 0));
    let sent = outcome.sent();
    let summary = |index: usize| -> Vec<(OptionType, OrderSide, u32, u32, u32)> {
        sent[index]
            .orders
            .iter()
            .map(|order| (order.leg.option, order.leg.side, order.number, order.lots, order.units))
            .collect()
    };
    use OptionType::{Call, Put};
    use OrderSide::{Buy, Sell};
    // Long: the whole Buy CE leg first, then Sell PE; 77 lots = 27 + 27 + 23 (1,800 units at most per order).
    assert_eq!(
        summary(0),
        [
            (Call, Buy, 1, 27, 1755),
            (Call, Buy, 2, 27, 1755),
            (Call, Buy, 3, 23, 1495),
            (Put, Sell, 1, 27, 1755),
            (Put, Sell, 2, 27, 1755),
            (Put, Sell, 3, 23, 1495),
        ]
    );
    assert_eq!(sent[0].expiry, Some(EXPIRY), "Thursday 26 Nov trades the 1 Dec expiry");
    // Squaring off the Long: buy back the sold PE first, then sell the CE.
    let close = summary(1);
    assert_eq!((close[0].0, close[0].1, close[3].0, close[3].1), (Put, Buy, Call, Sell));
    // Opening the Short: Buy PE first, then Sell CE.
    let open = summary(2);
    assert_eq!((open[0].0, open[0].1, open[3].0, open[3].1), (Put, Buy, Call, Sell));
}

#[test]
fn plan_example_signals_stop_at_13_02_red_at_13_03_30_green_at_13_05_and_nothing_is_traded() {
    // Plan p.10: ADC TF is Long; messages stop after 13:02 and come back at 13:05.
    let mut inputs = every_minute(THU, (13, 0), (13, 2), Side::Long);
    inputs.extend(every_minute(THU, (13, 5), (13, 10), Side::Long));
    let outcome = Replay::new(scenario(Some(adc_tf_watch())), ist(THU, 12, 59, 0), inputs).until(ist(THU, 13, 10, 0));
    assert_eq!(steps(&outcome), [(ist(THU, 13, 0, 0), Step::OpenLegs(LONG))], "only the first entry");
    assert_eq!(outcome.lights(), [(ist(THU, 13, 3, 30), Light::Red), (ist(THU, 13, 5, 0), Light::Green)]);
    assert_eq!(outcome.run.state(), RunState::Long, "the Long stays open");
}

#[test]
fn sample_expiry_week_hedges_every_night_and_rolls_at_13_30_on_expiry_day() {
    // Plan p.17-18: EMA Band Long from Thursday 26 Nov to Wednesday 2 Dec.
    let inputs: Vec<_> = [THU, FRI, MON, TUE, WED].into_iter().flat_map(|day| ema_band_day(day, Side::Long)).collect();
    let outcome = Replay::new(scenario(Some(ema_band_watch())), ist(THU, 9, 20, 0), inputs).until(ist(WED, 15, 45, 0));
    let sent: Vec<_> = outcome.sent().iter().map(|sent| (sent.at, sent.step, sent.expiry)).collect();
    let buy_hedge = Step::BuyHedge(LONG);
    assert_eq!(
        sent,
        [
            (ist(THU, 9, 25, 0), Step::OpenLegs(LONG), Some(EXPIRY)),
            (ist(THU, 15, 15, 0), buy_hedge, Some(EXPIRY)),
            (ist(FRI, 9, 16, 0), Step::SellHedge, None),
            (ist(FRI, 15, 15, 0), buy_hedge, Some(EXPIRY)),
            (ist(MON, 9, 16, 0), Step::SellHedge, None),
            (ist(MON, 15, 15, 0), buy_hedge, Some(NEXT_EXPIRY)),
            (ist(TUE, 9, 16, 0), Step::SellHedge, None),
            (ist(TUE, 13, 30, 0), Step::CloseLegs(LONG), None),
            (ist(TUE, 13, 30, 0), Step::OpenLegs(LONG), Some(NEXT_EXPIRY)),
            (ist(TUE, 15, 15, 0), buy_hedge, Some(NEXT_EXPIRY)),
            (ist(WED, 9, 16, 0), Step::SellHedge, None),
            (ist(WED, 15, 15, 0), buy_hedge, Some(NEXT_EXPIRY)),
        ]
    );
    assert!(outcome.lights().is_empty(), "every message arrived in time");
    assert_eq!(count(&outcome, RunEvent::MessageKept), 0, "each 15:30 message is read when it comes");
    assert_eq!(count(&outcome, RunEvent::Finished(Operation::Roll(LONG))), 1);
}

#[test]
fn n9_the_last_candles_message_reverses_the_run_the_same_evening_with_its_hedge() {
    // ADC TF's 15:29 candle says Short; TradingView sends it at 15:30:36. Nothing comes after it that day, and no
    // missing message is held against the run.
    let mut inputs = every_minute(THU, (15, 0), (15, 29), Side::Long);
    inputs.push((ist(THU, 15, 30, 36), Input::Message(Side::Short)));
    inputs.extend(every_minute(FRI, (9, 16), (9, 30), Side::Short));
    let outcome = Replay::new(scenario(Some(adc_tf_watch())), ist(THU, 14, 59, 0), inputs).until(ist(FRI, 9, 30, 0));
    let at_once = ist(THU, 15, 30, 36);
    assert_eq!(
        steps(&outcome),
        [
            (ist(THU, 15, 0, 0), Step::OpenLegs(LONG)),
            (ist(THU, 15, 15, 0), Step::BuyHedge(LONG)),
            (at_once, Step::CloseLegs(LONG)),
            (at_once, Step::SellHedge),
            (at_once, Step::OpenLegs(SHORT)),
            (at_once, Step::BuyHedge(SHORT)),
            (ist(FRI, 9, 16, 0), Step::SellHedge),
        ]
    );
    assert_eq!(count(&outcome, RunEvent::MessageKept), 0);
    assert!(outcome.lights().is_empty(), "the watch ends at 15:30");
    assert_eq!(outcome.run.state(), RunState::Short);
}

#[test]
fn n9_a_message_from_15_32_is_traded_at_09_15_and_last_nights_hedge_is_sold_at_09_16() {
    // ADC TF's 15:29 candle says Short, but its message is late: from 15:32 it waits for the next open.
    let mut inputs = every_minute(THU, (15, 0), (15, 29), Side::Long);
    inputs.push(message(THU, 15, 32, Side::Short));
    inputs.extend(every_minute(FRI, (9, 16), (9, 30), Side::Short));
    let outcome = Replay::new(scenario(Some(adc_tf_watch())), ist(THU, 14, 59, 0), inputs).until(ist(FRI, 9, 30, 0));
    assert_eq!(
        steps(&outcome),
        [
            (ist(THU, 15, 0, 0), Step::OpenLegs(LONG)),
            (ist(THU, 15, 15, 0), Step::BuyHedge(LONG)),
            (ist(FRI, 9, 15, 0), Step::CloseLegs(LONG)),
            (ist(FRI, 9, 15, 0), Step::OpenLegs(SHORT)),
            (ist(FRI, 9, 16, 0), Step::SellHedge),
        ]
    );
    assert!(outcome.events().contains(&(ist(THU, 15, 32, 0), RunEvent::MessageKept)));
    assert!(outcome.lights().is_empty());
    assert_eq!(outcome.run.state(), RunState::Short);
}

#[test]
fn missing_signals_after_15_15_square_off_the_legs_and_the_hedge_and_pause_the_run() {
    let mut inputs = every_minute(THU, (15, 0), (15, 16), Side::Long);
    inputs.extend(every_minute(THU, (15, 25), (15, 29), Side::Long));
    let outcome = Replay::new(scenario(Some(adc_tf_watch())), ist(THU, 14, 59, 0), inputs).until(ist(THU, 15, 29, 30));
    assert_eq!(
        steps(&outcome),
        [
            (ist(THU, 15, 0, 0), Step::OpenLegs(LONG)),
            (ist(THU, 15, 15, 0), Step::BuyHedge(LONG)),
            (ist(THU, 15, 21, 0), Step::CloseLegs(LONG)),
            (ist(THU, 15, 21, 0), Step::SellHedge),
        ]
    );
    assert_eq!(outcome.lights(), [(ist(THU, 15, 17, 30), Light::Red)]);
    assert_eq!(outcome.run.status(), RunStatus::Paused(PauseReason::SignalsMissing));
    assert_eq!(count(&outcome, RunEvent::MessageIgnored(IgnoreReason::RunPaused)), 5, "paused until resumed");
}

#[test]
fn max_loss_squares_off_and_stops_the_run_for_the_rest_of_the_day() {
    let inputs = [
        message(THU, 10, 1, Side::Long),
        (ist(THU, 11, 0, 10), Input::MaxLossReached),
        message(THU, 11, 1, Side::Short),
        message(THU, 11, 2, Side::Long),
    ];
    let outcome = Replay::new(scenario(None), ist(THU, 9, 58, 0), inputs).until(ist(THU, 15, 29, 30));
    assert_eq!(
        steps(&outcome),
        [(ist(THU, 10, 1, 0), Step::OpenLegs(LONG)), (ist(THU, 11, 0, 10), Step::CloseLegs(LONG))]
    );
    assert_eq!(outcome.run.status(), RunStatus::Stopped(StopReason::MaxLoss));
    assert_eq!(count(&outcome, RunEvent::MessageIgnored(IgnoreReason::RunStopped)), 2);
}

#[test]
fn q10_while_new_orders_are_stopped_an_opposite_signal_only_closes_and_nothing_new_opens() {
    let gate = OrderGate::NewOrdersStopped { hedge_buy: TimedAction::StillRuns, roll: TimedAction::StillRuns };
    let inputs = [
        message(THU, 10, 1, Side::Long),
        (ist(THU, 11, 0, 0), Input::Gate(gate)),
        message(THU, 11, 30, Side::Short),
        message(THU, 11, 31, Side::Short),
    ];
    let outcome = Replay::new(scenario(None), ist(THU, 9, 58, 0), inputs).until(ist(THU, 15, 29, 30));
    assert_eq!(
        steps(&outcome),
        [(ist(THU, 10, 1, 0), Step::OpenLegs(LONG)), (ist(THU, 11, 30, 0), Step::CloseLegs(LONG))],
        "no Short is opened and, holding nothing, no hedge at 15:15"
    );
    assert!(
        outcome.events().contains(&(
            ist(THU, 11, 30, 0),
            RunEvent::Finished(Operation::SquareOff(SquareOffReason::OppositeSignal))
        ))
    );
    assert_eq!(count(&outcome, RunEvent::MessageIgnored(IgnoreReason::NewOrdersStopped)), 1);
}

#[test]
fn a_failed_sell_leg_is_squared_off_and_the_run_pauses() {
    let inputs = [
        (ist(THU, 9, 59, 0), Input::FailNextStep(StepFailure::NotFilled(Leftover::BoughtLegOnly))),
        message(THU, 10, 1, Side::Long),
        message(THU, 10, 2, Side::Long),
    ];
    let outcome = Replay::new(scenario(None), ist(THU, 9, 58, 0), inputs).until(ist(THU, 10, 5, 0));
    assert_eq!(
        steps(&outcome),
        [(ist(THU, 10, 1, 0), Step::OpenLegs(LONG)), (ist(THU, 10, 1, 0), Step::CloseLoneLeg(LONG))]
    );
    assert_eq!(
        (outcome.run.state(), outcome.run.status()),
        (RunState::Flat, RunStatus::Paused(PauseReason::OrderFailed))
    );
    assert_eq!(count(&outcome, RunEvent::ClosingLoneLeg), 1);
    assert_eq!(count(&outcome, RunEvent::MessageIgnored(IgnoreReason::RunPaused)), 1);
}

#[test]
fn on_expiry_day_a_signal_before_13_30_moves_the_position_to_the_next_expiry_and_nothing_rolls() {
    // A Long opened on Friday 27 Nov sits in the 1 Dec expiry; on Tuesday 1 Dec at 11:00 the script says Short.
    let inputs = [message(FRI, 15, 0, Side::Long), message(TUE, 11, 0, Side::Short)];
    let outcome = Replay::new(scenario(None), ist(FRI, 14, 59, 0), inputs).until(ist(TUE, 15, 29, 30));
    let sent: Vec<_> = outcome.sent().iter().map(|sent| (sent.at, sent.step, sent.expiry)).collect();
    assert_eq!(
        sent,
        [
            (ist(FRI, 15, 0, 0), Step::OpenLegs(LONG), Some(EXPIRY)),
            (ist(FRI, 15, 15, 0), Step::BuyHedge(LONG), Some(EXPIRY)),
            (ist(MON, 9, 16, 0), Step::SellHedge, None),
            (ist(MON, 15, 15, 0), Step::BuyHedge(LONG), Some(NEXT_EXPIRY)),
            (ist(TUE, 9, 16, 0), Step::SellHedge, None),
            (ist(TUE, 11, 0, 0), Step::CloseLegs(LONG), None),
            (ist(TUE, 11, 0, 0), Step::OpenLegs(SHORT), Some(NEXT_EXPIRY)),
            (ist(TUE, 15, 15, 0), Step::BuyHedge(SHORT), Some(NEXT_EXPIRY)),
        ]
    );
    assert_eq!(count(&outcome, RunEvent::Started(Operation::Roll(SHORT))), 0, "nothing left in the 1 Dec expiry");
}
