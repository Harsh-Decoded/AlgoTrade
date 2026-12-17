//! The records screens' reads on a long history (brief ALG-8b test plan; rules A4, C5, E2; standard 18): 100 rows a
//! page through the indexes of migration 0008, and a whole history grouped into trades in one go, measured. The history
//! is written straight into the tables part 8a writes (a year of a run entering Long and squaring off every few
//! minutes), as no paper day could make it in a test. Needs `just db-up`.

mod support;

use std::time::Instant;

use engine::platform::config::TradingMode;
use engine::reporting::{DayQuery, HistoryQuery, SortBy};
use jiff::civil::date;
use rust_decimal::Decimal;
use sqlx::Row;
use support::paper::Paper;
use support::{ist, one_minute_form};

/// Decisions a synthetic day holds: half enter Long (two orders), half square off (two orders).
const PER_DAY: i64 = 60;
/// Synthetic days, from 1 June 2026, one a calendar day: up to Thursday 17 December.
const DAYS: i64 = 200;

#[tokio::test]
async fn a4_c5_e2_a_long_history_reads_100_rows_a_page_through_the_indexes_and_groups_every_trade() {
    // The paper period starts on Monday 25 May 2026, before the history; the records are read on Friday 18 December.
    let paper = Paper::start_on(date(2026, 5, 25), one_minute_form("ADC TF")).await;
    let run_id = paper.start_run().await;
    let mut db = paper.app.db().await;
    let (run_number, period_id): (i32, uuid::Uuid) = sqlx::query_as(
        "SELECT r.run_number, p.period_id FROM strategy_run r JOIN paper_period p ON p.account_id = r.account_id \
          WHERE r.run_id = $1",
    )
    .bind(run_id)
    .fetch_one(&mut db)
    .await
    .unwrap();
    let count = PER_DAY * DAYS;
    // Each decision at 09:15 IST plus 5 minutes a decision, one day after another.
    sqlx::query(
        "INSERT INTO order_intent (intent_id, run_id, decision_id, operation, step, outcome, created_at, mode, trace_id) \
         SELECT md5('intent' || g)::uuid, $1, 900000 + g, \
                CASE WHEN g % 2 = 0 THEN 'enter_long' ELSE 'square_off' END, \
                CASE WHEN g % 2 = 0 THEN 'open_legs' ELSE 'close_legs' END, 'placed', \
                '2026-06-01T03:45:00Z'::timestamptz + (g / $2) * interval '1 day' + (g % $2) * interval '5 minutes', \
                'paper', md5('trace' || g)::uuid \
           FROM generate_series(0, $3 - 1) g",
    )
    .bind(run_id)
    .bind(PER_DAY)
    .bind(count)
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO paper_order (order_id, run_id, run_number, decision_id, intent_id, account_id, period_id, purpose, \
                child_number, attempt, exchange_segment, instrument_id, symbol, expiry, strike, option_type, side, \
                units, lot_size, sent_at, latency_us, mode, trace_id) \
         SELECT md5('order' || i.decision_id || '-' || leg)::uuid, i.run_id, $1, i.decision_id, i.intent_id, $2, $3, \
                'leg', 1, 1, 'NSEFO', 1000 + leg, CASE leg WHEN 1 THEN 'NIFTY CE' ELSE 'NIFTY PE' END, \
                '2027-06-29', 24300, CASE leg WHEN 1 THEN 'call' ELSE 'put' END, \
                (CASE WHEN (i.operation = 'enter_long') = (leg = 1) THEN 'buy' ELSE 'sell' END)::order_side, \
                65, 65, i.created_at + leg * interval '1 millisecond', 1000 + leg, 'paper', i.trace_id \
           FROM order_intent i CROSS JOIN generate_series(1, 2) leg WHERE i.decision_id >= 900000",
    )
    .bind(run_number)
    .bind(paper.account_id)
    .bind(period_id)
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO paper_fill (fill_id, kind, order_id, run_id, decision_id, account_id, period_id, instrument_id, \
                symbol, expiry, strike, option_type, side, units, price, quote_at, filled_at, mode, trace_id) \
         SELECT md5('fill' || o.order_id)::uuid, 'order', o.order_id, o.run_id, o.decision_id, o.account_id, \
                o.period_id, o.instrument_id, o.symbol, o.expiry, o.strike, o.option_type, o.side, o.units, \
                100 + CASE WHEN o.option_type = 'call' THEN 1 ELSE -1 END * (o.decision_id % 7), o.sent_at, \
                o.sent_at + interval '1 millisecond', \
                'paper', o.trace_id \
           FROM paper_order o WHERE o.decision_id >= 900000",
    )
    .execute(&mut db)
    .await
    .unwrap();
    // The run's events as a 1-minute strategy writes them: a "no action" for each of the day's 375 messages, and for
    // each decision a "decided" and a "step filled", with a "squaring off" before each square-off.
    sqlx::query(
        "INSERT INTO run_event (run_id, at, event, reason, state_before, state_after, status_after, mode, trace_id) \
         SELECT $1, '2026-06-01T03:45:00Z'::timestamptz + d * interval '1 day' + m * interval '1 minute', \
                'run.no_action', 'same_side', 'long', 'long', 'following', 'paper', md5('message' || d || '-' || m)::uuid \
           FROM generate_series(0, $2 - 1) d CROSS JOIN generate_series(0, 374) m",
    )
    .bind(run_id)
    .bind(DAYS)
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO run_event (run_id, decision_id, at, event, reason, state_before, state_after, status_after, mode, \
                trace_id) \
         SELECT i.run_id, i.decision_id, i.created_at, e.event, e.reason, 'long', 'long', 'following', 'paper', \
                i.trace_id \
           FROM order_intent i CROSS JOIN LATERAL (VALUES ('run.decided', NULL), ('run.step_filled', NULL), \
                (CASE WHEN i.operation = 'square_off' THEN 'run.squaring_off' END, 'flat_signal')) e(event, reason) \
          WHERE i.decision_id >= 900000 AND e.event IS NOT NULL",
    )
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::query("ANALYZE").execute(&mut db).await.unwrap();
    paper.app.set_clock(ist(date(2026, 12, 18), 10, 0, 0));

    // Rule A4: 100 rows a page, newest first, through the account's index.
    let reporting = paper.app.engine.reporting();
    let day = date(2026, 7, 1);
    let mut query = DayQuery { account_id: paper.account_id, day: Some(day), ..DayQuery::default() };
    let started = Instant::now();
    let first = reporting.orders(&query).await.unwrap();
    let orders_ms = started.elapsed().as_millis();
    query.page = Some(1);
    let started = Instant::now();
    let second = reporting.orders(&query).await.unwrap();
    let orders_again_ms = started.elapsed().as_millis();
    let per_day = u32::try_from(PER_DAY * 2).unwrap();
    assert_eq!(
        (first.total, first.rows.len(), second.rows.len()),
        (per_day, 100, usize::try_from(per_day - 100).unwrap())
    );
    assert!(first.rows.windows(2).all(|pair| pair[0].sent_at >= pair[1].sent_at), "newest first");
    assert!(second.rows[0].sent_at <= first.rows[99].sent_at, "the second page goes on where the first ends");
    assert_eq!((first.summary.orders, first.summary.filled, first.summary.within_target), (per_day, per_day, per_day));
    assert!(first.rows.iter().all(|row| row.trade.is_some()), "each order names its trade");
    let entries: Vec<&str> = first.rows.iter().map(|row| row.what_for.as_str()).collect();
    assert!(entries.contains(&"Enter Long") && entries.contains(&"Square off: Flat message"), "{entries:?}");
    let started = Instant::now();
    let fills = reporting.fills(&DayQuery { page: Some(0), ..query.clone() }).await.unwrap();
    let fills_ms = started.elapsed().as_millis();
    assert_eq!((fills.total, fills.rows.len()), (per_day, 100));

    // Rule E2: the whole history grouped into trades in one go, every booked rupee in a trade.
    let started = Instant::now();
    let history = reporting
        .trade_history(&HistoryQuery { account_id: paper.account_id, ..HistoryQuery::default() })
        .await
        .unwrap();
    let history_ms = started.elapsed().as_millis();
    let started = Instant::now();
    reporting.roll_log(&HistoryQuery { account_id: paper.account_id, ..HistoryQuery::default() }).await.unwrap();
    let rolls_ms = started.elapsed().as_millis();
    let trades = u32::try_from(count / 2).unwrap();
    assert_eq!((history.total, history.rows.len()), (trades, 100));
    assert_eq!(history.results[0].lines[0].finished, trades);
    let tie = history.tie(TradingMode::Paper).expect("this paper period");
    assert_eq!(tie.finished + tie.inside_open + tie.outside, tie.ledger);
    assert_eq!(tie.ledger, history.summary(TradingMode::Paper).unwrap().pnl);
    assert_ne!(tie.ledger, Decimal::ZERO);

    // Rule A4: the flat lists sort by their columns, across all pages.
    let by_latency = DayQuery { sort: SortBy::Latency, ascending: true, page: Some(0), ..query.clone() };
    let by_latency = reporting.orders(&by_latency).await.unwrap();
    assert!(by_latency.rows.windows(2).all(|pair| pair[0].latency_us <= pair[1].latency_us));
    assert_eq!(by_latency.rows[0].latency_us, 1001, "the smallest of the day first");
    let by_price = reporting.fills(&DayQuery { sort: SortBy::Price, page: Some(0), ..query.clone() }).await.unwrap();
    assert!(by_price.rows.windows(2).all(|pair| pair[0].price >= pair[1].price), "the highest price first");
    let by_pnl =
        HistoryQuery { account_id: paper.account_id, sort: SortBy::Pnl, ascending: true, ..HistoryQuery::default() };
    let by_pnl = reporting.trade_history(&by_pnl).await.unwrap();
    assert!(by_pnl.rows.windows(2).all(|pair| pair[0].pnl <= pair[1].pnl));
    assert_eq!(by_pnl.rows[0].pnl, by_pnl.summary(TradingMode::Paper).unwrap().worst.unwrap(), "the worst trade first");

    // The per-day pages read through the two new indexes (migration 0008).
    let orders_plan = explain(
        &mut db,
        paper.account_id,
        "SELECT * FROM paper_order WHERE account_id = $1 AND sent_at >= '2026-07-01T00:00:00+05:30' \
           AND sent_at < '2026-07-02T00:00:00+05:30' ORDER BY sent_at DESC LIMIT 100",
    )
    .await;
    assert!(orders_plan.contains("paper_order_by_account"), "{orders_plan}");
    let fills_plan = explain(
        &mut db,
        paper.account_id,
        "SELECT * FROM paper_fill WHERE account_id = $1 AND filled_at >= '2026-07-01T00:00:00+05:30' \
           AND filled_at < '2026-07-02T00:00:00+05:30' ORDER BY filled_at DESC LIMIT 100",
    )
    .await;
    assert!(fills_plan.contains("paper_fill_by_account"), "{fills_plan}");

    println!(
        "records on {} orders and fills: Orders page {orders_ms} ms (next page {orders_again_ms} ms), Trades page \
         {fills_ms} ms, Trade history of {trades} trades {history_ms} ms, roll log {rolls_ms} ms",
        count * 2
    );
    // Standard 18: generous bounds for a debug build on a busy machine; the figures above go in the report.
    assert!(
        orders_ms < 3000 && orders_again_ms < 3000 && fills_ms < 3000 && history_ms < 5000 && rolls_ms < 5000,
        "{orders_ms} {orders_again_ms} {fills_ms} {history_ms} {rolls_ms}"
    );
    drop(db);
    paper.stop().await;
}

/// The query plan Postgres picks for `sql`, its one parameter bound to the account.
async fn explain(db: &mut sqlx::PgConnection, account_id: uuid::Uuid, sql: &'static str) -> String {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN {sql}"))).bind(account_id).fetch_all(db).await.unwrap();
    rows.iter().map(|row| row.get::<String, _>(0)).collect::<Vec<_>>().join("\n")
}
