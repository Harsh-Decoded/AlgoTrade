//! The alert address in the real engine (brief ALG-7 part 7b test plan; rules F3-F10, H1): the HTTPS listener with the
//! pretend certificate authority (tests/fake-acme), renewal on the test clock, the sender list and the limits. Each test
//! has its own database, ports and pretend certificate authority, whose certificates are dated by the test clock and
//! whose checks connect to the test's alert address port on 127.0.0.1. The memory key store keeps the keys; the domain
//! lookup is a fixed answer. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use engine::alert_address::view::{AddressState, AlertAddressStatus, Problem as AddressProblem};
use engine::alert_address::{AddressForm, AlertAddress, CertificateForm, SendersForm};
use engine::clock::{Clock, ManualClock};
use engine::events::EngineEvent;
use engine::market_data::status::LightLevel;
use fake_acme::FakeAcme;
use jiff::{SignedDuration, Timestamp};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::{ClientConfig, RootCertStore};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio_rustls::TlsConnector;
use uuid::Uuid;
use x509_parser::prelude::{FromDer, X509Certificate};

use support::{TestApp, env, free_port, message, notices_so_far, wait_for_notice};

const DOMAIN: &str = "alerts.yourdomain.example";
/// TradingView's four senders (rule F2), as the Setup tab lists them.
const TRADINGVIEW: [&str; 4] = ["52.89.214.238", "34.212.75.30", "54.218.53.128", "52.32.178.7"];
/// How long a test waits for a certificate try: the pretend certificate authority answers within a second or two.
const TRY_WAIT: Duration = Duration::from_secs(20);
const DAY: SignedDuration = SignedDuration::from_hours(24);

/// A started engine whose certificates come from its own pretend certificate authority, and the free port the alert
/// address takes on this PC (where the pretend checks connect).
struct Setup {
    app: TestApp,
    fake: FakeAcme,
    port: u16,
}

impl Setup {
    async fn start() -> Self {
        let fake = FakeAcme::start().await.expect("the pretend certificate authority starts");
        let app = TestApp::start_with_acme(&fake.directory_url()).await;
        let clock = Arc::clone(&app.clock);
        fake.set_time_source(move || clock.now());
        let port = free_port();
        fake.point_to(Some(SocketAddr::from(([127, 0, 0, 1], port)))).unwrap();
        Self { app, fake, port }
    }

    fn address(&self) -> &AlertAddress {
        self.app.engine.alert_address()
    }

    fn form(&self) -> AddressForm {
        AddressForm { domain: DOMAIN.into(), port: i64::from(self.port) }
    }

    /// Steps 1 and 2: the domain and the port.
    async fn save(&self) {
        self.address().save_address(self.form()).await.unwrap_or_else(|problem| panic!("{problem:?}"));
    }

    /// Saves the address and gets the first certificate, agreeing to the Subscriber Agreement.
    async fn working(&self) -> AlertAddressStatus {
        let mut events = self.app.engine.subscribe();
        self.save().await;
        self.address().get_certificate(CertificateForm { agreed: true }).await.unwrap_or_else(|p| panic!("{p:?}"));
        wait_for(self, &mut events, "working", |status| status.state == AddressState::Working).await
    }

    /// Moves the test clock (the pretend certificate authority's dates follow it).
    fn set_clock(&self, at: Timestamp) {
        self.app.set_clock(at);
    }

    async fn audit_events(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT event FROM audit_event WHERE split_part(event, '.', 1) IN ('receiver', 'certificate') \
              ORDER BY audit_id",
        )
        .fetch_all(&mut self.app.db().await)
        .await
        .unwrap()
    }

    async fn stop(self) {
        self.app.stop().await;
    }
}

