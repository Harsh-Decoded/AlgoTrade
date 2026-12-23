//! Strategy runs on paper through the whole engine, against the pretend XTS and a throwaway database (brief ALG-8 part
//! 8a test plan; addendum G.3 to G.5; decision 0031): paper money, a run started from the form, a Long message that
//! opens the legs at the best ask and bid (Q-16) after the broker's margin calculator, the chain from the message to
//! the fills (addendum D.1), Stop & square off, a restart that keeps the run Long after matching its record with the
//! paper ledger (rule G1), a margin check the calculator refuses and paper money too small (rule C6), each message's
//! Result from what its runs sent (B8) and a decision to trade that sent nothing before the app stopped (B7), a run that
//! cannot start without paper money (rule E9), an instrument a run uses that cannot be unpicked (rule J1), and not one
//! order call reaching the broker (rule H1). The clock is a test clock and the pretend prices carry its time. Needs `just db-up`; `just test` loads
//! APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::time::Duration;

use engine::accounts::AccountState;
use engine::market_data::{LightLevel, StreamView};
use engine::problem::Problem;
use engine::runs::{RunCard, RunForm};
use engine::strategies::SettingsForm;
use fake_xts::{Call, Failure, MarginAnswer};
use rust_decimal::Decimal;
use sqlx::Connection;
use uuid::Uuid;

use support::paper::{OrderRow, Paper, nifty, paise, wait_for_outcome, wait_until};
use support::{monday_at, notices_so_far, one_minute_form, wait_for_decision, wait_for_notice};

#[tokio::test]
async fn c7_a_long_message_buys_the_call_at_the_ask_then_sells_the_put_at_the_bid_and_stop_squares_both_off() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    let card = paper.card(run_id);
    assert_eq!((card.status, card.state, card.mode), ("following", "flat", "paper"));
    assert_eq!((card.lots, card.lot_size, card.units), (10, Some(65), Some(650)));

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(card.status, "following");
    assert_eq!(card.decision_id, None, "nothing is under way once both legs filled");
    let held: Vec<(&str, &str, u32, bool)> =
        card.positions.iter().map(|line| (line.kind, line.side, line.units, line.waiting)).collect();
    assert_eq!(held, [("call_leg", "bought", 650, false), ("put_leg", "sold", 650, false)]);

    // Rules D1 and C7: the Buy leg first, each leg in one order (650 units are below the freeze quantity), filled at
    // once at the best ask (a buy) and the best bid (a sell) of the pretend touchline: its LTP plus or minus 0.05.
    let orders = paper.orders(run_id).await;
    let legs: Vec<_> = orders.iter().map(OrderRow::leg).collect();
    assert_eq!(legs, [("buy", "call", 650), ("sell", "put", 650)]);
    assert!(orders.iter().all(|o| o.decision_id == decision_id && o.purpose == "leg" && o.attempt == 1));
    assert_eq!(
        (orders[0].strike.as_str(), orders[0].expiry.as_str()),
        (orders[1].strike.as_str(), orders[1].expiry.as_str())
    );
    let tick = Decimal::new(5, 2);
    assert_eq!(orders[0].price(), paise(paper.last_price_paise(&orders[0])) + tick, "the call is bought at the ask");
    assert_eq!(orders[1].price(), paise(paper.last_price_paise(&orders[1])) - tick, "the put is sold at the bid");

    // Addendum D.1: the alert's decision, the run's decision and the order intent share the message's decision number.
    let mut db = paper.app.db().await;
    let decided: (String, String) = sqlx::query_as("SELECT action::text, reason FROM decision WHERE decision_id = $1")
        .bind(decision_id)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(decided, ("trade".to_owned(), "side_differs".to_owned()));
    let run_decided: (String, String, String, String, bool) = sqlx::query_as(
        "SELECT trigger::text, held, asked, action, latency_us IS NOT NULL FROM run_decision WHERE decision_id = $1",
    )
    .bind(decision_id)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(run_decided, ("message".into(), "flat".into(), "long".into(), "enter_long".into(), true));
    let intent: (String, String, String, bool, bool) = sqlx::query_as(
        "SELECT operation, step, outcome, margin_required > 0, \
                jsonb_array_length(strike_table -> 'rows') > 0 AND (strike_table ->> 'chosen')::numeric = strike \
           FROM order_intent WHERE decision_id = $1",
    )
    .bind(decision_id)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(intent, ("enter_long".into(), "open_legs".into(), "placed".into(), true, true));
    // Brief ALG-8 B8: the message's Result is Traded, with the run's decision under it, live and on reading again.
    let sent = wait_for_outcome(&mut events, decision_id).await;
    assert_eq!(
        (sent.label.as_str(), sent.action.as_str(), sent.outcome.as_deref()),
        ("NIFTY ADC TF #1", "enter_long", Some("placed"))
    );
    let lines = paper.decision_lines(decision_id).await;
    let shown: Vec<_> = lines
        .iter()
        .map(|l| (l.held.as_str(), l.action.as_str(), l.reason.as_str(), l.outcome.as_deref(), l.missing))
        .collect();
    assert_eq!(shown, [("flat", "enter_long", "side_differs", Some("placed"), None)]);
    let counts = paper.received_counts().await;
    assert_eq!((counts.traded, counts.no_action), (1, 0));

    // Rule E8: the ledger blocks the margin the calculator gave, out of the paper money.
    let ledger =
        paper.app.engine.runs().published().ledgers.into_iter().find(|l| l.account_id == paper.account_id).unwrap();
    assert_eq!(ledger.period.as_ref().map(|p| p.money), Some(Decimal::new(5_000_000, 0)));
    assert!(ledger.blocked > Decimal::ZERO, "{ledger:#?}");
    assert_eq!((ledger.runs, ledger.open_lines, ledger.can_start_new_period), (1, 2, false));

    // Rule F3: Stop & square off buys the put back first, then sells the call, and the run stops holding nothing.
    paper.app.engine.runs().stop_run(run_id).await.unwrap();
    let card =
        paper.wait_card(run_id, "stopped and flat", |card| card.status == "stopped" && card.state == "flat").await;
    assert!(card.positions.is_empty(), "{:#?}", card.positions);
    let orders = paper.orders(run_id).await;
    let legs: Vec<_> = orders.iter().map(OrderRow::leg).collect();
    assert_eq!(legs, [("buy", "call", 650), ("sell", "put", 650), ("buy", "put", 650), ("sell", "call", 650)]);
    assert_eq!(
        orders[2].price(),
        paise(paper.last_price_paise(&orders[2])) + tick,
        "the put is bought back at the ask"
    );
    assert_eq!(orders[3].price(), paise(paper.last_price_paise(&orders[3])) - tick, "the call is sold at the bid");
    let ledger =
        paper.app.engine.runs().published().ledgers.into_iter().find(|l| l.account_id == paper.account_id).unwrap();
    assert_eq!((ledger.open_lines, ledger.blocked, ledger.can_start_new_period), (0, Decimal::ZERO, true));
    // A round trip at the spread loses 0.10 a unit on each leg.
    assert_eq!(ledger.booked, Decimal::new(-130, 0), "{ledger:#?}");
    // Paper trading's simulated fills, newest first, each at the best price it filled at.
    let fills = paper.app.engine.runs().fills(paper.account_id).await.unwrap();
    let lines: Vec<(&str, Option<u32>, &str, &str)> =
        fills.rows.iter().map(|row| (row.side, row.lots, row.from, row.run_label.as_str())).collect();
    let label = "NIFTY ADC TF #1";
    assert_eq!(
        lines,
        [
            ("sold", Some(10), "bid", label),
            ("bought", Some(10), "ask", label),
            ("sold", Some(10), "bid", label),
            ("bought", Some(10), "ask", label)
        ]
    );
    assert_eq!((fills.period, fills.more), (Some(1), false));
    assert!(fills.rows[0].contract.ends_with(" CE") && fills.rows[1].contract.ends_with(" PE"));

    // Rule H1: the margin calculator was asked, and not one order call reached the broker.
    let stats = paper.fake.interactive_stats();
    assert!(stats.margin_checks >= 1, "{stats:#?}");
    assert_eq!(stats.order_calls, 0);
    paper.stop().await;
}

