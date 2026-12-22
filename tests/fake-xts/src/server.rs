//! The pretend XTS REST calls, in the documents' shapes: `{type, code, description, result}`, a one-element list for
//! the unsubscribe answer as in the documents, `authorization` header with the session token. The Interactive login
//! calls are in `interactive`.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::dataset::{Contract, Dataset, Exchange, Spot, premium_paise, xts_seconds};
use crate::interactive::{self, Desk};
use crate::orders::Exchanges;
use crate::stream;

/// The pretend key, secret and user. Made up: they open nothing but this pretend server.
pub const KEY: &str = "pretend-key";
pub const SECRET: &str = "pretend-secret";
pub const USER_ID: &str = "PRETEND1";
/// The touchline event's name in JSON with every field.
pub const TOUCHLINE_EVENT: &str = "1501-json-full";

/// The REST calls, for steering failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Call {
    Login,
    Logout,
    Master,
    IndexList,
    Quotes,
    Subscribe,
    Unsubscribe,
    /// Interactive: the host lookup.
    HostLookup,
    /// Interactive: the session login with the access token.
    InteractiveSession,
    /// Interactive: the session logout.
    InteractiveLogout,
    /// Interactive: the balance read (the session check).
    Balance,
    /// Interactive: the order book read.
    Orders,
    /// Interactive: the positions read.
    Positions,
    /// Interactive: the margin calculator (brief ALG-8 C6).
    Margin,
    /// Interactive: Place Order (brief ALG-9 C2). A delay holds the answer back after the order was taken.
    PlaceOrder,
    /// Interactive: Cancel Order (brief ALG-9 C6).
    CancelOrder,
    /// Interactive: the trade book read (brief ALG-9 C5).
    TradeBook,
}

/// How the next answer to a call goes wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Answer with this HTTP status and an error body.
    Status(u16),
    /// Answer "too many requests" (HTTP 429).
    TooManyRequests,
    /// Wait this long, then answer as usual.
    Delay(Duration),
    /// Answer that the session is no longer valid.
    SessionEnded,
    /// Answer HTTP 400 with these words, such as the broker's refusal of an unregistered IP.
    Refused(&'static str),
}

/// What the pretend server has seen, for tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub logins: u32,
    pub refused_logins: u32,
    pub logouts: u32,
    pub master_downloads: u32,
    pub subscribed: BTreeSet<(u16, u64)>,
    pub streams_opened: u32,
    pub streams_connected: usize,
}

/// What a stream is told to do.
#[derive(Debug)]
pub(crate) enum StreamCommand {
    Send(String),
    /// Send XTS's error event with the reason, then close.
    End(String),
    /// Drop the connection without a closing handshake.
    Drop,
}

/// The pretend server's state.
pub(crate) struct World {
    pub(crate) dataset: Dataset,
    contracts: HashMap<(u16, u64), Contract>,
    spots: HashMap<(u16, u64), usize>,
    /// Each underlying's spot now, in paise.
    spot_now: Vec<i64>,
    token: Option<String>,
    tokens_issued: u64,
    pub(crate) limit: u32,
    subscribed: BTreeSet<(u16, u64)>,
    pub(crate) failures: HashMap<Call, VecDeque<Failure>>,
    pub(crate) streams: BTreeMap<u64, mpsc::UnboundedSender<StreamCommand>>,
    streams_opened: u64,
    pub(crate) muted: bool,
    /// Whether options' touchlines carry an ask; without one nobody sells (a paper buy cannot fill, brief ALG-8 C8).
    pub(crate) asks: bool,
    /// Whether options' touchlines carry a bid; without one nobody buys (a paper sell cannot fill).
    pub(crate) bids: bool,
    /// The heartbeat sent in the opening packet: ping interval and ping timeout, in milliseconds.
    pub(crate) heartbeat: (u64, u64),
    pub(crate) access_ends: String,
    pub(crate) stats: Stats,
    pub(crate) time: TimeSource,
    sequence: u64,
    random: u64,
    /// The Interactive login and sessions (brief ALG-6).
    pub(crate) interactive: Desk,
    /// The orders placed with the pretend broker and what it filled (brief ALG-9).
    pub(crate) exchange: Exchanges,
}

pub(crate) type Shared = Arc<Mutex<World>>;

/// Where the pretend server takes the exchange time of its prices from: the computer's clock, or a test's clock.
pub(crate) type TimeSource = Arc<dyn Fn() -> Timestamp + Send + Sync>;