/// The next published status that `matches`, waiting at most [`TRY_WAIT`].
async fn wait_for(
    setup: &Setup,
    events: &mut broadcast::Receiver<EngineEvent>,
    what: &str,
    matches: impl Fn(&AlertAddressStatus) -> bool,
) -> AlertAddressStatus {
    let address = setup.address();
    let waiting = async {
        loop {
            let status = address.status();
            if matches(&status) {
                return status;
            }
            match events.recv().await {
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => panic!("the engine stopped"),
            }
        }
    };
    tokio::time::timeout(TRY_WAIT, waiting)
        .await
        .unwrap_or_else(|_| panic!("the alert address is not {what}: {:#?}", address.status()))
}

fn problem_of<T: fmt::Debug>(result: Result<T, engine::problem::Problem>) -> (u16, String) {
    let problem = result.expect_err("the service refuses");
    (problem.status, problem.code)
}

/// Certificate dates are checked on the test clock, as the engine sees them.
struct TestTime(Arc<ManualClock>);

impl fmt::Debug for TestTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TestTime")
    }
}

impl TimeProvider for TestTime {
    fn current_time(&self) -> Option<UnixTime> {
        let seconds = u64::try_from(self.0.now().as_second()).ok()?;
        Some(UnixTime::since_unix_epoch(Duration::from_secs(seconds)))
    }
}

/// A sender that trusts only the pretend certificate authority, as TradingView trusts Let's Encrypt.
fn sender(setup: &Setup) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    for der in CertificateDer::pem_slice_iter(setup.fake.ca_pem().as_bytes()) {
        roots.add(der.unwrap()).unwrap();
    }
    // The engine's provider (known issue K-17: ring only).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ClientConfig::builder_with_details(provider, Arc::new(TestTime(Arc::clone(&setup.app.clock))))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    TlsConnector::from(Arc::new(config))
}

/// What came back over HTTPS: the status, the JSON reply and the start of the certificate that answered.
#[derive(Debug)]
struct Answer {
    status: u16,
    reply: Value,
    not_before: i64,
}

/// Sends one request to the alert address as `name`, from 127.0.0.1. An error: the connection was refused, dropped
/// or failed its handshake.
async fn send(setup: &Setup, name: &str, request: &[u8]) -> std::io::Result<Answer> {
    let stream = TcpStream::connect(("127.0.0.1", setup.port)).await?;
    let server_name = ServerName::try_from(name.to_owned()).unwrap();
    let mut tls = sender(setup).connect(server_name, stream).await?;
    let leaf = tls.get_ref().1.peer_certificates().and_then(|chain| chain.first()).expect("a certificate").clone();
    let not_before = X509Certificate::from_der(leaf.as_ref()).unwrap().1.validity().not_before.timestamp();
    tls.write_all(request).await?;
    let mut response = Vec::new();
    // The listener closes after one answer; a close without TLS's goodbye still ends the answer.
    match tls.read_to_end(&mut response).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !response.is_empty() => {}
        Err(e) => return Err(e),
    }
    let text = String::from_utf8(response).unwrap();
    let status = text.split_whitespace().nth(1).expect("an HTTP answer").parse().unwrap();
    let reply = text.split("\r\n\r\n").nth(1).unwrap_or("");
    Ok(Answer { status, reply: serde_json::from_str(reply).unwrap_or(Value::Null), not_before })
}