#[tokio::test]
async fn g1_a_restart_matches_the_record_with_the_paper_ledger_and_keeps_the_run_long() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    let paper = paper.restart().await;
    let card = paper.wait_card(run_id, "back after the restart", |card| card.state == "long").await;
    assert_eq!(card.status, "following");
    assert_eq!(card.attention, None);
    let held: Vec<(&str, u32)> = card.positions.iter().map(|line| (line.kind, line.units)).collect();
    assert_eq!(held, [("call_leg", 650), ("put_leg", 650)]);
    let matched: Vec<(String, bool, i32, i32)> = sqlx::query_as(
        "SELECT kind, matched, record_lines, ledger_lines FROM match_result WHERE run_id = $1 ORDER BY match_id",
    )
    .bind(run_id)
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(matched, [("start_up".to_owned(), true, 2, 2)]);
    assert_eq!(paper.orders(run_id).await.len(), 2, "the restart sent nothing");
    // Positions' "Last match" (brief ALG-8b B5): the start-up match, then each minute's in market hours.
    let last = paper.app.engine.runs().published().last_match.expect("the start-up match");
    assert_eq!((last.kind, last.matched, last.not_matched), ("start_up", vec![run_id], vec![]));
    paper.app.set_clock(monday_at(11, 25, 0));
    let minute = || paper.app.engine.runs().published().last_match.is_some_and(|last| last.kind == "minute");
    wait_until("the 11:25 match", minute).await;
    let last = paper.app.engine.runs().published().last_match.expect("the minute match");
    assert_eq!((last.at, last.matched, last.not_matched), (monday_at(11, 25, 0), vec![run_id], vec![]));
    paper.stop().await;
}

#[tokio::test]
async fn c6_a_margin_check_the_calculator_refuses_places_nothing_and_pauses_the_run() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.fake.set_margin_answer(MarginAnswer::Refused);

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("margin_not_checked")));
    assert!(paper.orders(run_id).await.is_empty(), "nothing was sent");
    let outcome: String = sqlx::query_scalar("SELECT outcome FROM order_intent WHERE decision_id = $1")
        .bind(decision_id)
        .fetch_one(&mut paper.app.db().await)
        .await
        .unwrap();
    assert_eq!(outcome, "margin_not_checked");
    assert_eq!(paper.fake.interactive_stats().order_calls, 0);
    // Brief ALG-8 B8: nothing was sent, so the message is not Traded; the run's decision says why.
    let lines = paper.decision_lines(decision_id).await;
    let shown: Vec<_> = lines.iter().map(|l| (l.action.as_str(), l.outcome.as_deref(), l.detail.is_some())).collect();
    assert_eq!(shown, [("enter_long", Some("margin_not_checked"), true)]);
    let counts = paper.received_counts().await;
    assert_eq!((counts.traded, counts.no_action), (0, 1));
    paper.stop().await;
}

#[tokio::test]
async fn c6_paper_money_too_small_places_nothing_pauses_the_run_and_says_how_much_is_missing() {
    let paper = Paper::without_paper_money().await;
    paper.app.engine.runs().set_paper_money(paper.account_id, "1,000".to_owned()).await.unwrap();
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("margin_short")));
    assert_eq!((card.light.tone, card.light.words.as_str()), ("error", "Paused · margin short"));
    assert!(paper.orders(run_id).await.is_empty(), "nothing was sent");
    let line = wait_for_outcome(&mut events, decision_id).await;
    assert_eq!(line.outcome.as_deref(), Some("margin_short"));
    let (required, available): (String, String) =
        sqlx::query_as("SELECT margin_required::text, margin_available::text FROM order_intent WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut paper.app.db().await)
            .await
            .unwrap();
    let missing = required.parse::<Decimal>().unwrap() - available.parse::<Decimal>().unwrap();
    assert!(missing > Decimal::ZERO);
    assert_eq!(line.missing, Some(missing), "the margin needed less the 1,000 rupees of paper money");
    let counts = paper.received_counts().await;
    assert_eq!((counts.traded, counts.no_action), (0, 1));
    paper.stop().await;
}

#[tokio::test]
async fn b7_a_decision_to_trade_that_sent_nothing_before_the_app_stopped_is_recorded_as_not_placed() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    // Market hours, but no option prices yet: the run keeps trying to choose a strike (Q-17) when the app stops.
    paper.app.set_clock(monday_at(11, 24, 5));
    let run_id = paper.start_run().await;
    let decision_id = paper.post_side("Long", "11:23").await;
    wait_for_decision(&mut events, decision_id).await;
    let lines = paper.decision_lines(decision_id).await;
    let shown: Vec<_> = lines.iter().map(|l| (l.action.as_str(), l.outcome.as_deref())).collect();
    assert_eq!(shown, [("enter_long", None)], "the orders are still being prepared");

    let paper = paper.restart().await;
    let card = paper.wait_card(run_id, "back after the restart", |card| card.status == "following").await;
    assert_eq!(card.state, "flat", "nothing was opened");
    let lines = paper.decision_lines(decision_id).await;
    let shown: Vec<_> = lines.iter().map(|l| (l.action.as_str(), l.outcome.as_deref(), l.detail.as_deref())).collect();
    assert_eq!(shown, [("enter_long", Some("not_placed"), Some("the app stopped before its orders were sent"))]);
    assert!(paper.orders(run_id).await.is_empty());
    let counts = paper.received_counts().await;
    assert_eq!((counts.traded, counts.no_action), (0, 1));
    paper.stop().await;
}

#[tokio::test]
async fn c6_a_real_account_short_of_margin_does_not_stop_a_paper_run() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.fake.set_margin_answer(MarginAnswer::AccountShort);

    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(card.status, "following");
    assert_eq!(paper.orders(run_id).await.len(), 2);
    paper.stop().await;
}

