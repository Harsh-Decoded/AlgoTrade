//! The last 15 minutes of a trading day through the whole engine on paper (brief ALG-24, decision 0050): options trade
//! until 15:45 IST while spot, the candles and the contracts expiring that day end at 15:30. What a run holds stays
//! guarded, the last candle's message is still traded, and nothing goes out in a contract that has expired. Needs
//! `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::time::Duration;

use domain::instruments::{Exchange, InstrumentKey};
use engine::accounts::AccountState;
use engine::events::EngineEvent;
use engine::market_data::{LightLevel, PricesHealth};
use engine::runs::{RunCard, RunForm};
use fake_xts::{Call, Failure};
use jiff::Timestamp;
use rust_decimal::Decimal;
use tokio::sync::broadcast;
use uuid::Uuid;

use support::days::{EXPIRY, FRI, MON, TUE, ema_band};
use support::ist;
use support::live::is_matched;
use support::paper::{Paper, wait_until};
use support::{notices_so_far, one_minute_form, wait_for_notice};

const RUN: &str = "NIFTY EMA Band #1";

/// EMA Band's run form: red after 11 minutes without a message, square off after 30.
fn form(paper: &Paper) -> RunForm {
    RunForm { alert_after_secs: 11 * 60, square_off_after_secs: 30 * 60, ..paper.form(RUN) }
}

/// Friday, EMA Band's run holding Long since the 15:05 message, up to 15:30: the 15:15 hedge if the form has one, a
/// message after each candle, and at 15:30 the spots stand still. The events are those from then on.
async fn long_at_15_30(form: impl FnOnce(&Paper) -> RunForm) -> (Paper, Uuid, broadcast::Receiver<EngineEvent>) {
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let run_id = paper.start_run_with(form(&paper)).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    for (minute, candle) in [(15, "15:05"), (25, "15:15")] {
        paper.market_until(run_id, ist(FRI, 15, minute, 1)).await;
        let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), candle).await;
        assert_eq!(paper.settle(run_id, decision_id).await.0, "no_action");
    }
    paper.market_until(run_id, ist(FRI, 15, 29, 59)).await;
    paper.fake.set_spots_stand_still(true);
    let events = paper.app.engine.subscribe();
    (paper, run_id, events)
}

/// The last candle's message (15:25 to 15:30), as TradingView sends it: at 15:30:36.
async fn last_message(paper: &Paper, run_id: Uuid, side: &str) -> i64 {
    paper.market_until(run_id, ist(FRI, 15, 30, 36)).await;
    let (previous, since) = if side == "Long" { ("Flat", "14:55") } else { ("Long", "15:25") };
    paper.post_on(FRI, side, previous, (FRI, since), "15:25").await
}

fn has_hedge(card: &RunCard) -> bool {
    card.positions.iter().any(|line| line.kind == "hedge")
}

/// What the run placed: when, for which operation, which step.
async fn placed(paper: &Paper, run_id: Uuid) -> Vec<(Timestamp, String, String)> {
    let rows: Vec<(jiff_sqlx::Timestamp, String, String)> = sqlx::query_as(
        "SELECT created_at, operation, step FROM order_intent WHERE run_id = $1 AND outcome = 'placed' \
          ORDER BY created_at, intent_id",
    )
    .bind(run_id)
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    rows.into_iter().map(|(at, operation, step)| (at.to_jiff(), operation, step)).collect()
}

async fn count(paper: &Paper, sql: &'static str, run_id: Uuid) -> i64 {
    sqlx::query_scalar(sql).bind(run_id).fetch_one(&mut paper.app.db().await).await.unwrap()
}

