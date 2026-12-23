//! The XTS Interactive API's login, session and read calls (brief ALG-6 rules B1, B2, B6, B8, C2, C3 and C7; decision
//! 0028), from the "User" section of the owner's Trimmed Interactive API document:
//!
//! 1. the host lookup (`POST <server>/hostlookup`) gives the API's address (`connectionString`) and a unique key;
//! 2. the broker's own login page, `<connectionString>/thirdparty?appKey=..&returnURL=..`, opens in the app's login
//!    window, where the person types user ID, password and TOTP; the broker sends the window to the return URL with
//!    an access token, which [`access_token`] reads;
//! 3. a fresh host lookup, then `POST <connectionString>/user/session` with key, secret, unique key and access token
//!    opens the API session: a token valid for at most 24 hours, the client codes and the exchange segments.
//!
//! The document's order puts the host lookup after the login page; the app also makes one before it, only to learn
//! the page's address (the API's path differs between brokers, such as `/interactive` or `/1interactive`). Each host
//! lookup sends the account's API version, typed on its form (brief ALG-12 rule V1, decision 0041).
//!
//! An account can also log in with the key and secret alone (brief ALG-13 W4, decision 0042), as the older XTS document
//! and Symphony's own clients do: one host lookup, then the session login with key, secret, unique key and source
//! WEBAPI, no access token and no login page. The owner's broker took it on 2026-12-18; its page refused his key. With the
//! session, the balance, the order book and the positions are read (the last two in `book`). What the document leaves
//! unclear is marked UNVERIFIED and is checked at the owner's first login. The order calls of live runs are in
//! `orders` (brief ALG-9); every read of an account, whoever asks for it, goes at most once a second per kind (C10).

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use rust_decimal::Decimal;
use rustls::ClientConfig;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::Instant;
use url::Url;

use super::book::{BrokerOrder, BrokerPosition, NET_POSITIONS, Unread, read_order_book, read_positions};
use super::margin::{MARGIN_TIMEOUT, MarginAnswer, MarginLine, margin_request, read_margin};
use super::rest::{CALL_TIMEOUT, Call, LOGIN_SOURCE, XtsError, bad, http_client, send, session};
use crate::brokers::{ApiVersion, ServerAddress};
use crate::platform::config::Secret;

/// The host lookup's fixed password, as the document gives it. The version that goes with it is the account's (brief
/// ALG-12): the document's request example says `interactive_1.0.1`, its code examples `interactive_1.0.2`, and the
/// owner's broker refused `interactive_1.0.2` on 2026-12-18.
const HOST_LOOKUP_PASSWORD: &str = "2021HostLookUpAccess";
/// Session checks (once a minute, rule B6) and the screen's reads (rules C2 and C3): one try each, the next check or
/// read is the retry.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest broker message kept from a return address that carries an error instead of a token.
const MAX_BROKER_WORDS: usize = 200;
/// Brief ALG-9 C10 (PICK 104): the broker's limit on each kind of read, per account.
pub const READ_GAP: Duration = Duration::from_secs(1);

/// The Interactive API's address on the broker's servers, from the host lookup, such as
/// `https://xts.example.com/interactive`. For an https:// server it must be https:// too: an encrypted server is never
/// moved to plain http (brief ALG-11 rule H2). For a plain http:// server it may be http:// or https://, on any host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiAddress {
    url: Url,
}

