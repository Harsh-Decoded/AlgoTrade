//! The pretend XTS Interactive login (brief ALG-6, addendum G.3): the host lookup, a pretend login page with made-up
//! users, the API session (after the page, or with the key and secret alone and source WEBAPI, brief ALG-13 W12), its
//! logout, the balance, order book, trade book and positions reads, the margin calculator
//! (brief ALG-8 C6), and Place Order and Cancel Order on a pretend exchange (brief ALG-9, in `orders`), in the shapes of
//! the owner's Interactive API document. Every order call is counted, so a paper trading test can check that none came
//! (ALG-8 rule H1); changing an order is refused. The order book shows the made-up orders below (none placed by the
//! app) and the orders placed here.

use std::collections::{HashMap, HashSet};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use jiff::civil::{Date, Time};
use serde_json::{Value, json};
use url::Url;

use crate::dataset::{Contract, Dataset};
use crate::orders;
use crate::server::{Call, Shared, before, error, lock, session_error, success, token};

/// The host lookup's fixed password, as the document gives it.
const HOST_LOOKUP_PASSWORD: &str = "2021HostLookUpAccess";
/// The API version the pretend host lookup takes (brief ALG-12 V10): the document's request example. Any other name
/// is refused in the words the owner's broker used on 2026-12-18; a host lookup without a version is taken, as nobody
/// knows yet what a real broker answers to that.
pub const API_VERSION: &str = "interactive_1.0.1";
/// The pretend users' password. Made up: it opens nothing but this pretend server.
pub const PASSWORD: &str = "pretend-password";
/// The source of the session login with the key and secret alone (brief ALG-13 W4), as Symphony's clients send it.
const KEY_AND_SECRET_SOURCE: &str = "WEBAPI";

/// A made-up Interactive API key and the user who logs in with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PretendKey {
    pub key: &'static str,
    pub secret: &'static str,
    pub user_id: &'static str,
    /// An investor key's one client, or a dealer key's clients.
    pub clients: &'static [&'static str],
    pub dealer: bool,
}

/// An investor key: one client, PRETEND01.
pub const INVESTOR: PretendKey = PretendKey {
    key: "pretend-interactive-key",
    secret: "pretend-interactive-secret",
    user_id: "PRETEND01",
    clients: &["PRETEND01"],
    dealer: false,
};

/// A dealer key with two clients.
pub const DEALER: PretendKey = PretendKey {
    key: "pretend-dealer-key",
    secret: "pretend-dealer-secret",
    user_id: "PRETENDDLR",
    clients: &["PRETEND01", "PRETEND02"],
    dealer: true,
};

/// A dealer key with one client, as the owner's broker gave his key (brief ALG-13 W10).
pub const ONE_CLIENT_DEALER: PretendKey = PretendKey {
    key: "pretend-pro-key",
    secret: "pretend-pro-secret",
    user_id: "PRETENDPRO",
    clients: &["PRETEND03"],
    dealer: true,
};

const KEYS: [PretendKey; 3] = [INVESTOR, DEALER, ONE_CLIENT_DEALER];

/// How the login page sends the access token back (rule B8: the document names a query parameter, its screenshot a
/// "session" value, some pages a `#!/...` fragment).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReturnForm {
    /// `?accessToken=...`
    #[default]
    Query,
    /// `?session={"accessToken": ..., "userID": ...}`
    Session,
    /// `#!/logIn?accessToken=...`
    Fragment,
    /// The broker's own error words instead of a token.
    BrokerError,
    /// Back without any token.
    NoToken,
}

/// What the pretend order book and positions hold (brief ALG-6 rule C3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Book {
    /// As in the approved Interactive API preview: a NIFTY call bought and the put of the same strike sold (both
    /// filled, 65 each), a cancelled limit order, and the two open positions with MTM +419.25 and +429.00. Made up;
    /// none was placed by the app.
    #[default]
    Sample,
    /// No orders and no positions today, so no margin used and no MTM (the preview's "No orders yet").
    Empty,
}