#[tokio::test]
async fn e9_a_run_cannot_start_before_the_account_has_paper_money() {
    let paper = Paper::without_paper_money().await;
    let problem = paper.app.engine.runs().start_run(paper.form("NIFTY ADC TF #1")).await.unwrap_err();
    assert_eq!((problem.status, problem.code.as_str()), (422, "runs.invalid"));
    let fields = problem.fields.expect("the problem names the field");
    assert_eq!(
        fields.get("account_id").map(String::as_str),
        Some("Set paper money for CLIENT-04 first, on Paper trading.")
    );
    assert!(paper.app.engine.runs().published().runs.is_empty());
    paper.stop().await;
}

/// New strategy run before a strategy and a client account are chosen (2026-12-17: the panel answered "invalid args
/// `form` for command `run_plan`"): the panel is worked out and says what to choose, and Start run asks for each next
/// to its field.
#[tokio::test]
async fn a9_a11_the_panel_says_what_to_choose_before_a_strategy_and_a_client_account_are_chosen() {
    let paper = Paper::start().await;
    let form = RunForm { strategy_id: None, account_id: None, ..paper.form("NIFTY ADC TF #1") };
    let plan = paper.app.engine.runs().plan(&form).await.unwrap();
    for reason in ["Choose a strategy.", "Choose a client account."] {
        assert!(plan.cannot_start.iter().any(|said| said == reason), "{reason}: {:?}", plan.cannot_start);
    }
    let margin = plan.will_do.iter().find(|line| line.key == "margin").expect("a margin line");
    assert_eq!((margin.words.as_str(), margin.tone), ("worked out once a client account is chosen", "note"));

    let problem = paper.app.engine.runs().start_run(form).await.unwrap_err();
    assert_eq!((problem.status, problem.code.as_str()), (422, "runs.invalid"));
    let fields = problem.fields.expect("the problem names the fields");
    assert_eq!(fields.get("strategy_id").map(String::as_str), Some("Choose a strategy."));
    assert_eq!(fields.get("account_id").map(String::as_str), Some("Choose a client account."));
    assert!(paper.app.engine.runs().published().runs.is_empty());
    paper.stop().await;
}

#[tokio::test]
async fn j1_what_a_run_uses_cannot_be_unpicked_retired_changed_removed_or_unlinked_until_the_run_stops() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    let engine = &paper.app.engine;
    let refused = |problem: Problem, detail: &str| {
        assert_eq!((problem.status, problem.code.as_str(), problem.detail.as_str()), (409, "runs.in_use", detail));
    };
    let used_by = "is used by the strategy run NIFTY ADC TF #1. Stop that run on Running strategies first.";

    refused(engine.market_data().unpick(nifty()).await.unwrap_err(), &format!("NIFTY (NSE) {used_by}"));
    refused(engine.strategies().retire(paper.strategy_id).await.unwrap_err(), &format!("ADC TF {used_by}"));
    // A valid 5-minute form (its watch times longer than one candle), so the refusal is the run's.
    let five_minutes = SettingsForm {
        candle_minutes: 5,
        alert_after_secs: 390,
        square_off_after_secs: 600,
        ..one_minute_form("ADC TF").settings
    };
    let problem = engine.strategies().edit(paper.strategy_id, five_minutes).await.unwrap_err();
    refused(problem, &format!("The candle length of ADC TF {used_by}"));
    let alert_row_id: Uuid = sqlx::query_scalar("SELECT alert_row_id FROM strategy_alert WHERE strategy_id = $1")
        .bind(paper.strategy_id)
        .fetch_one(&mut paper.app.db().await)
        .await
        .unwrap();
    let problem = engine.strategies().remove_alert(paper.strategy_id, alert_row_id).await.unwrap_err();
    refused(problem, &format!("The alert row NIFTY of ADC TF {used_by}"));
    refused(engine.accounts().unlink(paper.account_id).await.unwrap_err(), &format!("CLIENT-04 {used_by}"));
    // The square-off time is not the candle length: it may change while the run follows.
    let later_square_off = SettingsForm { square_off_after_secs: 360, ..one_minute_form("ADC TF").settings };
    engine.strategies().edit(paper.strategy_id, later_square_off).await.unwrap();

    engine.runs().stop_run(run_id).await.unwrap();
    paper.wait_card(run_id, "stopped", |card| card.status == "stopped").await;
    engine.market_data().unpick(nifty()).await.unwrap();
    engine.strategies().edit(paper.strategy_id, five_minutes).await.unwrap();
    engine.strategies().remove_alert(paper.strategy_id, alert_row_id).await.unwrap();
    engine.strategies().retire(paper.strategy_id).await.unwrap();
    engine.accounts().unlink(paper.account_id).await.unwrap();
    paper.stop().await;
}

#[tokio::test]
async fn d3_an_opposite_message_squares_the_long_legs_off_then_opens_the_short_legs() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    paper.prices_at(monday_at(11, 25, 5)).await;
    let decision_id = paper.post_side_after("Short", "Long", "11:24").await;
    let card = paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;
    assert_eq!(card.status, "following");
    let held: Vec<(&str, &str)> = card.positions.iter().map(|line| (line.kind, line.side)).collect();
    assert_eq!(held, [("call_leg", "sold"), ("put_leg", "bought")]);

    // Rule D3: the Long legs are squared off (the Buy order first) before the Short legs open (the Buy order first),
    // all under the message's decision number.
    let orders = paper.orders(run_id).await;
    let reverse: Vec<_> = orders.iter().filter(|o| o.decision_id == decision_id).map(OrderRow::leg).collect();
    assert_eq!(reverse, [("buy", "put", 650), ("sell", "call", 650), ("buy", "put", 650), ("sell", "call", 650)]);
    let mut db = paper.app.db().await;
    let action: String = sqlx::query_scalar("SELECT action FROM run_decision WHERE decision_id = $1")
        .bind(decision_id)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(action, "reverse_to_short");
    // Each step has its intent. The new strike was chosen and its margin checked against the ledger before the Long
    // legs were squared off (Q-17), counting the margin their square-off frees (E8).
    let intents: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT operation, step, outcome, coalesce(margin_freed > 0, false) FROM order_intent \
          WHERE decision_id = $1 ORDER BY step",
    )
    .bind(decision_id)
    .fetch_all(&mut db)
    .await
    .unwrap();
    let reverse = "reverse_to_short".to_owned();
    let placed = "placed".to_owned();
    assert_eq!(
        intents,
        [
            (reverse.clone(), "close_legs".to_owned(), placed.clone(), false),
            (reverse, "open_legs".to_owned(), placed, true)
        ]
    );
    assert_eq!(paper.fake.interactive_stats().order_calls, 0);
    paper.stop().await;
}

