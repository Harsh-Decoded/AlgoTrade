//! The records screens with live runs (brief ALG-9b part 9b test plan; rules A to E; decision 0039), through the whole
//! engine against the pretend XTS and a throwaway database: a live run beside a paper run on one client account, each
//! row with its mode and the Mode filter on Orders, Trades and Trade history (A1 to A3); a live order's type, try and
//! the broker's order number, its statuses in the 9b words: tries not filled at their check, then the last try (C2);
//! a rejection (C2, D3); an order filled in part whose rest goes as the next try (C2, D1); an order without an answer
//! found by its tag (C2); each execution with the broker's trade number and its order (D1, D3); the totals and the tie
//! lines per mode, never added (E2); the From date reaching back to the first live order (E3); a live trade's detail
//! with each order's limit, try and the broker's numbers (E4); and a live roll the broker stopped, named in the roll log
//! with the order it rejected (E5). The clock is a test clock and the pretend prices carry its time. Needs
//! `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use engine::platform::config::TradingMode;
use engine::reporting::{DayQuery, HistoryQuery};
use engine::runs::RunForm;
use fake_xts::{Call, Failure, Fills, NO_ANSWER};

use support::days::{EXPIRY, FRI, MON, TUE, ema_band, ema_band_closes, ten_minute_candle};
use support::paper::Paper;
use support::{ist, monday, monday_at};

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

/// Orders and Trades of the test's Monday, every run and mode.
fn today(paper: &Paper) -> DayQuery {
    DayQuery { account_id: paper.account_id, day: Some(monday()), ..DayQuery::default() }
}

