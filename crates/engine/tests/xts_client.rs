//! The XTS Market Data client against the pretend XTS (addendum G.3; brief ALG-5 rules K3-K6, L1-L3, P5): login,
//! the day's list, quotes, subscriptions and the price stream over real sockets on 127.0.0.1. No database needed.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use domain::instruments::{Exchange, InstrumentKey, build_list};
use engine::brokers::ServerAddress;
use engine::brokers::xts::master::{IndexLists, read_index_entry, read_master};
use engine::brokers::xts::rest::{XtsClient, XtsError};
use engine::brokers::xts::socket::{self, StreamEnd, StreamEvent, StreamLogin};
use engine::brokers::xts::{InstrumentRef, Segment};
use engine::clock::{Clock, ManualClock};
use engine::platform::config::Secret;
use engine::platform::tls;
use fake_xts::{Call, Dataset, Failure, FakeXts, KEY, SECRET, USER_ID};
use jiff::civil::date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal_macros::dec;
use tokio::sync::oneshot;

const TRADING_DAY: (i16, i8, i8) = (2026, 12, 14);

async fn fake() -> FakeXts {
    FakeXts::start(Dataset::standard(date(TRADING_DAY.0, TRADING_DAY.1, TRADING_DAY.2))).await.unwrap()
}

/// The pretend XTS on a clock the test moves: it refuses a subscription request that comes less than 10 seconds after
/// the one before it, as the owner's broker refuses requests that come close together.
async fn fake_on_a_test_clock() -> (FakeXts, Arc<ManualClock>) {
    let fake = fake().await;
    let clock = Arc::new(ManualClock::new("2026-12-14T04:30:00Z".parse::<Timestamp>().unwrap()));
    let time = Arc::clone(&clock);
    fake.set_time_source(move || time.now());
    (fake, clock)
}

fn client(fake: &FakeXts) -> XtsClient {
    XtsClient::new(ServerAddress::parse(&fake.server_address()).unwrap(), tls::client_config().unwrap()).unwrap()
}

fn keys() -> (Secret, Secret) {
    (Secret::new(KEY), Secret::new(SECRET))
}

/// A running stream: its events as they come, and the way to stop it.
struct RunningStream {
    events: Arc<Mutex<Vec<StreamEvent>>>,
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<(StreamEnd, socket::StreamCounts)>,
}

impl RunningStream {
    fn start(fake: &FakeXts, token: &Secret, user_id: &str) -> Self {
        Self::start_at(ServerAddress::parse(&fake.server_address()).unwrap(), token, user_id)
    }

    fn start_at(server: ServerAddress, token: &Secret, user_id: &str) -> Self {
        let login = StreamLogin { server, token: token.clone(), user_id: user_id.to_owned() };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            socket::run(&login, tls::client_config().unwrap(), move |event| sink.lock().unwrap().push(event), stopped)
                .await
        });
        Self { events, stop: Some(stop), task }
    }

    async fn wait_for(&self, what: &str, test: impl Fn(&[StreamEvent]) -> bool) {
        for _ in 0..200 {
            if test(&self.events.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {what}: {:?}", self.events.lock().unwrap());
    }

    async fn end(mut self) -> (StreamEnd, socket::StreamCounts) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        tokio::time::timeout(Duration::from_secs(5), self.task).await.expect("the stream ends").unwrap()
    }

    async fn ended(self) -> (StreamEnd, socket::StreamCounts) {
        tokio::time::timeout(Duration::from_secs(5), self.task).await.expect("the stream ends").unwrap()
    }
}

#[tokio::test]
async fn k3_login_gives_a_session_and_the_access_end_date() {
    let fake = fake().await;
    let (key, secret) = keys();
    let login = client(&fake).login(&key, &secret).await.unwrap();
    assert!(!login.token.expose().is_empty());
    assert_eq!(login.user_id, "PRETEND1");
    assert_eq!(login.access_ends, Some(date(2027, 9, 29)));
    assert_eq!(fake.stats().logins, 1);
}

