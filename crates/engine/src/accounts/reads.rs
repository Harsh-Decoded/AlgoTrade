//! The account at the broker (brief ALG-6 part 6b, rules B6, C1-C3; PICK 9 and 10): its margin, order book and net
//! positions, read-only.
//!
//! The margin is read at login, with every session check (rule B6: the same call), every 15 s while the Interactive
//! API screen shows the account, and on "Check margin". The order book and positions are read every 10 s while the
//! screen shows the account, and on "Try now". Each read runs as its own task, so a slow broker never holds up the
//! service. At most one read of each kind runs per account, and two of a kind never start within 2 s of each other:
//! well inside XTS's one call a second for each. A failed read keeps the last values, marked with their time, and is
//! tried again after 15 s, 30 s, then every minute; "too many requests" waits at least 30 s. A read that finds the
//! session refused ends it (rule B6). No order call exists here (rule E1).

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use tokio::sync::oneshot;
use tokio::task::{Id, JoinSet};
use uuid::Uuid;

use domain::accounts::{BOOK_READ_EVERY, MARGIN_READ_EVERY};

use super::records;
use super::service::Service;
use super::words;
use crate::brokers::xts::book::{BrokerOrder, BrokerPosition, Unread};
use crate::brokers::xts::interactive::{ApiSession, Balance, CHECK_TIMEOUT, InteractiveClient};
use crate::brokers::xts::rest::XtsError;
use crate::events::EngineEvent;

/// Rules C2 and C3: the screen asks for an account's view every few seconds while it shows it; each ask keeps the
/// account's reads going for this long.
pub(super) const WATCH_LEASE: SignedDuration = SignedDuration::from_secs(15);
/// Two reads of one kind never start closer together than this (XTS allows one call a second for each kind).
pub(super) const MIN_SPACING: SignedDuration = SignedDuration::from_secs(2);
/// The waits before trying a failed read again: after the first failure, the second, then every later one.
const RETRY_WAITS: [SignedDuration; 3] =
    [SignedDuration::from_secs(15), SignedDuration::from_secs(30), SignedDuration::from_secs(60)];
/// The shortest wait after a "too many requests" answer.
const TOO_MANY_REQUESTS_WAIT: SignedDuration = SignedDuration::from_secs(30);
/// The client's time limit for each read.
const READ_TIME_LIMIT: SignedDuration = SignedDuration::from_secs(CHECK_TIMEOUT.as_secs() as i64);

/// What is read from the broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadKind {
    Margin,
    Orders,
    Positions,
}

impl ReadKind {
    pub const ALL: [ReadKind; 3] = [ReadKind::Margin, ReadKind::Orders, ReadKind::Positions];

    pub const fn as_str(self) -> &'static str {
        match self {
            ReadKind::Margin => "margin",
            ReadKind::Orders => "orders",
            ReadKind::Positions => "positions",
        }
    }

    /// How often the screen reads it (PICK 9 and 10).
    pub const fn every(self) -> SignedDuration {
        match self {
            ReadKind::Margin => MARGIN_READ_EVERY,
            ReadKind::Orders | ReadKind::Positions => BOOK_READ_EVERY,
        }
    }

    const fn index(self) -> usize {
        match self {
            ReadKind::Margin => 0,
            ReadKind::Orders => 1,
            ReadKind::Positions => 2,
        }
    }
}

/// A value read from the broker, and when its answer came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    pub at: Timestamp,
    pub value: T,
}

/// The latest session check (rule B6), or the start-up and minute ticks that found no session to check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastCheck {
    pub at: Timestamp,
    #[serde(flatten)]
    pub result: CheckResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CheckResult {
    /// The broker accepted the session.
    Valid,
    /// No session to check: the account needs today's login (or a day without trading needs none).
    NoSession,
    /// The broker refused the session (rule B6).
    Ended { reason: String },
    /// No answer, or an error that may pass: the session is kept and checked again a minute later.
    Failed { reason: String },
}

/// A read that failed for a reason that may pass. The last values stay on screen, marked with their time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFailure {
    pub at: Timestamp,
    /// In words, such as "the broker did not answer within 10 s".
    pub reason: String,
    /// Failures in a row.
    pub attempts: u32,
    pub next_try_at: Timestamp,
}

/// One kind of read of an account's session.
#[derive(Debug, Default)]
pub(super) struct Slot {
    pub started_at: Option<Timestamp>,
    pub running: bool,
    /// The session check found this margin read running, so its result counts as the check (rule B6).
    pub counts_as_check: bool,
    pub failure: Option<ReadFailure>,
    /// "Check margin" and "Try now" wait for the read under way.
    waiters: Vec<oneshot::Sender<()>>,
}

