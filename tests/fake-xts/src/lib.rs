//! A pretend XTS server (addendum G.3): the Market Data REST calls and the Socket.IO price stream the app uses (brief
//! ALG-5) with the subscription limits and refusals of the owner's broker (brief ALG-15), and the Interactive login
//! with a pretend login page or with the key and secret alone (brief ALG-13), the session, and the balance, order book
//! and positions reads (brief ALG-6), the margin calculator (brief ALG-8), and Place Order, Cancel Order and the trade
//! book on a pretend exchange that fills as a test says (brief ALG-9), in the shapes of the XTS documents, with made-up
//! instruments, prices, users and orders only. Every order call is counted, so a paper trading test can check that
//! none came (ALG-8 rule H1).
//! Tests start it on a free port of 127.0.0.1 and steer it through [`FakeXts`]; `just fake-xts` runs it for
//! development. It listens on 127.0.0.1 only and never connects anywhere.

mod dataset;
mod interactive;
mod orders;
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
    API_VERSION, Book, DEALER, INVESTOR, InteractiveStats, MarginAnswer, ONE_CLIENT_DEALER, PASSWORD, PretendKey,
    ReturnForm, SessionRequest, pretend_margin_paise,
};
pub use orders::{Fills, NO_ANSWER, PlacedOrder, Status as OrderStatus};
pub use server::{Call, Failure, KEY, SECRET, Stats, SubscriptionRequest, TOUCHLINE_EVENT, USER_ID, touchline_json};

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

    /// Starts on the first address that the name `localhost` gives on this computer, for a client that reaches it by
    /// that name (brief ALG-11: plain http on a server typed by name, not as 127.0.0.1). The first address, because a
    /// client tries them in order, and Windows waits about two seconds on a refused ::1 before it tries 127.0.0.1.
    pub async fn start_by_name(dataset: Dataset) -> io::Result<Self> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, "this computer gives no address for localhost");
        for address in tokio::net::lookup_host(("localhost", 0)).await? {
            match Self::start_on(address, dataset.clone()).await {
                Ok(fake) => return Ok(fake),
                Err(e) => last = e,
            }
        }
        Err(last)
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

    /// The same server by name, such as `http://localhost:18080` (see [`FakeXts::start_by_name`]).
    pub fn server_address_by_name(&self) -> String {
        format!("http://localhost:{}", self.address.port())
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

    /// Whether the Market Data logout of the documents works; the owner's broker does not offer it.
    pub fn set_offers_logout(&self, offers: bool) {
        lock(&self.shared).offers_logout = offers;
    }

    /// How many failures set with [`FakeXts::fail_next`] no call has met yet: 0 once the call they wait for has come.
    pub fn failures_waiting(&self, call: Call) -> usize {
        lock(&self.shared).failures.get(&call).map_or(0, std::collections::VecDeque::len)
    }

    /// Whether the price stream says that the session has ended (XTS's error event), as the documents have it. The
    /// owner's broker does not: it only closes the stream, and a stream opened with the ended login too (K-74).
    pub fn set_says_session_ended(&self, says: bool) {
        lock(&self.shared).says_session_ended = says;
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
    /// streams get XTS's error event and close (rule K3), or only close ([`FakeXts::set_says_session_ended`]).
    pub fn end_session(&self) {
        lock(&self.shared).end_session("Session ended: logged in elsewhere");
    }

    /// Closes every stream without a word while the session stays valid, as when the server restarts.
    pub fn close_streams(&self) {
        let mut world = lock(&self.shared);
        for (_, stream) in std::mem::take(&mut world.streams) {
            let _ = stream.send(StreamCommand::Close);
        }
        world.stats.streams_connected = 0;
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

    /// The indices stand still from now on, as they do from 15:30 while options trade until 15:45 (brief ALG-24): the
    /// stream sends no touchline of a spot, only the options'. Or they move again.
    pub fn set_spots_stand_still(&self, still: bool) {
        lock(&self.shared).spots_stand_still = still;
    }

    /// The stream leaves out every touchline of this exchange's options, as when one exchange's prices are lost, or
    /// (with `None`) sends them all again.
    pub fn set_silent_options(&self, exchange: Option<Exchange>) {
        lock(&self.shared).silent_segment = exchange.map(|exchange| exchange.fo().1);
    }

    /// Whether the indices stand still ([`FakeXts::set_spots_stand_still`]).
    pub fn spots_stand_still(&self) -> bool {
        lock(&self.shared).spots_stand_still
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

    /// Interactive: how many of the positions' rows, the first ones, name their contract in a way the app does not know
    /// (rule X2).
    pub fn set_unknown_positions(&self, rows: usize) {
        lock(&self.shared).interactive.unknown_positions = rows;
    }

    /// Interactive: how the margin calculator answers from now on (brief ALG-8 C6).
    pub fn set_margin_answer(&self, answer: MarginAnswer) {
        lock(&self.shared).interactive.margin = answer;
    }

    /// Interactive: the balance's net margin available from now on, such as "50000.00", in place of the book's; `None`
    /// for the book's own (brief ALG-9 C3).
    pub fn set_net_margin_available(&self, rupees: Option<&str>) {
        lock(&self.shared).interactive.net_margin_available = rupees.map(str::to_owned);
    }

    /// Interactive: how the pretend exchange fills the orders placed from now on (brief ALG-9).
    pub fn set_fills(&self, fills: Fills) {
        lock(&self.shared).exchange.fills = fills;
    }

    /// Interactive: whether a cancel takes effect; when it does not, the order stays open after the cancel is answered
    /// (a slow cancel the app never sees confirmed).
    pub fn set_cancels_confirm(&self, confirm: bool) {
        lock(&self.shared).exchange.cancels_confirm = confirm;
    }

    /// Interactive: an order still open when its cancel comes fills in full just before it (the cancel is refused).
    pub fn set_fill_before_cancel(&self, fill: bool) {
        lock(&self.shared).exchange.fill_before_cancel = fill;
    }

    /// Interactive: the order book and trade book show each row twice, the order book's second an older copy.
    pub fn set_repeat_rows(&self, repeat: bool) {
        lock(&self.shared).exchange.repeat_rows = repeat;
    }

    /// Interactive: a position in `client`'s account that the app did not place (a manual trade, another program), in
    /// units: positive bought, negative sold.
    pub fn trade_elsewhere(&self, client: &str, segment: u16, instrument_id: u64, net_units: i64) {
        let mut world = lock(&self.shared);
        if let Some(contract) = world.contract((segment, instrument_id)) {
            world.exchange.trade_elsewhere(client, contract, net_units);
        }
    }

    /// Interactive: a new trading day at a broker whose order and trade numbers start again each day: both books are
    /// empty, the next order gets the number the day before's first one had, and positions are carried over.
    pub fn new_trading_day(&self) {
        orders::new_trading_day(&mut lock(&self.shared));
    }

    /// Interactive: every order the pretend broker took (since the last new trading day), oldest first.
    pub fn placed_orders(&self) -> Vec<PlacedOrder> {
        lock(&self.shared).exchange.orders()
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
