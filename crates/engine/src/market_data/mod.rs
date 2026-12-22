//! Market Data (brief ALG-5 parts 5b and 5c, rules K1-K7, L1-L9, I1-I3, P1-P8 and H1-H3; decision 0027): the
//! connection to the Market Data provider (XTS first), the day's instrument list, the picked instruments, their price
//! stream and how fresh its prices are.
//!
//! One service task owns the connection and everything that depends on it, so every change of state happens in one
//! place and in order (standard 5.24). The screens read what it publishes and send it commands; the price stream
//! writes prices straight into the [`PriceBook`].

mod checks;
mod health;
mod list;
mod plan;
pub mod prices;
mod queue;
pub mod records;
mod service;
mod session;
pub mod status;
mod stream;
mod subscriptions;
pub mod views;
pub(crate) mod words;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;
use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

use domain::instruments::{InstrumentKey, PickedStream, SpotSource};

pub use checks::{CheckReport, CheckResult, CheckState};
pub use prices::PriceBook;
pub use records::{LogRow, Provider};
pub use status::{
    Connection, KeyStoreView, Light, LightLevel, ListView, MarketDataStatus, NeedView, PickView, PricesHealth,
    Readiness, RequestProblem, RequestsView, SessionView, StreamView, SubscriptionsView,
};
pub use views::{PickWindow, PricesView, TickersView};

use crate::clock::Clock;
use crate::events::EventBus;
use crate::instruments::calendar::Calendar;
use crate::instruments::daily::DayList;
use crate::platform::config::{Secret, TradingMode};
use crate::platform::keystore::KeyStore;
use crate::problem::Problem;

/// How long a command may wait for the service before the screen is told to try again.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// How long shutdown waits for the logout.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);

/// What the service needs.
#[derive(Debug, Clone)]
pub struct MarketDataDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub calendar: Arc<Calendar>,
    pub keys: KeyStore,
    /// The TLS settings for every connection to the server; why there are none, if the system's certificates could
    /// not be loaded.
    pub tls: Result<Arc<ClientConfig>, String>,
    pub bus: EventBus,
    pub mode: TradingMode,
    /// Where the day's lists are saved (rule L9).
    pub list_dir: PathBuf,
}

/// What the "Test and connect" form sends (rule K2). The key and secret are kept only if the login works.
#[derive(Debug, Clone)]
pub struct SetUp {
    pub provider: String,
    pub server: String,
    pub key: Secret,
    pub secret: Secret,
}

/// What the service publishes after every change.
#[derive(Debug, Clone)]
pub struct Published {
    pub status: MarketDataStatus,
    /// Today's list, while one is in use.
    pub list: Option<Arc<DayList>>,
    /// NIFTY 50 and SENSEX, once the index list has given their ids.
    pub header_spots: Arc<Vec<SpotSource>>,
    /// Each picked instrument's share of the subscriptions, oldest pick first (for checking a new pick, PICK 3).
    pub pick_streams: Arc<Vec<PickedStream>>,
    /// Each picked instrument's spot and where its window was placed, oldest pick first (for the price views).
    pub pick_windows: Arc<Vec<PickWindow>>,
    /// Strategy runs that are not stopped, as the runs last said (brief ALG-8 J2: room for their held contracts).
    pub runs: u32,
}

impl Published {
    /// Whether a picked instrument has strikes that do not stream yet, so none may be chosen: the best one could be
    /// among them (rules C3 and P5). A stream lost later changes nothing: the last prices of a whole window count while
    /// they are fresh enough for rule C3, those of half a window never.
    pub fn window_is_incomplete(&self, instrument: &InstrumentKey) -> bool {
        self.pick_windows.iter().any(|window| window.key == *instrument && !window.is_complete)
    }
}

/// The handle the engine keeps. Cheap to clone; every clone talks to the same service.
#[derive(Debug, Clone)]
pub struct MarketData {
    commands: mpsc::Sender<Command>,
    published: watch::Receiver<Published>,
    prices: Arc<PriceBook>,
    clock: Arc<dyn Clock>,
    calendar: Arc<Calendar>,
}

/// What the screens ask the service to do.
#[derive(Debug)]
pub(crate) enum Command {
    SetUp {
        request: SetUp,
        trace_id: Uuid,
        reply: Reply,
    },
    Connect {
        trace_id: Uuid,
        reply: Reply,
    },
    Disconnect {
        trace_id: Uuid,
        reply: Reply,
    },
    Reconnect {
        trace_id: Uuid,
        reply: Reply,
    },
    RetryNow {
        trace_id: Uuid,
        reply: Reply,
    },
    Pick {
        key: InstrumentKey,
        trace_id: Uuid,
        reply: Reply,
    },
    Unpick {
        key: InstrumentKey,
        trace_id: Uuid,
        reply: Reply,
    },
    RefreshSpots,
    /// The strategy runs' held contracts and how many runs are not stopped (brief ALG-8 J2, PICK 36).
    Runs {
        held: std::collections::BTreeSet<crate::brokers::xts::InstrumentRef>,
        runs: u32,
    },
    Check {
        trace_id: Uuid,
        reply: oneshot::Sender<CheckReport>,
    },
    Stop {
        reply: oneshot::Sender<()>,
    },
}

pub(crate) type Reply = oneshot::Sender<Result<(), Problem>>;

