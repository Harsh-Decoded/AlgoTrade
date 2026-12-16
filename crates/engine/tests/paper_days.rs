//! The plan's worked examples and its sample expiry week replayed through the whole engine on paper (brief ALG-8 part
//! 8a test plan; addendum G.2, G.4 and G.5): messages as TradingView sends them, prices from the pretend XTS that carry
//! the test clock's time, the run's decisions, its paper orders and fills, its timers. The same days go through the
//! trading rules alone in tests/scenarios. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET
//! from .env.

mod support;

use std::time::{Duration, Instant};

use engine::reporting::chain::{ChainStep, Trigger};
use engine::reporting::{DayQuery, DecisionsQuery, HistoryQuery};
use engine::strategies::{SettingsForm, StrategyForm};
use jiff::Timestamp;
use jiff::civil::{Date, date};
use sqlx::Connection;
use uuid::Uuid;

use support::paper::{Paper, RUN_WAIT};
use support::{chain_steps, ist, monday, one_minute_form, wait_for_notice};

/// The week of the plan's sample (p.17-18) on the test calendar: NIFTY's weekly expiry is Tuesday 15 Dec 2026, the
/// next one Tuesday 22 Dec.
const FRI: Date = date(2026, 12, 11);
const MON: Date = date(2026, 12, 14);
const TUE: Date = date(2026, 12, 15);
const WED: Date = date(2026, 12, 16);
const EXPIRY: Date = TUE;
const NEXT_EXPIRY: Date = date(2026, 12, 22);

/// EMA Band (plan p.10): 10-minute candles; red after 11 minutes without a message, square off after 30.
fn ema_band() -> StrategyForm {
    StrategyForm {
        preset: "other".into(),
        name: "EMA Band".into(),
        settings: SettingsForm {
            candle_minutes: 10,
            sends_long: true,
            sends_short: true,
            sends_flat: true,
            alert_after_secs: 11 * 60,
            square_off_after_secs: 30 * 60,
        },
    }
}

/// One minute's message of a replay: when it is received (IST, on the replay's day) and what it says.
struct Minute {
    received: (i8, i8),
    side: &'static str,
    previous: &'static str,
    since: &'static str,
}

/// ADC TF's messages received at each minute from `from` to `to` (both included): `side` since the candle starting at
/// `since`, after `previous`.
fn every_minute(
    from: (i8, i8),
    to: (i8, i8),
    side: &'static str,
    previous: &'static str,
    since: &'static str,
) -> Vec<Minute> {
    let first = i16::from(from.0) * 60 + i16::from(from.1);
    let last = i16::from(to.0) * 60 + i16::from(to.1);
    (first..=last)
        .map(|minute| Minute {
            received: (i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap()),
            side,
            previous,
            since,
        })
        .collect()
}