pub(crate) fn lock(shared: &Shared) -> MutexGuard<'_, World> {
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl World {
    pub(crate) fn new(dataset: Dataset) -> Self {
        let mut world = Self {
            dataset: Dataset { trading_day: dataset.trading_day, underlyings: Vec::new(), extra_rows: Vec::new() },
            contracts: HashMap::new(),
            spots: HashMap::new(),
            spot_now: Vec::new(),
            token: None,
            tokens_issued: 0,
            limit: 1000,
            subscribed: BTreeSet::new(),
            failures: HashMap::new(),
            streams: BTreeMap::new(),
            streams_opened: 0,
            muted: false,
            asks: true,
            bids: true,
            heartbeat: (25_000, 60_000),
            access_ends: "29-09-2027".to_owned(),
            stats: Stats::default(),
            time: Arc::new(Timestamp::now),
            sequence: 0,
            random: 0x2545_f491_4f6c_dd1d,
            interactive: Desk::new(),
            exchange: Exchanges::new(),
        };
        world.set_dataset(dataset);
        world
    }

    /// A new day's list: contracts, spots and prices start again from the list's opening spots.
    pub(crate) fn set_dataset(&mut self, dataset: Dataset) {
        self.contracts = dataset.contracts().into_iter().map(|c| ((c.segment, c.id), c)).collect();
        self.spots = dataset
            .underlyings
            .iter()
            .enumerate()
            .map(|(index, u)| {
                let id = match u.spot {
                    Spot::Index { id, .. } | Spot::Stock { id, .. } => id,
                };
                ((u.exchange.cash().1, id), index)
            })
            .collect();
        self.spot_now = dataset.underlyings.iter().map(|u| u.spot_paise).collect();
        self.dataset = dataset;
    }

    pub(crate) fn set_spot(&mut self, name: &str, paise: i64) {
        if let Some(index) = self.dataset.underlyings.iter().position(|u| u.name == name) {
            self.spot_now[index] = paise;
        }
    }

    /// The option contract with this exchange segment and instrument ID in the day's list.
    pub(crate) fn contract(&self, key: (u16, u64)) -> Option<Contract> {
        self.contracts.get(&key).copied()
    }

    /// The spot of the underlying at this place in the list, now, in paise.
    pub(crate) fn spot_now(&self, underlying: usize) -> i64 {
        self.spot_now.get(underlying).copied().unwrap_or_default()
    }

    pub(crate) fn subscribed(&self) -> &BTreeSet<(u16, u64)> {
        &self.subscribed
    }

    /// Ends the session, as another login with the same key does: its streams get XTS's error and close.
    pub(crate) fn end_session(&mut self, reason: &str) {
        self.token = None;
        self.subscribed.clear();
        for (_, stream) in std::mem::take(&mut self.streams) {
            let _ = stream.send(StreamCommand::End(reason.to_owned()));
        }
    }

    pub(crate) fn is_current_token(&self, token: Option<&str>) -> bool {
        token.is_some() && token == self.token.as_deref()
    }

    pub(crate) fn next_stream_id(&mut self) -> u64 {
        self.streams_opened += 1;
        self.stats.streams_opened += 1;
        self.streams_opened
    }

    /// Moves every spot a little (at most 0.02%), on the 0.05 tick.
    pub(crate) fn step_prices(&mut self) {
        for spot in &mut self.spot_now {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            let step = i64::try_from(self.random % 5).unwrap_or(0) - 2;
            *spot = (*spot + *spot * step / 10_000) / 5 * 5;
        }
    }

    /// The touchline of `key` now, as the JSON object XTS sends.
    pub(crate) fn touchline(&mut self, key: (u16, u64)) -> Option<Value> {
        let (price, close) = if let Some(&index) = self.spots.get(&key) {
            (self.spot_now[index], self.dataset.underlyings[index].spot_paise)
        } else {
            let contract = self.contracts.get(&key)?;
            let opening = self.dataset.underlyings[contract.underlying].spot_paise;
            let day = self.dataset.trading_day;
            (premium_paise(contract, self.spot_now[contract.underlying], day), premium_paise(contract, opening, day))
        };
        self.sequence += 1;
        let mut touchline = touchline_json(key, price, close, xts_seconds((self.time)()), self.sequence);
        // As XTS shows an empty side: size and price 0.
        let empty = json!({ "Size": 0, "Price": 0, "TotalOrders": 0, "BuyBackMarketMaker": 0 });
        if !self.asks && self.contracts.contains_key(&key) {
            touchline["Touchline"]["AskInfo"] = empty.clone();
        }
        if !self.bids && self.contracts.contains_key(&key) {
            touchline["Touchline"]["BidInfo"] = empty;
        }
        Some(touchline)
    }

    /// The stream event text for one touchline.
    pub(crate) fn touchline_event(&mut self, key: (u16, u64)) -> Option<String> {
        let touchline = self.touchline(key)?;
        Some(event_text(TOUCHLINE_EVENT, &Value::String(touchline.to_string())))
    }

    /// Sends one touchline of every subscribed instrument to every stream, unless muted.
    pub(crate) fn push_ticks(&mut self) {
        if self.muted {
            return;
        }
        let keys: Vec<_> = self.subscribed.iter().copied().collect();
        for key in keys {
            if let Some(text) = self.touchline_event(key) {
                self.broadcast(&text);
            }
        }
    }

    pub(crate) fn broadcast(&self, text: &str) {
        for stream in self.streams.values() {
            let _ = stream.send(StreamCommand::Send(text.to_owned()));
        }
    }

    fn is_known(&self, key: (u16, u64)) -> bool {
        self.contracts.contains_key(&key) || self.spots.contains_key(&key)
    }
}