#[tokio::test]
async fn h1_an_http_server_typed_by_name_logs_in_and_streams_prices_over_plain_websocket() {
    let fake =
        FakeXts::start_by_name(Dataset::standard(date(TRADING_DAY.0, TRADING_DAY.1, TRADING_DAY.2))).await.unwrap();
    let server = ServerAddress::parse(&fake.server_address_by_name()).unwrap();
    assert!(!server.is_encrypted());
    let client = XtsClient::new(server.clone(), tls::client_config().unwrap()).unwrap();
    let (key, secret) = keys();
    let login = client.login(&key, &secret).await.unwrap();
    let stream = RunningStream::start_at(server, &login.token, &login.user_id);
    stream.wait_for("joined", |events| events.contains(&StreamEvent::Joined)).await;
    let nifty_spot = InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 };
    client.subscribe(&login.token, &[nifty_spot]).await.unwrap();
    fake.push_ticks();
    stream
        .wait_for("a NIFTY touchline", |events| {
            events.iter().any(|e| matches!(e, StreamEvent::Touchline(t) if t.instrument == nifty_spot))
        })
        .await;
    stream.end().await;
}

#[tokio::test]
async fn k3_a_wrong_secret_is_refused_with_xts_reason() {
    let fake = fake().await;
    let error = client(&fake).login(&Secret::new(KEY), &Secret::new("wrong")).await.unwrap_err();
    assert_eq!(
        error,
        XtsError::Refused {
            status: 400,
            code: "e-user-0005".to_owned(),
            description: "Invalid appKey or secretKey".to_owned()
        }
    );
    assert_eq!(fake.stats().refused_logins, 1);
}

#[tokio::test]
async fn k6_an_unreachable_server_is_reported_as_unreachable() {
    let fake = fake().await;
    let address = fake.server_address();
    fake.stop().await;
    let client = XtsClient::new(ServerAddress::parse(&address).unwrap(), tls::client_config().unwrap()).unwrap();
    let (key, secret) = keys();
    assert_eq!(client.login(&key, &secret).await.unwrap_err().code(), "unreachable");
}

#[tokio::test]
async fn l1_l2_the_days_list_reads_into_instruments_with_their_spots() {
    let fake = fake().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    let nse = client.index_list(&token, Segment::NseCash).await.unwrap();
    let bse = client.index_list(&token, Segment::BseCash).await.unwrap();
    let indices = IndexLists {
        nse: nse.iter().filter_map(|e| read_index_entry(e)).collect(),
        bse: bse.iter().filter_map(|e| read_index_entry(e)).collect(),
    };
    let master = client.master(&token, &Segment::ALL).await.unwrap();
    let list = build_list(date(TRADING_DAY.0, TRADING_DAY.1, TRADING_DAY.2), read_master(&master, &indices)).unwrap();
    assert_eq!(list.instruments.len(), 4);
    let nifty = list.get(&InstrumentKey::new(Exchange::Nse, "NIFTY")).unwrap();
    assert_eq!(nifty.spot.as_ref().map(|s| (s.instrument_id, s.name.as_str())), Some((26000, "NIFTY 50")));
    assert_eq!(nifty.expiry_dates().first(), Some(&date(2026, 12, 15)));
    let reliance = list.get(&InstrumentKey::new(Exchange::Nse, "RELIANCE")).unwrap();
    assert_eq!(reliance.spot.as_ref().map(|s| s.instrument_id), Some(2885));
    let sensex = list.get(&InstrumentKey::new(Exchange::Bse, "SENSEX")).unwrap();
    assert_eq!(sensex.spot.as_ref().map(|s| s.instrument_id), Some(26065));
    assert_eq!(fake.stats().master_downloads, 1);
}

#[tokio::test]
async fn l3_reads_are_tried_again_after_a_server_error_and_too_many_requests() {
    let fake = fake().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    fake.fail_next(Call::IndexList, Failure::Status(503), 1);
    assert!(client.index_list(&token, Segment::NseCash).await.unwrap().contains(&"NIFTY 50_26000".to_owned()));
    fake.fail_next(Call::IndexList, Failure::Status(503), 3);
    assert_eq!(client.index_list(&token, Segment::NseCash).await.unwrap_err().code(), "refused");
}

#[tokio::test]
async fn k4_a_call_with_an_ended_session_says_so() {
    let fake = fake().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    fake.end_session();
    assert_eq!(client.index_list(&token, Segment::NseCash).await.unwrap_err().code(), "session_ended");
}