fn post(name: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "POST /hooks/tradingview HTTP/1.1\r\nHost: {name}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

fn senders_with_this_pc() -> SendersForm {
    SendersForm { senders: ["127.0.0.1"].into_iter().chain(TRADINGVIEW).map(str::to_owned).collect() }
}

#[tokio::test]
async fn f3_f4_gets_the_certificate_after_the_agreement_and_answers_https_for_the_domain_only() {
    let setup = Setup::start().await;
    let address = setup.address();
    let mut events = setup.app.engine.subscribe();
    let first = address.status();
    assert_eq!(first.state, AddressState::NotSet);
    assert_eq!(first.light.text, format!("TradingView: listening on this PC only (127.0.0.1:{})", setup.app.port));

    setup.save().await;
    let ready = wait_for(&setup, &mut events, "ready", |status| status.state == AddressState::Ready).await;
    assert_eq!(ready.address.as_deref(), Some("https://alerts.yourdomain.example/hooks/tradingview"));
    assert_eq!(ready.light.level, LightLevel::Off, "grey until the certificate is got (rule H1)");
    let view = address.view().await.unwrap();
    assert_eq!(
        view.terms_url, "https://letsencrypt.org/repository/",
        "Let's Encrypt's documents until the directory is read"
    );
    assert!(view.listening_since.is_some());

    // Step 5: the Subscriber Agreement comes first.
    assert_eq!(
        problem_of(address.get_certificate(CertificateForm { agreed: false }).await),
        (400, "alert_address.not_agreed".into())
    );
    address.save_senders(senders_with_this_pc()).await.unwrap();
    address.get_certificate(CertificateForm { agreed: true }).await.unwrap();
    let working = wait_for(&setup, &mut events, "working", |status| status.state == AddressState::Working).await;
    let certificate = working.certificate.expect("the certificate is shown");
    assert_eq!(certificate.domain, DOMAIN);
    assert_eq!(certificate.issuer, fake_acme::ORGANISATION);
    assert_eq!(certificate.not_after.duration_since(certificate.not_before), fake_acme::LIFETIME);
    assert_eq!(certificate.length_days, 90);
    assert_eq!(certificate.renew_from, certificate.not_before + 60 * DAY, "renewed when a third of its life is left");
    let stats = setup.fake.stats();
    assert_eq!((stats.accounts, stats.orders, stats.checks_passed, stats.certificates), (1, 1, 1, 1));
    let view = address.view().await.unwrap();
    assert!(view.agreed.is_some(), "the agreement is recorded");
    assert_eq!(view.proved_at, Some(certificate.got_at), "steps 3 and 4 are proved by the certificate");

    // The same checks as on this PC: a DEMO message is accepted over HTTPS.
    let body = message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET")).to_string();
    let answer = send(&setup, DOMAIN, &post(DOMAIN, body.as_bytes())).await.unwrap();
    assert_eq!(answer.status, 200, "{}", answer.reply);
    assert_eq!(answer.reply["result"], "accepted");
    assert_eq!(answer.not_before, certificate.not_before.as_second());
    // Rule F3: another name gets no answer, and rule F9: only POST /hooks/tradingview is served.
    assert!(send(&setup, "other.yourdomain.example", &post("other.yourdomain.example", b"{}")).await.is_err());
    let get = b"GET /hooks/tradingview HTTP/1.1\r\nHost: alerts.yourdomain.example\r\n\r\n";
    assert_eq!(send(&setup, DOMAIN, get).await.unwrap().status, 405);
    let other_path = b"POST /admin HTTP/1.1\r\nHost: alerts.yourdomain.example\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(send(&setup, DOMAIN, other_path).await.unwrap().status, 404);

    // Rule F10: every change and the certificate are audited; no key is kept in the database (rule F8, G2).
    assert_eq!(
        setup.audit_events().await,
        ["receiver.address_changed", "receiver.senders_changed", "certificate.account_made", "certificate.got"]
    );
    let mut db = setup.app.db().await;
    let written: Vec<String> = sqlx::query_scalar(
        "SELECT details::text FROM audit_event UNION ALL SELECT chain_pem FROM alert_certificate \
          UNION ALL SELECT account_url FROM acme_account",
    )
    .fetch_all(&mut db)
    .await
    .unwrap();
    assert!(written.iter().all(|text| !text.contains("PRIVATE KEY") && !text.contains("key_pkcs8")), "{written:?}");
    setup.stop().await;
}

#[tokio::test]
async fn f5_drops_a_sender_not_in_the_list_before_anything_is_read_but_lets_the_check_through_while_getting() {
    let setup = Setup::start().await;
    // TradingView's four only: this PC is not a sender, yet the pretend check from 127.0.0.1 gets through.
    let working = setup.working().await;
    assert_eq!(working.state, AddressState::Working);
    let view = setup.address().view().await.unwrap();
    assert!(view.senders_are_tradingview);
    assert_eq!((view.dropped_today.total, view.dropped_today.addresses), (0, 0));

    let body = message("DEMO", "NIFTY", "Long", "11:23", &env("APP_DEMO_SECRET")).to_string();
    assert!(send(&setup, DOMAIN, &post(DOMAIN, body.as_bytes())).await.is_err(), "dropped at the accept");
    assert!(send(&setup, DOMAIN, &post(DOMAIN, body.as_bytes())).await.is_err());
    let view = setup.address().view().await.unwrap();
    assert_eq!((view.dropped_today.total, view.dropped_today.addresses), (2, 1), "counted per address");
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM alert_receipt").fetch_one(&mut setup.app.db().await).await.unwrap();
    assert_eq!(receipts, 0, "nothing was read");

    // Allowed from the next connection.
    setup.address().save_senders(senders_with_this_pc()).await.unwrap();
    let answer = send(&setup, DOMAIN, &post(DOMAIN, body.as_bytes())).await.unwrap();
    assert_eq!(answer.status, 200, "{}", answer.reply);
    setup.stop().await;
}

#[tokio::test]
async fn f4_a_failed_check_is_red_with_lets_encrypts_reason_alerts_at_once_and_is_not_tried_again() {
    let setup = Setup::start().await;
    let mut events = setup.app.engine.subscribe();
    setup.save().await;
    setup.fake.refuse_checks(Some("203.0.113.24: Timeout during connect (likely firewall problem)"));
    setup.address().get_certificate(CertificateForm { agreed: true }).await.unwrap();

    let notice = wait_for_notice(&mut events, "No certificate").await;
    assert_eq!(notice.title, "No certificate: Let’s Encrypt could not reach alerts.yourdomain.example");
    assert!(
        notice.text.contains(&format!(":{} and that this PC's firewall allows TCP {}", setup.port, setup.port)),
        "{}",
        notice.text
    );
    assert_eq!(notice.link, Some(("Open TradingView alerts".to_owned(), "/tradingview".to_owned())));
    let failed = wait_for(&setup, &mut events, "refused", |status| {
        matches!(status.state, AddressState::NotWorking { problem: AddressProblem::CheckFailed { .. } })
    })
    .await;
    let AddressState::NotWorking { problem: AddressProblem::CheckFailed { text, .. } } = &failed.state else {
        unreachable!()
    };
    assert!(text.contains("Timeout during connect (likely firewall problem)"), "{text}");
    assert_eq!(failed.light.level, LightLevel::Error);
    assert_eq!(failed.light.text, "TradingView: the alert address is not working: Let’s Encrypt could not reach it");
    assert_eq!(setup.address().view().await.unwrap().failed_checks, 1);

    // Tried again only when the owner presses Get certificate, however long it waits.
    setup.set_clock(setup.app.now() + SignedDuration::from_hours(7));
    assert!(notices_so_far(&mut events, "No certificate").await.is_empty());
    assert_eq!(setup.fake.stats().orders, 1);
    setup.stop().await;
}

#[tokio::test]
async fn f4_five_failed_checks_in_an_hour_hold_the_next_try_until_the_hour_is_up() {
    let setup = Setup::start().await;
    let mut events = setup.app.engine.subscribe();
    setup.save().await;
    setup.fake.refuse_checks(Some("203.0.113.24: Connection refused"));
    let first_failure = setup.app.now();
    for press in 0..5 {
        // The account is made at the first press, so later presses need no agreement.
        setup.address().get_certificate(CertificateForm { agreed: press == 0 }).await.unwrap();
        wait_for_notice(&mut events, "No certificate").await;
        setup.set_clock(setup.app.now() + SignedDuration::from_mins(1));
    }
    let (status, code) = problem_of(setup.address().get_certificate(CertificateForm { agreed: false }).await);
    assert_eq!((status, code.as_str()), (429, "alert_address.too_many_checks"));
    let view = setup.address().view().await.unwrap();
    assert_eq!(view.failed_checks, 5);
    let free_at = view.checks_free_at.expect("the screen says when");
    assert_eq!(free_at, first_failure + SignedDuration::from_hours(1));
    assert_eq!(setup.fake.stats().orders, 5, "the sixth press asked nothing of Let's Encrypt");

    // Free at the time given; the router is fixed meanwhile.
    setup.set_clock(free_at);
    setup.fake.refuse_checks(None);
    setup.address().get_certificate(CertificateForm { agreed: false }).await.unwrap();
    wait_for(&setup, &mut events, "working", |status| status.state == AddressState::Working).await;
    setup.stop().await;
}

#[tokio::test]
async fn f8_renews_when_a_third_of_the_life_is_left_naming_the_certificate_it_replaces() {
    let setup = Setup::start().await;
    setup.address().save_senders(senders_with_this_pc()).await.unwrap();
    let first = setup.working().await.certificate.expect("a certificate");
    let mut events = setup.app.engine.subscribe();
    // Let's Encrypt's renewal window (two days around two thirds) is asked as soon as the certificate is got.
    let windowed = wait_for(&setup, &mut events, "given a renewal window", |status| {
        status.certificate.as_ref().is_some_and(|certificate| certificate.window.is_some())
    })
    .await;
    assert_eq!(windowed.certificate.unwrap().renew_from, first.renew_from, "the window's middle is two thirds");
    assert!(setup.fake.stats().renewal_info_asks >= 1);

    setup.set_clock(first.renew_from + SignedDuration::from_mins(1));
    let renewed = wait_for(&setup, &mut events, "renewed", |status| {
        status.certificate.as_ref().is_some_and(|certificate| certificate.got_at > first.got_at)
    })
    .await;
    assert_eq!(renewed.state, AddressState::Working);
    assert!(renewed.renewal.is_none());
    let certificate = renewed.certificate.unwrap();
    assert_eq!(certificate.not_after.duration_since(certificate.not_before), fake_acme::LIFETIME);
    let stats = setup.fake.stats();
    assert_eq!(
        (stats.accounts, stats.certificates, stats.replaces.len()),
        (1, 2, 1),
        "the same account names what it replaces"
    );

    let mut db = setup.app.db().await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT certificate_id FROM alert_certificate ORDER BY got_at")
        .fetch_all(&mut db)
        .await
        .unwrap();
    let (kind, replaces, actor): (String, String, String) = sqlx::query_as(
        "SELECT details ->> 'kind', details ->> 'replaces', actor::text FROM audit_event WHERE event = 'certificate.got' \
          ORDER BY audit_id DESC LIMIT 1",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!((kind.as_str(), replaces, actor.as_str()), ("renewal", ids[0].to_string(), "system"));
    // The listener answers with the new certificate from the next connection.
    let answer = send(&setup, DOMAIN, &post(DOMAIN, b"{}")).await.unwrap();
    assert_eq!(answer.not_before, certificate.not_before.as_second());
    setup.stop().await;
}

#[tokio::test]
async fn f8_a_failing_renewal_retries_every_6_hours_and_alerts_once_a_day_under_14_days() {
    let setup = Setup::start().await;
    let first = setup.working().await.certificate.expect("a certificate");
    let mut events = setup.app.engine.subscribe();
    setup.fake.refuse_checks(Some("203.0.113.24: Connection refused"));

    // 13 and a half days left: the renewal is long due and fails.
    let failed_at = first.not_after - (13 * DAY + SignedDuration::from_hours(12));
    setup.set_clock(failed_at);
    let notice = wait_for_notice(&mut events, "Certificate renewal failing").await;
    assert_eq!(notice.title, "Certificate renewal failing: 13 days left");
    assert!(
        notice.text.starts_with("Let’s Encrypt could not reach alerts.yourdomain.example since "),
        "{}",
        notice.text
    );
    assert!(notice.text.ends_with("after that TradingView cannot send. Shown once a day."), "{}", notice.text);
    assert_eq!(notice.link, Some(("Renew now".to_owned(), "/tradingview?renew=1".to_owned())));
    let failing = wait_for(&setup, &mut events, "renewal failing", |status| status.renewal.is_some()).await;
    assert_eq!(failing.state, AddressState::Working, "the certificate still works");
    assert_eq!(failing.light.level, LightLevel::Warn);
    assert!(
        failing.light.text.starts_with("TradingView: certificate renewal failing, valid 13 more days"),
        "{}",
        failing.light.text
    );
    let renewal = failing.renewal.unwrap();
    assert_eq!(renewal.since, failed_at);
    assert_eq!(renewal.next_try, Some(failed_at + SignedDuration::from_hours(6)));

    // Six hours on: tried again, no second alert the same day.
    setup.set_clock(failed_at + SignedDuration::from_hours(6));
    wait_for(&setup, &mut events, "tried again", |status| {
        status.renewal.as_ref().is_some_and(|r| r.next_try == Some(failed_at + SignedDuration::from_hours(12)))
    })
    .await;
    assert!(notices_so_far(&mut events, "Certificate renewal failing").await.is_empty(), "one alert a day");
    assert_eq!(setup.fake.stats().orders, 3);

    // A day after the first alert: the next failure alerts again.
    setup.set_clock(failed_at + DAY);
    let next_day = wait_for_notice(&mut events, "Certificate renewal failing").await;
    assert_eq!(next_day.title, "Certificate renewal failing: 12 days left");

    // Renew now, once the router is fixed.
    setup.fake.refuse_checks(None);
    setup.address().renew_now().await.unwrap();
    let renewed = wait_for(&setup, &mut events, "renewed", |status| {
        status.renewal.is_none() && status.certificate.as_ref().is_some_and(|c| c.got_at > first.got_at)
    })
    .await;
    assert_eq!(renewed.state, AddressState::Working);
    setup.stop().await;
}

#[tokio::test]
async fn cancel_stops_the_try_closes_the_check_and_leaves_the_address_ready() {
    let setup = Setup::start().await;
    // The pretend check connects to a program that never answers, so the try waits (up to 5 seconds a step).
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    setup.fake.point_to(Some(silent.local_addr().unwrap())).unwrap();
    let holding = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((stream, _)) = silent.accept().await {
            open.push(stream);
        }
    });
    let mut events = setup.app.engine.subscribe();
    setup.save().await;
    setup.address().get_certificate(CertificateForm { agreed: true }).await.unwrap();
    let getting = wait_for(&setup, &mut events, "getting", |status| status.state == AddressState::Getting).await;
    assert_eq!(getting.light.text, "TradingView: getting the certificate for alerts.yourdomain.example");
    assert_eq!(problem_of(setup.address().save_address(setup.form()).await).1, "alert_address.getting");

    setup.address().cancel().await.unwrap();
    let ready = wait_for(&setup, &mut events, "ready", |status| status.state == AddressState::Ready).await;
    assert!(ready.getting.is_none());
    let outcome: String = sqlx::query_scalar("SELECT outcome FROM certificate_attempt")
        .fetch_one(&mut setup.app.db().await)
        .await
        .unwrap();
    assert_eq!(outcome, "cancelled");

    // A second press, with the router fixed, gets the certificate.
    setup.fake.point_to(Some(SocketAddr::from(([127, 0, 0, 1], setup.port)))).unwrap();
    setup.address().get_certificate(CertificateForm { agreed: true }).await.unwrap();
    wait_for(&setup, &mut events, "working", |status| status.state == AddressState::Working).await;
    holding.abort();
    setup.stop().await;
}

