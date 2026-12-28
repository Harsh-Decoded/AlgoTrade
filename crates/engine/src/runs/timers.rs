//! What the runs do every second (brief ALG-8 D1 to D8, E4, E6, G1, G2; PICK 16, 17, 20, 30, 31, 39, 40): max loss,
//! the missing-signal watch, the 09:15 match of a kept message, the hedge sale, the roll, the hedge buy, the orders a
//! waiting run could not send yet, the minute match with the paper ledger, at 15:30 the expiry settlement and at 15:45
//! the day's P&L snapshot (brief ALG-24). At start-up, before any message, each run's record is matched with the paper ledger.

use std::collections::BTreeMap;

use domain::market_time::{MARKET_CLOSE, MarketMoment, SPOT_CLOSE, ist_timestamp};
use domain::orders::OrderSide;
use domain::paper::intrinsic_value;
use domain::risk::{MaxLossCheck, OpenProfitLoss, check_max_loss};
use domain::run::{Attention, Legs, Operation, RunEvent, RunStatus, Step};
use domain::side::Direction;
use domain::trades::FillRole;
use domain::watch::{SignalWatch, check_signals};
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

use super::cards::LastMatch;
use super::ledger;
use super::record::Extras;
use super::service::{Service, Trigger, Why};
use super::store::{self, DecisionRow, MatchRow};
use super::trades;
use crate::brokers::paper::{self, Fill, Line};
use crate::events::EngineEvent;
use crate::platform::config::TradingMode;

/// How long lines that expired today wait for a spot price to be settled at: the app may just have been opened, and
/// Market Data needs its login, the instrument list and the first prices.
const SETTLEMENT_WAITS: jiff::SignedDuration = jiff::SignedDuration::from_mins(5);

impl Service {
    /// Every second (PICK 16), at `moment`.
    pub(super) async fn on_tick(&mut self, moment: &MarketMoment) {
        if moment.date != self.snapshots_day {
            self.reload_snapshots(moment.date).await;
        }
        for index in 0..self.runs.len() {
            if self.runs[index].dirty {
                self.save(index, None, false, None).await;
            }
            self.settle_expired(index, moment).await;
            self.retry_restart(index);
            self.send_waiting_step(index);
            self.tick_run(index, moment).await;
        }
        self.minute_match(moment).await;
        self.match_with_broker(moment);
        self.take_missed_snapshots(moment).await;
    }

    /// Rule A11, D7: a step that could not go out while the run waited (or whose decision number or intent could not
    /// be written) goes out as soon as it can.
    fn send_waiting_step(&mut self, index: usize) {
        let entry = &self.runs[index];
        if entry.stepping || entry.preparing.is_some() {
            return;
        }
        if let Some(step) = entry.record.run.current_step() {
            let run_id = entry.run_id();
            self.followups.push_back(super::service::FollowUp::Dispatch { run_id, step });
        }
    }

    /// Modify's restart, when its first try could not save the settings.
    fn retry_restart(&mut self, index: usize) {
        let entry = &self.runs[index];
        if entry.record.run.is_ready_to_restart() && entry.extras().pending_settings.is_some() && !entry.stepping {
            let run_id = entry.run_id();
            self.followups.push_back(super::service::FollowUp::Restart { run_id });
        }
    }

    async fn tick_run(&mut self, index: usize, moment: &MarketMoment) {
        let status = self.runs[index].record.run.status();
        if matches!(status, RunStatus::Stopped(_)) || self.runs[index].record.run.attention().is_some() {
            // F4: a run that needs attention keeps its timers off until its positions are checked.
            self.runs[index].late = false;
            return;
        }
        self.check_lot_size(index).await;
        if !moment.is_trading_day {
            return;
        }
        let open = self.open_profit_loss(index);
        self.check_pnl_known(index, open, moment);
        if moment.is_market_open() && self.check_max_loss(index, open).await {
            return;
        }
        if moment.is_market_open() && self.check_watch(index, moment).await {
            return;
        }
        if self.runs[index].preparing.is_some() || self.runs[index].stepping {
            return;
        }
        // D7: the timed actions wait while the run cannot send (rule A11), and run as soon as it can, until 15:30.
        if self.waits_for(&self.runs[index].settings, moment).is_some() {
            return;
        }
        self.match_kept_message(index, moment).await;
        self.sell_hedge(index, moment).await;
        self.roll(index, moment).await;
        self.buy_hedge(index, moment).await;
    }