impl MarketData {
    /// Starts the service. It reads what is saved (provider, server, keys, picks, today's list) and logs in if a
    /// trading day calls for it (rule K4).
    pub fn start(deps: MarketDataDeps) -> (Self, JoinHandle<()>) {
        let prices = Arc::new(PriceBook::new());
        let (commands, receiver) = mpsc::channel(32);
        let clock = Arc::clone(&deps.clock);
        let calendar = Arc::clone(&deps.calendar);
        let (service, published) = service::Service::new(deps, Arc::clone(&prices), receiver);
        let task = tokio::spawn(service.run());
        (Self { commands, published, prices, clock, calendar }, task)
    }

    pub fn published(&self) -> Published {
        self.published.borrow().clone()
    }

    pub fn status(&self) -> MarketDataStatus {
        self.published.borrow().status.clone()
    }

    /// Changes of the published state.
    pub fn watch(&self) -> watch::Receiver<Published> {
        self.published.clone()
    }

    pub fn prices(&self) -> &PriceBook {
        &self.prices
    }

    /// The price book itself, for the paper fills of the strategy runs (brief ALG-8 C7), which wait on its updates in
    /// their own tasks.
    pub fn shared_prices(&self) -> Arc<PriceBook> {
        Arc::clone(&self.prices)
    }

    /// The Market Data screen's price cards now: spots, each picked instrument's option window, the stream's figures
    /// (rules P1-P4, P7 and H3).
    pub fn prices_view(&self) -> PricesView {
        let published = self.published();
        views::prices_view(&self.view_input(&published))
    }

    /// The header's tickers now: NIFTY 50 and SENSEX.
    pub fn tickers(&self) -> TickersView {
        let published = self.published();
        views::tickers_view(&self.view_input(&published))
    }

    fn view_input<'a>(&'a self, published: &'a Published) -> views::ViewInput<'a> {
        views::ViewInput {
            now: self.clock.now(),
            calendar: &self.calendar.trading,
            list: published.list.as_deref(),
            header_spots: &published.header_spots,
            picks: &published.pick_windows,
            prices: &self.prices,
        }
    }

    /// Check now (rule H3): runs every check and says what each found.
    pub async fn check(&self) -> Result<CheckReport, Problem> {
        let trace_id = Uuid::new_v4();
        let unavailable = || {
            Problem::new(
                503,
                "market_data.unavailable",
                "Market Data is busy or stopping. Try again in a moment.",
                trace_id,
            )
        };
        let (reply, answer) = oneshot::channel();
        self.commands.send(Command::Check { trace_id, reply }).await.map_err(|_| unavailable())?;
        match tokio::time::timeout(COMMAND_TIMEOUT, answer).await {
            Ok(Ok(report)) => Ok(report),
            _ => Err(unavailable()),
        }
    }

    /// "Test and connect" (rules K2 and K3): logs in with the new details and keeps them only if the login works.
    pub async fn set_up(&self, request: SetUp) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::SetUp { request, trace_id, reply }).await
    }

    /// Logs in now, on any day (rule K4: no logins on non-trading days unless you press Connect).
    pub async fn connect(&self) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::Connect { trace_id, reply }).await
    }

    /// Stops the stream and logs out; the next morning login, or Connect, logs in again.
    pub async fn disconnect(&self) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::Disconnect { trace_id, reply }).await
    }

    /// Logs in again and restores every subscription; after "another program is using this key", logins resume.
    pub async fn reconnect(&self) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::Reconnect { trace_id, reply }).await
    }

    /// Does now what is waiting for its next try: the stream's reconnect, a login, or the list download.
    pub async fn retry_now(&self) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::RetryNow { trace_id, reply }).await
    }

    /// Picks an instrument to trade (rules I1, I2 and P5): refused if it would not fit the subscription limit at
    /// everyone's busiest.
    pub async fn pick(&self, key: InstrumentKey) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::Pick { key, trace_id, reply }).await
    }

    pub async fn unpick(&self, key: InstrumentKey) -> Result<MarketDataStatus, Problem> {
        self.ask(|trace_id, reply| Command::Unpick { key, trace_id, reply }).await
    }

    /// Asks for fresh spot prices of the list's instruments, for the Instruments screen (at most once a minute).
    pub fn refresh_spots(&self) {
        // A full queue means the service is busy; the screen asks again on its next refresh.
        let _ = self.commands.try_send(Command::RefreshSpots);
    }

    /// The strategy runs' held contracts, which always stream, and how many runs are not stopped (brief ALG-8 J2,
    /// PICK 36). Sent by the runs whenever either changes.
    pub async fn hold(&self, held: std::collections::BTreeSet<crate::brokers::xts::InstrumentRef>, runs: u32) {
        // The service may be stopping; the runs send the set again with their next change.
        let _ = self.commands.send(Command::Runs { held, runs }).await;
    }

    /// Stops the stream and logs out (standard 9.8). Calling it again does nothing.
    pub async fn stop(&self) {
        let (reply, answer) = oneshot::channel();
        if self.commands.send(Command::Stop { reply }).await.is_ok() {
            let _ = tokio::time::timeout(STOP_TIMEOUT, answer).await;
        }
    }

    async fn ask(&self, command: impl FnOnce(Uuid, Reply) -> Command) -> Result<MarketDataStatus, Problem> {
        let trace_id = Uuid::new_v4();
        let unavailable = || {
            Problem::new(
                503,
                "market_data.unavailable",
                "Market Data is busy or stopping. Try again in a moment.",
                trace_id,
            )
        };
        let (reply, answer) = oneshot::channel();
        self.commands.send(command(trace_id, reply)).await.map_err(|_| unavailable())?;
        match tokio::time::timeout(COMMAND_TIMEOUT, answer).await {
            Ok(Ok(result)) => result.map(|()| self.status()),
            _ => Err(unavailable()),
        }
    }
}
