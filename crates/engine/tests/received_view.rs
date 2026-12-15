//! The TradingView alerts screen's Received tab in the real engine (brief ALG-7 part 7b, approved preview of
//! 2026-12-15): today's messages newest first with the day's counts, the filters, the search, pages, and one message's
//! details with the checks it went through (rules C1-C9). Messages go through the receiver on this PC, as from
//! `just send-alert`. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use engine::events::Outcome;
use engine::signals::received::{
    self, Cursor, PAGE_ROWS, ReceivedCounts, ReceivedPage, ReceivedQuery, ResultFilter, Sender, VersionState,
};
use serde_json::json;

use support::{TestApp, env, message, monday_at, wait_for_decision};

async fn page(app: &TestApp, filter: ResultFilter, search: &str) -> ReceivedPage {
    let query = ReceivedQuery { filter, search: search.to_owned(), after: None };
    app.engine.received(&query).await.unwrap_or_else(|problem| panic!("{problem:?}"))
}

fn reasons(page: &ReceivedPage) -> Vec<&str> {
    page.rows.iter().map(|row| row.receipt.reason.as_str()).collect()
}

/// An accepted DEMO message, the same candle again, a wrong code and an unknown strategy, with the HTTP status each
/// got; returns the accepted message's decision.
async fn four_messages(app: &TestApp) -> (i64, Vec<u16>) {
    let mut events = app.engine.subscribe();
    let secret = env("APP_DEMO_SECRET");
    let demo = message("DEMO", "NIFTY", "Long", "11:23", &secret);
    let (accepted, reply) = app.post(&demo).await;
    let decision_id = reply["decision_id"].as_i64().expect("accepted");
    wait_for_decision(&mut events, decision_id).await;
    let (again, _) = app.post(&demo).await;
    let (wrong, _) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f")).await;
    let (unknown, _) = app.post(&message("OTHER", "NIFTY", "Long", "11:23", &secret)).await;
    (decision_id, vec![accepted, again, wrong, unknown])
}

#[tokio::test]
async fn lists_todays_messages_newest_first_with_the_days_counts_filters_and_search() {
    let app = TestApp::start().await;
    let first = page(&app, ResultFilter::All, "").await;
    assert!(first.rows.is_empty());
    assert!(!first.ever, "the empty state says no alert was ever received");
    let (decision_id, statuses) = four_messages(&app).await;

    let all = page(&app, ResultFilter::All, "").await;
    assert_eq!(reasons(&all), ["unknown_strategy", "wrong_secret", "duplicate", "accepted"]);
    assert_eq!(all.counts, ReceivedCounts { all: 4, traded: 0, no_action: 1, ignored: 1, rejected: 2 });
    assert_eq!(all.first_at, Some(all.rows[3].receipt.received_at));
    assert!(all.ever && !all.more);
    let accepted = &all.rows[3];
    assert_eq!((accepted.from.as_str(), accepted.sender), ("127.0.0.1", Sender::ThisPc));
    assert_eq!(accepted.candle_end, Some(monday_at(11, 24, 0)), "the 11:23 one-minute candle ended at 11:24");
    assert_eq!(all.rows[0].candle_end, None, "no strategy is named OTHER");
    // The screen's answer for each result is the one the sender got.
    let derived: Vec<u16> =
        all.rows.iter().rev().map(|row| received::http_status(row.receipt.outcome, &row.receipt.reason)).collect();
    assert_eq!(derived, statuses);

    assert_eq!(reasons(&page(&app, ResultFilter::NoAction, "").await), ["accepted"]);
    assert_eq!(reasons(&page(&app, ResultFilter::Ignored, "").await), ["duplicate"]);
    assert_eq!(reasons(&page(&app, ResultFilter::Rejected, "").await), ["unknown_strategy", "wrong_secret"]);
    assert!(page(&app, ResultFilter::Traded, "").await.rows.is_empty(), "no strategy runs yet");
    let searched = page(&app, ResultFilter::All, " demo ").await;
    assert_eq!(reasons(&searched), ["wrong_secret", "duplicate", "accepted"]);
    assert_eq!(searched.counts.all, 4, "the chips count the whole day");
    assert_eq!(reasons(&page(&app, ResultFilter::All, &format!("D-{decision_id}")).await), ["duplicate", "accepted"]);
    assert_eq!(reasons(&page(&app, ResultFilter::Rejected, "other").await), ["unknown_strategy"]);
    assert!(page(&app, ResultFilter::All, "%").await.rows.is_empty(), "the search's % is a plain character");

    // Tomorrow the tab starts empty; the messages stay in the records.
    app.set_clock(monday_at(11, 24, 5) + jiff::SignedDuration::from_hours(24));
    let tomorrow = page(&app, ResultFilter::All, "").await;
    assert!(tomorrow.rows.is_empty() && tomorrow.ever);
    app.stop().await;
}

