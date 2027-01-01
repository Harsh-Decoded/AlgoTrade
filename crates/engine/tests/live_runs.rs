//! Live runs through the whole engine, against the pretend XTS and a throwaway database (brief ALG-9 part 9a test plan;
//! addendum G.3 to G.5; decision 0037): the Live switch, a live run of 1 lot that acts only once its account matched the
//! broker at start-up (rule E1), a Long message whose legs go to the broker as limits, the whole Buy leg first, each
//! written before it is sent and carrying its tag and the account's algo ID (C1 to C4, C11, D1), held only once the
//! broker's trade book shows both filled (C5), the Event log's chain with the live orders and trades (G4), Stop & square
//! off at the broker; a limit not filled by its check cancelled and sent again at the new best price, then once with 2%
//! room (C6; ALG-23 L1, L2), a Market run's two limits with 2% room (L3), nothing sent without a fresh price (L6), and
//! no market order in any test, as the pretend exchange rejects them; the broker's margin short (C3); a rejection never sent again (C7); an order without
//! an answer looked up by its tag and never sent twice (C8); a cancel never confirmed (C8, C13); a session the broker ends
//! as an order goes out (C13); repeated and out-of-order rows counted once (EDGE CASES); units that are not whole lots
//! (rule Y9); a difference with the broker (E2, E3) and a position not from the app (E4); a position row the app cannot
//! read (rule X2); the switch's refusals
//! and audit entries (A1 to A5), a live run's algo ID (B2) and a paper run that still makes no order call (B1, ALG-8 H1);
//! and the plan's worked days of paper_days.rs once more with a live run: p.8 (enter, reverse, square off), p.10 (a
//! restart keeps Long) and p.17-18 (the expiry-day roll). The clock is a test clock and the pretend prices carry its
//! time. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use domain::live::LAST_TRY_ROOM_PERCENT;
use engine::platform::config::TradingMode;
use engine::reporting::HistoryQuery;
use engine::reporting::chain::ChainStep;
use engine::runs::{RunCard, RunForm};
use fake_xts::{Call, Failure, Fills, NO_ANSWER, OrderStatus};
use rust_decimal::Decimal;

use support::days::{
    EXPIRY, FRI, MON, NEXT_EXPIRY, TUE, ema_band, ema_band_closes, every_minute, replay, ten_minute_candle,
};
use support::live::{LiveOrderRow, is_matched};
use support::paper::Paper;
use support::{ist, monday, monday_at, one_minute_form, wait_for_notice};

/// NSE's F&O segment in the pretend XTS's numbering.
const NSEFO: u16 = 2;

async fn live_paper() -> Paper {
    let paper = Paper::start().await;
    paper.go_live().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    paper
}

/// Moves the clock past an order's check (the run's Retry after, 10 s), with fresh prices.
async fn past_the_check(paper: &Paper) {
    let at = paper.app.now().checked_add(jiff::SignedDuration::from_secs(11)).unwrap();
    paper.prices_at(at).await;
}

/// C4: the order went as a limit `room_percent` worse than the best price it names, rounded to the 0.05 tick (up for a
/// buy, down for a sell), in the table and in the request the broker got; and it was no market order (ALG-23 L1).
fn assert_limit_with_room(paper: &Paper, order: &LiveOrderRow, room_percent: Decimal) {
    let placed = paper.fake.placed_orders().into_iter().find(|placed| placed.tag == order.tag);
    assert_eq!(placed.map(|placed| placed.body).as_ref(), Some(&order.request), "sent as it was written");
    assert_eq!(
        (order.order_type.as_str(), order.request["orderType"].as_str()),
        ("limit", Some("LIMIT")),
        "{order:#?}"
    );
    let limit: Decimal = order.limit_price.as_deref().unwrap().parse().unwrap();
    let best: Decimal = order.best_price.as_deref().unwrap().parse().unwrap();
    assert_eq!(
        order.request["limitPrice"].as_f64().unwrap().to_string().parse::<Decimal>().unwrap(),
        limit.normalize()
    );
    let (room, tick) = (best * room_percent / Decimal::ONE_HUNDRED, Decimal::new(5, 2));
    let past = if order.side == "buy" { limit - best } else { best - limit };
    assert!(past >= room && past < room + tick, "{room_percent}% past {best} is not {limit}: {order:#?}");
    assert_eq!(limit % tick, Decimal::ZERO, "on the tick");
}

