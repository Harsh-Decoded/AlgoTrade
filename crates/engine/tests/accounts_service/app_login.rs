//! Brief ALG-25 (decision 0051, rules J1-J11): the logins the app makes by itself to an account with "Log in with: Key
//! and secret" and "Log in by itself" on. Each test adds the account with your first login on Monday 14 Dec 2026, then
//! moves the test clock.

use engine::accounts::{AppLoginState, AppLoginView};

use super::*;

const SAID_NO: &str = "Invalid App Key or Secret Key";

/// The account CLIENT-01, added on Monday at 16:18 with your own login and the switch on, and the events from then on.
async fn start() -> (Harness, Uuid, broadcast::Receiver<EngineEvent>) {
    let h = Harness::start(ist(monday(), 16, 18)).await;
    let request = AddAccount { log_in_by_itself: true, ..h.key_request("CLIENT-01", INVESTOR, INVESTOR.secret) };
    h.accounts.add(request).await.unwrap();
    let id = h.wait_for("added", |s| !s.accounts.is_empty()).await.accounts[0].account_id;
    let events = h.bus.subscribe();
    (h, id, events)
}

/// The same, logged in by the app on Tuesday at 08:25.
async fn start_logged_in() -> (Harness, Uuid, broadcast::Receiver<EngineEvent>) {
    let (h, id, events) = start().await;
    h.clock.set(ist(tuesday(), 8, 25));
    logged_in_at(&h, ist(tuesday(), 8, 25)).await;
    (h, id, events)
}

/// What the app is doing about the account's login; the account is not there yet just after a restart.
fn app_login(status: &AccountsStatus) -> Option<&AppLoginView> {
    status.accounts.first().and_then(|account| account.app_login.as_ref())
}

fn state(status: &AccountsStatus) -> Option<&AppLoginState> {
    app_login(status).map(|app_login| &app_login.state)
}

async fn logged_in_at(h: &Harness, at: Timestamp) -> AccountsStatus {
    h.wait_for("logged in", |s| {
        s.accounts.first().is_some_and(|a| a.state == AccountState::LoggedIn && a.logged_in_at == Some(at))
    })
    .await
}

/// Waits until the last try failed for a reason that may pass and the next one is set.
async fn trying(h: &Harness, next_try: Timestamp) -> AccountsStatus {
    h.wait_for(
        "trying",
        |s| matches!(state(s), Some(AppLoginState::Trying { next_try_at: Some(at), .. }) if *at == next_try),
    )
    .await
}

/// The alerts since the last call, as "title | text".
fn alerts(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<String> {
    let mut alerts = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::Notice { title, text, .. } = event {
            alerts.push(format!("{title} | {text}"));
        }
    }
    alerts
}

/// Moves the clock on and gives the service time to do anything that is due.
async fn nothing_at(h: &Harness, at: Timestamp) {
    h.clock.set(at);
    tokio::time::sleep(Duration::from_millis(150)).await;
}

async fn session_log(h: &Harness) -> Vec<String> {
    sqlx::query_scalar("SELECT event || ': ' || detail FROM broker_session_event ORDER BY event_id")
        .fetch_all(&h.pool)
        .await
        .unwrap()
}

fn edit(h: &Harness, id: Uuid, login_method: &str, log_in_by_itself: bool) -> EditAccount {
    EditAccount {
        account_id: id,
        name: "CLIENT-01".to_owned(),
        server: h.fake.server_address(),
        api_version: None,
        login_method: Some(login_method.to_owned()),
        log_in_by_itself: Some(log_in_by_itself),
        key: None,
        secret: None,
        return_url: RETURN_URL.to_owned(),
        algo: None,
    }
}

