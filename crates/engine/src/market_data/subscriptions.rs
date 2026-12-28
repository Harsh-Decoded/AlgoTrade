//! Picks and subscriptions (rules I1-I3, P4, P5 and K5; PICK 2 and 3; brief ALG-15, decision 0044). The plan says what
//! streams and the queue which request goes next; this sends it, one request at a time and only while the stream is
//! connected. A request the server refuses for coming too soon goes again by itself; a pick it refuses for good is not
//! ready and streams nothing, never half a window.

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use uuid::Uuid;

use domain::instruments::{InstrumentKey, PickedStream, SubscriptionBudget, check_instrument, subscription_need};
use domain::strike::PLAN_STRIKE_WINDOW_PERCENT;

use super::plan::{Group, refusal, spot_ref};
use super::queue::{Request, Subscribe};
use super::service::{Service, Session};
use super::status::Readiness;
use super::words;
use crate::brokers::xts::InstrumentRef;
use crate::brokers::xts::quotes::Touchline;
use crate::brokers::xts::rest::XtsError;
use crate::events::EngineEvent;
use crate::instruments::picks;
use crate::platform::config::Secret;
use crate::problem::Problem;
use crate::runs::store::Using;

/// The Instruments screen's spot prices are refreshed at most this often.
const SPOT_REFRESH_EVERY: jiff::SignedDuration = jiff::SignedDuration::from_secs(60);

impl Service {
    /// Brings the subscriptions in line with what should stream now: works the plan out again and sends the next
    /// request if its time has come. The requests after it go from the timer, at least 10 seconds apart (rule P5).
    pub async fn sync(&mut self, trace_id: Uuid) {
        self.replan();
        self.send_next(trace_id).await;
    }

    /// When the next request goes, while one waits: only with a session and a connected stream.
    pub fn next_request_at(&self) -> Option<jiff::Timestamp> {
        if self.session.is_none() || !self.stream_joined {
            return None;
        }
        self.subscriptions.next(&self.plan, self.limit)?;
        Some(self.subscriptions.next_at().unwrap_or_else(|| self.now()))
    }

    async fn send_next(&mut self, trace_id: Uuid) {
        let is_due = self.next_request_at().is_some_and(|at| at <= self.now());
        let Some(session) = self.session.clone().filter(|_| is_due) else { return };
        match self.subscriptions.next(&self.plan, self.limit) {
            Some(Request::Subscribe(request)) => self.send_subscribe(&session, &request, trace_id).await,
            Some(Request::Unsubscribe(instruments)) => self.send_unsubscribe(&session, &instruments, trace_id).await,
            None => {}
        }
    }

    async fn send_subscribe(&mut self, session: &Session, request: &Subscribe, trace_id: Uuid) {
        match session.client.subscribe(&session.token, &request.instruments).await {
            Ok(answer) => {
                self.subscriptions.subscribed(request, self.now());
                for quote in answer.quotes {
                    self.prices.update(quote);
                }
                self.learn_limit(answer.remaining);
                tracing::info!(
                    event = "market_data.subscriptions_sent",
                    trace_id = %trace_id.simple(),
                    subscriptions = request.instruments.len(),
                    carries = %words::carried(&request.carries),
                    in_use = self.subscriptions.in_use(),
                    "XTS took a subscription request"
                );
                // A spot price in the answer places the window of a pick that waited for it.
                self.replan();
                for key in self.subscriptions.completed(request, &self.plan) {
                    let what = words::subscribed_detail(&key.name, self.plan.refs(&Group::Pick(key.clone())).len());
                    self.log("market_data.subscribed", &what, trace_id).await;
                    tracing::info!(event = "market_data.subscribed", trace_id = %trace_id.simple(), instrument = %key, "Every subscription of a picked instrument streams");
                }
            }
            Err(XtsError::SessionEnded { description, .. }) => self.session_ended(&description, trace_id).await,
            Err(error) => self.on_subscribe_failed(request, &error, trace_id).await,
        }
    }

    /// A subscription request did not go through (rule P5): it goes again after its wait, in the server's words on the
    /// connection log. Only a request the server would refuse again is given up, for the one group it was for.
    async fn on_subscribe_failed(&mut self, request: &Subscribe, error: &XtsError, trace_id: Uuid) {
        let now = self.now();
        let who = words::carried(&request.carries);
        let problem = words::request_problem(error);
        if let ([group], true) = (request.carries.as_slice(), error.is_for_good()) {
            let detail = format!("{who}: {}", problem.reason);
            self.subscriptions.refused_for_good(group.clone(), &self.plan, problem.reason, now);
            self.replan();
            self.log("market_data.subscribe_failed", &detail, trace_id).await;
            tracing::error!(event = "market_data.subscribe_failed", trace_id = %trace_id.simple(), carries = %who, subscriptions = request.instruments.len(), code = error.code(), error = %error, "XTS refused a subscription request for good; what it was for does not stream");
            return;
        }
        if error.is_for_good() {
            self.subscriptions.send_apart();
        }
        let reason = problem.reason.clone();
        let next_try = words::ist_time(self.subscriptions.failed(problem, now));
        self.log("market_data.subscribe_failed", &format!("{who}: {reason}; next try {next_try}"), trace_id).await;
        tracing::warn!(event = "market_data.subscribe_failed", trace_id = %trace_id.simple(), carries = %who, subscriptions = request.instruments.len(), code = error.code(), error = %error, next_try, "A subscription request did not go through; it goes again");
    }