#[tokio::test]
async fn p5_quotes_and_subscriptions_give_prices_and_the_remaining_count() {
    let (fake, clock) = fake_on_a_test_clock().await;
    fake.set_limit(3);
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    let nifty_spot = InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 };
    let quotes = client.quotes(&token, &[nifty_spot]).await.unwrap();
    assert_eq!(quotes.len(), 1);
    assert_eq!(quotes[0].last_price, dec!(24238.65));
    let sensex_spot = InstrumentRef { segment: Segment::BseCash, instrument_id: 26065 };
    let subscribed = client.subscribe(&token, &[nifty_spot, sensex_spot]).await.unwrap();
    assert_eq!(subscribed.remaining, Some(1));
    assert_eq!(subscribed.quotes.len(), 2);
    let option = InstrumentRef { segment: Segment::NseFo, instrument_id: 35_001 };
    let bank = InstrumentRef { segment: Segment::NseCash, instrument_id: 26001 };
    clock.advance(SignedDuration::from_secs(10));
    let refused = client.subscribe(&token, &[option, bank]).await.unwrap_err();
    assert_eq!(refused.code(), "refused", "over the limit the whole batch is refused");
    assert!(refused.is_for_good(), "{refused}");
    clock.advance(SignedDuration::from_secs(10));
    let left = client.unsubscribe(&token, &[sensex_spot]).await.unwrap();
    assert_eq!(left, None, "the owner's broker gives no count after an unsubscribe");
    assert_eq!(fake.stats().subscribed.len(), 1);
}

/// Known issue K-64: the owner's broker's two limits on subscription requests, in its own words.
#[tokio::test]
async fn k_64_a_request_of_more_than_100_and_one_that_comes_too_soon_are_refused_in_the_servers_words() {
    let (fake, clock) = fake_on_a_test_clock().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    let options: Vec<InstrumentRef> = fake
        .dataset()
        .contracts()
        .iter()
        .take(101)
        .map(|contract| InstrumentRef { segment: Segment::NseFo, instrument_id: contract.id })
        .collect();

    let too_many = client.subscribe(&token, &options).await.unwrap_err();
    assert_eq!(
        too_many.to_string(),
        "In subscription api only 100 instruments allowed per request.Your are sending 101 instruments (e-quotes-0003)"
    );
    assert!(too_many.is_for_good() && !too_many.is_too_soon());
    let too_soon = client.subscribe(&token, &options[..100]).await.unwrap_err();
    assert_eq!(
        too_soon.to_string(),
        "have reached max limit for POST /instruments/subscription to call this api. (e-apirl-0004)"
    );
    assert!(too_soon.is_too_soon() && !too_soon.is_for_good());

    clock.advance(SignedDuration::from_secs(10));
    let subscribed = client.subscribe(&token, &options[..100]).await.unwrap();
    assert_eq!((subscribed.quotes.len(), subscribed.remaining), (100, Some(400)));
    clock.advance(SignedDuration::from_secs(9));
    assert!(client.unsubscribe(&token, &options[..100]).await.unwrap_err().is_too_soon(), "an unsubscribe counts too");
    clock.advance(SignedDuration::from_secs(10));
    fake.fail_next(Call::Unsubscribe, Failure::WebPage, 1);
    let page = client.unsubscribe(&token, &options[..100]).await.unwrap_err();
    assert_eq!(page.to_string(), "the server answered with a web page (HTTP 404 Not Found)");
    assert!(page.is_too_soon());

    let requests = fake.stats().subscription_requests;
    let answers: Vec<(Call, usize, u16)> = requests.iter().map(|r| (r.call, r.instruments, r.status)).collect();
    let expected = [
        (Call::Subscribe, 101, 400),
        (Call::Subscribe, 100, 404),
        (Call::Subscribe, 100, 200),
        (Call::Unsubscribe, 100, 404),
        (Call::Unsubscribe, 100, 404),
    ];
    assert_eq!(answers, expected, "each request is sent once: the Market Data service sends a refused one again");
}

