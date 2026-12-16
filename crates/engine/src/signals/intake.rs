//! Intake of one alert request, from bytes to stored outcome (brief ALG-7 rules C1-C10; addendum C.4, C.5): read the
//! body, check its fields, find the strategy, compare the secret code in constant time, check the message against the
//! strategy's settings in force when it arrived, apply the same-candle rule, store the records, and hand an accepted
//! alert to the decision worker after the reply (decision 0012: reply first, decide after).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use domain::accounts::AlertGate;
use domain::alert::{Alert, IgnoreReason, MessageRejection, MessageVerdict, StrategyFacts, check_alert, check_message};
use domain::code::Code;
use domain::strategy::{candle_end, version_needs_copy};
use jiff::Timestamp;
use sqlx::PgPool;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

use super::body::{self, Claimed, MAX_BODY_BYTES, ReadBody};
use super::store::{self, Attribution, Checked, Message};
use super::strategies::{BookEntry, SecretCode, StrategyBook};
use crate::events::{EngineEvent, EventBus, NoticeLink};
use crate::market_data::words::ist_time;
use crate::platform::config::TradingMode;
use crate::problem::Problem;
use crate::runs::MessageFacts;

/// One request as it arrived.
#[derive(Debug, Clone)]
pub struct Arrival {
    pub received_at: Timestamp,
    pub started: Instant,
    pub trace_id: Uuid,
    pub remote_addr: String,
}

impl Arrival {
    /// Microseconds since the request arrived.
    pub fn elapsed_us(&self) -> i64 {
        i64::try_from(self.started.elapsed().as_micros()).unwrap_or(i64::MAX)
    }
}

/// Rules C4 and E4: at most one alert per strategy and instrument for messages that are not mapped, and one per
/// strategy for a script version without its copy, in 10 minutes.
#[derive(Debug, Default)]
pub struct NoticeGates {
    not_mapped: AlertGate<(Uuid, Code)>,
    version: AlertGate<Uuid>,
}

/// What intake needs, shared by every request.
#[derive(Debug, Clone)]
pub struct IntakeContext {
    pub pool: PgPool,
    /// The strategy book in force; each request takes the book of the moment it arrives.
    pub strategies: watch::Receiver<Arc<StrategyBook>>,
    pub mode: TradingMode,
    pub bus: EventBus,
    /// The decision worker's queue (decision 0012: reply first, decide after).
    pub decisions: mpsc::Sender<MessageFacts>,
    pub notices: Arc<Mutex<NoticeGates>>,
}

impl IntakeContext {
    /// The book in force now.
    pub fn book(&self) -> Arc<StrategyBook> {
        Arc::clone(&self.strategies.borrow())
    }
}

/// The answer to send back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Accepted { alert_id: Uuid, decision_id: i64 },
    Ignored { reason: IgnoreReason, decision_id: Option<i64> },
    Rejected(Problem),
}

/// Why a request is rejected: the receipt reason, the HTTP status and the words for the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rejection {
    reason: String,
    status: u16,
    code: &'static str,
    detail: String,
}

impl Rejection {
    fn new(reason: impl Into<String>, status: u16, code: &'static str, detail: impl Into<String>) -> Self {
        Self { reason: reason.into(), status, code, detail: detail.into() }
    }

    /// Unknown strategy, retired strategy and wrong secret code get the same answer, so a guesser learns nothing (rule
    /// C3); the receipt keeps which one it was.
    fn not_authorised(reason: &str) -> Self {
        Self::new(reason, 401, "signals.not_authorised", "The strategy or its secret code is not recognised.")
    }

    /// Rules B2, C3 and C4: a message from a known strategy, with the right code, that its settings do not allow.
    fn of_message(rejection: MessageRejection, alert: &Alert, entry: &BookEntry) -> Self {
        let reason = rejection.as_str();
        match rejection {
            MessageRejection::SideSinceAfterCandle => {
                let end = ist_time(candle_end(alert.candle_time, entry.candle));
                let detail = format!("side_since is after the end of the message's candle ({end} IST).");
                Self::new(reason, 400, "signals.invalid_field", detail)
            }
            MessageRejection::SideNotSent => {
                let detail = format!("{} does not send {}.", entry.name, alert.side.label());
                Self::new(reason, 422, "signals.side_not_sent", detail)
            }
            MessageRejection::NotMapped => {
                let detail = format!(
                    "{} has no alert for {}: add it on the Strategies screen, or delete that TradingView alert.",
                    entry.name, alert.instrument
                );
                Self::new(reason, 422, "signals.not_mapped", detail)
            }
        }
    }