    async fn send_unsubscribe(&mut self, session: &Session, instruments: &[InstrumentRef], trace_id: Uuid) {
        match session.client.unsubscribe(&session.token, instruments).await {
            Ok(remaining) => {
                self.subscriptions.unsubscribed(instruments, self.now());
                self.learn_limit(remaining);
                tracing::info!(event = "market_data.unsubscribed", trace_id = %trace_id.simple(), subscriptions = instruments.len(), in_use = self.subscriptions.in_use(), "XTS ended subscriptions that are no longer wanted");
            }
            Err(XtsError::SessionEnded { description, .. }) => self.session_ended(&description, trace_id).await,
            Err(error) if error.is_for_good() => {
                self.subscriptions.unsubscribed(instruments, self.now());
                tracing::warn!(event = "market_data.unsubscribe_failed", trace_id = %trace_id.simple(), subscriptions = instruments.len(), error = %error, "XTS refused to end subscriptions; they end with the session");
            }
            Err(error) => {
                let next_try = self.subscriptions.failed(words::request_problem(&error), self.now());
                tracing::warn!(event = "market_data.unsubscribe_failed", trace_id = %trace_id.simple(), subscriptions = instruments.len(), error = %error, next_try = %words::ist_time(next_try), "Could not end subscriptions; the request goes again");
            }
        }
    }

    /// XTS reports how many subscriptions are left after each change: with what it holds for this session, that is the
    /// key's limit (rule P5).
    fn learn_limit(&mut self, remaining: Option<u32>) {
        let (Some(remaining), Some(held)) = (remaining, self.subscriptions.held_by_server()) else { return };
        let limit = remaining.saturating_add(u32::try_from(held).unwrap_or(u32::MAX));
        if self.limit != Some(limit) {
            tracing::info!(event = "market_data.subscription_limit", limit, "The Market Data key's subscription limit");
            self.limit = Some(limit);
        }
    }

    /// The spot price of a listed instrument now, from the price book.
    fn spot_price(&self, key: &InstrumentKey) -> Option<Decimal> {
        let list = self.list.as_ref()?;
        let spot = list.list.get(key)?.spot.as_ref()?;
        self.prices.get(&spot_ref(spot)).map(|touchline| touchline.last_price)
    }

    /// Picks an instrument (rules I1, I2, P5): needs today's list and a connection; refused, with what it needs and
    /// what is free, if it would not fit the limit with every picked instrument at its busiest (PICK 3).
    pub async fn pick(&mut self, key: InstrumentKey, trace_id: Uuid) -> Result<(), Problem> {
        if self.picks.iter().any(|pick| pick.key == key) {
            return Ok(());
        }
        let conflict = |code: &str, detail: String| Problem::new(409, code, detail, trace_id);
        let Some(list) = self.list.clone().filter(|list| list.trading_day == self.day) else {
            return Err(conflict(
                "instruments.no_list",
                "Today's instrument list is not here yet, so nothing can be picked. It is downloaded at 08:30 IST on \
                 each trading day once Market Data is connected."
                    .to_owned(),
            ));
        };
        let Some(instrument) = list.list.get(&key) else {
            return Err(Problem::new(
                404,
                "instruments.not_listed",
                format!(
                    "{key} is not in today's instrument list. Only instruments with options in NSE F&O or BSE F&O can \
                     be picked."
                ),
                trace_id,
            ));
        };
        let Some(session) = self.session.clone() else {
            return Err(conflict(
                "market_data.not_connected",
                "Market Data is not connected, so the instrument's prices cannot stream. Connect first.".to_owned(),
            ));
        };
        let problems = check_instrument(instrument, self.day, &self.deps.calendar.trading);
        let new_stream = match (&instrument.spot, problems.is_empty()) {
            (None, _) => None,
            (Some(spot), false) => Some(PickedStream {
                instrument: key.clone(),
                spot: spot.clone(),
                need: domain::instruments::SubscriptionNeed { today: 1, normal: 1, normal_strikes: 0, busiest: 1 },
            }),
            (Some(spot), true) => {
                let price = match self.spot_price(&key) {
                    Some(price) => price,
                    None => {
                        let quotes = session.client.quotes(&session.token, &[spot_ref(spot)]).await;
                        let quote = quotes.ok().and_then(|quotes| quotes.into_iter().next()).ok_or_else(|| {
                            Problem::new(
                                503,
                                "market_data.no_spot",
                                format!("No spot price for {} right now, so its window cannot be worked out. Try again in a moment.", key.name),
                                trace_id,
                            )
                        })?;
                        let price = quote.last_price;
                        self.prices.update(quote);
                        price
                    }
                };
                let need = subscription_need(
                    instrument,
                    price,
                    self.day,
                    &self.deps.calendar.trading,
                    PLAN_STRIKE_WINDOW_PERCENT,
                );
                Some(PickedStream { instrument: key.clone(), spot: spot.clone(), need })
            }
        };
        if let Some(new_stream) = &new_stream {
            let streams = self.plan.streams();
            let budget = SubscriptionBudget {
                header_spots: &self.header_spots,
                picked: &streams,
                limit: self.limit,
                runs: self.runs,
            };
            let check = budget.check_pick(new_stream);
            if let (false, Some(free), Some(limit)) = (check.fits(), check.free, self.limit) {
                let others: Vec<&str> = self.picks.iter().map(|pick| pick.key.name.as_str()).collect();
                let detail = refusal(&key.name, &new_stream.need, free, limit, &others);
                tracing::info!(event = "instrument.pick_refused", trace_id = %trace_id.simple(), instrument = %key, needs = check.needs, free, limit, "Pick refused: it would not fit the subscription limit");
                return Err(conflict("instruments.pick_refused", detail));
            }
        }
        let pick = picks::add_pick(&self.deps.pool, &key, self.now(), self.deps.mode, trace_id)
            .await
            .map_err(|e| saving_failed(&e, trace_id))?;
        tracing::info!(event = "instrument.picked", trace_id = %trace_id.simple(), instrument = %key, "Instrument picked");
        self.picks.push(pick);
        self.sync(trace_id).await;
        self.deps.bus.publish(EngineEvent::Instruments);
        Ok(())
    }