    /// The run's open P&L now (rule E1).
    fn open_profit_loss(&self, index: usize) -> OpenProfitLoss {
        let lines = self.ledger.open_lines_of(self.runs[index].run_id());
        ledger::open_profit_loss_of(&lines, self.deps.market_data.prices(), self.market.data_down)
    }

    /// E6 (PICK 21): one alert when a held contract has no price, or Market Data is down.
    fn check_pnl_known(&mut self, index: usize, open: OpenProfitLoss, moment: &MarketMoment) {
        let unknown = open == OpenProfitLoss::Unknown;
        let entry = &mut self.runs[index];
        let was_unknown = entry.pnl_unknown;
        entry.pnl_unknown = unknown;
        if unknown && !was_unknown && moment.is_market_open() {
            tracing::warn!(event = "run.pnl_unknown", run_id = %entry.run_id(), "P&L unknown: a held contract has no price, or Market Data is down");
            let text = "A held contract has had no price, or Market Data is down. Nothing new opens and max loss cannot act until prices come back.".to_owned();
            self.notify(index, "pnl_unknown", "P&L unknown", text);
        }
    }

    /// D6: max loss, every second on the latest prices; never on a guess. Returns whether the run is now squaring off.
    async fn check_max_loss(&mut self, index: usize, open: OpenProfitLoss) -> bool {
        let entry = &self.runs[index];
        let booked = self.booked_since_start(entry);
        if check_max_loss(entry.settings.max_loss, booked, open) != MaxLossCheck::Reached {
            return false;
        }
        let t = entry.record.run.on_max_loss_reached();
        if matches!(t.event, RunEvent::NothingToDo(_)) {
            return false;
        }
        let Some(why) = self.record_decision(index, "timer", "max_loss", ("square_off", "max_loss")).await else {
            return false;
        };
        if self.runs[index].preparing.is_some() {
            self.cancel_preparation(index, "max_loss").await;
        }
        let loss = match open {
            OpenProfitLoss::Known(open) => -(booked + open),
            OpenProfitLoss::Unknown => Decimal::ZERO,
        };
        tracing::warn!(event = "run.max_loss_reached", run_id = %self.runs[index].run_id(), loss = %loss, "Max loss reached: squaring off everything and stopping");
        let t = self.runs[index].record.run.on_max_loss_reached();
        self.apply(index, t, why.with(json!({ "loss": loss.round_dp(2) }))).await;
        true
    }

    /// D5: the missing-signal watch, every second until 15:30 while the run follows its messages. Returns whether
    /// the run is now squaring off.
    async fn check_watch(&mut self, index: usize, moment: &MarketMoment) -> bool {
        let entry = &self.runs[index];
        if entry.record.run.status() != RunStatus::Following {
            self.runs[index].late = false;
            return false;
        }
        let extras = entry.extras();
        let since = extras.watching_since.unwrap_or(entry.settings.started_at);
        let last = extras.last_message.as_ref().map(|message| message.received_at);
        match check_signals(last, since, moment, &entry.settings.watch) {
            SignalWatch::MarketClosed | SignalWatch::OnTime => {
                self.runs[index].late = false;
                false
            }
            SignalWatch::Late { since } => {
                if !self.runs[index].late {
                    self.runs[index].late = true;
                    let why = Why::new(None, Uuid::new_v4()).with(json!({ "late_since": since }));
                    self.note(index, "run.signals_late", Some("signals_late"), why).await;
                    let text = format!(
                        "No message since {}: the light is red, nothing new opens and the position is kept.",
                        crate::market_data::words::ist_time(last.unwrap_or(since))
                    );
                    self.notify(index, "signals_late", "signals late", text);
                }
                false
            }
            SignalWatch::SquareOffDue { since } => {
                let t = self.runs[index].record.run.on_signals_missing();
                if matches!(t.event, RunEvent::NothingToDo(_)) {
                    return false;
                }
                let Some(why) =
                    self.record_decision(index, "timer", "signals_missing", ("square_off", "signals_missing")).await
                else {
                    return false;
                };
                if self.runs[index].preparing.is_some() {
                    self.cancel_preparation(index, "signals_missing").await;
                }
                self.runs[index].late = false;
                let t = self.runs[index].record.run.on_signals_missing();
                self.apply(index, t, why.with(json!({ "missing_since": since }))).await;
                true
            }
        }
    }

