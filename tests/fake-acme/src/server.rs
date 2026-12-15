//! The ACME calls (RFC 8555) and Let's Encrypt's renewal information (RFC 9773) in Let's Encrypt's shapes, and the
//! made-up accounts, orders and certificates behind them. One domain per order, so an order has one authorisation
//! and the authorisation and order numbers are the same.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Stats;
use crate::ca::Ca;
use crate::check::{self, Failed};

pub(crate) type Shared = Arc<Mutex<World>>;
type Reply = Result<Response, Response>;

/// Let's Encrypt's certificates last 90 days until 2027-02-10 (64 days after); tests may set another life.
pub const LIFETIME: SignedDuration = SignedDuration::from_hours(90 * 24);
/// Let's Encrypt dates a certificate an hour back.
const BACKDATE: SignedDuration = SignedDuration::from_hours(1);
/// When to ask for renewal information again, in seconds (Let's Encrypt says 6 hours).
const RENEWAL_INFO_AGAIN: &str = "21600";
const PROBLEM: &str = "urn:ietf:params:acme:error:";

pub(crate) fn lock(shared: &Shared) -> MutexGuard<'_, World> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What tests steer.
pub(crate) struct Options {
    /// Where the domain points: the address the check connects to. `None`: the domain has no A record.
    pub target: Option<SocketAddr>,
    /// When set, every check fails with these words, without connecting.
    pub refusal: Option<String>,
    /// Every call answers 503, as during Let's Encrypt's maintenance.
    pub unavailable: bool,
    pub lifetime: SignedDuration,
    /// The renewal window every certificate gets; `None`: two days around the moment two thirds of its life have
    /// passed.
    pub window: Option<(Timestamp, Timestamp)>,
    /// Whether the directory offers renewal information.
    pub ari: bool,
}

pub(crate) struct World {
    pub base: String,
    pub ca: Ca,
    pub options: Options,
    pub time: Arc<dyn Fn() -> Timestamp + Send + Sync>,
    pub stats: Stats,
    seed: u128,
    nonces: u64,
    accounts: Vec<Account>,
    orders: Vec<Order>,
    certificates: Vec<Certificate>,
}

struct Account {
    /// RFC 7638 thumbprint of the account key, part of every key authorisation.
    thumbprint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    Pending,
    Processing,
    Valid,
    Invalid,
}

struct Order {
    account: usize,
    domain: String,
    token: String,
    check: Check,
    error: Option<Value>,
    validated: Option<Timestamp>,
    certificate: Option<usize>,
    replaces: Option<String>,
}

impl Order {
    fn status(&self) -> &'static str {
        match (self.certificate, self.check) {
            (Some(_), _) => "valid",
            (None, Check::Valid) => "ready",
            (None, Check::Invalid) => "invalid",
            (None, Check::Pending | Check::Processing) => "pending",
        }
    }

    fn authorization_status(&self) -> &'static str {
        match self.check {
            Check::Valid => "valid",
            Check::Invalid => "invalid",
            Check::Pending | Check::Processing => "pending",
        }
    }
}

struct Certificate {
    chain_pem: String,
    id: String,
    not_before: Timestamp,
    not_after: Timestamp,
    replaced: bool,
}

impl World {
    pub(crate) fn new(base: String, ca: Ca) -> Self {
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
        Self {
            base,
            ca,
            options: Options {
                target: None,
                refusal: None,
                unavailable: false,
                lifetime: LIFETIME,
                window: None,
                ari: true,
            },
            time: Arc::new(Timestamp::now),
            stats: Stats::default(),
            seed,
            nonces: 0,
            accounts: Vec::new(),
            orders: Vec::new(),
            certificates: Vec::new(),
        }
    }

    fn next_nonce(&mut self) -> String {
        self.nonces += 1;
        format!("nonce-{}", self.nonces)
    }

    /// The account a request's key id names (its 0-based number).
    fn account(&self, header: &Value) -> Result<usize, Response> {
        let prefix = format!("{}/acme/acct/", self.base);
        header
            .get("kid")
            .and_then(Value::as_str)
            .and_then(|kid| kid.strip_prefix(&prefix))
            .and_then(|number| number.parse::<usize>().ok())
            .filter(|number| (1..=self.accounts.len()).contains(number))
            .map(|number| number - 1)
            .ok_or_else(|| problem(StatusCode::BAD_REQUEST, "accountDoesNotExist", "No account for that key id"))
    }