#[tokio::test]
async fn c1_a_quantity_above_the_freeze_quantity_goes_in_child_orders_the_whole_buy_leg_first() {
    let paper = Paper::without_paper_money().await;
    paper.app.engine.runs().set_paper_money(paper.account_id, "5,00,00,000".to_owned()).await.unwrap();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let mut form = paper.form("NIFTY ADC TF 77 lots");
    form.lots = "77".to_owned();
    let run_id = paper.start_run_with(form).await;

    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(card.units, Some(5005));
    // NIFTY's freeze quantity of 1,801 units allows 27 lots (1,755 units) an order: 27, 27 and 23 lots on each leg.
    let orders = paper.orders(run_id).await;
    let children: Vec<(&str, &str, i32, i32)> =
        orders.iter().map(|o| (o.side.as_str(), o.option_type.as_str(), o.child_number, o.units)).collect();
    assert_eq!(
        children,
        [
            ("buy", "call", 1, 1755),
            ("buy", "call", 2, 1755),
            ("buy", "call", 3, 1495),
            ("sell", "put", 1, 1755),
            ("sell", "put", 2, 1755),
            ("sell", "put", 3, 1495),
        ]
    );
    let held: Vec<(&str, u32)> = card.positions.iter().map(|line| (line.kind, line.units)).collect();
    assert_eq!(held, [("call_leg", 5005), ("put_leg", 5005)]);
    paper.stop().await;
}

#[tokio::test]
async fn c4_no_strike_qualifies_within_10_seconds_so_nothing_opens_an_alert_goes_and_the_next_message_tries_again() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    // Market hours, but no option prices yet (K-14): no strike can be chosen.
    paper.app.set_clock(monday_at(11, 24, 5));
    let run_id = paper.start_run().await;
    let decision_id = paper.post_side("Long", "11:23").await;
    wait_for_decision(&mut events, decision_id).await;
    let card = paper.wait_card_quietly(run_id, "waiting for prices", |card| card.preparing.is_some()).await;
    assert_eq!(card.preparing.as_ref().map(|p| p.until), Some(monday_at(11, 24, 15)), "10 seconds (Q-17)");

    // Q-17: after 10 seconds nothing is opened, the run keeps following and an alert goes.
    paper.app.set_clock(monday_at(11, 24, 16));
    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): Nothing placed").await;
    assert!(notice.text.ends_with("The run keeps what it holds; its next message tries again."), "{notice:?}");
    let card = paper.wait_card_quietly(run_id, "not placed", |card| card.not_placed_at.is_some()).await;
    assert_eq!((card.status, card.state, card.preparing.is_none()), ("following", "flat", true));
    assert!(paper.orders(run_id).await.is_empty());
    let line = wait_for_outcome(&mut events, decision_id).await;
    assert_eq!(line.outcome.as_deref(), Some("not_placed"));
    assert!(line.detail.as_deref().is_some_and(|d| d.contains("10 seconds")), "{line:?}");

    // The next message tries again, now with prices, and the light is no longer red.
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(card.not_placed_at, None);
    assert_eq!(paper.orders(run_id).await.len(), 2);
    paper.stop().await;
}

/// Brief ALG-15 (rules C3 and P5): after a reconnect NIFTY's strikes go in two requests 10 seconds apart. A message in
/// between waits: the best strike could be among those that do not stream yet.
#[tokio::test]
async fn p5_c3_a_message_while_strikes_are_subscribing_waits_until_all_of_them_stream() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    let next_request_at = paper.half_the_strikes_stream().await;

    // The run waits for prices for 10 seconds (Q-17), so past the next request.
    paper.app.set_clock(monday_at(11, 24, 9));
    paper.post_side("Long", "11:23").await;
    let preparing = |card: &RunCard| card.preparing.is_some();
    paper.wait_card(run_id, "waiting for the strikes", preparing).await;
    for _ in 0..10 {
        paper.fake.push_ticks();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(preparing(&paper.card(run_id)), "fresh prices of half the strikes choose none");
    assert!(paper.orders(run_id).await.is_empty(), "nothing was sent");

    paper.app.set_clock(next_request_at);
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    let view = paper.app.engine.market_data().prices_view();
    let best = view.windows[0].expiries.iter().find(|expiry| expiry.chooses).and_then(|expiry| expiry.chosen);
    let orders = paper.orders(run_id).await;
    assert_eq!(orders.len(), 2);
    assert_eq!(orders[0].strike.parse::<Decimal>().ok(), best, "the strike of the whole window");
    paper.stop().await;
}

/// Brief ALG-15 (rules C3 and P5): the stream is lost again before all of NIFTY's strikes stream. Every strike's last
/// price is less than a minute old, but only part of them would show a newer one, so none is chosen.
#[tokio::test]
async fn p5_c3_a_stream_lost_while_strikes_are_subscribing_chooses_none_of_them() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.half_the_strikes_stream().await;
    paper.fake.drop_streams();
    let market_data = paper.app.engine.market_data();
    wait_until("the stream lost again", || matches!(market_data.status().stream, StreamView::Reconnecting { .. }))
        .await;

    paper.post_side("Long", "11:23").await;
    let preparing = |card: &RunCard| card.preparing.is_some();
    paper.wait_card_quietly(run_id, "waiting for the strikes", preparing).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(preparing(&paper.card(run_id)), "half a window chooses no strike");
    assert!(paper.orders(run_id).await.is_empty(), "nothing was sent");
    paper.stop().await;
}

/// Brief ALG-15 (Q-17, addendum C.13): the strikes' last request is refused as too soon and goes again only 10 seconds
/// later, so the run's 10 seconds end first: nothing opens, the alert says why, and the next message tries again.
#[tokio::test]
async fn p5_c4_strikes_that_do_not_all_stream_within_10_seconds_open_nothing_and_the_next_message_tries_again() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    let next_request_at = paper.half_the_strikes_stream().await;
    paper.fake.fail_next(Call::Subscribe, Failure::TooSoon, 1);

    // The New strategy run panel says so too, instead of a margin for a strike of half the window.
    let plan = paper.app.engine.runs().plan(&paper.form("NIFTY ADC TF #2")).await.unwrap();
    let margin = plan.will_do.iter().find(|line| line.key == "margin").expect("a margin line");
    let words = "could not be worked out now: NIFTY’s strikes do not all stream yet";
    assert!(margin.words.starts_with(words) && margin.tone == "warn", "{margin:?}");

    let decision_id = paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "waiting for the strikes", |card| card.preparing.is_some()).await;
    paper.app.set_clock(next_request_at);
    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): Nothing placed").await;
    assert_eq!(
        notice.text,
        "The change was not made: NIFTY’s strikes did not all stream within 10 seconds. The run keeps what it holds; \
         its next message tries again."
    );
    let line = wait_for_outcome(&mut events, decision_id).await;
    assert_eq!(line.outcome.as_deref(), Some("not_placed"));
    assert!(paper.orders(run_id).await.is_empty());

    let market_data = paper.app.engine.market_data();
    paper.app.set_clock(market_data.status().requests.expect("the refused request goes again").next_at);
    wait_until("all of NIFTY's strikes stream", || market_data.status().requests.is_none()).await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(paper.orders(run_id).await.len(), 2);
    paper.stop().await;
}

