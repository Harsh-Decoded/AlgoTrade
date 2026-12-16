//! Tests of what brief ALG-8 adds to the run rules, named after its rules: an opening not placed for want of prices
//! (Q-17, C4), the margin refusal before an opening (C6), what the run cannot tell (G1, G2, D8), Check positions (F4),
//! Modify (F2) and the record saved with every change (G3).

use super::tests::{
    EXPIRY, LONG, OPEN, SHORT, TODAY, at, fill, fill_all, finish, hedge_on, holding, holding_with_hedge, on,
};
use super::*;
use crate::expiry::PLAN_ROLL_TIME;

const NOT_PLACED: [NotPlacedReason; 2] = [NotPlacedReason::PricesMissing, NotPlacedReason::ContractsMissing];

#[test]
fn q17_an_opening_not_placed_for_want_of_prices_keeps_what_the_run_holds_alerts_and_does_not_pause() {
    for run in [Run::new(), holding(LONG), holding_with_hedge(SHORT)] {
        for reason in NOT_PLACED {
            let transition = run.on_opening_not_placed(reason);
            assert_eq!(transition.run, run, "nothing changes: no order was sent");
            assert_eq!(transition.start, None);
            assert_eq!(transition.event, RunEvent::NotPlaced(reason));
            assert!(transition.event.alerts_owner(), "an alert at 10 seconds");
            assert_eq!(transition.run.status(), RunStatus::Following, "not paused: the next message tries again");
        }
    }
    let next_message =
        Run::new().on_opening_not_placed(NotPlacedReason::PricesMissing).run.on_signal(Side::Long, &at(10, 1), OPEN);
    assert_eq!(next_message.start, Some(Step::OpenLegs(LONG)), "the next message tries again");
}

#[test]
fn c6_a_margin_refusal_before_an_opening_keeps_everything_pauses_and_alerts() {
    let refusals =
        [(MarginRefusal::Short, PauseReason::MarginShort), (MarginRefusal::NotChecked, PauseReason::MarginNotChecked)];
    for (refusal, reason) in refusals {
        let run = holding(LONG);
        let refused = run.on_margin_refused(refusal);
        assert_eq!(refused.run.status(), RunStatus::Paused(reason));
        assert_eq!(refused.run.legs(), run.legs(), "the old legs stay: nothing was squared off");
        assert_eq!(refused.start, None);
        assert_eq!(refused.event, RunEvent::MarginRefused(refusal));
        assert!(refused.event.alerts_owner());
        assert_eq!(refused.event.reason(), Some(reason.as_str()));
    }
}

#[test]
fn c5_a_reverse_refused_for_margin_after_15_15_keeps_todays_hedge_with_the_old_legs() {
    // The engine checks the margin before it starts the reverse, so the refusal reaches a run that is not changing.
    let run = holding_with_hedge(LONG);
    let refused = run.on_margin_refused(MarginRefusal::Short);
    assert_eq!(refused.run.hedge(), run.hedge(), "the hedge keeps protecting the position it was bought for");
    assert_eq!(refused.run.legs(), run.legs());
}

#[test]
fn c6_a_stopped_run_stays_stopped_after_a_margin_refusal_and_orders_in_progress_are_left_alone() {
    let stopped = Run::new().stop_and_square_off().run;
    assert_eq!(stopped.on_margin_refused(MarginRefusal::Short).run.status(), RunStatus::Stopped(StopReason::ByOwner));
    let entering = Run::new().on_signal(Side::Long, &at(10, 0), OPEN).run;
    let refused = entering.on_margin_refused(MarginRefusal::Short);
    assert_eq!(refused.run, entering);
    assert_eq!(refused.event, RunEvent::NothingToDo(NothingReason::OrdersPending));
}

#[test]
fn g1_g2_d8_a_run_that_cannot_tell_what_it_holds_needs_attention_and_drops_work_in_progress() {
    let attentions = [Attention::OrdersOutAtRestart, Attention::RecordNotMatched, Attention::SettledAtExpiry];
    let names = ["orders_out_at_restart", "record_not_matched", "settled_at_expiry"];
    assert_eq!(attentions.map(Attention::as_str), names);
    let entering = Run::new().on_signal(Side::Short, &at(10, 0), OPEN).run;
    for attention in attentions {
        let transition = entering.on_cannot_tell(attention);
        assert_eq!(transition.run.state(), RunState::NeedsAttention);
        assert_eq!(transition.run.current_step(), None);
        assert!(transition.event.alerts_owner());
        let ignored = transition.run.on_signal(Side::Long, &at(10, 1), OPEN);
        assert_eq!(ignored.event, RunEvent::MessageIgnored(IgnoreReason::NeedsAttention));
    }
}