    /// Order `number` (1-based) of `account`.
    fn order(&self, number: usize, account: usize) -> Result<&Order, Response> {
        number
            .checked_sub(1)
            .and_then(|index| self.orders.get(index))
            .filter(|order| order.account == account)
            .ok_or_else(|| problem(StatusCode::NOT_FOUND, "malformed", "No such order"))
    }

    fn order_json(&self, number: usize) -> Value {
        let order = &self.orders[number - 1];
        let base = &self.base;
        let mut body = json!({
            "status": order.status(),
            "identifiers": [{"type": "dns", "value": order.domain}],
            "authorizations": [format!("{base}/acme/authz/{number}")],
            "finalize": format!("{base}/acme/order/{number}/finalize"),
        });
        if let Some(certificate) = order.certificate {
            body["certificate"] = json!(format!("{base}/acme/cert/{certificate}"));
        }
        if let Some(replaces) = &order.replaces {
            body["replaces"] = json!(replaces);
        }
        body
    }

    /// While the check has not started, the three kinds Let's Encrypt offers; after, only the one tried.
    fn authorization_json(&self, number: usize) -> Value {
        let order = &self.orders[number - 1];
        let mut challenges = Vec::new();
        if order.check == Check::Pending {
            for kind in ["http-01", "dns-01"] {
                challenges.push(json!({
                    "type": kind,
                    "url": format!("{}/acme/chall/{number}/{kind}", self.base),
                    "token": order.token,
                    "status": "pending",
                }));
            }
        }
        challenges.push(self.challenge_json(number));
        json!({
            "status": order.authorization_status(),
            "identifier": {"type": "dns", "value": order.domain},
            "challenges": challenges,
        })
    }

    fn challenge_json(&self, number: usize) -> Value {
        let order = &self.orders[number - 1];
        let status = match order.check {
            Check::Pending => "pending",
            Check::Processing => "processing",
            Check::Valid => "valid",
            Check::Invalid => "invalid",
        };
        let mut body = json!({
            "type": "tls-alpn-01",
            "url": format!("{}/acme/chall/{number}/tls-alpn-01", self.base),
            "token": order.token,
            "status": status,
        });
        if let Some(error) = &order.error {
            body["error"] = error.clone();
        }
        if let Some(validated) = order.validated {
            body["validated"] = json!(whole_seconds(validated));
        }
        body
    }

    /// Renewal information's default window: two days around the moment two thirds of the life have passed.
    fn window(&self, certificate: &Certificate) -> (Timestamp, Timestamp) {
        self.options.window.unwrap_or_else(|| {
            let two_thirds =
                certificate.not_before + certificate.not_after.duration_since(certificate.not_before) * 2 / 3;
            let day = SignedDuration::from_hours(24);
            (two_thirds - day, two_thirds + day)
        })
    }
}

pub(crate) fn router(shared: Shared) -> Router {
    Router::new()
        .route("/directory", get(directory))
        .route("/terms", get(terms))
        .route("/acme/new-nonce", get(new_nonce))
        .route("/acme/new-account", post(new_account))
        .route("/acme/new-order", post(new_order))
        .route("/acme/authz/{number}", post(authorization))
        .route("/acme/chall/{number}/{kind}", post(challenge))
        .route("/acme/order/{number}", post(order))
        .route("/acme/order/{number}/finalize", post(finalize))
        .route("/acme/cert/{number}", post(certificate))
        .route("/acme/renewal-info/{id}", get(renewal_info))
        .layer(axum::middleware::from_fn_with_state(Arc::clone(&shared), every_call))
        .with_state(shared)
}

/// Every answer carries a fresh nonce; while the pretend certificate authority is "down", every call gets 503.
async fn every_call(State(shared): State<Shared>, request: Request, next: Next) -> Response {
    let unavailable = lock(&shared).options.unavailable;
    let mut response = if unavailable {
        let mut down =
            problem(StatusCode::SERVICE_UNAVAILABLE, "serverInternal", "The service is down for maintenance");
        down.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        down
    } else {
        next.run(request).await
    };
    let nonce = lock(&shared).next_nonce();
    if let Ok(value) = HeaderValue::from_str(&nonce) {
        response.headers_mut().insert("Replay-Nonce", value);
    }
    response
}