    /// The log event of a rejection (brief ALG-7, logged events).
    fn event(&self) -> &'static str {
        match self.reason.as_str() {
            "not_mapped" => "alert.not_mapped",
            "side_not_sent" => "alert.side_not_sent",
            _ => "alert.rejected",
        }
    }
}

/// The body as read by the receiver: its bytes, or the fact that it was over the size limit.
#[derive(Debug)]
pub enum Body {
    Read(axum::body::Bytes),
    TooLarge,
}

/// Handles one request whose database is up. An error means the records could not be written: nothing was
/// acknowledged and the caller answers 503.
pub async fn receive(ctx: &IntakeContext, arrival: &Arrival, request: Body) -> Result<Reply, sqlx::Error> {
    let book = ctx.book();
    let read = match request {
        Body::Read(bytes) => body::read(&bytes, &book.secret_values()),
        Body::TooLarge => {
            let detail = format!("The body is larger than {MAX_BODY_BYTES} bytes.");
            let rejection = Rejection::new("body_too_large", 413, "signals.body_too_large", detail);
            let read =
                ReadBody { fields: None, claimed: Claimed::default(), stored: body::too_large_body(), redacted: None };
            return reject(ctx, arrival, rejection, &read, Attribution::default()).await;
        }
    };
    let attribution = attribute(&book, &read.claimed);
    let (alert, entry) = match check(&read, &book) {
        Ok(checked) => checked,
        Err(rejection) => return reject(ctx, arrival, rejection, &read, attribution).await,
    };
    let row = entry.row_for(&alert.instrument);
    let facts = StrategyFacts { candle: entry.candle, sides: entry.sides, mapped: row.is_some() };
    let alert_row_id = match (check_message(&alert, &facts, arrival.received_at), row) {
        (MessageVerdict::Proceed, Some(alert_row_id)) => alert_row_id,
        (MessageVerdict::Ignore(reason), _) => {
            let message = Message { alert: &alert, strategy: entry, alert_row_id: attribution.alert_row_id };
            return ignore(ctx, arrival, &message, reason, &read).await;
        }
        (MessageVerdict::Reject(rejection), _) => {
            return reject_message(ctx, arrival, (&alert, entry), rejection, (&read, attribution)).await;
        }
        // Without a row `facts.mapped` is false, so the checks above have rejected it already; kept all the same.
        (MessageVerdict::Proceed, None) => {
            let rejection = MessageRejection::NotMapped;
            return reject_message(ctx, arrival, (&alert, entry), rejection, (&read, attribution)).await;
        }
    };
    let message = Message { alert: &alert, strategy: entry, alert_row_id: Some(alert_row_id) };
    match store::record_checked(&ctx.pool, &message, &read, arrival, ctx.mode).await? {
        Checked::Accepted { row, alert_id, decision_id } => {
            tracing::info!(
                event = "alert.received",
                alert_id = %alert_id,
                decision_id,
                strategy = %entry.name,
                strategy_id = %entry.strategy_id,
                instrument = %alert.instrument,
                side = %alert.side,
                candle_time = %alert.candle_time,
                script_version = %alert.script_version,
                handled_us = row.handled_us,
                "Alert accepted"
            );
            ctx.bus.publish(EngineEvent::Receipt { row });
            let message = MessageFacts {
                alert_id,
                decision_id,
                trace_id: arrival.trace_id,
                alert_row_id,
                side: alert.side,
                side_since: alert.side_since,
                side_since_price: alert.side_since_price,
                candle_time: alert.candle_time,
                received_at: arrival.received_at,
                received: arrival.started,
            };
            if let Err(e) = ctx.decisions.try_send(message) {
                // The alert is stored; it waits without a decision until the next start-up (brief ALG-8 B7).
                tracing::error!(event = "decision.not_queued", decision_id, error = %e, "The decision worker cannot take the alert");
            }
            version_notice(ctx, arrival, entry, &alert);
            Ok(Reply::Accepted { alert_id, decision_id })
        }
        Checked::Ignored { row, reason } => {
            log_ignored(&message, reason, row.handled_us);
            let decision_id = row.decision_id;
            ctx.bus.publish(EngineEvent::Receipt { row });
            Ok(Reply::Ignored { reason, decision_id })
        }
    }
}

