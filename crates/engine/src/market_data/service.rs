//! The Market Data service task: its state, its loop and what it publishes. Logins and the stream are in `session`
//! and `stream`, the day's list in `list`, picks and subscriptions in `subscriptions`, the prices' health and the
//! window that follows spot in `health`, the screens' price views in `views` and Check now in `checks`.

use std::collections::{BTreeSet, HashMap};
use std::ops::ControlFlow;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

use domain::instruments::SpotSource;
use domain::market_data::{SessionEndings, access_ends_soon, down_turns_red_at, next_list_download};
use domain::market_time::CalendarDay;

use super::health::Watch;
use super::plan::{PickPlan, PlanInput, StreamPlan, plan, spot_ref};
use super::queue::Subscriptions;
use super::records::{self, Source};
use super::status::{
    Connection, KeyStoreView, ListView, MarketDataStatus, PickView, PricesHealth, Readiness, RequestsView, SessionView,
    StreamView, SubscriptionsView,
};
use super::views::PickWindow;
use super::words;
use super::{Command, MarketDataDeps, PriceBook, Published};
use crate::brokers::xts::InstrumentRef;
use crate::brokers::xts::quotes::Touchline;
use crate::brokers::xts::rest::{XtsClient, XtsError};
use crate::brokers::xts::socket::{StreamCounts, StreamEnd, StreamEvent};
use crate::events::EngineEvent;
use crate::instruments::daily::{DayList, Downloaded, ListFailure};
use crate::instruments::picks::{self, Pick};
use crate::platform::config::Secret;
use crate::platform::keystore::StoredKeys;
use crate::problem::Problem;

/// The session from a successful login (rule K3).
#[derive(Debug, Clone)]
pub(super) struct Session {
    pub client: XtsClient,
    pub token: Secret,
    pub user_id: String,
    pub logged_in_at: Timestamp,
    pub access_ends: Option<Date>,
}

/// Why a login happens, for the log and the audit entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LoginReason {
    /// The app started with keys stored, on a trading day.
    Start,
    /// 08:25 IST on a trading day.
    Morning,
    /// The last try failed for a reason that may pass.
    Retry,
    /// XTS said the session is no longer valid.
    SessionEnded,
    /// You pressed Connect or Reconnect, or changed the keys.
    Operator,
}

impl LoginReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            LoginReason::Start => "start",
            LoginReason::Morning => "morning",
            LoginReason::Retry => "retry",
            LoginReason::SessionEnded => "session_ended",
            LoginReason::Operator => "operator",
        }
    }
}

/// The running stream task. It ends with why the stream ended and what it received, so stopping it can log both.
#[derive(Debug)]
pub(super) struct StreamTask {
    pub id: u64,
    pub stop: Option<tokio::sync::oneshot::Sender<()>>,
    pub handle: JoinHandle<(StreamEnd, StreamCounts)>,
}

/// The running list download.
#[derive(Debug)]
pub(super) struct ListTask {
    pub id: u64,
    pub since: Timestamp,
    pub handle: JoinHandle<()>,
}

/// The last list download that failed or was refused today.
#[derive(Debug, Clone)]
pub(super) struct ListAttempt {
    pub at: Timestamp,
    pub reason: &'static str,
    pub detail: String,
}

/// What the stream and the background tasks tell the service. A spot refresh names the login it used (`token`).
#[derive(Debug)]
pub(super) enum Notice {
    Stream { stream_id: u64, event: StreamEvent },
    StreamEnded { stream_id: u64, end: StreamEnd, counts: StreamCounts },
    ListDone { task_id: u64, trading_day: Date, trace_id: Uuid, result: Box<Result<Downloaded, ListFailure>> },
    SpotsRefreshed { token: Secret, result: Result<Vec<Touchline>, XtsError> },
}

pub(super) struct Service {
    pub deps: MarketDataDeps,
    pub prices: Arc<PriceBook>,
    commands: mpsc::Receiver<Command>,
    pub notices_tx: mpsc::UnboundedSender<Notice>,
    notices: mpsc::UnboundedReceiver<Notice>,
    published: watch::Sender<Published>,
    /// The published status's revision.
    revision: u64,
    /// The market day (IST) the state below belongs to.
    pub day: Date,