#[tokio::test]
async fn c6_a_margin_calculator_slower_than_3_seconds_places_nothing_and_pauses_the_run() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.fake.fail_next(Call::Margin, Failure::Delay(Duration::from_secs(4)), 1);

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("margin_not_checked")));
    assert!(paper.orders(run_id).await.is_empty(), "nothing was sent");
    let (outcome, detail): (String, Option<String>) =
        sqlx::query_as("SELECT outcome, margin_detail FROM order_intent WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(outcome, "margin_not_checked");
    assert_eq!(detail.as_deref(), Some("the broker’s margin calculator did not answer within 3 seconds"));
    paper.stop().await;
}

#[tokio::test]
async fn a11_a_run_without_todays_broker_login_sends_nothing_and_follows_again_once_logged_in() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.app.engine.accounts().log_out(paper.account_id).await.unwrap();
    // The run's card is worked out again at its next second.
    paper.prices_at(monday_at(11, 24, 6)).await;
    let card = paper.wait_card(run_id, "waiting for the login", |card| card.waiting.is_some()).await;
    assert_eq!(card.waiting.as_ref().map(|w| w.code), Some("waiting_for_broker_login"));

    let decision_id = paper.post_side("Long", "11:23").await;
    let decided = paper.run_decision(decision_id).await;
    assert_eq!(decided, ("no_action".to_owned(), "waiting_for_broker_login".to_owned()));
    assert!(paper.orders(run_id).await.is_empty());

    paper.log_in_again().await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.wait_card(run_id, "ready again", |card| card.waiting.is_none()).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    paper.stop().await;
}

#[tokio::test]
async fn d5_signals_late_turn_the_light_red_then_the_legs_are_squared_off_and_the_run_pauses() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    // The last message came at 11:24:05: late after 1 min 30 s, at 11:25:35. The position is kept.
    paper.prices_at(monday_at(11, 25, 36)).await;
    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): signals late").await;
    assert!(notice.text.starts_with("No message since 11:24:05"), "{notice:?}");
    let card = paper.wait_card(run_id, "late", |card| card.signal.watch == "late").await;
    assert_eq!((card.state, card.status), ("long", "following"));
    // Rule I3 in the approved preview's words: red, with what the run holds.
    assert_eq!((card.light.tone, card.light.words.as_str()), ("error", "Holds Long · signals late"));
    assert_eq!(paper.orders(run_id).await.len(), 2, "nothing was squared off yet");

    // Still none 5 minutes after the last message (11:29:05): the legs are squared off and the run pauses.
    paper.prices_at(monday_at(11, 29, 6)).await;
    let card = paper.wait_card(run_id, "squared off", |card| card.status == "paused" && card.state == "flat").await;
    assert_eq!(card.status_reason, Some("signals_missing"));
    assert!(card.positions.is_empty());
    let legs: Vec<_> = paper.orders(run_id).await.iter().map(|o| o.leg().0.to_owned() + " " + o.leg().1).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call"]);
    let timer: (String, String, String) = sqlx::query_as(
        "SELECT trigger::text, action, reason FROM run_decision WHERE run_id = $1 AND trigger = 'timer'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(timer, ("timer".to_owned(), "square_off".to_owned(), "signals_missing".to_owned()));
    paper.stop().await;
}

#[tokio::test]
async fn d6_max_loss_reached_squares_everything_off_and_stops_the_run() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let mut form = paper.form("NIFTY ADC TF #1");
    // Bought at the ask and sold at the bid, the legs are worth 0.10 a unit less than they cost: 65 rupees on 650 units.
    form.max_loss = "50".to_owned();
    let run_id = paper.start_run_with(form).await;
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!(card.money.since_start, Some(Decimal::new(-65, 0)));

    // D6: checked every second on the latest prices.
    paper.prices_at(monday_at(11, 24, 6)).await;
    let card =
        paper.wait_card(run_id, "stopped at max loss", |card| card.status == "stopped" && card.state == "flat").await;
    assert_eq!(card.status_reason, Some("max_loss"));
    let legs: Vec<_> = paper.orders(run_id).await.iter().map(|o| o.leg().0.to_owned() + " " + o.leg().1).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call"]);
    let (stopped, loss): (i64, Option<String>) = sqlx::query_as(
        "SELECT count(*), max(details ->> 'loss') FROM run_event WHERE run_id = $1 AND details ? 'loss'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!((stopped, loss.as_deref()), (1, Some("65.00")), "max loss acts once, on the loss it saw");
    paper.stop().await;
}

#[tokio::test]
async fn b6_f5_f6_with_new_orders_stopped_an_opposite_message_only_closes_and_square_off_everything_stops_the_runs() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    paper.app.engine.runs().stop_new_orders(true, true).await.unwrap();
    // Q-10: Short squares the Long off and opens nothing.
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Short", "Long", "11:24", "11:24").await;
    let card = paper.wait_card(run_id, "flat", |card| card.state == "flat" && card.decision_id.is_none()).await;
    assert_eq!(card.status, "following");
    assert_eq!(paper.orders(run_id).await.len(), 4, "the Long was squared off, no Short opened");
    // The next Short message opens nothing while new orders are stopped.
    paper.prices_at(monday_at(11, 26, 5)).await;
    let decision_id = paper.post_held("Short", "Long", "11:24", "11:25").await;
    assert_eq!(paper.run_decision(decision_id).await, ("no_action".to_owned(), "new_orders_stopped".to_owned()));

    paper.app.engine.runs().allow_new_orders().await.unwrap();
    paper.prices_at(monday_at(11, 27, 5)).await;
    paper.post_held("Short", "Long", "11:24", "11:26").await;
    paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;

    // F6: Square off everything, only while new orders are stopped: the run squares off and stops.
    let refused = paper.app.engine.runs().square_off_everything().await.unwrap_err();
    assert_eq!(refused.code, "runs.new_orders_allowed");
    paper.app.engine.runs().stop_new_orders(true, true).await.unwrap();
    paper.app.engine.runs().square_off_everything().await.unwrap();
    let card =
        paper.wait_card(run_id, "stopped and flat", |card| card.status == "stopped" && card.state == "flat").await;
    assert!(card.positions.is_empty());
    assert_eq!(paper.orders(run_id).await.len(), 8);
    paper.stop().await;
}

#[tokio::test]
async fn f1_a_paused_run_logs_its_messages_without_following_them_and_resume_matches_the_next_one() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.app.engine.runs().pause(run_id).await.unwrap();
    let card = paper.card(run_id);
    assert_eq!((card.status, card.status_reason), ("paused", Some("by_owner")));
    assert_eq!(
        (card.light.tone, card.light.words.as_str(), card.light.short.as_str()),
        ("warn", "Paused by you", "Paused by you")
    );

    let decision_id = paper.post_side("Long", "11:23").await;
    assert_eq!(paper.run_decision(decision_id).await, ("no_action".to_owned(), "run_paused".to_owned()));
    assert!(paper.orders(run_id).await.is_empty());

    paper.app.engine.runs().resume(run_id).await.unwrap();
    assert_eq!(paper.card(run_id).status, "following");
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    let audit: Vec<String> = sqlx::query_scalar(
        "SELECT event FROM audit_event WHERE event IN ('run.paused', 'run.resumed') ORDER BY audit_id",
    )
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(audit, ["run.paused", "run.resumed"]);
    paper.stop().await;
}