#[tokio::test]
async fn n2_max_loss_reached_at_15_40_squares_the_run_off() {
    let limited = |paper: &Paper| RunForm { max_loss: "50000".to_owned(), hedge_on: false, ..form(paper) };
    let (paper, run_id, _events) = long_at_15_30(limited).await;
    last_message(&paper, run_id, "Long").await;
    paper.market_until(run_id, ist(FRI, 15, 40, 0)).await;
    let card = paper.card(run_id);
    assert_eq!((card.state, card.status), ("long", "following"), "the limit is not reached yet: {:#?}", card.money);

    // The options fall while NIFTY 50 stands still: 200 points on 650 units.
    paper.fake.set_spot("NIFTY", 2_400_000);
    paper.market_until(run_id, ist(FRI, 15, 40, 1)).await;
    paper.market_until(run_id, ist(FRI, 15, 40, 2)).await;
    let card = paper.wait_card(run_id, "stopped", |card| card.status == "stopped" && card.state == "flat").await;
    assert_eq!(card.status_reason, Some("max_loss"));
    let (closed_at, ..) = placed(&paper, run_id).await.pop().unwrap();
    assert!((ist(FRI, 15, 40, 1)..=ist(FRI, 15, 40, 2)).contains(&closed_at), "{closed_at}");
    paper.stop().await;
}

#[tokio::test]
async fn n4_n5_n7_the_last_quarter_hour_is_guarded_without_a_false_alarm_and_the_pnl_is_kept_at_15_45() {
    let (paper, run_id, mut events) = long_at_15_30(form).await;
    let decision_id = last_message(&paper, run_id, "Long").await;
    assert_eq!(paper.settle(run_id, decision_id).await, ("no_action".to_owned(), "same_side".to_owned()));
    let market_data = paper.app.engine.market_data();
    let snapshots = "SELECT count(*) FROM pnl_snapshot WHERE run_id = $1";

    // N4: TradingView sends nothing after the last candle's message; 11 minutes later no run is late. N5: NIFTY 50 has
    // stood still for more than 60 s, and the Data light stays green while the options move.
    for minute in [32, 36, 41, 44] {
        paper.market_until(run_id, ist(FRI, 15, minute, 0)).await;
        let status = market_data.status();
        assert_eq!((status.light.level, &status.prices), (LightLevel::Ok, &PricesHealth::SpotEnded), "15:{minute}");
        let card = paper.card(run_id);
        assert_eq!((card.state, card.status, card.light.tone), ("long", "following", "ok"), "15:{minute}");
        assert_eq!((card.signal.watch, card.signal.kept), ("market_closed", false), "15:{minute}");
        assert!(card.money.open.is_some() && has_hedge(&card), "15:{minute}: {card:#?}");
        // N2: the record goes on being checked against the ledger every minute.
        let last = paper.app.engine.runs().published().last_match.expect("a match every minute");
        assert_eq!((last.kind, last.at, last.matched), ("minute", ist(FRI, 15, minute, 0), vec![run_id]));
    }
    assert_eq!(count(&paper, snapshots, run_id).await, 0, "the day is not over at 15:44");

    // N7: at 15:45 the day's P&L is kept.
    paper.fake.set_muted(true);
    paper.app.set_clock(ist(FRI, 15, 44, 1));
    paper.wait_runs_at(run_id, ist(FRI, 15, 44, 1)).await;
    let last = paper.card(run_id).money.since_start;
    assert!(last.is_some());
    paper.app.set_clock(ist(FRI, 15, 45, 0));
    paper.wait_runs_at(run_id, ist(FRI, 15, 45, 0)).await;
    let (day, taken_at, since_start): (jiff_sqlx::Date, jiff_sqlx::Timestamp, Option<String>) =
        sqlx::query_as("SELECT trading_day, taken_at, since_start::text FROM pnl_snapshot WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!((day.to_jiff(), taken_at.to_jiff()), (FRI, ist(FRI, 15, 45, 0)));
    assert_eq!(since_start.map(|money| money.parse::<Decimal>().unwrap()), last);
    let last = paper.app.engine.runs().published().last_match.unwrap();
    assert_eq!(last.at, ist(FRI, 15, 44, 0), "the last of the day's matches");
    let notices = notices_so_far(&mut events, "").await;
    assert!(notices.is_empty(), "a quiet evening: {notices:?}");
    paper.stop().await;
}

#[tokio::test]
async fn n5_options_that_stop_after_15_30_turn_the_data_light_red_and_the_pnl_unknown() {
    let (paper, run_id, mut events) = long_at_15_30(form).await;
    last_message(&paper, run_id, "Long").await;
    // SENSEX is picked too: BSE's options go on while NSE's stop.
    let market_data = paper.app.engine.market_data();
    market_data.pick(InstrumentKey::new(Exchange::Bse, "SENSEX")).await.unwrap();
    paper.subscriptions_sent().await;
    paper.market_until(run_id, ist(FRI, 15, 38, 0)).await;
    assert_eq!(market_data.status().prices, PricesHealth::SpotEnded);
    paper.fake.set_silent_options(Some(fake_xts::Exchange::Nse));
    paper.app.set_clock(ist(FRI, 15, 39, 1));
    paper.fake.push_ticks();
    wait_until("the Data light red", || market_data.status().light.level == LightLevel::Error).await;
    let stale = PricesHealth::Stale { name: "NIFTY option prices".to_owned(), since: Some(ist(FRI, 15, 38, 0)) };
    assert_eq!(market_data.status().prices, stale);
    paper.app.set_clock(ist(FRI, 15, 39, 2));
    paper.fake.push_ticks();
    wait_for_notice(&mut events, "P&L unknown").await;
    let card = paper.wait_card_quietly(run_id, "P&L unknown", |card| card.money.open.is_none()).await;
    assert_eq!((card.state, card.status), ("long", "following"));
    assert_eq!(market_data.status().prices, stale, "SENSEX's options do not stand in for NIFTY's");
    paper.stop().await;
}

#[tokio::test]
async fn n9_the_last_message_with_the_other_side_reverses_the_run_at_once_with_its_hedge() {
    let (paper, run_id, _events) = long_at_15_30(form).await;
    assert!(has_hedge(&paper.card(run_id)));
    let decision_id = last_message(&paper, run_id, "Short").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "reverse_to_short");
    let hedged_short = |card: &RunCard| card.state == "short" && has_hedge(card);
    let card = paper.wait_card(run_id, "Short with its hedge", hedged_short).await;
    assert!(!card.signal.kept, "nothing is left for 09:15");
    let hedge = card.positions.iter().find(|line| line.kind == "hedge").unwrap();
    assert_eq!((hedge.option, hedge.side), ("CE", "bought"), "the Short's hedge");
    let at = ist(FRI, 15, 30, 36);
    let evening: Vec<(String, String)> =
        placed(&paper, run_id).await.into_iter().filter(|(when, ..)| *when >= at).map(|(_, o, s)| (o, s)).collect();
    let step = |operation: &str, step: &str| (operation.to_owned(), step.to_owned());
    let reverse = ["close_legs", "open_legs", "sell_hedge"].map(|of_reverse| step("reverse_to_short", of_reverse));
    let mut steps = evening.clone();
    steps.sort();
    assert_eq!(steps[0], step("buy_hedge", "buy_hedge"), "{evening:?}");
    assert_eq!(steps[1..], reverse, "{evening:?}");

    // Nothing more that evening; on Monday the hedge is sold at 09:16.
    paper.market_until(run_id, ist(FRI, 15, 44, 0)).await;
    assert_eq!(placed(&paper, run_id).await.len(), 6);
    paper.fake.set_spots_stand_still(false);
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 16, 30)).await;
    let card = paper.wait_card(run_id, "the hedge sold", |card| !has_hedge(card)).await;
    assert_eq!(card.state, "short");
    let last = placed(&paper, run_id).await.pop().unwrap();
    assert_eq!(last, (ist(MON, 9, 16, 0), "sell_hedge".to_owned(), "sell_hedge".to_owned()));
    paper.stop().await;
}