#[tokio::test]
async fn j2_j10_at_08_25_the_app_logs_in_without_a_press_and_the_records_say_so() {
    let (h, _, mut events) = start().await;
    let yours = h.accounts.status().last_login.expect("your login's outcome");
    assert!(!h.accounts.status().accounts[0].logged_in_by_app, "the first login was yours");

    h.clock.set(ist(tuesday(), 8, 10));
    let early = h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    let scheduled = AppLoginView { next_at: ist(tuesday(), 8, 25), state: AppLoginState::Scheduled };
    assert_eq!(app_login(&early), Some(&scheduled));
    assert_eq!(early.light.text, "Broker: CLIENT-01 logs in at 08:25 IST");
    assert_eq!(early.light.level, LightLevel::Warn);

    h.clock.set(ist_s(tuesday(), 8, 25, 0));
    let status = logged_in_at(&h, ist(tuesday(), 8, 25)).await;
    assert!(status.accounts[0].logged_in_by_app);
    assert_eq!(status.light.text, "Broker: CLIENT-01 logged in today at 08:25:00 IST");
    assert_eq!(state(&status), Some(&AppLoginState::Scheduled), "nothing to do before the next trading day");
    assert!(app_login(&status).unwrap().next_at > ist(tuesday(), 23, 59));
    assert_eq!(status.last_login, Some(yours), "no dialog hears of the app's login");
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2);
    assert_eq!(alerts(&mut events), Vec::<String>::new(), "none for a login that worked (J9)");

    let log = session_log(&h).await;
    assert_eq!(
        log[log.len() - 2..],
        [
            "broker_login.started: for CLIENT-01; with the key and secret; by AlgoTrade, the 08:25 login",
            "broker_login.finished: client PRETEND01, investor key; session for today",
        ]
    );
    let history = h.accounts.history().await.unwrap();
    assert_eq!(history[0].detail, "client PRETEND01; session for today; by AlgoTrade, the 08:25 login");
    let actors: Vec<String> =
        sqlx::query_scalar("SELECT actor::text FROM audit_event WHERE event = 'broker.logged_in' ORDER BY audit_id")
            .fetch_all(&h.pool)
            .await
            .unwrap();
    assert_eq!(actors, ["operator", "system"]);
    for text in [h.audit_text().await, h.log_text().await] {
        for secret in [INVESTOR.key, INVESTOR.secret, "pretend-session-"] {
            assert!(!text.contains(secret), "no {secret} in the records");
        }
    }
    h.stop().await;
}

#[tokio::test]
async fn j2_a_session_made_before_08_25_counts_for_the_day_and_08_25_makes_none() {
    let (h, id, _) = start().await;
    h.clock.set(ist(tuesday(), 8, 5));
    h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    h.accounts.log_in(id).await.unwrap();
    let status = logged_in_at(&h, ist(tuesday(), 8, 5)).await;
    let next = AppLoginView { next_at: ist(status.next_trading_day, 8, 25), state: AppLoginState::Scheduled };
    assert!(status.next_trading_day > tuesday());
    assert_eq!(app_login(&status), Some(&next), "not today's 08:25");
    nothing_at(&h, ist(tuesday(), 8, 25)).await;
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2, "Monday's and yours at 08:05");
    h.stop().await;
}

#[tokio::test]
async fn j2_opened_later_the_app_uses_the_days_session_or_logs_in() {
    let (mut h, _, mut events) = start_logged_in().await;
    h.clock.set(ist(tuesday(), 11, 5));
    h.restart().await;
    let status = logged_in_at(&h, ist(tuesday(), 8, 25)).await;
    h.wait_logged("broker_session.restored").await;
    assert!(status.accounts[0].logged_in_by_app, "still known after a restart (J10)");
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2, "the session saved that morning is used");

    // closed over 08:25 of the next trading day, opened at 11:05
    h.accounts.stop().await;
    let thursday = date(2026, 12, 17);
    h.clock.set(ist(thursday, 11, 5));
    h.restart().await;
    logged_in_at(&h, ist(thursday, 11, 5)).await;
    assert_eq!(h.fake.interactive_stats().sessions_opened, 3);
    assert!(h.log_text().await.contains("with the key and secret; by AlgoTrade, the app was opened"));
    assert_eq!(alerts(&mut events), Vec::<String>::new(), "no reminder when the app opens (J9)");
    h.stop().await;
}

#[tokio::test]
async fn j1_j2_no_login_on_a_day_without_trading_or_after_15_45() {
    let (h, _, _) = start_logged_in().await;
    h.fake.end_interactive_sessions();
    nothing_at(&h, ist(tuesday(), 16, 0)).await;
    let saturday = date(2026, 12, 19);
    nothing_at(&h, ist(saturday, 11, 0)).await;
    let status = h.wait_for("a Saturday", |s| matches!(s.accounts[0].state, AccountState::NoLoginNeeded { .. })).await;
    assert_eq!(status.light.text, "Broker: CLIENT-01: no trading today; the next login is on Mon 21 Dec at 08:25 IST");
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2);
    h.stop().await;
}

#[tokio::test]
async fn j3_j9_an_ended_session_is_back_at_the_next_check_with_one_alert() {
    let (h, _, mut events) = start_logged_in().await;
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 20));
    let status = logged_in_at(&h, ist(tuesday(), 11, 20)).await;
    assert!(status.accounts[0].logged_in_by_app);
    assert_eq!(
        alerts(&mut events),
        ["The broker ended CLIENT-01’s session at 11:20:00 IST | AlgoTrade logged in again at 11:20:00."]
    );
    let log = h.logged().await;
    assert_eq!(log[log.len() - 3..], ["broker_session.ended", "broker_login.started", "broker_login.finished"]);
    assert!(h.log_text().await.contains("by AlgoTrade, the broker ended the session"));
    h.stop().await;
}