#[tokio::test]
async fn details_show_the_checks_up_to_the_one_that_decided_and_the_body_without_the_secret() {
    let app = TestApp::start().await;
    let (decision_id, _) = four_messages(&app).await;
    let rows = page(&app, ResultFilter::All, "").await.rows;
    let detail = |index: usize| {
        let receipt_id = rows[index].receipt.receipt_id;
        let engine = &app.engine;
        async move { engine.received_detail(receipt_id).await.unwrap_or_else(|problem| panic!("{problem:?}")) }
    };

    let accepted = detail(3).await;
    assert_eq!(accepted.row.receipt.outcome, Outcome::Accepted);
    assert_eq!(accepted.http_status, 200);
    let lines: Vec<(bool, &str)> = accepted.checks.iter().map(|line| (line.passed, line.text.as_str())).collect();
    assert_eq!(
        lines,
        [
            (true, "From this PC"),
            (true, "Every field present and valid"),
            (true, "DEMO, active; right secret code; Long is a side it sends"),
            (true, "NIFTY has an alert on DEMO"),
            (true, "On DEMO’s candles; finished at 11:24:00; came 5.0 s later"),
            (true, "A new candle (the first for DEMO on NIFTY)"),
        ]
    );
    let facts = accepted.message.expect("an accepted message's fields");
    assert_eq!(facts.previous_side.as_deref(), Some("flat"));
    assert_eq!(facts.side_since, Some(monday_at(11, 23, 0)));
    assert_eq!(facts.side_since_price.as_deref(), Some("24180.5500"));
    assert_eq!(facts.script_version.as_deref(), Some("v1"));
    assert_eq!(facts.version, VersionState::NotChecked, "the DEMO strategy keeps no script copies");
    assert!(!accepted.body.contains(&env("APP_DEMO_SECRET")), "the secret code is removed");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&accepted.body).unwrap()["strategy"], json!("DEMO"));

    let again = detail(2).await;
    assert_eq!(
        again.checks.last().map(|line| (line.passed, line.text.clone())),
        Some((false, format!("The same candle as D-{decision_id}")))
    );
    assert!(again.message.is_none());
    let wrong = detail(1).await;
    assert_eq!(wrong.http_status, 401);
    let lines: Vec<(bool, &str)> = wrong.checks.iter().map(|line| (line.passed, line.text.as_str())).collect();
    assert_eq!(
        lines,
        [(true, "From this PC"), (true, "Every field present and valid"), (false, "Wrong secret code for DEMO")]
    );
    assert_eq!(detail(0).await.checks.last().unwrap().text, "No strategy is named “OTHER”");

    let missing = app.engine.received_detail(uuid::Uuid::new_v4()).await.expect_err("no such message");
    assert_eq!((missing.status, missing.code.as_str()), (404, "received.not_found"));
    app.stop().await;
}

#[tokio::test]
async fn reads_a_busy_day_a_page_at_a_time() {
    let app = TestApp::start().await;
    // A page and one more, a second apart, as messages that named no strategy.
    sqlx::query(
        "INSERT INTO alert_receipt (receipt_id, received_at, outcome, reason, strategy, body, remote_addr, handled_us, \
                trace_id) \
         SELECT gen_random_uuid(), $1 - make_interval(secs => n), 'rejected', 'unknown_strategy', 'OTHER', '{}', \
                '52.89.214.238:41822', 900, gen_random_uuid() \
           FROM generate_series(1, $2) AS n",
    )
    .bind(jiff_sqlx::Timestamp::from(app.now()))
    .bind(i32::try_from(PAGE_ROWS + 1).unwrap())
    .execute(&mut app.db().await)
    .await
    .unwrap();
    let first = page(&app, ResultFilter::All, "").await;
    assert_eq!(i64::try_from(first.rows.len()).unwrap(), PAGE_ROWS);
    assert!(first.more);
    assert_eq!(first.rows[0].sender, Sender::TradingView);
    let last = &first.rows[first.rows.len() - 1].receipt;
    let after = Cursor { received_at: last.received_at, receipt_id: last.receipt_id };
    let query = ReceivedQuery { filter: ResultFilter::All, search: String::new(), after: Some(after) };
    let second = app.engine.received(&query).await.unwrap();
    assert_eq!(second.rows.len(), 1);
    assert!(!second.more);
    assert!(second.rows[0].receipt.received_at < last.received_at);
    assert_eq!(second.counts.all, PAGE_ROWS + 1);
    app.stop().await;
}