impl ApiAddress {
    /// Reads the host lookup's `connectionString`.
    pub fn parse(text: &str, server: &ServerAddress) -> Result<Self, XtsError> {
        let url = Url::parse(text.trim()).map_err(|_| bad("the host lookup gave no usable API address"))?;
        match (url.scheme(), server.is_encrypted()) {
            ("https", _) | ("http", false) => {}
            (_, true) => return Err(bad("the host lookup gave an API address that is not https")),
            (_, false) => return Err(bad("the host lookup gave an API address that is not http or https")),
        }
        if url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(bad("the host lookup gave an API address with more than a server and path"));
        }
        Ok(Self { url })
    }

    /// The address with `path` added, such as `https://xts.example.com/interactive/user/session`.
    pub fn join(&self, path: &str) -> Url {
        let mut url = self.url.clone();
        let base = url.path().trim_end_matches('/').to_owned();
        url.set_path(&format!("{base}{path}"));
        url
    }

    /// The broker's login page for `key`, returning to `return_url` (rule B2). It carries the key, so it is opened but
    /// never logged or shown whole: the login window's title shows it without the part after "?" (rule B7).
    pub fn login_page(&self, key: &Secret, return_url: &Url) -> Url {
        let mut url = self.join("/thirdparty");
        url.query_pairs_mut().append_pair("appKey", key.expose()).append_pair("returnURL", return_url.as_str());
        url
    }

    /// Whether the API is on this computer itself (127.0.0.1 or ::1): the pretend XTS. A development build sends live
    /// orders only there (brief ALG-9 C12).
    pub fn is_this_computer(&self) -> bool {
        match self.url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        }
    }

    /// Host and path, such as `xts.example.com/interactive`: safe to log and show.
    pub fn describe(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}{}", self.url.path().trim_end_matches('/')),
            None => format!("{host}{}", self.url.path().trim_end_matches('/')),
        }
    }
}

impl std::fmt::Display for ApiAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.url.as_str().trim_end_matches('/'))
    }
}

/// What the host lookup gives.
#[derive(Debug, Clone)]
pub struct HostLookup {
    pub api: ApiAddress,
    pub unique_key: Secret,
}

/// Whether the key is an investor's (one client) or a dealer's (several clients; every call then names the client).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Investor,
    Dealer,
}

impl KeyKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            KeyKind::Investor => "investor",
            KeyKind::Dealer => "dealer",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [KeyKind::Investor, KeyKind::Dealer].into_iter().find(|kind| kind.as_str() == text)
    }
}

/// What a successful session login gives (rule B1).
#[derive(Debug, Clone)]
pub struct InteractiveLogin {
    pub token: Secret,
    pub user_id: String,
    pub kind: KeyKind,
    /// The investor's one client, or the dealer's clients.
    pub client_codes: Vec<String>,
    /// The exchange segments the account may trade, such as NSEFO (rule C7).
    pub segments: Vec<String>,
}

/// The account's margin, as the broker's balance answer gives it (rule C2: available margin is "net margin
/// available" = cash available + collateral - margin used).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Balance {
    pub cash_available: Decimal,
    pub collateral: Decimal,
    pub margin_used: Decimal,
    pub net_margin_available: Decimal,
    pub mtm: Option<Decimal>,
    pub realized_mtm: Option<Decimal>,
    pub unrealized_mtm: Option<Decimal>,
}

/// An open API session: where it lives, its token and, for a dealer key, the client every call names.
#[derive(Debug, Clone)]
pub struct ApiSession {
    pub api: ApiAddress,
    pub token: Secret,
    /// The client a dealer key's calls name (`clientID`); `None` for an investor key.
    pub dealer_client: Option<String>,
}

/// The kinds of read the broker limits to one a second each (brief ALG-9 C10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadKind {
    Balance = 0,
    OrderBook = 1,
    TradeBook = 2,
    Positions = 3,
}

/// When each kind of read last went out. Shared by every clone of an account's client, so the Interactive API screen,
/// the session check and the live runs' following of their orders all count against the same limit; a read waits its
/// turn, oldest first.
#[derive(Debug, Default)]
struct ReadPacer {
    last: [Mutex<Option<Instant>>; 4],
}

impl ReadPacer {
    async fn wait_turn(&self, kind: ReadKind) {
        let mut last = self.last[kind as usize].lock().await;
        if let Some(at) = *last {
            tokio::time::sleep_until(at + READ_GAP).await;
        }
        *last = Some(Instant::now());
    }
}

/// The XTS Interactive client for one account's server.
#[derive(Debug, Clone)]
pub struct InteractiveClient {
    http: reqwest::Client,
    server: ServerAddress,
    pacer: Arc<ReadPacer>,
}

impl InteractiveClient {
    pub fn new(server: ServerAddress, tls: &Arc<ClientConfig>) -> Result<Self, XtsError> {
        Ok(Self { http: http_client(&server, tls)?, server, pacer: Arc::default() })
    }