#[tokio::test]
async fn c1_c5_a_live_long_message_sends_the_buy_leg_then_the_sell_leg_as_limits_and_holds_long_once_both_fill() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let card = paper.card(run_id);
    assert_eq!((card.mode, card.state, card.lots, card.units), ("live", "flat", 1, Some(65)));
    let live = card.live_orders.as_ref().expect("a live run shows its live orders");
    assert_eq!(live.words, "Limit 1% · not filled in 10 s: 1 try at the new best price, then 1 with 2% room");

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;
    let held: Vec<(&str, &str, u32)> = card.positions.iter().map(|line| (line.kind, line.side, line.units)).collect();
    assert_eq!(held, [("call_leg", "bought", 65), ("put_leg", "sold", 65)]);

    // C1 to C4, C11, D1: the call bought first, then the put sold, each 1 lot, NRML, a limit no worse than the best
    // price plus 1%, the run's tag as the order's unique identifier and the account's algo ID.
    let orders = paper.live_orders(run_id).await;
    let legs: Vec<_> = orders.iter().map(LiveOrderRow::leg).collect();
    assert_eq!(legs, [("buy", "call", 1), ("sell", "put", 1)]);
    for order in &orders {
        assert_eq!(
            (order.decision_id, order.purpose.as_str(), order.order_type.as_str()),
            (decision_id, "leg", "limit")
        );
        assert_eq!((order.try_number, order.tries_at_most), (1, 3), "1 limit, 1 at the new best price, 1 with 2% room");
        assert_eq!((order.state.as_deref(), order.filled_units), (Some("filled"), 65), "{order:#?}");
        assert!(order.tag.starts_with(&format!("R{}-", card.run_number)), "{}", order.tag);
        assert_eq!(order.request["orderUniqueIdentifier"], order.tag.as_str());
        assert_eq!(
            (order.request["productType"].as_str(), order.request["orderQuantity"].as_u64()),
            (Some("NRML"), Some(1))
        );
        assert_eq!(
            (order.request["algoID"].as_str(), order.request["algoCategory"].as_str()),
            (Some("21001"), Some("211"))
        );
        assert_limit_with_room(&paper, order, Decimal::ONE);
    }
    let placed = paper.fake.placed_orders();
    assert_eq!(placed.len(), 2);
    assert!(placed.iter().all(|order| order.status == OrderStatus::Filled && order.filled_units == 65));
    assert_eq!(placed.iter().map(|order| order.tag.as_str()).collect::<Vec<_>>(), [&orders[0].tag, &orders[1].tag]);
    assert_eq!(paper.paper_order_count(run_id).await, 0, "a live run sends no paper order");

    // G4: the decision's chain shows each live order with its tag, the broker's order number and its trade.
    let chain = paper.app.engine.reporting().chain(decision_id).await.unwrap();
    let live_rows: Vec<_> = chain
        .steps
        .iter()
        .filter_map(|step| if let ChainStep::Orders(orders) = step { Some(orders) } else { None })
        .flat_map(|orders| &orders.rows)
        .filter_map(|row| row.live.as_ref().map(|live| (row, live)))
        .collect();
    assert_eq!(live_rows.len(), 2);
    for (row, live) in &live_rows {
        assert_eq!((live.state.as_str(), live.filled_lots, live.trades.len()), ("filled", 1, 1));
        assert!(live.broker_order_id.is_some() && row.filled_at.is_some() && row.price.is_some(), "{row:#?}");
    }

    // G1: the run's event log shows each live order among its events, with its limit, the broker's order number and
    // its fill.
    let detail = paper.app.engine.runs().detail(run_id).await.unwrap();
    let order_lines: Vec<_> = detail.events.iter().filter(|line| line.event == "live.order").collect();
    let contracts: Vec<_> = order_lines.iter().map(|line| &line.words[..7]).collect();
    assert_eq!(contracts, ["Sell PE", "Buy CE "], "newest first: {order_lines:#?}");
    for line in &order_lines {
        let words = line.detail.as_deref().unwrap_or_default();
        assert_eq!((line.tone, line.decision_id, line.reason.as_deref()), ("ok", Some(decision_id), Some("filled")));
        assert!(words.starts_with("1 lot, limit ") && words.contains(" · broker order "), "{words}");
        assert!(words.contains(" · filled at ") && words.contains(", trade "), "{words}");
    }

    // E2: the minute's match with the broker finds what the run holds.
    paper.prices_at(monday_at(11, 26, 1)).await;
    let card = paper
        .wait_card_ticking(run_id, "matched with the broker after the fills", |card| {
            is_matched(card)
                && card.broker_match.as_ref().and_then(|line| line.at).is_some_and(|at| at >= monday_at(11, 26, 0))
        })
        .await;
    assert_eq!(card.positions.iter().map(|line| line.broker_units).collect::<Vec<_>>(), [Some(65), Some(-65)]);

    // F1: Stop & square off at the broker: the put bought back first, then the call sold.
    paper.app.engine.runs().stop_run(run_id).await.unwrap();
    paper.wait_card(run_id, "stopped and flat", |card| card.status == "stopped" && card.state == "flat").await;
    let orders = paper.live_orders(run_id).await;
    let legs: Vec<_> = orders.iter().map(LiveOrderRow::leg).collect();
    assert_eq!(legs, [("buy", "call", 1), ("sell", "put", 1), ("buy", "put", 1), ("sell", "call", 1)]);
    assert!(orders.iter().all(|order| order.state.as_deref() == Some("filled")));
    let stats = paper.fake.interactive_stats();
    assert_eq!((stats.order_calls, stats.orders_placed, stats.cancels), (4, 4, 0));

    // A3: with no live run left, live trading turns off.
    paper.app.engine.runs().turn_off_live().await.unwrap();
    assert!(!paper.app.engine.runs().published().live_switch.on);
    paper.stop().await;
}

#[tokio::test]
async fn c6_a_limit_not_filled_by_its_check_is_cancelled_sent_again_at_the_new_best_price_then_once_with_2_percent_room()
 {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_fills(Fills::Nothing);
    paper.post_side("Long", "11:23").await;

    // Try 1: the limit stays open while the price runs away; at its check it is cancelled and sent again at the new
    // best price.
    paper.wait_live_open(run_id, 1).await;
    let spot = paper.fake.dataset().underlying_mut("NIFTY").expect("NIFTY").spot_paise;
    paper.fake.set_spot("NIFTY", spot + 2_000);
    past_the_check(&paper).await;
    paper.wait_live_open(run_id, 2).await;
    // Try 2 stays open too while the price runs on; the last try fills.
    paper.fake.set_spot("NIFTY", spot + 4_000);
    paper.fake.set_fills(Fills::Full);
    past_the_check(&paper).await;
    paper.wait_card(run_id, "Long after the last try", |card| card.state == "long").await;

    let orders = paper.live_orders(run_id).await;
    let tries: Vec<(&str, i32, &str, Option<&str>)> = orders
        .iter()
        .map(|o| (o.option_type.as_str(), o.try_number, o.order_type.as_str(), o.state.as_deref()))
        .collect();
    assert_eq!(
        tries,
        [
            ("call", 1, "limit", Some("cancelled")),
            ("call", 2, "limit", Some("cancelled")),
            ("call", 3, "limit", Some("filled")),
            ("put", 1, "limit", Some("filled"))
        ]
    );
    // L1, L2: the run's own room, then 2% for the last try only, each from the best price of its own moment.
    for (order, room) in orders.iter().zip([Decimal::ONE, Decimal::ONE, LAST_TRY_ROOM_PERCENT, Decimal::ONE]) {
        assert_limit_with_room(&paper, order, room);
    }
    let best = |order: &LiveOrderRow| order.best_price.as_deref().unwrap().parse::<Decimal>().unwrap();
    assert!(best(&orders[0]) < best(&orders[1]) && best(&orders[1]) < best(&orders[2]), "{orders:#?}");
    let stats = paper.fake.interactive_stats();
    assert_eq!((stats.orders_placed, stats.cancels), (4, 2));

    // G1: the event log shows each try, each cancel on a line of its own, and the last try that filled.
    let detail = paper.app.engine.runs().detail(run_id).await.unwrap();
    let lines: Vec<(String, &str)> = detail
        .events
        .iter()
        .filter(|line| line.event == "live.order" && line.words.contains("CE"))
        .map(|line| (line.words.clone(), line.tone))
        .collect();
    // "Buy CE 24300 22 Dec": the contract, from the first try's line.
    let contract =
        lines.last().and_then(|(words, _)| words.strip_suffix(" (try 1 of 3)")).unwrap_or_default().to_owned();
    assert!(contract.starts_with("Buy CE "), "{lines:#?}");
    let cancelled = "CE limit not filled by its check: cancelled".to_owned();
    assert_eq!(
        lines,
        [
            (format!("{contract}: again at the new best price (try 3 of 3)"), "ok"),
            (cancelled.clone(), "warn"),
            (format!("{contract}: again at the new best price (try 2 of 3)"), "warn"),
            (cancelled, "warn"),
            (format!("{contract} (try 1 of 3)"), "warn"),
        ],
        "{:#?}",
        detail.events
    );
    paper.stop().await;
}

