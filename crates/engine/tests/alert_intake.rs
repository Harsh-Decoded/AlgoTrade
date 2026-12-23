//! Alert intake against the real engine, its receiver and a throwaway database (brief ALG-3 and ALG-7 test plans; rules
//! B2 and C1-C10; addendum C.4, C.5): accepted, ignored and rejected messages with their receipts, alerts, decisions and
//! audit entries; one answer for an unknown strategy, a retired one and a wrong secret code; the notices for a message
//! without an alert row and a script version without its copy; nothing changed or deleted afterwards; the start-up
//! checks. The clock is a test clock. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET.

mod support;

use engine::{CheckName, CheckState};
use serde_json::json;
use uuid::Uuid;

use support::{
    Build, TestApp, env, free_port, message, monday, monday_at, notices_so_far, one_minute_form, options,
    wait_for_decision, wait_for_notice, write_settings,
};

#[tokio::test]
async fn c10_accepts_a_message_and_links_alert_decision_and_audit_by_one_decision_id() {
    let app = TestApp::start().await;
    let mut events = app.engine.subscribe();
    let demo = app.demo_id().await;

    let mut body = message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"));
    body["previous_side"] = json!("Short");
    body["side_since"] = json!("2026-12-14T10:41:00+05:30");
    let (status, reply) = app.post(&body).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["result"], "accepted");
    let decision_id = reply["decision_id"].as_i64().unwrap();
    wait_for_decision(&mut events, decision_id).await;

    let mut db = app.db().await;
    let (alert_trace, strategy, strategy_id, alert_row_id, side, previous): (Uuid, String, Uuid, Uuid, String, String) =
        sqlx::query_as(
            "SELECT trace_id, strategy, strategy_id, alert_row_id, side::text, previous_side::text FROM alert \
              WHERE decision_id = $1",
        )
        .bind(decision_id)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!((strategy.as_str(), strategy_id, side.as_str(), previous.as_str()), ("DEMO", demo, "long", "short"));
    let (since_ok, price, version): (bool, String, String) = sqlx::query_as(
        "SELECT side_since = '2026-12-14T10:41:00+05:30'::timestamptz, side_since_price::text, script_version \
           FROM alert WHERE decision_id = $1",
    )
    .bind(decision_id)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert!(since_ok);
    assert_eq!((price.as_str(), version.as_str()), ("24180.5500", "v1"));
    let row_of_demo: Uuid = sqlx::query_scalar("SELECT alert_row_id FROM strategy_alert WHERE strategy_id = $1")
        .bind(demo)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(alert_row_id, row_of_demo);

    let (action, reason, decision_trace): (String, String, Uuid) =
        sqlx::query_as("SELECT action::text, reason, trace_id FROM decision WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!((action.as_str(), reason.as_str()), ("no_action", "no_strategy_runs"));
    assert_eq!(decision_trace, alert_trace);
    let audited: Vec<String> =
        sqlx::query_scalar("SELECT event FROM audit_event WHERE decision_id = $1 ORDER BY audit_id")
            .bind(decision_id)
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(audited, ["alert.received", "decision.recorded"]);
    let (outcome, receipt_strategy, receipt_row): (String, Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT outcome::text, strategy_id, alert_row_id FROM alert_receipt WHERE decision_id = $1")
            .bind(decision_id)
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!((outcome.as_str(), receipt_strategy, receipt_row), ("accepted", Some(demo), Some(row_of_demo)));

    let snapshot = app.engine.dashboard().await.unwrap();
    let row = &snapshot.receipts[0];
    assert_eq!(row.decision_id, Some(decision_id));
    assert_eq!(row.decision.as_ref().unwrap().reason, "no_strategy_runs");
    assert_eq!(snapshot.counts.accepted, 1);
    app.stop().await;
}

#[tokio::test]
async fn c8_ignores_the_same_candle_again_and_an_older_candle() {
    // 10 s before the 11:23 candle ends: within the 20 s allowance (rule C6), and the 11:22 candle is not late yet.
    let app = TestApp::start_with(Build::Development, monday_at(11, 23, 50)).await;
    let secret = env("APP_DEMO_SECRET");
    let (status, first) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", &secret)).await;
    assert_eq!((status, first["result"].as_str()), (200, Some("accepted")), "{first}");
    // The same candle written in UTC is the same key (rule C.4).
    let mut again = message("DEMO", "NIFTY", "Long", "11:23", &secret);
    again["candle_time"] = json!("2026-12-14T05:53:00Z");
    let (status, again) = app.post(&again).await;
    assert_eq!(status, 200);
    assert_eq!((again["result"].as_str(), again["reason"].as_str()), (Some("ignored"), Some("duplicate")));
    assert_eq!(again["decision_id"], first["decision_id"]);
    let (_, older) = app.post(&message("DEMO", "NIFTY", "Short", "11:22", &secret)).await;
    assert_eq!(older["reason"], "older_candle");

    let mut db = app.db().await;
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 1, "the duplicate and the older candle are not stored as alerts");
    let reasons: Vec<String> = sqlx::query_scalar("SELECT reason FROM alert_receipt ORDER BY received_at, receipt_id")
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert_eq!(reasons, ["accepted", "duplicate", "older_candle"]);
    let audited: Vec<String> =
        sqlx::query_scalar("SELECT event FROM audit_event WHERE event LIKE 'alert.%' ORDER BY audit_id")
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(audited, ["alert.received", "alert.duplicate", "alert.older_candle"]);
    app.stop().await;
}