/// What the pretend Interactive API has seen, for tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InteractiveStats {
    pub host_lookups: u32,
    /// The version each host lookup with the right password sent, taken or refused; `None` when it sent none (brief
    /// ALG-12 V10).
    pub host_lookup_versions: Vec<Option<String>>,
    pub login_pages: u32,
    pub page_logins: u32,
    /// What each session login sent, without its values (brief ALG-13 W12).
    pub session_requests: Vec<SessionRequest>,
    pub sessions_opened: u32,
    pub refused_sessions: u32,
    pub logouts: u32,
    pub balance_reads: u32,
    /// The client each balance read named (`clientID`), `None` when it named none.
    pub balance_clients: Vec<Option<String>>,
    pub order_book_reads: u32,
    pub position_reads: u32,
    /// The client each order book and positions read named, `None` when it named none.
    pub book_clients: Vec<Option<String>>,
    /// Margin calculator questions answered (brief ALG-8 C6).
    pub margin_checks: u32,
    /// Calls that place, change or cancel an order, whatever their answer: a test of paper trading checks that none
    /// came (brief ALG-8 H1).
    pub order_calls: u32,
    /// Orders the pretend broker took (brief ALG-9 C2).
    pub orders_placed: u32,
    /// Cancel Order calls (brief ALG-9 C6).
    pub cancels: u32,
    pub trade_book_reads: u32,
}

/// What one session login request sent, without its values (brief ALG-13 W12): its field names, sorted, and its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRequest {
    pub fields: Vec<String>,
    pub source: Option<String>,
}

impl SessionRequest {
    fn of(request: &Value) -> Self {
        let mut fields: Vec<String> =
            request.as_object().map(|object| object.keys().cloned().collect()).unwrap_or_default();
        fields.sort();
        Self { fields, source: request.get("source").and_then(Value::as_str).map(str::to_owned) }
    }
}

/// How the pretend margin calculator answers (brief ALG-8 C6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarginAnswer {
    /// The made-up margin of [`pretend_margin_paise`], valid.
    #[default]
    Normal,
    /// The made-up margin, not valid because the real account is short of it (a paper run ignores this).
    AccountShort,
    /// Not valid for another reason: the margin cannot be checked.
    Refused,
    /// Every request refused, as the owner's broker did on 2026-12-23: HTTP 400, "Request Failed".
    RequestFailed,
}

/// The pretend Interactive API's state.
#[derive(Debug)]
pub(crate) struct Desk {
    /// The pretend server's own address, such as `http://127.0.0.1:18080`, for the host lookup's answer.
    pub(crate) base: String,
    unique_keys: HashSet<String>,
    /// Access tokens given by the login page and not used yet, with the key they were given for.
    access_tokens: HashMap<String, &'static str>,
    /// The session token of each key (one session per key).
    sessions: HashMap<&'static str, String>,
    issued: u64,
    pub(crate) return_form: ReturnForm,
    pub(crate) segments: Vec<String>,
    /// The user the login page logs in by itself, as a person would type them (end-to-end tests: the app's login
    /// window is a private window that the test's WebDriver cannot type into).
    pub(crate) auto_login: Option<&'static str>,
    pub(crate) book: Book,
    pub(crate) margin: MarginAnswer,
    /// The balance's net margin available in place of the book's, such as "50000.00" (brief ALG-9 C3).
    pub(crate) net_margin_available: Option<String>,
    /// How many of the positions' rows, the first ones, name their contract in a way the app does not know (rule X2).
    pub(crate) unknown_positions: usize,
    pub(crate) stats: InteractiveStats,
}

impl Desk {
    pub(crate) fn new() -> Self {
        Self {
            base: String::new(),
            unique_keys: HashSet::new(),
            access_tokens: HashMap::new(),
            sessions: HashMap::new(),
            issued: 0,
            return_form: ReturnForm::Query,
            segments: ["NSECM", "NSEFO", "BSECM", "BSEFO"].map(str::to_owned).to_vec(),
            auto_login: None,
            book: Book::Sample,
            margin: MarginAnswer::Normal,
            net_margin_available: None,
            unknown_positions: 0,
            stats: InteractiveStats::default(),
        }
    }

    fn next(&mut self, what: &str) -> String {
        self.issued += 1;
        format!("pretend-{what}-{}", self.issued)
    }

    /// Ends every session, as the broker's daily end of sessions or a login elsewhere does.
    pub(crate) fn end_sessions(&mut self) {
        self.sessions.clear();
    }

    /// The key whose current session `token` is.
    pub(crate) fn session_key(&self, token: Option<&str>) -> Option<PretendKey> {
        let token = token?;
        let key = self.sessions.iter().find(|(_, current)| current.as_str() == token).map(|(key, _)| *key)?;
        KEYS.into_iter().find(|pretend| pretend.key == key)
    }

