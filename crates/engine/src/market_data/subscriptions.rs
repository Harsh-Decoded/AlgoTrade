//! Picks and subscriptions (rules I1-I3, P4 and P5; PICK 2 and 3). The plan says what streams; this subscribes it,
//! one instrument at a time and never half a window: if XTS refuses part of an instrument's window, the part already
//! subscribed is taken back and the instrument is not ready.

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use uuid::Uuid;

use domain::instruments::{InstrumentKey, PickedStream, SubscriptionBudget, check_instrument, subscription_need};
use domain::strike::PLAN_STRIKE_WINDOW_PERCENT;

use super::plan::{refusal, spot_ref};
use super::service::Service;
use super::status::Readiness;
use super::words;
use crate::brokers::xts::InstrumentRef;
use crate::brokers::xts::quotes::Touchline;
use crate::brokers::xts::rest::{BATCH, XtsError};
use crate::events::EngineEvent;
use crate::instruments::picks;
use crate::problem::Problem;
use crate::runs::store::Using;

/// The Instruments screen's spot prices are refreshed at most this often.
const SPOT_REFRESH_EVERY: jiff::SignedDuration = jiff::SignedDuration::from_secs(60);

/// Why a group of subscriptions did not go through.
enum GroupFailure {
    SessionEnded(String),
    Refused(String),
}

impl Service {
    /// Brings the subscriptions in line with the plan: what is no longer wanted is unsubscribed, the header spots and
    /// then each picked instrument, oldest pick first, are subscribed. With `restore` (after the stream reconnects,
    /// rule K5) everything wanted is sent again, also what XTS should still hold. Without a session it only plans.
    pub async fn sync(&mut self, trace_id: Uuid, restore: bool) {
        // A second round when a subscription brought a spot price that a waiting pick needed for its window.
        for round in 0..2 {
            self.replan();
            let Some(session) = self.session.clone() else { return };
            let wanted = self.plan.wanted();
            let unwanted: Vec<InstrumentRef> = self.subscribed.difference(&wanted).copied().collect();
            for batch in unwanted.chunks(BATCH) {
                match session.client.unsubscribe(&session.token, batch).await {
                    Ok(remaining) => {
                        for instrument in batch {
                            self.subscribed.remove(instrument);
                        }
                        self.learn_limit(remaining);
                    }
                    Err(XtsError::SessionEnded { description, .. }) => {
                        return self.session_ended(&description, trace_id).await;
                    }
                    Err(e) => {
                        tracing::warn!(event = "market_data.unsubscribe_failed", trace_id = %trace_id.simple(), error = %e, "Could not unsubscribe; tried again at the next change");
                    }
                }
            }
            let resend = restore && round == 0;
            let header = self.missing(&self.plan.header.clone(), resend);
            if !header.is_empty()
                && let Err(failure) = self.subscribe_group(&header, trace_id).await
            {
                match failure {
                    GroupFailure::SessionEnded(reason) => return self.session_ended(&reason, trace_id).await,
                    GroupFailure::Refused(reason) => {
                        self.log("market_data.subscribe_failed", &format!("header spots: {reason}"), trace_id).await;
                    }
                }
            }
            // Held contracts next (brief ALG-8 J2): a run must be able to close what it holds.
            let held = self.missing(&self.plan.held.clone(), resend);
            if !held.is_empty() {
                match self.subscribe_group(&held, trace_id).await {
                    Ok(()) => {
                        tracing::info!(event = "market_data.subscribed", trace_id = %trace_id.simple(), subscriptions = held.len(), "Subscribed the strategy runs' held contracts");
                    }
                    Err(GroupFailure::SessionEnded(reason)) => return self.session_ended(&reason, trace_id).await,
                    Err(GroupFailure::Refused(reason)) => {
                        let detail = format!("strategy runs' held contracts: {reason}");
                        self.log("market_data.subscribe_failed", &detail, trace_id).await;
                    }
                }
            }
            let mut spot_arrived = false;
            for index in 0..self.plan.picks.len() {
                let planned = self.plan.picks[index].clone();
                let missing = self.missing(&planned.refs, resend);
                if missing.is_empty() {
                    continue;
                }
                match self.subscribe_group(&missing, trace_id).await {
                    Ok(()) => {
                        let what = words::subscribed_detail(&planned.key.name, planned.refs.len());
                        self.log("market_data.subscribed", &what, trace_id).await;
                        tracing::info!(event = "market_data.subscribed", trace_id = %trace_id.simple(), instrument = %planned.key, subscriptions = missing.len(), "Subscribed");
                        let waiting = matches!(planned.readiness, Readiness::Waiting { .. });
                        spot_arrived |= waiting && self.spot_price(&planned.key).is_some();
                    }
                    Err(GroupFailure::SessionEnded(reason)) => return self.session_ended(&reason, trace_id).await,
                    Err(GroupFailure::Refused(reason)) => {
                        let detail = format!("{}: {reason}", planned.key.name);
                        self.log("market_data.subscribe_failed", &detail, trace_id).await;
                        tracing::warn!(event = "market_data.subscribe_failed", trace_id = %trace_id.simple(), instrument = %planned.key, reason = %reason, "XTS refused the subscriptions; the instrument is not ready");
                        let pick = &mut self.plan.picks[index];
                        pick.refs.clear();
                        pick.readiness =
                            Readiness::NotStreaming { reason: format!("XTS refused its subscriptions: {reason}") };
                    }
                }
            }
            if !spot_arrived {
                break;
            }
        }
    }