    /// D1, B5: a message kept while the market was closed is matched at 09:15, waiting for fresh prices as in C4. It
    /// gets its own decision number; the message's is in the details.
    async fn match_kept_message(&mut self, index: usize, moment: &MarketMoment) {
        let Some(kept) = self.runs[index].extras().kept_message.clone() else {
            return;
        };
        if !moment.is_spot_open() || self.runs[index].is_busy() {
            return;
        }
        let Some(side) = record_side(&kept.side) else {
            self.runs[index].record.extras.kept_message = None;
            return;
        };
        let Some(why) = self.record_decision_pending(index).await else {
            return;
        };
        let decision_id = why.decision_id.unwrap_or_default();
        let trigger = Trigger::Message { side, alert_id: Some(kept.alert_id) };
        // I3: the last message may have been kept because its change was not made; this is its next try.
        self.runs[index].record.extras.not_placed_at = None;
        let decision = self.decide_side(index, &trigger, moment, decision_id, why.trace_id, None).await;
        self.runs[index].record.extras.kept_message = None;
        let entry = &self.runs[index];
        let row = DecisionRow {
            decision_id,
            run_id: entry.run_id(),
            trigger: "timer",
            alert_id: None,
            held: entry.record.run.state().as_str(),
            asked: side.as_str().to_owned(),
            action: decision.action(),
            reason: decision.reason(),
            decided_at: self.now(),
            latency_us: None,
            mode: entry.settings.mode,
            trace_id: why.trace_id,
        };
        tracing::info!(event = "run.decided", run_id = %row.run_id, decision_id, kept_decision_id = kept.decision_id, action = row.action, reason = row.reason, mode = row.mode.as_str(), "The kept message matched at the open");
        self.write_decision(&row).await;
        self.save(index, None, false, None).await;
    }

    /// A decision number for a decision written once it is known (the kept message's).
    async fn record_decision_pending(&self, index: usize) -> Option<Why> {
        match store::next_decision_id(&self.deps.pool).await {
            Ok(decision_id) => Some(Why::new(Some(decision_id), Uuid::new_v4())),
            Err(e) => {
                tracing::error!(event = "run.decision_not_written", run_id = %self.runs[index].run_id(), error = %e, "No decision number");
                None
            }
        }
    }

    /// D2: last night's hedge is sold at the sell time, also while paused.
    async fn sell_hedge(&mut self, index: usize, moment: &MarketMoment) {
        let entry = &self.runs[index];
        let t = entry.record.run.on_hedge_sell_time(moment, &entry.settings.hedge);
        if matches!(t.event, RunEvent::NothingToDo(_)) {
            return;
        }
        let Some(why) = self.record_decision(index, "timer", "hedge_sell_time", ("sell_hedge", "hedge_sale_due")).await
        else {
            return;
        };
        let t = self.runs[index].record.run.on_hedge_sell_time(moment, &self.runs[index].settings.hedge);
        self.apply(index, t, why).await;
    }

    /// D3: on expiry day at the roll time a position still in the expiring contract rolls to the next expiry, its new
    /// strike chosen before the old legs are squared off (C5). While rolls are stopped it is only squared off (PICK
    /// 39); a roll not placed waits for the run's next message (PICK 40).
    async fn roll(&mut self, index: usize, moment: &MarketMoment) {
        let entry = &self.runs[index];
        if entry.extras().roll_waits_for_message {
            return;
        }
        let t = entry.record.run.on_roll_time(moment, entry.settings.roll_at, self.switch.gate);
        let RunEvent::Started(operation) = t.event else {
            return;
        };
        let reason = if matches!(operation, Operation::Roll(_)) { "roll_due" } else { "rolls_stopped" };
        let Some(why) = self.record_decision(index, "timer", "roll_time", (operation.as_str(), reason)).await else {
            return;
        };
        match super::service::opening_of(&t) {
            Some(kind) => {
                let decision_id = why.decision_id.unwrap_or_default();
                self.runs[index].op_started = Some(std::time::Instant::now());
                self.start_preparation(index, Trigger::RollTime, kind, moment.at, decision_id, why.trace_id).await;
            }
            None => self.apply(index, t, why).await,
        }
    }

    /// D4: from the buy time a run holding a position without a hedge buys one; a hedge buy not placed waits for the
    /// run's next message.
    async fn buy_hedge(&mut self, index: usize, moment: &MarketMoment) {
        let entry = &self.runs[index];
        if entry.extras().hedge_buy_waits_for_message {
            return;
        }
        let t = entry.record.run.on_hedge_buy_time(moment, &entry.settings.hedge, self.switch.gate);
        if !matches!(t.event, RunEvent::Started(Operation::BuyHedge)) {
            return;
        }
        let Some(kind) = super::service::opening_of(&t) else {
            return;
        };
        let Some(why) = self.record_decision(index, "timer", "hedge_buy_time", ("buy_hedge", "hedge_buy_due")).await
        else {
            return;
        };
        let decision_id = why.decision_id.unwrap_or_default();
        self.runs[index].op_started = Some(std::time::Instant::now());
        self.start_preparation(index, Trigger::HedgeBuyTime, kind, moment.at, decision_id, why.trace_id).await;
    }