#[tokio::test]
async fn f3_a_port_in_use_is_refused_on_save_and_one_taken_at_start_shows_until_check_again() {
    let setup = Setup::start().await;
    let taken = std::net::TcpListener::bind(("0.0.0.0", setup.port)).unwrap();
    let (status, code) = problem_of(setup.address().save_address(setup.form()).await);
    assert_eq!((status, code.as_str()), (409, "alert_address.port_in_use"));
    assert_eq!(setup.address().status().state, AddressState::NotSet, "nothing was saved");
    assert!(setup.audit_events().await.is_empty());
    drop(taken);
    setup.save().await;
    assert_eq!(setup.audit_events().await, ["receiver.address_changed"]);

    // Another program takes the port while the app is closed.
    let Setup { app, fake, port } = setup;
    let (app, taken) = app.restart_with(|| std::net::TcpListener::bind(("0.0.0.0", port)).unwrap()).await;
    let setup = Setup { app, fake, port };
    let status = setup.address().status();
    let AddressState::NotWorking { problem: AddressProblem::Port { text } } = &status.state else {
        panic!("{status:#?}")
    };
    assert_eq!(text, &format!("Port {port} on this PC is used by another program. Close it or choose another port."));
    assert_eq!(
        status.light.text,
        format!("TradingView: the alert address is not working: port {port} on this PC cannot be used")
    );
    assert_eq!(
        problem_of(setup.address().get_certificate(CertificateForm { agreed: true }).await).1,
        "alert_address.not_listening"
    );

    drop(taken);
    let mut events = setup.app.engine.subscribe();
    setup.address().check_again().await.unwrap();
    wait_for(&setup, &mut events, "ready", |status| status.state == AddressState::Ready).await;
    setup.stop().await;
}