impl Slot {
    /// When the screen's next read of this kind is due: at once the first time, then `every` after the last start, or
    /// at the retry time after a failure; never within 2 s of the last start. `None` while one runs.
    pub fn due_at(&self, every: SignedDuration, now: Timestamp) -> Option<Timestamp> {
        if self.running {
            return None;
        }
        let due = match (&self.failure, self.started_at) {
            (Some(failure), _) => failure.next_try_at,
            (None, Some(started)) => started.checked_add(every).unwrap_or(now),
            (None, None) => now,
        };
        let spaced = self.started_at.and_then(|started| started.checked_add(MIN_SPACING).ok());
        Some(spaced.map_or(due, |spaced| due.max(spaced)))
    }

    /// Whether a read of this kind runs and started within the client's time limit before `now`, so its answer still
    /// tells how the session stands now. (A read never runs longer, unless the clock jumped.)
    pub fn runs_now(&self, now: Timestamp) -> bool {
        self.running
            && self
                .started_at
                .and_then(|started| started.checked_add(READ_TIME_LIMIT).ok())
                .is_some_and(|until| now <= until)
    }

    /// Whether a read of this kind started less than 2 s before `now`.
    pub fn started_recently(&self, now: Timestamp) -> bool {
        self.started_at.and_then(|started| started.checked_add(MIN_SPACING).ok()).is_some_and(|spaced| now < spaced)
    }

    fn wake_waiters(&mut self) {
        for waiter in self.waiters.drain(..) {
            let _ = waiter.send(());
        }
    }
}

/// What the service knows of an account's reads.
#[derive(Debug, Default)]
pub(super) struct Reads {
    /// The Interactive API screen shows the account until then (rules C2 and C3: reads while the screen is open).
    pub watched_until: Option<Timestamp>,
    slots: [Slot; 3],
    /// This session's latest values.
    pub margin: Option<Read<Balance>>,
    pub orders: Option<Read<Vec<BrokerOrder>>>,
    pub positions: Option<Read<Vec<BrokerPosition>>>,
    /// The latest margin read of any session, kept in the database across restarts. Shown while logged out; no check
    /// uses it.
    pub last_margin: Option<Read<Balance>>,
    pub last_check: Option<LastCheck>,
    /// The order book's rows that could not be read at the last read: logged when they change.
    unread_orders: Unread,
    /// The read failure last written to the session log, so a long outage writes one line.
    logged_failure: Option<String>,
}

impl Reads {
    pub fn slot(&self, kind: ReadKind) -> &Slot {
        &self.slots[kind.index()]
    }

    pub fn slot_mut(&mut self, kind: ReadKind) -> &mut Slot {
        &mut self.slots[kind.index()]
    }

    pub fn watched(&self, now: Timestamp) -> bool {
        self.watched_until.is_some_and(|until| now < until)
    }

    /// The kinds being read now.
    pub fn running(&self) -> Vec<ReadKind> {
        ReadKind::ALL.into_iter().filter(|kind| self.slot(*kind).running).collect()
    }

    /// The latest failed read of each kind whose last read failed.
    pub fn failures(&self) -> Vec<(ReadKind, &ReadFailure)> {
        ReadKind::ALL.into_iter().filter_map(|kind| self.slot(kind).failure.as_ref().map(|f| (kind, f))).collect()
    }

    /// The session ended: its reads are dropped (anyone waiting is answered; a read still running is dropped when it
    /// ends). The last margin of any session and the last check stay: the logged-out screen shows them.
    pub fn end_session(&mut self) {
        for slot in &mut self.slots {
            slot.wake_waiters();
            *slot = Slot::default();
        }
        self.margin = None;
        self.orders = None;
        self.positions = None;
        self.unread_orders = Unread::default();
        self.logged_failure = None;
    }

    /// A new session began: the old one's reads go as when it ends, and so does its last check, which says nothing
    /// of the new session (rule B6: the new one is checked from the next minute). The last margin stays until the new
    /// session's first read.
    pub fn begin_session(&mut self) {
        self.end_session();
        self.last_check = None;
    }
}