    /// A4: a changed lot size keeps the run's lots, changes its units and alerts.
    async fn check_lot_size(&mut self, index: usize) {
        let Some(lot_size) = self.lot_size_of(&self.runs[index]) else {
            return;
        };
        let seen = self.runs[index].extras().lot_size_seen;
        if seen == Some(lot_size) {
            return;
        }
        self.runs[index].record.extras.lot_size_seen = Some(lot_size);
        let Some(before) = seen else {
            self.runs[index].dirty = true;
            return;
        };
        let lots = self.runs[index].settings.lots;
        let why = Why::new(None, Uuid::new_v4())
            .with(json!({ "lot_size_before": before, "lot_size": lot_size, "lots": lots }));
        self.note(index, "run.lot_size_changed", None, why).await;
        let text = format!(
            "The lot size changed from {before} to {lot_size}. The run keeps {}: its new trades are {} units.",
            super::words::lots_words(u64::from(lots)),
            crate::market_data::words::indian(usize::try_from(lot_size.saturating_mul(lots)).unwrap_or(usize::MAX))
        );
        self.notify(index, "lot_size_changed", "lot size changed", text);
    }

    /// G2 (PICK 31): every minute in market hours, each run's record is matched with the paper ledger's lines as the
    /// database holds them; every result is stored. Runs with orders out, stopped or needing attention are left for
    /// the next minute.
    async fn minute_match(&mut self, moment: &MarketMoment) {
        if !moment.is_market_open() {
            return;
        }
        let second = moment.at.as_second();
        let minute = Timestamp::from_second(second - second.rem_euclid(60)).unwrap_or(moment.at);
        if self.matched_minute == Some(minute) {
            return;
        }
        self.matched_minute = Some(minute);
        let checked: Vec<usize> = (0..self.runs.len())
            .filter(|index| {
                let entry = &self.runs[*index];
                let run = &entry.record.run;
                !matches!(run.status(), RunStatus::Stopped(_))
                    && run.attention().is_none()
                    && run.operation().is_none()
                    && entry.preparing.is_none()
                    && !entry.stepping
            })
            .collect();
        if checked.is_empty() {
            return;
        }
        let run_ids: Vec<Uuid> = checked.iter().map(|index| self.runs[*index].run_id()).collect();
        let fills = match super::trades::read_all_fills(&self.deps.pool, &run_ids).await {
            Ok(fills) => fills,
            Err(e) => {
                tracing::warn!(event = "match.not_done", error = %e, "The minute match could not read the runs' fills");
                return;
            }
        };
        let lines = paper::lines_from(&fills);
        let trace_id = Uuid::new_v4();
        let mut rows = Vec::with_capacity(checked.len());
        let mut mismatched = Vec::new();
        for index in checked {
            let entry = &self.runs[index];
            let run_id = entry.run_id();
            let actual = held_units(lines.iter().filter(|line| line.run_id == run_id));
            let row = match_row(moment.at, "minute", run_id, &entry.record, &actual, entry.settings.mode, trace_id);
            if !row.matched {
                tracing::warn!(event = "match.mismatch", run_id = %run_id, detail = %row.detail.clone().unwrap_or(serde_json::Value::Null), "The run's record and the paper ledger differ");
                mismatched.push((index, row.detail.clone().unwrap_or(Value::Null)));
            }
            rows.push(row);
        }
        self.write_match_rows(&rows).await;
        self.last_match = LastMatch::of(&rows);
        tracing::info!(event = "match.done", runs = rows.len(), mismatches = mismatched.len(), trace_id = %trace_id.simple(), "Minute match with the paper ledger");
        for (index, detail) in mismatched {
            self.cannot_tell(index, Attention::RecordNotMatched, "match", detail).await;
        }
    }

    async fn write_match_rows(&self, rows: &[MatchRow]) {
        let result = match self.deps.pool.acquire().await {
            Ok(mut conn) => store::write_matches(&mut conn, rows).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::error!(event = "match.not_written", error = %e, "Could not store the match results");
        }
    }

