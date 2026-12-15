//! The strategies service in the real engine, with a throwaway database and the memory key store (brief ALG-7 part 7a
//! test plan; rules A5-A13, C10, D1-D5, E1-E4): adding a strategy whose secret code lives only in the key store, the
//! name and settings checks, an edit that the next message follows, retire and use again, a new code, a code missing
//! from the key store after a restart, alert rows from the latest instrument list and their removal, script copies,
//! the read-only DEMO strategy, and the view's counts and lights. Every change is audited without the code. The clock is
//! a test clock. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use domain::strategy::is_secret_code;
use engine::events::EngineEvent;
use engine::problem::Problem;
use engine::strategies::view::{Listing, RowLightView, SecretState, StrategyView};
use engine::strategies::{ScriptForm, SettingsForm, StrategyForm, ValueForm};
use serde_json::{Value, json};
use uuid::Uuid;

use support::{TestApp, WAIT, env, message, monday, monday_at, one_minute_form};

fn code_of<T: std::fmt::Debug>(result: Result<T, Problem>) -> (u16, String) {
    let problem = result.expect_err("the service refuses");
    (problem.status, problem.code)
}

fn refused(status: u16, code: &str) -> (u16, String) {
    (status, code.to_owned())
}

async fn view_of(app: &TestApp, strategy_id: Uuid) -> StrategyView {
    let view = app.engine.strategies().view().await.unwrap();
    view.strategies.into_iter().find(|strategy| strategy.strategy_id == strategy_id).expect("the strategy is shown")
}

async fn audit_events(app: &TestApp, strategy_id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT event FROM audit_event WHERE details ->> 'strategy_id' = $1 \
            AND split_part(event, '.', 1) IN ('strategy', 'strategy_alert', 'strategy_script') ORDER BY audit_id",
    )
    .bind(strategy_id.to_string())
    .fetch_all(&mut app.db().await)
    .await
    .unwrap()
}

fn script(version: &str, text: &str) -> ScriptForm {
    ScriptForm { version: version.into(), text: text.into(), file_name: Some("trend.pine".into()), values: Vec::new() }
}

#[tokio::test]
async fn a5_a10_adds_a_strategy_whose_code_is_kept_only_in_the_key_store_and_audits_it() {
    let app = TestApp::start().await;
    let mut events = app.engine.subscribe();
    let form = StrategyForm { preset: "adc_tf".into(), ..one_minute_form("ADC TF") };
    let strategy_id = app.engine.strategies().add(form).await.unwrap();
    let changed = tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(EngineEvent::Strategies) = events.recv().await {
                return;
            }
        }
    });
    changed.await.expect("the Strategies screen is told");

    let code = app.engine.strategies().secret_code(strategy_id).await.unwrap();
    assert!(is_secret_code(code.expose()), "32 letters and digits");
    let strategy = view_of(&app, strategy_id).await;
    assert_eq!((strategy.name.as_str(), strategy.preset), ("ADC TF", "adc_tf"));
    assert_eq!((strategy.candle_minutes, strategy.messages_per_day, strategy.last_candle.as_str()), (1, 375, "15:29"));
    assert_eq!(strategy.sides, ["long", "short", "flat"]);
    assert_eq!((strategy.alert_after_secs, strategy.square_off_after_secs), (90, 300));
    assert_eq!(strategy.secret, SecretState::Kept);
    assert!(strategy.rows.is_empty() && strategy.copies.is_empty() && strategy.retired_at.is_none());
    let history: Vec<&str> = strategy.history.iter().map(|row| row.what.as_str()).collect();
    assert_eq!(history, ["Secret code made", "Strategy added"]);
    assert_eq!(audit_events(&app, strategy_id).await, ["strategy.added", "strategy.secret_made"]);

    // The DEMO strategy comes first; its code is the development settings', never the key store's.
    let view = app.engine.strategies().view().await.unwrap();
    assert_eq!(view.strategies[0].name, "DEMO");
    assert_eq!(view.strategies[0].secret, SecretState::Development);
    assert_eq!(view.key_store, "memory");

    let mut db = app.db().await;
    let stored: String = sqlx::query_scalar(
        "SELECT (SELECT string_agg(details::text, ' ') FROM audit_event) || (SELECT string_agg(s::text, ' ') FROM strategy s)",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert!(!stored.contains(code.expose()), "the code is in the database: {stored}");
    app.stop().await;
}

