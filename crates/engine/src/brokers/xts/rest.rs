//! The XTS Market Data REST calls (rules K3, L1-L3 and P5). Every call has a time limit (standard 9.4). Reads are
//! tried again with growing waits, and a "too many requests" answer makes the app wait longer first (standard 9.5);
//! a login and a subscription are never repeated here: the Market Data service decides when to log in again (rule K4)
//! and when the next subscription request may go (rule P5).

use std::sync::Arc;
use std::time::Duration;

use jiff::civil::Date;
use reqwest::{Method, StatusCode};
use rustls::ClientConfig;
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use super::quotes::{Touchline, read_list_quotes};
use super::{API_PATH, InstrumentRef, Segment};
use crate::brokers::ServerAddress;
use crate::platform::config::Secret;

pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const CALL_TIMEOUT: Duration = Duration::from_secs(15);
/// The instrument list is large (tens of megabytes), so its download may take longer.
const MASTER_TIMEOUT: Duration = Duration::from_secs(180);
const READ_ATTEMPTS: u32 = 3;
const FIRST_RETRY_WAIT: Duration = Duration::from_secs(1);
const TOO_MANY_REQUESTS_WAIT: Duration = Duration::from_secs(10);
/// Quotes are asked for in batches of at most this many instruments. UNVERIFIED: the documents give no limit.
const QUOTES_BATCH: usize = 50;
/// The owner's broker's codes for a call that came too soon after the one before it, and for a call it does not offer
/// (his tests of 2026-12-22). Codes that start like these name the user in front of the description.
const TOO_SOON_CODE: &str = "e-apirl-0004";
const NOT_AVAILABLE_CODE: &str = "e-apirl-0001";
const NAMES_THE_USER: &str = "e-apirl-";
/// The touchline message code: last trade, best bid and ask (ClientConfig).
const TOUCHLINE: u16 = 1501;
/// The login's source, as Symphony's own clients send it: the Market Data login, and the Interactive session login with
/// the key and secret alone (brief ALG-13 W4; the owner's broker took it on 2026-12-18). The v2 documents show only key
/// and secret.
pub(super) const LOGIN_SOURCE: &str = "WEBAPI";

/// What the login gives (rule K3): a session token valid for 24 hours, and the date the API access ends (rule K7).
#[derive(Debug, Clone)]
pub struct Login {
    pub token: Secret,
    pub user_id: String,
    pub app_version: Option<String>,
    pub access_ends: Option<Date>,
}

/// A subscription's answer: the instruments' latest quotes and, when XTS says, how many subscriptions are left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscribed {
    pub quotes: Vec<Touchline>,
    pub remaining: Option<u32>,
}

/// Why an XTS call did not succeed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum XtsError {
    #[error("{}", with_code(.description, .code))]
    Refused { status: u16, code: String, description: String },
    #[error("the session is no longer valid: {}", with_code(.description, .code))]
    SessionEnded { code: String, description: String },
    #[error("XTS answered \"too many requests\"")]
    TooManyRequests,
    #[error("no answer within {secs} s")]
    Timeout { secs: u64 },
    #[error("cannot reach the server: {0}")]
    Unreachable(String),
    #[error("unexpected answer: {0}")]
    BadAnswer(String),
}