/// "HH:MM" of the 1-minute candle that closed at `received`.
fn closed_candle(received: (i8, i8)) -> String {
    let minute = i16::from(received.0) * 60 + i16::from(received.1) - 1;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// Sends each message at its minute, as its candle closes, and waits until the run has acted on it; returns each
/// message's time with the run's action and reason.
async fn replay(paper: &Paper, run_id: Uuid, day: Date, minutes: &[Minute]) -> Vec<((i8, i8), String, String)> {
    let mut decided = Vec::with_capacity(minutes.len());
    for minute in minutes {
        let (hour, min) = minute.received;
        paper.prices_at(ist(day, hour, min, 0)).await;
        let candle = closed_candle(minute.received);
        let decision_id = paper.post_on(day, minute.side, minute.previous, (day, minute.since), &candle).await;
        let (action, reason) = paper.settle(run_id, decision_id).await;
        decided.push((minute.received, action, reason));
    }
    decided
}

#[tokio::test]
async fn plan_p8_the_app_starts_at_09_58_enters_long_at_the_10_00_close_reverses_at_10_41_and_squares_off_at_11_16() {
    // Plan p.8: ADC TF turned Long at 09:42; the app is switched on at 09:58 and waits for the first message, the
    // 10:00 candle's. Then (as in tests/scenarios) Short from the 10:40 candle and Flat from the 11:15 candle.
    let paper = Paper::start().await;
    let day = monday();
    paper.prices_at(ist(day, 9, 58, 0)).await;
    let run_id = paper.start_run().await;
    assert_eq!(paper.card(run_id).state, "flat", "nothing is held before the first message");

    let mut minutes = every_minute((10, 1), (10, 40), "Long", "Flat", "09:42");
    minutes.extend(every_minute((10, 41), (11, 15), "Short", "Long", "10:40"));
    minutes.extend(every_minute((11, 16), (11, 30), "Flat", "Short", "11:15"));
    let decided = replay(&paper, run_id, day, &minutes).await;

    let traded: Vec<_> = decided
        .iter()
        .filter(|(_, action, _)| action != "no_action")
        .map(|(at, action, _)| (*at, action.as_str()))
        .collect();
    assert_eq!(traded, [((10, 1), "enter_long"), ((10, 41), "reverse_to_short"), ((11, 16), "square_off")]);
    let same_side = decided.iter().filter(|(_, action, reason)| action == "no_action" && reason == "same_side").count();
    assert_eq!(same_side, 39 + 34 + 14, "repeated sides change nothing");

    // The Long opens Buy CE first; the reverse buys the sold PE back first, then opens the Short Buy PE first; Flat
    // buys the sold CE back first.
    let legs: Vec<String> = paper.orders(run_id).await.iter().map(|o| format!("{} {}", o.leg().0, o.leg().1)).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call", "buy put", "sell call", "buy call", "sell put"]);
    let card = paper.card(run_id);
    assert_eq!((card.state, card.status), ("flat", "following"));
    assert!(card.positions.is_empty());
    paper.stop().await;
}

#[tokio::test]
async fn plan_p10_a_restart_at_11_05_finds_both_legs_keeps_long_and_the_next_message_trades_nothing() {
    // Plan p.10: ADC TF holds Long 5,005 (77 lots) when the PC restarts at 11:05. At 11:07 the app is back, finds both
    // legs still open (on the paper ledger), marks the run Long and waits. The next message says Long: nothing is traded.
    let paper = Paper::without_paper_money().await;
    paper.app.engine.runs().set_paper_money(paper.account_id, "5,00,00,000".to_owned()).await.unwrap();
    let day = monday();
    paper.prices_at(ist(day, 10, 59, 0)).await;
    let mut form = paper.form("NIFTY ADC TF #1");
    form.lots = "77".to_owned();
    let run_id = paper.start_run_with(form).await;
    let decided = replay(&paper, run_id, day, &every_minute((11, 0), (11, 5), "Long", "Flat", "09:42")).await;
    assert_eq!((decided[0].1.as_str(), decided[5].1.as_str()), ("enter_long", "no_action"));
    assert_eq!(paper.card(run_id).units, Some(5005));
    let sent = paper.orders(run_id).await.len();
    assert_eq!(sent, 6, "27 + 27 + 23 lots for each leg");

    let mut paper = paper.restart_at(ist(day, 11, 7, 0)).await;
    let card = paper.wait_card(run_id, "Long after the restart", |card| card.state == "long").await;
    assert_eq!((card.status, card.attention), ("following", None));
    // The every-minute match (rule G2) found the record and the ledger alike before the stop, and so did the start-up's.
    let matched: Vec<(String, bool)> =
        sqlx::query_as("SELECT kind, matched FROM match_result WHERE run_id = $1 ORDER BY match_id")
            .bind(run_id)
            .fetch_all(&mut paper.app.db().await)
            .await
            .unwrap();
    assert!(matched.iter().all(|(_, matched)| *matched), "{matched:?}");
    assert_eq!(matched.last().map(|(kind, _)| kind.as_str()), Some("start_up"));

    paper.keys_again().await;
    let decided = replay(&paper, run_id, day, &every_minute((11, 7), (11, 9), "Long", "Flat", "09:42")).await;
    assert!(decided.iter().all(|(_, action, reason)| action == "no_action" && reason == "same_side"), "{decided:?}");
    assert_eq!(paper.orders(run_id).await.len(), sent, "nothing was traded after the restart");
    let card = paper.card(run_id);
    assert_eq!((card.state, card.signal.watch), ("long", "on_time"));
    paper.stop().await;
}

#[tokio::test]
async fn plan_p10_signals_stop_at_13_02_red_at_13_03_30_green_at_13_05_and_nothing_is_traded() {
    // Plan p.10: ADC TF is Long. Messages stop at 13:02; at 13:03:30 the light turns red and an alert is sent, but the
    // Long stays open. At 13:05 the message says Long: the light turns green and nothing is traded.
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    let day = monday();
    paper.prices_at(ist(day, 12, 59, 0)).await;
    let run_id = paper.start_run().await;
    let decided = replay(&paper, run_id, day, &every_minute((13, 0), (13, 2), "Long", "Flat", "12:40")).await;
    assert_eq!(decided[0].1, "enter_long");

    paper.prices_at(ist(day, 13, 3, 29)).await;
    let card = paper.wait_card(run_id, "on time", |card| card.state == "long").await;
    assert_eq!((card.signal.watch, card.light.tone), ("on_time", "ok"));
    paper.prices_at(ist(day, 13, 3, 30)).await;
    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): signals late").await;
    assert!(notice.text.starts_with("No message since 13:02:00"), "{notice:?}");
    let card = paper.wait_card(run_id, "red", |card| card.light.tone == "error").await;
    assert_eq!((card.state, card.status, card.signal.watch), ("long", "following", "late"));

    let decided = replay(&paper, run_id, day, &every_minute((13, 5), (13, 10), "Long", "Flat", "12:40")).await;
    assert!(decided.iter().all(|(_, action, reason)| action == "no_action" && reason == "same_side"), "{decided:?}");
    let card = paper.card(run_id);
    assert_eq!((card.state, card.signal.watch, card.light.tone), ("long", "on_time", "ok"));
    assert_eq!(paper.orders(run_id).await.len(), 2, "only the first entry");
    paper.stop().await;
}