#[tokio::test]
async fn j5_a_login_without_an_answer_is_tried_again_with_growing_waits_and_logged_once() {
    let (h, _, mut events) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::TooManyRequests, 2);
    h.fake.fail_next(Call::HostLookup, Failure::Status(500), 1);
    h.clock.set(ist(tuesday(), 8, 25));
    let status = trying(&h, ist_s(tuesday(), 8, 25, 1)).await;
    let cause = Some("The broker’s server has an error".to_owned());
    let next_try_at = Some(ist_s(tuesday(), 8, 25, 1));
    assert_eq!(state(&status), Some(&AppLoginState::Trying { under_way: false, cause, next_try_at }));
    assert_eq!(status.light.text, "Broker: CLIENT-01 needs today’s login; next try 08:25:01");
    assert!(status.login.is_none(), "the buttons stay enabled (J8)");

    h.clock.advance(SignedDuration::from_secs(1));
    trying(&h, ist_s(tuesday(), 8, 25, 3)).await;
    h.clock.advance(SignedDuration::from_secs(2));
    trying(&h, ist_s(tuesday(), 8, 25, 7)).await;
    h.clock.advance(SignedDuration::from_secs(4));
    logged_in_at(&h, ist_s(tuesday(), 8, 25, 7)).await;
    let log = h.logged().await;
    let count = |event: &str| log.iter().filter(|e| *e == event).count();
    assert_eq!(count("broker_login.started"), 2, "yours and the app's, whatever its tries: {log:?}");
    assert_eq!(count("broker_login.failed"), 2, "a reason is written once: {log:?}");
    let text = h.log_text().await;
    assert!(text.contains("session login: the broker answered “too many requests”; AlgoTrade keeps trying"), "{text}");
    assert_eq!(alerts(&mut events), Vec::<String>::new(), "none before 08:45");
    h.stop().await;
}

#[tokio::test]
async fn j9_the_reminders_say_that_the_app_keeps_trying() {
    let (h, _, mut events) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1000);
    h.clock.set(ist(tuesday(), 8, 25));
    trying(&h, ist_s(tuesday(), 8, 25, 1)).await;
    h.clock.set(ist(tuesday(), 8, 45));
    trying(&h, ist_s(tuesday(), 8, 45, 2)).await;
    let why = "The broker’s server has an error. AlgoTrade keeps trying.";
    assert_eq!(alerts(&mut events), [format!("Log in to CLIENT-01 before 09:15 | {why}")]);
    h.clock.set(ist(tuesday(), 9, 15));
    let status = trying(&h, ist_s(tuesday(), 9, 15, 4)).await;
    assert_eq!(alerts(&mut events), [format!("CLIENT-01 is not logged in and the market is open | {why}")]);
    assert_eq!(
        (status.light.level, status.light.text.as_str()),
        (LightLevel::Error, "Broker: CLIENT-01 is not logged in and the market is open; next try 09:15:04")
    );
    // no try after the close
    nothing_at(&h, ist(tuesday(), 15, 45)).await;
    let tries = h.fake.interactive_stats().host_lookups;
    nothing_at(&h, ist(tuesday(), 15, 50)).await;
    assert_eq!(h.fake.interactive_stats().host_lookups, tries);
    h.stop().await;
}

#[tokio::test]
async fn j9_a_first_try_that_fails_with_the_market_open_alerts_at_once() {
    let (mut h, _, mut events) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.accounts.stop().await;
    h.clock.set(ist(tuesday(), 11, 5));
    h.restart().await;
    trying(&h, ist_s(tuesday(), 11, 5, 1)).await;
    let said = "CLIENT-01 is not logged in and the market is open | The broker’s server has an error. AlgoTrade keeps \
                trying.";
    assert_eq!(alerts(&mut events), [said]);
    h.clock.advance(SignedDuration::from_secs(1));
    logged_in_at(&h, ist_s(tuesday(), 11, 5, 1)).await;

    // a session that ended and a new login that gets no answer: one alert for both
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 20));
    trying(&h, ist_s(tuesday(), 11, 20, 1)).await;
    let said = "The broker ended CLIENT-01’s session at 11:20:00 IST | The broker’s server has an error. Nothing can \
                trade on CLIENT-01. AlgoTrade keeps trying.";
    assert_eq!(alerts(&mut events), [said]);
    h.stop().await;
}