/// The wait before trying a failed read again (standard 9.5: growing waits): 15 s, 30 s, then every minute; at least
/// 30 s after "too many requests".
pub(super) fn retry_wait(attempts: u32, error: &XtsError) -> SignedDuration {
    let index = usize::try_from(attempts.saturating_sub(1)).unwrap_or(usize::MAX).min(RETRY_WAITS.len() - 1);
    let wait = RETRY_WAITS[index];
    if *error == XtsError::TooManyRequests { wait.max(TOO_MANY_REQUESTS_WAIT) } else { wait }
}

/// What a read task gives back: the value (the order book with its rows that could not be read), or why it failed.
#[derive(Debug)]
pub(super) enum ReadResult {
    Margin(Result<Balance, XtsError>),
    Orders(Result<(Vec<BrokerOrder>, Unread), XtsError>),
    Positions(Result<Vec<BrokerPosition>, XtsError>),
}

/// Which read a task is.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReadOf {
    pub account_id: Uuid,
    pub session_id: Uuid,
    pub kind: ReadKind,
}

/// The read tasks under way, each with a time limit (the client's 10 s). Dropping them stops them (standard 5.25).
#[derive(Debug, Default)]
pub(super) struct ReadTasks {
    set: JoinSet<ReadResult>,
    running: HashMap<Id, ReadOf>,
}

impl ReadTasks {
    fn spawn(&mut self, of: ReadOf, client: InteractiveClient, api: ApiSession) {
        let handle = self.set.spawn(async move {
            match of.kind {
                ReadKind::Margin => ReadResult::Margin(client.balance(&api).await),
                ReadKind::Orders => ReadResult::Orders(client.order_book(&api).await),
                ReadKind::Positions => ReadResult::Positions(client.positions(&api).await),
            }
        });
        self.running.insert(handle.id(), of);
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    /// The next read that ended. A task that stopped without an answer (a panic) ends as a failed read, so its kind is
    /// read again.
    pub async fn next(&mut self) -> Option<(ReadOf, ReadResult)> {
        loop {
            let (id, result) = match self.set.join_next_with_id().await? {
                Ok((id, result)) => (id, Some(result)),
                Err(e) => (e.id(), None),
            };
            let Some(of) = self.running.remove(&id) else { continue };
            let result = result.unwrap_or_else(|| {
                let error = XtsError::BadAnswer("the read stopped without an answer".to_owned());
                match of.kind {
                    ReadKind::Margin => ReadResult::Margin(Err(error)),
                    ReadKind::Orders => ReadResult::Orders(Err(error)),
                    ReadKind::Positions => ReadResult::Positions(Err(error)),
                }
            });
            return Some((of, result));
        }
    }
}

impl Service {
    /// Rules C2 and C3: the screen shows the account now, so its reads go on for 15 s more.
    pub fn watch(&mut self, account_id: Uuid) {
        let until = self.now().checked_add(WATCH_LEASE).ok();
        if let Some(index) = self.index_of(account_id) {
            self.accounts[index].reads.watched_until = until;
        }
    }

    /// When the screen's next read of `kind` is due for the account; `None` when the screen does not show it, it has
    /// no session, or the read runs.
    fn read_due_at(&self, index: usize, kind: ReadKind, now: Timestamp) -> Option<Timestamp> {
        let account = &self.accounts[index];
        if account.session.is_none() || !account.reads.watched(now) {
            return None;
        }
        account.reads.slot(kind).due_at(kind.every(), now)
    }

    /// The earliest screen read due, for the service's timer.
    pub fn next_read_at(&self) -> Option<Timestamp> {
        let now = self.now();
        (0..self.accounts.len())
            .flat_map(|index| ReadKind::ALL.map(|kind| self.read_due_at(index, kind, now)))
            .flatten()
            .min()
    }

    /// Starts the reads that are due: the screen's reads of the accounts it shows, and their retries.
    pub async fn start_due_reads(&mut self) {
        let now = self.now();
        for index in 0..self.accounts.len() {
            for kind in ReadKind::ALL {
                if self.read_due_at(index, kind, now).is_some_and(|due| due <= now) {
                    self.start_read(index, kind).await;
                }
            }
        }
    }

