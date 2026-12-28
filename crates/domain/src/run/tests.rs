//! Tests named after the rules they prove: brief ALG-4 rules A1-A13, C2-C3, E1-E5, F3 and G1, and the plan's safety
//! rules (docs/rules/trading-rules.txt lists them). The broker is pretended: each test reports fills or failures.

use jiff::civil::{Date, date, time};
use proptest::prelude::*;

use super::*;
use crate::expiry::PLAN_ROLL_TIME;
use crate::market_time::{TradingCalendar, ist_timestamp};

pub(super) const LONG: Direction = Direction::Long;
pub(super) const SHORT: Direction = Direction::Short;
pub(super) const OPEN: OrderGate = OrderGate::Open;
/// The plan's sample expiry week (p.18): the current expiry is Tue 1 Dec 2026, the next Tue 8 Dec 2026.
pub(super) const EXPIRY: Date = date(2026, 12, 1);
pub(super) const NEXT_EXPIRY: Date = date(2026, 12, 8);
/// Thu 26 Nov and Fri 27 Nov 2026: normal trading days of that week.
pub(super) const TODAY: Date = date(2026, 11, 26);
pub(super) const TOMORROW: Date = date(2026, 11, 27);

pub(super) fn on(day: Date, hour: i8, minute: i8) -> MarketMoment {
    TradingCalendar::default().moment(ist_timestamp(day, time(hour, minute, 0, 0)))
}

pub(super) fn at(hour: i8, minute: i8) -> MarketMoment {
    on(TODAY, hour, minute)
}

pub(super) fn hedge_on() -> HedgeSettings {
    HedgeSettings::default()
}

pub(super) fn hedge_off() -> HedgeSettings {
    HedgeSettings { mode: HedgeMode::Off, ..HedgeSettings::default() }
}

pub(super) fn stop_new_orders(hedge_buy: TimedAction, roll: TimedAction) -> OrderGate {
    OrderGate::NewOrdersStopped { hedge_buy, roll }
}

pub(super) fn side_of(direction: Direction) -> Side {
    match direction {
        Direction::Long => Side::Long,
        Direction::Short => Side::Short,
    }
}

/// The fill the broker reports when every order of `step` filled.
pub(super) fn fill_of(step: Step, expiry: Date) -> Filled {
    match step {
        Step::OpenLegs(_) => Filled::LegsOpened { expiry },
        Step::CloseLegs(_) => Filled::LegsClosed,
        Step::CloseLoneLeg(_) => Filled::LoneLegClosed,
        Step::BuyHedge(_) => Filled::HedgeBought,
        Step::SellHedge => Filled::HedgeSold,
        Step::CloseLeftovers => Filled::LeftoversClosed,
    }
}

/// Reports every step as filled, one after the other, until none is left. Returns the run, the steps in the order
/// they started and the last event.
pub(super) fn fill_all(transition: Transition, moment: &MarketMoment, expiry: Date) -> (Run, Vec<Step>, RunEvent) {
    let mut transition = transition;
    let mut steps = Vec::new();
    while let Some(step) = transition.start {
        steps.push(step);
        transition = transition.run.on_step_filled(fill_of(step, expiry), moment, &hedge_on(), OPEN);
    }
    (transition.run, steps, transition.event)
}

/// Reports the step in progress, and every step after it, as filled.
pub(super) fn finish(run: &Run, moment: &MarketMoment, expiry: Date) -> (Run, Vec<Step>, RunEvent) {
    let start = run.current_step();
    fill_all(
        Transition { run: run.clone(), event: RunEvent::NothingToDo(NothingReason::NothingToStop), start },
        moment,
        expiry,
    )
}

pub(super) fn fill(run: &Run, filled: Filled, moment: &MarketMoment) -> Transition {
    run.on_step_filled(filled, moment, &hedge_on(), OPEN)
}

/// A run holding `direction` in the 1 Dec expiry, entered at 10:00 on 26 Nov, without a hedge.
pub(super) fn holding(direction: Direction) -> Run {
    let (run, _, _) = fill_all(Run::new().on_signal(side_of(direction), &at(10, 0), OPEN), &at(10, 0), EXPIRY);
    run
}

/// A run holding `direction` and the hedge it bought at 15:15 on 26 Nov.
pub(super) fn holding_with_hedge(direction: Direction) -> Run {
    let (run, _, _) =
        fill_all(holding(direction).on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN), &at(15, 15), EXPIRY);
    run
}

/// A run whose `step` is in progress, reached by honest fills.
fn entering(direction: Direction) -> Run {
    Run::new().on_signal(side_of(direction), &at(10, 0), OPEN).run
}

fn needing_attention() -> Run {
    holding(LONG)
        .on_signal(Side::Short, &at(10, 41), OPEN)
        .run
        .on_step_failed(StepFailure::NotFilled(Leftover::Nothing))
        .run
}

#[test]
fn a1_state_and_status_names_are_stable() {
    let states = [
        RunState::Flat,
        RunState::EnteringLong,
        RunState::Long,
        RunState::EnteringShort,
        RunState::Short,
        RunState::SquaringOff,
        RunState::Reversing,
        RunState::Rolling,
        RunState::NeedsAttention,
    ];
    let names = [
        "flat",
        "entering_long",
        "long",
        "entering_short",
        "short",
        "squaring_off",
        "reversing",
        "rolling",
        "needs_attention",
    ];
    assert_eq!(states.map(RunState::as_str), names);
    assert_eq!(RunStatus::Following.as_str(), "following");
    assert_eq!(RunStatus::Paused(PauseReason::ByOwner).as_str(), "paused");
    assert_eq!(RunStatus::Stopped(StopReason::MaxLoss).as_str(), "stopped");
}

#[test]
fn a1_every_change_has_a_stable_event_name_and_reason() {
    let entering = Run::new().on_signal(Side::Long, &at(10, 0), OPEN);
    assert_eq!(entering.event.name(), "run.entering_long");
    let held = fill(&entering.run, Filled::LegsOpened { expiry: EXPIRY }, &at(10, 0));
    assert_eq!(held.event.name(), "run.held_long");
    let same = held.run.on_signal(Side::Long, &at(10, 1), OPEN);
    assert_eq!((same.event.name(), same.event.reason()), ("run.no_action", Some("same_side")));
    let reversing = held.run.on_signal(Side::Short, &at(10, 41), OPEN);
    assert_eq!(reversing.event.name(), "run.reversing_to_short");
    let ignored = reversing.run.on_signal(Side::Long, &at(10, 42), OPEN);
    assert_eq!((ignored.event.name(), ignored.event.reason()), ("run.message_ignored", Some("orders_pending")));
    let squaring_off = holding(LONG).on_signal(Side::Flat, &at(11, 16), OPEN);
    assert_eq!((squaring_off.event.name(), squaring_off.event.reason()), ("run.squaring_off", Some("flat_signal")));
    let flat = fill(&squaring_off.run, Filled::LegsClosed, &at(11, 16));
    assert_eq!((flat.event.name(), flat.event.reason()), ("run.flat", Some("flat_signal")));
    let kept = Run::new().on_signal(Side::Long, &at(15, 32), OPEN);
    assert_eq!((kept.event.name(), kept.event.reason()), ("run.message_kept", Some("market_closed")));
    assert_eq!(RunEvent::Started(Operation::Roll(LONG)).name(), "run.rolling");
    assert_eq!(RunEvent::Finished(Operation::Roll(SHORT)).name(), "run.held_short");
    assert_eq!(RunEvent::Started(Operation::BuyHedge).name(), "run.buying_hedge");
    assert_eq!(RunEvent::Finished(Operation::BuyHedge).name(), "run.hedge_held");
    assert_eq!(RunEvent::Finished(Operation::SellHedge).name(), "run.hedge_sold");
    assert_eq!(RunEvent::StepFailed(PauseReason::MarginShort).reason(), Some("margin_short"));
    assert_eq!(RunEvent::NeedsAttention(Attention::OrdersUnclear).reason(), Some("orders_unclear"));
}