#[test]
fn f4_check_positions_takes_a_whole_position_as_the_record_and_the_run_waits_paused_with_its_timers_working() {
    let run = holding(LONG).on_cannot_tell(Attention::RecordNotMatched).run;
    let legs = Legs::Held { direction: SHORT, expiry: EXPIRY };
    let hedge = Hedge::Held { protects: SHORT, bought_on: TODAY };
    let taken = run.take_position(legs, hedge);
    assert_eq!(taken.event, RunEvent::PositionTaken);
    assert_eq!((taken.run.legs(), taken.run.hedge()), (legs, hedge));
    assert_eq!(taken.run.attention(), None);
    assert_eq!(taken.run.status(), RunStatus::Paused(PauseReason::PositionsChecked));
    assert_eq!(taken.run.state(), RunState::Short);
    let roll = taken.run.on_roll_time(&on(EXPIRY, 13, 30), PLAN_ROLL_TIME, OPEN);
    assert_eq!(roll.start, Some(Step::CloseLegs(SHORT)), "the roll works again while paused");
    let resumed = taken.run.resume();
    assert_eq!(resumed.run.status(), RunStatus::Following);
}

#[test]
fn f4_check_positions_can_take_nothing_and_a_stopped_run_can_only_take_nothing() {
    let run = holding(LONG).on_cannot_tell(Attention::SettledAtExpiry).run;
    let taken = run.take_position(Legs::None, Hedge::None);
    assert_eq!(taken.run.state(), RunState::Flat);
    let stopped = holding(LONG).on_cannot_tell(Attention::RecordNotMatched).run.stop_and_square_off().run;
    assert_eq!(stopped.status(), RunStatus::Stopped(StopReason::ByOwner));
    let refused = stopped.take_position(Legs::Held { direction: LONG, expiry: EXPIRY }, Hedge::None);
    assert_eq!(refused.event, RunEvent::NothingToDo(NothingReason::RunStopped));
    let nothing = stopped.take_position(Legs::None, Hedge::None);
    assert_eq!(nothing.event, RunEvent::PositionTaken);
    assert_eq!(nothing.run.status(), RunStatus::Stopped(StopReason::ByOwner), "it stays stopped");
    assert_eq!(nothing.run.attention(), None);
}

#[test]
fn f4_check_positions_is_only_for_a_run_that_needs_attention() {
    let run = holding(LONG);
    assert_eq!(
        run.take_position(Legs::None, Hedge::None).event,
        RunEvent::NothingToDo(NothingReason::NoAttentionNeeded)
    );
    assert_eq!(run.square_off_leftovers().event, RunEvent::NothingToDo(NothingReason::NoAttentionNeeded));
}

#[test]
fn f4_squaring_off_the_leftovers_leaves_the_run_flat_and_paused_and_a_failure_needs_attention_again() {
    let run = holding_with_hedge(LONG).on_cannot_tell(Attention::OrdersOutAtRestart).run;
    let squaring_off = run.square_off_leftovers();
    assert_eq!(squaring_off.start, Some(Step::CloseLeftovers));
    assert_eq!(squaring_off.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::ByOwner)));
    assert_eq!(squaring_off.run.state(), RunState::SquaringOff);
    let done = fill(&squaring_off.run, Filled::LeftoversClosed, &at(11, 0));
    assert_eq!(done.event, RunEvent::Finished(Operation::SquareOff(SquareOffReason::ByOwner)));
    assert_eq!((done.run.legs(), done.run.hedge()), (Legs::None, Hedge::None));
    assert_eq!(done.run.status(), RunStatus::Paused(PauseReason::PositionsChecked));
    let failed = squaring_off.run.on_step_failed(StepFailure::NotFilled(Leftover::Unclear));
    assert_eq!(failed.event, RunEvent::NeedsAttention(Attention::SquareOffNotConfirmed));
}