impl XtsError {
    /// The stable reason code for logs and the connection log.
    pub const fn code(&self) -> &'static str {
        match self {
            XtsError::Refused { .. } => "refused",
            XtsError::SessionEnded { .. } => "session_ended",
            XtsError::TooManyRequests => "too_many_requests",
            XtsError::Timeout { .. } => "timeout",
            XtsError::Unreachable(_) => "unreachable",
            XtsError::BadAnswer(_) => "bad_answer",
        }
    }

    /// Whether trying the same read again may help.
    pub fn is_worth_retrying(&self) -> bool {
        matches!(self, XtsError::TooManyRequests | XtsError::Timeout { .. } | XtsError::Unreachable(_))
            || matches!(self, XtsError::Refused { status, .. } if *status >= 500)
    }

    /// Whether the Market Data server refused the request only for coming too soon after the one before it (rule P5):
    /// in its own words (e-apirl-0004), with HTTP 429, or with an HTTP 404 that gives no reason, as the web server in
    /// front of it answers.
    pub fn is_too_soon(&self) -> bool {
        match self {
            XtsError::TooManyRequests => true,
            XtsError::Refused { status, code, .. } => code == TOO_SOON_CODE || (*status == 404 && code.is_empty()),
            _ => false,
        }
    }

    /// Whether the server refused the request for good: the same request would be refused again.
    pub fn is_for_good(&self) -> bool {
        matches!(self, XtsError::Refused { status, .. } if *status < 500) && !self.is_too_soon()
    }

    /// Whether the server said it does not offer the call at all.
    pub fn is_not_available(&self) -> bool {
        matches!(self, XtsError::Refused { code, .. } if code == NOT_AVAILABLE_CODE)
    }
}

/// "Invalid instrument (e-instrument-0001)"; the description alone when XTS gave no code.
fn with_code(description: &str, code: &str) -> String {
    if code.is_empty() { description.to_owned() } else { format!("{description} ({code})") }
}

/// The XTS Market Data REST client for one server.
#[derive(Debug, Clone)]
pub struct XtsClient {
    http: reqwest::Client,
    server: ServerAddress,
}

impl XtsClient {
    pub fn new(server: ServerAddress, tls: Arc<ClientConfig>) -> Result<Self, XtsError> {
        Ok(Self { http: http_client(&server, &tls)?, server })
    }

    pub fn server(&self) -> &ServerAddress {
        &self.server
    }

    /// Logs in with the key and secret (rule K3). Any refusal is reported as it is: the caller shows XTS's reason.
    pub async fn login(&self, key: &Secret, secret: &Secret) -> Result<Login, XtsError> {
        let body = json!({ "appKey": key.expose(), "secretKey": secret.expose(), "source": LOGIN_SOURCE });
        let result = self.call(Method::POST, "/auth/login", None, Some(body), CALL_TIMEOUT).await?;
        let text = |field: &str| result.get(field).and_then(Value::as_str).map(str::to_owned);
        let token = text("token").filter(|t| !t.is_empty()).ok_or_else(|| bad("the login answer has no token"))?;
        Ok(Login {
            token: Secret::new(token),
            user_id: text("userID").unwrap_or_default(),
            app_version: text("appVersion"),
            access_ends: text("application_expiry_date").as_deref().and_then(read_day_month_year),
        })
    }

    /// Ends the session.
    pub async fn logout(&self, token: &Secret) -> Result<(), XtsError> {
        self.call(Method::DELETE, "/auth/logout", Some(token), None, CALL_TIMEOUT).await.map(drop)
    }

    /// The day's instrument list of `segments`, pipe-separated lines (rule L1; "can be made once per day").
    pub async fn master(&self, token: &Secret, segments: &[Segment]) -> Result<String, XtsError> {
        let names: Vec<&str> = segments.iter().map(|segment| segment.name()).collect();
        let body = json!({ "exchangeSegmentList": names });
        let result = self.read(Method::POST, "/instruments/master", token, Some(body), MASTER_TIMEOUT).await?;
        match result {
            Value::String(text) => Ok(text),
            _ => Err(bad("the instrument list is not text")),
        }
    }