/// One row of the match-the-side table: the run, what the script says, the event, the step started and the steps
/// planned after it.
type TableRow = (Run, Side, RunEvent, Option<Step>, &'static [Step]);

#[test]
fn a2_match_the_side_table_every_row() {
    let flat_signal = Operation::SquareOff(SquareOffReason::FlatSignal);
    let rows: [TableRow; 9] = [
        (Run::new(), Side::Long, RunEvent::Started(Operation::Enter(LONG)), Some(Step::OpenLegs(LONG)), &[]),
        (Run::new(), Side::Short, RunEvent::Started(Operation::Enter(SHORT)), Some(Step::OpenLegs(SHORT)), &[]),
        (Run::new(), Side::Flat, RunEvent::SideAlreadyHeld, None, &[]),
        (holding(LONG), Side::Long, RunEvent::SideAlreadyHeld, None, &[]),
        (
            holding(LONG),
            Side::Short,
            RunEvent::Started(Operation::Reverse(SHORT)),
            Some(Step::CloseLegs(LONG)),
            &[Step::OpenLegs(SHORT)],
        ),
        (holding(LONG), Side::Flat, RunEvent::Started(flat_signal), Some(Step::CloseLegs(LONG)), &[]),
        (
            holding(SHORT),
            Side::Long,
            RunEvent::Started(Operation::Reverse(LONG)),
            Some(Step::CloseLegs(SHORT)),
            &[Step::OpenLegs(LONG)],
        ),
        (holding(SHORT), Side::Short, RunEvent::SideAlreadyHeld, None, &[]),
        (holding(SHORT), Side::Flat, RunEvent::Started(flat_signal), Some(Step::CloseLegs(SHORT)), &[]),
    ];
    for (run, side, event, start, next) in rows {
        let held = run.state();
        let transition = run.on_signal(side, &at(10, 41), OPEN);
        assert_eq!(transition.event, event, "holds {held:?}, script says {side}");
        assert_eq!(transition.start, start, "holds {held:?}, script says {side}");
        assert_eq!(transition.run.next_steps(), next, "holds {held:?}, script says {side}");
        if start.is_none() {
            assert_eq!(transition.run, run, "no action changes nothing");
        }
    }
}

#[test]
fn a3_a_position_counts_as_held_only_once_the_broker_confirms_both_legs() {
    let entering = Run::new().on_signal(Side::Long, &at(10, 0), OPEN);
    assert_eq!(entering.run.state(), RunState::EnteringLong, "waiting for fills, not held");
    assert_eq!(entering.run.legs(), Legs::None);
    let held = fill(&entering.run, Filled::LegsOpened { expiry: EXPIRY }, &at(10, 0));
    assert_eq!(held.run.state(), RunState::Long);
    assert_eq!(held.run.legs(), Legs::Held { direction: LONG, expiry: EXPIRY });
    assert_eq!(held.event, RunEvent::Finished(Operation::Enter(LONG)));
    assert_eq!(held.start, None);
}

#[test]
fn a4_every_message_while_orders_are_in_progress_is_ignored_and_the_next_candle_is_matched() {
    let entering = entering(LONG);
    for side in [Side::Long, Side::Short, Side::Flat] {
        let transition = entering.on_signal(side, &at(10, 1), OPEN);
        assert_eq!(transition.event, RunEvent::MessageIgnored(IgnoreReason::OrdersPending), "{side}");
        assert_eq!(transition.run, entering, "{side} changes nothing");
        assert_eq!(transition.start, None);
    }
    let held = fill(&entering, Filled::LegsOpened { expiry: EXPIRY }, &at(10, 1)).run;
    let next_candle = held.on_signal(Side::Short, &at(10, 2), OPEN);
    assert_eq!(next_candle.event, RunEvent::Started(Operation::Reverse(SHORT)));
}

#[test]
fn a5_a_new_run_holds_nothing_and_opens_its_first_side_at_once() {
    let run = Run::new();
    assert_eq!(
        (run.state(), run.status(), run.legs(), run.hedge()),
        (RunState::Flat, RunStatus::Following, Legs::None, Hedge::None)
    );
    let transition = run.on_signal(Side::Short, &at(10, 0), OPEN);
    assert_eq!(transition.start, Some(Step::OpenLegs(SHORT)));
    assert_eq!(transition.run.state(), RunState::EnteringShort);
}

#[test]
fn plan_example_the_app_starts_after_the_signal_enters_long_at_the_10_00_close_then_reverses_and_squares_off() {
    // Plan p.8: ADC TF turned Long at 09:42; the app starts at 09:58 and waits for the first message.
    let run = Run::new();
    let first = run.on_signal(Side::Long, &at(10, 1), OPEN);
    assert_eq!(first.start, Some(Step::OpenLegs(LONG)), "10:00 candle close: Long orders at once");
    let (run, _, _) = fill_all(first, &at(10, 1), EXPIRY);
    for minute in 2..=40 {
        assert_eq!(run.on_signal(Side::Long, &at(10, minute), OPEN).event, RunEvent::SideAlreadyHeld, "10:{minute}");
    }
    let reverse = run.on_signal(Side::Short, &at(10, 41), OPEN);
    let (run, steps, event) = fill_all(reverse, &at(10, 41), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::OpenLegs(SHORT)], "10:41: square off Long, open Short");
    assert_eq!((run.state(), event), (RunState::Short, RunEvent::Finished(Operation::Reverse(SHORT))));
    let (run, steps, _) = fill_all(run.on_signal(Side::Flat, &at(11, 16), OPEN), &at(11, 16), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(SHORT)], "11:16: square off");
    assert_eq!(run.state(), RunState::Flat);
}

#[test]
fn a6_reverse_squares_off_waits_for_the_broker_then_opens_the_new_side() {
    let reversing = holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN);
    assert_eq!((reversing.start, reversing.run.state()), (Some(Step::CloseLegs(LONG)), RunState::Reversing));
    let closed = fill(&reversing.run, Filled::LegsClosed, &at(10, 41));
    assert_eq!(closed.event, RunEvent::StepFilled(Step::CloseLegs(LONG)));
    assert_eq!(closed.start, Some(Step::OpenLegs(SHORT)), "the new side opens only after the confirmation");
    assert_eq!((closed.run.legs(), closed.run.state()), (Legs::None, RunState::Reversing));
    let opened = fill(&closed.run, Filled::LegsOpened { expiry: EXPIRY }, &at(10, 42));
    assert_eq!(opened.event, RunEvent::Finished(Operation::Reverse(SHORT)));
    assert_eq!(opened.run.legs(), Legs::Held { direction: SHORT, expiry: EXPIRY });
}