#[tokio::test]
async fn c6_a_limit_the_exchange_cancels_goes_again_at_once_and_the_app_sends_no_cancel() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_fills(Fills::Cancel);
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused after the failed leg", |card| card.status == "paused").await;
    assert_eq!((card.status_reason, card.positions.len()), (Some("order_failed"), 0), "{card:#?}");
    let orders = paper.live_orders(run_id).await;
    let tries: Vec<(i32, i32, Option<&str>)> =
        orders.iter().map(|o| (o.try_number, o.lots, o.state.as_deref())).collect();
    assert_eq!(tries, [(1, 1, Some("cancelled")), (2, 1, Some("cancelled")), (3, 1, Some("cancelled"))]);
    assert_eq!(paper.fake.interactive_stats().cancels, 0, "the exchange cancelled them, the app sent no cancel");
    paper.stop().await;
}

#[tokio::test]
async fn pick_117_a_market_run_sends_two_limits_with_2_percent_room_then_the_leg_fails_and_the_run_pauses() {
    let paper = live_paper().await;
    let form = RunForm { live_order_type: "market".to_owned(), ..paper.live_form("NIFTY market") };
    let run_id = paper.start_live_run(form).await;
    let card = paper.card(run_id);
    assert_eq!(
        card.live_orders.as_ref().map(|live| live.words.as_str()),
        Some("Market (limit with 2% room) · not filled in 10 s: once more")
    );
    // Nobody on the other side: each limit stays open until its check cancels it.
    paper.fake.set_fills(Fills::Nothing);
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    past_the_check(&paper).await;
    paper.wait_live_open(run_id, 2).await;
    past_the_check(&paper).await;
    let card = paper.wait_card(run_id, "paused after the failed leg", |card| card.status == "paused").await;
    assert_eq!(card.status_reason, Some("order_failed"));
    assert!(card.positions.is_empty(), "the buy leg filled nothing, so nothing is squared off: {:#?}", card.positions);
    let orders = paper.live_orders(run_id).await;
    let tries: Vec<(i32, i32, Option<&str>)> =
        orders.iter().map(|o| (o.try_number, o.tries_at_most, o.state.as_deref())).collect();
    assert_eq!(tries, [(1, 2, Some("cancelled")), (2, 2, Some("cancelled"))]);
    for order in &orders {
        assert_limit_with_room(&paper, order, LAST_TRY_ROOM_PERCENT);
    }
    assert_eq!(paper.fake.interactive_stats().cancels, 2);
    paper.stop().await;
}

#[tokio::test]
async fn alg_23_l3_l5_a_market_run_enters_reverses_sells_back_a_lone_leg_and_squares_off_with_limits_only() {
    // The pretend exchange rejects every market order, as NSE does: a single one would pause this run.
    let paper = live_paper().await;
    let form = RunForm { live_order_type: "market".to_owned(), ..paper.live_form("NIFTY market") };
    let run_id = paper.start_live_run(form).await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Short", "Long", "11:24").await;
    paper.wait_card(run_id, "Short at the broker", |card| card.state == "short").await;
    paper.prices_at(monday_at(11, 26, 5)).await;
    paper.post_side_after("Flat", "Short", "11:25").await;
    paper.wait_card(run_id, "flat", |card| card.state == "flat").await;
    // The put's sale is refused, so the call bought first is sold back.
    paper.fake.set_fills(Fills::RejectShorts("RMS: Margin Exceeds, Required 1,24,300.00"));
    paper.prices_at(monday_at(11, 27, 5)).await;
    paper.post_side_after("Long", "Flat", "11:26").await;
    let card = paper.wait_card(run_id, "paused and flat", |card| card.status == "paused" && card.state == "flat").await;
    assert_eq!((card.status_reason, card.positions.len()), (Some("order_failed"), 0), "{card:#?}");

    let orders = paper.live_orders(run_id).await;
    let sent: Vec<String> = orders
        .iter()
        .map(|o| format!("{} {} {}", o.side, o.option_type, o.state.as_deref().unwrap_or_default()))
        .collect();
    let expected = [
        ["buy call filled", "sell put filled"].as_slice(),
        &["buy put filled", "sell call filled", "buy put filled", "sell call filled"],
        &["buy call filled", "sell put filled"],
        &["buy call filled", "sell put rejected", "sell call filled"],
    ]
    .concat();
    assert_eq!(sent, expected);
    for order in &orders {
        assert_limit_with_room(&paper, order, LAST_TRY_ROOM_PERCENT);
    }
    assert!(paper.fake.placed_orders().iter().all(|order| !order.market));
    paper.stop().await;
}

