//! What the Market Data service publishes for the screens and the header's Data light (rules K1-K7, L3, I3, P3, P7,
//! C6 and H1). Times are UTC; the screens show them in IST.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::Serialize;
use uuid::Uuid;

use domain::instruments::SubscriptionNeed;
use domain::market_data::{SUBSCRIPTION_SPACING, SUBSCRIPTIONS_PER_REQUEST};

use super::records::Provider;
use crate::platform::keystore::KeyStoreKind;

/// Everything the Market Data and Instruments screens show about the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarketDataStatus {
    /// The saved provider and server address, once set up.
    pub provider: Option<Provider>,
    pub server: Option<String>,
    pub key_store: KeyStoreView,
    /// Whether the key store holds a key and secret (never their values).
    pub keys_stored: bool,
    pub connection: Connection,
    pub session: Option<SessionView>,
    pub stream: StreamView,
    pub list: ListView,
    pub subscriptions: SubscriptionsView,
    /// The subscription requests that wait for their turn (rule P5); `None` when none does.
    pub requests: Option<RequestsView>,
    /// Oldest pick first.
    pub picks: Vec<PickView>,
    /// The next morning login (rule K4), when one is due.
    pub next_login_at: Option<Timestamp>,
    /// Whether the prices that stream are fresh (rules P3, P7 and C6).
    pub prices: PricesHealth,
    /// While the price stream is down: when Data turns red if it is still down (rule H1); `None` when that does not
    /// happen today.
    pub down_turns_red_at: Option<Timestamp>,
    pub light: Light,
    /// Grows by one with every change, so a screen never replaces a newer status with an older one: an answer to a
    /// command can reach the window after the event of a later change.
    pub revision: u64,
}

/// The key store the settings chose, and whether it works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyStoreView {
    pub kind: KeyStoreKind,
    /// Why it cannot be used, in plain words; `None` when it works.
    pub problem: Option<String>,
}

/// The connection to the Market Data server (rules K3-K5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Connection {
    /// No server address and keys yet.
    NotSetUp,
    /// The computer has no key store the app can use, so Market Data stays off (keys are never written elsewhere).
    NoKeyStore {
        problem: String,
    },
    /// Set up, not logged in: not a trading day (rule K4), or the app has just started.
    Waiting {
        next_login_at: Timestamp,
    },
    LoggingIn {
        since: Timestamp,
    },
    Connected {
        since: Timestamp,
    },
    /// The last login failed for a reason that may pass (no answer, server error); tried again at `next_try_at`.
    Retrying {
        since: Timestamp,
        reason: String,
        next_try_at: Timestamp,
    },
    /// The server refused the stored key or secret. Tried again at the next morning login or when you press Connect.
    LoginRefused {
        at: Timestamp,
        reason: String,
        #[serde(with = "uuid::serde::simple")]
        trace_id: Uuid,
    },
    /// Another login ended our session 3 times within 10 minutes (rule K4): no more logins until you press Reconnect.
    KeyInUseElsewhere {
        since: Timestamp,
        reason: String,
    },
    /// You disconnected. The next morning login, or Connect, logs in again.
    Disconnected {
        at: Timestamp,
    },
}

/// The session from the last login (rules K3 and K7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionView {
    pub logged_in_at: Timestamp,
    /// 24 hours after the login.
    pub valid_until: Timestamp,
    /// The day the Market Data API access ends, as the login said.
    pub access_ends: Option<Date>,
    /// Within 14 days of `access_ends` (PICK 9).
    pub access_ends_soon: bool,
}

/// The price stream (rules K5 and K6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StreamView {
    Off,
    Connecting {
        since: Timestamp,
    },
    Connected {
        since: Timestamp,
    },
    /// Lost at `since`; `tries` reconnects so far, the next at `next_try_at`.
    Reconnecting {
        since: Timestamp,
        reason: String,
        tries: u32,
        next_try_at: Timestamp,
    },
}

/// Today's instrument list (rules L1-L3, L8, L9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ListView {
    /// Not a trading day: no list is needed today.
    NotNeeded {
        last_list_day: Option<Date>,
    },
    /// Not downloaded yet: before 08:30, or waiting for Market Data to connect.
    Waiting {
        from: Option<Timestamp>,
        last_list_day: Option<Date>,
    },
    Downloading {
        since: Timestamp,
        tries: u32,
    },
    InUse {
        trading_day: Date,
        downloaded_at: Timestamp,
        instruments: u32,
        contracts: u32,
        contracts_nse: u32,
        contracts_bse: u32,
        skipped_rows: u32,
        changes: u32,
        previous_day: Option<Date>,
        file_name: String,
        file_bytes: u64,
    },
    /// Every try today failed or was refused; tried again every 2 minutes.
    Failing {
        tries: u32,
        last_at: Timestamp,
        reason: String,
        detail: String,
        next_try_at: Option<Timestamp>,
        last_list_day: Option<Date>,
    },
}