#[test]
fn a6_a_square_off_that_is_not_confirmed_opens_nothing_and_needs_attention() {
    let reversing = holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN).run;
    for leftover in [Leftover::Nothing, Leftover::BoughtLegOnly, Leftover::Unclear] {
        let failed = reversing.on_step_failed(StepFailure::NotFilled(leftover));
        assert_eq!(failed.event, RunEvent::NeedsAttention(Attention::SquareOffNotConfirmed), "{leftover:?}");
        assert_eq!(failed.start, None, "nothing new is opened");
        assert_eq!(failed.run.state(), RunState::NeedsAttention);
        assert!(failed.event.alerts_owner());
    }
}

#[test]
fn a7_a_failed_sell_leg_squares_off_the_bought_leg_alerts_and_pauses() {
    let failed = entering(LONG).on_step_failed(StepFailure::NotFilled(Leftover::BoughtLegOnly));
    assert_eq!(failed.event, RunEvent::ClosingLoneLeg);
    assert!(failed.event.alerts_owner());
    assert_eq!(failed.start, Some(Step::CloseLoneLeg(LONG)));
    assert_eq!(failed.run.status(), RunStatus::Paused(PauseReason::OrderFailed));
    assert_eq!((failed.run.state(), failed.run.legs()), (RunState::SquaringOff, Legs::None));
    let closed = fill(&failed.run, Filled::LoneLegClosed, &at(10, 1));
    assert_eq!(closed.event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::LegFailed)));
    assert_eq!((closed.run.state(), closed.run.legs()), (RunState::Flat, Legs::None), "record: nothing");
    assert_eq!(closed.run.status(), RunStatus::Paused(PauseReason::OrderFailed));
    assert_eq!(
        closed.run.on_signal(Side::Long, &at(10, 2), OPEN).event,
        RunEvent::MessageIgnored(IgnoreReason::RunPaused)
    );
}

#[test]
fn a7_a_rejected_entry_with_nothing_filled_pauses_and_alerts() {
    let failed = entering(SHORT).on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!(failed.event, RunEvent::StepFailed(PauseReason::OrderFailed));
    assert!(failed.event.alerts_owner());
    assert_eq!(failed.start, None);
    assert_eq!(failed.run.status(), RunStatus::Paused(PauseReason::OrderFailed));
    assert_eq!(failed.run.state(), RunState::Flat);
}

#[test]
fn a7_a_lone_leg_that_cannot_be_squared_off_needs_attention() {
    let closing = entering(LONG).on_step_failed(StepFailure::NotFilled(Leftover::BoughtLegOnly)).run;
    let failed = closing.on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!(failed.event, RunEvent::NeedsAttention(Attention::LoneLegNotClosed));
    assert_eq!(failed.run.state(), RunState::NeedsAttention);
}

#[test]
fn a7_the_new_side_of_a_reverse_failing_leaves_the_run_flat_and_paused() {
    let opening =
        fill(&holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN).run, Filled::LegsClosed, &at(10, 41)).run;
    let failed = opening.on_step_failed(StepFailure::NotFilled(Leftover::BoughtLegOnly));
    assert_eq!(failed.start, Some(Step::CloseLoneLeg(SHORT)));
    let (run, _, event) = fill_all(failed, &at(10, 42), EXPIRY);
    assert_eq!(event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::LegFailed)));
    assert_eq!((run.state(), run.status()), (RunState::Flat, RunStatus::Paused(PauseReason::OrderFailed)));
}

#[test]
fn addendum_c9_entry_orders_that_filled_partly_or_whose_outcome_is_unknown_need_attention() {
    let failed = entering(LONG).on_step_failed(StepFailure::NotFilled(Leftover::Unclear));
    assert_eq!(failed.event, RunEvent::NeedsAttention(Attention::OrdersUnclear));
    assert_eq!(failed.start, None);
}

#[test]
fn a8_one_position_per_run_a_repeated_side_never_adds() {
    let run = holding(LONG);
    for minute in 1..=5 {
        let transition = run.on_signal(Side::Long, &at(11, minute), OPEN);
        assert_eq!((transition.event, transition.start), (RunEvent::SideAlreadyHeld, None));
        assert_eq!(transition.run, run);
    }
}

#[test]
fn a9_a_message_while_the_market_is_closed_is_kept_and_matched_at_the_next_open() {
    // A message of the day's last candle that comes too late to be traded: from 15:32 (brief ALG-24 N9).
    let run = holding(LONG);
    let calendar = TradingCalendar::default();
    let received = calendar.moment(ist_timestamp(TOMORROW, time(15, 32, 0, 0)));
    let kept = run.on_signal(Side::Short, &received, OPEN);
    assert_eq!((kept.event, kept.start), (RunEvent::MessageKept, None));
    assert_eq!(kept.run, run, "nothing is sent until the next open");
    for closed in [on(TOMORROW, 15, 44), on(date(2026, 11, 28), 11, 0), on(date(2026, 11, 30), 9, 14)] {
        assert_eq!(run.on_signal(Side::Short, &closed, OPEN).event, RunEvent::MessageKept, "{closed:?}");
    }
    let next_open = calendar.moment(calendar.next_open(received.at));
    assert_eq!((next_open.date, next_open.time), (date(2026, 11, 30), time(9, 15, 0, 0)));
    let matched = run.on_signal(Side::Short, &next_open, OPEN);
    assert_eq!(matched.event, RunEvent::Started(Operation::Reverse(SHORT)), "traded at 09:15 on Monday");
}

#[test]
fn n9_the_last_candles_message_is_traded_when_it_comes_and_a_reverse_changes_the_hedge_too() {
    // ADC TF's 15:29 candle ends at 15:30; its message came at 15:30:36 in the owner's log of 2026-12-23.
    let calendar = TradingCalendar::default();
    let received = calendar.moment(ist_timestamp(TODAY, time(15, 30, 36, 0)));
    let run = holding_with_hedge(LONG);
    let reverse = run.on_signal(Side::Short, &received, OPEN);
    assert_eq!(reverse.event, RunEvent::Started(Operation::Reverse(SHORT)));
    let later = calendar.moment(ist_timestamp(TODAY, time(15, 32, 20, 0)));
    let (reversed, steps, _) = fill_all(reverse, &later, EXPIRY);
    assert_eq!(
        steps,
        [Step::CloseLegs(LONG), Step::SellHedge, Step::OpenLegs(SHORT), Step::BuyHedge(SHORT)],
        "what has begun is finished, the new side's hedge with it"
    );
    assert_eq!(reversed.hedge(), Hedge::Held { protects: SHORT, bought_on: TODAY });
    assert_eq!(run.on_signal(Side::Long, &received, OPEN).event, RunEvent::SideAlreadyHeld);
    let flat = run.on_signal(Side::Flat, &received, OPEN);
    assert_eq!(flat.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::FlatSignal)));
}

