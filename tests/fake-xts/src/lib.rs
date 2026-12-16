//! A pretend XTS server (addendum G.3): the Market Data REST calls and the Socket.IO price stream the app uses (brief
//! ALG-5), and the Interactive login with a pretend login page, the session, and the balance, order book and positions
//! reads (brief ALG-6), and the margin calculator (brief ALG-8), in the shapes of the XTS documents, with made-up
//! instruments, prices, users and orders only. It takes no orders: every order call is refused and counted (ALG-6 rule
//! E1, ALG-8 rule H1).
//! Tests start it on a free port of 127.0.0.1 and steer it through [`FakeXts`]; `just fake-xts` runs it for
//! development. It listens on 127.0.0.1 only and never connects anywhere.

mod dataset;
mod interactive;
mod server;
mod stream;

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub use dataset::{Contract, Dataset, Exchange, Spot, Underlying, premium_paise, xts_seconds};
pub use interactive::{
    Book, DEALER, INVESTOR, InteractiveStats, MarginAnswer, PASSWORD, PretendKey, ReturnForm, pretend_margin_paise,
};
pub use server::{Call, Failure, KEY, SECRET, Stats, TOUCHLINE_EVENT, USER_ID, touchline_json};

use server::{Shared, StreamCommand, World, lock};

/// A running pretend XTS. Dropping it stops the server and drops its streams.
pub struct FakeXts {
    address: SocketAddr,
    shared: Shared,
    shutdown: Option<oneshot::Sender<()>>,
    tasks: Vec<JoinHandle<()>>,
}

impl fmt::Debug for FakeXts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeXts").field("address", &self.address).finish_non_exhaustive()
    }
}

impl FakeXts {
    /// Starts on a free port of 127.0.0.1.
    pub async fn start(dataset: Dataset) -> io::Result<Self> {
        Self::start_on(SocketAddr::from(([127, 0, 0, 1], 0)), dataset).await
    }