    /// Starts one read of the account's session, unless one of that kind runs or started less than 2 s ago. Gives
    /// whether one runs now.
    pub async fn start_read(&mut self, index: usize, kind: ReadKind) -> bool {
        let now = self.now();
        let account = &self.accounts[index];
        let Some((session_id, api)) = account.session.as_ref().map(|session| (session.session_id, session.api.clone()))
        else {
            return false;
        };
        let slot = account.reads.slot(kind);
        if slot.running {
            return true;
        }
        if slot.started_recently(now) {
            return false;
        }
        let client = match self.client_for(index) {
            Ok(client) => client,
            Err(reason) => {
                let error = XtsError::Unreachable(reason);
                self.read_failed(index, kind, &error, Uuid::new_v4()).await;
                return false;
            }
        };
        let account_id = self.accounts[index].id();
        let slot = self.accounts[index].reads.slot_mut(kind);
        slot.running = true;
        slot.started_at = Some(now);
        self.read_tasks.spawn(ReadOf { account_id, session_id, kind }, client, api);
        true
    }

    /// "Check margin" (rule C2) or "Try now" (rules C2 and C3): reads `kinds` now, each unless one runs or started less
    /// than 2 s ago, and gives what to wait for: the end of each read that runs.
    pub async fn read_now(&mut self, index: usize, kinds: &[ReadKind]) -> Vec<oneshot::Receiver<()>> {
        let mut ends = Vec::new();
        for kind in kinds {
            if self.start_read(index, *kind).await {
                let (waiter, end) = oneshot::channel();
                self.accounts[index].reads.slot_mut(*kind).waiters.push(waiter);
                ends.push(end);
            }
        }
        ends
    }

    /// A read ended (rules B6, C2 and C3). A read of an earlier session is dropped.
    pub async fn read_ended(&mut self, of: ReadOf, result: ReadResult) {
        let Some(index) = self.index_of(of.account_id) else { return };
        let current = self.accounts[index].session.as_ref().is_some_and(|session| session.session_id == of.session_id);
        if !current {
            tracing::debug!(event = "broker.read_dropped", account_id = %of.account_id, kind = of.kind.as_str(), "A read of an earlier session ended; it is dropped");
            return;
        }
        let now = self.now();
        let trace_id = Uuid::new_v4();
        let slot = self.accounts[index].reads.slot_mut(of.kind);
        slot.running = false;
        let counts_as_check = std::mem::take(&mut slot.counts_as_check);
        let outcome = match result {
            ReadResult::Margin(Ok(balance)) => {
                self.keep_margin(index, balance, now).await;
                Ok(())
            }
            ReadResult::Orders(Ok((orders, unread))) => {
                self.note_unread_orders(index, unread, trace_id);
                self.accounts[index].reads.orders = Some(Read { at: now, value: orders });
                Ok(())
            }
            ReadResult::Positions(Ok(positions)) => {
                self.accounts[index].reads.positions = Some(Read { at: now, value: positions });
                Ok(())
            }
            ReadResult::Margin(Err(e)) | ReadResult::Orders(Err(e)) | ReadResult::Positions(Err(e)) => Err(e),
        };
        match outcome {
            Ok(()) => {
                if counts_as_check {
                    self.check_passed(index, now);
                }
                self.read_worked(index, of.kind, now);
            }
            Err(XtsError::SessionEnded { code, description }) => {
                // ends the session's reads too, waking anyone waiting
                self.end_by_broker(index, words::session_refused(&code, &description), trace_id).await;
                return;
            }
            Err(error) => {
                if counts_as_check {
                    self.note_check_failed(index, error.to_string(), trace_id).await;
                }
                self.read_failed(index, of.kind, &error, trace_id).await;
            }
        }
        self.accounts[index].reads.slot_mut(of.kind).wake_waiters();
    }

    /// Rule C2: a margin read (a screen read, "Check margin", a session check or the read after a login) is this
    /// session's margin and the account's last margin, kept in the database so it shows after a restart.
    pub async fn keep_margin(&mut self, index: usize, balance: Balance, at: Timestamp) {
        let read = Read { at, value: balance };
        let account_id = self.accounts[index].id();
        if let Err(e) = records::save_margin(&self.deps.pool, account_id, &read).await {
            tracing::warn!(event = "broker.margin_not_saved", account_id = %account_id, error = %e, "Could not keep the margin read in the database");
        }
        let reads = &mut self.accounts[index].reads;
        reads.margin = Some(read.clone());
        reads.last_margin = Some(read);
    }

    /// A read worked: a failure of its kind no longer stands, and the screen and status bar hear of it. Once every
    /// kind reads again, the next failure is news for the session log.
    fn read_worked(&mut self, index: usize, kind: ReadKind, at: Timestamp) {
        let reads = &mut self.accounts[index].reads;
        reads.slot_mut(kind).failure = None;
        if reads.failures().is_empty() {
            reads.logged_failure = None;
        }
        self.publish_read(index, kind, at);
    }