#[test]
fn a10_a_paused_run_ignores_messages_but_keeps_its_roll_hedge_and_max_loss() {
    let paused = holding(LONG).pause();
    assert_eq!(paused.event, RunEvent::Paused(PauseReason::ByOwner));
    let run = paused.run;
    assert_eq!((run.state(), run.status()), (RunState::Long, RunStatus::Paused(PauseReason::ByOwner)));
    assert_eq!(run.on_signal(Side::Short, &at(11, 0), OPEN).event, RunEvent::MessageIgnored(IgnoreReason::RunPaused));
    assert_eq!(run.on_signals_missing().event, RunEvent::NothingToDo(NothingReason::NotFollowing), "watch is off");
    let roll = run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN);
    assert_eq!(roll.event, RunEvent::Started(Operation::Roll(LONG)), "a roll is not a signal");
    let hedge = run.on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN);
    assert_eq!(hedge.event, RunEvent::Started(Operation::BuyHedge));
    let max_loss = run.on_max_loss_reached();
    assert_eq!(max_loss.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::MaxLoss)));
    assert_eq!(max_loss.run.status(), RunStatus::Stopped(StopReason::MaxLoss));
    assert_eq!(run.pause().event, RunEvent::NothingToDo(NothingReason::NotFollowing), "already paused");
}

#[test]
fn a10_resume_waits_for_the_next_message_and_matches_it() {
    let paused = holding(LONG).pause().run;
    let resumed = paused.resume();
    assert_eq!((resumed.event, resumed.start), (RunEvent::Resumed, None));
    assert_eq!(resumed.run.status(), RunStatus::Following);
    let next = resumed.run.on_signal(Side::Short, &at(11, 0), OPEN);
    assert_eq!(next.event, RunEvent::Started(Operation::Reverse(SHORT)));
    assert_eq!(holding(LONG).resume().event, RunEvent::NothingToDo(NothingReason::NotPaused));
}

#[test]
fn a11_q10_while_new_orders_are_stopped_a_flat_signal_still_squares_off() {
    let gate = stop_new_orders(TimedAction::StillRuns, TimedAction::StillRuns);
    let transition = holding(LONG).on_signal(Side::Flat, &at(11, 0), gate);
    assert_eq!(transition.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::FlatSignal)));
    assert_eq!(transition.start, Some(Step::CloseLegs(LONG)));
}

#[test]
fn a11_q10_while_new_orders_are_stopped_an_opposite_signal_only_closes_the_old_position() {
    let gate = stop_new_orders(TimedAction::StillRuns, TimedAction::StillRuns);
    let transition = holding(LONG).on_signal(Side::Short, &at(11, 0), gate);
    assert_eq!(transition.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::OppositeSignal)));
    assert_eq!((transition.start, transition.run.next_steps()), (Some(Step::CloseLegs(LONG)), &[][..]));
    let closed = transition.run.on_step_filled(Filled::LegsClosed, &at(11, 0), &hedge_on(), gate);
    assert_eq!(closed.event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::OppositeSignal)));
    assert_eq!((closed.run.state(), closed.start), (RunState::Flat, None), "nothing new opens");
}

#[test]
fn a11_while_new_orders_are_stopped_a_run_holding_nothing_opens_nothing() {
    let gate = stop_new_orders(TimedAction::StillRuns, TimedAction::StillRuns);
    for side in [Side::Long, Side::Short] {
        let transition = Run::new().on_signal(side, &at(11, 0), gate);
        assert_eq!(transition.event, RunEvent::MessageIgnored(IgnoreReason::NewOrdersStopped), "{side}");
        assert_eq!(transition.start, None);
    }
}

#[test]
fn a11_while_new_orders_are_stopped_the_roll_and_the_hedge_buy_run_as_the_owner_chose() {
    let run = holding(LONG);
    let rolls_only = stop_new_orders(TimedAction::Stopped, TimedAction::StillRuns);
    assert_eq!(run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, rolls_only).start, Some(Step::CloseLegs(LONG)));
    assert_eq!(
        run.on_hedge_buy_time(&at(15, 15), &hedge_on(), rolls_only).event,
        RunEvent::NothingToDo(NothingReason::StoppedByOwnerChoice)
    );
    let hedges_only = stop_new_orders(TimedAction::StillRuns, TimedAction::Stopped);
    // PICK 39: with the rolls stopped, the roll time only squares off the expiring position.
    let squared = run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, hedges_only);
    assert_eq!(squared.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::NewOrdersStopped)));
    assert_eq!(squared.start, Some(Step::CloseLegs(LONG)));
    assert_eq!(squared.run.next_steps(), &[] as &[Step], "nothing new opens");
    assert_eq!(run.on_hedge_buy_time(&at(15, 15), &hedge_on(), hedges_only).start, Some(Step::BuyHedge(LONG)));
}

#[test]
fn a11_stopping_new_orders_during_a_reverse_drops_its_new_legs() {
    let reversing = holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN).run;
    let gate = stop_new_orders(TimedAction::StillRuns, TimedAction::StillRuns);
    let stopped = reversing.on_new_orders_stopped(gate);
    assert_eq!((stopped.event, stopped.start), (RunEvent::NewOrdersStopped, None));
    assert_eq!(stopped.run.current_step(), Some(Step::CloseLegs(LONG)), "the step in progress finishes");
    assert_eq!(stopped.run.next_steps(), &[][..]);
    assert_eq!(stopped.run.operation(), Some(Operation::SquareOff(SquareOffReason::NewOrdersStopped)));
    let closed = stopped.run.on_step_filled(Filled::LegsClosed, &at(10, 41), &hedge_on(), gate);
    assert_eq!(closed.event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::NewOrdersStopped)));
    assert_eq!(closed.run.state(), RunState::Flat);
}

#[test]
fn a11_stopping_new_orders_during_a_roll_keeps_it_only_if_the_owner_chose_so() {
    let rolling = holding(LONG).on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).run;
    let keeps_rolls = stop_new_orders(TimedAction::Stopped, TimedAction::StillRuns);
    assert_eq!(rolling.on_new_orders_stopped(keeps_rolls).event, RunEvent::NothingToDo(NothingReason::NothingToStop));
    let stops_rolls = stop_new_orders(TimedAction::StillRuns, TimedAction::Stopped);
    let stopped = rolling.on_new_orders_stopped(stops_rolls);
    assert_eq!(stopped.run.next_steps(), &[][..], "the new expiry's legs are dropped");
    assert_eq!(stopped.run.operation(), Some(Operation::SquareOff(SquareOffReason::NewOrdersStopped)));
    assert_eq!(
        Run::new().on_new_orders_stopped(stops_rolls).event,
        RunEvent::NothingToDo(NothingReason::NothingToStop)
    );
    assert_eq!(rolling.on_new_orders_stopped(OPEN).event, RunEvent::NothingToDo(NothingReason::NothingToStop));
}