    /// The run cannot tell what it holds (G1, G2, D8): it needs attention and alerts, never a guess.
    pub(super) async fn cannot_tell(
        &mut self,
        index: usize,
        attention: Attention,
        trigger: &'static str,
        detail: Value,
    ) {
        if self.runs[index].preparing.is_some() {
            self.cancel_preparation(index, attention.as_str()).await;
        }
        let why = match self.record_decision(index, trigger, trigger, ("no_action", attention.as_str())).await {
            Some(why) => why,
            None => Why::new(None, Uuid::new_v4()),
        };
        let t = self.runs[index].record.run.on_cannot_tell(attention);
        self.apply(index, t, why.with(detail)).await;
    }

    /// G1 (PICK 30): at start-up, before any message is acted on, each run's saved record is matched with the paper
    /// ledger. Orders out when the app stopped, or a mismatch: Needs attention and an alert.
    pub(super) async fn start_up_match(&mut self) {
        let now = self.now();
        let trace_id = Uuid::new_v4();
        let mut rows = Vec::new();
        let mut attention = Vec::new();
        // Brief ALG-9 E1: a live order written but never finished (filled, cancelled, rejected, not sent, not found)
        // was out when the app stopped. If they cannot be read, every live run is treated as having one: never a guess.
        let live_orders_out = match super::live::runs_with_orders_out(&self.deps.pool).await {
            Ok(runs) => Some(runs),
            Err(e) => {
                tracing::error!(event = "match.not_done", mode = "live", error = %e, "Could not read which live runs had orders out at the stop");
                None
            }
        };
        for index in 0..self.runs.len() {
            let entry = &self.runs[index];
            if entry.record.run.attention().is_some() {
                continue;
            }
            let run_id = entry.run_id();
            let actual = held_units(self.ledger.open_lines_of(run_id).into_iter());
            let mut row = match_row(now, "start_up", run_id, &entry.record, &actual, entry.settings.mode, trace_id);
            let live_order_out = entry.settings.mode.is_live()
                && !matches!(entry.record.run.status(), RunStatus::Stopped(_))
                && live_orders_out.as_ref().is_none_or(|runs| runs.contains(&run_id));
            if live_order_out && entry.record.run.operation().is_none() {
                row.matched = false;
                let detail = json!({ "orders_out": "live_order", "known": live_orders_out.is_some() });
                row.detail = Some(detail.clone());
                attention.push((index, Attention::OrdersOutAtRestart, detail));
            } else if let Some(operation) = entry.record.run.operation() {
                row.matched = false;
                let detail = json!({ "orders_out": operation.as_str(), "step": entry.record.run.current_step().map(Step::as_str) });
                row.detail = Some(detail.clone());
                attention.push((index, Attention::OrdersOutAtRestart, detail));
            } else if !row.matched {
                attention.push((index, Attention::RecordNotMatched, row.detail.clone().unwrap_or(Value::Null)));
            }
            rows.push(row);
        }
        self.write_match_rows(&rows).await;
        if !rows.is_empty() {
            self.last_match = LastMatch::of(&rows);
        }
        tracing::info!(
            event = "match.done",
            kind = "start_up",
            runs = rows.len(),
            mismatches = attention.len(),
            "Start-up match with the paper ledger"
        );
        for (index, what, detail) in attention {
            tracing::warn!(event = "match.mismatch", run_id = %self.runs[index].run_id(), attention = what.as_str(), "At start-up the run's record cannot be trusted");
            self.cannot_tell(index, what, "start_up", detail).await;
        }
    }

    /// E4 at start-up: a close the app missed is snapshotted as soon as the P&L is known.
    pub(super) async fn start_up_snapshots(&mut self) {
        let moment = self.moment();
        self.take_missed_snapshots(&moment).await;
    }

    async fn reload_snapshots(&mut self, day: Date) {
        match store::snapshots(&self.deps.pool, day).await {
            Ok(snapshots) => {
                self.snapshots = snapshots;
                self.snapshots_day = day;
            }
            Err(e) => {
                tracing::warn!(event = "run.snapshots_unreadable", error = %e, "Could not read the P&L snapshots")
            }
        }
    }