    /// The session check's balance call (rule B6) worked: it is a margin read too (rule C2).
    pub fn margin_read_worked(&mut self, index: usize, at: Timestamp) {
        self.read_worked(index, ReadKind::Margin, at);
    }

    /// The session check passed (rule B6).
    pub fn check_passed(&mut self, index: usize, at: Timestamp) {
        let account = &mut self.accounts[index];
        account.check_failed = None;
        account.reads.last_check = Some(LastCheck { at, result: CheckResult::Valid });
    }

    /// A read failed for a reason that may pass: the last values stay, the read is tried again after a growing wait.
    /// The session log gets a line when the reason is new; the app log gets each failure.
    async fn read_failed(&mut self, index: usize, kind: ReadKind, error: &XtsError, trace_id: Uuid) {
        let now = self.now();
        let reads = &mut self.accounts[index].reads;
        let attempts = reads.slot(kind).failure.as_ref().map_or(1, |failure| failure.attempts.saturating_add(1));
        let wait = retry_wait(attempts, error);
        let next_try_at = now.checked_add(wait).unwrap_or(now);
        let reason = words::read_failure(error);
        reads.slot_mut(kind).failure = Some(ReadFailure { at: now, reason: reason.clone(), attempts, next_try_at });
        let new_reason = reads.logged_failure.as_deref() != Some(reason.as_str());
        if new_reason {
            reads.logged_failure = Some(reason.clone());
        }
        let account_id = self.accounts[index].id();
        tracing::warn!(event = "broker.read_failed", trace_id = %trace_id.simple(), account_id = %account_id, kind = kind.as_str(), reason = error.code(), error = %error, attempts, retry_in_s = wait.as_secs(), "A read at the broker failed; the last values stay");
        if new_reason {
            let detail = words::read_failed_detail(error, next_try_at);
            self.log_account(index, "broker.read_failed", &detail, trace_id).await;
        }
        let name = self.accounts[index].name().to_owned();
        self.deps.bus.publish(EngineEvent::BrokerRead {
            account_id,
            account_name: name,
            read: kind,
            at: now,
            margin_available: None,
            failed: Some(reason),
            next_try_at: Some(next_try_at),
        });
    }

    /// Logs how many of the order book's rows could not be read and which fields they lack (rule X3), when that
    /// changes. (A position row the app cannot read fails the whole read: rule X2.)
    fn note_unread_orders(&mut self, index: usize, unread: Unread, trace_id: Uuid) {
        let account = &mut self.accounts[index];
        if unread.rows > 0 && unread != account.reads.unread_orders {
            tracing::warn!(event = "broker.rows_unreadable", trace_id = %trace_id.simple(), account_id = %account.id(), kind = ReadKind::Orders.as_str(), rows = unread.rows, fields = %unread.field_names(), "Some of the broker's orders could not be read and are not shown");
        }
        account.reads.unread_orders = unread;
    }

    fn publish_read(&self, index: usize, kind: ReadKind, at: Timestamp) {
        let account = &self.accounts[index];
        let margin_available = match kind {
            ReadKind::Margin => account.reads.margin.as_ref().map(|margin| margin.value.net_margin_available),
            ReadKind::Orders | ReadKind::Positions => None,
        };
        self.deps.bus.publish(EngineEvent::BrokerRead {
            account_id: account.id(),
            account_name: account.name().to_owned(),
            read: kind,
            at,
            margin_available,
            failed: None,
            next_try_at: None,
        });
    }