    // Set-up and connection (rules K2-K4).
    pub source: Option<Source>,
    pub keys: Option<StoredKeys>,
    pub key_store_problem: Option<String>,
    pub connection: Connection,
    pub session: Option<Session>,
    pub endings: SessionEndings,
    /// Failed logins in a row, for the wait before the next try.
    pub login_failures: u32,
    /// The next login: the morning login (rule K4) or the next try after a failure.
    pub next_login: Option<(Timestamp, LoginReason)>,
    pub header_spots: Vec<SpotSource>,

    // The stream (rules K5 and K6).
    pub stream: Option<StreamTask>,
    pub stream_view: StreamView,
    pub stream_joined: bool,
    pub next_reconnect_at: Option<Timestamp>,
    pub next_stream_id: u64,

    // The day's list (rules L1-L9).
    pub list: Option<Arc<DayList>>,
    pub list_task: Option<ListTask>,
    pub list_failure: Option<ListAttempt>,
    pub list_tries: u32,
    pub last_list_day: Option<Date>,
    pub next_task_id: u64,

    // Picks and subscriptions (rules I1-I3, P4 and P5).
    pub picks: Vec<Pick>,
    pub subscriptions: Subscriptions,
    pub limit: Option<u32>,
    /// The contracts the strategy runs hold or are trading: they always stream (brief ALG-8 J2, PICK 36).
    pub held: BTreeSet<InstrumentRef>,
    /// Strategy runs that are not stopped, each with room for its held contracts at the busiest (PICK 36).
    pub runs: u32,
    pub plan: StreamPlan,
    pub last_spot_refresh: Option<Timestamp>,
    pub spot_refresh_running: bool,

    // Health (rules P3, P4, P7, C5, C6, H1 and H2).
    /// Since when no price stream has been connected; `None` while one is.
    pub down_since: Option<Timestamp>,
    /// Where each picked instrument's window was placed: its spot's price then, by spot (rule P4).
    pub anchors: HashMap<InstrumentRef, Decimal>,
    pub health: Watch,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service").field("connection", &self.connection).finish_non_exhaustive()
    }
}

impl Service {
    pub fn new(
        deps: MarketDataDeps,
        prices: Arc<PriceBook>,
        commands: mpsc::Receiver<Command>,
    ) -> (Self, watch::Receiver<Published>) {
        let (notices_tx, notices) = mpsc::unbounded_channel();
        let now = deps.clock.now();
        let day = deps.calendar.trading.moment(now).date;
        let key_store = KeyStoreView { kind: deps.keys.kind(), problem: None };
        let status = MarketDataStatus {
            provider: None,
            server: None,
            key_store,
            keys_stored: false,
            connection: Connection::NotSetUp,
            session: None,
            stream: StreamView::Off,
            list: ListView::Waiting { from: None, last_list_day: None },
            subscriptions: SubscriptionsView::default(),
            requests: None,
            picks: Vec::new(),
            next_login_at: None,
            prices: PricesHealth::NotStreaming,
            down_turns_red_at: None,
            light: words::light_not_set_up(),
            revision: 0,
        };
        let initial = Published {
            status,
            list: None,
            header_spots: Arc::new(Vec::new()),
            pick_streams: Arc::new(Vec::new()),
            pick_windows: Arc::new(Vec::new()),
            runs: 0,
        };
        let (published, receiver) = watch::channel(initial);
        let service = Self {
            deps,
            prices,
            commands,
            notices_tx,
            notices,
            published,
            revision: 0,
            day,
            source: None,
            keys: None,
            key_store_problem: None,
            connection: Connection::NotSetUp,
            session: None,
            endings: SessionEndings::default(),
            login_failures: 0,
            next_login: None,
            header_spots: Vec::new(),
            stream: None,
            stream_view: StreamView::Off,
            stream_joined: false,
            next_reconnect_at: None,
            next_stream_id: 0,
            list: None,
            list_task: None,
            list_failure: None,
            list_tries: 0,
            last_list_day: None,
            next_task_id: 0,
            picks: Vec::new(),
            subscriptions: Subscriptions::default(),
            limit: None,
            held: BTreeSet::new(),
            runs: 0,
            plan: StreamPlan::default(),
            last_spot_refresh: None,
            spot_refresh_running: false,
            down_since: Some(now),
            anchors: HashMap::new(),
            health: Watch::default(),
        };
        (service, receiver)
    }