    pub fn server(&self) -> &ServerAddress {
        &self.server
    }

    /// The HTTP client, for the order calls in `orders`.
    pub(super) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The host lookup (rule B1): the API's address and a unique key for the session login, asked with the account's
    /// API version (brief ALG-12 V1).
    pub async fn host_lookup(&self, version: Option<&ApiVersion>) -> Result<HostLookup, XtsError> {
        let body = host_lookup_request(version);
        let url = self.server.join("/hostlookup");
        let result =
            send(&self.http, Call { method: Method::POST, url, token: None, body: Some(body), timeout: CALL_TIMEOUT })
                .await?;
        read_host_lookup(&result, &self.server)
    }

    /// Opens the API session (rule B1) with the access token from the broker's login page, or, with `None`, with the
    /// key and secret alone (brief ALG-13 W4).
    pub async fn open_session(
        &self,
        lookup: &HostLookup,
        key: &Secret,
        secret: &Secret,
        access_token: Option<&Secret>,
    ) -> Result<InteractiveLogin, XtsError> {
        let body = session_request(key, secret, &lookup.unique_key, access_token);
        let result = send(
            &self.http,
            Call {
                method: Method::POST,
                url: lookup.api.join("/user/session"),
                token: None,
                body: Some(body),
                timeout: CALL_TIMEOUT,
            },
        )
        .await?;
        read_session(&result)
    }

    /// Ends the API session (not the person's login in the broker's own terminal, rule B1).
    pub async fn log_out(&self, session: &ApiSession) -> Result<(), XtsError> {
        send(
            &self.http,
            Call {
                method: Method::DELETE,
                url: session.api.join("/user/session"),
                token: Some(&session.token),
                body: None,
                timeout: CALL_TIMEOUT,
            },
        )
        .await
        .map(drop)
        .map_err(session_ended)
    }

    /// The account's balance (rules B6 and C2): read with every session check, so a refusal that names the session
    /// or token means the broker ended it. One try: the caller checks or reads again later.
    pub async fn balance(&self, session: &ApiSession) -> Result<Balance, XtsError> {
        let result = self.read(session, ReadKind::Balance, "/user/balance", &[]).await?;
        read_balance(&result)
    }

    /// The account's order book at the broker (rule C3): today's orders, read-only, with the rows that could not be
    /// read. One try: the screen reads it again 10 s later.
    pub async fn order_book(&self, session: &ApiSession) -> Result<(Vec<BrokerOrder>, Unread), XtsError> {
        let result = self.read(session, ReadKind::OrderBook, "/orders", &[]).await?;
        read_order_book(&result)
    }

    /// The account's net positions at the broker (rule C3), read-only. A row the app cannot read fails the read (rule
    /// X2): left out, it would pass for a contract the broker does not hold.
    pub async fn positions(&self, session: &ApiSession) -> Result<Vec<BrokerPosition>, XtsError> {
        let result =
            self.read(session, ReadKind::Positions, "/portfolio/positions", &[("dayOrNet", NET_POSITIONS)]).await?;
        let (positions, unread) = read_positions(&result)?;
        if unread.rows > 0 {
            let all = positions.len() + unread.rows;
            tracing::warn!(event = "broker.rows_unreadable", kind = "positions", rows = unread.rows, all, fields = %unread.field_names(), "Some of the broker's position rows could not be read, so its positions count as not read");
            let problem = format!("{} of {all} position rows are in a form this app does not know", unread.rows);
            return Err(XtsError::BadAnswer(problem));
        }
        Ok(positions)
    }

    /// The broker's margin calculator (brief ALG-8 C6, PICK 11): what these orders need, asked within 3 seconds. It
    /// places nothing. One try: the run that asked pauses if it gets no answer.
    pub async fn margin_required(
        &self,
        session: &ApiSession,
        user_id: &str,
        lines: &[MarginLine],
    ) -> Result<MarginAnswer, XtsError> {
        let body = margin_request(session.dealer_client.as_deref(), user_id, lines);
        let call = Call {
            method: Method::POST,
            url: session.api.join("/orders/margindetails"),
            token: Some(&session.token),
            body: Some(body),
            timeout: MARGIN_TIMEOUT,
        };
        let result = send(&self.http, call).await.map_err(session_ended)?;
        read_margin(&result)
    }