/// Known issue K-66: the owner's broker does not offer the documents' Market Data logout.
#[tokio::test]
async fn k_66_a_logout_the_server_does_not_offer_is_told_apart_from_one_that_failed() {
    let fake = fake().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let token = client.login(&key, &secret).await.unwrap().token;
    let not_offered = client.logout(&token).await.unwrap_err();
    assert!(not_offered.is_not_available(), "{not_offered}");
    assert!(!not_offered.to_string().contains(USER_ID), "no user id in what is logged: {not_offered}");
    assert!(client.index_list(&token, Segment::NseCash).await.is_ok(), "the session goes on until the next login");
    fake.set_offers_logout(true);
    client.logout(&token).await.unwrap();
    assert_eq!(client.index_list(&token, Segment::NseCash).await.unwrap_err().code(), "session_ended");
}

#[tokio::test]
async fn k6_the_stream_joins_and_carries_touchlines_of_subscribed_instruments() {
    let fake = fake().await;
    let client = client(&fake);
    let (key, secret) = keys();
    let login = client.login(&key, &secret).await.unwrap();
    let stream = RunningStream::start(&fake, &login.token, &login.user_id);
    stream.wait_for("joined", |events| events.contains(&StreamEvent::Joined)).await;
    assert_eq!(stream.events.lock().unwrap()[0], StreamEvent::Connected);
    let nifty_spot = InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 };
    client.subscribe(&login.token, &[nifty_spot]).await.unwrap();
    fake.push_ticks();
    stream
        .wait_for("a NIFTY touchline", |events| {
            events.iter().any(|e| matches!(e, StreamEvent::Touchline(t) if t.instrument == nifty_spot))
        })
        .await;
    let (end, counts) = stream.end().await;
    assert_eq!(end, StreamEnd::Stopped);
    assert_eq!(counts.touchlines, 1);
}

#[tokio::test]
async fn k4_another_login_ends_the_stream_with_xts_reason() {
    let fake = fake().await;
    let (key, secret) = keys();
    let login = client(&fake).login(&key, &secret).await.unwrap();
    let stream = RunningStream::start(&fake, &login.token, &login.user_id);
    stream.wait_for("joined", |events| events.contains(&StreamEvent::Joined)).await;
    fake.end_session();
    let (end, _) = stream.ended().await;
    assert_eq!(end, StreamEnd::Refused("Session ended: logged in elsewhere".to_owned()));
}

#[tokio::test]
async fn k4_a_stream_with_an_old_token_is_refused() {
    let fake = fake().await;
    let stream = RunningStream::start(&fake, &Secret::new("not-a-session"), "PRETEND1");
    let (end, _) = stream.ended().await;
    assert_eq!(end, StreamEnd::Refused("Invalid token".to_owned()));
}

#[tokio::test]
async fn k5_a_dropped_connection_ends_the_stream_as_lost_or_closed() {
    let fake = fake().await;
    let (key, secret) = keys();
    let login = client(&fake).login(&key, &secret).await.unwrap();
    let stream = RunningStream::start(&fake, &login.token, &login.user_id);
    stream.wait_for("joined", |events| events.contains(&StreamEvent::Joined)).await;
    fake.drop_streams();
    let (end, _) = stream.ended().await;
    assert!(matches!(end, StreamEnd::Lost(_) | StreamEnd::Closed), "{end:?}");
}

#[tokio::test]
async fn k5_a_silent_stream_ends_after_the_heartbeat_allows() {
    let fake = fake().await;
    fake.set_heartbeat(100, 100);
    let (key, secret) = keys();
    let login = client(&fake).login(&key, &secret).await.unwrap();
    let stream = RunningStream::start(&fake, &login.token, &login.user_id);
    stream.wait_for("joined", |events| events.contains(&StreamEvent::Joined)).await;
    fake.set_muted(true);
    let (end, _) = stream.ended().await;
    assert_eq!(end, StreamEnd::Silent { secs: 0 });
}

#[tokio::test]
async fn k6_nothing_answering_on_the_port_means_not_connected() {
    let fake = fake().await;
    let address = fake.server_address();
    fake.stop().await;
    let login = StreamLogin {
        server: ServerAddress::parse(&address).unwrap(),
        token: Secret::new("t"),
        user_id: "U".to_owned(),
    };
    let (_stop, stopped) = oneshot::channel();
    let (end, _) = socket::run(&login, tls::client_config().unwrap(), |_| {}, stopped).await;
    assert_eq!(end.code(), "not_connected");
}