#[tokio::test]
async fn pick_16_a_tick_held_up_past_the_next_second_still_turns_the_light_red_at_13_03_30() {
    // PICK 16: the runs check their timers and the watch every second. Plan p.10's messages stop at 13:02, so at
    // 13:03:30 the light turns red. Here the 13:03:00 tick is held up (its minute match waits for the database) until
    // the clock has reached 13:03:30: the 13:03:30 tick follows at once, and does not wait for 13:03:31 (K-40).
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    let day = monday();
    paper.prices_at(ist(day, 12, 59, 0)).await;
    let run_id = paper.start_run().await;
    replay(&paper, run_id, day, &every_minute((13, 0), (13, 2), "Long", "Flat", "12:40")).await;
    paper.wait_card(run_id, "Long held", |card| card.state == "long").await;

    let mut db = paper.app.db().await;
    let mut held = db.begin().await.unwrap();
    sqlx::query("LOCK TABLE match_result IN SHARE MODE").execute(&mut *held).await.unwrap();
    paper.prices_at(ist(day, 13, 3, 0)).await;
    wait_for_a_wait_on(&paper, "match_result").await;
    paper.prices_at(ist(day, 13, 3, 30)).await;
    held.rollback().await.unwrap();

    let notice = wait_for_notice(&mut events, "NIFTY ADC TF #1 on NIFTY (PAPER): signals late").await;
    assert!(notice.text.starts_with("No message since 13:02:00"), "{notice:?}");
    let card = paper.wait_card(run_id, "red", |card| card.light.tone == "error").await;
    assert_eq!((card.state, card.signal.watch), ("long", "late"));
    paper.stop().await;
}