#[tokio::test]
async fn alg_23_l6_a_closing_order_without_a_fresh_price_is_not_sent_and_the_run_needs_attention_and_says_why() {
    let paper = live_paper().await;
    let form = RunForm { live_retry_after_secs: 5, live_retries_at_best: 0, ..paper.live_form("NIFTY ADC TF live") };
    let run_id = paper.start_live_run(form).await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;
    let mut events = paper.app.engine.subscribe();

    // Flat: the put is bought back first, but no one shows an ask and the last one is older than 60 seconds, so
    // neither of its two tries has a price.
    paper.fake.set_asks(false);
    paper.prices_at(monday_at(11, 25, 45)).await;
    paper.post_side_after("Flat", "Long", "11:24").await;
    let card = paper.wait_card_ticking(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("square_off_not_confirmed"), "{card:#?}");
    let held: Vec<(&str, u32)> = card.positions.iter().map(|line| (line.kind, line.units)).collect();
    assert_eq!(held, [("call_leg", 65), ("put_leg", 65)], "the position stays open");
    let orders = paper.live_orders(run_id).await;
    assert_eq!(orders.len(), 2, "the entry's two orders, nothing since: {orders:#?}");
    assert_eq!(paper.fake.interactive_stats().order_calls, 2);

    let words = "was not filled in full after 2 tries: 1 of 1 lots missing; the last try was not sent: no fresh price on \
                 its side";
    let detail = paper.app.engine.runs().detail(run_id).await.unwrap();
    let said = detail.events.iter().find(|line| line.event == "run.needs_attention").and_then(|l| l.detail.clone());
    assert!(said.as_deref().is_some_and(|said| said.contains(words)), "{said:?}");
    let notice = wait_for_notice(&mut events, "needs attention").await;
    assert!(
        notice.text.starts_with("A square-off did not fill in full. ") && notice.text.contains(words),
        "{notice:?}"
    );
    paper.stop().await;
}

#[tokio::test]
async fn c3_a_live_run_short_of_the_brokers_margin_sends_nothing_and_pauses() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    // The calculator's margin for the two legs is more than the broker's net margin available.
    paper.fake.set_net_margin_available(Some("50000.00"));
    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused, margin short", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("margin_short")));
    let (required, available): (String, String) =
        sqlx::query_as("SELECT margin_required::text, margin_available::text FROM order_intent WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut paper.app.db().await)
            .await
            .unwrap();
    assert_eq!(available, "50000.00", "the broker's figure, not paper money");
    assert!(required.parse::<Decimal>().unwrap() > Decimal::from(50_000), "{required}");
    assert_eq!(paper.fake.interactive_stats().order_calls, 0, "nothing was sent");
    paper.stop().await;
}

#[tokio::test]
async fn c7_an_order_the_broker_rejects_is_never_sent_again_and_the_run_pauses_with_the_brokers_words() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let mut events = paper.app.engine.subscribe();
    paper.fake.set_fills(Fills::Reject("RMS: Margin Exceeds, Required 1,24,300.00"));
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused after the rejection", |card| card.status == "paused").await;
    assert!(card.positions.is_empty(), "{:#?}", card.positions);
    let notice = wait_for_notice(&mut events, "LIVE").await;
    assert!(notice.title.contains("CLIENT-04"), "{notice:?}");
    assert!(notice.text.contains("RMS: Margin Exceeds"), "{notice:?}");
    let orders = paper.live_orders(run_id).await;
    assert_eq!(orders.len(), 1, "never sent again");
    assert_eq!(orders[0].state.as_deref(), Some("rejected"));
    assert_eq!(paper.fake.interactive_stats().orders_placed, 1);

    // G1: the rejection is a line of its own in the event log, with the broker's words.
    let detail = paper.app.engine.runs().detail(run_id).await.unwrap();
    let rejected =
        detail.events.iter().find(|line| line.reason.as_deref() == Some("rejected")).expect("a rejection line");
    assert_eq!((rejected.words.as_str(), rejected.tone), ("CE purchase rejected by the broker", "error"));
    assert!(rejected.detail.as_deref().is_some_and(|words| words.contains("“RMS: Margin Exceeds")), "{rejected:#?}");
    paper.stop().await;
}

#[tokio::test]
async fn alg_23_l7_a_broker_that_counts_units_refuses_the_first_lot_and_nothing_opens() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let mut events = paper.app.engine.subscribe();
    let words = "Supplied Quantity is not in multiple of LotSize";
    paper.fake.set_fills(Fills::Reject(words));
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused, nothing open", |card| card.status == "paused").await;
    assert!(card.state == "flat" && card.positions.is_empty(), "{card:#?}");
    let orders = paper.live_orders(run_id).await;
    let sent: Vec<_> = orders.iter().map(|order| order.request["orderQuantity"].as_u64()).collect();
    assert_eq!(sent, [Some(1)], "1 lot goes as quantity 1, once");
    let notice = wait_for_notice(&mut events, "LIVE").await;
    assert!(notice.text.contains(words), "{notice:?}");
    paper.stop().await;
}

#[tokio::test]
async fn c8_an_order_without_an_answer_is_found_by_its_tag_and_never_sent_twice() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.fail_next(Call::PlaceOrder, Failure::Delay(NO_ANSWER), 1);
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card_ticking(run_id, "Long once the order is found", |card| card.state == "long").await;
    assert_eq!(card.status, "following");
    let orders = paper.live_orders(run_id).await;
    assert_eq!(orders.len(), 2, "the call once, then the put: {orders:#?}");
    let states: Vec<Vec<String>> = {
        let mut db = paper.app.db().await;
        let mut all = Vec::new();
        for order in &orders {
            let states: Vec<String> = sqlx::query_scalar(
                "SELECT s.state FROM live_order_state s JOIN live_order o USING (order_id) WHERE o.tag = $1 \
                  ORDER BY s.state_id",
            )
            .bind(&order.tag)
            .fetch_all(&mut db)
            .await
            .unwrap();
            all.push(states);
        }
        all
    };
    assert_eq!(states[0].first().map(String::as_str), Some("outcome_unknown"), "{states:?}");
    assert!(states[0].iter().any(|state| state == "found") && states[0].last().map(String::as_str) == Some("filled"));
    assert_eq!(paper.fake.interactive_stats().orders_placed, 2);
    paper.stop().await;
}