async fn directory(State(shared): State<Shared>) -> Response {
    let world = lock(&shared);
    let base = &world.base;
    let mut body = json!({
        "newNonce": format!("{base}/acme/new-nonce"),
        "newAccount": format!("{base}/acme/new-account"),
        "newOrder": format!("{base}/acme/new-order"),
        "revokeCert": format!("{base}/acme/revoke-cert"),
        "keyChange": format!("{base}/acme/key-change"),
        "meta": {"termsOfService": format!("{base}/terms")},
    });
    if world.options.ari {
        body["renewalInfo"] = json!(format!("{base}/acme/renewal-info"));
    }
    json_reply(StatusCode::OK, &body)
}

async fn terms() -> &'static str {
    "Pretend Subscriber Agreement: made-up certificates for development and tests only.\n"
}

async fn new_nonce() -> StatusCode {
    StatusCode::OK
}

async fn new_account(State(shared): State<Shared>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let thumbprint = request.header.get("jwk").and_then(thumbprint).ok_or_else(|| {
        problem(StatusCode::BAD_REQUEST, "badPublicKey", "The pretend certificate authority takes EC keys only")
    })?;
    let payload = request.payload.unwrap_or(Value::Null);
    let flag = |name: &str| payload.get(name).and_then(Value::as_bool).unwrap_or(false);
    let mut world = lock(&shared);
    if let Some(index) = world.accounts.iter().position(|account| account.thumbprint == thumbprint) {
        return Ok(account_reply(&world.base, index + 1, StatusCode::OK));
    }
    if flag("onlyReturnExisting") {
        return Err(problem(StatusCode::BAD_REQUEST, "accountDoesNotExist", "No account exists with the provided key"));
    }
    if !flag("termsOfServiceAgreed") {
        return Err(problem(StatusCode::FORBIDDEN, "userActionRequired", "You must agree to the subscriber agreement"));
    }
    world.accounts.push(Account { thumbprint });
    world.stats.accounts += 1;
    Ok(account_reply(&world.base, world.accounts.len(), StatusCode::CREATED))
}

async fn new_order(State(shared): State<Shared>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let mut world = lock(&shared);
    let account = world.account(&request.header)?;
    let payload = request.payload.unwrap_or(Value::Null);
    let domain = match payload.get("identifiers").and_then(Value::as_array).map(Vec::as_slice) {
        Some([only]) if only.get("type").and_then(Value::as_str) == Some("dns") => {
            only.get("value").and_then(Value::as_str)
        }
        _ => None,
    }
    .ok_or_else(|| {
        problem(StatusCode::BAD_REQUEST, "malformed", "The pretend certificate authority takes one DNS name an order")
    })?
    .to_owned();
    let replaces = payload.get("replaces").and_then(Value::as_str).map(str::to_owned);
    if let Some(id) = &replaces {
        if !world.options.ari {
            return Err(problem(StatusCode::BAD_REQUEST, "malformed", "Renewal information is not offered"));
        }
        match world.certificates.iter().find(|certificate| certificate.id == *id) {
            None => return Err(problem(StatusCode::BAD_REQUEST, "malformed", "The certificate to replace is unknown")),
            Some(certificate) if certificate.replaced => {
                return Err(problem(
                    StatusCode::CONFLICT,
                    "alreadyReplaced",
                    "The certificate has already been replaced",
                ));
            }
            Some(_) => {}
        }
        world.stats.replaces.push(id.clone());
    }
    let number = world.orders.len() + 1;
    let token = URL_SAFE_NO_PAD.encode(Sha256::digest(format!("token {number} {}", world.seed).as_bytes()));
    world.orders.push(Order {
        account,
        domain,
        token,
        check: Check::Pending,
        error: None,
        validated: None,
        certificate: None,
        replaces,
    });
    world.stats.orders += 1;
    let mut reply = json_reply(StatusCode::CREATED, &world.order_json(number));
    if let Ok(location) = HeaderValue::from_str(&format!("{}/acme/order/{number}", world.base)) {
        reply.headers_mut().insert(header::LOCATION, location);
    }
    Ok(reply)
}