#[test]
fn a11_stop_and_square_off_closes_the_legs_and_the_hedge_then_the_run_stays_stopped() {
    let stopping = holding_with_hedge(LONG).stop_and_square_off();
    assert_eq!(stopping.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::ByOwner)));
    assert_eq!(stopping.run.status(), RunStatus::Stopped(StopReason::ByOwner));
    let (run, steps, event) = fill_all(stopping, &at(15, 20), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::SellHedge], "legs first, then the hedge");
    assert_eq!(event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::ByOwner)));
    assert_eq!((run.state(), run.legs(), run.hedge()), (RunState::Flat, Legs::None, Hedge::None));
    assert_eq!(run.on_signal(Side::Long, &at(15, 21), OPEN).event, RunEvent::MessageIgnored(IgnoreReason::RunStopped));
    assert_eq!(run.stop_and_square_off().event, RunEvent::NothingToDo(NothingReason::AlreadyStopped));
    assert_eq!(run.on_max_loss_reached().event, RunEvent::NothingToDo(NothingReason::AlreadyStopped));
    assert_eq!(run.resume().event, RunEvent::NothingToDo(NothingReason::NotPaused), "a stopped run is not resumed");
    assert_eq!(run.pause().event, RunEvent::NothingToDo(NothingReason::NotFollowing));
}

#[test]
fn a11_stop_and_square_off_on_a_run_holding_nothing_just_stops() {
    let stopped = Run::new().stop_and_square_off();
    assert_eq!((stopped.event, stopped.start), (RunEvent::Stopped(StopReason::ByOwner), None));
    assert_eq!(stopped.run.status(), RunStatus::Stopped(StopReason::ByOwner));
}

#[test]
fn a11_stop_and_square_off_during_an_entry_lets_the_entry_fill_then_closes_it() {
    let stopping = entering(LONG).stop_and_square_off();
    assert_eq!((stopping.event, stopping.start), (RunEvent::Stopped(StopReason::ByOwner), None));
    assert_eq!(stopping.run.current_step(), Some(Step::OpenLegs(LONG)), "half-sent orders are not recalled");
    assert_eq!(stopping.run.next_steps(), &[Step::CloseLegs(LONG)][..]);
    let opened = fill(&stopping.run, Filled::LegsOpened { expiry: EXPIRY }, &at(10, 0));
    assert_eq!((opened.event, opened.start), (RunEvent::StepFilled(Step::OpenLegs(LONG)), Some(Step::CloseLegs(LONG))));
    assert_eq!(opened.run.state(), RunState::SquaringOff);
    let closed = fill(&opened.run, Filled::LegsClosed, &at(10, 1));
    assert_eq!(closed.event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::ByOwner)));
}

#[test]
fn a11_a_stop_during_a_hedge_buy_that_then_fails_still_squares_off_the_legs() {
    let buying = holding(LONG).on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).run;
    let stopping = buying.stop_and_square_off().run;
    assert_eq!(stopping.next_steps(), &[Step::CloseLegs(LONG), Step::SellHedge][..]);
    let failed = stopping.on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!(failed.event, RunEvent::StepFailed(PauseReason::OrderFailed));
    assert_eq!(failed.run.status(), RunStatus::Stopped(StopReason::ByOwner), "a stopped run stays stopped");
    assert_eq!(failed.start, Some(Step::CloseLegs(LONG)));
    assert_eq!(failed.run.next_steps(), &[][..], "no hedge was bought, so none is sold");
    let (run, _, event) = fill_all(failed, &at(15, 16), EXPIRY);
    assert_eq!(event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::ByOwner)));
    assert_eq!((run.legs(), run.hedge()), (Legs::None, Hedge::None));
}

#[test]
fn a13_every_side_is_used_as_received_a_repeated_flat_changes_nothing() {
    // EMA Band's profit-lock Flat is a plain Flat: it squares off, and further Flats change nothing.
    let (run, steps, _) = fill_all(holding(SHORT).on_signal(Side::Flat, &at(12, 0), OPEN), &at(12, 0), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(SHORT)]);
    for minute in [10, 20, 30] {
        assert_eq!(run.on_signal(Side::Flat, &at(12, minute), OPEN).event, RunEvent::SideAlreadyHeld);
    }
}

#[test]
fn c2_on_expiry_day_at_13_30_a_position_still_in_the_expiring_contract_rolls_to_the_next_expiry() {
    let run = holding(LONG);
    assert_eq!(
        run.on_roll_time(&on(EXPIRY, 13, 29), PLAN_ROLL_TIME, OPEN).event,
        RunEvent::NothingToDo(NothingReason::NotDue)
    );
    let rolling = run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN);
    assert_eq!(rolling.event, RunEvent::Started(Operation::Roll(LONG)));
    assert_eq!((rolling.start, rolling.run.next_steps()), (Some(Step::CloseLegs(LONG)), &[Step::OpenLegs(LONG)][..]));
    assert_eq!(rolling.run.state(), RunState::Rolling);
    let closed = fill(&rolling.run, Filled::LegsClosed, &on(EXPIRY, 13, 30));
    assert_eq!((closed.start, closed.run.state()), (Some(Step::OpenLegs(LONG)), RunState::Rolling));
    let rolled = fill(&closed.run, Filled::LegsOpened { expiry: NEXT_EXPIRY }, &on(EXPIRY, 13, 31));
    assert_eq!(rolled.event, RunEvent::Finished(Operation::Roll(LONG)), "same direction: a roll is not a signal");
    assert_eq!(rolled.run.legs(), Legs::Held { direction: LONG, expiry: NEXT_EXPIRY });
    assert_eq!(
        rolled.run.on_roll_time(&on(EXPIRY, 13, 32), PLAN_ROLL_TIME, OPEN).event,
        RunEvent::NothingToDo(NothingReason::NotDue),
        "already in the next expiry"
    );
}

#[test]
fn c2_the_roll_waits_for_its_day_its_time_and_orders_in_progress() {
    let run = holding(SHORT);
    let not_due = RunEvent::NothingToDo(NothingReason::NotDue);
    assert_eq!(run.on_roll_time(&on(date(2026, 11, 30), 13, 30), PLAN_ROLL_TIME, OPEN).event, not_due, "day before");
    assert_eq!(run.on_roll_time(&on(EXPIRY, 15, 30), PLAN_ROLL_TIME, OPEN).event, not_due, "it no longer trades");
    assert_eq!(run.on_roll_time(&on(EXPIRY, 14, 45), PLAN_ROLL_TIME, OPEN).start, Some(Step::CloseLegs(SHORT)), "late");
    let custom = time(14, 0, 0, 0);
    assert_eq!(run.on_roll_time(&on(EXPIRY, 13, 30), custom, OPEN).event, not_due, "roll time is a run setting");
    assert_eq!(
        Run::new().on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).event,
        RunEvent::NothingToDo(NothingReason::NothingHeld)
    );
    let squaring_off = run.on_signal(Side::Flat, &on(EXPIRY, 13, 29), OPEN).run;
    assert_eq!(
        squaring_off.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).event,
        RunEvent::NothingToDo(NothingReason::OrdersPending)
    );
}

#[test]
fn c3_a_signal_before_13_30_on_expiry_day_squares_off_the_expiring_position_then_opens_in_the_next_expiry() {
    let reverse = holding(LONG).on_signal(Side::Short, &on(EXPIRY, 11, 0), OPEN);
    assert_eq!(reverse.start, Some(Step::CloseLegs(LONG)));
    // The engine opens the new legs in the expiry a new trade uses today: on expiry day, the next one (rule C1).
    let calendar = TradingCalendar::default();
    let expiry = crate::expiry::expiry_for_new_trade(EXPIRY, &[EXPIRY, NEXT_EXPIRY], &calendar).map(|c| c.expiry);
    assert_eq!(expiry, Some(NEXT_EXPIRY));
    let (run, steps, _) = fill_all(reverse, &on(EXPIRY, 11, 0), NEXT_EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::OpenLegs(SHORT)]);
    assert_eq!(run.legs(), Legs::Held { direction: SHORT, expiry: NEXT_EXPIRY });
    assert_eq!(
        run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).event,
        RunEvent::NothingToDo(NothingReason::NotDue),
        "nothing left to roll"
    );
}