#[tokio::test]
async fn j6_a_refused_login_is_tried_once_until_the_next_08_25_or_your_press() {
    let (h, id, mut events) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Refused(SAID_NO), 1);
    h.clock.set(ist(tuesday(), 8, 25));
    let status = h.wait_for("refused", |s| matches!(state(s), Some(AppLoginState::Refused { .. }))).await;
    let Some(AppLoginState::Refused { at, refusal }) = state(&status) else { unreachable!() };
    assert_eq!((*at, refusal.reason.as_str()), (ist(tuesday(), 8, 25), SAID_NO));
    assert!(refusal.by_broker && refusal.in_edit);
    assert_eq!(status.light.text, "Broker: CLIENT-01’s login was refused at 08:25:00 IST");
    let next = app_login(&status).unwrap().next_at;
    let next_day = next.to_zoned_datetime(domain::market_time::market_time_zone()).strftime("%a %-d %b");
    assert_eq!(
        alerts(&mut events),
        [format!(
            "The broker refused CLIENT-01’s login | “{SAID_NO}”. Check the key and secret. AlgoTrade tries again only \
             when you open it again, or on {next_day} at 08:25 IST."
        )]
    );
    let tries = h.fake.interactive_stats().host_lookups;
    nothing_at(&h, ist(tuesday(), 8, 46)).await;
    assert_eq!(h.fake.interactive_stats().host_lookups, tries, "exactly one try");
    assert_eq!(
        alerts(&mut events),
        ["Log in to CLIENT-01 before 09:15 | The broker ended yesterday’s session. Log in from Client accounts or \
          Interactive API."],
        "the reminder stays, whatever the reason"
    );

    h.accounts.log_in(id).await.unwrap();
    let status = logged_in_at(&h, ist(tuesday(), 8, 46)).await;
    assert!(!status.accounts[0].logged_in_by_app, "yours");
    assert_eq!(state(&status), Some(&AppLoginState::Scheduled), "and the app takes over again");
    h.stop().await;
}

#[tokio::test]
async fn j6_a_refused_login_is_made_again_at_the_next_08_25() {
    let (h, _, _) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Refused(SAID_NO), 1);
    h.clock.set(ist(tuesday(), 8, 25));
    let status = h.wait_for("refused", |s| matches!(state(s), Some(AppLoginState::Refused { .. }))).await;
    let next = app_login(&status).unwrap().next_at;
    h.clock.set(next);
    logged_in_at(&h, next).await;
    h.stop().await;
}

#[tokio::test]
async fn j4_the_third_ended_session_in_10_minutes_stops_the_app_until_you_press_log_in() {
    let (h, id, mut events) = start_logged_in().await;
    for minute in [20, 24] {
        h.fake.end_interactive_sessions();
        h.clock.set(ist(tuesday(), 11, minute));
        logged_in_at(&h, ist(tuesday(), 11, minute)).await;
    }
    alerts(&mut events);
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 29));
    let third = ist(tuesday(), 11, 29);
    let status = h.wait_for("stopped", |s| state(s) == Some(&AppLoginState::Stopped { at: third })).await;
    assert!(matches!(status.accounts[0].state, AccountState::Ended { .. }));
    assert_eq!(status.light.text, "Broker: the broker ended CLIENT-01’s session at 11:29:00 IST");
    assert_eq!(
        alerts(&mut events),
        ["The broker ended CLIENT-01’s session 3 times in 10 minutes | Probably another program or PC uses its key. \
          AlgoTrade has stopped logging in."]
    );
    let log = session_log(&h).await;
    assert_eq!(log.last().unwrap(), "broker_login.stopped: the 3rd ended session in 10 minutes");
    let opened = h.fake.interactive_stats().sessions_opened;
    nothing_at(&h, ist(tuesday(), 11, 31)).await;
    assert_eq!(h.fake.interactive_stats().sessions_opened, opened, "the app has stopped");

    h.accounts.log_in(id).await.unwrap();
    logged_in_at(&h, ist(tuesday(), 11, 31)).await;
    for minute in [32, 33] {
        h.fake.end_interactive_sessions();
        h.clock.set(ist(tuesday(), 11, minute));
        let status = logged_in_at(&h, ist(tuesday(), 11, minute)).await;
        assert!(status.accounts[0].logged_in_by_app, "your press starts the count again");
    }
    alerts(&mut events);
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 34));
    h.wait_for("stopped again", |s| matches!(state(s), Some(AppLoginState::Stopped { .. }))).await;
    let said = alerts(&mut events);
    assert!(
        matches!(&said[..], [one] if one.starts_with("The broker ended CLIENT-01’s session 3 times")),
        "each stop alerts, also within 10 minutes of the last: {said:?}"
    );
    h.stop().await;
}