#[tokio::test]
async fn c5_c6_c7_ignores_a_message_off_its_candles_before_its_candle_ends_or_late() {
    let app = TestApp::start().await; // 11:24:05
    let secret = env("APP_DEMO_SECRET");
    let mut off = message("DEMO", "NIFTY", "Long", "11:23", &secret);
    off["candle_time"] = json!("2026-12-14T11:23:30+05:30");
    off["side_since"] = json!("2026-12-14T11:23:30+05:30");
    let (status, reply) = app.post(&off).await;
    assert_eq!(
        (status, reply["result"].as_str(), reply["reason"].as_str()),
        (200, Some("ignored"), Some("not_on_candles"))
    );
    // The 11:24 candle ends at 11:25, 55 s from now: more than 20 s early.
    let (_, early) = app.post(&message("DEMO", "NIFTY", "Long", "11:24", &secret)).await;
    assert_eq!(early["reason"], "candle_not_finished");
    // The 11:21 candle ended at 11:22: more than one candle ago.
    let (_, late) = app.post(&message("DEMO", "NIFTY", "Long", "11:21", &secret)).await;
    assert_eq!(late["reason"], "late");
    // On time, the 11:23 candle is still accepted: ignored messages are not alerts and leave no same-candle key.
    let (_, on_time) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", &secret)).await;
    assert_eq!(on_time["result"], "accepted", "{on_time}");

    let mut db = app.db().await;
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 1);
    let receipts: Vec<(String, String)> =
        sqlx::query_as("SELECT outcome::text, reason FROM alert_receipt ORDER BY received_at, receipt_id")
            .fetch_all(&mut db)
            .await
            .unwrap();
    let ignored = |reason: &str| ("ignored".to_owned(), reason.to_owned());
    assert_eq!(receipts[..3], [ignored("not_on_candles"), ignored("candle_not_finished"), ignored("late")]);
    let audited: Vec<String> =
        sqlx::query_scalar("SELECT event FROM audit_event WHERE event LIKE 'alert.%' ORDER BY audit_id")
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(audited, ["alert.not_on_candles", "alert.candle_not_finished", "alert.late", "alert.received"]);
    app.stop().await;
}