/// Rules C5-C7: a message from a known strategy, with the right code, that is not on its candles, early or late.
async fn ignore(
    ctx: &IntakeContext,
    arrival: &Arrival,
    message: &Message<'_>,
    reason: IgnoreReason,
    read: &ReadBody,
) -> Result<Reply, sqlx::Error> {
    let row = store::record_ignored(&ctx.pool, message, reason, read, arrival, ctx.mode).await?;
    log_ignored(message, reason, row.handled_us);
    ctx.bus.publish(EngineEvent::Receipt { row });
    Ok(Reply::Ignored { reason, decision_id: None })
}

/// Rules B2, C3 and C4: a message its strategy's settings do not allow; one that is not mapped raises the alert of C4.
async fn reject_message(
    ctx: &IntakeContext,
    arrival: &Arrival,
    (alert, entry): (&Alert, &BookEntry),
    rejection: MessageRejection,
    (read, attribution): (&ReadBody, Attribution),
) -> Result<Reply, sqlx::Error> {
    let reply = reject(ctx, arrival, Rejection::of_message(rejection, alert, entry), read, attribution).await?;
    if rejection == MessageRejection::NotMapped {
        not_mapped_notice(ctx, arrival, entry, &alert.instrument);
    }
    Ok(reply)
}

/// Rule C1: the strategy and alert row a message claims, whatever its secret code, so the rows count every message
/// sent through them.
fn attribute(book: &StrategyBook, claimed: &Claimed) -> Attribution {
    let Some(entry) = claimed.strategy.as_deref().and_then(|name| book.find_claimed(name)) else {
        return Attribution::default();
    };
    let row =
        claimed.instrument.as_deref().and_then(|text| Code::parse(text).ok()).and_then(|code| entry.row_for(&code));
    Attribution { strategy_id: Some(entry.strategy_id), alert_row_id: row }
}

/// Rules C2 and C3: the fields, then the strategy and its secret code (constant-time comparison).
fn check<'b>(read: &ReadBody, book: &'b StrategyBook) -> Result<(Alert, &'b BookEntry), Rejection> {
    let Some(fields) = read.fields.clone() else {
        let detail = "The body must be a JSON object with strategy, instrument, side, previous_side, side_since, \
                      side_since_price, candle_time, script_version and secret.";
        return Err(Rejection::new("invalid_json", 400, "signals.invalid_json", detail));
    };
    let (alert, secret) = check_alert(fields).map_err(|e| {
        let code =
            if e.reason_code().starts_with("missing_") { "signals.missing_field" } else { "signals.invalid_field" };
        // The words start with the field's name as the body writes it, such as "script_version is missing".
        Rejection::new(e.reason_code(), 400, code, format!("{e}."))
    })?;
    let entry = book.find(&alert.strategy).ok_or_else(|| Rejection::not_authorised("unknown_strategy"))?;
    if entry.retired {
        return Err(Rejection::not_authorised("retired_strategy"));
    }
    match &entry.secret {
        SecretCode::Known(code) if secret.matches(code.expose()) => Ok((alert, entry)),
        SecretCode::Known(_) => Err(Rejection::not_authorised("wrong_secret")),
        SecretCode::Missing | SecretCode::Unreadable(_) => Err(Rejection::not_authorised("no_secret_code")),
    }
}

async fn reject(
    ctx: &IntakeContext,
    arrival: &Arrival,
    rejection: Rejection,
    read: &ReadBody,
    attribution: Attribution,
) -> Result<Reply, sqlx::Error> {
    let row = store::record_rejection(&ctx.pool, &rejection.reason, read, attribution, arrival, ctx.mode).await?;
    tracing::warn!(
        event = rejection.event(),
        reason = %rejection.reason,
        strategy = read.claimed.strategy.as_deref(),
        instrument = read.claimed.instrument.as_deref(),
        remote_addr = %arrival.remote_addr,
        handled_us = row.handled_us,
        "Alert rejected"
    );
    ctx.bus.publish(EngineEvent::Receipt { row });
    Ok(Reply::Rejected(Problem::new(rejection.status, rejection.code, rejection.detail, arrival.trace_id)))
}

fn log_ignored(message: &Message<'_>, reason: IgnoreReason, handled_us: i64) {
    let alert = message.alert;
    let event = ignored_event(reason);
    match reason {
        // TradingView may send a message twice, and messages can come out of order: nothing to look into.
        IgnoreReason::Duplicate | IgnoreReason::OlderCandle => tracing::info!(
            event,
            reason = reason.as_str(),
            strategy = %message.strategy.name,
            instrument = %alert.instrument,
            candle_time = %alert.candle_time,
            handled_us,
            "Alert ignored"
        ),
        // The alert's chart or this PC's clock is off: worth a look.
        IgnoreReason::NotOnCandles | IgnoreReason::CandleNotFinished | IgnoreReason::Late => tracing::warn!(
            event,
            reason = reason.as_str(),
            strategy = %message.strategy.name,
            instrument = %alert.instrument,
            candle_time = %alert.candle_time,
            handled_us,
            "Alert ignored"
        ),
    }
}