#[tokio::test]
async fn a5_a9_refuses_a_name_taken_in_any_case_and_settings_outside_the_rules() {
    let app = TestApp::start().await;
    let strategies = app.engine.strategies();
    strategies.add(one_minute_form("TREND")).await.unwrap();
    assert_eq!(code_of(strategies.add(one_minute_form("trend")).await), refused(409, "strategies.name_taken"));
    assert_eq!(code_of(strategies.add(one_minute_form("Demo")).await), refused(409, "strategies.name_taken"));
    for name in ["", "   ", "TREND/2", &"A".repeat(33)] {
        assert_eq!(
            code_of(strategies.add(one_minute_form(name)).await),
            refused(400, "strategies.invalid_name"),
            "{name:?}"
        );
    }
    let with = |change: fn(&mut SettingsForm)| {
        let mut form = one_minute_form("BANDS");
        change(&mut form.settings);
        form
    };
    assert_eq!(
        code_of(strategies.add(with(|s| s.candle_minutes = 4)).await),
        refused(400, "strategies.invalid_candle")
    );
    let no_side = with(|s| (s.sends_long, s.sends_short, s.sends_flat) = (false, false, false));
    assert_eq!(code_of(strategies.add(no_side).await), refused(400, "strategies.no_side"));
    // The alert time must be longer than one candle, the square-off time longer than the alert time, both 120 min at most.
    for times in [(60, 300), (90, 90), (90, 7_201), (0, 300)] {
        let mut form = one_minute_form("BANDS");
        (form.settings.alert_after_secs, form.settings.square_off_after_secs) = times;
        assert_eq!(code_of(strategies.add(form).await), refused(400, "strategies.invalid_times"), "{times:?}");
    }
    let unknown_preset = StrategyForm { preset: "swing".into(), ..one_minute_form("BANDS") };
    assert_eq!(code_of(strategies.add(unknown_preset).await), refused(400, "strategies.invalid_preset"));
    let mut longest = one_minute_form(&"B".repeat(32));
    longest.settings.square_off_after_secs = 7_200;
    assert!(strategies.add(longest).await.is_ok(), "32 characters and 120 minutes are allowed");
    app.stop().await;
}

#[tokio::test]
async fn a7_a9_an_edit_is_audited_with_before_and_after_and_the_next_message_follows_it() {
    let app = TestApp::start().await; // 11:24:05
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let five = SettingsForm {
        candle_minutes: 5,
        alert_after_secs: 360,
        square_off_after_secs: 900,
        ..one_minute_form("").settings
    };
    app.engine.strategies().edit(trend, five).await.unwrap();
    // Saving the same settings again changes nothing and audits nothing.
    app.engine.strategies().edit(trend, five).await.unwrap();

    // 11:23 is not a 5-minute candle (09:15, 09:20, ... 11:20, 11:25); the 11:15 candle ended at 11:20, on time.
    let (_, off) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await;
    assert_eq!(off["reason"], "not_on_candles");
    let (_, on) = app.post(&message("TREND", "NIFTY", "Long", "11:15", &code)).await;
    assert_eq!(on["result"], "accepted", "{on}");

    let events = audit_events(&app, trend).await;
    assert_eq!(events.iter().filter(|event| *event == "strategy.changed").count(), 1);
    let details: Value = sqlx::query_scalar("SELECT details FROM audit_event WHERE event = 'strategy.changed'")
        .fetch_one(&mut app.db().await)
        .await
        .unwrap();
    assert_eq!(
        (details["before"]["candle_minutes"].clone(), details["after"]["candle_minutes"].clone()),
        (json!(1), json!(5))
    );
    let strategy = view_of(&app, trend).await;
    assert_eq!((strategy.candle_minutes, strategy.messages_per_day, strategy.last_candle.as_str()), (5, 75, "15:25"));
    assert_eq!(strategy.history[0].what, "Settings changed");
    assert!(strategy.history[0].detail.contains("candle length 1 → 5 minutes"), "{}", strategy.history[0].detail);
    app.stop().await;
}

#[tokio::test]
async fn a11_retire_and_use_again_keep_the_name_code_rows_and_records() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let strategies = app.engine.strategies();
    strategies.retire(trend).await.unwrap();
    strategies.retire(trend).await.unwrap(); // again: nothing changes

    let strategy = view_of(&app, trend).await;
    assert!(strategy.retired_at.is_some());
    assert_eq!(strategy.rows.len(), 1, "the rows stay");
    assert_eq!(strategy.rows[0].light, RowLightView::Retired);
    assert_eq!(code_of(strategies.secret_code(trend).await), refused(409, "strategies.no_copy"));
    assert_eq!(code_of(strategies.edit(trend, one_minute_form("").settings).await), refused(409, "strategies.retired"));
    assert_eq!(code_of(strategies.add_alert(trend, "NSE", "BANKNIFTY").await), refused(409, "strategies.retired"));
    assert_eq!(code_of(strategies.new_code(trend).await), refused(409, "strategies.retired"));
    assert_eq!(code_of(strategies.add(one_minute_form("TREND")).await), refused(409, "strategies.name_taken"));
    let (status, _) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await;
    assert_eq!(status, 401);

    strategies.use_again(trend).await.unwrap();
    let (status, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await;
    assert_eq!((status, reply["result"].as_str()), (200, Some("accepted")), "the same code works again: {reply}");
    let events = audit_events(&app, trend).await;
    assert_eq!(events.iter().filter(|event| *event == "strategy.retired").count(), 1);
    assert_eq!(events.last().map(String::as_str), Some("strategy.used_again"));
    app.stop().await;
}