#[tokio::test]
async fn c3_rejects_a_wrong_code_an_unknown_strategy_and_a_retired_one_alike_and_keeps_no_secret() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, trend_code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let demo = app.demo_id().await;

    let wrong = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";
    let (status, reply) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", wrong)).await;
    assert_eq!(status, 401);
    assert_eq!(reply["code"], "signals.not_authorised");
    let (status, unknown) = app.post(&message("OTHER", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"))).await;
    assert_eq!(status, 401);
    assert_eq!(unknown["detail"], reply["detail"], "an unknown strategy looks the same as a wrong code");
    app.engine.strategies().retire(trend).await.unwrap();
    let (status, retired) = app.post(&message("trend", "NIFTY", "Long", "11:23", &trend_code)).await;
    assert_eq!(status, 401);
    assert_eq!(retired["detail"], reply["detail"], "a retired strategy looks the same as a wrong code");

    let mut db = app.db().await;
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 0);
    let receipts: Vec<(String, Option<Uuid>, Option<Uuid>)> =
        sqlx::query_as("SELECT reason, strategy_id, alert_row_id FROM alert_receipt ORDER BY received_at, receipt_id")
            .fetch_all(&mut db)
            .await
            .unwrap();
    let reasons: Vec<&str> = receipts.iter().map(|(reason, _, _)| reason.as_str()).collect();
    assert_eq!(reasons, ["wrong_secret", "unknown_strategy", "retired_strategy"]);
    // Rule C1: a message counts on the strategy and row it names, whatever its code.
    assert_eq!(receipts[0].1, Some(demo));
    assert!(receipts[0].2.is_some());
    assert_eq!((receipts[1].1, receipts[1].2), (None, None));
    assert_eq!(receipts[2].1, Some(trend));
    let everything: String = sqlx::query_scalar(
        "SELECT string_agg(r.body || coalesce(a.details::text, ''), ' ') FROM alert_receipt r \
           LEFT JOIN audit_event a ON a.trace_id = r.trace_id",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    let all_audits: String =
        sqlx::query_scalar("SELECT string_agg(details::text, ' ') FROM audit_event").fetch_one(&mut db).await.unwrap();
    for secret in [wrong.to_owned(), env("APP_DEMO_SECRET"), trend_code] {
        assert!(!everything.contains(&secret), "a secret was stored: {everything}");
        assert!(!all_audits.contains(&secret), "a secret was audited: {all_audits}");
    }
    let rejected: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_event WHERE event = 'alert.rejected'")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(rejected, 3);
    app.stop().await;
}

#[tokio::test]
async fn c4_rejects_a_message_without_an_alert_row_and_raises_one_notice_in_ten_minutes() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let mut events = app.engine.subscribe();

    let (status, reply) = app.post(&message("TREND", "BANKNIFTY", "Long", "11:23", &code)).await;
    assert_eq!((status, reply["code"].as_str()), (422, Some("signals.not_mapped")), "{reply}");
    let notice = wait_for_notice(&mut events, "TREND: messages for BANKNIFTY").await;
    assert!(notice.text.contains("(1 today, last at 11:24:05 IST)"), "{}", notice.text);
    let link = notice.link.expect("the notice offers Add alert");
    assert_eq!(link, ("Add alert".to_owned(), format!("/strategies?strategy={trend}&add_alert=BANKNIFTY")));

    // The next candle's message, a minute later: rejected again, without a second notice.
    app.set_clock(monday_at(11, 25, 5));
    let (status, _) = app.post(&message("TREND", "BANKNIFTY", "Long", "11:24", &code)).await;
    assert_eq!(status, 422);
    assert!(notices_so_far(&mut events, "BANKNIFTY").await.is_empty(), "at most one notice in 10 minutes");
    // Ten minutes after the first notice, another one, with the day's count.
    app.set_clock(monday_at(11, 34, 5));
    app.post(&message("TREND", "BANKNIFTY", "Long", "11:33", &code)).await;
    let notice = wait_for_notice(&mut events, "TREND: messages for BANKNIFTY").await;
    assert!(notice.text.contains("(3 today, last at 11:34:05 IST)"), "{}", notice.text);

    // The DEMO strategy cannot get rows (rule A13): its notice offers no Add alert.
    app.post(&message("DEMO", "SENSEX", "Long", "11:33", &env("APP_DEMO_SECRET"))).await;
    let demo_notice = wait_for_notice(&mut events, "DEMO: messages for SENSEX").await;
    assert_eq!(demo_notice.link, None);

    let mut db = app.db().await;
    let receipts: Vec<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT reason, strategy_id, alert_row_id FROM alert_receipt WHERE strategy_id = $1 ORDER BY received_at",
    )
    .bind(trend)
    .fetch_all(&mut db)
    .await
    .unwrap();
    assert_eq!(receipts.len(), 3);
    assert!(receipts.iter().all(|(reason, _, row)| reason == "not_mapped" && row.is_none()));
    let alerts: i64 = sqlx::query_scalar("SELECT count(*) FROM alert").fetch_one(&mut db).await.unwrap();
    assert_eq!(alerts, 0);
    app.stop().await;
}