#[tokio::test]
async fn j7_log_out_holds_until_the_app_opens_again_and_stops_the_tries() {
    let (mut h, id, mut events) = start_logged_in().await;
    nothing_at(&h, ist(tuesday(), 12, 5)).await;
    let status = h.accounts.log_out(id).await.unwrap();
    assert_eq!(state(&status), Some(&AppLoginState::LoggedOut { at: ist(tuesday(), 12, 5) }));
    assert_eq!(status.light.text, "Broker: CLIENT-01 is not logged in and the market is open; you logged out");
    nothing_at(&h, ist(tuesday(), 12, 30)).await;
    assert_eq!(h.accounts.status().accounts[0].state, AccountState::LogInNeeded);
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2);
    assert_eq!(alerts(&mut events), Vec::<String>::new());

    // opened again: the app logs in; the broker then ends the session and gives no answer
    h.restart().await;
    logged_in_at(&h, ist(tuesday(), 12, 30)).await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1000);
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 12, 40));
    trying(&h, ist_s(tuesday(), 12, 40, 1)).await;
    let status = h.accounts.log_out(id).await.unwrap();
    assert_eq!(state(&status), Some(&AppLoginState::LoggedOut { at: ist(tuesday(), 12, 40) }));
    assert_eq!(status.accounts[0].state, AccountState::LogInNeeded, "the ended session is not shown any more");
    let tries = h.fake.interactive_stats().host_lookups;
    nothing_at(&h, ist(tuesday(), 12, 50)).await;
    assert_eq!(h.fake.interactive_stats().host_lookups, tries, "Log out stopped the tries");
    assert_eq!(session_log(&h).await.last().unwrap(), "broker_session.logged_out: you logged out");
    h.stop().await;
}

#[tokio::test]
async fn j7_log_out_before_08_25_holds_until_the_next_trading_day() {
    let (h, id, _) = start().await;
    h.clock.set(ist(tuesday(), 8, 5));
    h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    h.accounts.log_in(id).await.unwrap();
    logged_in_at(&h, ist(tuesday(), 8, 5)).await;
    let status = h.accounts.log_out(id).await.unwrap();
    let next = ist(status.next_trading_day, 8, 25);
    assert!(status.next_trading_day > tuesday());
    let out = AppLoginView { next_at: next, state: AppLoginState::LoggedOut { at: ist(tuesday(), 8, 5) } };
    assert_eq!(app_login(&status), Some(&out), "as the Log out dialog said");
    nothing_at(&h, ist(tuesday(), 8, 25)).await;
    nothing_at(&h, ist(tuesday(), 11, 0)).await;
    assert_eq!(h.fake.interactive_stats().sessions_opened, 2, "Monday's and yours");
    h.clock.set(next);
    logged_in_at(&h, next).await;
    h.stop().await;
}

#[tokio::test]
async fn j7_log_out_drops_the_try_that_is_under_way() {
    let (h, id, _) = start_logged_in().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Delay(Duration::from_millis(500)), 1);
    h.fake.end_interactive_sessions();
    h.clock.set(ist(tuesday(), 11, 20));
    let under_way = |s: &AccountsStatus| matches!(state(s), Some(AppLoginState::Trying { under_way: true, .. }));
    h.wait_for("the app's try", under_way).await;
    while h.fake.failures_waiting(Call::InteractiveSession) > 0 {
        tokio::time::sleep(Duration::from_millis(5)).await; // until its session login waits for the answer
    }
    let status = h.accounts.log_out(id).await.unwrap();
    assert_eq!(state(&status), Some(&AppLoginState::LoggedOut { at: ist(tuesday(), 11, 20) }));
    tokio::time::sleep(Duration::from_millis(800)).await; // the broker's answer comes and counts for nothing
    let status = h.accounts.status();
    assert_eq!(state(&status), Some(&AppLoginState::LoggedOut { at: ist(tuesday(), 11, 20) }));
    assert_eq!(status.accounts[0].state, AccountState::LogInNeeded);
    h.stop().await;
}

#[tokio::test]
async fn j8_your_press_of_log_in_drops_the_apps_try_and_yours_is_made() {
    let (h, id, _) = start().await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Delay(Duration::from_secs(1)), 1);
    h.clock.set(ist(tuesday(), 8, 25));
    let under_way = AppLoginState::Trying { under_way: true, cause: None, next_try_at: None };
    let status = h.wait_for("the app's try", |s| state(s) == Some(&under_way)).await;
    assert_eq!(status.light.text, "Broker: CLIENT-01 needs today’s login; logging in");
    h.wait_stats("the host lookup", |s| s.host_lookups == 2).await;
    while h.fake.failures_waiting(Call::InteractiveSession) > 0 {
        tokio::time::sleep(Duration::from_millis(5)).await; // until its session login waits for the answer
    }

    let started = h.accounts.log_in(id).await.unwrap();
    assert!(started.status.login.is_some(), "your login is under way");
    let status = logged_in_at(&h, ist(tuesday(), 8, 25)).await;
    assert!(!status.accounts[0].logged_in_by_app);
    assert_eq!(state(&status), Some(&AppLoginState::Scheduled), "the app's try is dropped");
    tokio::time::sleep(Duration::from_millis(1200)).await; // the broker's answer to the app's try comes
    assert!(!h.accounts.status().accounts[0].logged_in_by_app, "and counts for nothing");
    let finished = h.logged().await.iter().filter(|e| *e == "broker_login.finished").count();
    assert_eq!(finished, 2, "Monday's and yours");
    h.stop().await;
}