#[tokio::test]
async fn c8_c13_a_cancel_the_broker_never_confirms_makes_the_run_need_attention_and_sends_nothing_more() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_fills(Fills::Nothing);
    paper.fake.set_cancels_confirm(false);
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    past_the_check(&paper).await;
    let card = paper.wait_card_settled(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("orders_unclear"), "{card:#?}");
    assert_eq!(paper.fake.placed_orders().len(), 1, "nothing is sent while what the order did is not known");
    paper.stop().await;
}

#[tokio::test]
async fn y9_units_that_are_not_whole_lots_make_the_run_need_attention_and_nothing_more_is_sent() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    // 40 units of a lot of 65: a book the app cannot read, so it never works out what is missing from it.
    paper.fake.set_fills(Fills::PartUnits(40));
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    past_the_check(&paper).await;
    let card = paper.wait_card_settled(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("orders_unclear"), "{card:#?}");
    let events = paper.app.engine.runs().detail(run_id).await.unwrap().events;
    let said = events.iter().find(|line| line.event == "run.needs_attention").and_then(|line| line.detail.clone());
    let words = "the broker shows 40 units filled, not whole lots of 65; check CLIENT-04 at the broker";
    assert!(said.as_deref().is_some_and(|said| said.contains(words)), "{said:?}");
    assert_eq!(paper.fake.placed_orders().len(), 1, "neither the rest of the call nor the put");
    paper.stop().await;
}

#[tokio::test]
async fn c13_a_session_the_broker_ends_as_an_order_goes_out_makes_the_run_need_attention_and_sends_nothing_more() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.fail_next(Call::PlaceOrder, Failure::SessionEnded, 1);
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card_settled(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("session_ended"), "{card:#?}");
    assert!(card.positions.iter().all(|line| line.average_price.is_none()), "nothing is held: {:#?}", card.positions);
    assert!(paper.fake.placed_orders().is_empty(), "the broker took nothing and nothing more was sent");
    paper.stop().await;
}

/// Brief ALG-25 J3: the account is logged in again without a press, so a live run can go on after an ended session.
#[tokio::test]
async fn c13_after_the_next_login_an_order_is_followed_again_though_the_last_read_found_the_session_ended() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_fills(Fills::Nothing);
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    paper.fake.end_interactive_sessions();
    let card = paper.wait_card_settled(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("session_ended"), "{card:#?}");

    paper.log_in_again().await;
    paper.fake.set_fills(Fills::Full);
    paper.app.engine.runs().take_position(run_id).await.unwrap();
    paper.prices_at(monday_at(11, 27, 5)).await;
    let since = |card: &RunCard| card.broker_match.as_ref().and_then(|line| line.at) >= Some(monday_at(11, 27, 0));
    paper.wait_card_ticking(run_id, "matched on the new session", |card| is_matched(card) && since(card)).await;
    paper.app.engine.runs().resume(run_id).await.unwrap();
    paper.post_side("Long", "11:26").await;
    let card = paper.wait_card(run_id, "Long", |card| card.state == "long" || card.attention.is_some()).await;
    assert!(card.attention.is_none() && card.state == "long", "{card:#?}");
    let filled: Vec<u32> = paper.live_orders(run_id).await.iter().map(|order| order.filled_units as u32).collect();
    assert_eq!(
        filled,
        [0, 65, 65],
        "the first order's session ended; both legs of the next are followed to their fills"
    );
    paper.stop().await;
}

/// K-84: the app stays open overnight and the broker's order and trade numbers start again. Friday's filled order 1 is
/// not taken for Monday's order 1: the Sell leg waits until Monday's Buy leg has filled (C5, C9; safety rule 2).
#[tokio::test]
async fn c5_an_order_number_the_broker_gives_again_on_a_new_day_is_followed_as_the_new_order() {
    let paper = Paper::start_on(FRI, one_minute_form("ADC TF")).await;
    paper.go_live().await;
    paper.prices_at(ist(FRI, 15, 0, 5)).await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    for (at, side, previous, since) in [(1, "Long", "Flat", "15:00"), (2, "Flat", "Long", "15:01")] {
        paper.prices_at(ist(FRI, 15, at, 5)).await;
        let decision_id = paper.post_on(FRI, side, previous, (FRI, since), since).await;
        paper.settle(run_id, decision_id).await;
    }
    let friday = paper.live_orders(run_id).await;
    assert_eq!(friday.iter().map(|order| order.filled_units).collect::<Vec<_>>(), [65; 4], "Long, then flat");

    paper.fake.new_trading_day();
    paper.morning(MON).await;
    paper.prices_at(ist(MON, 9, 16, 5)).await;
    let since = |card: &RunCard| card.broker_match.as_ref().and_then(|line| line.at) >= Some(ist(MON, 9, 15, 0));
    paper.wait_card_ticking(run_id, "matched on Monday", |card| is_matched(card) && since(card)).await;
    paper.fake.set_fills(Fills::Nothing);
    paper.post_on(MON, "Long", "Flat", (MON, "09:15"), "09:15").await;
    // Seen open at the broker, as it is: nothing of it has filled.
    paper.wait_live_open(run_id, 5).await;
    let orders = paper.live_orders(run_id).await;
    assert_eq!(orders[4].broker_order_id, friday[0].broker_order_id, "the broker gave Friday's first number again");
    assert_eq!((orders.len(), orders[4].leg(), orders[4].filled_units), (5, ("buy", "call", 1), 0), "{orders:#?}");

    // Not filled by its check, it goes again at the new best price and fills; only then the put is sold.
    paper.fake.set_fills(Fills::Full);
    past_the_check(&paper).await;
    let card = paper.wait_card(run_id, "Long", |card| card.state == "long" || card.attention.is_some()).await;
    assert!(card.attention.is_none() && card.state == "long", "{card:#?}");
    let orders = paper.live_orders(run_id).await;
    let monday: Vec<_> = orders[4..].iter().map(|order| (order.leg(), order.filled_units)).collect();
    assert_eq!(monday, [(("buy", "call", 1), 0), (("buy", "call", 1), 65), (("sell", "put", 1), 65)]);
    paper.stop().await;
}