async fn authorization(State(shared): State<Shared>, Path(number): Path<usize>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let world = lock(&shared);
    let account = world.account(&request.header)?;
    world.order(number, account)?;
    Ok(json_reply(StatusCode::OK, &world.authorization_json(number)))
}

/// A challenge with a payload (`{}`) starts the check; an empty one (POST-as-GET) only reads it.
async fn challenge(State(shared): State<Shared>, Path((number, kind)): Path<(usize, String)>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let checking = Arc::clone(&shared);
    let mut world = lock(&shared);
    let account = world.account(&request.header)?;
    world.order(number, account)?;
    if kind != "tls-alpn-01" {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "malformed",
            "The pretend certificate authority checks tls-alpn-01 only",
        ));
    }
    let order = &mut world.orders[number - 1];
    if request.payload.is_some() && order.check == Check::Pending {
        order.check = Check::Processing;
        tokio::spawn(run_check(checking, number));
    }
    Ok(json_reply(StatusCode::OK, &world.challenge_json(number)))
}

async fn run_check(shared: Shared, number: usize) {
    let (domain, plan) = {
        let world = lock(&shared);
        let order = &world.orders[number - 1];
        let key_authorization = format!("{}.{}", order.token, world.accounts[order.account].thumbprint);
        let digest = Sha256::digest(key_authorization.as_bytes()).to_vec();
        let plan = match (&world.options.refusal, world.options.target) {
            (Some(detail), _) => Err(Failed { kind: "connection", detail: detail.clone() }),
            (None, None) => Err(Failed {
                kind: "dns",
                detail: format!(
                    "DNS problem: NXDOMAIN looking up A for {} - check that a DNS record exists for this domain",
                    order.domain
                ),
            }),
            (None, Some(target)) => Ok((target, digest)),
        };
        (order.domain.clone(), plan)
    };
    let outcome = match plan {
        Ok((target, digest)) => check::check(target, &domain, &digest).await,
        Err(failed) => Err(failed),
    };
    let mut world = lock(&shared);
    let now = (world.time)();
    match outcome {
        Ok(()) => {
            let order = &mut world.orders[number - 1];
            order.check = Check::Valid;
            order.validated = Some(now);
            world.stats.checks_passed += 1;
            tracing::info!(domain, "The pretend certificate authority's check passed");
        }
        Err(failed) => {
            let order = &mut world.orders[number - 1];
            order.check = Check::Invalid;
            order.error = Some(json!({
                "type": format!("{PROBLEM}{}", failed.kind),
                "detail": failed.detail,
                "status": StatusCode::BAD_REQUEST.as_u16(),
            }));
            world.stats.checks_failed += 1;
            tracing::info!(domain, detail = %failed.detail, "The pretend certificate authority's check failed");
        }
    }
}

async fn order(State(shared): State<Shared>, Path(number): Path<usize>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let world = lock(&shared);
    let account = world.account(&request.header)?;
    world.order(number, account)?;
    Ok(json_reply(StatusCode::OK, &world.order_json(number)))
}

async fn finalize(State(shared): State<Shared>, Path(number): Path<usize>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let mut world = lock(&shared);
    let account = world.account(&request.header)?;
    let status = world.order(number, account)?.status();
    if status != "ready" {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "orderNotReady",
            &format!("Order's status (\"{status}\") is not acceptable for finalization"),
        ));
    }
    let csr = request
        .payload
        .as_ref()
        .and_then(|payload| payload.get("csr"))
        .and_then(Value::as_str)
        .and_then(|text| URL_SAFE_NO_PAD.decode(text).ok())
        .ok_or_else(|| problem(StatusCode::BAD_REQUEST, "badCSR", "The request carries no CSR"))?;
    let not_before = whole_seconds((world.time)() - BACKDATE);
    let not_after = not_before + world.options.lifetime;
    let domain = world.orders[number - 1].domain.clone();
    let signed = world
        .ca
        .sign(&csr, &domain, not_before, not_after)
        .map_err(|detail| problem(StatusCode::BAD_REQUEST, "badCSR", &detail))?;
    if let Some(replaced) = world.orders[number - 1].replaces.clone() {
        for certificate in world.certificates.iter_mut().filter(|certificate| certificate.id == replaced) {
            certificate.replaced = true;
        }
    }
    world.certificates.push(Certificate {
        chain_pem: signed.chain_pem,
        id: signed.id,
        not_before,
        not_after,
        replaced: false,
    });
    let certificate = world.certificates.len();
    world.orders[number - 1].certificate = Some(certificate);
    world.stats.certificates += 1;
    Ok(json_reply(StatusCode::OK, &world.order_json(number)))
}