#[tokio::test]
async fn b2_c3_rejects_a_side_the_strategy_does_not_send_and_a_side_since_after_the_candle() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let mut form = one_minute_form("BANDS");
    form.settings.sends_flat = false;
    let (_, code) = app.strategy_with_nifty(form).await;

    let (status, reply) = app.post(&message("BANDS", "NIFTY", "Flat", "11:23", &code)).await;
    assert_eq!((status, reply["code"].as_str()), (422, Some("signals.side_not_sent")), "{reply}");
    assert_eq!(reply["detail"], "BANDS does not send Flat.");
    let mut future = message("BANDS", "NIFTY", "Long", "11:23", &code);
    future["side_since"] = json!("2026-12-14T11:24:01+05:30");
    let (status, reply) = app.post(&future).await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.invalid_field")), "{reply}");

    let mut db = app.db().await;
    let reasons: Vec<String> = sqlx::query_scalar("SELECT reason FROM alert_receipt ORDER BY received_at, receipt_id")
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert_eq!(reasons, ["side_not_sent", "invalid_side_since"]);
    app.stop().await;
}

#[tokio::test]
async fn e4_a_script_version_without_its_copy_raises_one_notice_in_ten_minutes_and_trading_goes_on() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let mut events = app.engine.subscribe();

    let (status, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await;
    assert_eq!((status, reply["result"].as_str()), (200, Some("accepted")), "{reply}");
    let notice = wait_for_notice(&mut events, "TREND sends script version v1").await;
    assert!(notice.text.contains("TREND has no script copy yet"), "{}", notice.text);
    assert_eq!(notice.link, Some(("Add script copy".to_owned(), format!("/strategies?strategy={trend}&add_script=1"))));
    app.set_clock(monday_at(11, 25, 5));
    app.post(&message("TREND", "NIFTY", "Long", "11:24", &code)).await;
    assert!(notices_so_far(&mut events, "script version").await.is_empty(), "at most one notice in 10 minutes");

    let copy = engine::strategies::ScriptForm {
        version: "v1".into(),
        text: "//@version=6\nstrategy(\"TREND\")\n".into(),
        file_name: Some("trend.pine".into()),
        values: Vec::new(),
    };
    app.engine.strategies().add_script(trend, copy).await.unwrap();
    app.set_clock(monday_at(11, 36, 5));
    app.post(&message("TREND", "NIFTY", "Long", "11:35", &code)).await;
    assert!(notices_so_far(&mut events, "script version").await.is_empty(), "v1 matches the newest copy");
    app.set_clock(monday_at(11, 37, 5));
    let mut newer = message("TREND", "NIFTY", "Long", "11:36", &code);
    newer["script_version"] = json!("v2");
    let (_, reply) = app.post(&newer).await;
    assert_eq!(reply["result"], "accepted");
    let notice = wait_for_notice(&mut events, "TREND sends script version v2").await;
    assert!(notice.text.contains("The newest script copy is v1"), "{}", notice.text);

    // The DEMO strategy has no script, so it is never asked for one.
    app.set_clock(monday_at(11, 38, 5));
    app.post(&message("DEMO", "NIFTY", "Long", "11:37", &env("APP_DEMO_SECRET"))).await;
    assert!(notices_so_far(&mut events, "DEMO sends").await.is_empty());
    app.stop().await;
}

#[tokio::test]
async fn c2_rejects_a_body_that_is_not_json_too_large_or_missing_a_field_and_keeps_a_receipt() {
    let app = TestApp::start().await;
    let (status, reply) = app.post_bytes(b"side=Long").await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.invalid_json")));
    let (status, _) = app.post_bytes(&vec![b'x'; 5000]).await;
    assert_eq!(status, 413);
    let mut no_side = message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"));
    no_side.as_object_mut().unwrap().remove("side");
    let (status, reply) = app.post(&no_side).await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.missing_field")));
    let mut no_version = message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"));
    no_version.as_object_mut().unwrap().remove("script_version");
    let (status, reply) = app.post(&no_version).await;
    assert_eq!((status, reply["code"].as_str()), (400, Some("signals.missing_field")));
    assert_eq!(reply["detail"], "script_version is missing.");

    let mut db = app.db().await;
    let receipts: Vec<(String, String)> =
        sqlx::query_as("SELECT reason, body FROM alert_receipt ORDER BY received_at, receipt_id")
            .fetch_all(&mut db)
            .await
            .unwrap();
    assert_eq!(receipts[0], ("invalid_json".to_owned(), "[not JSON, 9 bytes]".to_owned()));
    assert_eq!(receipts[1].0, "body_too_large");
    assert_eq!(receipts[2].0, "missing_side");
    assert_eq!(receipts[3].0, "missing_script_version");
    assert!(!receipts[2].1.contains(&env("APP_DEMO_SECRET")), "the body is kept without its secret");
    app.stop().await;
}