#[tokio::test]
async fn f2_modify_squares_off_first_saves_the_new_settings_and_the_run_follows_again() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    let mut form = paper.form("NIFTY ADC TF #1");
    form.lots = "5".to_owned();
    paper.app.engine.runs().modify(run_id, form).await.unwrap();
    let card = paper
        .wait_card(run_id, "following again with 5 lots", |card| {
            card.status == "following" && card.lots == 5 && card.state == "flat"
        })
        .await;
    assert!(card.positions.is_empty(), "the Long was squared off first");
    assert_eq!(paper.orders(run_id).await.len(), 4);
    let (before, after): (String, String) = sqlx::query_as(
        "SELECT details -> 'before' ->> 'lots', details -> 'after' ->> 'lots' FROM audit_event WHERE event = 'run.modified'",
    )
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!((before.as_str(), after.as_str()), ("10", "5"));

    // The start setting is On: the strategy's next message opens Long again, with the new quantity.
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    let card = paper.wait_card(run_id, "Long again", |card| card.state == "long").await;
    let held: Vec<(&str, u32)> = card.positions.iter().map(|line| (line.kind, line.units)).collect();
    assert_eq!(held, [("call_leg", 325), ("put_leg", 325)]);
    paper.stop().await;
}

#[tokio::test]
async fn d4_at_15_15_a_run_holding_long_buys_its_hedge_and_stop_sells_it_with_the_legs() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(15, 13, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "15:12").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    // Rule D9 and the approved preview: the Scheduled card names the hedge's expiry, the one a new trade uses today
    // (rule C2: Monday is the trading day before NIFTY's Tuesday expiry, so the next one).
    let hedge_buy = card.schedule.iter().find(|action| action.kind == "hedge_buy").unwrap();
    assert_eq!(hedge_buy.what, "Buy hedge: PE about 3% below spot, 22 Dec, 10 lots");

    paper.prices_at(monday_at(15, 14, 5)).await;
    paper.post_held("Long", "Flat", "15:12", "15:13").await;
    paper.prices_at(monday_at(15, 15, 0)).await;
    let card = paper
        .wait_card(run_id, "hedge held", |card| card.positions.iter().any(|line| line.kind == "hedge" && !line.waiting))
        .await;
    let hedge = card.positions.iter().find(|line| line.kind == "hedge").unwrap();
    assert_eq!((hedge.side, hedge.option, hedge.units), ("bought", "PE", 650));
    // About 3% below spot: near 97% of NIFTY's 24,238.65, that is 23,511.49.
    assert!((Decimal::new(23_450, 0)..=Decimal::new(23_550, 0)).contains(&hedge.strike), "{hedge:#?}");
    let purposes: Vec<String> =
        sqlx::query_scalar("SELECT purpose FROM paper_order WHERE run_id = $1 ORDER BY sent_at")
            .bind(run_id)
            .fetch_all(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(purposes, ["leg", "leg", "hedge"]);

    paper.app.engine.runs().stop_run(run_id).await.unwrap();
    let card =
        paper.wait_card(run_id, "stopped and flat", |card| card.status == "stopped" && card.state == "flat").await;
    assert!(card.positions.is_empty(), "the hedge was sold with the legs");
    assert_eq!(paper.orders(run_id).await.len(), 6);
    paper.stop().await;
}

#[tokio::test]
async fn c8_a_buy_with_no_ask_is_sent_once_more_after_10_seconds_then_the_leg_fails_and_the_run_pauses() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    // Nobody sells the options: a paper buy cannot fill (its strike is still chosen on the last traded prices).
    paper.fake.set_asks(false);
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;

    // The Buy leg goes first and waits for an ask; the Sell leg is not sent meanwhile (rule C1).
    let orders = paper.wait_orders(run_id, 1).await;
    assert_eq!((orders[0].leg(), orders[0].attempt, orders[0].price.as_deref()), (("buy", "call", 650), 1, None));
    let card = paper.wait_card_quietly(run_id, "entering", |card| card.state == "entering_long").await;
    assert_eq!(card.state_words, "Entering Long (waiting for fills)");
    // Rule I3 in the approved preview's words: amber while it waits.
    let light = (card.light.tone, card.light.words.as_str(), card.light.short.as_str());
    assert_eq!(light, ("warn", "Entering Long · waiting for fills", "Entering Long · waiting for fills"));
    // C8: not filled at its check 10 seconds later, it is cancelled and sent once more...
    paper.app.set_clock(monday_at(11, 24, 16));
    let orders = paper.wait_orders(run_id, 2).await;
    assert_eq!((orders[1].leg(), orders[1].attempt), (("buy", "call", 650), 2));
    // ...and not filled at its own check either, the leg has failed: nothing is held and the run pauses, with an alert.
    paper.app.set_clock(monday_at(11, 24, 27));
    let card = paper.wait_card_quietly(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("order_failed")));
    assert!(card.positions.is_empty(), "{:#?}", card.positions);
    wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): an order failed").await;
    assert_eq!(paper.orders(run_id).await.len(), 2, "the put was never sold");
    assert_eq!(paper.cancels(run_id).await, ["not_filled_at_check", "not_filled_at_check"]);
    paper.stop().await;
}

#[tokio::test]
async fn g1_f4_orders_out_when_the_app_stopped_need_attention_and_check_positions_lets_the_run_go_on() {
    let paper = Paper::start().await;
    paper.fake.set_asks(false);
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    // The call's buy order is out, waiting for an ask, when the app stops.
    paper.wait_orders(run_id, 1).await;

    let mut paper = paper.restart().await;
    let card = paper.wait_card_quietly(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.state, "needs_attention");
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("orders_out_at_restart"));
    // Positions (brief ALG-8b B5): the record holds nothing and neither does the ledger; nothing shows as waiting.
    assert!(card.positions.is_empty(), "{:#?}", card.positions);
    // The start-up match is the last match, and names the run it did not match (B5's "Last match").
    let last = paper.app.engine.runs().published().last_match.expect("the start-up match");
    assert_eq!(
        (last.at, last.kind, last.matched, last.not_matched),
        (paper.app.now(), "start_up", vec![], vec![run_id])
    );
    // The order that was out can no longer fill: it is cancelled, so its chain ends (addendum D.1).
    assert_eq!(paper.cancels(run_id).await, ["app_stopped"]);
    let matched: Vec<bool> = sqlx::query_scalar("SELECT matched FROM match_result WHERE run_id = $1")
        .bind(run_id)
        .fetch_all(&mut paper.app.db().await)
        .await
        .unwrap();
    assert_eq!(matched, [false]);

    // F4: Check positions finds nothing on the paper ledger for the run; taking that as its record pauses the run.
    let check = paper.app.engine.runs().check_positions(run_id).await.unwrap();
    assert_eq!((check.ledger_holds, check.can_take), ("nothing", true));
    paper.app.engine.runs().take_position(run_id).await.unwrap();
    let card = paper.wait_card_quietly(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason, card.attention.is_none()), ("flat", Some("positions_checked"), true));
    paper.app.engine.runs().resume(run_id).await.unwrap();

    paper.keys_again().await;
    paper.fake.set_asks(true);
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_held("Long", "Flat", "11:23", "11:24").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    paper.stop().await;
}

