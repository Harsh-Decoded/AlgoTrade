//! Logs and alerts through the whole engine (brief ALG-8c test plan; decision 0033): every alert kept as it is raised
//! (a run, Market Data, a broker session) and the bell's count; the test alert of Settings; the Event log's decisions
//! of a day and each decision's chain on a paper day (an entry, a message kept for the open and the reverse decided on
//! it, the 09:16 hedge sale, a margin short); a long day paged; a number with no decision; the Audit log by day, who
//! and kind. The App log has its own test binary (tests/app_log.rs), as the app log is one per process. Needs
//! `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::time::{Duration, Instant};

use engine::audit::read::AuditQuery;
use engine::events::EngineEvent;
use engine::notifications::{AlertsQuery, KeptAlert, TEST_ALERT_TEXT, TEST_ALERT_TITLE};
use engine::reporting::DecisionsQuery;
use engine::reporting::chain::{ChainStep, Trigger};
use engine::strategies::{SettingsForm, StrategyForm};
use jiff::Timestamp;
use jiff::civil::{Date, date};
use serde_json::Value;
use tokio::sync::broadcast;
use uuid::Uuid;

use support::paper::{Paper, RUN_WAIT};
use support::{TestApp, chain_steps, ist, monday, monday_at, one_minute_form};

const FRI: Date = date(2026, 12, 11);
const MON: Date = date(2026, 12, 14);

/// An alert as the window got it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Raised {
    level: String,
    title: String,
    text: String,
    at: Timestamp,
    link: Option<(String, String)>,
}

/// The alerts raised since `events` was subscribed.
fn raised(events: &mut broadcast::Receiver<EngineEvent>, seen: &mut Vec<Raised>) {
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::Notice { level, title, text, at, link } = event {
            seen.push(Raised {
                level: level.to_owned(),
                title,
                text,
                at,
                link: link.map(|link| (link.label, link.href)),
            });
        }
    }
}