#[tokio::test]
async fn a_restart_that_lost_the_keys_shows_the_key_missing_and_a_new_certificate_needs_the_agreement_again() {
    let setup = Setup::start().await;
    setup.working().await;
    // The memory key store forgets every key at a restart, as the system store would if its entries were removed.
    let Setup { app, fake, port } = setup;
    let setup = Setup { app: app.restart().await, fake, port };
    let status = setup.address().status();
    assert_eq!(status.state, AddressState::NotWorking { problem: AddressProblem::KeyMissing });
    assert_eq!(
        status.light.text,
        "TradingView: the alert address is not working: the certificate’s private key is not in the key store"
    );

    // The account key went too: a new account needs the agreement, and does not name the old certificate.
    let mut events = setup.app.engine.subscribe();
    assert_eq!(
        problem_of(setup.address().get_certificate(CertificateForm { agreed: false }).await).1,
        "alert_address.not_agreed"
    );
    setup.address().get_certificate(CertificateForm { agreed: true }).await.unwrap();
    wait_for(&setup, &mut events, "working", |status| status.state == AddressState::Working).await;
    let stats = setup.fake.stats();
    assert_eq!((stats.accounts, stats.certificates), (2, 2));
    assert!(stats.replaces.is_empty(), "another account cannot replace the old certificate");
    let kind: String = sqlx::query_scalar(
        "SELECT details ->> 'kind' FROM audit_event WHERE event = 'certificate.got' ORDER BY audit_id DESC LIMIT 1",
    )
    .fetch_one(&mut setup.app.db().await)
    .await
    .unwrap();
    assert_eq!(kind, "first");
    setup.stop().await;
}