    /// Rule B6 with C2: the session check reads the margin. A margin read running now (started within the client's
    /// 10 s) counts as the check, and so does one that started less than 2 s ago and worked, so the broker never gets
    /// two balance calls at once. Gives whether the check is covered so (true) or still needs its own call (false).
    pub fn check_covered_by_margin_read(&mut self, index: usize) -> bool {
        let now = self.now();
        let reads = &mut self.accounts[index].reads;
        if reads.slot(ReadKind::Margin).runs_now(now) {
            reads.slot_mut(ReadKind::Margin).counts_as_check = true;
            return true;
        }
        if !reads.slot(ReadKind::Margin).started_recently(now) {
            return false;
        }
        // A read that just failed covers it too: the next minute's check calls again.
        let worked = reads.slot(ReadKind::Margin).failure.is_none();
        if worked && let Some(at) = reads.margin.as_ref().map(|margin| margin.at) {
            self.check_passed(index, at);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(1_765_800_000 + second).unwrap()
    }

    #[test]
    fn c2_c3_the_first_read_is_due_at_once_then_every_15_s_or_10_s() {
        let mut slot = Slot::default();
        assert_eq!(slot.due_at(MARGIN_READ_EVERY, at(0)), Some(at(0)));
        slot.started_at = Some(at(0));
        slot.running = true;
        assert_eq!(slot.due_at(MARGIN_READ_EVERY, at(1)), None, "one at a time");
        slot.running = false;
        assert_eq!(slot.due_at(MARGIN_READ_EVERY, at(3)), Some(at(15)));
        assert_eq!(slot.due_at(BOOK_READ_EVERY, at(3)), Some(at(10)));
    }

    #[test]
    fn c2_a_failed_read_is_tried_again_after_15_s_30_s_then_every_minute() {
        let timeout = XtsError::Timeout { secs: 10 };
        let waits: Vec<i64> = (1..=5).map(|attempts| retry_wait(attempts, &timeout).as_secs()).collect();
        assert_eq!(waits, [15, 30, 60, 60, 60]);
        assert_eq!(retry_wait(1, &XtsError::TooManyRequests).as_secs(), 30, "too many requests waits longer");
        assert_eq!(retry_wait(3, &XtsError::TooManyRequests).as_secs(), 60);
        let mut slot = Slot { started_at: Some(at(0)), ..Slot::default() };
        slot.failure = Some(ReadFailure { at: at(10), reason: String::new(), attempts: 1, next_try_at: at(25) });
        assert_eq!(slot.due_at(MARGIN_READ_EVERY, at(11)), Some(at(25)), "the retry time, not the usual 15 s");
    }

    #[test]
    fn b6_only_a_read_started_within_its_time_limit_stands_for_the_session_check() {
        let slot = Slot { started_at: Some(at(0)), running: true, ..Slot::default() };
        assert!(slot.runs_now(at(10)));
        assert!(!slot.runs_now(at(11)), "older than the 10 s limit: the clock jumped, the check calls itself");
        let done = Slot { started_at: Some(at(0)), ..Slot::default() };
        assert!(!done.runs_now(at(1)));
    }

    #[test]
    fn c2_two_reads_of_a_kind_never_start_within_2_s() {
        let slot = Slot { started_at: Some(at(0)), ..Slot::default() };
        assert!(slot.started_recently(at(1)));
        assert!(!slot.started_recently(at(2)));
        let mut failed = Slot { started_at: Some(at(0)), ..Slot::default() };
        failed.failure = Some(ReadFailure { at: at(0), reason: String::new(), attempts: 1, next_try_at: at(0) });
        assert_eq!(failed.due_at(BOOK_READ_EVERY, at(0)), Some(at(2)));
    }

    #[test]
    fn c2_an_ended_session_drops_its_reads_but_keeps_the_last_margin_and_check() {
        let balance = Balance {
            cash_available: 1.into(),
            collateral: 0.into(),
            margin_used: 0.into(),
            net_margin_available: 1.into(),
            mtm: None,
            realized_mtm: None,
            unrealized_mtm: None,
        };
        let mut reads = Reads::default();
        reads.margin = Some(Read { at: at(0), value: balance.clone() });
        reads.last_margin = reads.margin.clone();
        reads.orders = Some(Read { at: at(0), value: Vec::new() });
        reads.last_check = Some(LastCheck { at: at(0), result: CheckResult::Valid });
        let (waiter, mut end) = oneshot::channel();
        reads.slot_mut(ReadKind::Margin).waiters.push(waiter);
        reads.slot_mut(ReadKind::Margin).running = true;
        reads.end_session();
        assert!(reads.margin.is_none() && reads.orders.is_none());
        assert_eq!(reads.last_margin.as_ref().map(|read| &read.value), Some(&balance));
        assert!(reads.last_check.is_some());
        assert!(!reads.slot(ReadKind::Margin).running);
        assert_eq!(end.try_recv(), Ok(()), "whoever waited is answered");
    }

    #[test]
    fn b6_a_new_session_starts_without_the_old_sessions_check() {
        let mut reads = Reads {
            orders: Some(Read { at: at(0), value: Vec::new() }),
            last_check: Some(LastCheck { at: at(0), result: CheckResult::Ended { reason: "refused".to_owned() } }),
            ..Reads::default()
        };
        reads.begin_session();
        assert!(reads.orders.is_none());
        assert!(reads.last_check.is_none(), "an earlier session's check is not this session's");
    }
}