#[tokio::test]
async fn u_a1_a3_c1_d1_e1_e4_a_live_and_a_paper_trade_stand_side_by_side_each_with_its_mode_never_added() {
    let paper = live_paper().await;
    let live_run = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let paper_run = paper.start_run_with(paper.form("NIFTY ADC TF paper")).await;
    // One message, both runs of the strategy (addendum C.6): Long, then Flat a minute later.
    paper.post_side("Long", "11:23").await;
    paper.wait_card(live_run, "Long at the broker", |card| card.state == "long").await;
    paper.wait_card(paper_run, "Long on paper", |card| card.state == "long").await;
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Flat", "Long", "11:24").await;
    let flat = |card: &engine::runs::RunCard| card.state == "flat" && card.positions.is_empty();
    let live_card = paper.wait_card(live_run, "Flat at the broker", flat).await;
    let paper_card = paper.wait_card(paper_run, "Flat on paper", flat).await;
    let reporting = paper.app.engine.reporting();

    // C1, C3: Orders lists both runs' orders, each with its mode; a live order with its type, try and the broker's
    // order number, filled at the broker.
    let orders = reporting.orders(&today(&paper)).await.unwrap();
    let summary = &orders.summary;
    assert_eq!((summary.orders, summary.live, summary.filled, summary.open), (8, 4, 8, 0), "{summary:#?}");
    let live_rows: Vec<_> = orders.rows.iter().filter(|row| row.mode == TradingMode::Live).collect();
    assert_eq!(live_rows.len(), 4);
    for row in &live_rows {
        let live = row.live.as_ref().expect("a live order's own facts");
        assert_eq!((row.run_id, row.status, row.lots, row.attempt), (live_run, "filled", 1, 1), "{row:#?}");
        assert_eq!((live.order_type.as_str(), live.tries_at_most, live.state.as_deref()), ("limit", 3, Some("filled")));
        assert_eq!((live.filled_lots, live.executions), (1, 1));
        assert!(live.broker_order_id.is_some() && live.limit_price.is_some() && live.best_price.is_some(), "{row:#?}");
        // C1: "best ask 182.45 + 1%": the room from the two prices it stored, at least the run's 1%.
        assert!(live.room_percent.is_some_and(|room| room >= rust_decimal::Decimal::ONE), "{row:#?}");
        assert_eq!(live.limit_tries_before, 0, "{row:#?}");
        assert!(row.price.is_some() && row.filled_at.is_some() && row.trade == Some(1), "{row:#?}");
    }
    let paper_rows: Vec<_> = orders.rows.iter().filter(|row| row.mode == TradingMode::Paper).collect();
    assert!(paper_rows.iter().all(|row| row.run_id == paper_run && row.live.is_none() && row.status == "filled"));
    // A2: the Mode filter, on the rows and the counts.
    let live_only = reporting.orders(&DayQuery { mode: Some(TradingMode::Live), ..today(&paper) }).await.unwrap();
    assert_eq!((live_only.total, live_only.summary.orders, live_only.summary.live), (4, 4, 4));
    assert!(live_only.rows.iter().all(|row| row.mode == TradingMode::Live));
    let paper_only = reporting.orders(&DayQuery { mode: Some(TradingMode::Paper), ..today(&paper) }).await.unwrap();
    assert_eq!((paper_only.total, paper_only.summary.orders, paper_only.summary.live), (4, 4, 0));

    // D1, D3: Trades lists each live execution with the broker's trade number and the order it filled.
    let fills = reporting.fills(&today(&paper)).await.unwrap();
    let summary = &fills.summary;
    assert_eq!(
        (summary.fills, summary.live, summary.matched, summary.orders, summary.orders_without_fill),
        (8, 4, 8, 8, 0),
        "{summary:#?}"
    );
    for row in fills.rows.iter().filter(|row| row.mode == TradingMode::Live) {
        assert_eq!((row.run_id, row.quote, row.trade), (live_run, "execution", Some(1)), "{row:#?}");
        assert!(row.trade_number.is_some() && row.broker_order_id.is_some() && row.order_id.is_some(), "{row:#?}");
        assert_eq!(
            (row.attempt, row.tries_at_most, row.order_lots, row.lots_so_far, row.execution),
            (Some(1), Some(3), Some(1), Some(1), Some(1))
        );
    }
    assert!(
        fills.rows.iter().filter(|row| row.mode == TradingMode::Paper).all(|row| ["ask", "bid"].contains(&row.quote))
    );
    let live_fills = reporting.fills(&DayQuery { mode: Some(TradingMode::Live), ..today(&paper) }).await.unwrap();
    assert_eq!((live_fills.total, live_fills.summary.live), (4, 4));

    // E1 to E3: Trade history from the earlier of the paper period's first day and the first live order: one trade
    // each, with its mode; the totals and the tie lines per mode, never added.
    let all = HistoryQuery { account_id: paper.account_id, ..HistoryQuery::default() };
    let history = reporting.trade_history(&all).await.unwrap();
    let trades: Vec<_> = history.rows.iter().map(|row| (row.run_id, row.mode, row.number)).collect();
    assert_eq!(trades.len(), 2, "{trades:?}");
    assert!(trades.contains(&(live_run, TradingMode::Live, 1)) && trades.contains(&(paper_run, TradingMode::Paper, 1)));
    assert_eq!(history.first_live.as_ref().map(|first| first.run_id), Some(live_run));
    let live_tie = history.tie(TradingMode::Live).expect("the range reaches back to the first live order");
    assert_eq!((live_tie.finished, live_tie.inside_open), (live_tie.ledger, rust_decimal::Decimal::ZERO));
    assert_eq!(live_tie.ledger, live_card.money.booked, "every live booked rupee is in a live trade");
    let paper_tie = history.tie(TradingMode::Paper).expect("the range covers the paper period");
    assert_eq!(paper_tie.ledger, paper_card.money.booked, "every paper booked rupee is in a paper trade");
    let totals = |mode| history.summary(mode).map(|summary| (summary.trades, summary.pnl));
    assert_eq!(totals(TradingMode::Live), Some((1, live_tie.finished)));
    assert_eq!(totals(TradingMode::Paper), Some((1, paper_tie.finished)));
    let lines = |run_id| {
        let result = history.results.iter().find(|result| result.run_id == run_id).expect("a results card");
        result.lines.iter().map(|line| (line.mode, line.finished)).collect::<Vec<_>>()
    };
    assert_eq!(lines(live_run), [(TradingMode::Live, 1)]);
    assert_eq!(lines(paper_run), [(TradingMode::Paper, 1)]);
    // A2: Live picked: only the live run's card, its trade, its totals and its tie.
    let live = reporting.trade_history(&HistoryQuery { mode: Some(TradingMode::Live), ..all.clone() }).await.unwrap();
    assert_eq!(live.results.iter().map(|result| result.run_id).collect::<Vec<_>>(), [live_run]);
    assert_eq!(live.rows.iter().map(|row| row.run_id).collect::<Vec<_>>(), [live_run]);
    assert_eq!(live.summaries.iter().map(|summary| summary.mode).collect::<Vec<_>>(), [TradingMode::Live]);
    assert_eq!(live.ties.iter().map(|tie| tie.mode).collect::<Vec<_>>(), [TradingMode::Live]);

    // E4: what made the live trade: each leg's order with its limit, try and the broker's order and trade numbers, the
    // margin at the broker.
    let detail = reporting.trade_detail(paper.account_id, live_run, 1).await.unwrap();
    assert_eq!(detail.trade.mode, TradingMode::Live);
    let entry = &detail.steps[0];
    assert_eq!(entry.kind, "entry");
    assert!(entry.margin.is_some() && entry.margin_available.is_some(), "{entry:#?}");
    let legs: Vec<_> = detail.steps.iter().flat_map(|step| &step.legs).collect();
    assert_eq!(legs.len(), 4, "{detail:#?}");
    for leg in legs {
        assert_eq!((leg.quote, leg.orders.len()), ("execution", 1), "{leg:#?}");
        let order = &leg.orders[0];
        assert_eq!((order.order_type.as_str(), order.try_number, order.tries_at_most), ("limit", 1, 3));
        assert!(order.broker_order_id.is_some() && order.limit_price.is_some() && order.best_price.is_some());
        assert_eq!(order.trade_numbers.len(), 1, "{order:#?}");
    }
    paper.stop().await;
}