#[tokio::test]
async fn a10_a_new_code_stops_the_old_one_at_once() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, old) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    app.engine.strategies().new_code(trend).await.unwrap();
    let new = app.engine.strategies().secret_code(trend).await.unwrap().expose().to_owned();
    assert_ne!(new, old);

    let (status, _) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &old)).await;
    assert_eq!(status, 401);
    let (status, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &new)).await;
    assert_eq!((status, reply["result"].as_str()), (200, Some("accepted")), "{reply}");
    let reasons: Vec<String> = sqlx::query_scalar("SELECT reason FROM alert_receipt ORDER BY received_at, receipt_id")
        .fetch_all(&mut app.db().await)
        .await
        .unwrap();
    assert_eq!(reasons, ["wrong_secret", "accepted"]);
    assert_eq!(view_of(&app, trend).await.history[0].what, "New secret code");
    let stored: String = sqlx::query_scalar("SELECT string_agg(details::text, ' ') FROM audit_event")
        .fetch_one(&mut app.db().await)
        .await
        .unwrap();
    assert!(!stored.contains(&new) && !stored.contains(&old));
    app.stop().await;
}

#[tokio::test]
async fn a10_a_code_missing_from_the_key_store_rejects_messages_until_a_new_code_is_made() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, old) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    // The memory key store forgets on restart, as the system store would if the entry were taken out.
    let app = app.restart().await;
    let strategies = app.engine.strategies();
    assert_eq!(view_of(&app, trend).await.secret, SecretState::Missing);
    assert_eq!(code_of(strategies.secret_code(trend).await), refused(404, "strategies.secret_missing"));
    let (status, _) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &old)).await;
    assert_eq!(status, 401);

    strategies.new_code(trend).await.unwrap();
    assert_eq!(view_of(&app, trend).await.secret, SecretState::Kept);
    let new = strategies.secret_code(trend).await.unwrap().expose().to_owned();
    let (status, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &new)).await;
    assert_eq!((status, reply["result"].as_str()), (200, Some("accepted")), "{reply}");
    let reasons: Vec<String> = sqlx::query_scalar("SELECT reason FROM alert_receipt ORDER BY received_at, receipt_id")
        .fetch_all(&mut app.db().await)
        .await
        .unwrap();
    assert_eq!(reasons, ["no_secret_code", "accepted"]);
    // The DEMO strategy is made once: the restart found it.
    let demos: i64 = sqlx::query_scalar("SELECT count(*) FROM strategy WHERE development")
        .fetch_one(&mut app.db().await)
        .await
        .unwrap();
    assert_eq!(demos, 1);
    app.stop().await;
}