    /// A cash segment's index list, entries such as "NIFTY 50_26000" (rule L2).
    pub async fn index_list(&self, token: &Secret, segment: Segment) -> Result<Vec<String>, XtsError> {
        let path = format!("/instruments/indexlist?exchangeSegment={}", segment.code());
        let result = self.read(Method::GET, &path, token, None, CALL_TIMEOUT).await?;
        let list = result.get("indexList").and_then(Value::as_array).ok_or_else(|| bad("no indexList"))?;
        Ok(list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
    }

    /// The latest touchline of each instrument, in batches. Instruments XTS has no quote for are left out.
    pub async fn quotes(&self, token: &Secret, instruments: &[InstrumentRef]) -> Result<Vec<Touchline>, XtsError> {
        let mut quotes = Vec::new();
        for batch in instruments.chunks(QUOTES_BATCH) {
            let body = json!({ "instruments": refs(batch), "xtsMessageCode": TOUCHLINE, "publishFormat": "JSON" });
            let result = self.read(Method::POST, "/instruments/quotes", token, Some(body), CALL_TIMEOUT).await?;
            let list = result.get("listQuotes").unwrap_or(&Value::Null);
            quotes.extend(read_list_quotes(list).into_iter().filter_map(Result::ok));
        }
        Ok(quotes)
    }

    /// Subscribes one batch of instruments to the price stream (rule P5). Asked once: the server refuses requests that
    /// come too close together, so the Market Data service paces them and sends a refused one again.
    pub async fn subscribe(&self, token: &Secret, batch: &[InstrumentRef]) -> Result<Subscribed, XtsError> {
        let result = match self.subscription(Method::POST, token, batch).await {
            Ok(result) => result,
            Err(e) if is_already_subscribed(&e) => {
                tracing::info!(event = "xts.already_subscribed", error = %e, "XTS says the batch is already subscribed");
                return Ok(Subscribed { quotes: Vec::new(), remaining: None });
            }
            Err(e) => return Err(e),
        };
        let list = result.get("listQuotes").unwrap_or(&Value::Null);
        Ok(Subscribed {
            quotes: read_list_quotes(list).into_iter().filter_map(Result::ok).collect(),
            remaining: remaining(&result),
        })
    }

    /// Ends the subscriptions of one batch; gives how many are left, when XTS says. Asked once, like [`Self::subscribe`].
    pub async fn unsubscribe(&self, token: &Secret, batch: &[InstrumentRef]) -> Result<Option<u32>, XtsError> {
        let result = self.subscription(Method::PUT, token, batch).await?;
        Ok(remaining(&result))
    }

    async fn subscription(&self, method: Method, token: &Secret, batch: &[InstrumentRef]) -> Result<Value, XtsError> {
        let body = json!({ "instruments": refs(batch), "xtsMessageCode": TOUCHLINE });
        self.call(method, "/instruments/subscription", Some(token), Some(body), CALL_TIMEOUT).await.map_err(session)
    }

    /// An authenticated read, tried again on a timeout, an unreachable server, a server error or "too many requests".
    async fn read(
        &self,
        method: Method,
        path: &str,
        token: &Secret,
        body: Option<Value>,
        timeout: Duration,
    ) -> Result<Value, XtsError> {
        let mut wait = FIRST_RETRY_WAIT;
        let mut attempt = 1;
        loop {
            let result = self.call(method.clone(), path, Some(token), body.clone(), timeout).await.map_err(session);
            match result {
                Err(e) if attempt < READ_ATTEMPTS && e.is_worth_retrying() => {
                    let pause = if e == XtsError::TooManyRequests { TOO_MANY_REQUESTS_WAIT } else { wait };
                    tracing::warn!(event = "xts.retry", path, attempt, reason = e.code(), error = %e, "Trying the XTS call again");
                    tokio::time::sleep(pause + jitter(pause)).await;
                    wait *= 2;
                    attempt += 1;
                }
                other => return other,
            }
        }
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&Secret>,
        body: Option<Value>,
        timeout: Duration,
    ) -> Result<Value, XtsError> {
        let (path_only, query) = path.split_once('?').unwrap_or((path, ""));
        let mut url = self.server.join(&format!("{API_PATH}{path_only}"));
        if !query.is_empty() {
            url.set_query(Some(query));
        }
        exchange(&self.http, Call { method, url, token, body, timeout }, market_data_answer).await
    }
}

/// The HTTP client for one XTS server: its certificate always checked (standard 10.8), https only for an https://
/// server, plain http allowed only when the server was typed as http:// (decision 0040, brief ALG-11 rules H1 and H2),
/// a time limit on connecting (standard 9.4).
pub(super) fn http_client(server: &ServerAddress, tls: &Arc<ClientConfig>) -> Result<reqwest::Client, XtsError> {
    reqwest::Client::builder()
        .tls_backend_preconfigured((**tls).clone())
        .connect_timeout(CONNECT_TIMEOUT)
        // Direct connections, like the price stream: a proxy is not supported yet (known issue K-16).
        .no_proxy()
        .https_only(server.is_encrypted())
        .build()
        .map_err(|e| XtsError::Unreachable(describe(&e)))
}

/// One XTS request.
pub(super) struct Call<'a> {
    pub method: Method,
    pub url: reqwest::Url,
    pub token: Option<&'a Secret>,
    pub body: Option<Value>,
    pub timeout: Duration,
}