#[tokio::test]
async fn u_c2_c3_d3_each_try_of_a_live_order_is_a_row_not_filled_at_its_check_then_the_last_try_fills() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let reporting = paper.app.engine.reporting();
    paper.fake.set_fills(Fills::Nothing);
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    // C2: open at the broker, with its check counted from when the broker took it.
    let open = reporting.orders(&DayQuery { status: Some("open".to_owned()), ..today(&paper) }).await.unwrap();
    assert_eq!((open.total, open.summary.open), (1, 1), "{:#?}", open.rows);
    let row = &open.rows[0];
    assert_eq!((row.status, row.live.as_ref().and_then(|live| live.state.as_deref())), ("open", Some("open")));
    assert!(row.check_at.is_some() && row.live.as_ref().is_some_and(|live| live.broker_order_id.is_some()));
    past_the_check(&paper).await;
    paper.wait_live_open(run_id, 2).await;
    paper.fake.set_fills(Fills::Full);
    past_the_check(&paper).await;
    paper.wait_card(run_id, "Long after the last try", |card| card.state == "long").await;

    // C2: newest first, the put, the call's last try, then its two limits not filled at their check.
    let orders = reporting.orders(&today(&paper)).await.unwrap();
    let rows: Vec<(&str, u32, &str, &str)> = orders
        .rows
        .iter()
        .map(|row| (row.side, row.attempt, row.status, row.live.as_ref().map_or("", |live| live.order_type.as_str())))
        .collect();
    assert_eq!(
        rows,
        [
            ("sell", 1, "filled", "limit"),
            ("buy", 3, "filled", "limit"),
            ("buy", 2, "not_filled", "limit"),
            ("buy", 1, "not_filled", "limit")
        ]
    );
    for row in &orders.rows[2..] {
        let live = row.live.as_ref().unwrap();
        assert_eq!((live.state.as_deref(), live.filled_lots, live.executions), (Some("cancelled"), 0, 0));
        assert!(row.cancelled_at.is_some() && row.price.is_none(), "{row:#?}");
    }
    // C1, ALG-23 L2: the last try is a limit too, "best ask 184.60 + 2%", the others the run's own 1%.
    let rooms: Vec<Option<String>> = orders
        .rows
        .iter()
        .map(|row| row.live.as_ref().and_then(|live| live.room_percent).map(|room| room.to_string()))
        .collect();
    assert_eq!(rooms, [Some("1"), Some("2"), Some("1"), Some("1")].map(|room| room.map(str::to_owned)));
    assert!(orders.rows[1].live.as_ref().is_some_and(|live| live.limit_price.is_some() && live.best_price.is_some()));
    let summary = &orders.summary;
    assert_eq!((summary.orders, summary.live, summary.filled, summary.not_filled), (4, 4, 2, 2), "{summary:#?}");
    // C3: the chip's filter.
    let not_filled = DayQuery { status: Some("not_filled".to_owned()), ..today(&paper) };
    assert_eq!(reporting.orders(&not_filled).await.unwrap().total, 2);

    // D3: two executions; the two tries not filled are orders without one.
    let fills = reporting.fills(&today(&paper)).await.unwrap();
    assert_eq!((fills.summary.fills, fills.summary.orders, fills.summary.orders_without_fill), (2, 2, 2));
    assert_eq!(fills.rows.iter().filter_map(|row| row.attempt).collect::<Vec<_>>(), [1, 3]);
    paper.stop().await;
}