#[test]
fn e1_from_15_15_a_run_holding_a_position_buys_its_hedge() {
    let run = holding(LONG);
    assert_eq!(
        run.on_hedge_buy_time(&at(15, 14), &hedge_on(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::NotDue)
    );
    let buying = run.on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN);
    assert_eq!((buying.event, buying.start), (RunEvent::Started(Operation::BuyHedge), Some(Step::BuyHedge(LONG))));
    assert_eq!(buying.run.state(), RunState::Long, "a pending hedge order does not change the position");
    let bought = fill(&buying.run, Filled::HedgeBought, &at(15, 15));
    assert_eq!(bought.event, RunEvent::Finished(Operation::BuyHedge));
    assert_eq!(bought.run.hedge(), Hedge::Held { protects: LONG, bought_on: TODAY });
    assert_eq!(
        bought.run.on_hedge_buy_time(&at(15, 16), &hedge_on(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::HedgeHeld)
    );
    assert_eq!(holding(SHORT).on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).start, Some(Step::BuyHedge(SHORT)));
}

#[test]
fn e1_no_hedge_without_a_position_with_the_hedge_off_or_after_the_close() {
    assert_eq!(
        Run::new().on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::NothingHeld)
    );
    let run = holding(LONG);
    assert_eq!(
        run.on_hedge_buy_time(&at(15, 15), &hedge_off(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::HedgeOff)
    );
    assert_eq!(
        run.on_hedge_buy_time(&at(15, 30), &hedge_on(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::NotDue)
    );
    let custom = HedgeSettings { buy_at: time(15, 0, 0, 0), ..HedgeSettings::default() };
    assert_eq!(run.on_hedge_buy_time(&at(15, 0), &custom, OPEN).start, Some(Step::BuyHedge(LONG)), "a run setting");
}

#[test]
fn e3_last_nights_hedge_is_sold_at_09_16_the_next_trading_day() {
    let run = holding_with_hedge(LONG);
    let not_due = RunEvent::NothingToDo(NothingReason::NotDue);
    assert_eq!(run.on_hedge_sell_time(&on(TOMORROW, 9, 15), &hedge_on()).event, not_due);
    let selling = run.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on());
    assert_eq!((selling.event, selling.start), (RunEvent::Started(Operation::SellHedge), Some(Step::SellHedge)));
    let sold = fill(&selling.run, Filled::HedgeSold, &on(TOMORROW, 9, 16));
    assert_eq!(sold.event, RunEvent::Finished(Operation::SellHedge));
    assert_eq!((sold.run.hedge(), sold.run.legs().direction()), (Hedge::None, Some(LONG)), "the position stays");
    assert_eq!(
        run.on_hedge_sell_time(&at(15, 20), &hedge_on()).event,
        RunEvent::NothingToDo(NothingReason::NoOvernightHedge),
        "today's hedge is held overnight"
    );
    let weekend = on(date(2026, 11, 28), 9, 16);
    assert_eq!(run.on_hedge_sell_time(&weekend, &hedge_on()).event, not_due, "only on trading days");
}

#[test]
fn e3_the_09_16_sale_runs_even_while_the_run_is_paused() {
    let paused = holding_with_hedge(LONG).pause().run;
    assert_eq!(paused.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).start, Some(Step::SellHedge));
}

#[test]
fn e3_the_09_16_sale_waits_for_orders_in_progress() {
    // A 09:15 reverse is still filling at 09:16: the sale follows it.
    let reversing = holding_with_hedge(LONG).on_signal(Side::Short, &on(TOMORROW, 9, 15), OPEN).run;
    let queued = reversing.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on());
    assert_eq!((queued.event, queued.start), (RunEvent::HedgeSaleQueued, None));
    assert_eq!(queued.run.next_steps(), &[Step::OpenLegs(SHORT), Step::SellHedge][..]);
    assert_eq!(
        queued.run.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).event,
        RunEvent::NothingToDo(NothingReason::OrdersPending),
        "queued once"
    );
    let (run, steps, event) = finish(&queued.run, &on(TOMORROW, 9, 16), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::OpenLegs(SHORT), Step::SellHedge]);
    assert_eq!(event, RunEvent::Finished(Operation::Reverse(SHORT)));
    assert_eq!((run.state(), run.hedge()), (RunState::Short, Hedge::None));
}

#[test]
fn e4_pick_5_after_15_15_a_reverse_swaps_the_hedge_old_legs_old_hedge_new_legs_new_hedge() {
    let reverse = holding_with_hedge(LONG).on_signal(Side::Short, &at(15, 20), OPEN);
    let (run, steps, event) = fill_all(reverse, &at(15, 20), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::SellHedge, Step::OpenLegs(SHORT), Step::BuyHedge(SHORT)]);
    assert_eq!(event, RunEvent::Finished(Operation::Reverse(SHORT)));
    assert_eq!(run.hedge(), Hedge::Held { protects: SHORT, bought_on: TODAY });
}

#[test]
fn e4_after_15_15_a_move_to_flat_sells_the_hedge() {
    let (run, steps, _) =
        fill_all(holding_with_hedge(SHORT).on_signal(Side::Flat, &at(15, 25), OPEN), &at(15, 25), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(SHORT), Step::SellHedge]);
    assert_eq!((run.state(), run.hedge()), (RunState::Flat, Hedge::None));
}

#[test]
fn e4_after_15_15_a_new_entry_buys_its_hedge_once_its_legs_are_filled() {
    let entering = Run::new().on_signal(Side::Long, &at(15, 20), OPEN);
    let opened = fill(&entering.run, Filled::LegsOpened { expiry: EXPIRY }, &at(15, 20));
    assert_eq!((opened.event, opened.start), (RunEvent::StepFilled(Step::OpenLegs(LONG)), Some(Step::BuyHedge(LONG))));
    assert_eq!(opened.run.state(), RunState::Long, "the legs are filled");
    let bought = fill(&opened.run, Filled::HedgeBought, &at(15, 21));
    assert_eq!(bought.event, RunEvent::Finished(Operation::Enter(LONG)));
    assert_eq!(bought.run.hedge(), Hedge::Held { protects: LONG, bought_on: TODAY });
}

#[test]
fn e4_before_15_15_or_with_the_hedge_off_an_entry_buys_no_hedge() {
    let (_, steps, _) = fill_all(Run::new().on_signal(Side::Long, &at(15, 14), OPEN), &at(15, 14), EXPIRY);
    assert_eq!(steps, [Step::OpenLegs(LONG)]);
    let entering = Run::new().on_signal(Side::Long, &at(15, 20), OPEN).run;
    let opened = entering.on_step_filled(Filled::LegsOpened { expiry: EXPIRY }, &at(15, 20), &hedge_off(), OPEN);
    assert_eq!((opened.event, opened.start), (RunEvent::Finished(Operation::Enter(LONG)), None));
}