    pub async fn run(mut self) {
        self.load().await;
        self.check_health().await;
        self.publish();
        loop {
            let wake_at = self.next_wake();
            let clock = Arc::clone(&self.deps.clock);
            tokio::select! {
                command = self.commands.recv() => {
                    let Some(command) = command else { break };
                    if self.handle_command(command).await.is_break() {
                        break;
                    }
                }
                Some(notice) = self.notices.recv() => self.handle_notice(notice).await,
                () = clock.sleep_until(wake_at) => self.on_timer().await,
            }
            self.check_health().await;
            self.publish();
        }
        tracing::info!(event = "market_data.stopped", "Market Data stopped");
    }

    pub fn now(&self) -> Timestamp {
        self.deps.clock.now()
    }

    /// Reads what is saved and decides what to do first (rule K4: log in at start-up on a trading day if keys are
    /// stored; rule L3: read back today's list).
    async fn load(&mut self) {
        let trace_id = Uuid::new_v4();
        match records::load_source(&self.deps.pool).await {
            Ok(source) => self.source = source,
            Err(e) => {
                tracing::error!(event = "market_data.load_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the Market Data settings");
            }
        }
        match self.deps.keys.load(records::Provider::Xts.as_str()).await {
            Ok(keys) => self.keys = keys,
            Err(e) => {
                tracing::warn!(event = "market_data.key_store_unavailable", error = %e, "The key store cannot be used");
                self.key_store_problem = Some(e.to_string());
            }
        }
        match picks::load_picks(&self.deps.pool).await {
            Ok(picks) => self.picks = picks,
            Err(e) => {
                tracing::error!(event = "instrument.load_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the picked instruments");
            }
        }
        self.read_back_list(trace_id).await;
        self.connection = self.idle_connection();
        if self.is_set_up() {
            let now = self.now();
            if self.deps.calendar.trading.moment(now).is_trading_day {
                self.next_login = Some((now, LoginReason::Start));
            } else {
                self.schedule_morning_login();
            }
        }
        self.replan();
    }

    /// Set up: server saved and keys stored.
    pub fn is_set_up(&self) -> bool {
        self.source.is_some() && self.keys.is_some()
    }

    /// The connection state while not logged in and nothing is going on.
    pub fn idle_connection(&self) -> Connection {
        if let Some(problem) = &self.key_store_problem {
            return Connection::NoKeyStore { problem: problem.clone() };
        }
        if !self.is_set_up() {
            return Connection::NotSetUp;
        }
        let next_login_at = domain::market_data::next_morning_login(self.now(), &self.deps.calendar.trading);
        Connection::Waiting { next_login_at }
    }