    /// A read with the session's token, in its turn (brief ALG-9 C10); a dealer key's read names its client
    /// (`clientID`). A refusal that names the session or token means the broker ended it.
    pub(super) async fn read(
        &self,
        session: &ApiSession,
        kind: ReadKind,
        path: &str,
        pairs: &[(&str, &str)],
    ) -> Result<Value, XtsError> {
        self.pacer.wait_turn(kind).await;
        let mut url = session.api.join(path);
        let client = session.dealer_client.as_deref().map(|client| ("clientID", client));
        let pairs: Vec<(&str, &str)> = pairs.iter().copied().chain(client).collect();
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        send(
            &self.http,
            Call { method: Method::GET, url, token: Some(&session.token), body: None, timeout: CHECK_TIMEOUT },
        )
        .await
        .map_err(session_ended)
    }
}

fn session_ended(error: XtsError) -> XtsError {
    session(error)
}

/// The host lookup's request: the fixed password, and the account's API version when it has one (brief ALG-12 V1 and
/// V4: an empty field sends none).
pub fn host_lookup_request(version: Option<&ApiVersion>) -> Value {
    let mut body = json!({ "accesspassword": HOST_LOOKUP_PASSWORD });
    if let Some(version) = version {
        body["version"] = json!(version.as_str());
    }
    body
}

/// The session login's request (rule B1): the key, the secret and the host lookup's unique key, with the access token
/// the broker's login page returned, or for the login with the key and secret alone (brief ALG-13 W4) with source
/// WEBAPI and no access token.
pub fn session_request(key: &Secret, secret: &Secret, unique_key: &Secret, access_token: Option<&Secret>) -> Value {
    let mut body = json!({ "appKey": key.expose(), "secretKey": secret.expose(), "uniqueKey": unique_key.expose() });
    match access_token {
        Some(token) => body["accessToken"] = json!(token.expose()),
        None => body["source"] = json!(LOGIN_SOURCE),
    }
    body
}

/// The host lookup's `result`: `{UniqueKey, connectionString, timeStamp, remarks}`.
pub fn read_host_lookup(result: &Value, server: &ServerAddress) -> Result<HostLookup, XtsError> {
    let text = |names: &[&str]| {
        names.iter().find_map(|name| result.get(*name).and_then(Value::as_str)).filter(|text| !text.is_empty())
    };
    let unique_key = text(&["UniqueKey", "uniqueKey"]).ok_or_else(|| bad("the host lookup gave no unique key"))?;
    let api = text(&["connectionString", "ConnectionString"]).ok_or_else(|| bad("the host lookup gave no address"))?;
    Ok(HostLookup { api: ApiAddress::parse(api, server)?, unique_key: Secret::new(unique_key) })
}