#[tokio::test]
async fn repeated_and_out_of_order_rows_count_each_execution_once_and_a_fill_before_the_cancel_makes_the_leg_whole() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_repeat_rows(true);
    paper.fake.set_fills(Fills::Nothing);
    paper.fake.set_fill_before_cancel(true);
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    // At its check the call's cancel finds it filled: the leg is whole, the put goes once.
    paper.fake.set_fills(Fills::Full);
    past_the_check(&paper).await;
    let card = paper.wait_card(run_id, "Long", |card| card.state == "long").await;
    let held: Vec<(&str, u32)> = card.positions.iter().map(|line| (line.kind, line.units)).collect();
    assert_eq!(held, [("call_leg", 65), ("put_leg", 65)], "each execution counted once");
    let orders = paper.live_orders(run_id).await;
    assert_eq!(orders.len(), 2, "{orders:#?}");
    assert!(orders.iter().all(|order| order.filled_units == 65 && order.state.as_deref() == Some("filled")));
    paper.stop().await;
}

#[tokio::test]
async fn e2_e3_e4_a_difference_with_the_broker_needs_attention_and_a_position_not_from_the_app_changes_no_run() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long", |card| card.state == "long").await;
    let placed = paper.fake.placed_orders();
    let put = placed.iter().find(|order| !order.buy).expect("the put was sold");
    let mut events = paper.app.engine.subscribe();

    // A manual trade in another contract: the broker's own, alerted, no run changed (E4).
    let dataset = paper.fake.dataset();
    let other = dataset
        .contracts()
        .into_iter()
        .find(|c| c.segment == NSEFO && c.id != put.instrument_id && !placed.iter().any(|o| o.instrument_id == c.id))
        .unwrap();
    paper.fake.trade_elsewhere("PRETEND01", NSEFO, other.id, 65);
    paper.prices_at(monday_at(11, 26, 1)).await;
    let notice = wait_for_notice(&mut events, "a position this app did not place").await;
    assert!(notice.title.contains("CLIENT-04"), "{notice:?}");
    let card = paper
        .wait_card_ticking(run_id, "the minute's match", |card| {
            card.broker_match.as_ref().and_then(|line| line.at).is_some_and(|at| at >= monday_at(11, 26, 0))
        })
        .await;
    assert!(is_matched(&card) && card.attention.is_none(), "{card:#?}");

    // The put bought back at the broker by hand: read twice, then the run needs attention and acts on nothing.
    paper.fake.trade_elsewhere("PRETEND01", NSEFO, put.instrument_id, 65);
    paper.prices_at(monday_at(11, 27, 1)).await;
    let card = paper.wait_card_ticking(run_id, "differs from the broker", |card| card.attention.is_some()).await;
    assert_eq!(card.attention.as_ref().map(|a| a.code), Some("broker_differs"), "{card:#?}");
    assert_eq!(card.broker_match.as_ref().map(|line| line.outcome), Some("differs"));
    let differing: i64 = sqlx::query_scalar("SELECT count(*) FROM broker_match WHERE NOT matched")
        .fetch_one(&mut paper.app.db().await)
        .await
        .unwrap();
    assert!(differing >= 1);
    assert_eq!(paper.fake.placed_orders().len(), 2, "the app never trades on a difference (Q-23)");

    // E5: Check positions shows the broker's side; taking the broker's position brings the record to it.
    let check = paper.app.engine.runs().check_positions(run_id).await.unwrap();
    let broker = check.broker.as_ref().expect("a live run's check reads the broker");
    let put_row = broker.rows.iter().find(|row| row.instrument_id == put.instrument_id).unwrap();
    assert_eq!((put_row.run_units, put_row.broker_units), (-65, 0));
    paper.app.engine.runs().square_off_leftovers(run_id).await.unwrap();
    let card = paper.wait_card(run_id, "paused after Check positions", |card| card.status == "paused").await;
    assert!(card.attention.is_none());
    paper.stop().await;
}

#[tokio::test]
async fn x2_a_position_row_the_app_cannot_read_stops_no_run_and_the_next_minute_reads_again() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long", |card| card.state == "long").await;

    // Left out, a row would count as 0 at the broker, and a right position would stop the run as a difference.
    let words = "1 of 4 position rows are in a form this app does not know";
    paper.fake.set_unknown_positions(1);
    paper.prices_at(monday_at(11, 26, 1)).await;
    let outcome = |card: &RunCard| card.broker_match.as_ref().map(|line| line.outcome);
    let card =
        paper.wait_card_ticking(run_id, "the minute's match, not read", |card| outcome(card) == Some("not_read")).await;
    assert!(card.attention.is_none() && card.status == "following" && card.state == "long", "{card:#?}");
    let matches = paper.app.engine.runs().published().broker_matches.clone();
    assert_eq!(matches[0].detail.as_deref(), Some(words), "{matches:#?}");

    // Check positions does not guess either.
    let problem = paper.app.engine.runs().check_positions(run_id).await.unwrap_err();
    assert_eq!((problem.status, problem.code.as_str()), (503, "runs.broker_unreadable"));
    assert!(problem.detail.contains(words), "{}", problem.detail);

    paper.fake.set_unknown_positions(0);
    let next_minute = paper.app.now().checked_add(jiff::SignedDuration::from_mins(1)).unwrap();
    paper.prices_at(next_minute).await;
    let card = paper.wait_card_ticking(run_id, "matched the minute after", is_matched).await;
    assert!(card.attention.is_none(), "{card:#?}");
    assert_eq!(paper.fake.placed_orders().len(), 2, "nothing was sent for it");
    paper.stop().await;
}