#[tokio::test]
async fn n9_the_last_message_that_cannot_be_traded_is_kept_and_matched_at_09_15() {
    let (paper, run_id, mut events) = long_at_15_30(form).await;
    // The broker ends the session: the run cannot send when the last message comes.
    paper.market_until(run_id, ist(FRI, 15, 30, 30)).await;
    paper.fake.end_interactive_sessions();
    let accounts = paper.app.engine.accounts();
    paper.market_until(run_id, ist(FRI, 15, 31, 30)).await;
    wait_until("the session ended", || {
        accounts.status().accounts.iter().any(|a| matches!(a.state, AccountState::Ended { .. }))
    })
    .await;
    // N2: a login that ends in the last quarter of an hour is as serious as before 15:30.
    wait_for_notice(&mut events, "The broker ended CLIENT-04’s session").await;
    let level: String = sqlx::query_scalar("SELECT level::text FROM notice WHERE title LIKE 'The broker ended%'")
        .fetch_one(&mut paper.app.db().await)
        .await
        .unwrap();
    assert_eq!(level, "error");
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    // Listed like every message kept for the open.
    assert_eq!(paper.run_decision(decision_id).await, ("no_action".to_owned(), "market_closed".to_owned()));
    let card = paper.wait_card(run_id, "the message kept", |card| card.signal.kept).await;
    assert_eq!(card.state, "long");
    let sent = placed(&paper, run_id).await.len();

    // Logged in again the same evening: the message stays kept, nothing is sent.
    paper.log_in_again().await;
    paper.market_until(run_id, ist(FRI, 15, 40, 0)).await;
    let card = paper.card(run_id);
    assert_eq!(
        (card.signal.kept, card.light.words.as_str()),
        (true, "Following · the last message is matched at 09:15")
    );
    assert_eq!(placed(&paper, run_id).await.len(), sent);

    paper.fake.set_spots_stand_still(false);
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    let card = paper.wait_card(run_id, "Short from the kept message", |card| card.state == "short").await;
    assert!(!card.signal.kept);
    paper.stop().await;
}