#[tokio::test]
async fn b5_a_restart_with_the_put_sell_out_lists_the_bought_call_as_held_on_the_ledger_but_not_in_the_record() {
    let paper = Paper::start().await;
    paper.fake.set_bids(false);
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    // The call is bought at the ask; the put's sell order is out, waiting for a bid, when the app stops.
    paper.wait_orders(run_id, 2).await;

    let paper = paper.restart().await;
    let card = paper.wait_card_quietly(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("orders_out_at_restart"));
    // Brief ALG-8b B5: the ledger's bought call is listed, as trade 1's, and the record knows no leg of it.
    let lines: Vec<(&str, &str, bool, bool, Option<u32>)> =
        card.positions.iter().map(|line| (line.kind, line.side, line.missing, line.waiting, line.trade)).collect();
    assert_eq!(lines, [("other", "bought", false, false, Some(1))]);
    paper.stop().await;
}

#[tokio::test]
async fn e6_market_data_down_makes_the_pnl_unknown_opens_nothing_and_the_next_message_tries_again() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    // No prices since 11:24:05 (a muted feed): at 11:25:10 they are stale and the Data light is red; the runs see it
    // at their next second.
    paper.fake.set_muted(true);
    paper.app.set_clock(monday_at(11, 25, 10));
    let market_data = paper.app.engine.market_data();
    wait_until("the Data light red", || market_data.status().light.level == LightLevel::Error).await;
    paper.app.set_clock(monday_at(11, 25, 11));
    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): P&L unknown").await;
    assert!(notice.text.starts_with("A held contract has had no price, or Market Data is down."), "{notice:?}");
    let card = paper.wait_card_quietly(run_id, "P&L unknown", |card| card.money.open.is_none()).await;
    assert_eq!((card.state, card.status, card.light.tone), ("long", "following", "error"));
    // Known issue K-39 (brief ALG-8b B2): each leg shows its last seen price with that tick's time, its P&L unknown.
    let seen: Vec<(Option<rust_decimal::Decimal>, bool, bool)> =
        card.positions.iter().map(|line| (line.last_price, line.seen_price.is_some(), line.pnl.is_none())).collect();
    assert_eq!(seen, [(None, true, true), (None, true, true)], "{:#?}", card.positions);
    assert!(card.positions.iter().all(|line| line.seen_at.is_some_and(|at| at <= monday_at(11, 24, 5))));

    // A Short message: the reverse needs fresh prices; none come within 10 seconds, so nothing changes.
    let decision_id = paper.post_side_after("Short", "Long", "11:24").await;
    assert_eq!(paper.run_decision(decision_id).await.0, "reverse_to_short");
    paper.app.set_clock(monday_at(11, 25, 21));
    wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): Nothing placed").await;
    let card = paper.wait_card_quietly(run_id, "not placed", |card| card.not_placed_at.is_some()).await;
    assert_eq!((card.state, card.status), ("long", "following"), "the Long is kept");
    assert_eq!(paper.orders(run_id).await.len(), 2, "nothing was sent");

    // Market Data is back: the light turns green at its next second, and the next message reverses.
    paper.fake.set_muted(false);
    paper.prices_at(monday_at(11, 26, 4)).await;
    paper.prices_at(monday_at(11, 26, 5)).await;
    wait_until("the Data light no longer red", || market_data.status().light.level != LightLevel::Error).await;
    paper.post_held("Short", "Long", "11:24", "11:25").await;
    let card = paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;
    assert!(card.money.open.is_some());
    assert_eq!(paper.orders(run_id).await.len(), 6);
    paper.stop().await;
}

#[tokio::test]
async fn a11_a_broker_session_ended_in_market_hours_opens_nothing_and_the_run_waits_for_the_login() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    // The broker ends the session (another login elsewhere): the app finds out at its next call to the broker.
    paper.fake.end_interactive_sessions();
    paper.prices_at(monday_at(11, 25, 5)).await;
    let accounts = paper.app.engine.accounts();
    wait_until("the session ended", || {
        accounts.status().accounts.iter().any(|a| matches!(a.state, AccountState::Ended { .. }))
    })
    .await;

    // A Short message: the run waits for the login (rule A11) and keeps its Long; nothing is sent.
    let decision_id = paper.post_held("Short", "Long", "11:24", "11:24").await;
    assert_eq!(paper.run_decision(decision_id).await, ("no_action".to_owned(), "waiting_for_broker_login".to_owned()));
    let card = paper.wait_card(run_id, "waiting", |card| card.waiting.is_some()).await;
    assert_eq!(card.waiting.map(|w| w.code), Some("waiting_for_broker_login"));
    assert_eq!((card.state, card.status), ("long", "following"));
    assert_eq!(paper.orders(run_id).await.len(), 2);

    // Logged in again: the next message reverses.
    paper.log_in_again().await;
    paper.prices_at(monday_at(11, 26, 5)).await;
    paper.post_held("Short", "Long", "11:24", "11:25").await;
    paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;
    assert_eq!(paper.orders(run_id).await.len(), 6);
    paper.stop().await;
}

#[tokio::test]
async fn database_down_refuses_messages_and_sends_no_order_until_it_is_back() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    // The database stops taking connections and drops the app's.
    let mut admin = support::admin_connection("trading").await;
    let database = paper.app.database.clone();
    let allow = |allowed: bool| format!("ALTER DATABASE {database} ALLOW_CONNECTIONS {allowed}");
    sqlx::raw_sql(sqlx::AssertSqlSafe(allow(false))).execute(&mut admin).await.unwrap();
    // (Not an autovacuum worker that happens to be in it: this user may not end one.)
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND backend_type = 'client backend' AND pid <> pg_backend_pid()",
    )
    .bind(&database)
    .execute(&mut admin)
    .await
    .unwrap();

    // A message cannot be stored, so it is refused and nothing is traded on it.
    paper.prices_at(monday_at(11, 25, 5)).await;
    let mut body = support::message("ADC TF", "NIFTY", "Short", "11:24", &paper.secret);
    body["previous_side"] = "Long".into();
    let (status, reply) = paper.app.post(&body).await;
    assert_eq!(status, 503, "{reply}");
    assert!(reply["detail"].as_str().is_some_and(|d| d.ends_with("Nothing was traded.")), "{reply}");

    // Stop & square off is taken, but every order is written before it goes out, so none can go out yet: the run
    // stays squaring off over the next seconds. (Each write waits for the database a little, so the card is late.)
    paper.app.engine.runs().stop_run(run_id).await.unwrap();
    paper.prices_at(monday_at(11, 25, 6)).await;
    let card = paper.wait_card_quietly(run_id, "stopped by you", |card| card.status == "stopped").await;
    assert_eq!(card.state, "squaring_off");
    paper.prices_at(monday_at(11, 25, 7)).await;
    assert_eq!(paper.card(run_id).state, "squaring_off", "nothing filled while the database was down");

    // The database is back: the square-off goes out once, Buy leg first. The run tries again every second, so the
    // clock moves on until it has: on GitHub's Windows machine the first second's try did not get through (the
    // connections the database dropped may each take the pool's 2 s to be found dead there).
    sqlx::raw_sql(sqlx::AssertSqlSafe(allow(true))).execute(&mut admin).await.unwrap();
    paper.prices_at(monday_at(11, 25, 8)).await;
    paper.wait_card_ticking(run_id, "squared off", |card| card.state == "flat").await;
    let legs: Vec<String> = paper.orders(run_id).await.iter().map(|o| format!("{} {}", o.leg().0, o.leg().1)).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call"]);
    paper.stop().await;
}