/// The session login's `result` (rule B1, A5): token, userID, isInvestorClient, clientCodes, exchangeSegmentArray.
pub fn read_session(result: &Value) -> Result<InteractiveLogin, XtsError> {
    let token = result
        .get("token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| bad("the session answer has no token"))?;
    let client_codes: Vec<String> = result
        .get("clientCodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .map(str::to_owned)
        .collect();
    // UNVERIFIED: without isInvestorClient, one client code means an investor key.
    let investor = result.get("isInvestorClient").and_then(Value::as_bool).unwrap_or(client_codes.len() == 1);
    let user_id = result.get("userID").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    let kind = if investor { KeyKind::Investor } else { KeyKind::Dealer };
    let client_codes = match kind {
        // UNVERIFIED: an investor answer without clientCodes uses the user ID as the client code.
        KeyKind::Investor if client_codes.is_empty() && !user_id.is_empty() => vec![user_id.clone()],
        _ => client_codes,
    };
    // The document's example pairs "key": "BSEFO" with "value": "MCXFO", so the segment names are read from "key".
    let segments = result
        .get("exchangeSegmentArray")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|segment| segment.get("key").and_then(Value::as_str).or_else(|| segment.as_str()))
        .map(|name| name.trim().to_uppercase())
        .collect();
    Ok(InteractiveLogin { token: Secret::new(token), user_id, kind, client_codes, segments })
}

/// The balance answer's `result`: `BalanceList` (one object, or a list whose "ALL|ALL|ALL" entry is used) with
/// `limitObject.RMSSubLimits`.
pub fn read_balance(result: &Value) -> Result<Balance, XtsError> {
    let list = result.get("BalanceList").ok_or_else(|| bad("the balance answer has no BalanceList"))?;
    let entry = match list {
        Value::Array(entries) => entries
            .iter()
            .find(|entry| entry.get("limitHeader").and_then(Value::as_str) == Some("ALL|ALL|ALL"))
            .or_else(|| entries.first())
            .ok_or_else(|| bad("the balance answer's BalanceList is empty"))?,
        other => other,
    };
    let limits = entry
        .get("limitObject")
        .and_then(|limits| limits.get("RMSSubLimits"))
        .ok_or_else(|| bad("the balance answer has no RMSSubLimits"))?;
    let amount = |name: &str| limits.get(name).and_then(decimal);
    let required = |name: &str| amount(name).ok_or_else(|| bad(&format!("the balance answer has no {name}")));
    Ok(Balance {
        cash_available: required("cashAvailable")?,
        collateral: required("collateral")?,
        margin_used: required("marginUtilized")?,
        net_margin_available: required("netMarginAvailable")?,
        mtm: amount("MTM"),
        realized_mtm: amount("RealizedMTM"),
        unrealized_mtm: amount("UnrealizedMTM"),
    })
}

/// A JSON number or numeric text as a decimal, from its written digits (never through binary floating point,
/// standard 5.14).
pub(super) fn decimal(value: &Value) -> Option<Decimal> {
    let text = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.trim().to_owned(),
        _ => return None,
    };
    text.parse::<Decimal>().ok().or_else(|| Decimal::from_scientific(&text).ok())
}

/// Why the return address gave no access token (rule B8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoToken {
    /// The broker sent its own words instead, such as an error description.
    BrokerSaid(String),
    /// Nothing usable: the names of the address's parts, for the log (never their values).
    Missing { parts: Vec<String> },
}

/// The access token from the address the broker sent the login window to (rules B2 and B8). The document says it
/// comes "as a URL query parameter" (`accessToken`); its screenshot shows it inside a `session` value with the user
/// ID; some pages put the query after a `#!/...` fragment. All three forms are read. UNVERIFIED until the owner's first
/// login shows which one the broker sends.
pub fn access_token(returned: &Url) -> Result<Secret, NoToken> {
    let mut pairs: Vec<(String, String)> =
        returned.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    if let Some(fragment) = returned.fragment() {
        let query = fragment.split_once('?').map_or(fragment, |(_, query)| query);
        if query.contains('=') {
            pairs.extend(url::form_urlencoded::parse(query.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())));
        }
    }
    let named = |name: &str| pairs.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value);
    if let Some(token) = named("accessToken").map(|token| token.trim()).filter(|token| !token.is_empty()) {
        return Ok(Secret::new(token));
    }
    if let Some(token) = named("session").and_then(|session| token_in_session(session)) {
        return Ok(Secret::new(token));
    }
    let words = ["error_description", "description", "message", "error"]
        .iter()
        .find_map(|name| named(name).map(|words| words.trim()).filter(|words| !words.is_empty()));
    if let Some(words) = words {
        return Err(NoToken::BrokerSaid(words.chars().filter(|c| !c.is_control()).take(MAX_BROKER_WORDS).collect()));
    }
    let mut parts: Vec<String> = pairs.into_iter().map(|(key, _)| key.chars().take(40).collect()).collect();
    if returned.fragment().is_some() {
        parts.push("#fragment".to_owned());
    }
    parts.dedup();
    Err(NoToken::Missing { parts })
}