/// Sends one request to the Interactive API and reads XTS's answer.
pub(super) async fn send(http: &reqwest::Client, call: Call<'_>) -> Result<Value, XtsError> {
    exchange(http, call, envelope).await
}

/// Sends one request and reads the answer with `read`. Logs the path, never the query (it can name a client) or the
/// body.
async fn exchange(
    http: &reqwest::Client,
    call: Call<'_>,
    read: fn(StatusCode, &[u8]) -> Result<Value, XtsError>,
) -> Result<Value, XtsError> {
    let Call { method, url, token, body, timeout } = call;
    let path = url.path().to_owned();
    let mut request = http.request(method, url).timeout(timeout);
    if let Some(token) = token {
        request = request.header("authorization", token.expose());
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let started = std::time::Instant::now();
    let response = request.send().await.map_err(|e| transport(&e, timeout))?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|e| transport(&e, timeout))?;
    tracing::debug!(
        event = "xts.call",
        path,
        status = status.as_u16(),
        duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        bytes = bytes.len(),
        "XTS answered"
    );
    read(status, &bytes)
}

/// Reads an answer of the JSON Market Data server: XTS's own shape ([`envelope`]), or a refusal of the owner's broker
/// that does not have it ([`broker_refusal`]).
fn market_data_answer(status: StatusCode, body: &[u8]) -> Result<Value, XtsError> {
    envelope(status, body).map_err(|error| match &error {
        XtsError::Refused { code, .. } if code.is_empty() => broker_refusal(status, body).unwrap_or(error),
        _ => error,
    })
}

/// How the owner's broker refuses outside XTS's shape (his tests of 2026-12-22, known issue K-65): nested, as
/// `{"err": true, "data": {type, code, description}}`, or with a page of the web server in front of XTS.
fn broker_refusal(status: StatusCode, body: &[u8]) -> Option<XtsError> {
    if body.trim_ascii_start().starts_with(b"<") {
        return Some(refused(status, "", &format!("the server answered with a web page (HTTP {status})")));
    }
    let answer: Value = serde_json::from_slice(body).ok()?;
    let reason = answer.get("data").filter(|data| data.is_object())?;
    let field = |name: &str| reason.get(name).and_then(Value::as_str).unwrap_or_default();
    let (code, description) = (field("code"), field("description"));
    // "<user id> have reached max limit for ...": the user id never goes to a log or a screen (standard 8.4)
    let description = if code.starts_with(NAMES_THE_USER) {
        description.split_once(' ').map_or("", |(_, rest)| rest)
    } else {
        description
    };
    Some(refused(status, code, description))
}

/// Reads XTS's answer: `{type, code, description, result}`, sometimes inside a one-element list.
fn envelope(status: StatusCode, body: &[u8]) -> Result<Value, XtsError> {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(XtsError::TooManyRequests);
    }
    let parsed: Value = serde_json::from_slice(body)
        .map_err(|_| if status.is_success() { bad("the answer is not JSON") } else { refused(status, "", "") })?;
    let answer = match parsed {
        Value::Array(mut items) if items.len() == 1 => items.remove(0),
        other => other,
    };
    let field = |name: &str| answer.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    if status.is_success() && says_success(answer.get("type")) {
        return Ok(answer.get("result").cloned().unwrap_or(Value::Null));
    }
    Err(refused(status, &field("code"), &field("description")))
}