#[tokio::test]
async fn n9_the_last_message_without_prices_for_a_strike_places_nothing_and_is_matched_at_09_15() {
    let (paper, run_id, mut events) = long_at_15_30(form).await;
    let sent = placed(&paper, run_id).await.len();
    // The options' prices stop at 15:30:00, so 61 seconds later no strike can be chosen (rule C4).
    paper.market_until(run_id, ist(FRI, 15, 30, 0)).await;
    paper.fake.set_muted(true);
    paper.app.set_clock(ist(FRI, 15, 31, 1));
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    assert_eq!(paper.run_decision(decision_id).await.0, "reverse_to_short");
    paper.app.set_clock(ist(FRI, 15, 31, 12));
    let notice = wait_for_notice(&mut events, "Nothing placed").await;
    assert!(notice.text.ends_with("The run keeps what it holds; it tries again at 09:15."), "{notice:?}");
    let card = paper.wait_card_quietly(run_id, "the message kept", |card| card.signal.kept).await;
    assert_eq!((card.state, card.status), ("long", "following"));
    assert_eq!(placed(&paper, run_id).await.len(), sent);

    paper.fake.set_muted(false);
    paper.fake.set_spots_stand_still(false);
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    let card = paper.wait_card(run_id, "Short from the kept message", |card| card.state == "short").await;
    // The evening's change is made now: nothing of "change not made" stays on the card.
    assert_eq!((card.not_placed_at, card.signal.kept, card.light.tone), (None, false, "ok"), "{:?}", card.light);
    paper.stop().await;
}

#[tokio::test]
async fn n9_the_last_message_that_came_by_15_32_is_traded_when_its_margin_is_known_after_it() {
    let (paper, run_id, _events) = long_at_15_30(form).await;
    paper.market_until(run_id, ist(FRI, 15, 31, 55)).await;
    paper.fake.fail_next(Call::Margin, Failure::Delay(Duration::from_secs(1)), 1);
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    let waiting = |card: &RunCard| card.preparing.is_some() && card.state == "long";
    paper.wait_card_quietly(run_id, "asking for the margin", waiting).await;
    paper.app.set_clock(ist(FRI, 15, 32, 2));
    assert_eq!(paper.settle(run_id, decision_id).await.0, "reverse_to_short");
    let card = paper.wait_card(run_id, "Short", |card| card.state == "short").await;
    assert!(!card.signal.kept);
    paper.stop().await;
}