/// The access token inside a `session` value: a JSON object with `accessToken`, possibly itself inside a `session`
/// text holding JSON.
fn token_in_session(text: &str) -> Option<String> {
    let mut value: Value = serde_json::from_str(text).ok()?;
    for _ in 0..3 {
        match value {
            Value::String(inner) => value = serde_json::from_str(&inner).ok()?,
            Value::Object(ref object) => {
                if let Some(token) = object
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case("accessToken"))
                    .and_then(|(_, token)| token.as_str())
                    .filter(|token| !token.trim().is_empty())
                {
                    return Some(token.trim().to_owned());
                }
                value = object.iter().find(|(key, _)| key.eq_ignore_ascii_case("session"))?.1.clone();
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    fn server() -> ServerAddress {
        ServerAddress::parse("https://developers.symphonyfintech.in").unwrap()
    }

    #[test]
    fn b1_reads_the_documents_host_lookup_answer() {
        let result = json!({
            "UniqueKey": "pretend-unique-key",
            "connectionString": "https://developers.symphonyfintech.in/1interactive",
            "timeStamp": "0",
            "remarks": ""
        });
        let lookup = read_host_lookup(&result, &server()).unwrap();
        assert_eq!(lookup.api.to_string(), "https://developers.symphonyfintech.in/1interactive");
        assert_eq!(lookup.unique_key.expose(), "pretend-unique-key");
        assert_eq!(lookup.api.describe(), "developers.symphonyfintech.in/1interactive");
        assert_eq!(
            lookup.api.join("/user/session").as_str(),
            "https://developers.symphonyfintech.in/1interactive/user/session"
        );
        assert!(read_host_lookup(&json!({ "connectionString": "https://x.in/i" }), &server()).is_err());
    }

    #[test]
    fn b1_reads_the_owners_brokers_host_lookup_answer() {
        // 2026-12-18: uniqueKey in lower case, timeStamp a number, an http:// address for an http:// server
        let result = json!({
            "uniqueKey": "pretend-unique-key",
            "connectionString": "http://xts.example.in/3hostlookup",
            "timeStamp": 0,
            "remarks": ""
        });
        let plain = ServerAddress::parse("http://xts.example.in").unwrap();
        let lookup = read_host_lookup(&result, &plain).unwrap();
        assert_eq!(lookup.unique_key.expose(), "pretend-unique-key");
        assert_eq!(lookup.api.join("/user/session").as_str(), "http://xts.example.in/3hostlookup/user/session");
    }

    #[test]
    fn v1_v4_the_host_lookup_sends_the_accounts_version_or_none() {
        let version = ApiVersion::parse("interactive_1.0.1").unwrap();
        assert_eq!(
            host_lookup_request(version.as_ref()),
            json!({ "accesspassword": "2021HostLookUpAccess", "version": "interactive_1.0.1" })
        );
        assert_eq!(host_lookup_request(None), json!({ "accesspassword": "2021HostLookUpAccess" }));
    }

    #[test]
    fn w4_the_key_and_secret_login_sends_source_webapi_and_no_access_token() {
        let (key, secret, unique) = (Secret::new("key-1"), Secret::new("secret-1"), Secret::new("unique-1"));
        assert_eq!(
            session_request(&key, &secret, &unique, None),
            json!({ "appKey": "key-1", "secretKey": "secret-1", "uniqueKey": "unique-1", "source": "WEBAPI" })
        );
        assert_eq!(
            session_request(&key, &secret, &unique, Some(&Secret::new("token-1"))),
            json!({ "appKey": "key-1", "secretKey": "secret-1", "uniqueKey": "unique-1", "accessToken": "token-1" }),
            "the broker's page login is as before (decision 0028)"
        );
    }

    #[test]
    fn h2_an_https_server_is_never_moved_to_plain_http() {
        let moved = ApiAddress::parse("http://xts.example.com/interactive", &server()).unwrap_err();
        assert_eq!(moved.to_string(), "unexpected answer: the host lookup gave an API address that is not https");
        assert!(
            ApiAddress::parse("http://127.0.0.1:18080/interactive", &server()).is_err(),
            "not even to this computer"
        );
        assert!(ApiAddress::parse("https://xts.example.com/interactive?x=1", &server()).is_err());
        assert!(ApiAddress::parse("https://user:pw@xts.example.com/interactive", &server()).is_err());
    }

    #[test]
    fn h2_a_plain_http_server_may_give_an_http_or_https_api_address_on_any_host() {
        let plain = ServerAddress::parse("http://203.0.113.25:3000").unwrap();
        for api in [
            "http://203.0.113.25:3000/interactive",
            "http://203.0.113.26/1interactive",
            "https://xts.example.com/interactive",
        ] {
            assert_eq!(ApiAddress::parse(api, &plain).unwrap().to_string(), api);
        }
        let other = ApiAddress::parse("ftp://203.0.113.25/interactive", &plain).unwrap_err();
        assert_eq!(
            other.to_string(),
            "unexpected answer: the host lookup gave an API address that is not http or https"
        );
        assert!(ApiAddress::parse("http://203.0.113.25:3000/interactive?x=1", &plain).is_err());
        let here = ServerAddress::parse("http://localhost:18080").unwrap();
        assert!(ApiAddress::parse("http://127.0.0.1:18080/interactive", &here).is_ok(), "the pretend XTS by name");
    }

    #[test]
    fn c12_only_the_pretend_xts_on_this_computer_takes_a_development_builds_live_orders() {
        let here = ServerAddress::parse("http://127.0.0.1:18080").unwrap();
        assert!(ApiAddress::parse("http://127.0.0.1:18080/interactive", &here).unwrap().is_this_computer());
        assert!(ApiAddress::parse("http://[::1]:18080/interactive", &here).unwrap().is_this_computer());
        for real in ["https://xts.example.com/interactive", "https://203.0.113.7/interactive"] {
            assert!(!ApiAddress::parse(real, &server()).unwrap().is_this_computer(), "{real}");
        }
        // Rule H5: plain http to a network address or by name is not this computer, so no live orders go there.
        let plain = ServerAddress::parse("http://203.0.113.25:3000").unwrap();
        for elsewhere in ["http://203.0.113.25:3000/interactive", "http://localhost:18080/interactive"] {
            assert!(!ApiAddress::parse(elsewhere, &plain).unwrap().is_this_computer(), "{elsewhere}");
        }
    }

    #[test]
    fn b2_the_login_page_carries_the_key_and_the_return_url() {
        let api = ApiAddress::parse("https://xts.example.com/interactive", &server()).unwrap();
        let return_url = Url::parse("https://developers.symphonyfintech.in/1interactive/testapi#!/logIn").unwrap();
        let page = api.login_page(&Secret::new("5a75a8676cabe678"), &return_url);
        assert_eq!(page.path(), "/interactive/thirdparty");
        let pairs: Vec<(String, String)> = page.query_pairs().map(|(k, v)| (k.into(), v.into())).collect();
        assert_eq!(pairs[0], ("appKey".to_owned(), "5a75a8676cabe678".to_owned()));
        assert_eq!(pairs[1].1, return_url.as_str(), "the # is sent encoded, inside the query");
        assert_eq!(page.fragment(), None);
    }

    #[test]
    fn a5_reads_an_investor_keys_session_answer() {
        let result = json!({
            "enums": {},
            "clientCodes": ["SYMP"],
            "exchangeSegmentArray": [
                { "key": "NSECM", "value": "NSECM" },
                { "key": "NSEFO", "value": "NSEFO" },
                { "key": "BSEFO", "value": "MCXFO" }
            ],
            "token": "v2.local.5Ymq1o2Ioxk",
            "userID": "SYMP",
            "isInvestorClient": true,
            "isOneTouchUser": false
        });
        let login = read_session(&result).unwrap();
        assert_eq!(login.token.expose(), "v2.local.5Ymq1o2Ioxk");
        assert_eq!((login.kind, login.client_codes.as_slice()), (KeyKind::Investor, ["SYMP".to_owned()].as_slice()));
        assert_eq!(login.segments, ["NSECM", "NSEFO", "BSEFO"], "names from \"key\"");
        assert_eq!(login.user_id, "SYMP");
    }

    #[test]
    fn a5_reads_a_dealer_keys_session_answer_with_its_clients() {
        let result = json!({
            "clientCodes": ["PRETEND01", "PRETEND02"],
            "token": "t",
            "userID": "DEALER1",
            "isInvestorClient": false
        });
        let login = read_session(&result).unwrap();
        assert_eq!(login.kind, KeyKind::Dealer);
        assert_eq!(login.client_codes, ["PRETEND01", "PRETEND02"]);
        assert!(read_session(&json!({ "token": "" })).is_err(), "no token");
    }

    #[test]
    fn c2_reads_the_documents_balance_answer_as_decimals() {
        let result = json!({
            "BalanceList": {
                "limitHeader": "ALL|ALL|ALL",
                "limitObject": {
                    "RMSSubLimits": {
                        "cashAvailable": 99999999999999_i64,
                        "collateral": 0,
                        "marginUtilized": 52955.278,
                        "netMarginAvailable": 99999999949541.72,
                        "MTM": 0,
                        "UnrealizedMTM": 0,
                        "RealizedMTM": 0
                    }
                }
            }
        });
        let balance = read_balance(&result).unwrap();
        assert_eq!(balance.net_margin_available, dec!(99999999949541.72));
        assert_eq!(balance.margin_used, dec!(52955.278));
        assert_eq!(balance.mtm, Some(dec!(0)));
    }

    #[test]
    fn c2_reads_a_balance_list_and_amounts_written_as_text() {
        let entry = |header: &str, net: &str| {
            json!({ "limitHeader": header, "limitObject": { "RMSSubLimits": {
                "cashAvailable": "500000.00", "collateral": "200000.00", "marginUtilized": "125000.50",
                "netMarginAvailable": net } } })
        };
        let result = json!({ "BalanceList": [entry("NSE|CM|MIS", "1"), entry("ALL|ALL|ALL", "574999.50")] });
        let balance = read_balance(&result).unwrap();
        assert_eq!(balance.net_margin_available, dec!(574999.50));
        assert_eq!(balance.cash_available + balance.collateral - balance.margin_used, dec!(574999.50));
        assert_eq!(balance.mtm, None);
        assert!(read_balance(&json!({ "BalanceList": [] })).is_err());
    }

    fn returned(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn b8_the_access_token_is_read_from_the_query() {
        let token =
            access_token(&returned("https://broker-login.invalid/return?accessToken=dd273f43805a88d5")).unwrap();
        assert_eq!(token.expose(), "dd273f43805a88d5");
    }

    #[test]
    fn b8_the_access_token_is_read_after_a_fragment_and_from_a_session_value() {
        let fragment = returned("https://broker.example/1interactive/testapi#!/logIn?accessToken=TFRAG");
        assert_eq!(access_token(&fragment).unwrap().expose(), "TFRAG");
        let session = r#"{"accessToken":"TSESS","UserID":"SYMP"}"#;
        let mut url = returned("https://broker-login.invalid/return");
        url.query_pairs_mut().append_pair("session", session);
        assert_eq!(access_token(&url).unwrap().expose(), "TSESS");
        let nested = json!({ "session": session }).to_string();
        let mut url = returned("https://broker-login.invalid/return");
        url.query_pairs_mut().append_pair("session", &nested);
        assert_eq!(access_token(&url).unwrap().expose(), "TSESS", "a session text holding JSON");
    }

    #[test]
    fn b8_without_a_token_only_the_parts_names_are_kept_or_the_brokers_words() {
        let missing = access_token(&returned("https://broker-login.invalid/return?code=123&state=x#done")).unwrap_err();
        assert_eq!(missing, NoToken::Missing { parts: vec!["code".into(), "state".into(), "#fragment".into()] });
        let said = access_token(&returned("https://broker-login.invalid/return?error=Invalid+returnURL")).unwrap_err();
        assert_eq!(said, NoToken::BrokerSaid("Invalid returnURL".into()));
        let empty = access_token(&returned("https://broker-login.invalid/return?accessToken=")).unwrap_err();
        assert_eq!(empty, NoToken::Missing { parts: vec!["accessToken".into()] });
    }

    #[test]
    fn e3_the_api_address_shown_never_holds_the_key() {
        let api = ApiAddress::parse("https://xts.example.com:3000/interactive/", &server()).unwrap();
        let page = api.login_page(&Secret::new("key-value-9"), &returned("https://broker-login.invalid/return"));
        assert!(page.as_str().contains("key-value-9"));
        assert_eq!(api.describe(), "xts.example.com:3000/interactive");
        assert!(!format!("{api:?} {api}").contains("key-value-9"));
    }
}