#[tokio::test]
async fn c9_q20_an_order_the_database_does_not_take_at_once_is_tried_again_and_goes_out_once_written() {
    // Q-20: a paper order's write that the database does not take is tried again for up to 10 s before its step fails;
    // nothing goes out that is not written (rule C9). Here the square-off's first order waits for a lock on the paper
    // orders past the statement timeout (5 s), so that write fails; the next try waits too, and gets through once the
    // lock is gone.
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    let mut db = paper.app.db().await;
    let mut held = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE paper_order IN SHARE MODE").execute(&mut *held).await.unwrap();
    paper.app.engine.runs().stop_run(run_id).await.unwrap();
    paper.prices_at(monday_at(11, 25, 6)).await;
    let first = wait_for_a_write_waiting_on(&paper, "paper_order", None).await;
    wait_for_a_write_waiting_on(&paper, "paper_order", Some(&first)).await;
    held.rollback().await.unwrap();

    paper.wait_card(run_id, "squared off", |card| card.state == "flat").await;
    let orders = paper.orders(run_id).await;
    let legs: Vec<String> = orders.iter().map(|o| format!("{} {}", o.leg().0, o.leg().1)).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call"], "each order written once, the Buy leg first");
    paper.stop().await;
}

/// Waits until a statement of the engine waits for a lock on `table`, other than the one `seen` names, and returns it
/// (its backend and when the statement started).
async fn wait_for_a_write_waiting_on(paper: &Paper, table: &str, seen: Option<&str>) -> String {
    let mut db = paper.app.db().await;
    let deadline = std::time::Instant::now() + support::paper::RUN_WAIT;
    loop {
        let waiting: Vec<String> = sqlx::query_scalar(
            "SELECT format('%s %s', a.pid, a.query_start) FROM pg_locks l JOIN pg_stat_activity a ON a.pid = l.pid \
             WHERE NOT l.granted AND l.relation = $1::regclass \
             AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())",
        )
        .bind(table)
        .fetch_all(&mut db)
        .await
        .unwrap();
        if let Some(write) = waiting.into_iter().find(|write| Some(write.as_str()) != seen) {
            return write;
        }
        assert!(std::time::Instant::now() < deadline, "no write (other than {seen:?}) waited for {table}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a1_b1_one_message_reaches_two_runs_of_the_strategy_and_each_trades_its_own_lots_under_its_own_tag() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let first = paper.start_run().await;
    let second = paper.start_run_with(RunForm { lots: "3".to_owned(), ..paper.form("NIFTY ADC TF #2") }).await;

    let decision_id = paper.post_side("Long", "11:23").await;
    for run_id in [first, second] {
        paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    }
    // Rule B1 (addendum C.6): each run decides on its own, under the message's decision number.
    let mut decided: Vec<_> = paper
        .decision_lines(decision_id)
        .await
        .into_iter()
        .map(|line| (line.label, line.action, line.outcome))
        .collect();
    decided.sort();
    let placed = || Some("placed".to_owned());
    assert_eq!(
        decided,
        [
            ("NIFTY ADC TF #1".to_owned(), "enter_long".to_owned(), placed()),
            ("NIFTY ADC TF #2".to_owned(), "enter_long".to_owned(), placed()),
        ]
    );
    // Rule A1: each run trades only its own quantity (10 and 3 lots of 65 units).
    let first_orders = paper.orders(first).await;
    let second_orders = paper.orders(second).await;
    let first_legs: Vec<_> = first_orders.iter().map(OrderRow::leg).collect();
    let second_legs: Vec<_> = second_orders.iter().map(OrderRow::leg).collect();
    assert_eq!(first_legs, [("buy", "call", 650), ("sell", "put", 650)]);
    assert_eq!(second_legs, [("buy", "call", 195), ("sell", "put", 195)]);
    // Rule C9: every order carries its own run's number as its tag.
    let tags: Vec<(i32, i64)> =
        sqlx::query_as("SELECT run_number, count(*) FROM paper_order GROUP BY run_number ORDER BY run_number")
            .fetch_all(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(tags, [(paper.card(first).run_number, 2), (paper.card(second).run_number, 2)]);
    paper.stop().await;
}

#[tokio::test]
async fn i6_each_reason_alerts_once_per_run_in_10_minutes() {
    let paper = Paper::without_paper_money().await;
    paper.app.engine.runs().set_paper_money(paper.account_id, "1,000".to_owned()).await.unwrap();
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    let short = "NIFTY ADC TF #1 on NIFTY (PAPER): Margin short";

    // Too little paper money: the run pauses and alerts.
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "paused", |card| card.status_reason == Some("margin_short")).await;
    wait_for_notice(&mut events, short).await;
    // Resumed and refused again two minutes later: paused again, but the same reason does not alert again yet.
    paper.prices_at(monday_at(11, 26, 5)).await;
    paper.app.engine.runs().resume(run_id).await.unwrap();
    paper.wait_card(run_id, "following again", |card| card.status != "paused").await;
    paper.post_held("Long", "Flat", "11:23", "11:25").await;
    paper.wait_card(run_id, "paused again", |card| card.status_reason == Some("margin_short")).await;
    assert!(
        notices_so_far(&mut events, short).await.is_empty(),
        "a second alert for the same reason within 10 minutes"
    );
    // Ten minutes after the first alert (the watch is off while the run is paused), the same reason alerts again.
    paper.prices_at(monday_at(11, 35, 5)).await;
    paper.app.engine.runs().resume(run_id).await.unwrap();
    paper.wait_card(run_id, "following again", |card| card.status != "paused").await;
    paper.post_held("Long", "Flat", "11:23", "11:34").await;
    paper.wait_card(run_id, "paused a third time", |card| card.status_reason == Some("margin_short")).await;
    wait_for_notice(&mut events, short).await;
    paper.stop().await;
}