#[tokio::test]
async fn d2_d5_alert_rows_come_from_the_latest_list_and_a_removed_row_keeps_its_records() {
    let app = TestApp::start().await;
    let strategies = app.engine.strategies();
    let trend = strategies.add(one_minute_form("TREND")).await.unwrap();
    let options = strategies.instrument_options().await.unwrap();
    assert_eq!((options.list_day, options.instruments.len()), (None, 0));
    assert_eq!(code_of(strategies.add_alert(trend, "NSE", "NIFTY").await), refused(400, "strategies.not_in_list"));

    app.seed_list(monday()).await;
    let options = strategies.instrument_options().await.unwrap();
    assert_eq!((options.list_day, options.is_today), (Some(monday()), true));
    let names: Vec<(&str, &str, &str, bool)> = options
        .instruments
        .iter()
        .map(|option| (option.exchange, option.name.as_str(), option.name_in_messages.as_str(), option.picked))
        .collect();
    assert!(names.contains(&("NSE", "NIFTY", "NIFTY", true)), "{names:?}");
    assert!(names.contains(&("NSE", "M&M", "M_M", false)), "{names:?}");
    assert!(names.contains(&("BSE", "SENSEX", "SENSEX", false)), "{names:?}");

    let nifty = strategies.add_alert(trend, "NSE", "NIFTY").await.unwrap();
    assert_eq!(code_of(strategies.add_alert(trend, "NSE", "NIFTY").await), refused(409, "strategies.row_exists"));
    assert_eq!(code_of(strategies.add_alert(trend, "BSE", "NIFTY").await), refused(400, "strategies.not_in_list"));
    assert_eq!(code_of(strategies.add_alert(trend, "MCX", "GOLD").await), refused(400, "strategies.unknown_exchange"));
    strategies.add_alert(trend, "NSE", "M&M").await.unwrap();
    let code = strategies.secret_code(trend).await.unwrap().expose().to_owned();
    let (_, reply) = app.post(&message("TREND", "M_M", "Long", "11:23", &code)).await;
    assert_eq!(reply["result"], "accepted", "{reply}");
    let (_, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await;
    assert_eq!(reply["result"], "accepted", "{reply}");

    let strategy = view_of(&app, trend).await;
    let rows: Vec<(&str, Option<&str>, Listing, bool)> =
        strategy.rows.iter().map(|row| (row.name_in_messages.as_str(), row.kind, row.listed, row.picked)).collect();
    assert_eq!(rows, [("NIFTY", Some("index"), Listing::Today, true), ("M_M", Some("stock"), Listing::Today, false)]);

    strategies.remove_alert(trend, nifty).await.unwrap();
    assert_eq!(code_of(strategies.remove_alert(trend, nifty).await), refused(404, "strategies.row_not_found"));
    app.set_clock(monday_at(11, 25, 5));
    let (status, reply) = app.post(&message("TREND", "NIFTY", "Long", "11:24", &code)).await;
    assert_eq!((status, reply["code"].as_str()), (422, Some("signals.not_mapped")));
    let mut db = app.db().await;
    let (removed, alerts): (bool, i64) = sqlx::query_as(
        "SELECT removed_at IS NOT NULL, (SELECT count(*) FROM alert WHERE alert_row_id = $1) FROM strategy_alert \
          WHERE alert_row_id = $1",
    )
    .bind(nifty)
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert!(removed, "the row is kept, marked removed");
    assert_eq!(alerts, 1, "its accepted message stays linked to it");
    // The instrument can get a row again, a new one.
    let again = strategies.add_alert(trend, "NSE", "NIFTY").await.unwrap();
    assert_ne!(again, nifty);
    let history: Vec<String> = view_of(&app, trend).await.history.iter().map(|row| row.what.clone()).collect();
    assert_eq!(history[..2], ["Alert added".to_owned(), "Alert removed".to_owned()]);
    app.stop().await;
}

#[tokio::test]
async fn e1_e3_script_copies_are_kept_newest_first_and_a_copy_holding_the_code_is_refused() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let strategies = app.engine.strategies();
    let mut first = script("2026-12-14.1", "//@version=6\nstrategy(\"TREND\")\n");
    first.values = vec![
        ValueForm { name: "Length".into(), value: "14".into() },
        ValueForm { name: "Source".into(), value: "close".into() },
    ];
    let v1 = strategies.add_script(trend, first).await.unwrap();
    let v2 = strategies.add_script(trend, script("2026-12-14.2", "//@version=6\n// v2\n")).await.unwrap();

    let strategy = view_of(&app, trend).await;
    let versions: Vec<&str> = strategy.copies.iter().map(|copy| copy.version.as_str()).collect();
    assert_eq!(versions, ["2026-12-14.2", "2026-12-14.1"]);
    assert_eq!(strategy.copies[1].values.len(), 2);
    let old = strategies.script(v1).await.unwrap();
    assert!(!old.in_use);
    assert_eq!(old.text, "//@version=6\nstrategy(\"TREND\")\n");
    assert!(strategies.script(v2).await.unwrap().in_use);
    assert_eq!(code_of(strategies.script(Uuid::new_v4()).await), refused(404, "strategies.script_not_found"));

    let holding = script("v3", &format!("secret = \"{code}\""));
    assert_eq!(code_of(strategies.add_script(trend, holding).await), refused(400, "strategies.script_holds_secret"));
    let mut in_value = script("v3", "//@version=6\n");
    in_value.values = vec![ValueForm { name: "Secret".into(), value: code.clone() }];
    assert_eq!(code_of(strategies.add_script(trend, in_value).await), refused(400, "strategies.script_holds_secret"));
    let too_big = script("v3", &"x".repeat(1_048_577));
    assert_eq!(code_of(strategies.add_script(trend, too_big).await), refused(400, "strategies.invalid_script"));
    assert_eq!(
        code_of(strategies.add_script(trend, script(" ", "x")).await),
        refused(400, "strategies.invalid_script")
    );

    let details: Vec<Value> =
        sqlx::query_scalar("SELECT details FROM audit_event WHERE event = 'strategy_script.added' ORDER BY audit_id")
            .fetch_all(&mut app.db().await)
            .await
            .unwrap();
    assert_eq!(details.len(), 2);
    assert_eq!(details[0]["version"], "2026-12-14.1");
    assert!(details[0].get("text").is_none(), "the audit entry names the copy, not its text");
    app.stop().await;
}