    /// Starts on `address`, which must be on this computer.
    pub async fn start_on(address: SocketAddr, dataset: Dataset) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "the pretend XTS listens on 127.0.0.1 only"));
        }
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let mut world = World::new(dataset);
        world.interactive.base = format!("http://{address}");
        let shared: Shared = Arc::new(Mutex::new(world));
        let app = server::router(Arc::clone(&shared));
        let (shutdown, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let serving = axum::serve(listener, app).with_graceful_shutdown(async {
                let _ = stopped.await;
            });
            if let Err(e) = serving.await {
                tracing::warn!(error = %e, "The pretend XTS stopped");
            }
        });
        Ok(Self { address, shared, shutdown: Some(shutdown), tasks: vec![server] })
    }

    /// The address to type into the app, such as `http://127.0.0.1:18080`.
    pub fn server_address(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Moves prices and sends a touchline of every subscribed instrument every `interval`.
    pub fn start_ticker(&mut self, interval: Duration) {
        let shared = Arc::clone(&self.shared);
        self.tasks.push(tokio::spawn(async move {
            let mut ticks = tokio::time::interval(interval);
            loop {
                ticks.tick().await;
                let mut world = lock(&shared);
                world.step_prices();
                world.push_ticks();
            }
        }));
    }

    /// One touchline of every subscribed instrument, to every stream.
    pub fn push_ticks(&self) {
        lock(&self.shared).push_ticks();
    }

    /// Moves every spot a little, as the ticker does, then sends a touchline of every subscribed instrument: a market
    /// that moves, for tests that step their own clock.
    pub fn move_and_push_ticks(&self) {
        let mut world = lock(&self.shared);
        world.step_prices();
        world.push_ticks();
    }

    /// Sends `text` as it is to every stream, such as an old or repeated touchline event.
    pub fn push_raw(&self, text: &str) {
        lock(&self.shared).broadcast(text);
    }

    /// The day's list: a new list, such as yesterday's or one with bad rows.
    pub fn set_dataset(&self, dataset: Dataset) {
        lock(&self.shared).set_dataset(dataset);
    }

    pub fn dataset(&self) -> Dataset {
        lock(&self.shared).dataset.clone()
    }

    /// The underlying's spot now, in paise.
    pub fn set_spot(&self, name: &str, paise: i64) {
        lock(&self.shared).set_spot(name, paise);
    }

    /// Where the exchange times of the prices come from (the computer's clock unless set): a test's clock, so the
    /// prices are as fresh as the time the app is told.
    pub fn set_time_source(&self, now: impl Fn() -> jiff::Timestamp + Send + Sync + 'static) {
        lock(&self.shared).time = Arc::new(now);
    }

    /// The key's subscription limit.
    pub fn set_limit(&self, limit: u32) {
        lock(&self.shared).limit = limit;
    }

    /// The date the login answer gives for the end of API access, written day-month-year as XTS does.
    pub fn set_access_ends(&self, day_month_year: &str) {
        lock(&self.shared).access_ends = day_month_year.to_owned();
    }

    /// The heartbeat the stream's opening packet asks for, in milliseconds.
    pub fn set_heartbeat(&self, ping_interval_ms: u64, ping_timeout_ms: u64) {
        lock(&self.shared).heartbeat = (ping_interval_ms, ping_timeout_ms);
    }

    /// The next `times` answers to `call` go wrong as `failure` says.
    pub fn fail_next(&self, call: Call, failure: Failure, times: usize) {
        let mut world = lock(&self.shared);
        let queue = world.failures.entry(call).or_default();
        queue.extend(std::iter::repeat_n(failure, times));
    }

    /// Ends the session as another login with the same key would: calls with the old token are refused and the
    /// streams get XTS's error event and close (rule K3).
    pub fn end_session(&self) {
        lock(&self.shared).end_session("Session ended: logged in elsewhere");
    }

    /// Drops every stream without a closing handshake, as when the network goes.
    pub fn drop_streams(&self) {
        let mut world = lock(&self.shared);
        for (_, stream) in std::mem::take(&mut world.streams) {
            let _ = stream.send(StreamCommand::Drop);
        }
        world.stats.streams_connected = 0;
    }

    /// Stops answering heartbeats and sending prices (the stream goes silent), or starts again.
    pub fn set_muted(&self, muted: bool) {
        lock(&self.shared).muted = muted;
    }

    /// Options' touchlines without an ask from now on (nobody sells, so a paper buy waits), or with one again.
    pub fn set_asks(&self, asks: bool) {
        lock(&self.shared).asks = asks;
    }

    /// Options' touchlines without a bid from now on (nobody buys, so a paper sell waits), or with one again.
    pub fn set_bids(&self, bids: bool) {
        lock(&self.shared).bids = bids;
    }

    /// Interactive: how the login page sends the access token back (rule B8).
    pub fn set_return_form(&self, form: ReturnForm) {
        lock(&self.shared).interactive.return_form = form;
    }

    /// Interactive: the login page logs in by itself as this user (investor or dealer), as a person would type them, or
    /// waits for typing again (`None`).
    pub fn set_auto_login(&self, user: Option<&'static str>) {
        lock(&self.shared).interactive.auto_login = user;
    }

    /// Interactive: the exchange segments a session login gives, such as `["NSEFO", "NSECM"]` (rule C7).
    pub fn set_segments(&self, segments: &[&str]) {
        lock(&self.shared).interactive.segments = segments.iter().map(|segment| (*segment).to_owned()).collect();
    }

    /// Interactive: what the order book and positions hold (rule C3).
    pub fn set_book(&self, book: Book) {
        lock(&self.shared).interactive.book = book;
    }

    /// Interactive: how the margin calculator answers from now on (brief ALG-8 C6).
    pub fn set_margin_answer(&self, answer: MarginAnswer) {
        lock(&self.shared).interactive.margin = answer;
    }

    /// Interactive: ends every API session, as the broker's daily end of sessions or a login elsewhere does.
    pub fn end_interactive_sessions(&self) {
        lock(&self.shared).interactive.end_sessions();
    }

    /// Interactive: a person's login on the pretend login page at `page` (user ID, the password and a TOTP), without a
    /// browser: the address the page sends the login window back to.
    pub fn return_address(&self, page: &url::Url, user_id: &str) -> Result<url::Url, String> {
        let pairs: std::collections::HashMap<String, String> = page.query_pairs().into_owned().collect();
        let field = |name: &str| pairs.get(name).cloned().unwrap_or_default();
        lock(&self.shared).interactive.return_address(&field("appKey"), &field("returnURL"), user_id)
    }

    pub fn interactive_stats(&self) -> InteractiveStats {
        lock(&self.shared).interactive.stats.clone()
    }

    pub fn stats(&self) -> Stats {
        let world = lock(&self.shared);
        let mut stats = world.stats.clone();
        stats.subscribed = world.subscribed().clone();
        stats
    }

    /// The touchline JSON of an instrument now, as quotes give it.
    pub fn touchline(&self, segment: u16, instrument_id: u64) -> Option<serde_json::Value> {
        lock(&self.shared).touchline((segment, instrument_id))
    }

    /// Stops the server and drops its streams.
    pub async fn stop(mut self) {
        self.drop_streams();
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        for task in self.tasks.drain(..) {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for FakeXts {
    fn drop(&mut self) {
        self.drop_streams();
        for task in &self.tasks {
            task.abort();
        }
    }
}