    async fn handle_command(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            Command::SetUp { request, trace_id, reply } => {
                let result = self.set_up(request, trace_id).await;
                self.answer(reply, result);
            }
            Command::Connect { trace_id, reply } => {
                let result = self.connect(trace_id).await;
                self.answer(reply, result);
            }
            Command::Disconnect { trace_id, reply } => {
                let result = self.disconnect(trace_id).await;
                self.answer(reply, result);
            }
            Command::Reconnect { trace_id, reply } => {
                let result = self.reconnect(trace_id).await;
                self.answer(reply, result);
            }
            Command::RetryNow { trace_id, reply } => {
                let result = self.retry_now(trace_id).await;
                self.answer(reply, result);
            }
            Command::Pick { key, trace_id, reply } => {
                let result = self.pick(key, trace_id).await;
                self.answer(reply, result);
            }
            Command::Unpick { key, trace_id, reply } => {
                let result = self.unpick(key, trace_id).await;
                self.answer(reply, result);
            }
            Command::RefreshSpots => self.refresh_spots(),
            Command::Runs { held, runs } => {
                if held != self.held || runs != self.runs {
                    self.held = held;
                    self.runs = runs;
                    self.sync(Uuid::new_v4()).await;
                    self.publish();
                }
            }
            Command::Check { trace_id, reply } => {
                let report = self.run_checks(trace_id).await;
                let _ = reply.send(report);
            }
            Command::Stop { reply } => {
                self.shut_down().await;
                self.publish();
                let _ = reply.send(());
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    /// Publishes first, so the caller reads the state its command made.
    fn answer(&mut self, reply: super::Reply, result: Result<(), Problem>) {
        self.publish();
        let _ = reply.send(result);
    }

    async fn handle_notice(&mut self, notice: Notice) {
        match notice {
            Notice::Stream { stream_id, event } => self.on_stream_event(stream_id, event).await,
            Notice::StreamEnded { stream_id, end, counts } => self.on_stream_ended(stream_id, end, counts).await,
            Notice::ListDone { task_id, trading_day, trace_id, result } => {
                self.on_list_done(task_id, trading_day, trace_id, *result).await;
            }
            Notice::SpotsRefreshed { token, result } => self.on_spots_refreshed(&token, result).await,
        }
    }

    /// The earliest moment something is due: a login, a reconnect, the next subscription request, the list download, the
    /// next health check or calendar reminder, or the next market day.
    fn next_wake(&self) -> Timestamp {
        let now = self.now();
        let next_day =
            domain::market_time::ist_timestamp(self.day.tomorrow().unwrap_or(self.day), jiff::civil::Time::midnight());
        [
            self.next_login.map(|(at, _)| at),
            self.next_reconnect_at,
            self.next_request_at(),
            self.list_due_at(now),
            self.health.next_check_at,
            self.health.next_reminder_at,
            Some(next_day),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(next_day)
    }

    async fn on_timer(&mut self) {
        let now = self.now();
        self.roll_day(now).await;
        if let Some((at, reason)) = self.next_login
            && at <= now
        {
            self.next_login = None;
            self.timed_login(reason).await;
        }
        if self.next_reconnect_at.is_some_and(|at| at <= now) {
            self.next_reconnect_at = None;
            self.start_stream();
        }
        if self.list_due_at(now).is_some_and(|at| at <= now) {
            self.start_list_download(Uuid::new_v4());
        }
        if self.next_request_at().is_some_and(|at| at <= self.now()) {
            self.sync(Uuid::new_v4()).await;
        }
    }

    /// When the list download is due, if one is: on a trading day without its list, logged in, none running (rule
    /// L3).
    pub fn list_due_at(&self, now: Timestamp) -> Option<Timestamp> {
        if self.session.is_none() || self.list_task.is_some() {
            return None;
        }
        let moment = self.deps.calendar.trading.moment(now);
        if !moment.is_trading_day || self.has_todays_list() {
            return None;
        }
        Some(next_list_download(
            now,
            &self.deps.calendar.trading,
            self.list.as_ref().map(|list| list.trading_day),
            self.list_failure.as_ref().map(|failure| failure.at),
        ))
    }

    pub fn has_todays_list(&self) -> bool {
        self.list.as_ref().is_some_and(|list| list.trading_day == self.day)
    }

    /// A new market day (midnight IST): yesterday's list is no longer today's (rule L3: one list per trading day), and
    /// the calendar's warnings are logged again (rule C5).
    async fn roll_day(&mut self, now: Timestamp) {
        let today = self.deps.calendar.trading.moment(now).date;
        if today == self.day {
            return;
        }
        tracing::info!(event = "market_data.new_day", day = %today, "A new market day");
        self.deps.calendar.log_warnings(today);
        self.day = today;
        if let Some(list) = self.list.take_if(|list| list.trading_day != today) {
            self.last_list_day = Some(list.trading_day);
        }
        self.list_failure = None;
        self.list_tries = 0;
        if let Some(task) = self.list_task.take() {
            task.handle.abort();
        }
        self.anchors.clear();
        self.sync(Uuid::new_v4()).await;
        self.deps.bus.publish(EngineEvent::Instruments);
    }

    /// Recomputes the stream plan from the state now, without subscribing. Each picked instrument's window stays
    /// where it was placed until it has to follow spot (rule P4); a window placed for the first time is placed at the
    /// spot price now, and remembered.
    pub fn replan(&mut self) {
        let list = self.list.clone().filter(|list| list.trading_day == self.day);
        let mut placed_at: HashMap<InstrumentRef, Decimal> = HashMap::new();
        if let Some(list) = &list {
            for pick in &self.picks {
                let Some(spot) = list.list.get(&pick.key).and_then(|instrument| instrument.spot.as_ref()) else {
                    continue;
                };
                let spot = spot_ref(spot);
                let price = self.anchors.get(&spot).copied().or_else(|| self.prices.get(&spot).map(|t| t.last_price));
                if let Some(price) = price {
                    placed_at.insert(spot, price);
                }
            }
        }
        let spot_price = |spot: &SpotSource| placed_at.get(&spot_ref(spot)).copied();
        self.plan = plan(&PlanInput {
            list: list.as_deref(),
            today: self.day,
            calendar: &self.deps.calendar.trading,
            picks: &self.picks,
            header_spots: &self.header_spots,
            spot_price: &spot_price,
            limit: self.limit,
            held: &self.held,
            runs: self.runs,
        });
        self.subscriptions.apply_to(&mut self.plan);
        self.anchors = placed_at;
    }

    /// Writes a line of the connection log and sends it to the screens. A database problem is logged, not raised:
    /// the log is a view, the app log keeps everything.
    pub async fn log(&self, event: &str, detail: &str, trace_id: Uuid) {
        match records::append_log(&self.deps.pool, self.now(), event, detail, trace_id).await {
            Ok(row) => self.deps.bus.publish(EngineEvent::MarketDataLog { row }),
            Err(e) => {
                tracing::warn!(event = "market_data.log_failed", trace_id = %trace_id.simple(), error = %e, "Could not write the connection log");
            }
        }
    }

    /// An in-app alert (rules K4, K7, L7 and L8).
    pub fn alert(&self, level: words::AlertLevel, title: String, text: String) {
        self.deps.bus.publish(EngineEvent::Notice { level: level.as_str(), title, text, at: self.now(), link: None });
    }

    pub fn publish(&mut self) {
        let mut status = self.status();
        let list = self.list.clone().filter(|list| list.trading_day == self.day);
        // status() carries the published revision, so an unchanged status compares equal
        let changed = self.published.borrow().status != status;
        if changed {
            self.revision += 1;
            status.revision = self.revision;
        }
        self.published.send_replace(Published {
            status: status.clone(),
            list,
            header_spots: Arc::new(self.header_spots.clone()),
            pick_streams: Arc::new(self.plan.streams()),
            pick_windows: Arc::new(self.pick_windows()),
            runs: self.runs,
        });
        if changed {
            self.deps.bus.publish(EngineEvent::MarketData { status: Box::new(status) });
        }
    }

    pub fn status(&self) -> MarketDataStatus {
        let now = self.now();
        let moment = self.deps.calendar.trading.moment(now);
        let session = self.session.as_ref().map(|session| SessionView {
            logged_in_at: session.logged_in_at,
            valid_until: words::session_ends(session.logged_in_at),
            access_ends: session.access_ends,
            access_ends_soon: session.access_ends.is_some_and(|ends| access_ends_soon(self.day, ends)),
        });
        let picks = self.pick_views();
        let subscriptions = SubscriptionsView {
            in_use: u32::try_from(self.subscriptions.in_use()).unwrap_or(u32::MAX),
            today: self.plan.today,
            busiest: self.plan.busiest,
            limit: self.limit,
        };
        let list = self.list_view(now);
        let prices = self.prices_health(&moment);
        let down_since = self.down_since.filter(|_| self.is_set_up());
        let light = words::light(&words::LightInput {
            connection: &self.connection,
            stream: &self.stream_view,
            list: &list,
            picks: &picks,
            subscriptions: &subscriptions,
            prices: &prices,
            moment,
            day_unknown: self.deps.calendar.trading.day(self.day) == CalendarDay::Unknown,
            down_since,
        });
        MarketDataStatus {
            provider: self.source.as_ref().map(|source| source.provider),
            server: self.source.as_ref().map(|source| source.server.to_string()),
            key_store: KeyStoreView { kind: self.deps.keys.kind(), problem: self.key_store_problem.clone() },
            keys_stored: self.keys.is_some(),
            connection: self.connection.clone(),
            session,
            stream: self.stream_view.clone(),
            list,
            subscriptions,
            requests: self.requests_view(),
            picks,
            next_login_at: self.next_login.map(|(at, _)| at),
            prices,
            down_turns_red_at: down_since.and_then(|since| down_turns_red_at(&moment, since)),
            light,
            revision: self.revision,
        }
    }

    /// The subscription requests that wait for their turn, while the stream is connected (rule P5).
    fn requests_view(&self) -> Option<RequestsView> {
        let next_at = self.next_request_at()?;
        Some(RequestsView::new(next_at, self.subscriptions.problem().cloned()))
    }

    /// Whether some of a pick's prices are still being subscribed on the connected stream (rule P5).
    fn is_subscribing(&self, planned: &PickPlan) -> bool {
        self.session.is_some() && self.stream_joined && !self.subscriptions.streams_all(&planned.refs)
    }

    /// Each picked instrument's spot and where its window was placed, for the price views and the strike choice.
    fn pick_windows(&self) -> Vec<PickWindow> {
        let list = self.todays_list();
        self.picks
            .iter()
            .map(|pick| {
                let instrument = list.and_then(|list| list.list.get(&pick.key));
                let spot = instrument.and_then(|instrument| instrument.spot.clone());
                let planned = self.plan.pick(&pick.key);
                let planned = planned.filter(|planned| planned.readiness.is_ready() && planned.refs.len() > 1);
                let is_complete = planned.is_some_and(|planned| self.subscriptions.streams_all(&planned.refs));
                let is_shown = is_complete || (planned.is_some() && self.session.is_none());
                let placed_at =
                    spot.as_ref().filter(|_| is_shown).and_then(|spot| self.anchors.get(&spot_ref(spot)).copied());
                PickWindow {
                    key: pick.key.clone(),
                    kind: instrument.map(|instrument| instrument.kind),
                    spot,
                    placed_at,
                    is_complete,
                }
            })
            .collect()
    }

    /// Each pick as the screens show it (rule I3): ready only while its spot and window stream.
    fn pick_views(&self) -> Vec<PickView> {
        self.picks
            .iter()
            .map(|pick| {
                let planned = self.plan.pick(&pick.key);
                let refs = planned.map_or(&[][..], |planned| planned.refs.as_slice());
                let streaming = refs.iter().filter(|instrument| self.subscriptions.streams(instrument)).count();
                let readiness = match planned {
                    None => Readiness::Waiting { reason: "being set up".to_owned() },
                    Some(planned) if planned.readiness.is_ready() => self.ready_unless_not_streaming(planned),
                    Some(planned) => planned.readiness.clone(),
                };
                PickView {
                    exchange: pick.key.exchange.as_str(),
                    name: pick.key.name.clone(),
                    picked_at: pick.picked_at,
                    readiness,
                    need: planned.and_then(|planned| planned.stream.as_ref()).map(|stream| stream.need.into()),
                    streaming: u32::try_from(streaming).unwrap_or(u32::MAX),
                }
            })
            .collect()
    }

    fn ready_unless_not_streaming(&self, planned: &PickPlan) -> Readiness {
        if self.session.is_none() {
            return Readiness::Waiting { reason: "Market Data is not connected".to_owned() };
        }
        if !self.stream_joined {
            return Readiness::Waiting { reason: "the price stream is not connected".to_owned() };
        }
        if self.is_subscribing(planned) {
            let (sent, all) = self.subscriptions.progress(&planned.key, &self.plan);
            return Readiness::Subscribing { reason: words::subscribing(sent, all) };
        }
        Readiness::Ready
    }

    fn list_view(&self, now: Timestamp) -> ListView {
        let moment = self.deps.calendar.trading.moment(now);
        let last_list_day = self.last_list_day.or(self.list.as_ref().map(|list| list.trading_day));
        if let Some(list) = self.list.as_ref().filter(|list| list.trading_day == self.day) {
            return words::list_in_use(list);
        }
        if let Some(task) = &self.list_task {
            return ListView::Downloading { since: task.since, tries: self.list_tries };
        }
        if !moment.is_trading_day {
            return ListView::NotNeeded { last_list_day };
        }
        if let Some(failure) = &self.list_failure {
            return ListView::Failing {
                tries: self.list_tries,
                last_at: failure.at,
                reason: failure.reason.to_owned(),
                detail: failure.detail.clone(),
                next_try_at: self.list_due_at(now),
                last_list_day,
            };
        }
        ListView::Waiting { from: self.list_due_at(now), last_list_day }
    }

    /// The morning login on the next trading day (rule K4).
    pub fn schedule_morning_login(&mut self) {
        let at = domain::market_data::next_morning_login(self.now(), &self.deps.calendar.trading);
        self.next_login = Some((at, LoginReason::Morning));
    }

    /// Stops the stream and logs out (standard 9.8).
    async fn shut_down(&mut self) {
        if let Some(task) = self.list_task.take() {
            task.handle.abort();
        }
        self.end_session(true, Uuid::new_v4()).await;
        self.next_login = None;
        self.connection = self.idle_connection();
    }
}