#[tokio::test]
async fn n9_the_last_message_that_comes_while_orders_are_out_is_kept_and_matched_at_09_15() {
    // ADC TF: the 15:28 candle turns to Short and the last one back to Long, while nobody sells the put that the
    // reverse buys back first. The prices keep coming in between: after more than 60 s without one the Data light is
    // red for a moment, and a message that comes then opens nothing (rule E6).
    let paper = Paper::start_on(FRI, one_minute_form("ADC TF")).await;
    paper.prices_at(ist(FRI, 15, 28, 5)).await;
    let run_id = paper.start_run_with(RunForm { hedge_on: false, ..paper.form("NIFTY ADC TF #1") }).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "15:27"), "15:27").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    paper.fake.set_asks(false);
    paper.market_until(run_id, ist(FRI, 15, 29, 55)).await;
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:28"), "15:28").await;
    assert_eq!(paper.run_decision(decision_id).await.0, "reverse_to_short");
    paper.wait_card(run_id, "the reverse's orders out", |card| card.state == "reversing").await;
    paper.wait_orders(run_id, 3).await;

    paper.fake.set_spots_stand_still(true);
    paper.app.set_clock(ist(FRI, 15, 30, 2));
    let decision_id = paper.post_on(FRI, "Long", "Short", (FRI, "15:29"), "15:29").await;
    assert_eq!(paper.run_decision(decision_id).await, ("no_action".to_owned(), "market_closed".to_owned()));
    paper.wait_card(run_id, "the message kept", |card| card.signal.kept).await;
    paper.fake.set_asks(true);
    paper.market_until(run_id, ist(FRI, 15, 31, 0)).await;
    let card = paper.wait_card(run_id, "Short", |card| card.state == "short").await;
    assert!(card.signal.kept);

    paper.fake.set_spots_stand_still(false);
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    let card = paper.wait_card(run_id, "Long from the kept message", |card| card.state == "long").await;
    assert!(!card.signal.kept);
    paper.stop().await;
}

#[tokio::test]
async fn n9_a_message_after_15_32_is_kept_also_when_the_app_is_opened_again_before_09_15() {
    let (paper, run_id, _events) = long_at_15_30(form).await;
    paper.market_until(run_id, ist(FRI, 15, 32, 5)).await;
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    assert_eq!(paper.settle(run_id, decision_id).await, ("no_action".to_owned(), "market_closed".to_owned()));
    let paper = paper.restart_at(ist(FRI, 15, 33, 0)).await;
    let card = paper.card(run_id);
    assert_eq!((card.state, card.signal.kept, card.signal.decision_id), ("long", true, Some(decision_id)));
    paper.stop().await;
}

#[tokio::test]
async fn n9_a_run_started_after_15_30_takes_the_days_last_message_and_enters_at_09_15() {
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.fake.set_spots_stand_still(true);
    paper.prices_at(ist(FRI, 15, 30, 36)).await;
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    paper.prices_at(ist(FRI, 15, 35, 0)).await;
    let plan = paper.app.engine.runs().plan(&form(&paper)).await.unwrap();
    let at_start = plan.will_do.iter().find(|line| line.key == "at_start").expect("what the run does at start");
    let kept = "EMA Band says Short: the run keeps this message and the run enters Short at 09:15 ";
    assert!(at_start.words.starts_with(kept), "{at_start:?}");
    let run_id = paper.start_run_with(form(&paper)).await;
    let card = paper.wait_card(run_id, "the day's last message kept", |card| card.signal.kept).await;
    assert_eq!((card.state, card.signal.decision_id), ("flat", Some(decision_id)));
    paper.market_until(run_id, ist(FRI, 15, 44, 0)).await;
    assert_eq!(placed(&paper, run_id).await, [], "nothing that evening");

    paper.fake.set_spots_stand_still(false);
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    paper.wait_card(run_id, "Short from the kept message", |card| card.state == "short").await;
    paper.stop().await;
}