#[tokio::test]
async fn x2_at_start_up_a_live_run_sends_no_order_until_every_position_row_is_read() {
    let paper = live_paper().await;
    paper.fake.set_unknown_positions(1);
    let run_id = paper.start_run_with(paper.live_form("NIFTY ADC TF live")).await;
    let not_read = |card: &RunCard| card.broker_match.as_ref().is_some_and(|line| line.outcome == "not_read");
    paper.wait_card_ticking(run_id, "the start-up match, not read", not_read).await;
    let decision_id = paper.post_side("Long", "11:23").await;
    let decided = paper.settle(run_id, decision_id).await;
    assert_eq!(decided, ("no_action".to_owned(), "waiting_for_broker_match".to_owned()));
    assert_eq!(paper.fake.interactive_stats().orders_placed, 0);

    // It is read again within seconds; once every row is read, the next message is matched.
    paper.fake.set_unknown_positions(0);
    paper.wait_card_ticking(run_id, "matched with the broker", is_matched).await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    let decision_id = paper.post_side("Long", "11:24").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "enter_long");
    paper.stop().await;
}

#[tokio::test]
async fn a1_a2_a3_a5_b2_b4_the_switch_needs_live_typed_is_audited_a_live_run_needs_it_and_it_stays_on_while_one_runs() {
    let paper = Paper::start().await;
    let runs = paper.app.engine.runs();
    // A5: a live run cannot start while live trading is off.
    let refused = runs.start_run(paper.live_form("too early")).await.unwrap_err();
    assert_eq!(refused.status, 422, "{refused:?}");
    // A2: the switch turns on only with LIVE typed.
    let refused = runs.turn_on_live("live".to_owned()).await.unwrap_err();
    assert_eq!(refused.status, 422, "{refused:?}");
    assert!(!runs.published().live_switch.on);
    paper.go_live().await;
    // B2: not without the account's algo ID set or marked not needed (rule D1).
    paper.set_algo("", "").await;
    let refused = runs.start_run(paper.live_form("no algo ID")).await.unwrap_err();
    let fields = refused.fields.expect("the problem names the field");
    assert!(fields.get("account_id").is_some_and(|words| words.contains("algo ID")), "{fields:?}");
    paper.set_algo("21001", "211").await;
    // Plan p.27: a live run starts with 1 lot.
    let refused = runs.start_run(RunForm { lots: "2".to_owned(), ..paper.live_form("two lots") }).await;
    assert_eq!(refused.unwrap_err().status, 422);
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    // A3: live trading stays on while a live run is not stopped.
    let refused = runs.turn_off_live().await.unwrap_err();
    assert_eq!((refused.status, refused.code.as_str()), (409, "runs.live_runs_remain"), "{refused:?}");
    runs.stop_run(run_id).await.unwrap();
    paper.wait_card(run_id, "stopped", |card| card.status == "stopped").await;
    runs.turn_off_live().await.unwrap();
    // A1, H2: each turn of the switch is audited, the turn on with each client account's checks as they stood.
    let audited: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT event, mode::text, details FROM audit_event WHERE event LIKE 'live_trading.%' ORDER BY audit_id",
    )
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap();
    let events: Vec<(&str, &str)> = audited.iter().map(|(event, mode, _)| (event.as_str(), mode.as_str())).collect();
    assert_eq!(events, [("live_trading.turned_on", "live"), ("live_trading.turned_off", "live")]);
    assert!(audited[0].2["accounts"].as_array().is_some_and(|accounts| !accounts.is_empty()), "{:#?}", audited[0].2);
    // B1: a paper run beside it still makes no order call.
    let paper_run = paper.start_run_with(paper.form("NIFTY paper")).await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Long", "Long", "11:24").await;
    paper.wait_card(paper_run, "Long on paper", |card| card.state == "long").await;
    assert_eq!(paper.fake.interactive_stats().order_calls, 0);
    paper.stop().await;
}

#[tokio::test]
async fn plan_p8_live_the_run_enters_long_at_10_01_reverses_at_10_41_and_squares_off_at_11_16_at_the_broker() {
    // Plan p.8 once more with a live run of 1 lot (brief ALG-9 test plan; paper_days.rs replays it on paper): the same
    // three trades from the same messages, every leg sent to the pretend XTS and held only once the broker filled it.
    let paper = Paper::start().await;
    paper.go_live().await;
    let day = monday();
    paper.prices_at(ist(day, 9, 58, 0)).await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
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

    // The legs in the paper run's order (the bought option first in every new position, safety rule 2), each a limit
    // the broker filled at its first try.
    let orders = paper.live_orders(run_id).await;
    let legs: Vec<String> = orders.iter().map(|o| format!("{} {}", o.side, o.option_type)).collect();
    assert_eq!(legs, ["buy call", "sell put", "buy put", "sell call", "buy put", "sell call", "buy call", "sell put"]);
    assert!(
        orders.iter().all(|o| (o.state.as_deref(), o.try_number, o.filled_units) == (Some("filled"), 1, 65)),
        "{orders:#?}"
    );
    let stats = paper.fake.interactive_stats();
    assert_eq!((stats.orders_placed, stats.cancels), (8, 0));
    let card = paper.card(run_id);
    assert!(card.positions.is_empty() && card.attention.is_none() && is_matched(&card), "{card:#?}");
    assert_eq!((card.state, card.status), ("flat", "following"));
    paper.stop().await;
}

