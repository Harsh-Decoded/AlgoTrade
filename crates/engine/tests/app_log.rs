//! The App log tab and the Live log through the whole engine (brief ALG-8c rules D1 to D3): a message's lines found by
//! its decision number, the Live log's new lines since its last look, and no secret in any line. One test only: the app
//! log is one per process, written in the data folder of the first engine started. Needs `just db-up`; `just test`
//! loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::time::{Duration, Instant};

use engine::platform::logfile::read::{LevelFilter, LiveQuery, LogQuery};
use support::{TestApp, WAIT, env, message};

#[tokio::test]
async fn d1_d2_d3_a_messages_lines_are_found_by_its_number_the_live_log_shows_them_and_no_secret_shows() {
    let app = TestApp::start().await;
    let secret = env("APP_DEMO_SECRET");
    let live = app.engine.live_log(LiveQuery::default()).await.unwrap();
    assert!(live.day.is_some(), "today's file is written from the start");

    let (status, reply) = app.post(&message("DEMO", "NIFTY", "long", "11:23", &secret)).await;
    assert_eq!(status, 200, "{reply}");
    let decision_id = reply["decision_id"].as_i64().unwrap();

    // Rule D1: "D-<number>" finds the lines that carry the decision number, newest first. The lines reach the file a
    // moment after they are logged.
    let search = |text: String| LogQuery { search: Some(text), level: LevelFilter::Everything, ..LogQuery::default() };
    let deadline = Instant::now() + WAIT;
    let page = loop {
        let page = app.engine.app_log(search(format!("D-{decision_id}"))).await.unwrap();
        if page.lines.iter().any(|line| line.event.as_deref() == Some("decision.recorded")) {
            break page;
        }
        assert!(Instant::now() < deadline, "the decision's lines: {:#?}", page.lines);
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(page.lines.iter().all(|line| line.decision_id == Some(decision_id) && !line.unreadable));
    assert!(page.lines.iter().any(|line| line.event.as_deref() == Some("alert.received")), "{:#?}", page.lines);
    assert!(page.lines.windows(2).all(|pair| pair[0].offset > pair[1].offset), "newest first");
    assert_eq!(page.days.first().copied(), page.day);
    assert!(page.file.as_deref().is_some_and(|file| file.starts_with("app.")), "{:?}", page.file);
    let whole = page.whole.expect("a small file is read whole");
    assert_eq!(whole.matched, page.lines.len() as u64);
    let line = &page.lines[0];
    assert_eq!(line.mode.as_deref(), Some("paper"), "rule A2: every line shows its mode");
    let names: Vec<&str> = line.fields.iter().take(3).map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["ts", "level", "service"], "the fixed fields first (standard 8.2)");

    // Rule D2: the Live log gets the lines written since its last look, and nothing twice.
    let deadline = Instant::now() + WAIT;
    let new = loop {
        let new = app
            .engine
            .live_log(LiveQuery { day: live.day, after: Some(live.cursor), ..LiveQuery::default() })
            .await
            .unwrap();
        if new.lines.iter().any(|line| line.decision_id == Some(decision_id)) {
            break new;
        }
        assert!(Instant::now() < deadline, "the new lines: {:#?}", new.lines);
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(new.cursor > live.cursor);
    assert!(new.lines.iter().all(|line| line.offset >= live.cursor));
    let again =
        app.engine.live_log(LiveQuery { day: new.day, after: Some(new.cursor), ..LiveQuery::default() }).await.unwrap();
    assert!(again.lines.iter().all(|line| line.offset >= new.cursor), "nothing twice");

    // Rule D3: the secret code the message carried is in no line.
    let leaked = app.engine.app_log(search(secret.clone())).await.unwrap();
    assert!(leaked.lines.is_empty(), "{:#?}", leaked.lines);
    app.stop().await;
}