#[tokio::test]
async fn n2_n9_live_the_last_message_reverses_the_run_at_the_broker_and_the_match_goes_on_until_15_45() {
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.go_live().await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let form =
        RunForm { alert_after_secs: 11 * 60, square_off_after_secs: 30 * 60, ..paper.live_form("NIFTY EMA Band live") };
    let run_id = paper.start_live_run(form).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    let hedged = |state: &'static str| {
        move |card: &RunCard| card.state == state && card.decision_id.is_none() && has_hedge(card)
    };
    paper.prices_at(ist(FRI, 15, 15, 0)).await;
    paper.wait_card(run_id, "Long with its hedge at the broker", hedged("long")).await;
    paper.prices_at(ist(FRI, 15, 25, 1)).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "15:15").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "no_action");
    assert_eq!(paper.live_orders(run_id).await.len(), 3);

    paper.prices_at(ist(FRI, 15, 30, 36)).await;
    paper.fake.set_spots_stand_still(true);
    let decision_id = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "reverse_to_short");
    paper.wait_card(run_id, "Short with its hedge at the broker", hedged("short")).await;
    let orders = paper.live_orders(run_id).await;
    let mut sent: Vec<_> =
        orders[3..].iter().map(|o| (o.purpose.as_str(), o.side.as_str(), o.option_type.as_str())).collect();
    sent.sort_unstable();
    let hedges = [("hedge", "buy", "call"), ("hedge", "sell", "put")];
    let legs = [("leg", "buy", "put"), ("leg", "buy", "put"), ("leg", "sell", "call"), ("leg", "sell", "call")];
    assert_eq!(sent, [&hedges[..], &legs[..]].concat());
    assert!(orders.iter().all(|order| order.state.as_deref() == Some("filled")), "{orders:#?}");

    // N2: the match with the broker goes on every minute while options trade.
    paper.prices_at(ist(FRI, 15, 44, 1)).await;
    let matched_at_15_44 = |card: &RunCard| {
        is_matched(card)
            && card.broker_match.as_ref().and_then(|line| line.at).is_some_and(|at| at >= ist(FRI, 15, 44, 0))
    };
    paper.wait_card_ticking(run_id, "matched with the broker at 15:44", matched_at_15_44).await;
    paper.stop().await;
}

#[tokio::test]
async fn n6_live_a_roll_still_open_at_15_30_is_cancelled_and_its_legs_are_left_to_the_exchange() {
    // The same evening with a live run: the roll's first order, a limit to buy the sold put back, is still open at the
    // broker at 15:30.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.go_live().await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let form = RunForm {
        alert_after_secs: 11 * 60,
        square_off_after_secs: 30 * 60,
        hedge_on: false,
        ..paper.live_form("NIFTY EMA Band live")
    };
    let run_id = paper.start_live_run(form).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;

    paper.fake.set_dataset(fake_xts::Dataset::standard(TUE));
    paper.fake.set_fills(fake_xts::Fills::Nothing);
    let mut paper = paper.restart_at(ist(TUE, 15, 29, 20)).await;
    paper.keys_again().await;
    paper.wait_card_ticking(run_id, "the roll's orders out", |card| card.state == "rolling").await;
    paper.wait_card(run_id, "the first order at the broker", |_| paper.fake.placed_orders().len() == 3).await;

    paper.fake.set_spots_stand_still(true);
    paper.prices_at(ist(TUE, 15, 30, 5)).await;
    let left = |card: &RunCard| card.attention.as_ref().is_some_and(|why| why.code == "left_to_settlement");
    paper.wait_card_ticking(run_id, "the order cancelled, the legs left to the exchange", left).await;
    paper.prices_at(ist(TUE, 15, 40, 0)).await;
    let orders = paper.live_orders(run_id).await;
    let sent: Vec<_> = orders.iter().map(|order| (order.leg(), order.try_number)).collect();
    assert_eq!(sent.len(), 3, "nothing after 15:30: {sent:?}");
    assert_eq!(sent[2], (("buy", "put", 1), 1));
    assert_eq!(orders[2].state.as_deref(), Some("cancelled"), "{:#?}", orders[2]);
    paper.stop().await;
}