/// Waits until an alert titled `title` is raised, keeping every alert raised meanwhile in `seen`.
async fn wait_raised(events: &mut broadcast::Receiver<EngineEvent>, seen: &mut Vec<Raised>, title: &str) -> Raised {
    let deadline = Instant::now() + RUN_WAIT;
    loop {
        raised(events, seen);
        if let Some(alert) = seen.iter().rev().find(|alert| alert.title == title) {
            return alert.clone();
        }
        assert!(Instant::now() < deadline, "no alert titled {title:?}: {seen:#?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Waits until the Alerts tab holds an alert titled `title`.
async fn kept(paper_or_app: &TestApp, title: &str) -> KeptAlert {
    let deadline = Instant::now() + RUN_WAIT;
    loop {
        let page = paper_or_app.engine.notifications().alerts(&AlertsQuery::default()).await.unwrap();
        if let Some(alert) = page.rows.into_iter().find(|alert| alert.title == title) {
            return alert;
        }
        assert!(Instant::now() < deadline, "no kept alert titled {title:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The newest alert kept so far, once the alerts raised while starting are kept: the bell counts what comes after it.
/// Market Data raises the calendar's warnings (such as next year's missing holiday file) once it has loaded, which a
/// slow machine can take longer than a quiet spell to do: those are waited for first.
async fn newest_kept(app: &TestApp) -> Option<i64> {
    let calendar = app.engine.calendar();
    let warnings = calendar.warnings(calendar.trading.moment(app.engine.now()).date).len();
    let deadline = Instant::now() + RUN_WAIT;
    while app.engine.notifications().alerts(&AlertsQuery::default()).await.unwrap().rows.len() < warnings {
        assert!(Instant::now() < deadline, "the calendar's {warnings} warnings were not kept");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let newest = || async { app.engine.notifications().bell(None).await.unwrap().newest.first().map(|a| a.notice_id) };
    let mut last = newest().await;
    loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let now = newest().await;
        if now == last {
            return now;
        }
        last = now;
    }
}

fn same(kept: &KeptAlert, raised: &Raised) -> bool {
    kept.title == raised.title
        && kept.level == raised.level
        && kept.text == raised.text
        && kept.at == raised.at
        && kept.link.as_ref().map(|link| (link.label.clone(), link.href.clone())) == raised.link
        && !kept.test
}

#[tokio::test]
async fn b1_b2_c2_a_margin_short_is_kept_as_an_urgent_alert_and_its_chain_ends_with_the_run_paused() {
    let paper = Paper::without_paper_money().await;
    paper.app.engine.runs().set_paper_money(paper.account_id, "1,000".to_owned()).await.unwrap();
    let notifications = paper.app.engine.notifications();
    let seen_through = newest_kept(&paper.app).await;
    let mut events = paper.app.engine.subscribe();
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;

    let decision_id = paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "paused", |card| card.status_reason == Some("margin_short")).await;
    let title = "NIFTY ADC TF #1 on NIFTY (PAPER): Margin short";
    let raised_alert = wait_raised(&mut events, &mut Vec::new(), title).await;
    let alert = kept(&paper.app, title).await;
    assert!(same(&alert, &raised_alert), "kept as raised: {alert:#?} {raised_alert:#?}");
    assert_eq!(alert.level, "error", "Urgent (rule B3)");
    assert_eq!(alert.link.as_ref().map(|link| link.href.clone()), Some(format!("/running?run={run_id}")));

    // Rule B2: the bell counts what came after the newest alert this PC has shown; one urgent one makes it red.
    let bell = notifications.bell(seen_through).await.unwrap();
    assert!(bell.unseen >= 1 && bell.urgent, "{bell:#?}");
    assert_eq!(bell.newest[0].title, title);
    let seen_all = notifications.bell(Some(bell.newest[0].notice_id)).await.unwrap();
    assert_eq!((seen_all.unseen, seen_all.urgent), (0, false), "opening the bell marks them seen");
    // Rule B3: the Urgent chip holds it; the Warnings chip does not.
    let urgent = notifications.alerts(&AlertsQuery { level: Some("error".into()), page: None }).await.unwrap();
    assert!(urgent.rows.iter().any(|alert| alert.title == title));
    assert!(urgent.rows.iter().all(|alert| alert.level == "error"));
    let warnings = notifications.alerts(&AlertsQuery { level: Some("warning".into()), page: None }).await.unwrap();
    assert!(warnings.rows.iter().all(|alert| alert.level == "warning" && alert.title != title));
    assert_eq!(urgent.counts.all, urgent.counts.urgent + urgent.counts.warnings);

    // Rule C2 and the acceptance example of D-5196: the chain ends with the plan "margin short", no orders, the run
    // paused and its alert.
    let chain = paper.app.engine.reporting().chain(decision_id).await.unwrap();
    assert_eq!(chain.line.trigger, Trigger::Message);
    let kinds: Vec<&str> = chain.steps.iter().map(kind_of).collect();
    assert!(!kinds.contains(&"orders"), "nothing was sent: {kinds:?}");
    let plan = chain.steps.iter().find_map(|step| match step {
        ChainStep::Plan(plan) => Some(plan),
        _ => None,
    });
    let plan = plan.expect("the order plan");
    assert_eq!(plan.outcome, "margin_short");
    assert!(plan.margin_required.unwrap() > plan.margin_available.unwrap());
    let ChainStep::Message(message) = &chain.steps[0] else { panic!("the message first: {kinds:?}") };
    let body = message.body.as_deref().expect("the body as received");
    assert!(!body.contains(&paper.secret) && body.contains("[redacted]"), "the secret removed: {body}");
    assert!(!message.kept);
    assert!(
        chain
            .steps
            .iter()
            .any(|step| matches!(step, ChainStep::Changed(change) if change.alert.as_deref() == Some(title))),
        "the alert sent with the change: {kinds:?}"
    );
    let audit: Vec<&str> = chain.audit.iter().map(|row| row.event.as_str()).collect();
    assert!(audit.contains(&"alert.received") && audit.contains(&"decision.recorded"), "{audit:?}");
    paper.stop().await;
}

fn kind_of(step: &ChainStep) -> &'static str {
    match step {
        ChainStep::Message(_) => "message",
        ChainStep::Decided(_) => "decided",
        ChainStep::Plan(_) => "plan",
        ChainStep::Orders(_) => "orders",
        ChainStep::Changed(_) => "changed",
        ChainStep::Alert(_) => "alert",
    }
}

#[tokio::test]
async fn b1_market_data_and_broker_session_alerts_are_kept_as_raised() {
    let paper = Paper::start().await;
    let mut events = paper.app.engine.subscribe();
    let mut seen = Vec::new();
    // Rule K4 of Market Data: no price for a minute makes the prices stale, and the person is told.
    paper.prices_at(monday_at(11, 24, 5)).await;
    paper.app.set_clock(monday_at(11, 25, 10));
    tokio::time::sleep(Duration::from_millis(200)).await;
    paper.app.set_clock(monday_at(11, 25, 20));
    let stale = wait_raised(&mut events, &mut seen, "Market Data prices are stale").await;
    // The next morning, before the day's broker login: the 08:45 reminder.
    paper.morning_without_login(date(2026, 12, 15)).await;
    paper.app.set_clock(ist(date(2026, 12, 15), 8, 45, 0));
    let reminder = wait_raised(&mut events, &mut seen, "Log in to CLIENT-04 before 09:15").await;
    for raised_alert in [&stale, &reminder] {
        let alert = kept(&paper.app, &raised_alert.title).await;
        assert!(same(&alert, raised_alert), "{alert:#?} {raised_alert:#?}");
    }
    // Every alert raised meanwhile is kept, each once.
    tokio::time::sleep(Duration::from_millis(200)).await;
    raised(&mut events, &mut seen);
    let all = paper.app.engine.notifications().alerts(&AlertsQuery::default()).await.unwrap();
    for raised_alert in &seen {
        let copies = all.rows.iter().filter(|alert| same(alert, raised_alert)).count();
        assert_eq!(copies, 1, "{raised_alert:#?} in {:#?}", all.rows);
    }
    paper.stop().await;
}

#[tokio::test]
async fn f3_try_an_alert_raises_a_test_alert_5_seconds_later_kept_as_a_test() {
    let app = TestApp::start().await;
    let notifications = app.engine.notifications();
    let seen_through = newest_kept(&app).await;
    let mut events = app.engine.subscribe();
    let asked = notifications.try_alert().await;
    assert_eq!(asked.comes_at, monday_at(11, 24, 10), "5 seconds after the ask");
    assert_eq!(notifications.try_alert().await, asked, "one at a time");
    // Nothing yet: the test alert waits for its time.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!matches!(events.try_recv(), Ok(EngineEvent::TestNotice { .. })));
    app.set_clock(monday_at(11, 24, 10));
    let waiting = async {
        loop {
            if let Ok(EngineEvent::TestNotice { title, text, at }) = events.recv().await {
                return (title, text, at);
            }
        }
    };
    let (title, text, at) = tokio::time::timeout(RUN_WAIT, waiting).await.expect("the test alert came");
    assert_eq!((title.as_str(), text.as_str(), at), (TEST_ALERT_TITLE, TEST_ALERT_TEXT, monday_at(11, 24, 10)));
    let alert = kept(&app, TEST_ALERT_TITLE).await;
    assert!(alert.test, "marked as a test (rule F3)");
    assert_eq!((alert.level.as_str(), alert.link.is_none()), ("warning", true));
    let bell = notifications.bell(seen_through).await.unwrap();
    assert_eq!((bell.unseen, bell.urgent), (1, false), "amber: the test alert is a warning");
    // Asked again once it came, another one comes 5 seconds later.
    let again = notifications.try_alert().await;
    assert_eq!(again.comes_at, monday_at(11, 24, 15));
    app.stop().await;
}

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

#[tokio::test]
async fn c1_c2_c3_the_chains_of_a_paper_day_from_the_entry_to_the_reverse_at_the_open() {
    // Friday: Long at the 14:55 candle, the hedge at 15:15, Short at 15:30 kept for the open; Monday: the reverse at
    // 09:15 and the hedge sold at 09:16 (the day of tests/paper_days.rs f1).
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.prices_at(ist(FRI, 15, 5, 0)).await;
    let mut form = paper.form("NIFTY EMA Band #1");
    form.alert_after_secs = 11 * 60;
    form.square_off_after_secs = 30 * 60;
    let run_id = paper.start_run_with(form).await;
    let entry = paper.post_on(FRI, "Long", "Flat", (FRI, "14:45"), "14:55").await;
    assert_eq!(paper.settle(run_id, entry).await.0, "enter_long");
    paper.market_until(run_id, ist(FRI, 15, 15, 20)).await;
    let hedged = |card: &engine::runs::RunCard| card.positions.iter().any(|line| line.kind == "hedge");
    paper.wait_card(run_id, "the hedge held", hedged).await;
    paper.app.set_clock(ist(FRI, 15, 30, 1));
    let kept_message = paper.post_on(FRI, "Short", "Long", (FRI, "15:25"), "15:25").await;
    paper.wait_card(run_id, "the message kept", |card| card.signal.kept).await;
    paper.morning(MON).await;
    paper.market_until(run_id, ist(MON, 9, 15, 30)).await;
    paper.wait_card(run_id, "Short", |card| card.state == "short").await;
    paper.market_until(run_id, ist(MON, 9, 16, 30)).await;
    paper.wait_card(run_id, "the hedge sold at 09:16", |card| !hedged(card)).await;
    let reporting = paper.app.engine.reporting();

    // Rule C1: the day's decisions, newest first, each with what triggered it. The message kept for the open is not a
    // message with nothing to do: it is listed.
    let friday = reporting.decisions(&DecisionsQuery { day: Some(FRI), ..DecisionsQuery::default() }).await.unwrap();
    let lines: Vec<(i64, Trigger, &str, &str)> = friday
        .rows
        .iter()
        .map(|line| (line.decision_id, line.trigger, line.asked.as_str(), line.reason.as_str()))
        .collect();
    let hedge_buy = friday.rows[1].decision_id;
    assert_eq!(
        lines,
        [
            (kept_message, Trigger::Message, "short", "market_closed"),
            (hedge_buy, Trigger::Timer, "hedge_buy_time", "hedge_buy_due"),
            (entry, Trigger::Message, "long", "side_differs"),
        ]
    );
    assert_eq!((friday.total, friday.nothing_to_do), (3, 0));
    // The day picker starts at the first decision: the entry on Friday.
    assert_eq!(friday.first_at, Some(friday.rows[2].at));
    let monday = reporting.decisions(&DecisionsQuery { day: Some(MON), ..DecisionsQuery::default() }).await.unwrap();
    assert_eq!(monday.first_at, friday.first_at);
    let [hedge_sale, open] = [monday.rows[0].decision_id, monday.rows[1].decision_id];
    let at_open = &monday.rows[1];
    assert_eq!((at_open.trigger, at_open.action.as_str()), (Trigger::KeptMessage, "reverse_to_short"));
    assert_eq!(at_open.message.as_ref().map(|message| message.decision_id), Some(kept_message), "rule C3");
    assert_eq!(at_open.runs[0].outcome.as_deref(), Some("placed"));
    assert_eq!((monday.rows[0].trigger, monday.rows[0].asked.as_str()), (Trigger::Timer, "hedge_sell_time"));
    // The run filter keeps the run's decisions; another run has none.
    let of_run = |run_id| DecisionsQuery { day: Some(MON), run_id: Some(run_id), ..DecisionsQuery::default() };
    assert_eq!(reporting.decisions(&of_run(run_id)).await.unwrap().total, 2);
    assert_eq!(reporting.decisions(&of_run(Uuid::new_v4())).await.unwrap().total, 0);

    // Rule C2: the entry's chain from the message to the run holding Long.
    let chain = reporting.chain(entry).await.unwrap();
    assert_eq!(
        chain_steps(&chain),
        [
            "message long",
            "decided message long enter_long",
            "plan open_legs placed",
            "changed run.entering_long",
            "orders Enter Long x2",
            "changed run.held_long",
        ]
    );
    let ChainStep::Plan(plan) = &chain.steps[2] else { unreachable!() };
    assert_eq!((plan.expiry, plan.expiry_reason.as_deref()), (Some(date(2026, 12, 15)), Some("nearest")));
    let table = plan.strike_table.as_ref().expect("the candidate table (addendum D.4)");
    let chosen: Vec<&Value> =
        table["rows"].as_array().unwrap().iter().filter(|row| row["verdict"] == "chosen").collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0]["strike"].as_str().map(str::parse), Some(Ok(plan.strike.unwrap().normalize())));
    assert!(plan.margin_required.is_some() && plan.margin_available.is_some());
    let ChainStep::Orders(orders) = &chain.steps[4] else { unreachable!() };
    let legs: Vec<(&str, bool, bool)> = orders
        .rows
        .iter()
        .map(|order| {
            (order.side.as_str(), order.contract.ends_with(" CE"), order.price.is_some() && order.quote_at.is_some())
        })
        .collect();
    assert_eq!(legs, [("buy", true, true), ("sell", false, true)], "the Buy leg first, each filled");
    let ChainStep::Changed(held) = &chain.steps[5] else { unreachable!() };
    assert_eq!((held.state_before.as_str(), held.state_after.as_str()), ("Entering Long", "Long"));
    assert!(chain.steps.iter().all(|step| trace_of(step).is_none()), "one trace id for the whole chain");
    let audit: Vec<&str> = chain.audit.iter().map(|row| row.event.as_str()).collect();
    assert_eq!(audit, ["alert.received", "decision.recorded"]);

    // The 15:15 hedge (addendum D.2: a timer starts the chain).
    let chain = reporting.chain(hedge_buy).await.unwrap();
    assert_eq!(
        chain_steps(&chain),
        [
            "decided timer hedge_buy_time buy_hedge",
            "plan buy_hedge placed",
            "changed run.buying_hedge",
            "orders Hedge buy at 15:15 x1",
            "changed run.hedge_held",
        ]
    );

    // Rule C3: the message kept on Friday links to its decision at Monday's open, and that one back to it.
    let chain = reporting.chain(kept_message).await.unwrap();
    assert_eq!(chain_steps(&chain), ["message short", "decided message short no_action", "changed run.message_kept"]);
    let ChainStep::Message(message) = &chain.steps[0] else { unreachable!() };
    assert!(message.kept);
    let links: Vec<(i64, Timestamp)> = chain.decided_at_open.iter().map(|link| (link.decision_id, link.at)).collect();
    assert_eq!(links, [(open, ist(MON, 9, 15, 0))]);
    let chain = reporting.chain(open).await.unwrap();
    assert_eq!(
        chain_steps(&chain),
        [
            "message short",
            "decided timer short reverse_to_short",
            "plan open_legs placed",
            "changed run.reversing_to_short",
            "plan close_legs placed",
            "orders Reverse to Short: close the Long x2",
            "changed run.step_filled",
            "orders Reverse to Short: open the Short x2",
            "changed run.held_short",
        ]
    );
    let ChainStep::Message(message) = &chain.steps[0] else { unreachable!() };
    assert_eq!((message.message.decision_id, message.at, message.kept), (kept_message, ist(FRI, 15, 30, 1), true));
    let ChainStep::Plan(plan) = &chain.steps[2] else { unreachable!() };
    assert!(plan.margin_freed.is_some_and(|freed| freed > rust_decimal::Decimal::ZERO), "the Long frees its margin");
    assert_eq!(plan.expiry, Some(date(2026, 12, 22)), "the day before expiry: the next one");
    let ChainStep::Changed(reversing) = &chain.steps[3] else { unreachable!() };
    assert_eq!((reversing.state_before.as_str(), reversing.state_after.as_str()), ("Long", "Reversing to Short"));
    assert_eq!((reversing.status_before.as_deref(), reversing.status_after.as_str()), (Some("following"), "following"));
    let contracts = |index: usize| match &chain.steps[index] {
        ChainStep::Orders(orders) => {
            orders.rows.iter().map(|order| format!("{} {}", order.side, order.contract)).collect()
        }
        _ => Vec::new(),
    };
    let strike = |expiry: &str, kind: &str| format!("NIFTY {expiry} {} {kind}", plan.strike.unwrap().normalize());
    let old_strike = |kind: &str| {
        let first = contracts(5);
        first.iter().find(|leg| leg.ends_with(kind)).cloned().unwrap_or_default()
    };
    assert!(old_strike(" PE").starts_with("buy NIFTY 15 Dec ") && old_strike(" CE").starts_with("sell NIFTY 15 Dec "));
    assert_eq!(contracts(7), [format!("buy {}", strike("22 Dec", "PE")), format!("sell {}", strike("22 Dec", "CE"))]);
    assert!(chain.audit.is_empty(), "a decision at the open writes no audit entry of its own");

    // The 09:16 hedge sale.
    let chain = reporting.chain(hedge_sale).await.unwrap();
    let steps = chain_steps(&chain);
    assert_eq!(steps.len(), 5, "{steps:?}");
    assert_eq!(steps[0], "decided timer hedge_sell_time sell_hedge");
    // The sale is planned as its order is sent, after the run's change to selling the hedge.
    assert_eq!(
        (steps[1].as_str(), steps[2].as_str(), steps[4].as_str()),
        ("changed run.selling_hedge", "plan sell_hedge placed", "changed run.hedge_sold")
    );
    assert!(steps[3].starts_with("orders ") && steps[3].ends_with(" x1"), "{steps:?}");
    paper.stop().await;
}

fn trace_of(step: &ChainStep) -> Option<Uuid> {
    match step {
        ChainStep::Message(step) => step.trace_id,
        ChainStep::Decided(step) => step.trace_id,
        ChainStep::Plan(step) => step.trace_id,
        ChainStep::Orders(step) => step.trace_id,
        ChainStep::Changed(step) => step.trace_id,
        ChainStep::Alert(_) => None,
    }
}

#[tokio::test]
async fn c1_a_busy_day_pages_its_decisions_100_at_a_time_and_hides_the_messages_with_nothing_to_do() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let (strategy_id, _) = app.strategy_with_nifty(one_minute_form("BUSY")).await;
    let mut db = app.db().await;
    // 250 messages of Monday from 09:15, one every 20 seconds: every fifth traded, the others matched the side held.
    sqlx::query(
        "INSERT INTO alert (alert_id, decision_id, strategy, instrument, side, candle_time, received_at, payload, \
                trace_id, strategy_id, alert_row_id, previous_side, side_since, side_since_price, script_version) \
         SELECT md5('alert' || g)::uuid, 700000 + g, 'BUSY', 'NIFTY', 'long', \
                '2026-12-14T03:45:00Z'::timestamptz + g * interval '20 seconds', \
                '2026-12-14T03:45:01Z'::timestamptz + g * interval '20 seconds', '{}'::jsonb, md5('trace' || g)::uuid, \
                $1, (SELECT alert_row_id FROM strategy_alert WHERE strategy_id = $1), 'flat', \
                '2026-12-14T03:45:00Z', 24180.55, 'v1' \
           FROM generate_series(1, 250) g",
    )
    .bind(strategy_id)
    .execute(&mut db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO decision (decision_id, alert_id, action, reason, decided_at, latency_us, trace_id) \
         SELECT 700000 + g, md5('alert' || g)::uuid, \
                (CASE WHEN g % 5 = 0 THEN 'trade' ELSE 'no_action' END)::decision_action, \
                CASE WHEN g % 5 = 0 THEN 'side_differs' ELSE 'same_side' END, \
                '2026-12-14T03:45:01.004Z'::timestamptz + g * interval '20 seconds', 4000, md5('trace' || g)::uuid \
           FROM generate_series(1, 250) g",
    )
    .execute(&mut db)
    .await
    .unwrap();
    let reporting = app.engine.reporting();
    let day = |show_all, page| DecisionsQuery { day: Some(monday()), run_id: None, show_all, page: Some(page) };
    let traded = reporting.decisions(&day(false, 0)).await.unwrap();
    assert_eq!((traded.total, traded.nothing_to_do, traded.rows.len()), (50, 200, 50));
    assert!(traded.rows.iter().all(|line| line.action == "trade"));
    assert_eq!(traded.rows[0].decision_id, 700_250, "newest first");
    let mut numbers = Vec::new();
    for page in 0..3 {
        let all = reporting.decisions(&day(true, page)).await.unwrap();
        assert_eq!((all.total, all.page_rows), (250, 100));
        numbers.extend(all.rows.iter().map(|line| line.decision_id));
    }
    let expected: Vec<i64> = (700_001..=700_250).rev().collect();
    assert_eq!(numbers, expected, "every decision once, newest first, 100 a page");
    let started = Instant::now();
    reporting.decisions(&day(true, 1)).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
    app.stop().await;
}

#[tokio::test]
async fn c2_a_number_with_no_decision_says_so() {
    let app = TestApp::start().await;
    let problem = app.engine.reporting().chain(9999).await.unwrap_err();
    assert_eq!(
        (problem.status, problem.code.as_str(), problem.detail.as_str()),
        (404, "records.decision_not_found", "No decision D-9999.")
    );
    app.stop().await;
}

#[tokio::test]
async fn e1_the_audit_log_reads_a_day_or_all_days_by_who_and_kind() {
    let app = TestApp::start().await;
    app.seed_list(monday()).await;
    let _strategy = app.strategy_with_nifty(one_minute_form("TREND")).await;
    let secret = support::env("APP_DEMO_SECRET");
    let (status, reply) = app.post(&support::message("DEMO", "NIFTY", "long", "11:23", &secret)).await;
    assert_eq!(status, 200, "{reply}");
    let decision_id = reply["decision_id"].as_i64().unwrap();
    let today = |who: Option<&str>, kind: Option<&str>| AuditQuery {
        who: who.map(str::to_owned),
        kind: kind.map(str::to_owned),
        ..AuditQuery::default()
    };
    // The decision is written a moment after the reply.
    let deadline = Instant::now() + RUN_WAIT;
    let page = loop {
        let page = app.engine.audit_log(&today(None, None)).await.unwrap();
        if page.rows.iter().any(|row| row.event == "decision.recorded") {
            break page;
        }
        assert!(Instant::now() < deadline, "no decision.recorded: {:#?}", page.rows);
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(page.day, Some(monday()));
    assert_eq!(page.counts.all, page.counts.operator + page.counts.system + page.counts.tradingview);
    assert!(page.counts.operator >= 3 && page.counts.tradingview == 1, "{:#?}", page.counts);
    let received = page.rows.iter().find(|row| row.event == "alert.received").expect("the message");
    assert_eq!((received.actor.as_str(), received.decision_id), ("tradingview", Some(decision_id)));
    assert_eq!(received.words, "Alert received: DEMO · NIFTY · Long");
    assert!(!received.details.to_string().contains(&secret), "never a secret");
    // Newest first.
    assert!(page.rows.windows(2).all(|pair| pair[0].at >= pair[1].at));
    let you = app.engine.audit_log(&today(Some("operator"), None)).await.unwrap();
    assert!(you.rows.iter().all(|row| row.actor == "operator"));
    assert_eq!(you.total, page.counts.operator);
    let strategies = app.engine.audit_log(&today(None, Some("strategies"))).await.unwrap();
    let events: Vec<&str> = strategies.rows.iter().map(|row| row.event.as_str()).collect();
    assert!(events.contains(&"strategy.added") && events.contains(&"strategy_alert.added"), "{events:?}");
    assert!(events.iter().all(|event| event.starts_with("strategy")), "{events:?}");
    let messages = app.engine.audit_log(&today(None, Some("messages"))).await.unwrap();
    assert!(messages.rows.iter().all(|row| row.event.starts_with("alert.") || row.event.starts_with("decision.")));
    let yesterday = AuditQuery { day: Some(date(2026, 12, 13)), ..AuditQuery::default() };
    assert!(app.engine.audit_log(&yesterday).await.unwrap().rows.is_empty());
    let all_days = app.engine.audit_log(&AuditQuery { all_days: true, ..AuditQuery::default() }).await.unwrap();
    assert_eq!((all_days.day, all_days.total), (None, page.total));
    // The day picker starts at the first entry: this test's first, today.
    assert_eq!(all_days.first_at, all_days.rows.last().map(|row| row.at));
    assert_eq!(page.first_at, all_days.first_at);
    app.stop().await;
}