/// A touchline in the documents' JSON shape (message 1501, the fields inside "Touchline").
pub fn touchline_json(key: (u16, u64), price_paise: i64, close_paise: i64, at_xts: i64, sequence: u64) -> Value {
    let rupees = |paise: i64| paise as f64 / 100.0;
    json!({
        "MessageCode": 1501,
        "MessageVersion": 4,
        "ApplicationType": 0,
        "TokenID": 0,
        "ExchangeSegment": key.0,
        "ExchangeInstrumentID": key.1,
        "ExchangeTimeStamp": at_xts,
        "SequenceNumber": sequence,
        "Touchline": {
            "BidInfo": { "Size": 75, "Price": rupees(price_paise - 5), "TotalOrders": 1, "BuyBackMarketMaker": 0 },
            "AskInfo": { "Size": 75, "Price": rupees(price_paise + 5), "TotalOrders": 1, "BuyBackMarketMaker": 0 },
            "LastTradedPrice": rupees(price_paise),
            "LastTradedQunatity": 75,
            "TotalBuyQuantity": 0,
            "TotalSellQuantity": 0,
            "TotalTradedQuantity": 0,
            "AverageTradedPrice": rupees(price_paise),
            "LastTradedTime": at_xts,
            "LastUpdateTime": at_xts,
            "PercentChange": 0,
            "Open": rupees(close_paise),
            "High": rupees(price_paise.max(close_paise)),
            "Low": rupees(price_paise.min(close_paise)),
            "Close": rupees(close_paise),
            "TotalValueTraded": null,
            "BuyBackTotalBuy": 0,
            "BuyBackTotalSell": 0
        },
        "BookType": 1,
        "XMarketType": 1
    })
}

/// A Socket.IO event packet: `42["name",data]`.
pub(crate) fn event_text(name: &str, data: &Value) -> String {
    format!("42{}", json!([name, data]))
}

pub(crate) fn router(shared: Shared) -> Router {
    let api = Router::new()
        .route("/auth/login", post(login))
        .route("/auth/logout", delete(logout))
        .route("/instruments/master", post(master))
        .route("/instruments/indexlist", get(index_list))
        .route("/instruments/quotes", post(quotes))
        .route("/instruments/subscription", post(subscribe).put(unsubscribe))
        .route("/socket.io/", get(stream::upgrade))
        .with_state(Arc::clone(&shared));
    // XTS's JSON Market Data server, the one AlgoTrade uses (decision 0043).
    Router::new().nest("/apimarketdata", api).merge(interactive::routes().with_state(shared))
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}

pub(crate) fn success(code: &str, description: &str, result: Value) -> Response {
    answer(StatusCode::OK, &json!({ "type": "success", "code": code, "description": description, "result": result }))
}

pub(crate) fn error(status: u16, code: &str, description: &str) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    answer(status, &json!({ "type": "error", "code": code, "description": description }))
}

pub(crate) fn session_error() -> Response {
    error(400, "e-session-0002", "Invalid Token")
}

/// Applies a steered failure of `call`, if one is waiting.
pub(crate) async fn before(shared: &Shared, call: Call) -> Option<Response> {
    let failure = lock(shared).failures.get_mut(&call).and_then(VecDeque::pop_front)?;
    match failure {
        Failure::Delay(wait) => {
            tokio::time::sleep(wait).await;
            None
        }
        Failure::Status(status) => Some(error(status, "e-pretend-0001", "Pretend failure")),
        Failure::TooManyRequests => Some(error(429, "e-pretend-0429", "Too many requests")),
        Failure::SessionEnded => Some(session_error()),
        Failure::Refused(words) => Some(error(400, "e-pretend-0400", words)),
    }
}

pub(crate) fn token(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok())
}