#[tokio::test]
async fn g3_refuses_to_change_or_delete_any_record() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, _) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let copy = engine::strategies::ScriptForm {
        version: "v1".into(),
        text: "//@version=6\n".into(),
        file_name: None,
        values: Vec::new(),
    };
    app.engine.strategies().add_script(trend, copy).await.unwrap();
    app.post(&message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"))).await;
    let mut db = app.db().await;
    for statement in [
        "UPDATE alert SET side = 'short'",
        "DELETE FROM alert_receipt",
        "UPDATE audit_event SET event = 'x.y'",
        "TRUNCATE decision CASCADE",
        "TRUNCATE audit_event",
        "DELETE FROM strategy_alert",
        "DELETE FROM strategy WHERE NOT development",
        "TRUNCATE strategy CASCADE",
        "UPDATE strategy_script SET version_label = 'v9'",
        "DELETE FROM strategy_script",
    ] {
        let error = sqlx::raw_sql(statement).execute(&mut db).await.expect_err(statement);
        assert!(error.to_string().contains("retention period"), "{statement}: {error}");
    }
    app.stop().await;
}

#[tokio::test]
async fn a13_an_installed_copy_ignores_the_development_secret_and_makes_no_demo_strategy() {
    let app = TestApp::start_with(Build::Installed, monday_at(11, 24, 5)).await;
    let (status, reply) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"))).await;
    assert_eq!((status, reply["code"].as_str()), (401, Some("signals.not_authorised")));
    let mut db = app.db().await;
    let strategies: i64 = sqlx::query_scalar("SELECT count(*) FROM strategy").fetch_one(&mut db).await.unwrap();
    assert_eq!(strategies, 0);
    let reason: String = sqlx::query_scalar("SELECT reason FROM alert_receipt").fetch_one(&mut db).await.unwrap();
    assert_eq!(reason, "unknown_strategy");
    assert!(app.engine.strategies().view().await.unwrap().strategies.is_empty());
    app.stop().await;
}

#[tokio::test]
async fn reports_each_check_when_the_database_is_not_reachable() {
    let data_dir = write_settings("trading", free_port(), free_port());
    let report = engine::start(&options(&data_dir, Build::Development, None))
        .await
        .expect_err("no database listens on that port");
    let state = |name| report.checks.iter().find(|c| c.name == name).unwrap().clone();
    assert_eq!(state(CheckName::Settings).state, CheckState::Passed);
    assert_eq!(state(CheckName::LogFolder).state, CheckState::Passed);
    let database = state(CheckName::Database);
    assert_eq!(database.state, CheckState::Failed);
    assert!(database.detail.contains("connection refused"), "{}", database.detail);
    assert_eq!(state(CheckName::AlertReceiver).state, CheckState::Skipped);
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn reports_a_missing_settings_file() {
    let data_dir = std::env::temp_dir().join(format!("engine-test-{}", Uuid::new_v4().simple()));
    let report =
        engine::start(&options(&data_dir, Build::Development, None)).await.expect_err("there is no settings file");
    assert_eq!(report.checks[0].name, CheckName::Settings);
    assert_eq!(report.checks[0].state, CheckState::Failed);
    assert!(report.checks[0].detail.starts_with("No settings file at"), "{}", report.checks[0].detail);
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[tokio::test]
async fn the_started_engine_runs_on_the_built_in_trading_calendar() {
    let app = TestApp::start().await;
    let calendar = app.engine.calendar();
    assert_eq!(calendar.years.iter().map(|year| year.year).collect::<Vec<_>>(), [2026, 2027]);
    let christmas = jiff::civil::date(2026, 12, 25);
    assert_eq!(calendar.holiday(christmas).map(|holiday| holiday.name.as_str()), Some("Christmas"));
    app.stop().await;
}

#[tokio::test]
async fn shutdown_decides_what_is_queued_and_stops_without_waiting_out_the_drain_time() {
    let app = TestApp::start().await;
    let mut events = app.engine.subscribe();
    let (status, reply) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"))).await;
    assert_eq!(status, 200, "{reply}");
    wait_for_decision(&mut events, reply["decision_id"].as_i64().unwrap()).await;

    // Standard 9.8: once both receivers have stopped, the decision queue closes and the worker ends when it is empty,
    // even though the alert address keeps its own copy of the receiver's state (brief ALG-7 part 7b).
    let started = std::time::Instant::now();
    app.engine.shutdown().await;
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "shutdown took {:?}", started.elapsed());
    app.stop().await;
}