/// The names of the accounts whose logins started after the first `skip` lines of the session log.
async fn logins_started(h: &Harness, skip: usize) -> Vec<String> {
    let log = session_log(h).await;
    let started = log[skip..].iter().filter_map(|line| line.strip_prefix("broker_login.started: for "));
    started.map(|line| line.split(';').next().unwrap_or_default().to_owned()).collect()
}

#[tokio::test]
async fn j1_j8_every_account_gets_its_login_one_after_another_the_longest_waiting_first() {
    let (h, _, _) = start().await;
    for (name, key, client) in [("CLIENT-02", DEALER, "PRETEND02"), ("CLIENT-03", ONE_CLIENT_DEALER, "PRETEND03")] {
        let request = AddAccount { log_in_by_itself: true, ..h.key_request(name, key, key.secret) };
        let login_id = h.accounts.add(request).await.unwrap().status.login.unwrap().login_id;
        let asked = |s: &AccountsStatus| {
            s.login.as_ref().is_some_and(|login| matches!(login.stage, LoginStage::PickClient { .. }))
        };
        h.wait_for("the client choice", asked).await;
        h.accounts.pick_client(login_id, client.to_owned()).await.unwrap();
    }
    let before = session_log(&h).await.len();

    // the first account's login gets no answer; the second's takes longer than the first's wait of 1 second
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.fake.fail_next(Call::InteractiveSession, Failure::Delay(Duration::from_secs(1)), 1);
    h.clock.set(ist(tuesday(), 8, 25));
    while h.fake.failures_waiting(Call::InteractiveSession) > 0 {
        tokio::time::sleep(Duration::from_millis(5)).await; // until the second's session login waits for the answer
    }
    h.fake.fail_next(Call::InteractiveSession, Failure::TooManyRequests, 1);
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.clock.advance(SignedDuration::from_secs(5));
    let try_of = |s: &AccountsStatus, name: &str| {
        let account = s.accounts.iter().find(|a| a.name == name).unwrap();
        match account.app_login.as_ref().map(|login| login.state.clone()) {
            Some(AppLoginState::Trying { cause: Some(cause), next_try_at: Some(at), .. }) => Some((cause, at)),
            _ => None,
        }
    };
    let both = |s: &AccountsStatus| {
        let after = |name: &str| try_of(s, name).is_some_and(|(_, at)| at > ist_s(tuesday(), 8, 25, 5));
        after("CLIENT-01") && after("CLIENT-03")
    };
    let status = h.wait_for("the third's first try and the first's second", both).await;
    let of = |name: &str| try_of(&status, name).unwrap();
    // the broker's first answer went to the third account, which had not had a try yet
    let first_answer = "The broker answers “too many requests”".to_owned();
    assert_eq!(of("CLIENT-03"), (first_answer, ist_s(tuesday(), 8, 25, 6)));
    assert_eq!(of("CLIENT-01"), ("The broker’s server has an error".to_owned(), ist_s(tuesday(), 8, 25, 7)));
    assert_eq!(logins_started(&h, before).await, ["CLIENT-01", "CLIENT-02", "CLIENT-03"]);
    h.clock.advance(SignedDuration::from_secs(5));
    let all = |s: &AccountsStatus| s.accounts.iter().all(|a| a.state == AccountState::LoggedIn && a.logged_in_by_app);
    h.wait_for("every account logged in", all).await;
    assert_eq!(h.fake.interactive_stats().sessions_opened, 6, "the three first logins and one each on Tuesday");
    h.stop().await;
}

#[tokio::test]
async fn j8_the_app_waits_for_a_login_you_started_on_the_brokers_page() {
    let (h, _, _) = start().await;
    h.clock.set(ist(tuesday(), 8, 24));
    let page = window(h.accounts.add(h.request("CLIENT-02", DEALER, DEALER.secret)).await.unwrap());
    nothing_at(&h, ist(tuesday(), 8, 26)).await;
    assert_eq!(h.accounts.status().accounts[0].state, AccountState::LogInNeeded, "one login at a time (B7)");
    h.accounts.cancel_login(page.login_id, CancelReason::WindowClosed).await.unwrap();
    logged_in_at(&h, ist(tuesday(), 8, 26)).await;
    h.stop().await;
}