#[tokio::test]
async fn plan_p10_live_a_restart_finds_both_legs_at_the_broker_keeps_long_and_the_next_message_trades_nothing() {
    // Plan p.10 once more with a live run: Long when the PC restarts at 11:05. At 11:07 the app is back; its start-up
    // match finds both legs at the broker (rule E1), the run stays Long and the next messages send nothing.
    let paper = Paper::start().await;
    paper.go_live().await;
    let day = monday();
    paper.prices_at(ist(day, 10, 59, 0)).await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let decided = replay(&paper, run_id, day, &every_minute((11, 0), (11, 5), "Long", "Flat", "09:42")).await;
    assert_eq!((decided[0].1.as_str(), decided[5].1.as_str()), ("enter_long", "no_action"));
    assert_eq!(paper.fake.interactive_stats().orders_placed, 2);

    let mut paper = paper.restart_at(ist(day, 11, 7, 0)).await;
    assert!(paper.app.engine.runs().published().live_switch.on, "the switch stays on across a restart (A1)");
    let card = paper.wait_card(run_id, "Long after the restart", |card| card.state == "long").await;
    assert!(!is_matched(&card), "no match before the account is logged in again: {:#?}", card.broker_match);
    // The test key store forgot every key at the restart: the owner types them again and logs in (keys_again); the
    // start-up match follows the login.
    paper.keys_again().await;
    let card = paper.wait_card_ticking(run_id, "matched with the broker after the restart", is_matched).await;
    assert!(card.attention.is_none(), "{card:#?}");
    assert_eq!((card.mode, card.state, card.status), ("live", "long", "following"));
    let held: Vec<(&str, Option<i64>)> = card.positions.iter().map(|line| (line.kind, line.broker_units)).collect();
    assert_eq!(held, [("call_leg", Some(65)), ("put_leg", Some(-65))]);

    let decided = replay(&paper, run_id, day, &every_minute((11, 8), (11, 10), "Long", "Flat", "09:42")).await;
    assert!(decided.iter().all(|(_, action, reason)| action == "no_action" && reason == "same_side"), "{decided:?}");
    assert_eq!(paper.fake.interactive_stats().orders_placed, 2, "nothing was sent after the restart");
    paper.stop().await;
}

#[tokio::test]
async fn plan_p18_live_the_13_30_roll_on_expiry_day_moves_both_legs_to_the_next_expiry_at_the_broker() {
    // Plan p.17-18 once more with a live run of order type Market (ALG-23 L3, L5): EMA Band says Long from Friday; the
    // run enters in the 15 Dec expiry on Friday afternoon and keeps it on Monday, the day before expiry, with a hedge
    // bought at 15:15 and sold at 09:16 on both nights. On Tuesday, expiry day, the 13:30 roll squares off both legs at
    // the broker, the sold put bought back first, then opens Long in 22 Dec, the bought call first (safety rule 2), each
    // order filled before the next goes. Every one of these orders is a limit with 2% room.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.go_live().await;
    paper.prices_at(ist(FRI, 15, 0, 0)).await;
    let form = RunForm {
        live_order_type: "market".to_owned(),
        alert_after_secs: 11 * 60,
        square_off_after_secs: 30 * 60,
        ..paper.live_form("NIFTY EMA Band live")
    };
    let run_id = paper.start_live_run(form).await;
    let hedged = |card: &RunCard| card.decision_id.is_none() && card.positions.iter().any(|line| line.kind == "hedge");
    let legs_only = |card: &RunCard| card.decision_id.is_none() && card.positions.len() == 2;
    for day in [FRI, MON, TUE] {
        if day != FRI {
            paper.morning(day).await;
            paper.prices_at(ist(day, 9, 16, 0)).await;
            paper.wait_card(run_id, "last night's hedge sold", legs_only).await;
        }
        let closes = ema_band_closes()
            .into_iter()
            .filter(|&close| close != (15, 30) && (day != FRI || close >= (15, 5)) && (day != TUE || close < (13, 30)));
        for close in closes {
            paper.prices_at(ist(day, close.0, close.1, 0)).await;
            if close == (15, 15) {
                paper.wait_card(run_id, "the overnight hedge held", hedged).await;
            }
            let decision_id = paper.post_on(day, "Long", "Flat", (FRI, "09:15"), &ten_minute_candle(close)).await;
            let (action, reason) = paper.settle(run_id, decision_id).await;
            let expected = if (day, close) == (FRI, (15, 5)) { "enter_long" } else { "no_action" };
            assert_eq!(action, expected, "{day} {close:?}: {reason}");
        }
    }
    let expiries: Vec<_> = paper.card(run_id).positions.iter().map(|line| line.expiry).collect();
    assert_eq!(expiries, [EXPIRY, EXPIRY], "the legs stay in the expiring contract until the roll");

    paper.prices_at(ist(TUE, 13, 30, 0)).await;
    let card = paper
        .wait_card(run_id, "Long in 22 Dec after the roll", |card| {
            card.state == "long"
                && card.decision_id.is_none()
                && card.positions.len() == 2
                && card.positions.iter().all(|line| line.expiry == NEXT_EXPIRY && line.average_price.is_some())
        })
        .await;
    assert!(card.attention.is_none(), "{card:#?}");
    assert_eq!(card.status, "following");
    let orders = paper.live_orders(run_id).await;
    let sent: Vec<String> = orders.iter().map(|o| format!("{} {} {}", o.purpose, o.side, o.option_type)).collect();
    let night = ["hedge buy put", "hedge sell put"];
    let expected = [
        ["leg buy call", "leg sell put"],
        night,
        night,
        ["leg buy put", "leg sell call"],
        ["leg buy call", "leg sell put"],
    ];
    assert_eq!(sent, expected.concat());
    assert!(orders.iter().all(|o| o.state.as_deref() == Some("filled") && o.try_number == 1), "{orders:#?}");
    for order in &orders {
        assert_limit_with_room(&paper, order, LAST_TRY_ROOM_PERCENT);
    }
    let roll: Vec<i64> = orders[6..].iter().map(|o| o.decision_id).collect();
    assert!(roll.iter().all(|&id| id == roll[0]) && roll[0] != orders[5].decision_id, "one decision for the roll");
    assert_eq!(paper.fake.interactive_stats().orders_placed, 10);

    // Part 9b E5: the roll log lists the live roll with its mode; the Mode filter on Paper leaves it out.
    let reporting = paper.app.engine.reporting();
    let week = HistoryQuery { account_id: paper.account_id, from: Some(FRI), to: Some(TUE), ..HistoryQuery::default() };
    let log = reporting.roll_log(&week).await.unwrap();
    let rows: Vec<_> = log.rows.iter().map(|row| (row.mode, row.outcome, row.decision_id, row.trade)).collect();
    assert_eq!(rows, [(TradingMode::Live, "rolled", roll[0], Some(1))], "{log:#?}");
    let on_paper = HistoryQuery { mode: Some(TradingMode::Paper), ..week };
    assert!(reporting.roll_log(&on_paper).await.unwrap().rows.is_empty());
    paper.stop().await;
}