/// Waits until a statement of the engine waits for a lock on `table` of the test's database.
async fn wait_for_a_wait_on(paper: &Paper, table: &str) {
    let mut db = paper.app.db().await;
    let deadline = Instant::now() + RUN_WAIT;
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_locks WHERE NOT granted AND relation = $1::regclass \
             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
        )
        .bind(table)
        .fetch_one(&mut db)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        assert!(Instant::now() < deadline, "nothing waited for {table}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a12_d1_a_run_started_before_the_open_takes_the_last_days_newest_message_and_matches_it_at_09_15_00() {
    // Rule B5: Friday's last candle closes with the market at 15:30, so its message (Long) is kept for the next open.
    // Rule A12: a run started on Monday before the open takes it as its first message; rule D1: at 09:15:00 it acts.
    let paper = Paper::start_on(FRI, one_minute_form("ADC TF")).await;
    paper.app.set_clock(ist(FRI, 15, 30, 1));
    let friday = paper.post_on(FRI, "Long", "Flat", (FRI, "14:02"), "15:29").await;
    paper.morning(MON).await;
    let run_id = paper.start_run().await;

    let card = paper.card(run_id);
    assert_eq!((card.state, card.status), ("flat", "following"), "nothing is held before the open");
    assert_eq!(
        (card.signal.side.as_deref(), card.signal.decision_id, card.signal.kept),
        (Some("long"), Some(friday), true)
    );
    let kept = card.schedule.iter().find(|action| action.kind == "kept_message").expect("the 09:15 match is scheduled");
    assert_eq!((kept.at, kept.what.as_str()), (ist(MON, 9, 15, 0), "Match the kept message (Long)"));

    paper.market_until(run_id, ist(MON, 9, 15, 0)).await;
    // The clock stays at 09:15:00 while the entry is priced: moved on meanwhile, it would date the pricing 09:15:01.
    paper.wait_card_quietly(run_id, "the entry priced", |card| card.preparing.is_none()).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    let card = paper.wait_card(run_id, "Long from Friday's message", |card| card.state == "long").await;
    assert!(!card.signal.kept);
    let decided: Vec<(String, String, String)> =
        sqlx::query_as("SELECT trigger::text, action, reason FROM run_decision WHERE run_id = $1 ORDER BY decided_at")
            .bind(run_id)
            .fetch_all(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(decided, [("timer".to_owned(), "enter_long".to_owned(), "side_differs".to_owned())]);
    let opened: jiff_sqlx::Timestamp = sqlx::query_scalar(
        "SELECT created_at FROM order_intent WHERE run_id = $1 AND operation = 'enter_long' AND outcome = 'placed'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(opened.to_jiff(), ist(MON, 9, 15, 0), "the entry is priced and sent at 09:15:00");
    paper.stop().await;
}

#[tokio::test]
async fn d7_the_09_16_hedge_sale_due_before_the_days_login_runs_as_soon_as_the_owner_logs_in() {
    // Friday: EMA Band says Long at 15:05; at 15:15 the run buys its overnight hedge.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let mut form = paper.form("NIFTY EMA Band #1");
    form.alert_after_secs = 11 * 60;
    form.square_off_after_secs = 30 * 60;
    let run_id = paper.start_run_with(form).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:45"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    paper.market_until(run_id, ist(FRI, 15, 15, 20)).await;
    let hedged = |card: &engine::runs::RunCard| card.positions.iter().any(|line| line.kind == "hedge");
    paper.wait_card(run_id, "the hedge held", hedged).await;

    // Monday: the owner has not done the day's broker login by 09:16, so the hedge sale waits (rule D7).
    paper.morning_without_login(MON).await;
    paper.market_until(run_id, ist(MON, 9, 20, 0)).await;
    let card = paper.card(run_id);
    let sale = card.schedule.iter().find(|action| action.kind == "hedge_sale").expect("the hedge sale is listed");
    // Due since 09:16, it is listed as due now and waiting.
    assert_eq!((sale.at, sale.waits), (ist(MON, 9, 20, 0), true));
    assert!(hedged(&card), "the hedge is kept while the run cannot send");
    assert_eq!(paper.orders(run_id).await.len(), 3, "the legs and the hedge, nothing since");

    // The login at 09:20:00: the sale is sent at the runs' next tick (every second, PICK 16) and fills on the next
    // prices.
    paper.log_in_again().await;
    paper.market_until(run_id, ist(MON, 9, 20, 1)).await;
    paper.market_until(run_id, ist(MON, 9, 20, 30)).await;
    let card = paper.wait_card(run_id, "the hedge sold", |card| !hedged(card)).await;
    assert_eq!((card.state, card.status), ("long", "following"));
    let sold: jiff_sqlx::Timestamp = sqlx::query_scalar(
        "SELECT created_at FROM order_intent WHERE run_id = $1 AND operation = 'sell_hedge' AND outcome = 'placed'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(sold.to_jiff(), ist(MON, 9, 20, 1), "sent a second after the login, not at the next 09:16");
    paper.stop().await;
}

#[tokio::test]
async fn f1_last_nights_hedge_sold_at_09_16_after_a_reverse_at_the_open_stays_out_of_the_new_trade() {
    // Brief ALG-8b F1 and PICK 54 (known issue K-38): Friday's Long trade buys its overnight hedge at 15:15. Friday's
    // last candle says Short; the message is kept and matched at Monday's 09:15, so the run reverses at the open while
    // last night's hedge is still held until its 09:16 sale. The hedge belongs to the Long trade it was bought for:
    // the new Short trade's P&L is its own legs' P&L only, before and after the sale.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let mut form = paper.form("NIFTY EMA Band #1");
    form.alert_after_secs = 11 * 60;
    form.square_off_after_secs = 30 * 60;
    let run_id = paper.start_run_with(form).await;
    let decision_id = paper.post_on(FRI, "Long", "Flat", (FRI, "14:45"), "14:55").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    paper.market_until(run_id, ist(FRI, 15, 15, 20)).await;
    let hedged = |card: &engine::runs::RunCard| card.positions.iter().any(|line| line.kind == "hedge");
    paper.wait_card(run_id, "the hedge held", hedged).await;
    paper.app.set_clock(ist(FRI, 15, 30, 1));
    paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;

    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    let card = paper.wait_card(run_id, "Short from Friday's last message", |card| card.state == "short").await;
    assert!(hedged(&card), "last night's hedge is held until its sale at 09:16");
    let legs_pnl = |card: &engine::runs::RunCard| -> Option<rust_decimal::Decimal> {
        let legs = card.positions.iter().filter(|line| line.kind == "call_leg" || line.kind == "put_leg");
        legs.map(|line| line.pnl).sum()
    };
    let hedge_pnl = card.positions.iter().find(|line| line.kind == "hedge").and_then(|line| line.pnl);
    assert_ne!(hedge_pnl, Some(rust_decimal::Decimal::ZERO), "the test needs a hedge that has moved: {card:#?}");
    assert_eq!(card.money.trade_direction.as_deref(), Some("short"));
    assert_eq!(card.money.trade, legs_pnl(&card), "the hedge's open P&L is not the new trade's: {:#?}", card.money);
    // Positions (brief ALG-8b B4): the hedge is listed as trade 1's, the new legs as trade 2's.
    let trades: Vec<(&str, Option<u32>)> = card.positions.iter().map(|line| (line.kind, line.trade)).collect();
    assert_eq!(trades, [("call_leg", Some(2)), ("put_leg", Some(2)), ("hedge", Some(1))]);
    let booked_before_the_sale = card.money.booked;

    paper.market_until(run_id, ist(MON, 9, 16, 30)).await;
    let card = paper.wait_card(run_id, "the hedge sold at 09:16", |card| !hedged(card)).await;
    assert_ne!(card.money.booked, booked_before_the_sale, "the sale booked the hedge's P&L");
    assert_eq!(card.money.trade, legs_pnl(&card), "the hedge's booked P&L is not the new trade's: {:#?}", card.money);
    assert_eq!(card.money.trade, card.money.open, "the new trade holds only its legs and has booked nothing yet");
    assert_eq!(card.money.trade_number, Some(2));

    // The records screens (brief ALG-8b C1, D1, E2, E4): Friday's Long is trade 1, reversed at Monday's open, and
    // keeps its hedge sold at 09:16; Monday's orders and fills name their trades.
    let reporting = paper.app.engine.reporting();
    let monday = DayQuery { account_id: paper.account_id, day: Some(MON), ..DayQuery::default() };
    let orders = reporting.orders(&monday).await.unwrap();
    let named: Vec<(String, Option<u32>, &str)> =
        orders.rows.iter().rev().map(|row| (row.what_for.clone(), row.trade, row.status)).collect();
    let sale = ("Hedge sale at 09:16".to_owned(), Some(1), "filled");
    assert!(named.contains(&sale), "{named:#?}");
    assert!(named.contains(&("Reverse to Short: close the Long".to_owned(), Some(1), "filled")), "{named:#?}");
    assert!(named.contains(&("Reverse to Short: open the Short".to_owned(), Some(2), "filled")), "{named:#?}");
    assert_eq!(orders.summary.orders, orders.summary.filled);
    assert_eq!(orders.summary.orders, u32::try_from(orders.rows.len()).unwrap());
    let fills = reporting.fills(&monday).await.unwrap();
    assert_eq!(
        (fills.summary.fills, fills.summary.matched, fills.summary.orders_without_fill),
        (orders.summary.orders, orders.summary.orders, 0)
    );
    assert!(fills.rows.iter().all(|row| row.trade.is_some() && row.order_id.is_some() && row.quote_at.is_some()));
    let history = reporting
        .trade_history(&HistoryQuery { account_id: paper.account_id, from: Some(FRI), ..HistoryQuery::default() })
        .await
        .unwrap();
    assert_eq!(history.rows.len(), 1, "{:#?}", history.rows);
    let long = &history.rows[0];
    assert_eq!((long.number, long.direction, long.exit_reason), (1, "long", "reversed"));
    assert_eq!((long.exit_words.as_str(), long.hedges, long.hedge_still_held), ("Reversed to Short", 1, false));
    assert_ne!(long.hedges_pnl, rust_decimal::Decimal::ZERO, "the hedge sold at 09:16 is inside trade 1 (PICK 54)");
    assert!(long.entry_spot.is_some() && long.exit_spot.is_some() && long.points.is_some(), "{long:#?}");
    let tie = history.tie.expect("the range covers the whole paper period");
    assert_eq!(
        (tie.finished, tie.inside_open, tie.outside),
        (long.pnl, rust_decimal::Decimal::ZERO, rust_decimal::Decimal::ZERO)
    );
    assert_eq!(tie.ledger, card.money.booked, "every booked rupee is in a trade (rule E2)");
    // With the run picked, the total line is the run's own; here it is the account's only run.
    let picked = HistoryQuery { run_id: Some(run_id), from: Some(FRI), ..HistoryQuery::default() };
    let picked = HistoryQuery { account_id: paper.account_id, ..picked };
    assert_eq!(reporting.trade_history(&picked).await.unwrap().tie, Some(tie));

    // After a restart the records give the same trades (brief ALG-8b E1, E2).
    let mut paper = paper.restart_at(ist(MON, 9, 16, 40)).await;
    paper.keys_again().await;
    paper.market_until(run_id, ist(MON, 9, 17, 10)).await;
    let card = paper.wait_card(run_id, "the open trade after the restart", |card| card.money.trade.is_some()).await;
    assert_eq!(card.state, "short");
    assert_eq!(card.money.trade, legs_pnl(&card), "after the restart: {:#?}", card.money);
    assert_eq!(card.money.trade, card.money.open, "after the restart: {:#?}", card.money);
    paper.stop().await;
}

/// EMA Band's message times on a day: each 10-minute candle's close from 09:25 to 15:25, then the last candle's at
/// 15:30, after the market has closed.
fn ema_band_closes() -> Vec<(i8, i8)> {
    let mut closes: Vec<(i8, i8)> = (0..=36i16)
        .map(|candle| {
            let minute = 9 * 60 + 25 + 10 * candle;
            (i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap())
        })
        .collect();
    closes.push((15, 30));
    closes
}

/// "HH:MM" of the 10-minute candle that closed at `close`; the day's last candle starts at 15:25 and closes with the
/// market at 15:30.
fn ten_minute_candle(close: (i8, i8)) -> String {
    if close == (15, 30) {
        return "15:25".to_owned();
    }
    let minute = i16::from(close.0) * 60 + i16::from(close.1) - 10;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

#[tokio::test]
async fn sample_expiry_week_hedges_every_night_and_rolls_at_13_30_on_expiry_day() {
    // Plan p.17-18: EMA Band says Long all week, from Friday's 09:15 candle. Each night at 15:15 the run buys its
    // hedge, each morning at 09:16 it sells it; on Tuesday, expiry day, the 13:30 roll moves the legs to the next
    // expiry. The day before expiry, new legs and hedges already use the next expiry.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 9, 20, 0)).await;
    let mut form = paper.form("NIFTY EMA Band #1");
    form.alert_after_secs = 11 * 60;
    form.square_off_after_secs = 30 * 60;
    let run_id = paper.start_run_with(form).await;
    let mut entry = None;

    for day in [FRI, MON, TUE, WED] {
        if day != FRI {
            paper.morning(day).await;
        }
        for close in ema_band_closes() {
            let at = ist(day, close.0, close.1, 0);
            // The market between two messages: the hedge sale at 09:16, the roll at 13:30 and the hedge buy at 15:15
            // happen on the way, on fresh prices.
            paper.market_until(run_id, at).await;
            let candle = ten_minute_candle(close);
            if close == (15, 30) {
                // The last candle closes after the market: its message is kept until the next open (rule B5).
                paper.post_on(day, "Long", "Flat", (FRI, "09:15"), &candle).await;
                paper.wait_card(run_id, "the message kept", |card| card.signal.kept).await;
                continue;
            }
            paper.prices_at(at).await;
            let decision_id = paper.post_on(day, "Long", "Flat", (FRI, "09:15"), &candle).await;
            let (action, reason) = paper.settle(run_id, decision_id).await;
            let expected = if day == FRI && close == (9, 25) { "enter_long" } else { "no_action" };
            assert_eq!(action, expected, "{day} {close:?}: {reason}");
            if entry.is_none() {
                let money = paper.card(run_id).money;
                entry = Some((money.trade_direction, money.trade_entered_at, money.trade_entry_spot));
            }
            if close == (9, 25) && (day == FRI || day == TUE) {
                // Rule D9 and the approved preview: the Scheduled card shows the roll from the day the legs are
                // entered, named after the expiry it rolls to (on expiry day, new trades use the next one: rule C2).
                let card = paper.card(run_id);
                let roll = card.schedule.iter().find(|action| action.kind == "roll").expect("the roll is scheduled");
                assert_eq!(roll.at, ist(TUE, 13, 30, 0), "{day}");
                if day == FRI {
                    assert_eq!(roll.what, "Roll to 22 Dec (expiry day)");
                } else {
                    let (start, end) = (
                        "Roll to 22 Dec: square off 15 Dec ",
                        ", open Long in 22 Dec on a strike chosen again, 10 lots",
                    );
                    assert!(roll.what.starts_with(start) && roll.what.ends_with(end), "{}", roll.what);
                }
            }
        }
    }

    // What the run placed, each at its time (as tests/scenarios replays it through the rules): the roll's new legs
    // are priced first (rule C5), so its close is listed first here by step.
    let placed: Vec<(jiff_sqlx::Timestamp, String, String, Option<jiff_sqlx::Date>)> = sqlx::query_as(
        "SELECT created_at, operation, step, expiry FROM order_intent WHERE run_id = $1 AND outcome = 'placed' \
          ORDER BY created_at, step = 'open_legs'",
    )
    .bind(run_id)
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    let placed: Vec<_> = placed
        .into_iter()
        .map(|(at, operation, step, expiry)| (at.to_jiff(), operation, step, expiry.map(|d| d.to_jiff())))
        .collect();
    let at = |day, hour, minute, operation: &str, step: &str, expiry: Option<Date>| {
        (ist(day, hour, minute, 0), operation.to_owned(), step.to_owned(), expiry)
    };
    assert_eq!(
        placed,
        [
            at(FRI, 9, 25, "enter_long", "open_legs", Some(EXPIRY)),
            at(FRI, 15, 15, "buy_hedge", "buy_hedge", Some(EXPIRY)),
            at(MON, 9, 16, "sell_hedge", "sell_hedge", None),
            at(MON, 15, 15, "buy_hedge", "buy_hedge", Some(NEXT_EXPIRY)),
            at(TUE, 9, 16, "sell_hedge", "sell_hedge", None),
            at(TUE, 13, 30, "roll", "close_legs", None),
            at(TUE, 13, 30, "roll", "open_legs", Some(NEXT_EXPIRY)),
            at(TUE, 15, 15, "buy_hedge", "buy_hedge", Some(NEXT_EXPIRY)),
            at(WED, 9, 16, "sell_hedge", "sell_hedge", None),
            at(WED, 15, 15, "buy_hedge", "buy_hedge", Some(NEXT_EXPIRY)),
        ]
    );

    // Nothing else happened to the run: no late signals, no pause, no attention; each 15:30 message waited for the
    // next open, where it matched the side held.
    let events: Vec<String> = sqlx::query_scalar(
        "SELECT event FROM run_event WHERE run_id = $1 AND event <> 'run.no_action' ORDER BY at, created_at",
    )
    .bind(run_id)
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    let night = ["run.message_kept", "run.selling_hedge", "run.hedge_sold"];
    let hedge = ["run.buying_hedge", "run.hedge_held"];
    let roll = ["run.rolling", "run.step_filled", "run.held_long"];
    let expected: Vec<&str> = [&["run.started", "run.entering_long", "run.held_long"][..], &hedge]
        .into_iter()
        .chain([&night[..], &hedge])
        .chain([&night[..], &roll, &hedge])
        .chain([&night[..], &hedge, &["run.message_kept"]])
        .flatten()
        .copied()
        .collect();
    assert_eq!(events, expected);
    let kept_matched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM run_decision WHERE run_id = $1 AND trigger = 'timer' AND action = 'no_action' \
            AND reason = 'same_side'",
    )
    .bind(run_id)
    .fetch_one(&mut paper.app.db().await)
    .await
    .unwrap();
    assert_eq!(kept_matched, 3, "Monday's, Tuesday's and Wednesday's 09:15");

    let card = paper.card(run_id);
    assert_eq!((card.state, card.status), ("long", "following"));
    let held: Vec<(&str, Date)> = card.positions.iter().map(|line| (line.kind, line.expiry)).collect();
    assert_eq!(held, [("call_leg", NEXT_EXPIRY), ("put_leg", NEXT_EXPIRY), ("hedge", NEXT_EXPIRY)]);
    // Rules E2 and E3 (plan p.18: "the direction and entry price stay the same"): the roll is not a new trade. The
    // open trade keeps Friday's entry time and spot, and as it began with the run, it holds everything booked since
    // (the rolled legs, the hedges) plus the open legs and hedge: the P&L since start.
    let (direction, entered_at, entry_spot) = entry.expect("Friday's entry");
    assert_eq!(direction.as_deref(), Some("long"));
    assert!(entered_at.is_some_and(|at| at >= ist(FRI, 9, 25, 0) && at < ist(FRI, 9, 26, 0)), "{entered_at:?}");
    assert!(entry_spot.is_some());
    let money = &card.money;
    assert_eq!(
        (money.trade_direction.clone(), money.trade_entered_at, money.trade_entry_spot),
        (direction, entered_at, entry_spot)
    );
    assert_ne!(money.booked, rust_decimal::Decimal::ZERO, "the roll and the hedges booked their P&L");
    assert!(money.trade.is_some() && money.trade == money.since_start, "{money:?}");
    assert_eq!(money.trade_number, Some(1));

    // Read back through the records screens (brief ALG-8b E7, E8, E2): the roll is in the roll log, rolled, inside
    // trade 1; the trade is still open, so Trade history lists no finished trade, and what it has booked ties to the
    // paper ledger.
    let reporting = paper.app.engine.reporting();
    let week = HistoryQuery { account_id: paper.account_id, from: Some(FRI), to: Some(WED), ..HistoryQuery::default() };
    let log = reporting.roll_log(&week).await.unwrap();
    assert_eq!(log.rows.len(), 1, "{log:#?}");
    let roll = &log.rows[0];
    assert_eq!(
        (roll.outcome, roll.trade, roll.at, roll.direction, roll.trigger.as_deref()),
        ("rolled", Some(1), ist(TUE, 13, 30, 0), Some("long"), Some("timer"))
    );
    let (from, to) = (roll.from.as_ref().unwrap(), roll.to.as_ref().unwrap());
    assert_eq!((from.expiry, to.expiry), (EXPIRY, NEXT_EXPIRY));
    assert!(from.booked.is_some() && from.call_price.is_some() && from.put_price.is_some(), "{from:?}");
    assert!(to.call_price.is_some() && to.difference.is_some(), "the strike chosen again: {to:?}");
    assert_eq!(roll.lots, Some(10));
    assert!(roll.spot.is_some());
    let history = reporting.trade_history(&week).await.unwrap();
    assert!(history.rows.is_empty(), "the open trade is not in Trade history (rule E8): {:#?}", history.rows);
    let result = &history.results[0];
    assert_eq!((result.finished, result.open_trade, result.has_open_trade), (0, Some(1), true));
    let tie = history.tie.expect("the range covers the whole paper period");
    assert_eq!(tie.finished, rust_decimal::Decimal::ZERO);
    assert_eq!(tie.inside_open + tie.outside, tie.ledger, "every booked rupee is in a trade (rule E2)");
    assert_eq!(tie.ledger, money.booked);
    let detail = reporting.trade_detail(paper.account_id, run_id, 1).await.unwrap();
    let steps: Vec<&str> = detail.steps.iter().map(|step| step.kind).collect();
    assert_eq!(steps, ["entry", "hedge", "hedge", "roll", "hedge", "hedge"], "{detail:#?}");
    assert!(detail.steps[0].spot.is_some() && detail.steps[0].margin.is_some());
    // Rule E6's words: an entry closes nothing; a roll squares off the two expiring legs and opens two new ones.
    assert!(detail.steps[0].legs.iter().all(|leg| !leg.closes), "{:#?}", detail.steps[0]);
    let roll = detail.steps.iter().find(|step| step.kind == "roll").expect("the roll's step");
    let closes: Vec<bool> = roll.legs.iter().map(|leg| leg.closes).collect();
    assert_eq!((closes.len(), closes.iter().filter(|closes| **closes).count()), (4, 2), "{roll:#?}");
    assert_eq!(detail.steps.iter().map(|step| step.booked).sum::<rust_decimal::Decimal>(), tie.inside_open);

    // The Event log (brief ALG-8c rules C1 and C2): Tuesday lists the decision at the open on the message kept
    // overnight, the hedge sale, the 13:30 roll, the hedge buy and the message kept for Wednesday's open; the
    // messages that matched the side held are hidden until asked for.
    let tuesday = DecisionsQuery { day: Some(TUE), ..DecisionsQuery::default() };
    let listed = reporting.decisions(&tuesday).await.unwrap();
    let lines: Vec<(Trigger, &str, &str, Timestamp)> =
        listed.rows.iter().map(|line| (line.trigger, line.asked.as_str(), line.reason.as_str(), line.at)).collect();
    assert_eq!(
        lines,
        [
            (Trigger::Message, "long", "market_closed", ist(TUE, 15, 30, 0)),
            (Trigger::Timer, "hedge_buy_time", "hedge_buy_due", ist(TUE, 15, 15, 0)),
            (Trigger::Timer, "roll_time", "roll_due", ist(TUE, 13, 30, 0)),
            (Trigger::Timer, "hedge_sell_time", "hedge_sale_due", ist(TUE, 9, 16, 0)),
            (Trigger::KeptMessage, "long", "same_side", ist(TUE, 9, 15, 0)),
        ]
    );
    let kept = listed.rows[4].message.as_ref().expect("rule C3: the message it acted on");
    assert_eq!(kept.received_at, ist(MON, 15, 30, 0));
    assert_eq!((listed.total, listed.nothing_to_do), (5, 37));
    let all = reporting.decisions(&DecisionsQuery { show_all: true, ..tuesday }).await.unwrap();
    assert_eq!((all.total, all.rows.len()), (42, 42), "the switch shows them too");

    // The roll's chain (addendum D.2: the timer starts it). On the test's stopped clock the close and the open happen
    // at the same instant; the order the database stored them in still puts the "step filled" change between them,
    // and the close, planned as its orders are sent, comes after the change to Rolling, as on a running clock.
    let chain = reporting.chain(listed.rows[2].decision_id).await.unwrap();
    assert_eq!(
        chain_steps(&chain),
        [
            "decided timer roll_time roll",
            "plan open_legs placed",
            "changed run.rolling",
            "plan close_legs placed",
            "orders Roll: close 15 Dec x2",
            "changed run.step_filled",
            "orders Roll: open 22 Dec x2",
            "changed run.held_long",
        ]
    );
    assert!(chain.line.message.is_none() && chain.audit.is_empty(), "a timer: no message, no audit entry");
    let ChainStep::Plan(open) = &chain.steps[1] else { unreachable!() };
    assert_eq!((open.expiry, open.expiry_reason.as_deref()), (Some(NEXT_EXPIRY), Some("expiry_day")));
    let table = open.strike_table.as_ref().expect("the strike chosen again, with its table (addendum D.4)");
    let rows = table["rows"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|row| row["verdict"] == "chosen").count(), 1, "{table}");
    let ChainStep::Changed(rolling) = &chain.steps[2] else { unreachable!() };
    assert_eq!((rolling.state_before.as_str(), rolling.state_after.as_str()), ("Long", "Rolling to the next expiry"));
    // The Buy leg first: the closes buy back the PE and sell the CE; the new legs buy the CE and sell the PE.
    let legs = |index: usize| match &chain.steps[index] {
        ChainStep::Orders(orders) => orders
            .rows
            .iter()
            .map(|order| {
                let parts: Vec<&str> = order.contract.split(' ').collect();
                assert!(order.price.is_some() && order.quote_at.is_some(), "{order:?}");
                format!("{} {} {} {}", order.side, parts[1], parts[2], parts[4])
            })
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    assert_eq!(legs(4), ["buy 15 Dec PE", "sell 15 Dec CE"]);
    assert_eq!(legs(6), ["buy 22 Dec CE", "sell 22 Dec PE"]);
    let ChainStep::Orders(opened) = &chain.steps[6] else { unreachable!() };
    let strike = open.strike.expect("the chosen strike").normalize();
    assert!(opened.rows.iter().all(|order| order.contract.contains(&format!(" {strike} "))), "{opened:?}");
    paper.stop().await;
}