    /// The instruments of `refs` to subscribe: all of them when resending, else those not subscribed.
    fn missing(&self, refs: &[InstrumentRef], resend: bool) -> Vec<InstrumentRef> {
        refs.iter().filter(|instrument| resend || !self.subscribed.contains(instrument)).copied().collect()
    }

    /// Subscribes one instrument's group in batches. If a batch is refused, the batches of this group that went
    /// through are unsubscribed again: never half a window (PICK 3).
    async fn subscribe_group(&mut self, refs: &[InstrumentRef], trace_id: Uuid) -> Result<(), GroupFailure> {
        let Some(session) = self.session.clone() else {
            return Err(GroupFailure::Refused("Market Data is not connected".to_owned()));
        };
        let mut added: Vec<InstrumentRef> = Vec::new();
        for batch in refs.chunks(BATCH) {
            match session.client.subscribe(&session.token, batch).await {
                Ok(subscribed) => {
                    for instrument in batch {
                        if self.subscribed.insert(*instrument) {
                            added.push(*instrument);
                        }
                    }
                    for quote in subscribed.quotes {
                        self.prices.update(quote);
                    }
                    self.learn_limit(subscribed.remaining);
                }
                Err(XtsError::SessionEnded { description, .. }) => return Err(GroupFailure::SessionEnded(description)),
                Err(e) => {
                    for batch in added.chunks(BATCH) {
                        match session.client.unsubscribe(&session.token, batch).await {
                            Ok(remaining) => {
                                for instrument in batch {
                                    self.subscribed.remove(instrument);
                                }
                                self.learn_limit(remaining);
                            }
                            Err(undo) => {
                                tracing::warn!(event = "market_data.unsubscribe_failed", trace_id = %trace_id.simple(), error = %undo, "Could not take back part of a refused window; tried again at the next change");
                            }
                        }
                    }
                    return Err(GroupFailure::Refused(e.to_string()));
                }
            }
        }
        Ok(())
    }

    /// XTS reports how many subscriptions are left after each change: with what is subscribed, that is the key's
    /// limit (rule P5).
    fn learn_limit(&mut self, remaining: Option<u32>) {
        if let Some(remaining) = remaining {
            let in_use = u32::try_from(self.subscribed.len()).unwrap_or(u32::MAX);
            let limit = remaining.saturating_add(in_use);
            if self.limit != Some(limit) {
                tracing::info!(
                    event = "market_data.subscription_limit",
                    limit,
                    "The Market Data key's subscription limit"
                );
                self.limit = Some(limit);
            }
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
        self.sync(trace_id, false).await;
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
        self.sync(trace_id, false).await;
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
            let _ = notices.send(super::service::Notice::SpotsRefreshed { result });
        });
    }

    pub async fn on_spots_refreshed(&mut self, result: Result<Vec<Touchline>, XtsError>) {
        self.spot_refresh_running = false;
        match result {
            Ok(quotes) => {
                for quote in quotes {
                    self.prices.update(quote);
                }
                self.deps.bus.publish(EngineEvent::Instruments);
                let waiting = self.plan.picks.iter().any(|pick| matches!(pick.readiness, Readiness::Waiting { .. }));
                if waiting {
                    self.sync(Uuid::new_v4(), false).await;
                }
            }
            Err(XtsError::SessionEnded { description, .. }) => self.session_ended(&description, Uuid::new_v4()).await,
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