#[tokio::test]
async fn f9_a_request_must_arrive_within_2_seconds_and_carry_at_most_4_kb() {
    let setup = Setup::start().await;
    setup.address().save_senders(senders_with_this_pc()).await.unwrap();
    setup.working().await;

    let big = vec![b' '; 5 * 1024];
    assert_eq!(send(&setup, DOMAIN, &post(DOMAIN, &big)).await.unwrap().status, 413);

    // A sender that starts a request and stops is cut off once its 2 seconds are up.
    let stream = TcpStream::connect(("127.0.0.1", setup.port)).await.unwrap();
    let mut tls = sender(&setup).connect(ServerName::try_from(DOMAIN.to_owned()).unwrap(), stream).await.unwrap();
    tls.write_all(b"POST /hooks/tradingview HTTP/1.1\r\nHost: alerts.yourdomain.example\r\n").await.unwrap();
    let mut rest = Vec::new();
    let closed = tokio::time::timeout(Duration::from_secs(4), tls.read_to_end(&mut rest)).await;
    assert!(closed.is_ok(), "the connection is closed within the 2 seconds and a margin");
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM alert_receipt").fetch_one(&mut setup.app.db().await).await.unwrap();
    assert_eq!(receipts, 1, "only the oversized message left a receipt");
    setup.stop().await;
}