/// The log and audit event of an ignored message.
pub(super) const fn ignored_event(reason: IgnoreReason) -> &'static str {
    match reason {
        IgnoreReason::Duplicate => "alert.duplicate",
        IgnoreReason::OlderCandle => "alert.older_candle",
        IgnoreReason::NotOnCandles => "alert.not_on_candles",
        IgnoreReason::CandleNotFinished => "alert.candle_not_finished",
        IgnoreReason::Late => "alert.late",
    }
}

/// Rule C4: one alert, at most every 10 minutes per strategy and instrument, naming both, with a link to add the row.
/// It is built after the reply, so the sender never waits for it.
fn not_mapped_notice(ctx: &IntakeContext, arrival: &Arrival, entry: &BookEntry, instrument: &Code) {
    let allowed = gates(ctx).not_mapped.allow((entry.strategy_id, instrument.clone()), arrival.received_at);
    if !allowed {
        return;
    }
    let (pool, bus) = (ctx.pool.clone(), ctx.bus.clone());
    let (strategy_id, name, instrument) = (entry.strategy_id, entry.name.to_string(), instrument.clone());
    let development = entry.development;
    let at = arrival.received_at;
    tokio::spawn(async move {
        let today = match store::not_mapped_today(&pool, strategy_id, &instrument, at).await {
            Ok(count) => format!(" ({count} today, last at {} IST)", ist_time(at)),
            Err(e) => {
                tracing::warn!(event = "alert.count_failed", error = %e, "Could not count today's messages that are not mapped");
                String::new()
            }
        };
        // The DEMO strategy cannot get rows (rule A13), so it is not offered "Add alert".
        let (todo, link) = if development {
            ("Send them for an instrument it has an alert for.", None)
        } else {
            let link = NoticeLink {
                label: "Add alert".to_owned(),
                href: format!("/strategies?strategy={strategy_id}&add_alert={instrument}"),
            };
            ("Add the alert, or delete that alert in TradingView.", Some(link))
        };
        bus.publish(EngineEvent::Notice {
            level: "warning",
            title: format!("{name}: messages for {instrument} are rejected"),
            text: format!(
                "{name} has no alert for {instrument}, so these messages are not followed{today}. {todo} Shown at \
                 most every 10 minutes."
            ),
            at,
            link,
        });
    });
}

/// Rule E4: a message whose script version differs from the newest script copy, or any version while the strategy
/// has no copy, raises one alert at most every 10 minutes per strategy. The message is followed as usual. The DEMO
/// strategy has no script, so it is never asked for one.
fn version_notice(ctx: &IntakeContext, arrival: &Arrival, entry: &BookEntry, alert: &Alert) {
    if entry.development || !version_needs_copy(&alert.script_version, entry.newest_copy.as_ref()) {
        return;
    }
    if !gates(ctx).version.allow(entry.strategy_id, arrival.received_at) {
        return;
    }
    let (name, version) = (&entry.name, &alert.script_version);
    let text = match &entry.newest_copy {
        Some(copy) => format!(
            "The newest script copy is {copy}. Add a copy of the new script so the record matches what runs in \
             TradingView. Trading goes on. Shown at most every 10 minutes."
        ),
        None => format!(
            "{name} has no script copy yet. Add a copy of the script that sends version {version} so the record \
             matches what runs in TradingView. Trading goes on. Shown at most every 10 minutes."
        ),
    };
    tracing::warn!(
        event = "strategy.version_differs",
        strategy_id = %entry.strategy_id,
        script_version = %version,
        newest_copy = entry.newest_copy.as_ref().map(|copy| copy.as_str()),
        "A message names a script version without its copy"
    );
    ctx.bus.publish(EngineEvent::Notice {
        level: "warning",
        title: format!("{name} sends script version {version}"),
        text,
        at: arrival.received_at,
        link: Some(NoticeLink {
            label: "Add script copy".to_owned(),
            href: format!("/strategies?strategy={}&add_script=1", entry.strategy_id),
        }),
    });
}

fn gates(ctx: &IntakeContext) -> std::sync::MutexGuard<'_, NoticeGates> {
    ctx.notices.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