#[tokio::test]
async fn n6_a_roll_still_out_at_15_30_sends_nothing_more_in_the_expired_contract_and_its_legs_are_settled() {
    // Friday's Long is in the contracts that expire on Tuesday. The app is closed until Tuesday 15:28:40, long after the
    // 13:30 roll, and nobody sells the options then: the roll's first order still waits for an ask at 15:30.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let run_id = paper.start_run_with(RunForm { hedge_on: false, ..form(&paper) }).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    let held: Vec<_> = paper.card(run_id).positions.iter().map(|line| line.expiry).collect();
    assert_eq!(held, [EXPIRY, EXPIRY]);

    paper.fake.set_dataset(fake_xts::Dataset::standard(TUE));
    paper.fake.set_asks(false);
    let mut paper = paper.restart_at(ist(TUE, 15, 28, 40)).await;
    let mut events = paper.app.engine.subscribe();
    paper.keys_again().await;
    paper.wait_card_ticking(run_id, "the roll's orders out", |card| card.state == "rolling").await;
    let before = paper.wait_orders(run_id, 3).await;
    assert_eq!((before[2].leg(), before[2].attempt), (("buy", "put", 650), 1), "the roll buys the sold put back first");

    // At its check the order is not filled, and the contract has stopped trading: the second try is not sent, the step
    // has failed, and at the next second both legs are settled. The check is 10 s after the order went out, which on a
    // slow machine is shortly before 15:30.
    paper.fake.set_spots_stand_still(true);
    let checked_at = ist(TUE, 15, 30, 5).max(paper.app.now() + jiff::SignedDuration::from_secs(10));
    paper.app.set_clock(checked_at);
    wait_for_notice(&mut events, "needs attention").await;
    let why: String = sqlx::query_scalar(
        "SELECT details ->> 'detail' FROM run_event WHERE run_id = $1 AND event = 'run.needs_attention'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert!(why.ends_with(" stopped trading at 15:30 on its expiry day"), "{why}");
    paper.app.set_clock(checked_at + jiff::SignedDuration::from_secs(1));
    wait_for_notice(&mut events, "settled at expiry").await;
    let settled =
        |card: &RunCard| card.attention.as_ref().is_some_and(|attention| attention.code == "settled_at_expiry");
    paper.wait_card_quietly(run_id, "settled", settled).await;
    paper.fake.set_asks(true);
    paper.market_until(run_id, ist(TUE, 15, 44, 0)).await;
    let orders = paper.orders(run_id).await;
    assert_eq!(orders.len(), 3, "nothing after 15:30: {orders:?}");
    let settled: Vec<(String, jiff_sqlx::Timestamp)> =
        sqlx::query_as("SELECT kind, filled_at FROM paper_fill WHERE run_id = $1 AND kind = 'expiry_settlement'")
            .bind(run_id)
            .fetch_all(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(settled.len(), 2, "both legs, once");
    assert!(settled.iter().all(|(_, at)| at.to_jiff() < ist(TUE, 15, 31, 0)), "{settled:?}");
    // Until Check positions the card still shows what the record says, as no longer on the ledger (rule B5).
    let positions = paper.card(run_id).positions;
    assert!(positions.len() == 2 && positions.iter().all(|line| line.missing), "{positions:#?}");
    paper.stop().await;
}

#[tokio::test]
async fn n6_legs_that_expired_while_the_app_was_closed_are_settled_once_spot_has_a_price() {
    // The app was closed from Friday evening until Tuesday 15:35: the roll never ran, and the legs expired at 15:30.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let run_id = paper.start_run_with(RunForm { hedge_on: false, ..form(&paper) }).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:55"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");

    paper.fake.set_dataset(fake_xts::Dataset::standard(TUE));
    paper.fake.set_spots_stand_still(true);
    let mut paper = paper.restart_at(ist(TUE, 15, 35, 0)).await;
    let mut events = paper.app.engine.subscribe();
    // Right after the start there is no spot price yet: the settlement waits for it.
    for second in 1..=60 {
        paper.app.set_clock(ist(TUE, 15, 35, second));
        tokio::time::sleep(Duration::from_millis(20)).await;
        if paper.app.engine.runs().published().at > Some(ist(TUE, 15, 35, 0)) {
            break;
        }
    }
    assert!(paper.app.engine.runs().published().at > Some(ist(TUE, 15, 35, 0)), "the runs have had a tick");
    let notices = notices_so_far(&mut events, "expiry").await;
    assert!(notices.is_empty(), "{notices:?}");
    assert!(paper.card(run_id).attention.is_none(), "{:?}", paper.card(run_id).attention);
    paper.keys_again().await;
    let at = paper.app.now() + jiff::SignedDuration::from_secs(1);
    paper.prices_at(at).await;
    let settled =
        |card: &RunCard| card.attention.as_ref().is_some_and(|attention| attention.code == "settled_at_expiry");
    paper.wait_card_quietly(run_id, "settled", settled).await;
    let notice = wait_for_notice(&mut events, "settled at expiry").await;
    assert!(notice.text.contains("settled at their intrinsic value from spot"), "{notice:?}");
    let settlements = "SELECT count(*) FROM paper_fill WHERE run_id = $1 AND kind = 'expiry_settlement'";
    assert_eq!(count(&paper, settlements, run_id).await, 2);
    paper.stop().await;
}