    /// What the login page sends the window back to after a correct login (rules B2 and B8).
    pub(crate) fn return_address(&mut self, app_key: &str, return_url: &str, user_id: &str) -> Result<Url, String> {
        let pretend = KEYS.into_iter().find(|pretend| pretend.key == app_key).ok_or("Unknown app key")?;
        if !pretend.user_id.eq_ignore_ascii_case(user_id.trim()) {
            return Err("Wrong user ID, password or TOTP".to_owned());
        }
        let mut url = Url::parse(return_url).map_err(|_| "The return URL is not a full address".to_owned())?;
        self.stats.page_logins += 1;
        let access_token = self.next("access");
        match self.return_form {
            ReturnForm::Query => {
                url.query_pairs_mut().append_pair("accessToken", &access_token);
            }
            ReturnForm::Session => {
                let session = json!({ "accessToken": access_token, "userID": pretend.user_id }).to_string();
                url.query_pairs_mut().append_pair("session", &session);
            }
            ReturnForm::Fragment => {
                let route = url.fragment().map_or("!/logIn", |fragment| fragment.split('?').next().unwrap_or(fragment));
                let fragment = format!("{route}?accessToken={access_token}");
                url.set_fragment(Some(&fragment));
            }
            ReturnForm::BrokerError => {
                url.query_pairs_mut()
                    .append_pair("error", "access_denied")
                    .append_pair("error_description", "Login not allowed for this app");
                return Ok(url);
            }
            ReturnForm::NoToken => {
                url.query_pairs_mut().append_pair("status", "done");
                return Ok(url);
            }
        }
        self.access_tokens.insert(access_token, pretend.key);
        Ok(url)
    }
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/hostlookup", post(host_lookup))
        .route("/interactive/thirdparty", get(login_page))
        .route("/interactive/thirdparty/login", post(page_login))
        .route("/interactive/user/session", post(open_session).delete(log_out))
        .route("/interactive/user/balance", get(balance))
        .route(
            "/interactive/orders",
            get(order_book).post(orders::place_order).put(order_call).delete(orders::cancel_order),
        )
        .route("/interactive/orders/trades", get(trade_book))
        .route("/interactive/orders/margindetails", post(margin_details))
        .route("/interactive/portfolio/positions", get(positions))
        .fallback(unknown_call)
}

async fn host_lookup(State(shared): State<Shared>, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::HostLookup).await {
        return failed;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if request["accesspassword"] != HOST_LOOKUP_PASSWORD {
        return error(400, "e-hostlookup-0001", "Invalid access password");
    }
    let version = request.get("version").map(|version| version.as_str().unwrap_or_default().to_owned());
    let mut world = lock(&shared);
    let desk = &mut world.interactive;
    desk.stats.host_lookup_versions.push(version.clone());
    if let Some(name) = version.filter(|name| name != API_VERSION) {
        return error(400, "e-hostlookup-0002", &format!("HostLookUp failed, Specified {name} not found"));
    }
    desk.stats.host_lookups += 1;
    let unique_key = desk.next("unique");
    desk.unique_keys.insert(unique_key.clone());
    let connection = format!("{}/interactive", desk.base);
    success(
        "s-hostlookup-0001",
        "Host lookup successful",
        json!({ "UniqueKey": unique_key, "connectionString": connection, "timeStamp": "", "remarks": "" }),
    )
}

pub(crate) fn query_pairs(query: Option<&str>) -> HashMap<String, String> {
    url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()).into_owned().collect()
}

async fn login_page(State(shared): State<Shared>, RawQuery(query): RawQuery) -> Response {
    let pairs = query_pairs(query.as_deref());
    let app_key = pairs.get("appKey").cloned().unwrap_or_default();
    let return_url = pairs.get("returnURL").cloned().unwrap_or_default();
    let auto_login = {
        let mut world = lock(&shared);
        world.interactive.stats.login_pages += 1;
        world.interactive.auto_login
    };
    let problem = if KEYS.iter().any(|pretend| pretend.key == app_key) { None } else { Some("Unknown app key") };
    let script = match (auto_login, problem) {
        (Some(user), None) => auto_login_script(user),
        _ => String::new(),
    };
    page_with(&app_key, &return_url, problem, &script)
}

/// Fills the form as a person would and sends it, half a second after the page shows.
fn auto_login_script(user: &str) -> String {
    format!(
        "<script>setTimeout(function(){{document.getElementById('user').value='{user}';\
         document.getElementById('password').value='{PASSWORD}';document.getElementById('totp').value='123456';\
         document.querySelector('form').submit();}},500);</script>",
        user = escape(user),
    )
}