    /// 15:30 on a trading day, where a contract that expires that day stops trading (brief ALG-24 N6): the run's lines
    /// still open in one are settled (D8), once the orders under way at 15:30 are in.
    async fn settle_expired(&mut self, index: usize, moment: &MarketMoment) {
        let entry = &self.runs[index];
        let done = entry.expiry_done_on == Some(moment.date);
        if !moment.is_trading_day || moment.time < SPOT_CLOSE || entry.stepping || done {
            return;
        }
        let run_id = entry.run_id();
        let lines: Vec<Line> =
            self.ledger.open_lines_of(run_id).into_iter().filter(|line| line.expiry == moment.date).cloned().collect();
        if lines.is_empty() || self.settle(index, &lines).await {
            self.runs[index].expiry_done_on = Some(moment.date);
            self.runs[index].settlement_waits_since = None;
        }
    }

    /// D8 (PICK 17): paper lines still open at 15:30 in a contract that expires that day (only after a failed roll) are
    /// settled at their intrinsic value from the last spot price and booked; the run then needs attention. Returns
    /// whether that is done with: it is tried again at the next tick while it could not be written, and for some minutes
    /// while there is no spot price yet, as right after the app is opened.
    async fn settle(&mut self, index: usize, lines: &[Line]) -> bool {
        let run_id = self.runs[index].run_id();
        if self.runs[index].settings.mode.is_live() {
            // Brief ALG-9 C14 (PICK 108): the exchange settles a live leg; the app books nothing and never guesses.
            let names: Vec<String> = lines
                .iter()
                .map(|line| super::cards::line_name(&self.runs[index].settings.instrument.name, line))
                .collect();
            let text = format!(
                "{} still open at 15:30 on its expiry day is left to the exchange’s settlement. Check positions puts the record right afterwards.",
                names.join(" and ")
            );
            tracing::warn!(event = "live.left_to_settlement", mode = "live", run_id = %run_id, lines = lines.len(), "A live leg was open at 15:30 on its expiry day");
            self.notify(index, "left_to_settlement", "left to the exchange’s settlement", text);
            let detail =
                json!({ "expired_lines": names, "settled": false, "why": "left to the exchange's settlement" });
            self.cannot_tell(index, Attention::LeftToSettlement, "timer", detail).await;
            return true;
        }
        let account_id = self.runs[index].settings.account_id;
        let (Some(spot), Some(period)) = (self.spot_of(index), self.periods.get(&account_id).cloned()) else {
            let now = self.now();
            let since = *self.runs[index].settlement_waits_since.get_or_insert(now);
            if now.duration_since(since) < SETTLEMENT_WAITS {
                return false;
            }
            // The specific alert goes first: the one for needing attention then falls in the same 10 minutes (I6).
            let text = "A line expired today and could not be settled: there is no spot price. Open Check positions on the run.";
            self.notify(index, "settled_at_expiry", "expiry not settled", text.to_owned());
            let detail =
                json!({ "expired_lines": lines.len(), "settled": false, "why": "no spot price or paper money" });
            self.cannot_tell(index, Attention::SettledAtExpiry, "timer", detail).await;
            return true;
        };
        let Some(why) =
            self.record_decision(index, "timer", "expiry_settlement", ("no_action", "settled_at_expiry")).await
        else {
            return false;
        };
        let now = self.now();
        let fills: Vec<Fill> = lines
            .iter()
            .map(|line| Fill {
                fill_id: Uuid::new_v4(),
                kind: "expiry_settlement",
                order_id: None,
                run_id,
                decision_id: why.decision_id.unwrap_or_default(),
                account_id,
                period_id: period.period_id,
                segment: line.segment,
                instrument_id: line.instrument_id,
                symbol: line.symbol.clone(),
                expiry: line.expiry,
                strike: line.strike,
                option: line.option,
                side: if line.units > 0 { OrderSide::Sell } else { OrderSide::Buy },
                units: u32::try_from(line.units.unsigned_abs()).unwrap_or(u32::MAX),
                lot_size: line.lot_size,
                price: intrinsic_value(line.option, line.strike, spot).round_dp(2),
                quote_at: None,
                spot: Some(spot),
                filled_at: now,
            })
            .collect();
        let written: Result<(), sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            for fill in &fills {
                paper::write_fill(&mut tx, fill, why.trace_id).await?;
            }
            tx.commit().await
        }
        .await;
        if let Err(e) = written {
            tracing::error!(event = "paper.settlement_not_written", run_id = %run_id, error = %e, "Could not write the expiry settlement");
            return false;
        }
        if self.runs[index].preparing.is_some() {
            self.cancel_preparation(index, "settled_at_expiry").await;
        }
        self.deps.bus.publish(EngineEvent::Records);
        let mut settled = Vec::new();
        let run_trades = self.trades.entry(run_id).or_default();
        for fill in &fills {
            self.ledger.apply(fill);
            run_trades.apply(&trades::trade_fill(fill, FillRole::Settles));
            tracing::warn!(event = "paper.settled_at_expiry", run_id = %run_id, symbol = %fill.symbol, units = fill.units, price = %fill.price, spot = %spot, "Settled at expiry");
            settled.push(
                json!({ "symbol": fill.symbol, "side": fill.side.as_str(), "units": fill.units, "price": fill.price }),
            );
        }
        let text = format!(
            "{} line(s) open at 15:30 on their expiry day were settled at their intrinsic value from spot {}. Open Check positions on the run.",
            fills.len(),
            spot.round_dp(2)
        );
        self.notify(index, "settled_at_expiry", "settled at expiry", text);
        let t = self.runs[index].record.run.on_cannot_tell(Attention::SettledAtExpiry);
        let details = json!({ "spot": spot, "settled": settled });
        self.apply(index, t, why.with(details)).await;
        true
    }

    /// E4 (PICK 20): each run's P&L since start at the last close (taken at 15:45, or as soon as it is known after a
    /// start-up that missed it).
    async fn take_missed_snapshots(&mut self, moment: &MarketMoment) {
        let calendar = &self.deps.calendar.trading;
        let after_close = moment.is_trading_day && moment.time >= MARKET_CLOSE;
        let close_day = if after_close { moment.date } else { calendar.previous_trading_day(moment.date) };
        let close_at = ist_timestamp(close_day, MARKET_CLOSE);
        let day_start = ist_timestamp(close_day, jiff::civil::Time::midnight());
        let kind =
            if after_close && moment.at < close_at + jiff::SignedDuration::from_mins(5) { "close" } else { "start_up" };
        for index in 0..self.runs.len() {
            let entry = &self.runs[index];
            let run_id = entry.run_id();
            let eligible =
                entry.settings.started_at < close_at && entry.settings.stopped_at.is_none_or(|at| at >= day_start);
            let snapshots = self.snapshots.get(&run_id).copied().unwrap_or_default();
            let taken = if close_day == self.snapshots_day {
                snapshots.today_taken
            } else {
                snapshots.last_close.is_some_and(|snapshot| snapshot.trading_day >= close_day)
            };
            if !eligible || taken {
                continue;
            }
            let OpenProfitLoss::Known(open) = self.open_profit_loss(index) else {
                continue;
            };
            let since_start = self.booked_since_start(&self.runs[index]) + open;
            let result = match self.deps.pool.acquire().await {
                Ok(mut conn) => {
                    store::write_snapshot(&mut conn, run_id, close_day, Some(since_start), kind, moment.at).await
                }
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                tracing::warn!(event = "run.snapshot_not_written", run_id = %run_id, error = %e, "Could not store the P&L snapshot");
                continue;
            }
            let record = self.snapshots.entry(run_id).or_default();
            if close_day == self.snapshots_day {
                record.today_taken = true;
            } else {
                record.last_close =
                    Some(store::Snapshot { trading_day: close_day, since_start: Some(since_start.round_dp(2)) });
            }
            tracing::info!(event = "run.snapshot", run_id = %run_id, day = %close_day, kind, since_start = %since_start.round_dp(2), "P&L snapshot");
        }
    }
}