#[tokio::test]
async fn u_c2_d3_a_rejected_live_order_shows_the_brokers_words_and_no_fill() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_fills(Fills::Reject("RMS: Margin Exceeds, Required 1,24,300.00"));
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "paused after the rejection", |card| card.status == "paused").await;
    let reporting = paper.app.engine.reporting();
    let orders = reporting.orders(&today(&paper)).await.unwrap();
    assert_eq!((orders.total, orders.summary.rejected, orders.summary.filled), (1, 1, 0), "{:#?}", orders.summary);
    let row = &orders.rows[0];
    let live = row.live.as_ref().unwrap();
    assert_eq!((row.status, live.state.as_deref()), ("rejected", Some("rejected")));
    assert!(live.detail.as_deref().is_some_and(|words| words.contains("RMS: Margin Exceeds")), "{row:#?}");
    assert!(live.broker_order_id.is_some() && row.cancelled_at.is_some(), "{row:#?}");
    let rejected = DayQuery { status: Some("rejected".to_owned()), ..today(&paper) };
    assert_eq!(reporting.orders(&rejected).await.unwrap().total, 1);
    let fills = reporting.fills(&today(&paper)).await.unwrap();
    assert_eq!((fills.summary.fills, fills.summary.orders_without_fill), (0, 1));
    let history = HistoryQuery { account_id: paper.account_id, ..HistoryQuery::default() };
    let history = reporting.trade_history(&history).await.unwrap();
    assert!(history.rows.is_empty(), "nothing filled, no trade: {:#?}", history.rows);
    let lines: Vec<_> = history.results.iter().flat_map(|result| &result.lines).map(|line| line.mode).collect();
    assert_eq!(lines, [TradingMode::Live], "the live run's card, with no trade yet");
    paper.stop().await;
}

#[tokio::test]
async fn u_c2_d1_e4_y8_an_order_filled_in_part_shows_its_lots_and_the_rest_goes_as_the_next_try() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY live")).await;
    // Plan p.27: live starts with 1 lot; Modify raises it once the run is going.
    let form = RunForm { lots: "3".to_owned(), ..paper.live_form("NIFTY live") };
    paper.app.engine.runs().modify(run_id, form).await.unwrap();
    paper.wait_card(run_id, "following with 3 lots", |card| card.status == "following" && card.lots == 3).await;
    // 3 lots need more than the sample account has, the bought leg's premium included.
    paper.fake.set_net_margin_available(Some("1000000.00"));
    // Each order fills 2 lots at once, 130 units in the broker's books; the rest of a limit stays open until its check.
    paper.fake.set_fills(Fills::Part(2));
    paper.post_side("Long", "11:23").await;
    paper.wait_live_open(run_id, 1).await;
    past_the_check(&paper).await;
    paper.wait_live_open(run_id, 3).await;
    past_the_check(&paper).await;
    paper.wait_card(run_id, "Long with 3 lots", |card| card.state == "long" && card.decision_id.is_none()).await;

    let reporting = paper.app.engine.reporting();
    let orders = reporting.orders(&today(&paper)).await.unwrap();
    let rows: Vec<(&str, u32, u32, &str, u32)> = orders
        .rows
        .iter()
        .map(|row| (row.side, row.attempt, row.lots, row.status, row.live.as_ref().map_or(0, |live| live.filled_lots)))
        .collect();
    assert_eq!(
        rows,
        [
            ("sell", 2, 1, "filled", 1),
            ("sell", 1, 3, "part_filled", 2),
            ("buy", 2, 1, "filled", 1),
            ("buy", 1, 3, "part_filled", 2)
        ]
    );
    assert_eq!((orders.summary.part_filled, orders.summary.filled), (2, 2));

    // D1: each execution with its order's lots and how many had filled.
    let fills = reporting.fills(&today(&paper)).await.unwrap();
    let rows: Vec<_> =
        fills.rows.iter().map(|row| (row.side, row.attempt, row.lots, row.order_lots, row.lots_so_far)).collect();
    assert_eq!(
        rows,
        [
            ("sold", Some(2), Some(1), Some(1), Some(1)),
            ("sold", Some(1), Some(2), Some(3), Some(2)),
            ("bought", Some(2), Some(1), Some(1), Some(1)),
            ("bought", Some(1), Some(2), Some(3), Some(2))
        ]
    );
    assert_eq!((fills.summary.fills, fills.summary.orders, fills.summary.orders_without_fill), (4, 4, 0));

    // E4: each leg of the entry names both its orders, in order.
    let detail = reporting.trade_detail(paper.account_id, run_id, 1).await.unwrap();
    let entry = &detail.steps[0];
    let tries: Vec<Vec<u32>> =
        entry.legs.iter().map(|leg| leg.orders.iter().map(|order| order.try_number).collect()).collect();
    assert_eq!(tries, [[1, 2], [1, 2]], "{entry:#?}");
    assert!(entry.legs.iter().all(|leg| leg.lots == Some(3)), "{entry:#?}");
    paper.stop().await;
}