#[tokio::test]
async fn j5_j6_after_your_own_failed_login_the_app_goes_on_only_if_it_may_pass() {
    let (h, id, mut events) = start_logged_in().await;
    h.accounts.log_out(id).await.unwrap();
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.accounts.log_in(id).await.unwrap();
    let status = trying(&h, ist_s(tuesday(), 8, 25, 1)).await;
    assert!(matches!(status.last_login.as_ref().map(|o| &o.result), Some(LoginResult::Failed { .. })), "your dialog");
    h.clock.advance(SignedDuration::from_secs(1));
    let status = logged_in_at(&h, ist_s(tuesday(), 8, 25, 1)).await;
    assert!(status.accounts[0].logged_in_by_app);
    assert!(h.log_text().await.contains("by AlgoTrade, after the login you started"));

    h.accounts.log_out(id).await.unwrap();
    h.fake.fail_next(Call::InteractiveSession, Failure::Refused(SAID_NO), 1);
    h.accounts.log_in(id).await.unwrap();
    h.wait_for("refused", |s| matches!(state(s), Some(AppLoginState::Refused { .. }))).await;
    let tries = h.fake.interactive_stats().host_lookups;
    nothing_at(&h, ist(tuesday(), 8, 30)).await;
    assert_eq!(h.fake.interactive_stats().host_lookups, tries, "the same login is not sent again");
    assert_eq!(alerts(&mut events), Vec::<String>::new(), "your dialog said why");
    h.stop().await;
}

#[tokio::test]
async fn j5_j6_your_failed_login_counts_too_while_yesterdays_session_is_still_there() {
    // open overnight, yesterday's session is there until the first check at 08:30; yours is under way at 08:25
    for (answer, goes_on) in [(Failure::Status(503), true), (Failure::Refused(SAID_NO), false)] {
        let (h, id, mut events) = start().await;
        h.clock.set(ist(tuesday(), 8, 24));
        h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
        h.fake.fail_next(Call::HostLookup, Failure::Delay(Duration::from_secs(2)), 1);
        h.fake.fail_next(Call::InteractiveSession, answer, 1);
        h.accounts.log_in(id).await.unwrap();
        h.clock.set(ist(tuesday(), 8, 26));
        if goes_on {
            trying(&h, ist_s(tuesday(), 8, 26, 1)).await;
            h.clock.advance(SignedDuration::from_secs(1));
            logged_in_at(&h, ist_s(tuesday(), 8, 26, 1)).await;
        } else {
            h.wait_for("refused", |s| matches!(state(s), Some(AppLoginState::Refused { .. }))).await;
            let tries = h.fake.interactive_stats().host_lookups;
            nothing_at(&h, ist(tuesday(), 8, 27)).await;
            assert_eq!(h.fake.interactive_stats().host_lookups, tries, "the same login is not sent again");
        }
        assert_eq!(alerts(&mut events), Vec::<String>::new(), "your dialog said why");
        h.stop().await;
    }
}

#[tokio::test]
async fn j3_a_page_read_that_finds_the_session_ended_brings_the_apps_login_at_once() {
    let (h, id, mut events) = start_logged_in().await;
    h.accounts.keep_reading(id);
    h.wait_reads(id, "the first book read", |r| r.orders.is_some()).await;
    h.fake.end_interactive_sessions();
    h.watch_and_advance(id, 10);
    let status = logged_in_at(&h, ist_s(tuesday(), 8, 25, 10)).await;
    assert!(status.accounts[0].logged_in_by_app);
    assert_eq!(
        alerts(&mut events),
        ["The broker ended CLIENT-01’s session at 08:25:10 IST | AlgoTrade logged in again at 08:25:10."]
    );
    h.stop().await;
}

#[tokio::test]
async fn j1_j11_with_the_switch_off_or_on_the_brokers_page_every_login_is_yours() {
    let (h, id, mut events) = start().await;
    assert!(h.accounts.edit(edit(&h, id, "key_and_secret", false)).await.unwrap().is_none(), "no login needed");
    let status = h.accounts.status();
    assert!(!status.accounts[0].log_in_by_itself && status.accounts[0].app_login.is_none());
    assert_eq!(h.accounts.history().await.unwrap()[0].detail, "log in by itself: on to off");
    let saved: bool =
        sqlx::query_scalar("SELECT log_in_by_itself FROM client_account").fetch_one(&h.pool).await.unwrap();
    assert!(!saved);
    nothing_at(&h, ist(tuesday(), 8, 46)).await;
    let status = h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    assert_eq!(status.light.text, "Broker: CLIENT-01 needs today’s login; the market opens at 09:15 IST");
    assert_eq!(h.fake.interactive_stats().sessions_opened, 1);
    assert_eq!(
        alerts(&mut events),
        ["Log in to CLIENT-01 before 09:15 | The broker ended yesterday’s session. Log in from Client accounts or \
          Interactive API."]
    );

    // the switch counts only with the key and secret
    h.accounts.edit(edit(&h, id, "broker_page", true)).await.unwrap();
    nothing_at(&h, ist(tuesday(), 9, 0)).await;
    assert!(h.accounts.status().accounts[0].app_login.is_none());
    assert_eq!(h.fake.interactive_stats().sessions_opened, 1);
    h.stop().await;
}