#[test]
fn e5_a_change_at_the_09_15_open_does_not_touch_last_nights_hedge() {
    let run = holding_with_hedge(LONG);
    let reverse = run.on_signal(Side::Short, &on(TOMORROW, 9, 15), OPEN);
    assert_eq!(reverse.run.next_steps(), &[Step::OpenLegs(SHORT)][..], "no hedge sale in the reverse");
    let flat = run.on_signal(Side::Flat, &on(TOMORROW, 9, 15), OPEN);
    let (after_flat, steps, _) = fill_all(flat, &on(TOMORROW, 9, 15), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG)]);
    assert_eq!(after_flat.hedge(), Hedge::Held { protects: LONG, bought_on: TODAY }, "sold at 09:16 as usual");
    assert_eq!(after_flat.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).start, Some(Step::SellHedge));
}

#[test]
fn f3_missing_signals_square_off_the_legs_and_the_hedge_pause_and_alert() {
    let transition = holding_with_hedge(LONG).on_signals_missing();
    assert_eq!(transition.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::SignalsMissing)));
    assert!(transition.event.alerts_owner());
    assert_eq!(transition.run.status(), RunStatus::Paused(PauseReason::SignalsMissing));
    let (run, steps, _) = fill_all(transition, &at(15, 25), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG), Step::SellHedge]);
    assert_eq!((run.state(), run.status()), (RunState::Flat, RunStatus::Paused(PauseReason::SignalsMissing)));
    assert_eq!(run.on_signal(Side::Long, &at(15, 26), OPEN).event, RunEvent::MessageIgnored(IgnoreReason::RunPaused));
}

#[test]
fn f3_missing_signals_with_nothing_held_pause_and_alert() {
    let transition = Run::new().on_signals_missing();
    assert_eq!((transition.event, transition.start), (RunEvent::Paused(PauseReason::SignalsMissing), None));
    assert!(transition.event.alerts_owner());
}

#[test]
fn f3_the_missing_signal_square_off_waits_for_orders_in_progress() {
    assert_eq!(entering(LONG).on_signals_missing().event, RunEvent::NothingToDo(NothingReason::OrdersPending));
}

#[test]
fn g1_max_loss_squares_off_everything_including_the_hedge_and_stops() {
    let transition = holding_with_hedge(SHORT).on_max_loss_reached();
    assert_eq!(transition.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::MaxLoss)));
    assert!(transition.event.alerts_owner());
    assert_eq!(transition.run.status(), RunStatus::Stopped(StopReason::MaxLoss));
    let (run, steps, event) = fill_all(transition, &at(15, 25), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(SHORT), Step::SellHedge]);
    assert_eq!(event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::MaxLoss)));
    assert_eq!(
        run.on_hedge_buy_time(&at(15, 26), &hedge_on(), OPEN).event,
        RunEvent::NothingToDo(NothingReason::RunStopped)
    );
}

#[test]
fn g1_max_loss_during_orders_squares_off_once_they_finish() {
    let reversing = holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN).run;
    let stopping = reversing.on_max_loss_reached();
    assert_eq!((stopping.event, stopping.start), (RunEvent::Stopped(StopReason::MaxLoss), None));
    assert!(stopping.event.alerts_owner());
    assert_eq!(stopping.run.next_steps(), &[][..], "the new side is not opened");
    let (run, steps, event) = finish(&stopping.run, &at(10, 41), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(LONG)]);
    assert_eq!(
        (run.state(), event),
        (RunState::Flat, RunEvent::Finished(Operation::SquareOff(SquareOffReason::MaxLoss)))
    );
}

#[test]
fn safety_rule_1_margin_short_sends_nothing_alerts_and_pauses() {
    let entry = entering(LONG).on_step_failed(StepFailure::MarginShort);
    assert_eq!(entry.event, RunEvent::StepFailed(PauseReason::MarginShort));
    assert!(entry.event.alerts_owner());
    assert_eq!((entry.run.status(), entry.run.state()), (RunStatus::Paused(PauseReason::MarginShort), RunState::Flat));
    let reverse = holding(LONG).on_signal(Side::Short, &at(10, 41), OPEN).run.on_step_failed(StepFailure::MarginShort);
    assert_eq!(reverse.run.state(), RunState::Long, "checked before the reverse: the Long is kept");
    assert_eq!(reverse.run.status(), RunStatus::Paused(PauseReason::MarginShort));
    let roll = holding(LONG).on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).run;
    assert_eq!(
        roll.on_step_failed(StepFailure::MarginShort).run.legs(),
        Legs::Held { direction: LONG, expiry: EXPIRY }
    );
    let hedge =
        holding(LONG).on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).run.on_step_failed(StepFailure::MarginShort);
    assert_eq!((hedge.run.hedge(), hedge.run.status()), (Hedge::None, RunStatus::Paused(PauseReason::MarginShort)));
}

#[test]
fn a_margin_report_for_a_plain_square_off_needs_attention() {
    let squaring_off = holding(LONG).on_signal(Side::Flat, &at(11, 0), OPEN).run;
    assert_eq!(
        squaring_off.on_step_failed(StepFailure::MarginShort).event,
        RunEvent::NeedsAttention(Attention::UnexpectedReport)
    );
}

#[test]
fn hedge_orders_that_fail_pause_when_nothing_was_bought_and_otherwise_need_attention() {
    let buying = holding(LONG).on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).run;
    let nothing = buying.on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!(nothing.event, RunEvent::StepFailed(PauseReason::OrderFailed));
    assert_eq!((nothing.run.state(), nothing.run.hedge()), (RunState::Long, Hedge::None), "the position is kept");
    let unclear = buying.on_step_failed(StepFailure::NotFilled(Leftover::Unclear));
    assert_eq!(unclear.event, RunEvent::NeedsAttention(Attention::HedgeNotConfirmed));
    let selling = holding_with_hedge(LONG).on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).run;
    let unsold = selling.on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!(unsold.event, RunEvent::NeedsAttention(Attention::HedgeNotConfirmed));
}

#[test]
fn a_queued_hedge_sale_still_runs_when_the_entry_before_it_fails() {
    // The run is flat and still holds last night's hedge: the Flat at 09:15 left it alone (rule E5).
    let flat_at_open = holding_with_hedge(LONG).on_signal(Side::Flat, &on(TOMORROW, 9, 15), OPEN);
    let flat = fill_all(flat_at_open, &on(TOMORROW, 9, 15), EXPIRY).0;
    let entering = flat.on_signal(Side::Short, &on(TOMORROW, 9, 15), OPEN).run;
    let queued = entering.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).run;
    let failed = queued.on_step_failed(StepFailure::NotFilled(Leftover::Nothing));
    assert_eq!((failed.event, failed.start), (RunEvent::StepFailed(PauseReason::OrderFailed), Some(Step::SellHedge)));
    assert_eq!(failed.run.operation(), Some(Operation::SellHedge));
    let sold = fill(&failed.run, Filled::HedgeSold, &on(TOMORROW, 9, 17));
    assert_eq!((sold.event, sold.run.hedge()), (RunEvent::Finished(Operation::SellHedge), Hedge::None));
}