#[tokio::test]
async fn a13_the_demo_strategy_is_read_only_and_its_code_is_not_given() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let demo = app.demo_id().await;
    let strategies = app.engine.strategies();
    let strategy = view_of(&app, demo).await;
    assert!(strategy.development);
    assert_eq!(strategy.secret, SecretState::Development);
    assert_eq!(strategy.rows.iter().map(|row| row.name_in_messages.as_str()).collect::<Vec<_>>(), ["NIFTY"]);
    assert_eq!(strategy.history.last().map(|row| row.what.as_str()), Some("Made at start-up"));

    let read_only = refused(409, "strategies.read_only");
    assert_eq!(code_of(strategies.edit(demo, one_minute_form("").settings).await), read_only);
    assert_eq!(code_of(strategies.retire(demo).await), read_only);
    assert_eq!(code_of(strategies.use_again(demo).await), read_only);
    assert_eq!(code_of(strategies.new_code(demo).await), read_only);
    assert_eq!(code_of(strategies.add_alert(demo, "NSE", "BANKNIFTY").await), read_only);
    assert_eq!(code_of(strategies.add_script(demo, script("v1", "x")).await), read_only);
    assert_eq!(code_of(strategies.secret_code(demo).await), refused(409, "strategies.no_copy"));
    let (_, reply) = app.post(&message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET"))).await;
    assert_eq!(reply["result"], "accepted");
    app.stop().await;
}

#[tokio::test]
async fn c10_d3_d4_the_view_counts_todays_messages_per_row_and_lights_the_row_from_accepted_ones_only() {
    let app = TestApp::start().await; // 11:24:05
    app.seed_list(monday()).await;
    let (trend, code) = app.strategy_with_nifty(one_minute_form("TREND")).await;
    app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await; // accepted
    app.post(&message("TREND", "NIFTY", "Long", "11:23", &code)).await; // duplicate
    app.post(&message("TREND", "NIFTY", "Long", "11:23", "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f")).await; // wrong code
    app.post(&message("TREND", "NIFTY", "Short", "11:21", &code)).await; // late
    app.post(&message("TREND", "BANKNIFTY", "Long", "11:23", &code)).await; // no row

    let strategy = view_of(&app, trend).await;
    let row = &strategy.rows[0];
    assert_eq!((row.accepted_today, row.not_followed_today), (1, 3));
    let reasons: Vec<&str> = row.not_followed.iter().map(|message| message.reason.as_str()).collect();
    assert_eq!(reasons, ["late", "wrong_secret", "duplicate"]);
    let last = row.last.as_ref().expect("the accepted message");
    assert_eq!((last.side.as_str(), last.candle_time.to_string()), ("long", "2026-12-14T05:53:00Z".to_owned()));
    assert_eq!((last.script_version.as_deref(), last.from_this_pc, last.version_differs), (Some("v1"), true, true));
    assert_eq!(row.light, RowLightView::OnTime);
    assert_eq!(strategy.not_mapped.len(), 1);
    assert_eq!((strategy.not_mapped[0].instrument.as_str(), strategy.not_mapped[0].count), ("BANKNIFTY", 1));
    let version = strategy.message_version.as_ref().expect("the version its messages name");
    assert_eq!((version.version.as_str(), version.matches_newest_copy), ("v1", false));

    // More than the 90 s alert time after the accepted message: amber, naming it. Rejected and ignored messages in
    // between never make the row green.
    app.set_clock(monday_at(11, 26, 0));
    app.post(&message("TREND", "NIFTY", "Long", "11:25", "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f")).await;
    let row = view_of(&app, trend).await.rows.remove(0);
    assert_eq!(row.light, RowLightView::Quiet { last_today: Some(monday_at(11, 24, 5)) });
    app.set_clock(monday_at(16, 0, 0));
    let view = app.engine.strategies().view().await.unwrap();
    assert!(!view.market_open);
    let row = &view.strategies.iter().find(|strategy| strategy.strategy_id == trend).unwrap().rows[0];
    assert_eq!(row.light, RowLightView::MarketClosed);
    app.stop().await;
}