#[tokio::test]
async fn j11_turned_on_the_app_logs_in_at_once_and_turned_off_it_stops_trying() {
    let (h, id, _) = start().await;
    h.accounts.edit(edit(&h, id, "key_and_secret", false)).await.unwrap();
    nothing_at(&h, ist(tuesday(), 10, 0)).await;
    h.fake.fail_next(Call::InteractiveSession, Failure::Status(503), 1);
    h.accounts.edit(edit(&h, id, "key_and_secret", true)).await.unwrap();
    trying(&h, ist_s(tuesday(), 10, 0, 1)).await;
    h.accounts.edit(edit(&h, id, "key_and_secret", false)).await.unwrap();
    let tries = h.fake.interactive_stats().host_lookups;
    nothing_at(&h, ist(tuesday(), 10, 5)).await;
    assert_eq!(h.fake.interactive_stats().host_lookups, tries);

    h.accounts.edit(edit(&h, id, "key_and_secret", true)).await.unwrap();
    logged_in_at(&h, ist(tuesday(), 10, 5)).await;
    assert!(h.log_text().await.contains("by AlgoTrade, “Log in by itself” was turned on"));

    // turned on before 08:25, the login is the day's
    let next = ist(h.accounts.status().next_trading_day, 8, 25);
    h.clock.set(next.checked_sub(SignedDuration::from_mins(20)).unwrap());
    h.wait_for("a new day", |s| s.accounts[0].state == AccountState::LogInNeeded).await;
    h.accounts.edit(edit(&h, id, "key_and_secret", false)).await.unwrap();
    h.accounts.edit(edit(&h, id, "key_and_secret", true)).await.unwrap();
    h.clock.set(next);
    logged_in_at(&h, next).await;
    let started = session_log(&h).await.into_iter().rfind(|line| line.starts_with("broker_login.started")).unwrap();
    assert!(started.ends_with("by AlgoTrade, the 08:25 login"), "{started}");
    h.stop().await;
}

#[tokio::test]
async fn j6_a_key_that_logs_in_as_another_client_is_refused_by_the_app() {
    let (h, _, mut events) = start().await;
    sqlx::query("UPDATE client_account SET client_code = 'DEMO412'").execute(&h.pool).await.unwrap();
    let mut h = h;
    h.accounts.stop().await;
    h.clock.set(ist(tuesday(), 8, 25));
    h.restart().await;
    let status = h.wait_for("refused", |s| matches!(state(s), Some(AppLoginState::Refused { .. }))).await;
    let Some(AppLoginState::Refused { refusal, .. }) = state(&status) else { unreachable!() };
    assert!(!refusal.by_broker);
    assert_eq!(h.fake.interactive_stats().logouts, 1, "the session of the other client is logged out");
    let said = alerts(&mut events);
    assert!(
        said[0].starts_with(
            "CLIENT-01’s login cannot be used | The key logs in as client PRETEND01, not DEMO412. Check the key and \
             secret. AlgoTrade tries again only when you open it again, or on "
        ),
        "{said:?}"
    );
    h.stop().await;
}

#[tokio::test]
async fn j11_an_account_saved_before_alg_25_logs_in_by_itself() {
    let database = format!("trading_test_{}", Uuid::new_v4().simple());
    let mut admin = admin().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {database}"))).execute(&mut admin).await.unwrap();
    let pool = PgPoolOptions::new().max_connections(2).connect_with(db_options(&database)).await.unwrap();
    // the database as release 0.3.9 left it, with one account
    sqlx::migrate!("./migrations").run_to(12, &pool).await.unwrap();
    let insert = "INSERT INTO client_account (account_id, name, provider, server_url, return_url, client_code, \
                  key_kind, api_version, login_method) VALUES ($1, $2, 'xts', 'https://xts.examplebroker.in', $3, \
                  'DEMO101', 'dealer', 'interactive_1.0.1', 'key_and_secret')";
    sqlx::query(insert).bind(Uuid::new_v4()).bind("CLIENT-01").bind(RETURN_URL).execute(&pool).await.unwrap();

    db::migrate(&pool).await.unwrap();
    let on: bool = sqlx::query_scalar("SELECT log_in_by_itself FROM client_account").fetch_one(&pool).await.unwrap();
    assert!(on, "on from the start (PICK 156)");
    let unnamed = sqlx::query(insert).bind(Uuid::new_v4()).bind("CLIENT-02").bind(RETURN_URL).execute(&pool).await;
    assert!(unnamed.is_err(), "from 0013 on, every account saved names its switch");
    pool.close().await;
    drop_database(&mut admin, &database).await;
}