async fn login(State(shared): State<Shared>, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Login).await {
        return failed;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut world = lock(&shared);
    if request["appKey"] != KEY || request["secretKey"] != SECRET {
        world.stats.refused_logins += 1;
        return error(400, "e-user-0005", "Invalid appKey or secretKey");
    }
    // One session per key: a new login ends the one before, with its streams (rule K3).
    world.end_session("Session ended: logged in elsewhere");
    world.tokens_issued += 1;
    let token = format!("pretend-token-{}", world.tokens_issued);
    world.token = Some(token.clone());
    world.stats.logins += 1;
    let access_ends = world.access_ends.clone();
    success(
        "s-user-0001",
        "login successful",
        json!({ "token": token, "userID": USER_ID, "appVersion": "1.0.0", "application_expiry_date": access_ends }),
    )
}

async fn logout(State(shared): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(failed) = before(&shared, Call::Logout).await {
        return failed;
    }
    let mut world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    world.end_session("Logged out");
    world.stats.logouts += 1;
    success("s-user-0002", "logout successful", Value::Null)
}

async fn master(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Master).await {
        return failed;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    let segments: Vec<&str> =
        request["exchangeSegmentList"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if segments.is_empty() {
        return error(400, "e-instrument-0002", "exchangeSegmentList is required");
    }
    world.stats.master_downloads += 1;
    success("s-instrument-0002", "Data found", Value::String(world.dataset.master_text(&segments)))
}

async fn index_list(State(shared): State<Shared>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    if let Some(failed) = before(&shared, Call::IndexList).await {
        return failed;
    }
    let world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    let segment = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .find(|(name, _)| name == "exchangeSegment")
        .and_then(|(_, value)| value.parse::<u16>().ok());
    let exchange = match segment {
        Some(1) => Exchange::Nse,
        Some(11) => Exchange::Bse,
        _ => return error(400, "e-instrument-0003", "Invalid exchangeSegment"),
    };
    success(
        "s-response-0001",
        "Index list",
        json!({ "exchangeSegment": segment, "indexList": world.dataset.index_list(exchange) }),
    )
}

/// The instruments of a quotes or subscription request.
fn instruments(body: &[u8]) -> Vec<(u16, u64)> {
    let request: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    request["instruments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let segment = u16::try_from(i["exchangeSegment"].as_u64()?).ok()?;
            Some((segment, i["exchangeInstrumentID"].as_u64()?))
        })
        .collect()
}

fn quotes_list(keys: &[(u16, u64)]) -> Value {
    keys.iter().map(|(segment, id)| json!({ "exchangeSegment": segment, "exchangeInstrumentID": id })).collect()
}

async fn quotes(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Quotes).await {
        return failed;
    }
    let keys = instruments(&body);
    let mut world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    let list: Vec<Value> =
        keys.iter().filter_map(|key| world.touchline(*key)).map(|t| Value::String(t.to_string())).collect();
    success(
        "s-quotes-0001",
        "Get quotes successfully!",
        json!({ "mdp": 1501, "quotesList": quotes_list(&keys), "listQuotes": list }),
    )
}

async fn subscribe(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Subscribe).await {
        return failed;
    }
    let keys = instruments(&body);
    let mut world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    if keys.is_empty() || keys.iter().any(|key| !world.is_known(*key)) {
        return error(400, "e-instrument-0001", "Invalid instrument");
    }
    let new: BTreeSet<_> = keys.iter().copied().filter(|key| !world.subscribed.contains(key)).collect();
    let limit = usize::try_from(world.limit).unwrap_or(usize::MAX);
    if world.subscribed.len() + new.len() > limit {
        return error(400, "e-subscription-0004", "Subscription limit reached");
    }
    world.subscribed.extend(new);
    world.stats.subscribed = world.subscribed.clone();
    let list: Vec<Value> =
        keys.iter().filter_map(|key| world.touchline(*key)).map(|t| Value::String(t.to_string())).collect();
    let remaining = limit - world.subscribed.len();
    success(
        "s-subscription-0001",
        "Instrument subscribed successfully!",
        json!({ "mdp": 1501, "quotesList": quotes_list(&keys), "listQuotes": list, "Remaining_Subscription_Count": remaining }),
    )
}

async fn unsubscribe(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Unsubscribe).await {
        return failed;
    }
    let keys = instruments(&body);
    let mut world = lock(&shared);
    if !world.is_current_token(token(&headers)) {
        return session_error();
    }
    for key in &keys {
        world.subscribed.remove(key);
    }
    world.stats.subscribed = world.subscribed.clone();
    let remaining = usize::try_from(world.limit).unwrap_or(usize::MAX).saturating_sub(world.subscribed.len());
    // The documents show this answer inside a one-element list.
    answer(
        StatusCode::OK,
        &json!([{
            "type": "success",
            "code": "s-response-0001",
            "description": "Instrument subscription deleted!",
            "result": { "Remaining_Subscription_Count": remaining }
        }]),
    )
}