#[test]
fn f2_modify_squares_off_legs_and_hedge_then_the_run_restarts_following() {
    let run = holding_with_hedge(SHORT);
    let modifying = run.modify();
    assert_eq!(modifying.event, RunEvent::Started(Operation::SquareOff(SquareOffReason::Modify)));
    assert_eq!(modifying.run.status(), RunStatus::Paused(PauseReason::Modifying));
    assert_eq!(modifying.start, Some(Step::CloseLegs(SHORT)));
    assert_eq!(modifying.run.next_steps(), &[Step::SellHedge]);
    assert_eq!(modifying.run.operation(), Some(Operation::SquareOff(SquareOffReason::Modify)));
    let ignored = modifying.run.on_signal(Side::Long, &at(15, 20), OPEN);
    assert_eq!(ignored.event, RunEvent::MessageIgnored(IgnoreReason::RunPaused), "no new orders for the run");
    assert!(!modifying.run.is_ready_to_restart());
    let (squared_off, steps, _) = fill_all(modifying, &at(15, 20), EXPIRY);
    assert_eq!(steps, [Step::CloseLegs(SHORT), Step::SellHedge]);
    assert!(squared_off.is_ready_to_restart());
    let restarted = squared_off.restart();
    assert_eq!(restarted.event, RunEvent::Restarted);
    assert_eq!(restarted.run.status(), RunStatus::Following);
    assert_eq!(restarted.run.state(), RunState::Flat);
    let first = restarted.run.on_signal(Side::Long, &at(15, 21), OPEN);
    assert_eq!(first.start, Some(Step::OpenLegs(LONG)), "it matches the next message as a new run does");
}

#[test]
fn f2_modify_of_a_run_holding_nothing_is_ready_to_restart_at_once() {
    let modifying = Run::new().modify();
    assert_eq!(modifying.event, RunEvent::Paused(PauseReason::Modifying));
    assert_eq!(modifying.start, None);
    assert!(modifying.run.is_ready_to_restart());
}

#[test]
fn f2_modify_while_orders_are_out_waits_for_them_then_squares_off() {
    let entering = Run::new().on_signal(Side::Long, &at(10, 0), OPEN).run;
    let modifying = entering.modify();
    assert_eq!(modifying.start, None, "the entry in progress finishes first");
    assert_eq!(modifying.run.current_step(), Some(Step::OpenLegs(LONG)));
    assert_eq!(modifying.run.next_steps(), &[Step::CloseLegs(LONG)]);
    let (done, _, _) = finish(&modifying.run, &at(10, 0), EXPIRY);
    assert!(done.is_ready_to_restart());
}

#[test]
fn f2_modify_is_refused_while_the_run_needs_attention_or_is_stopped_and_restart_only_follows_a_modify() {
    let attention = holding(LONG).on_cannot_tell(Attention::RecordNotMatched).run;
    assert_eq!(attention.modify().event, RunEvent::NothingToDo(NothingReason::NeedsAttention));
    let stopped = Run::new().stop_and_square_off().run;
    assert_eq!(stopped.modify().event, RunEvent::NothingToDo(NothingReason::RunStopped));
    let paused = Run::new().pause().run;
    assert_eq!(paused.restart().event, RunEvent::NothingToDo(NothingReason::NotModifying));
}

#[test]
fn g3_a_saved_run_reads_back_the_same_in_every_state() {
    let entering = Run::new().on_signal(Side::Long, &at(10, 0), OPEN).run;
    let reversing = holding_with_hedge(LONG).on_signal(Side::Short, &at(15, 20), OPEN).run;
    let runs = [
        Run::new(),
        entering.clone(),
        holding(SHORT),
        reversing.clone(),
        reversing.on_hedge_sell_time(&at(15, 20), &hedge_on()).run,
        holding(LONG).pause().run,
        holding(LONG).on_cannot_tell(Attention::OrdersOutAtRestart).run,
        holding(LONG).stop_and_square_off().run,
        entering.on_signals_missing().run,
    ];
    for run in runs {
        assert_eq!(Run::restore(run.snapshot()), run);
    }
}

#[test]
fn alg8_new_names_are_stable() {
    assert_eq!(RunEvent::NotPlaced(NotPlacedReason::PricesMissing).name(), "run.not_placed");
    assert_eq!(RunEvent::NotPlaced(NotPlacedReason::ContractsMissing).reason(), Some("contracts_missing"));
    assert_eq!(RunEvent::MarginRefused(MarginRefusal::NotChecked).name(), "run.margin_refused");
    assert_eq!(RunEvent::PositionTaken.name(), "run.position_taken");
    assert_eq!(RunEvent::Restarted.name(), "run.restarted");
    assert_eq!(Step::CloseLeftovers.as_str(), "close_leftovers");
    assert_eq!(SquareOffReason::Modify.as_str(), "modify");
    let reasons = [PauseReason::MarginNotChecked, PauseReason::PositionsChecked, PauseReason::Modifying];
    assert_eq!(reasons.map(PauseReason::as_str), ["margin_not_checked", "positions_checked", "modifying"]);
}