/// Whether the answer's `type` says success: the document writes `"type": "success"`; the owner's broker answered its
/// host lookup with `"type": true` (2026-12-18, "Hostlookup successful"). Anything else, `"error"` and `false`
/// included, is a refusal.
fn says_success(kind: Option<&Value>) -> bool {
    matches!(kind, Some(Value::Bool(true))) || kind.and_then(Value::as_str) == Some("success")
}

fn refused(status: StatusCode, code: &str, description: &str) -> XtsError {
    let description = if description.is_empty() { format!("HTTP {}", status.as_u16()) } else { description.to_owned() };
    XtsError::Refused { status: status.as_u16(), code: code.to_owned(), description }
}

/// A subscription refused because the instruments already stream for this key: they stream, so it counts as done. It
/// can happen after a new login if XTS keeps a key's subscriptions across sessions. XTS documents neither case nor
/// wording; this reads a description that says "already" and "subscri". UNVERIFIED (KNOWN_ISSUES K-18).
fn is_already_subscribed(error: &XtsError) -> bool {
    match error {
        XtsError::Refused { description, .. } | XtsError::SessionEnded { description, .. } => {
            let description = description.to_lowercase();
            description.contains("already") && description.contains("subscri")
        }
        _ => false,
    }
}

/// A refusal of an authenticated call that says the token is no longer valid (rule K4: log in again). XTS documents
/// no codes for it; this reads HTTP 401 and 403, `e-session` codes and token messages. UNVERIFIED.
pub(super) fn session(error: XtsError) -> XtsError {
    match error {
        XtsError::Refused { status, code, description }
            if status == 401
                || status == 403
                || code.starts_with("e-session")
                || description.to_lowercase().contains("token") =>
        {
            XtsError::SessionEnded { code, description }
        }
        other => other,
    }
}

pub(super) fn transport(error: &reqwest::Error, timeout: Duration) -> XtsError {
    if error.is_timeout() {
        XtsError::Timeout { secs: timeout.as_secs() }
    } else {
        XtsError::Unreachable(describe(error))
    }
}

/// The innermost cause, which names the real problem (a refused connection, an untrusted certificate).
/// The innermost cause in words, such as "Connection refused". The system's error number (" (os error 111)") is left
/// out: it means nothing to a person reading the screen (standard 9.10).
pub(super) fn describe(error: &(dyn std::error::Error + 'static)) -> String {
    let mut innermost = error;
    while let Some(source) = innermost.source() {
        innermost = source;
    }
    without_error_number(&innermost.to_string()).to_owned()
}

fn without_error_number(text: &str) -> &str {
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text,
    }
}

pub(super) fn bad(what: &str) -> XtsError {
    XtsError::BadAnswer(what.to_owned())
}

fn refs(batch: &[InstrumentRef]) -> Value {
    batch
        .iter()
        .map(|i| json!({ "exchangeSegment": i.segment.code(), "exchangeInstrumentID": i.instrument_id }))
        .collect()
}

fn remaining(result: &Value) -> Option<u32> {
    result.get("Remaining_Subscription_Count").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

/// "29-09-2026", the login answer's access end date.
fn read_day_month_year(text: &str) -> Option<Date> {
    let mut parts = text.trim().splitn(3, '-').map(str::parse::<i16>);
    let (day, month, year) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?).ok()
}