/// The side a kept message asked for.
fn record_side(text: &str) -> Option<domain::side::Side> {
    domain::side::Side::parse(text).ok()
}

/// Signed units by contract from open lines.
fn held_units<'a>(lines: impl Iterator<Item = &'a Line>) -> BTreeMap<u64, i64> {
    let mut units = BTreeMap::new();
    for line in lines {
        if line.units != 0 {
            *units.entry(line.instrument_id).or_insert(0) += line.units;
        }
    }
    units
}

/// What the record says the ledger should hold, by contract: the legs (bought and sold) and the hedge (bought).
/// `Err` when the rules' state and the contracts kept beside it disagree.
fn expected_units(record: &super::record::RunRecord) -> Result<BTreeMap<u64, i64>, &'static str> {
    let extras: &Extras = &record.extras;
    let mut units = BTreeMap::new();
    match (record.run.legs(), &extras.legs) {
        (Legs::None, None) => {}
        (Legs::Held { direction, .. }, Some(legs)) => {
            let held = i64::from(legs.units);
            let (call, put) = match direction {
                Direction::Long => (held, -held),
                Direction::Short => (-held, held),
            };
            *units.entry(legs.call.instrument_id).or_insert(0) += call;
            *units.entry(legs.put.instrument_id).or_insert(0) += put;
        }
        _ => return Err("the record’s legs and their contracts disagree"),
    }
    match (record.run.hedge().is_held(), &extras.hedge) {
        (false, None) => {}
        (true, Some(hedge)) => *units.entry(hedge.contract.instrument_id).or_insert(0) += i64::from(hedge.units),
        _ => return Err("the record’s hedge and its contract disagree"),
    }
    units.retain(|_, held| *held != 0);
    Ok(units)
}