async fn certificate(State(shared): State<Shared>, Path(number): Path<usize>, body: Bytes) -> Reply {
    let request = read(&body)?;
    let world = lock(&shared);
    let account = world.account(&request.header)?;
    let owned = world.orders.iter().any(|order| order.account == account && order.certificate == Some(number));
    let certificate = number
        .checked_sub(1)
        .and_then(|index| world.certificates.get(index))
        .filter(|_| owned)
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "malformed", "No such certificate"))?;
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "application/pem-certificate-chain")], certificate.chain_pem.clone())
        .into_response())
}

/// RFC 9773: a plain GET, without a signature.
async fn renewal_info(State(shared): State<Shared>, Path(id): Path<String>) -> Reply {
    let mut world = lock(&shared);
    if !world.options.ari {
        return Err(problem(StatusCode::NOT_FOUND, "malformed", "Renewal information is not offered"));
    }
    world.stats.renewal_info_asks += 1;
    let certificate = world
        .certificates
        .iter()
        .find(|certificate| certificate.id == id)
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "malformed", "Unknown certificate"))?;
    let (start, end) = world.window(certificate);
    let body = json!({"suggestedWindow": {"start": whole_seconds(start), "end": whole_seconds(end)}});
    let mut reply = json_reply(StatusCode::OK, &body);
    reply.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static(RENEWAL_INFO_AGAIN));
    Ok(reply)
}

/// A request's protected header and payload (`None` for POST-as-GET). The pretend certificate authority does not check
/// signatures: it only ever serves this computer.
struct Signed {
    header: Value,
    payload: Option<Value>,
}

fn read(body: &[u8]) -> Result<Signed, Response> {
    let malformed = |detail: &str| problem(StatusCode::BAD_REQUEST, "malformed", detail);
    let jws: Value = serde_json::from_slice(body).map_err(|_| malformed("The request is not a JWS"))?;
    let decode = |text: &str| -> Result<Value, Response> {
        let bytes = URL_SAFE_NO_PAD.decode(text).map_err(|_| malformed("A JWS part is not base64url"))?;
        serde_json::from_slice(&bytes).map_err(|_| malformed("A JWS part is not JSON"))
    };
    let header = decode(jws.get("protected").and_then(Value::as_str).ok_or_else(|| malformed("No protected header"))?)?;
    let payload = match jws.get("payload").and_then(Value::as_str) {
        Some("") => None,
        Some(text) => Some(decode(text)?),
        None => return Err(malformed("No payload")),
    };
    Ok(Signed { header, payload })
}

/// RFC 7638 thumbprint of an EC key: SHA-256 over its required members in name order, base64url-encoded.
fn thumbprint(jwk: &Value) -> Option<String> {
    let member = |name: &str| jwk.get(name).and_then(Value::as_str);
    if member("kty")? != "EC" {
        return None;
    }
    let canonical =
        format!(r#"{{"crv":"{}","kty":"EC","x":"{}","y":"{}"}}"#, member("crv")?, member("x")?, member("y")?);
    Some(URL_SAFE_NO_PAD.encode(Sha256::digest(canonical.as_bytes())))
}

fn account_reply(base: &str, number: usize, status: StatusCode) -> Response {
    let url = format!("{base}/acme/acct/{number}");
    let mut reply = json_reply(status, &json!({"status": "valid", "contact": [], "orders": format!("{url}/orders")}));
    if let Ok(location) = HeaderValue::from_str(&url) {
        reply.headers_mut().insert(header::LOCATION, location);
    }
    reply
}

fn json_reply(status: StatusCode, body: &Value) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}

fn problem(status: StatusCode, kind: &str, detail: &str) -> Response {
    let body = json!({"type": format!("{PROBLEM}{kind}"), "detail": detail, "status": status.as_u16()});
    (status, [(header::CONTENT_TYPE, "application/problem+json")], body.to_string()).into_response()
}

/// RFC 3339 times without fractions of a second, as Let's Encrypt writes them.
fn whole_seconds(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second()).unwrap_or(at)
}