#[test]
fn reports_the_run_did_not_expect_need_attention() {
    let unexpected = RunEvent::NeedsAttention(Attention::UnexpectedReport);
    assert_eq!(fill(&holding(LONG), Filled::LegsClosed, &at(11, 0)).event, unexpected, "no orders in progress");
    assert_eq!(fill(&entering(LONG), Filled::HedgeSold, &at(10, 0)).event, unexpected, "another step's fill");
    assert_eq!(holding(LONG).on_step_failed(StepFailure::MarginShort).event, unexpected);
}

#[test]
fn addendum_c13_a_run_that_needs_attention_acts_on_nothing_until_checked() {
    let run = needing_attention();
    assert_eq!(run.attention(), Some(Attention::SquareOffNotConfirmed));
    assert_eq!(
        run.on_signal(Side::Long, &at(11, 0), OPEN).event,
        RunEvent::MessageIgnored(IgnoreReason::NeedsAttention)
    );
    let skipped = RunEvent::NothingToDo(NothingReason::NeedsAttention);
    assert_eq!(run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN).event, skipped);
    assert_eq!(run.on_hedge_buy_time(&at(15, 15), &hedge_on(), OPEN).event, skipped);
    assert_eq!(run.on_hedge_sell_time(&on(TOMORROW, 9, 16), &hedge_on()).event, skipped);
    let missing = run.on_signals_missing();
    assert_eq!((missing.event, missing.start), (RunEvent::Paused(PauseReason::SignalsMissing), None), "no guessing");
    let stopped = run.stop_and_square_off();
    assert_eq!((stopped.event, stopped.start), (RunEvent::Stopped(StopReason::ByOwner), None), "no guessing");
}

/// One input to a run, for the property tests.
#[derive(Debug, Clone, Copy)]
enum Input {
    Signal(Side),
    Filled,
    Failed(StepFailure),
    RollTime,
    HedgeBuyTime,
    HedgeSellTime,
    SignalsMissing,
    MaxLoss,
    StopAndSquareOff,
    Pause,
    Resume,
    StopNewOrders,
}

fn any_input() -> impl Strategy<Value = Input> {
    let side = prop_oneof![Just(Side::Long), Just(Side::Short), Just(Side::Flat)];
    let leftover = prop_oneof![Just(Leftover::Nothing), Just(Leftover::BoughtLegOnly), Just(Leftover::Unclear)];
    let failure = prop_oneof![Just(StepFailure::MarginShort), leftover.prop_map(StepFailure::NotFilled)];
    prop_oneof![
        4 => side.prop_map(Input::Signal),
        6 => Just(Input::Filled),
        1 => failure.prop_map(Input::Failed),
        1 => Just(Input::RollTime),
        1 => Just(Input::HedgeBuyTime),
        1 => Just(Input::HedgeSellTime),
        1 => Just(Input::SignalsMissing),
        1 => Just(Input::MaxLoss),
        1 => Just(Input::StopAndSquareOff),
        1 => Just(Input::Pause),
        1 => Just(Input::Resume),
        1 => Just(Input::StopNewOrders),
    ]
}

/// Applies `input` at minute `minute` of the session (09:15 plus `minute`), on 1 Dec, the expiry day, after an
/// overnight day so that every timer can fire. A fill is always the fill of the step in progress.
fn apply(run: &Run, input: Input, minute: i64, gate: OrderGate) -> Transition {
    let total = 9 * 60 + 15 + minute;
    let moment = on(EXPIRY, i8::try_from(total / 60).unwrap(), i8::try_from(total % 60).unwrap());
    match input {
        Input::Signal(side) => run.on_signal(side, &moment, gate),
        Input::Filled => match run.current_step() {
            Some(step) => run.on_step_filled(fill_of(step, NEXT_EXPIRY), &moment, &hedge_on(), gate),
            None => run.unchanged(RunEvent::NothingToDo(NothingReason::NothingToStop)),
        },
        Input::Failed(failure) => run.on_step_failed(failure),
        Input::RollTime => run.on_roll_time(&moment, PLAN_ROLL_TIME, gate),
        Input::HedgeBuyTime => run.on_hedge_buy_time(&moment, &hedge_on(), gate),
        Input::HedgeSellTime => run.on_hedge_sell_time(&moment, &hedge_on()),
        Input::SignalsMissing => run.on_signals_missing(),
        Input::MaxLoss => run.on_max_loss_reached(),
        Input::StopAndSquareOff => run.stop_and_square_off(),
        Input::Pause => run.pause(),
        Input::Resume => run.resume(),
        Input::StopNewOrders => run.on_new_orders_stopped(gate),
    }
}

proptest! {
    /// Rule A3 and addendum F.7: legs become held only through a fill of the step that opens them, and a run never
    /// starts a step while another is in progress.
    #[test]
    fn a3_property_legs_are_held_only_after_their_fill(inputs in proptest::collection::vec(any_input(), 1..60)) {
        let mut run = holding_with_hedge(LONG);
        let mut gate = OPEN;
        for (minute, input) in (0i64..).zip(inputs) {
            if matches!(input, Input::StopNewOrders) {
                gate = stop_new_orders(TimedAction::StillRuns, TimedAction::StillRuns);
            }
            let before = run.clone();
            let transition = apply(&run, input, minute.min(370), gate);
            let opened = before.legs() == Legs::None && transition.run.legs() != Legs::None;
            if opened {
                prop_assert!(matches!(input, Input::Filled), "{input:?} opened legs");
                prop_assert!(matches!(before.current_step(), Some(Step::OpenLegs(_))));
            }
            if transition.start.is_some() {
                prop_assert_eq!(transition.run.current_step(), transition.start, "the started step is in progress");
                let started_now = before.current_step().is_none() || matches!(input, Input::Filled | Input::Failed(_));
                prop_assert!(started_now, "{input:?} started a step while another was in progress");
            }
            run = transition.run;
        }
    }

    /// Rules A4 and A11: while orders are in progress every message is ignored, and a stopped run never starts a
    /// step that opens something new.
    #[test]
    fn a4_a11_property_pending_runs_ignore_messages_and_stopped_runs_open_nothing(
        inputs in proptest::collection::vec(any_input(), 1..60),
    ) {
        let mut run = holding(SHORT);
        for (minute, input) in (0i64..).zip(inputs) {
            let before = run.clone();
            let transition = apply(&run, input, minute.min(370), OPEN);
            if let (Input::Signal(_), Some(_)) = (input, before.current_step()) {
                // Ignored as pending, or for the run's status (paused or stopped), which is checked first.
                prop_assert!(matches!(transition.event, RunEvent::MessageIgnored(_)), "{:?}", transition.event);
                prop_assert_eq!(&transition.run, &before);
            }
            if matches!(transition.run.status(), RunStatus::Stopped(_)) {
                prop_assert!(!matches!(transition.start, Some(Step::OpenLegs(_) | Step::BuyHedge(_))), "{input:?}");
                prop_assert!(
                    !transition.run.next_steps().iter().any(|step| matches!(step, Step::OpenLegs(_) | Step::BuyHedge(_)))
                );
            }
            run = transition.run;
        }
    }
}