/// The subscriptions counted against the Market Data key's limit (rule P5, PICK 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct SubscriptionsView {
    /// Subscribed now.
    pub in_use: u32,
    /// What streams today when every picked instrument streams.
    pub today: u32,
    /// Every picked instrument at its busiest at once, with the header spots.
    pub busiest: u32,
    /// The key's limit, once XTS has said (it reports what is left after each subscription).
    pub limit: Option<u32>,
}

/// The subscription requests that wait for their turn, and the pace they keep (rule P5; brief ALG-15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequestsView {
    /// When the next one goes.
    pub next_at: Timestamp,
    /// At most this many instruments in one request.
    pub per_request: usize,
    /// At least this many seconds between two requests.
    pub seconds_apart: i64,
    /// Why the last request has to go again, if it has to.
    pub problem: Option<RequestProblem>,
}

impl RequestsView {
    pub fn new(next_at: Timestamp, problem: Option<RequestProblem>) -> Self {
        Self { next_at, per_request: SUBSCRIPTIONS_PER_REQUEST, seconds_apart: SUBSCRIPTION_SPACING.as_secs(), problem }
    }
}

/// Why a subscription request did not go through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequestProblem {
    /// The server refused it; otherwise no answer came or it could not be read.
    pub refused: bool,
    pub reason: String,
}

/// A picked instrument (rules I2 and I3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PickView {
    /// "NSE" or "BSE".
    pub exchange: &'static str,
    pub name: String,
    pub picked_at: Timestamp,
    pub readiness: Readiness,
    /// Its subscriptions, once its spot price and today's list are known.
    pub need: Option<NeedView>,
    /// Subscribed for it now, its spot included.
    pub streaming: u32,
}

/// Whether a picked instrument is ready to trade (rule I3), and if not, why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Readiness {
    Ready,
    /// Today's list says it cannot be traded (rule L7), or it is gone from the list.
    NotTradable {
        reasons: Vec<String>,
    },
    /// Waiting for something that comes by itself: the connection, today's list, its spot price.
    Waiting {
        reason: String,
    },
    /// Its strikes are being subscribed, one request after another (rule P5).
    Subscribing {
        reason: String,
    },
    /// Its prices do not stream: the subscription limit, or XTS refused its subscriptions.
    NotStreaming {
        reason: String,
    },
}

impl Readiness {
    pub fn is_ready(&self) -> bool {
        matches!(self, Readiness::Ready)
    }
}

/// An instrument's subscriptions (rule P5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NeedView {
    pub today: u32,
    pub normal: u32,
    pub normal_strikes: u32,
    pub busiest: u32,
}

impl From<SubscriptionNeed> for NeedView {
    fn from(need: SubscriptionNeed) -> Self {
        Self { today: need.today, normal: need.normal, normal_strikes: need.normal_strikes, busiest: need.busiest }
    }
}

/// How fresh the streaming prices are (rules P3, P7 and C6). Changes only when the state changes, so the status is
/// not sent again every second; the ages are on the prices view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PricesHealth {
    /// No price stream: the connection and stream states say why.
    NotStreaming,
    /// Outside market hours: the prices are the last of a session.
    MarketClosed,
    /// The first minute after the open, before the first updates arrive.
    Opening,
    Fresh,
    /// From 15:30, while the options trade until 15:45: spot stands still, and the picked options are updated (brief
    /// ALG-24 N5).
    SpotEnded,
    /// A picked instrument's spot has not been updated for more than 60 s of market hours (rule P3), or, with nothing
    /// picked, neither header spot has: `name` is the spot, `since` its last exchange update. From 15:30: no
    /// option of a picked instrument has, and `name` is "NIFTY option prices" (brief ALG-24 N5).
    Stale {
        name: String,
        since: Option<Timestamp>,
    },
    /// By 09:16 no picked instrument's spot has moved since 09:15 on a day the calendar calls open (rule C6).
    NotMoving,
    /// Price times run more than 5 s ahead of the PC clock (rule P7): they count as stale.
    ClockBehind,
}

/// The header's Data light (rule H1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Light {
    pub level: LightLevel,
    /// What the light means right now, as its tooltip says it.
    pub text: String,
    /// The stable reason, such as "prices_stale": one alert per red reason (rule H2).
    pub code: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LightLevel {
    Off,
    Ok,
    Warn,
    Error,
}