    /// Unpicks an instrument: its prices stop streaming. Refused while a strategy run that is not stopped uses it
    /// (rule I2; brief ALG-8 J1).
    pub async fn unpick(&mut self, key: InstrumentKey, trace_id: Uuid) -> Result<(), Problem> {
        crate::runs::refuse_if_used(&self.deps.pool, Using::Instrument(&key), &key.to_string(), trace_id).await?;
        let ended = picks::end_pick(&self.deps.pool, &key, self.now(), self.deps.mode, trace_id)
            .await
            .map_err(|e| saving_failed(&e, trace_id))?;
        if ended {
            tracing::info!(event = "instrument.unpicked", trace_id = %trace_id.simple(), instrument = %key, "Instrument unpicked");
        }
        self.picks.retain(|pick| pick.key != key);
        self.sync(trace_id).await;
        self.deps.bus.publish(EngineEvent::Instruments);
        Ok(())
    }

    /// Fresh spot prices of the list's instruments for the Instruments screen, at most once a minute, in the
    /// background.
    pub fn refresh_spots(&mut self) {
        let now = self.now();
        let (Some(session), Some(list)) = (self.session.clone(), self.list.clone()) else { return };
        let recent = self.last_spot_refresh.is_some_and(|at| now.duration_since(at) < SPOT_REFRESH_EVERY);
        if recent || self.spot_refresh_running {
            return;
        }
        self.last_spot_refresh = Some(now);
        self.spot_refresh_running = true;
        let refs: BTreeSet<InstrumentRef> =
            list.list.instruments.values().filter_map(|instrument| instrument.spot.as_ref()).map(spot_ref).collect();
        let refs: Vec<InstrumentRef> = refs.into_iter().collect();
        let notices = self.notices_tx.clone();
        tokio::spawn(async move {
            let result = session.client.quotes(&session.token, &refs).await;
            let _ = notices.send(super::service::Notice::SpotsRefreshed { token: session.token, result });
        });
    }

    pub async fn on_spots_refreshed(&mut self, token: &Secret, result: Result<Vec<Touchline>, XtsError>) {
        self.spot_refresh_running = false;
        match result {
            Ok(quotes) => {
                for quote in quotes {
                    self.prices.update(quote);
                }
                self.deps.bus.publish(EngineEvent::Instruments);
                let waiting = self.plan.picks.iter().any(|pick| matches!(pick.readiness, Readiness::Waiting { .. }));
                if waiting {
                    self.sync(Uuid::new_v4()).await;
                }
            }
            // A refusal of an earlier login says nothing about this one, and must not count as its end (rule K4).
            Err(XtsError::SessionEnded { description, .. })
                if self.session.as_ref().is_some_and(|session| session.token.expose() == token.expose()) =>
            {
                self.session_ended(&description, Uuid::new_v4()).await
            }
            Err(e) => {
                tracing::warn!(event = "market_data.spot_refresh_failed", error = %e, "Could not refresh the spot prices");
            }
        }
    }
}

fn saving_failed(error: &sqlx::Error, trace_id: Uuid) -> Problem {
    tracing::error!(event = "instrument.save_failed", trace_id = %trace_id.simple(), error = %error, "Could not save the pick");
    Problem::new(
        503,
        "instruments.not_saved",
        format!("Could not save the change: {}. Nothing changed.", crate::platform::db::describe(error)),
        trace_id,
    )
}