/// Up to a quarter of `wait` more, so retries do not land in step (standard 9.5).
pub(super) fn jitter(wait: Duration) -> Duration {
    let quarter = u64::try_from(wait.as_millis() / 4).unwrap_or(u64::MAX).max(1);
    Duration::from_millis(u64::try_from(Uuid::new_v4().as_u128() % u128::from(quarter)).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_cause_is_described_without_the_systems_error_number() {
        assert_eq!(without_error_number("Connection refused (os error 111)"), "Connection refused");
        assert_eq!(without_error_number("No route to host"), "No route to host");
        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        assert!(!describe(&refused).contains("os error"), "{}", describe(&refused));
    }

    #[test]
    fn reads_a_success_answer_inside_a_one_element_list() {
        let body = br#"[{"type":"success","code":"s-response-0001","description":"ok","result":{"token":"t"}}]"#;
        assert_eq!(envelope(StatusCode::OK, body).unwrap(), json!({"token": "t"}));
    }

    #[test]
    fn reads_a_success_answer_whose_type_is_true_as_the_owners_broker_sends_it() {
        // the owner's broker's host lookup answer, 2026-12-18 (the unique key made up)
        let body = br#"{"type":true,"description":"Hostlookup successful","result":{"uniqueKey":"k","connectionString":"http://xts.example.in/3hostlookup","timeStamp":0,"remarks":""}}"#;
        let result = envelope(StatusCode::OK, body).unwrap();
        assert_eq!(result["uniqueKey"], "k");
        let refused = envelope(StatusCode::OK, br#"{"type":false,"description":"no"}"#).unwrap_err();
        assert_eq!(refused, XtsError::Refused { status: 200, code: String::new(), description: "no".to_owned() });
        let error = envelope(StatusCode::OK, br#"{"type":"error","description":"no"}"#).unwrap_err();
        assert!(matches!(error, XtsError::Refused { .. }));
    }

    #[test]
    fn an_error_answer_keeps_xts_code_and_description() {
        let body = br#"{"type":"error","code":"e-apikey-0005","description":"Invalid appKey"}"#;
        assert_eq!(
            envelope(StatusCode::BAD_REQUEST, body).unwrap_err(),
            XtsError::Refused {
                status: 400,
                code: "e-apikey-0005".to_owned(),
                description: "Invalid appKey".to_owned()
            }
        );
        assert_eq!(
            envelope(StatusCode::BAD_GATEWAY, b"<html>").unwrap_err(),
            XtsError::Refused { status: 502, code: String::new(), description: "HTTP 502".to_owned() }
        );
        assert_eq!(envelope(StatusCode::TOO_MANY_REQUESTS, b"").unwrap_err(), XtsError::TooManyRequests);
    }

    /// The refusals of the owner's broker as his test script showed them (2026-12-22), the user id made up.
    #[test]
    fn k_65_a_nested_refusal_is_read_with_its_code_and_without_the_user_id() {
        let body = br#"{"err":true,"data":{"type":"error","code":"e-apirl-0004","description":"PRETEND1 have reached max limit for POST /instruments/subscription to call this api.","result":{}}}"#;
        let error = market_data_answer(StatusCode::NOT_FOUND, body).unwrap_err();
        assert_eq!(
            error.to_string(),
            "have reached max limit for POST /instruments/subscription to call this api. (e-apirl-0004)"
        );
        assert!(error.is_too_soon() && !error.is_for_good());
        let body = br#"{"err":true,"data":{"type":"error","code":"e-apirl-0001","description":"PRETEND1 for this user DELETE /auth/logout not available in system"}}"#;
        let error = market_data_answer(StatusCode::NOT_FOUND, body).unwrap_err();
        assert!(error.is_not_available() && !error.is_too_soon());
        assert!(!error.to_string().contains("PRETEND1"), "{error}");
        let body = br#"{"err":true,"data":{"type":"error","code":"e-quotes-0003","description":"In subscription api only 100 instruments allowed per request.Your are sending 181 instruments"}}"#;
        let error = market_data_answer(StatusCode::BAD_REQUEST, body).unwrap_err();
        assert_eq!(
            error.to_string(),
            "In subscription api only 100 instruments allowed per request.Your are sending 181 instruments \
             (e-quotes-0003)"
        );
        assert!(error.is_for_good() && !error.is_too_soon());
    }

    #[test]
    fn k_65_a_web_page_is_named_as_one_and_an_http_404_page_means_too_soon() {
        let page = b"<html>\r\n<head><title>404 Not Found</title></head>\r\n<body><center>nginx</center></body></html>";
        let error = market_data_answer(StatusCode::NOT_FOUND, page).unwrap_err();
        assert_eq!(error.to_string(), "the server answered with a web page (HTTP 404 Not Found)");
        assert!(error.is_too_soon() && !error.is_for_good());
        let error = market_data_answer(StatusCode::BAD_GATEWAY, page).unwrap_err();
        assert_eq!(error.to_string(), "the server answered with a web page (HTTP 502 Bad Gateway)");
        assert!(!error.is_too_soon() && !error.is_for_good() && error.is_worth_retrying());
        assert_eq!(market_data_answer(StatusCode::NOT_FOUND, b"").unwrap_err().to_string(), "HTTP 404", "no ()");
        assert_eq!(market_data_answer(StatusCode::TOO_MANY_REQUESTS, page).unwrap_err(), XtsError::TooManyRequests);
        assert!(XtsError::TooManyRequests.is_too_soon());
        assert!(!XtsError::Timeout { secs: 15 }.is_for_good());
    }

    #[test]
    fn k_65_xts_own_answers_read_as_before() {
        let body = br#"{"type":"success","code":"s-quotes-0001","description":"ok","result":{"listQuotes":[]}}"#;
        assert_eq!(market_data_answer(StatusCode::OK, body).unwrap(), json!({"listQuotes": []}));
        let body =
            br#"{"type":"error","code":"e-instrument-0001","description":"Invalid instrument","data":{"code":"x"}}"#;
        let error = market_data_answer(StatusCode::BAD_REQUEST, body).unwrap_err();
        assert_eq!(error.to_string(), "Invalid instrument (e-instrument-0001)");
        assert!(error.is_for_good());
    }

    #[test]
    fn k4_a_refusal_naming_the_session_or_token_means_log_in_again() {
        let refusal = |status, code: &str, description: &str| XtsError::Refused {
            status,
            code: code.to_owned(),
            description: description.to_owned(),
        };
        assert_eq!(session(refusal(400, "e-session-0002", "Session expired")).code(), "session_ended");
        assert_eq!(session(refusal(400, "e-x-1", "Invalid Token")).code(), "session_ended");
        assert_eq!(session(refusal(401, "", "HTTP 401")).code(), "session_ended");
        assert_eq!(session(refusal(400, "e-instrument-0001", "Invalid instrument")).code(), "refused");
    }

    #[test]
    fn p5_a_refusal_saying_already_subscribed_counts_as_streaming() {
        let refusal = |description: &str| XtsError::Refused {
            status: 400,
            code: "e-subscription-0001".to_owned(),
            description: description.to_owned(),
        };
        assert!(is_already_subscribed(&refusal("Instrument Already Subscribed !")));
        assert!(is_already_subscribed(&XtsError::SessionEnded {
            code: String::new(),
            description: "already subscribed for this token".to_owned()
        }));
        assert!(!is_already_subscribed(&refusal("Subscription limit reached")));
        assert!(!is_already_subscribed(&refusal("Invalid instrument")));
        assert!(!is_already_subscribed(&XtsError::Timeout { secs: 15 }));
    }

    #[test]
    fn only_reads_that_may_succeed_later_are_tried_again() {
        assert!(XtsError::Timeout { secs: 15 }.is_worth_retrying());
        assert!(XtsError::TooManyRequests.is_worth_retrying());
        assert!(XtsError::Refused { status: 503, code: String::new(), description: String::new() }.is_worth_retrying());
        assert!(
            !XtsError::Refused { status: 400, code: String::new(), description: String::new() }.is_worth_retrying()
        );
        assert!(!XtsError::SessionEnded { code: String::new(), description: String::new() }.is_worth_retrying());
    }

    #[test]
    fn k7_reads_the_access_end_date_written_day_month_year() {
        assert_eq!(read_day_month_year("29-09-2026"), Some(date(2026, 9, 29)));
        assert_eq!(read_day_month_year("2026-09-29"), None);
        assert_eq!(read_day_month_year(""), None);
    }

    #[test]
    fn jitter_stays_within_a_quarter_of_the_wait() {
        for _ in 0..50 {
            assert!(jitter(Duration::from_secs(4)) < Duration::from_secs(1));
        }
    }
}