#[tokio::test]
async fn u_c2_an_order_without_an_answer_found_by_its_tag_is_one_row_with_the_brokers_number() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.fail_next(Call::PlaceOrder, Failure::Delay(NO_ANSWER), 1);
    paper.post_side("Long", "11:23").await;
    paper.wait_card_ticking(run_id, "Long once the order is found", |card| card.state == "long").await;
    let orders = paper.app.engine.reporting().orders(&today(&paper)).await.unwrap();
    assert_eq!(orders.total, 2, "never sent twice: {:#?}", orders.rows);
    let call = &orders.rows[1];
    let live = call.live.as_ref().unwrap();
    assert_eq!((call.status, live.state.as_deref()), ("filled", Some("filled")));
    assert!(live.broker_order_id.is_some(), "the broker's number, from the look-up by tag: {call:#?}");
    assert_eq!(live.answered_us, None, "no answer to time");
    paper.stop().await;
}

#[tokio::test]
async fn u_e5_a_live_roll_the_broker_stopped_is_not_completed_and_names_the_order_it_rejected() {
    // Plan p.17-18 with a live run, as live_runs.rs rolls it (its hedge off, so only the roll trades): Long in the
    // 15 Dec expiry from Friday 15:05, kept on Monday. On Tuesday, expiry day, the broker rejects the 13:30 roll's
    // first order, the sold put bought back: a closing order that fails makes the run need attention with what it
    // holds (rules T C6, C7), and the roll log says the roll was not completed, with the order the broker rejected and
    // its words; it is no longer "under way".
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.go_live().await;
    paper.prices_at(ist(FRI, 15, 0, 0)).await;
    let form = RunForm {
        hedge_on: false,
        alert_after_secs: 11 * 60,
        square_off_after_secs: 30 * 60,
        ..paper.live_form("NIFTY EMA Band live")
    };
    let run_id = paper.start_live_run(form).await;
    for day in [FRI, MON, TUE] {
        if day != FRI {
            paper.morning(day).await;
        }
        let closes = ema_band_closes()
            .into_iter()
            .filter(|&close| close != (15, 30) && (day != FRI || close >= (15, 5)) && (day != TUE || close < (13, 30)));
        for close in closes {
            paper.prices_at(ist(day, close.0, close.1, 0)).await;
            let decision_id = paper.post_on(day, "Long", "Flat", (FRI, "09:15"), &ten_minute_candle(close)).await;
            paper.settle(run_id, decision_id).await;
        }
    }
    paper.fake.set_fills(Fills::Reject("RMS: Margin Exceeds, Required 1,24,300.00"));
    paper.prices_at(ist(TUE, 13, 30, 0)).await;
    let card = paper
        .wait_card(run_id, "needs attention after the roll's rejection", |card| card.state == "needs_attention")
        .await;
    let expiries: Vec<_> = card.positions.iter().map(|line| line.expiry).collect();
    assert_eq!(expiries, [EXPIRY, EXPIRY], "the run keeps what it holds: {card:#?}");

    let reporting = paper.app.engine.reporting();
    let week = HistoryQuery { account_id: paper.account_id, from: Some(FRI), to: Some(TUE), ..HistoryQuery::default() };
    let log = reporting.roll_log(&week).await.unwrap();
    let rows: Vec<_> = log.rows.iter().map(|row| (row.mode, row.outcome, row.trade)).collect();
    assert_eq!(rows, [(TradingMode::Live, "not_completed", Some(1))], "{log:#?}");
    let failed = log.rows[0].failed_order.as_ref().expect("the order the broker rejected");
    assert_eq!((failed.leg, failed.side, failed.state.as_str(), failed.try_number), ("put", "buy", "rejected", 1));
    assert!(failed.closing, "{failed:#?}");
    assert!(failed.broker_order_id.is_some(), "{failed:#?}");
    assert!(failed.detail.as_deref().is_some_and(|words| words.contains("RMS: Margin Exceeds")), "{failed:#?}");
    let on_paper = HistoryQuery { mode: Some(TradingMode::Paper), ..week };
    assert!(reporting.roll_log(&on_paper).await.unwrap().rows.is_empty());
    paper.stop().await;
}