fn match_row(
    at: Timestamp,
    kind: &'static str,
    run_id: Uuid,
    record: &super::record::RunRecord,
    actual: &BTreeMap<u64, i64>,
    mode: TradingMode,
    trace_id: Uuid,
) -> MatchRow {
    let expected = expected_units(record);
    let matched = expected.as_ref().is_ok_and(|expected| expected == actual);
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    let detail = (!matched).then(|| {
        let lines = |units: &BTreeMap<u64, i64>| {
            units.iter().map(|(id, held)| json!({ "instrument_id": id, "units": held })).collect::<Vec<_>>()
        };
        match &expected {
            Ok(expected) => json!({ "record": lines(expected), "ledger": lines(actual) }),
            Err(why) => json!({ "record": why, "ledger": lines(actual) }),
        }
    });
    MatchRow {
        at,
        kind,
        run_id,
        matched,
        record_lines: count(expected.as_ref().map_or(0, BTreeMap::len)),
        ledger_lines: count(actual.len()),
        detail,
        mode,
        trace_id,
    }
}

#[cfg(test)]
mod tests {
    use domain::run::Run;
    use jiff::civil::date;
    use rust_decimal_macros::dec;

    use super::super::record::{Contract, HeldHedge, HeldLegs, RunRecord};
    use super::*;

    const PAPER: TradingMode = TradingMode::Paper;

    fn contract(instrument_id: u64, option: &str) -> Contract {
        Contract {
            segment: "NSEFO".to_owned(),
            instrument_id,
            symbol: format!("NIFTY{instrument_id}"),
            expiry: date(2026, 12, 29),
            strike: dec!(24250),
            option: option.to_owned(),
            lot_size: 65,
            freeze_quantity: 1800,
        }
    }

    fn long_record(with_hedge: bool) -> RunRecord {
        let run = Run::restore(domain::run::RunSnapshot {
            status: RunStatus::Following,
            legs: Legs::Held { direction: Direction::Long, expiry: date(2026, 12, 29) },
            hedge: if with_hedge {
                domain::run::Hedge::Held { protects: Direction::Long, bought_on: date(2026, 12, 15) }
            } else {
                domain::run::Hedge::None
            },
            work: None,
            attention: None,
        });
        let extras = Extras {
            legs: Some(HeldLegs {
                call: contract(1, "call"),
                put: contract(2, "put"),
                units: 5005,
                lots: 77,
                margin: Some(dec!(1)),
            }),
            hedge: with_hedge.then(|| HeldHedge {
                contract: contract(3, "put"),
                units: 5005,
                lots: 77,
                margin: Some(dec!(1)),
            }),
            ..Extras::default()
        };
        RunRecord { run, extras }
    }

    #[test]
    fn g2_a_long_with_its_hedge_matches_a_bought_call_a_sold_put_and_a_bought_put() {
        let actual = BTreeMap::from([(1, 5005), (2, -5005), (3, 5005)]);
        let row =
            match_row(Timestamp::UNIX_EPOCH, "minute", Uuid::nil(), &long_record(true), &actual, PAPER, Uuid::nil());
        assert!(row.matched);
        assert_eq!((row.record_lines, row.ledger_lines), (3, 3));
        assert_eq!(row.detail, None);
    }

    #[test]
    fn g2_a_hedge_the_record_does_not_hold_is_a_mismatch_with_detail() {
        let actual = BTreeMap::from([(1, 5005), (2, -5005), (3, 5005)]);
        let row =
            match_row(Timestamp::UNIX_EPOCH, "minute", Uuid::nil(), &long_record(false), &actual, PAPER, Uuid::nil());
        assert!(!row.matched);
        assert_eq!((row.record_lines, row.ledger_lines), (2, 3));
        assert!(row.detail.is_some());
    }

    #[test]
    fn g1_contracts_missing_beside_held_legs_never_match() {
        let mut record = long_record(false);
        record.extras.legs = None;
        let row =
            match_row(Timestamp::UNIX_EPOCH, "start_up", Uuid::nil(), &record, &BTreeMap::new(), PAPER, Uuid::nil());
        assert!(!row.matched);
    }
}