async fn page_login(State(shared): State<Shared>, body: Bytes) -> Response {
    let form: HashMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    let field = |name: &str| form.get(name).map(String::as_str).unwrap_or_default();
    let (app_key, return_url) = (field("appKey"), field("returnURL"));
    let totp_ok = field("totp").len() == 6 && field("totp").bytes().all(|b| b.is_ascii_digit());
    if field("password") != PASSWORD || !totp_ok {
        return page(app_key, return_url, Some("Wrong user ID, password or TOTP"));
    }
    let returned = lock(&shared).interactive.return_address(app_key, return_url, field("userID"));
    match returned {
        Ok(url) => (StatusCode::FOUND, [(header::LOCATION, url.to_string())]).into_response(),
        Err(problem) => page(app_key, return_url, Some(&problem)),
    }
}

/// The pretend login page: plain, with no broker's name or look (standard 17.0).
fn page(app_key: &str, return_url: &str, problem: Option<&str>) -> Response {
    page_with(app_key, return_url, problem, "")
}

fn page_with(app_key: &str, return_url: &str, problem: Option<&str>, script: &str) -> Response {
    let problem =
        problem.map_or_else(String::new, |problem| format!("<p class=\"err\" role=\"alert\">{}</p>", escape(problem)));
    let body = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Pretend broker login</title>\
         <style>body{{font-family:system-ui,sans-serif;margin:0;background:#f4f5f7;color:#1f2328}}\
         main{{max-width:360px;margin:48px auto;background:#fff;border:1px solid #d0d7de;border-radius:8px;padding:24px}}\
         h1{{font-size:18px;margin:0 0 4px}}p{{font-size:13px;color:#57606a}}label{{display:block;font-size:13px;margin:12px 0 4px}}\
         input{{width:100%;box-sizing:border-box;padding:8px;border:1px solid #d0d7de;border-radius:6px;font-size:14px}}\
         button{{margin-top:16px;width:100%;padding:9px;border:0;border-radius:6px;background:#1f6feb;color:#fff;font-size:14px}}\
         .err{{color:#cf222e}}</style></head><body><main><h1>Pretend broker login</h1>\
         <p>The pretend XTS for development and tests. Made-up users only: PRETEND01 (investor key), PRETENDDLR (dealer \
         key) or PRETENDPRO (dealer key with one client), password {PASSWORD}, any 6-digit TOTP.</p>{problem}\
         <form method=\"post\" action=\"/interactive/thirdparty/login\">\
         <input type=\"hidden\" name=\"appKey\" value=\"{key}\"><input type=\"hidden\" name=\"returnURL\" value=\"{back}\">\
         <label for=\"user\">User ID</label><input id=\"user\" name=\"userID\" autocomplete=\"off\">\
         <label for=\"password\">Password</label><input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"off\">\
         <label for=\"totp\">TOTP</label><input id=\"totp\" name=\"totp\" inputmode=\"numeric\" autocomplete=\"off\">\
         <button type=\"submit\" id=\"login\">Log in</button></form></main>{script}</body></html>",
        key = escape(app_key),
        back = escape(return_url),
    );
    Html(body).into_response()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

async fn open_session(State(shared): State<Shared>, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::InteractiveSession).await {
        return failed;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let text = |name: &str| request[name].as_str().unwrap_or_default().to_owned();
    let mut world = lock(&shared);
    let desk = &mut world.interactive;
    desk.stats.session_requests.push(SessionRequest::of(&request));
    let Some(pretend) =
        KEYS.into_iter().find(|pretend| pretend.key == text("appKey") && pretend.secret == text("secretKey"))
    else {
        desk.stats.refused_sessions += 1;
        return error(400, "e-user-0005", "Invalid appKey or secretKey");
    };
    if !desk.unique_keys.remove(&text("uniqueKey")) {
        desk.stats.refused_sessions += 1;
        return error(400, "e-user-0011", "Invalid uniqueKey");
    }
    // brief ALG-13 W12: the key and secret alone, with source WEBAPI and no access token, as the owner's broker took it
    let key_and_secret = text("accessToken").is_empty() && text("source") == KEY_AND_SECRET_SOURCE;
    if !key_and_secret && desk.access_tokens.remove(&text("accessToken")) != Some(pretend.key) {
        desk.stats.refused_sessions += 1;
        return error(400, "e-user-0012", "Invalid accessToken");
    }
    // One session per key: a new session ends the one before.
    let session_token = desk.next("session");
    desk.sessions.insert(pretend.key, session_token.clone());
    desk.stats.sessions_opened += 1;
    let segments: Vec<Value> =
        desk.segments.iter().map(|segment| json!({ "key": segment, "value": segment })).collect();
    success(
        "s-user-0001",
        "Login successful",
        json!({
            "token": session_token,
            "userID": pretend.user_id,
            "isInvestorClient": !pretend.dealer,
            "clientCodes": pretend.clients,
            "exchangeSegmentArray": segments,
        }),
    )
}

async fn log_out(State(shared): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(failed) = before(&shared, Call::InteractiveLogout).await {
        return failed;
    }
    let mut world = lock(&shared);
    let desk = &mut world.interactive;
    let Some(pretend) = desk.session_key(token(&headers)) else {
        return session_error();
    };
    desk.sessions.remove(pretend.key);
    desk.stats.logouts += 1;
    success("s-user-0002", "successfully logout from all API.", Value::Null)
}

async fn balance(State(shared): State<Shared>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    if let Some(failed) = before(&shared, Call::Balance).await {
        return failed;
    }
    let client = query_pairs(query.as_deref()).get("clientID").cloned();
    let mut world = lock(&shared);
    let desk = &mut world.interactive;
    let Some(pretend) = desk.session_key(token(&headers)) else {
        return session_error();
    };
    desk.stats.balance_reads += 1;
    desk.stats.balance_clients.push(client.clone());
    if pretend.dealer && !client.as_deref().is_some_and(|client| pretend.clients.contains(&client)) {
        return error(400, "e-balance-0002", "clientID is mandatory for a dealer and must be one of its clients");
    }
    // the sample book's two open legs use margin and carry MTM; an empty book uses none
    let (used, available, mtm) = match desk.book {
        Book::Sample => ("125000.50", "574999.50", "848.25"),
        Book::Empty => ("0.00", "700000.00", "0"),
    };
    let available = desk.net_margin_available.clone().unwrap_or_else(|| available.to_owned());
    success(
        "s-user-0003",
        "Balance retrieved",
        json!({
            "BalanceList": [{
                "limitHeader": "ALL|ALL|ALL",
                "limitObject": {
                    "RMSSubLimits": {
                        "cashAvailable": "500000.00",
                        "collateral": "200000.00",
                        "marginUtilized": used,
                        "netMarginAvailable": available,
                        "MTM": mtm,
                        "UnrealizedMTM": mtm,
                        "RealizedMTM": "0"
                    },
                    "AccountID": client.unwrap_or_else(|| pretend.clients[0].to_owned())
                }
            }]
        }),
    )
}

/// Changing an order (Modify Order): the app never changes an order (brief ALG-9 C6 cancels and sends again), so the
/// pretend has no such call, as XTS would answer a method it does not have; counted with the order calls.
async fn order_call(State(shared): State<Shared>) -> StatusCode {
    lock(&shared).interactive.stats.order_calls += 1;
    StatusCode::METHOD_NOT_ALLOWED
}

/// Every other address is unknown. A call that would change orders or positions (bracket and cover orders, cancel
/// all, position conversion) is counted with the order calls.
async fn unknown_call(State(shared): State<Shared>, method: Method, uri: Uri) -> StatusCode {
    let path = uri.path();
    let changes_orders = path.starts_with("/interactive/orders") || path.starts_with("/interactive/portfolio");
    if changes_orders && method != Method::GET {
        lock(&shared).interactive.stats.order_calls += 1;
    }
    StatusCode::NOT_FOUND
}

/// The margin calculator (XTS Interactive "Regular Order Margin"): `{portfolio: [...]}` in, `{brokerageDeatils:
/// {IsValid, MarginRequired, MarginAvailable, MarginShortfall, ErrorMessage}}` out, with made-up figures.
async fn margin_details(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(failed) = before(&shared, Call::Margin).await {
        return failed;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut world = lock(&shared);
    let contracts = world.dataset.contracts();
    let desk = &mut world.interactive;
    if desk.session_key(token(&headers)).is_none() {
        return session_error();
    }
    desk.stats.margin_checks += 1;
    let Some(portfolio) = request["portfolio"].as_array().filter(|lines| !lines.is_empty()) else {
        return error(400, "e-margin-0001", "portfolio is mandatory");
    };
    let request_failed = || error(400, "e-calculatemargin-0003", "Request Failed");
    // The document's example gives the price as a number (rule X4).
    if portfolio.iter().any(|line| !line["price"].is_number()) {
        return request_failed();
    }
    let mut required_paise = 0_i64;
    for line in portfolio {
        let id = line["exchangeInstrumentId"].as_u64().unwrap_or_default();
        let segment = line["exchange"].as_u64().and_then(|segment| u16::try_from(segment).ok()).unwrap_or_default();
        let Some(contract) = contracts.iter().find(|contract| contract.id == id && contract.segment == segment) else {
            return error(400, "e-margin-0002", "Instrument not found");
        };
        let lots = line["quantity"].as_i64().unwrap_or_default();
        let price_paise = (line["price"].as_f64().unwrap_or_default() * 100.0).round() as i64;
        required_paise += pretend_margin_paise(contract, line["orderSide"].as_str() == Some("SELL"), lots, price_paise);
    }
    let required = required_paise as f64 / 100.0;
    let (valid, available, shortfall, words) = match desk.margin {
        MarginAnswer::Normal => (true, required * 2.0, 0.0, ""),
        MarginAnswer::AccountShort => (false, required / 2.0, required / 2.0, "Insufficient margin"),
        MarginAnswer::Refused => (false, 0.0, 0.0, "Order not allowed in this contract"),
        MarginAnswer::RequestFailed => return request_failed(),
    };
    success(
        "s-orders-0005",
        "Margin details",
        json!({ "brokerageDeatils": {
            "IsValid": valid,
            "MarginRequired": required,
            "MarginAvailable": available,
            "MarginShortfall": shortfall,
            "ErrorMessage": words,
        }}),
    )
}

/// Made-up margin: a sold option blocks 12% of strike x units, a bought one its premium (price x units).
pub fn pretend_margin_paise(contract: &Contract, sold: bool, lots: i64, price_paise: i64) -> i64 {
    let units = lots * i64::from(contract.lot_size);
    if sold { contract.strike * 100 * units * 12 / 100 } else { price_paise * units }
}

/// Which pretend book read is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BookRead {
    Orders,
    Trades,
    Positions,
}

async fn order_book(State(shared): State<Shared>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    book_read(&shared, &headers, query.as_deref(), BookRead::Orders).await
}

async fn trade_book(State(shared): State<Shared>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    book_read(&shared, &headers, query.as_deref(), BookRead::Trades).await
}

async fn positions(State(shared): State<Shared>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    book_read(&shared, &headers, query.as_deref(), BookRead::Positions).await
}

/// The order book, trade book or positions of the session's client (a dealer key names it with `clientID`): the
/// sample book's rows, then those of the orders placed here.
async fn book_read(shared: &Shared, headers: &HeaderMap, query: Option<&str>, read: BookRead) -> Response {
    let call = match read {
        BookRead::Orders => Call::Orders,
        BookRead::Trades => Call::TradeBook,
        BookRead::Positions => Call::Positions,
    };
    if let Some(failed) = before(shared, call).await {
        return failed;
    }
    let pairs = query_pairs(query);
    let client = pairs.get("clientID").cloned();
    let mut world = lock(shared);
    let sample = SampleContracts::find(&world.dataset);
    let desk = &mut world.interactive;
    let Some(pretend) = desk.session_key(token(headers)) else {
        return session_error();
    };
    match read {
        BookRead::Orders => desk.stats.order_book_reads += 1,
        BookRead::Trades => desk.stats.trade_book_reads += 1,
        BookRead::Positions => desk.stats.position_reads += 1,
    }
    desk.stats.book_clients.push(client.clone());
    if pretend.dealer && !client.as_deref().is_some_and(|client| pretend.clients.contains(&client)) {
        return error(400, "e-portfolio-0002", "clientID is mandatory for a dealer and must be one of its clients");
    }
    if read == BookRead::Positions && !pairs.get("dayOrNet").is_some_and(|value| value.eq_ignore_ascii_case("NetWise"))
    {
        return error(400, "e-portfolio-0001", "dayOrNet must be DayWise or NetWise");
    }
    let client = client.unwrap_or_else(|| pretend.clients[0].to_owned());
    let sample = sample.filter(|_| desk.book == Book::Sample);
    match read {
        BookRead::Orders => {
            let mut rows = sample.map_or_else(Vec::new, |sample| sample.orders(pretend.user_id, &client));
            rows.extend(orders::order_rows(&world, pretend.user_id, &client));
            success("s-orders-0001", "Success order book", Value::Array(rows))
        }
        BookRead::Trades => {
            let rows = orders::trade_rows(&world, pretend.user_id, &client);
            success("s-orders-0004", "Success trade book", Value::Array(rows))
        }
        BookRead::Positions => {
            let mut rows = sample.map_or_else(Vec::new, |sample| sample.positions(&client));
            for (contract, bought, sold, value) in orders::own_positions(&world, &client) {
                rows.push(orders::position_row(&client, &contract, bought, sold, value));
            }
            let mut rows: Vec<Value> = rows.into_iter().map(owners_broker_position).collect();
            for row in rows.iter_mut().take(world.interactive.unknown_positions) {
                if let Some(fields) = row.as_object_mut()
                    && let Some(contract) = fields.remove("ExchangeInstrumentId")
                {
                    fields.insert("InstrumentToken".to_owned(), contract);
                }
            }
            success("s-portfolio-0009", "Success get position", json!({ "positionList": rows }))
        }
    }
}

/// A position of the document's shape as the owner's broker gives it (his read-only test of 2026-12-23): every value as
/// text, the contract number as `ExchangeInstrumentId`.
fn owners_broker_position(row: Value) -> Value {
    let Value::Object(fields) = row else { return row };
    fields
        .into_iter()
        .map(|(name, value)| match (name.as_str(), value) {
            ("ExchangeInstrumentID", value) => ("ExchangeInstrumentId".to_owned(), text_of(value)),
            ("statisticsLevel", value) => ("StatisticsLevel".to_owned(), value),
            ("isInterOpPosition", _) => ("IsInterOpPosition".to_owned(), json!(false)),
            ("MessageCode" | "MessageVersion" | "TokenID" | "ApplicationType" | "SequenceNumber", value) => {
                (name, value)
            }
            (_, value) => (name, text_of(value)),
        })
        .collect()
}

fn text_of(value: Value) -> Value {
    match value {
        Value::Number(number) => Value::String(number.to_string()),
        other => other,
    }
}

/// The NIFTY contracts of the sample book: its first expiry more than a day after the list's trading day (so the
/// orders are not on an expiry about to roll), strikes 24300 and 24100.
#[derive(Debug, Clone, Copy)]
struct SampleContracts {
    trading_day: Date,
    call_24300: Contract,
    put_24300: Contract,
    put_24100: Contract,
}

impl SampleContracts {
    fn find(dataset: &Dataset) -> Option<Self> {
        let nifty = dataset.underlyings.iter().position(|underlying| underlying.name == "NIFTY")?;
        let after = dataset.trading_day.tomorrow().ok()?;
        let expiry = *dataset.underlyings[nifty].expiries.iter().find(|expiry| **expiry > after)?;
        let contracts = dataset.contracts();
        let contract = |strike: i64, is_call: bool| {
            contracts
                .iter()
                .copied()
                .find(|c| c.underlying == nifty && c.expiry == expiry && c.strike == strike && c.is_call == is_call)
        };
        Some(Self {
            trading_day: dataset.trading_day,
            call_24300: contract(24300, true)?,
            put_24300: contract(24300, false)?,
            put_24100: contract(24100, false)?,
        })
    }

    /// "15-12-2026 10:12:45": the document's form of an IST time on the trading day.
    fn time(&self, hour: i8, minute: i8, second: i8) -> String {
        self.trading_day.to_datetime(Time::constant(hour, minute, second, 0)).strftime("%d-%m-%Y %H:%M:%S").to_string()
    }

    fn orders(&self, user_id: &str, client: &str) -> Vec<Value> {
        let order = |id: u64, contract: &Contract, side: &str, kind: &str, quantity: u32, filled: bool| {
            let (price, average, status) = match (kind, filled) {
                ("Limit", false) => (json!(118.0), json!(0), "Cancelled"),
                (_, true) if side == "BUY" => (json!(0), json!(164.9), "Filled"),
                _ => (json!(0), json!(201.7), "Filled"),
            };
            let placed = match id {
                1_210_483_328 => self.time(10, 12, 45),
                1_210_483_327 => self.time(10, 12, 44),
                _ => self.time(9, 41, 3),
            };
            json!({
                "LoginID": user_id, "ClientID": client, "AppOrderID": id, "OrderReferenceID": "",
                "GeneratedBy": "TWSAPI", "ExchangeOrderID": format!("1300000{id}"), "OrderCategoryType": "NORMAL",
                "ExchangeSegment": "NSEFO", "ExchangeInstrumentID": contract.id, "OrderSide": side, "OrderType": kind,
                "ProductType": "NRML", "TimeInForce": "DAY", "OrderPrice": price, "OrderQuantity": quantity,
                "OrderStopPrice": 0, "OrderStatus": status, "OrderAverageTradedPrice": average,
                "LeavesQuantity": if filled { 0 } else { quantity }, "CumulativeQuantity": if filled { quantity } else { 0 },
                "OrderDisclosedQuantity": 0, "OrderGeneratedDateTime": placed, "ExchangeTransactTime": placed,
                "LastUpdateDateTime": placed, "OrderExpiryDate": "01-01-1980 00:00:00", "CancelRejectReason": "",
                "OrderUniqueIdentifier": "", "OrderLegStatus": "SingleOrderLeg", "BoLegDetails": 0, "IsSpread": false,
                "BoEntryOrderId": "", "MessageCode": 9004, "MessageVersion": 4, "TokenID": 0, "ApplicationType": 0,
                "SequenceNumber": 0
            })
        };
        vec![
            order(1_210_483_328, &self.put_24300, "SELL", "Market", 65, true),
            order(1_210_483_327, &self.call_24300, "BUY", "Market", 65, true),
            order(1_210_471_190, &self.put_24100, "BUY", "Limit", 130, false),
        ]
    }

    fn positions(&self, client: &str) -> Vec<Value> {
        let symbol = |contract: &Contract| {
            let kind = if contract.is_call { "CE" } else { "PE" };
            let expiry = contract.expiry;
            format!("NIFTY{}{:02}{:02}{}{kind}", expiry.year() % 100, expiry.month(), expiry.day(), contract.strike)
        };
        let position = |contract: &Contract, bought: u32, sold: u32, average: f64, mtm: f64| {
            let amount = average * 65.0;
            let (buy_average, sell_average) = if bought > 0 { (average, 0.0) } else { (0.0, average) };
            let (buy_amount, sell_amount) = if bought > 0 { (amount, 0.0) } else { (0.0, amount) };
            json!({
                "AccountID": client, "TradingSymbol": symbol(contract), "ExchangeSegment": "NSEFO",
                "ExchangeInstrumentID": contract.id, "ProductType": "NRML", "Marketlot": contract.lot_size,
                "Multiplier": 1, "BuyAveragePrice": buy_average, "SellAveragePrice": sell_average,
                "OpenBuyQuantity": bought, "OpenSellQuantity": sold, "Quantity": i64::from(bought) - i64::from(sold),
                "BuyAmount": buy_amount, "SellAmount": sell_amount, "NetAmount": sell_amount - buy_amount,
                "UnrealizedMTM": mtm, "RealizedMTM": 0, "MTM": mtm, "BEP": average,
                "SumOfTradedQuantityAndPriceBuy": buy_amount, "SumOfTradedQuantityAndPriceSell": sell_amount,
                "statisticsLevel": "ParentLevel", "isInterOpPosition": "false", "MessageCode": 9002,
                "MessageVersion": 1, "TokenID": 0, "ApplicationType": 0, "SequenceNumber": 0
            })
        };
        vec![position(&self.call_24300, 65, 0, 164.9, 419.25), position(&self.put_24300, 0, 65, 201.7, 429.0)]
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn the_login_page_sends_the_token_back_in_each_of_the_documents_forms() {
        let mut desk = Desk::new();
        let query = desk.return_address(INVESTOR.key, "https://broker-login.invalid/return", "PRETEND01").unwrap();
        assert!(query.query().unwrap().starts_with("accessToken=pretend-access-"));
        desk.return_form = ReturnForm::Session;
        let session = desk.return_address(INVESTOR.key, "https://broker-login.invalid/return", "pretend01").unwrap();
        assert!(session.query_pairs().any(|(name, value)| name == "session" && value.contains("\"accessToken\"")));
        desk.return_form = ReturnForm::Fragment;
        let fragment = desk.return_address(INVESTOR.key, "https://x.invalid/testapi#!/logIn", "PRETEND01").unwrap();
        assert!(fragment.fragment().unwrap().starts_with("!/logIn?accessToken=pretend-access-"));
        assert!(desk.return_address(INVESTOR.key, "https://broker-login.invalid/return", "SOMEONE").is_err());
        assert!(desk.return_address("unknown", "https://broker-login.invalid/return", "PRETEND01").is_err());
    }

    #[test]
    fn the_sample_book_is_nifty_on_its_first_expiry_more_than_a_day_away() {
        let sample = SampleContracts::find(&Dataset::standard(date(2026, 12, 14))).unwrap();
        assert_eq!(sample.call_24300.expiry, date(2026, 12, 22), "not Tue 15 Dec, the next day");
        assert_eq!((sample.call_24300.strike, sample.call_24300.is_call), (24300, true));
        assert_eq!((sample.put_24300.strike, sample.put_24100.strike), (24300, 24100));
        let orders = sample.orders("PRETEND01", "PRETEND01");
        assert_eq!(orders.len(), 3);
        assert_eq!(orders[0]["OrderGeneratedDateTime"], "14-12-2026 10:12:45");
        let positions = sample.positions("PRETEND01");
        let total: f64 = positions.iter().map(|position| position["MTM"].as_f64().unwrap()).sum();
        assert!((total - 848.25).abs() < 1e-9, "the balance's MTM");
        assert_eq!(positions[1]["Quantity"], -65);
    }

    #[test]
    fn the_page_escapes_what_it_shows() {
        assert_eq!(escape("\"><script>"), "&quot;&gt;&lt;script&gt;");
    }
}
