//! The owner's actions (brief ALG-8 A1 to A13, E9, F1 to F6): Start run, Modify, Pause signals and Resume, Stop &
//! square off, Check positions, Stop new orders and Allow new orders, Square off everything, and each client account's
//! paper money. The screens ask first (rule F7); here each action is checked again against the run as it is now, and
//! its audit entry is written in the same transaction as the change it makes (addendum D.3).

use std::collections::BTreeMap;

use domain::instruments::{InstrumentKey, SubscriptionBudget};
use domain::market_time::{MARKET_CLOSE, MARKET_OPEN, ist_timestamp};
use domain::run::{Hedge, Legs, OrderGate, PauseReason, Run, RunEvent, RunStatus, TimedAction};
use domain::start::StartGate;
use domain::strategy::CandleLength;
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

use super::Command;
use super::record::{Extras, HeldHedge, HeldLegs, KeptMessage, LastMessage, OpenTrade, RunRecord};
use super::service::{Entry, Service, Trigger, Why, answer};
use super::settings::{FieldErrors, PendingSettings, RunForm, RunSettings, check_form, form_instrument};
use super::store::{self, EventRow, RecordRow, Switch};
use super::view::{Holding, PositionsCheck, classify};
use super::words;
use crate::accounts::AccountState;
use crate::audit::{self, Actor, AuditEntry};
use crate::platform::db;
use crate::problem::Problem;

/// E9: paper money is whole rupees above zero, at most ₹10,000 crore (a sanity limit, far above any account).
const MAX_PAPER_MONEY: Decimal = Decimal::from_parts(1_215_752_192, 23, 0, false, 0);

impl Service {
    /// Every action but a message and the stop, which the loop handles itself.
    pub(super) async fn handle_owner(&mut self, command: Command) {
        match command {
            Command::NewRun { form, trace_id, reply } => answer(reply, self.new_run(form, trace_id).await),
            Command::Modify { run_id, form, trace_id, reply } => {
                answer(reply, self.modify_run(run_id, &form, trace_id).await)
            }
            Command::Pause { run_id, trace_id, reply } => answer(reply, self.pause_run(run_id, trace_id).await),
            Command::Resume { run_id, trace_id, reply } => answer(reply, self.resume_run(run_id, trace_id).await),
            Command::StopRun { run_id, trace_id, reply } => answer(reply, self.stop_run(run_id, trace_id).await),
            Command::CheckPositions { run_id, reply } => answer(reply, self.check_positions(run_id).await),
            Command::TakePosition { run_id, trace_id, reply } => {
                answer(reply, self.take_position(run_id, trace_id).await)
            }
            Command::SquareOffLeftovers { run_id, trace_id, reply } => {
                answer(reply, self.square_off_leftovers(run_id, trace_id).await);
            }
            Command::StopNewOrders { hedge_buys_run, rolls_run, trace_id, reply } => {
                answer(reply, self.stop_new_orders(hedge_buys_run, rolls_run, trace_id).await);
            }
            Command::AllowNewOrders { trace_id, reply } => answer(reply, self.allow_new_orders(trace_id).await),
            Command::SquareOffEverything { trace_id, reply } => {
                answer(reply, self.square_off_everything(trace_id).await)
            }
            Command::SetPaperMoney { account_id, money, trace_id, reply } => {
                answer(reply, self.set_paper_money(account_id, &money, trace_id).await);
            }
            Command::NewPeriod { account_id, money, trace_id, reply } => {
                answer(reply, self.new_period(account_id, &money, trace_id).await);
            }
            Command::Message { reply, .. } => answer(reply, Vec::new()),
            Command::Stop { reply } => answer(reply, ()),
        }
    }

    /// Start run (rules A1 to A13): every field checked, the run saved Following and holding nothing with its audit
    /// entry, and, while the market is closed, the strategy's newest message of the last trading day kept for 09:15.
    async fn new_run(&mut self, form: RunForm, trace_id: Uuid) -> Result<Uuid, Problem> {
        let pool = self.deps.pool.clone();
        let mut errors = FieldErrors::default();
        let instrument = form_instrument(&form);
        let facts = match (&instrument, form.strategy_id) {
            (Some(instrument), Some(strategy_id)) => store::strategy_for_run(&pool, strategy_id, instrument)
                .await
                .map_err(|e| unsaved(&e, trace_id, "Could not read the strategy"))?,
            _ => None,
        };
        let candle = facts.as_ref().and_then(|facts| CandleLength::from_minutes(facts.candle_minutes));
        match &facts {
            None if instrument.is_some() => errors.add("strategy_id", "Choose a strategy."),
            Some(facts) if facts.retired => {
                errors.add("strategy_id", "This strategy is retired. Use it again on Strategies first.")
            }
            _ => {}
        }
        let checked = check_form(&form, candle.unwrap_or(CandleLength::One));
        if let Err(field_errors) = &checked {
            for (field, message) in &field_errors.0 {
                errors.add(field, message.clone());
            }
        }
        if let (Some(instrument), Some(facts)) = (&instrument, &facts) {
            if facts.alert_row_id.is_none() {
                errors.add(
                    "instrument",
                    format!("{} has no alert row for {}. Add one on Strategies.", facts.name, instrument.name),
                );
            }
            if !self.is_picked(instrument) {
                errors.add("instrument", format!("{} is not picked. Pick it on Instruments first.", instrument.name));
            }
        }
        let account = self
            .deps
            .accounts
            .status()
            .accounts
            .into_iter()
            .find(|account| Some(account.account_id) == form.account_id);
        match &account {
            None => errors.add("account_id", "Choose a client account."),
            Some(account) if account.state == AccountState::Unlinked => {
                errors
                    .add("account_id", format!("{} is unlinked. Link it again on Client account first.", account.name));
            }
            Some(account) if !self.periods.contains_key(&account.account_id) => {
                errors.add("account_id", format!("Set paper money for {} first, on Paper trading.", account.name));
            }
            Some(_) => {}
        }
        if let Ok(checked) = &checked
            && store::label_taken(&pool, checked.label.as_str(), None)
                .await
                .map_err(|e| unsaved(&e, trace_id, "Could not check the label"))?
        {
            errors.add("label", format!("{} is taken: labels are unique, stopped runs too.", checked.label.as_str()));
        }
        if let Err((needs, free)) = self.subscription_budget_check() {
            errors.add(
                "instrument",
                format!("This run needs {needs} more Market Data subscriptions in the busiest case; {free} are free."),
            );
        }
        let (Ok(checked), Some(facts), Some(account), Some(candle), true) =
            (checked, facts, account, candle, errors.is_empty())
        else {
            return Err(invalid(errors, trace_id));
        };
        let Some(alert_row_id) = facts.alert_row_id else {
            return Err(invalid(errors, trace_id));
        };
        let now = self.now();
        let mut settings = RunSettings {
            run_id: Uuid::new_v4(),
            run_number: 0,
            label: checked.label.as_str().to_owned(),
            strategy_id: checked.strategy_id,
            strategy_name: facts.name,
            candle,
            alert_row_id,
            instrument: checked.instrument,
            account_id: account.account_id,
            account_name: account.name,
            lots: checked.lots,
            max_loss: checked.max_loss,
            start: checked.start,
            watch: checked.watch,
            hedge: checked.hedge,
            roll_at: checked.roll_at,
            started_at: now,
            stopped_at: None,
        };
        let mut extras = Extras { watching_since: Some(now), ..Extras::default() };
        set_start_gate(&mut extras, &settings, now);
        self.keep_newest_message(&mut extras, &settings, now).await;
        let record = RunRecord { run: Run::new(), extras };
        settings.run_number = self.insert_run(&mut settings, &record, trace_id).await?;
        let run_id = settings.run_id;
        tracing::info!(event = "run.started", run_id = %run_id, run_number = settings.run_number, label = %settings.label, mode = "paper", "Strategy run started");
        self.runs.push(Entry {
            settings,
            record,
            revision: 1,
            dirty: false,
            preparing: None,
            stepping: false,
            op_started: None,
            notices: std::collections::HashMap::new(),
            late: false,
            pnl_unknown: false,
        });
        self.changed = true;
        Ok(run_id)
    }

    /// Saves a new run, its first record, its event and its audit entry in one transaction; gives its number.
    async fn insert_run(&self, settings: &mut RunSettings, record: &RunRecord, trace_id: Uuid) -> Result<i32, Problem> {
        let now = settings.started_at;
        let state = record.to_json();
        let result: Result<i32, sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            settings.run_number = store::next_run_number(&mut tx).await?;
            store::insert_run(&mut tx, settings).await?;
            let row = RecordRow {
                status: "following",
                run_state: record.run.state().as_str(),
                state: &state,
                revision: 1,
                saved_at: now,
            };
            store::save_record(&mut tx, settings.run_id, &row).await?;
            let event = EventRow {
                run_id: settings.run_id,
                decision_id: None,
                at: now,
                event: "run.started",
                reason: None,
                state_before: record.run.state().as_str(),
                state_after: record.run.state().as_str(),
                status_after: super::record::status_text(record.run.status()),
                details: store::settings_json(settings),
                trace_id,
            };
            store::write_event(&mut tx, &event).await?;
            let entry =
                store::run_audit(now, Actor::Operator, "run.started", None, trace_id, store::settings_json(settings));
            audit::record(&mut tx, &entry).await?;
            tx.commit().await?;
            Ok(settings.run_number)
        }
        .await;
        result.map_err(|e| unsaved(&e, trace_id, "Could not save the new run"))
    }

    fn is_picked(&self, instrument: &InstrumentKey) -> bool {
        let status = self.deps.market_data.status();
        status.picks.iter().any(|pick| pick.exchange == instrument.exchange.as_str() && pick.name == instrument.name)
    }

    /// J2 (PICK 36): one more run must fit the busiest case.
    fn subscription_budget_check(&self) -> Result<(), (u32, u32)> {
        let published = self.deps.market_data.published();
        let runs = self.runs.iter().filter(|entry| !matches!(entry.record.run.status(), RunStatus::Stopped(_))).count();
        SubscriptionBudget {
            header_spots: &published.header_spots,
            picked: &published.pick_streams,
            limit: published.status.subscriptions.limit,
            runs: u32::try_from(runs).unwrap_or(u32::MAX),
        }
        .check_new_run()
    }

    /// A12: a run started while the market is closed takes its strategy and instrument's newest message of the last
    /// trading day as its first, and matches it at 09:15.
    async fn keep_newest_message(&self, extras: &mut Extras, settings: &RunSettings, now: Timestamp) {
        let moment = self.moment();
        if moment.is_market_open() {
            return;
        }
        let calendar = &self.deps.calendar.trading;
        let last_day = if moment.is_trading_day && moment.time >= MARKET_CLOSE {
            moment.date
        } else {
            calendar.previous_trading_day(moment.date)
        };
        let since = ist_timestamp(last_day, MARKET_OPEN);
        let message = match store::newest_message(&self.deps.pool, settings.alert_row_id, since).await {
            Ok(message) => message,
            Err(e) => {
                tracing::warn!(event = "run.kept_message_unreadable", run_id = %settings.run_id, error = %e, "Could not read the strategy's newest message; the run waits for the next one");
                None
            }
        };
        let Some(message) = message.filter(|message| message.received_at <= now) else {
            return;
        };
        extras.last_message = Some(LastMessage {
            side: message.side.as_str().to_owned(),
            side_since: message.side_since,
            side_since_price: message.side_since_price,
            candle_time: message.candle_time,
            received_at: message.received_at,
            decision_id: message.decision_id,
        });
        extras.kept_message = Some(KeptMessage {
            side: message.side.as_str().to_owned(),
            decision_id: message.decision_id,
            alert_id: message.alert_id,
            received_at: message.received_at,
        });
    }

    /// Modify (rule F2, PICK 26): no new orders for the run, its legs and hedge squared off, then the new settings are
    /// saved and it starts again. The client account, the strategy and the instrument stay.
    async fn modify_run(&mut self, run_id: Uuid, form: &RunForm, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        let entry = &self.runs[index];
        refuse_if_stopped(entry, trace_id)?;
        refuse_if_attention(entry, trace_id)?;
        if entry.extras().pending_settings.is_some() {
            return Err(conflict(
                "runs.modify_pending",
                "The run is already being modified: it is squaring off first.",
                trace_id,
            ));
        }
        let settings = &entry.settings;
        let form = RunForm {
            strategy_id: Some(settings.strategy_id),
            exchange: settings.instrument.exchange.as_str().to_owned(),
            instrument: settings.instrument.name.clone(),
            account_id: Some(settings.account_id),
            ..form.clone()
        };
        let checked = check_form(&form, settings.candle).map_err(|errors| invalid(errors, trace_id))?;
        let taken = store::label_taken(&self.deps.pool, checked.label.as_str(), Some(run_id))
            .await
            .map_err(|e| unsaved(&e, trace_id, "Could not check the label"))?;
        if taken {
            let mut errors = FieldErrors::default();
            errors.add("label", format!("{} is taken: labels are unique, stopped runs too.", checked.label.as_str()));
            return Err(invalid(errors, trace_id));
        }
        if self.runs[index].preparing.is_some() {
            self.cancel_preparation(index, "modified").await;
        }
        let t = self.runs[index].record.run.modify();
        let action = if t.start.is_some() || self.runs[index].record.run.operation().is_some() {
            "square_off"
        } else {
            "restart"
        };
        let why = self.owner_decision(index, "modify", (action, "modify"), trace_id).await;
        self.runs[index].record.extras.pending_settings = Some(PendingSettings::of(&checked));
        tracing::info!(event = "run.modifying", run_id = %run_id, "Modify: squaring off before the new settings are saved");
        self.apply(index, t, why).await;
        Ok(())
    }

    /// After Modify squared the run off: the new settings saved with their audit entry (before and after), then the
    /// run starts again with the start setting applied again (rule A6). Called again at the next tick if it could not
    /// be saved.
    pub(super) async fn restart_after_modify(&mut self, run_id: Uuid) {
        let Some(index) = self.index_of(run_id) else {
            return;
        };
        let entry = &self.runs[index];
        let Some(pending) = entry.extras().pending_settings.clone() else {
            return;
        };
        if !entry.record.run.is_ready_to_restart() || entry.stepping || entry.preparing.is_some() {
            return;
        }
        let before = entry.settings.clone();
        let trace_id = Uuid::new_v4();
        // The run keeps its start: its P&L since start keeps counting (F2); the start setting counts from now.
        let Some(after) = pending.applied_to(&before, before.started_at) else {
            tracing::error!(event = "run.modify_unreadable", run_id = %run_id, "Modify's saved settings cannot be read back; the run stays paused");
            self.runs[index].record.extras.pending_settings = None;
            let why = Why::new(None, trace_id).with(json!({ "detail": "the new settings could not be read back" }));
            self.note(index, "run.modify_failed", Some("settings_unreadable"), why).await;
            let text = "Modify’s new settings could not be read back. The run stays paused with its old settings: Modify it again or Resume it.";
            self.notify(index, "modify_failed", "Modify failed", text.to_owned());
            return;
        };
        let now = self.now();
        let audit_entry = store::run_audit(
            now,
            Actor::Operator,
            "run.modified",
            None,
            trace_id,
            json!({ "before": store::settings_json(&before), "after": store::settings_json(&after) }),
        );
        let saved: Result<(), sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            store::update_settings(&mut tx, &after).await?;
            audit::record(&mut tx, &audit_entry).await?;
            tx.commit().await
        }
        .await;
        if let Err(e) = saved {
            tracing::error!(event = "run.modify_not_saved", run_id = %run_id, error = %e, "Could not save Modify's settings; trying again at the next tick");
            return;
        }
        let entry = &mut self.runs[index];
        entry.settings = after;
        entry.late = false;
        let extras = &mut entry.record.extras;
        extras.pending_settings = None;
        extras.watching_since = Some(now);
        extras.not_placed_at = None;
        extras.roll_waits_for_message = false;
        extras.hedge_buy_waits_for_message = false;
        let settings = entry.settings.clone();
        set_start_gate(&mut self.runs[index].record.extras, &settings, now);
        let t = self.runs[index].record.run.restart();
        let why = Why::new(None, trace_id).with(json!({ "settings": store::settings_json(&settings) }));
        self.apply(index, t, why).await;
    }

    /// Pause signals (rule F1, PICK 25): messages are not followed and the watch is off; the hedge, the roll and max
    /// loss keep working.
    async fn pause_run(&mut self, run_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        let entry = &self.runs[index];
        refuse_if_attention(entry, trace_id)?;
        if entry.record.run.status() != RunStatus::Following {
            return Err(conflict(
                "runs.not_following",
                "Only a run that follows its messages can be paused.",
                trace_id,
            ));
        }
        if matches!(entry.preparing.as_ref().map(|preparing| &preparing.trigger), Some(Trigger::Message { .. })) {
            self.cancel_preparation(index, "paused").await;
        }
        let t = self.runs[index].record.run.pause();
        self.runs[index].late = false;
        let audit_entry = self.owner_audit(index, "run.paused", trace_id, json!({}));
        self.apply_audited(index, t, Why::new(None, trace_id), Some(audit_entry)).await;
        Ok(())
    }

    /// Resume (rule F1): asks nothing; the next message is matched, and a roll or hedge buy that waited for one is
    /// tried again (PICK 40).
    async fn resume_run(&mut self, run_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        let entry = &self.runs[index];
        refuse_if_attention(entry, trace_id)?;
        match entry.record.run.status() {
            RunStatus::Paused(PauseReason::Modifying) if entry.extras().pending_settings.is_some() => {
                return Err(conflict(
                    "runs.modify_pending",
                    "The run is squaring off for Modify; it starts again by itself.",
                    trace_id,
                ));
            }
            RunStatus::Paused(_) => {}
            _ => return Err(conflict("runs.not_paused", "Only a paused run can be resumed.", trace_id)),
        }
        let now = self.now();
        let entry = &mut self.runs[index];
        entry.late = false;
        let extras = &mut entry.record.extras;
        extras.watching_since = Some(now);
        extras.not_placed_at = None;
        extras.roll_waits_for_message = false;
        extras.hedge_buy_waits_for_message = false;
        let t = self.runs[index].record.run.resume();
        let audit_entry = self.owner_audit(index, "run.resumed", trace_id, json!({}));
        self.apply_audited(index, t, Why::new(None, trace_id), Some(audit_entry)).await;
        Ok(())
    }

    /// Stop & square off (rule F3): orders already out finish first; the run ends Stopped (by you).
    async fn stop_run(&mut self, run_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        refuse_if_stopped(&self.runs[index], trace_id)?;
        self.stop_one(index, "stop", trace_id).await;
        Ok(())
    }

    /// Stops one run and squares it off, with its own decision and audit entry.
    async fn stop_one(&mut self, index: usize, asked: &'static str, trace_id: Uuid) {
        if self.runs[index].preparing.is_some() {
            self.cancel_preparation(index, "stopped").await;
        }
        self.runs[index].record.extras.pending_settings = None;
        let holds = self.holds_json(index);
        let why = self.owner_decision(index, asked, ("square_off", "by_owner"), trace_id).await;
        let t = self.runs[index].record.run.stop_and_square_off();
        let audit_entry = self.owner_audit(index, "run.stopped", trace_id, json!({ "holds": holds, "asked": asked }));
        self.apply_audited(index, t, why, Some(audit_entry)).await;
    }

    /// Check positions (rule F4): what the paper ledger holds for the run, and what can be done with it.
    async fn check_positions(&mut self, run_id: Uuid) -> Result<PositionsCheck, Problem> {
        let trace_id = Uuid::new_v4();
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        let entry = &self.runs[index];
        let (lines, _) = self.positions_of(entry);
        let ledger_lines = self.ledger.open_lines_of(run_id);
        let holding = classify(&ledger_lines);
        let is_stopped = matches!(entry.record.run.status(), RunStatus::Stopped(_));
        let needs_attention = entry.record.run.attention().is_some();
        let take = if needs_attention { Some(self.take_plan(index).await) } else { None };
        let (take_words, cannot_take) = match (&take, needs_attention) {
            (_, false) => (None, Some("The run does not need attention: its record matches.".to_owned())),
            (Some(Ok(plan)), true) if is_stopped && plan.legs != Legs::None => {
                (None, Some("A stopped run can only square off what it holds.".to_owned()))
            }
            (Some(Ok(plan)), true) => (Some(plan.words.clone()), None),
            (Some(Err(why)), true) => (None, Some(why.clone())),
            (None, true) => (None, None),
        };
        let settings = &entry.settings;
        Ok(PositionsCheck {
            run_id,
            label: settings.label.clone(),
            mode: "paper",
            strategy_name: settings.strategy_name.clone(),
            instrument: settings.instrument.name.clone(),
            account_name: settings.account_name.clone(),
            lots: settings.lots,
            attention: entry.record.run.attention().map(|attention| super::cards::AttentionView {
                code: attention.as_str(),
                words: words::attention_words(attention),
            }),
            record: record_words(entry),
            lines,
            ledger_holds: holding.name(),
            can_take: take_words.is_some(),
            take_words,
            cannot_take,
            can_square_off: needs_attention && !ledger_lines.is_empty(),
            is_stopped,
        })
    }

    /// Check positions, "Take it as the run's position" (rule F4): a whole position or nothing becomes the record; the
    /// run is then paused (a stopped run stays stopped) and its timers work again.
    async fn take_position(&mut self, run_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        if self.runs[index].record.run.attention().is_none() {
            return Err(conflict(
                "runs.no_attention_needed",
                "The run does not need attention: its record matches.",
                trace_id,
            ));
        }
        let plan = self.take_plan(index).await.map_err(|why| conflict("runs.cannot_take", why, trace_id))?;
        let t = self.runs[index].record.run.take_position(plan.legs, plan.hedge);
        if matches!(t.event, RunEvent::NothingToDo(_)) {
            return Err(conflict("runs.cannot_take", "A stopped run can only square off what it holds.", trace_id));
        }
        let now = self.now();
        let extras = &mut self.runs[index].record.extras;
        extras.legs = plan.held_legs;
        extras.hedge = plan.held_hedge;
        extras.prepared.clear();
        extras.trade = extras.legs.as_ref().map(|_| OpenTrade {
            direction: plan.direction_name.clone().unwrap_or_default(),
            entered_at: now,
            entry_spot: None,
        });
        let why = self.owner_decision(index, "take_position", ("take_position", "positions_checked"), trace_id).await;
        // The trade not yet ended ends here, and a whole position becomes a new trade (brief ALG-8b E1).
        self.trades.entry(run_id).or_default().take_position(now, why.decision_id.unwrap_or_default());
        let audit_entry = self.owner_audit(
            index,
            "run.positions_checked",
            trace_id,
            json!({ "taken": plan.words, "action": "take_position" }),
        );
        self.apply_audited(index, t, why.with(json!({ "taken": plan.words })), Some(audit_entry)).await;
        Ok(())
    }

    /// Check positions, "Square off what it holds" (rule F4): every open line of the run is closed; the run is then
    /// paused holding nothing (a stopped run stays stopped).
    async fn square_off_leftovers(&mut self, run_id: Uuid, trace_id: Uuid) -> Result<(), Problem> {
        let index = self.index_of(run_id).ok_or_else(|| not_found(run_id, trace_id))?;
        if self.runs[index].record.run.attention().is_none() {
            return Err(conflict(
                "runs.no_attention_needed",
                "The run does not need attention: its record matches.",
                trace_id,
            ));
        }
        if self.ledger.open_lines_of(run_id).is_empty() {
            // Nothing to square off: the run takes nothing as its record.
            return self.take_position(run_id, trace_id).await;
        }
        let holds = self.holds_json(index);
        let t = self.runs[index].record.run.square_off_leftovers();
        let why =
            self.owner_decision(index, "square_off_leftovers", ("square_off", "positions_checked"), trace_id).await;
        let audit_entry = self.owner_audit(
            index,
            "run.positions_checked",
            trace_id,
            json!({ "action": "square_off", "ledger_holds": holds }),
        );
        self.apply_audited(index, t, why, Some(audit_entry)).await;
        Ok(())
    }

    /// Stop new orders (rule F5, PICK 28): nothing new opens on any run; closing still happens, and so do the hedge
    /// buys or rolls the owner left on. A message's opening still being prepared is decided again at once.
    async fn stop_new_orders(&mut self, hedge_buys_run: bool, rolls_run: bool, trace_id: Uuid) -> Result<(), Problem> {
        let choice = |runs: bool| if runs { TimedAction::StillRuns } else { TimedAction::Stopped };
        let gate = OrderGate::NewOrdersStopped { hedge_buy: choice(hedge_buys_run), roll: choice(rolls_run) };
        let now = self.now();
        let switch = Switch { gate, since: Some(now) };
        let audit_entry = store::run_audit(
            now,
            Actor::Operator,
            "new_orders.stopped",
            None,
            trace_id,
            json!({ "hedge_buys_run": hedge_buys_run, "rolls_run": rolls_run, "runs": self.runs_not_stopped_json() }),
        );
        // The switch acts at once, even if it cannot be saved (fail-safe); the answer then says it will not last.
        self.switch = switch;
        self.changed = true;
        let saved = self.write_switch(switch, &audit_entry).await;
        tracing::warn!(
            event = "new_orders.stopped",
            hedge_buys_run,
            rolls_run,
            saved = saved.is_ok(),
            "New orders stopped on every run"
        );
        for index in 0..self.runs.len() {
            self.after_new_orders_stopped(index, gate, trace_id).await;
        }
        saved.map_err(|e| {
            Problem::new(
                503,
                "runs.switch_not_saved",
                format!(
                    "New orders are stopped now, but this could not be saved ({}): it will not last a restart.",
                    db::describe(&e)
                ),
                trace_id,
            )
        })
    }

    /// One run, just after new orders were stopped.
    async fn after_new_orders_stopped(&mut self, index: usize, gate: OrderGate, trace_id: Uuid) {
        let trigger = self.runs[index].preparing.as_ref().map(|preparing| preparing.trigger.clone());
        match trigger {
            Some(Trigger::Message { side, .. }) => {
                // Decided again under the switch: a reverse only closes, an entry does nothing (Q-10).
                self.cancel_preparation(index, "new_orders_stopped").await;
                let moment = self.moment();
                let t = self.runs[index].record.run.on_signal(side, &moment, gate);
                let decision = domain::decision::RunDecision::of_signal(t.event);
                let (action, reason) =
                    decision.map_or(("no_action", "new_orders_stopped"), |d| (d.action(), d.reason()));
                let why = self.owner_decision(index, "stop_new_orders", (action, reason), trace_id).await;
                if super::service::opening_of(&t).is_none() {
                    self.apply(index, t, why).await;
                } else {
                    // Only a roll the owner left on can still open; a message's opening cannot (the rules refuse it).
                    self.note(index, "run.message_ignored", Some("new_orders_stopped"), why).await;
                }
            }
            Some(Trigger::RollTime) if !gate.allows_roll() => {
                // The roll time squares the position off at the next tick instead (PICK 39).
                self.cancel_preparation(index, "new_orders_stopped").await;
            }
            Some(Trigger::HedgeBuyTime) if !gate.allows_hedge_buy() => {
                self.cancel_preparation(index, "new_orders_stopped").await;
            }
            _ => {}
        }
        let t = self.runs[index].record.run.on_new_orders_stopped(gate);
        if t.event == RunEvent::NewOrdersStopped {
            let why = self.operation_why_of(index, trace_id);
            self.apply(index, t, why).await;
        }
    }

    /// Allow new orders (rule F5): asks first on the screen; the runs open positions again from their next message or
    /// timer.
    async fn allow_new_orders(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        if self.switch.gate == OrderGate::Open {
            return Ok(());
        }
        let now = self.now();
        let switch = Switch { gate: OrderGate::Open, since: Some(now) };
        let audit_entry = store::run_audit(
            now,
            Actor::Operator,
            "new_orders.allowed",
            None,
            trace_id,
            json!({ "stopped_since": self.switch.since }),
        );
        self.write_switch(switch, &audit_entry)
            .await
            .map_err(|e| unsaved(&e, trace_id, "Could not allow new orders"))?;
        self.switch = switch;
        self.changed = true;
        tracing::info!(event = "new_orders.allowed", "New orders allowed again");
        Ok(())
    }

    /// Square off everything (rule F6, PICK 29): only while new orders are stopped; every leg and hedge is squared off
    /// and every run stops.
    async fn square_off_everything(&mut self, trace_id: Uuid) -> Result<(), Problem> {
        if self.switch.gate == OrderGate::Open {
            return Err(conflict(
                "runs.new_orders_allowed",
                "Stop new orders first; Square off everything is in its menu.",
                trace_id,
            ));
        }
        let now = self.now();
        let runs = self.runs_not_stopped_json();
        let audit_entry =
            store::run_audit(now, Actor::Operator, "everything.squared_off", None, trace_id, json!({ "runs": runs }));
        let written = match self.deps.pool.acquire().await {
            Ok(mut conn) => audit::record(&mut conn, &audit_entry).await,
            Err(e) => Err(e),
        };
        if let Err(e) = written {
            // The square-off matters more than its summary line; each run's own audit entry follows.
            tracing::error!(event = "audit.not_written", trace_id = %trace_id.simple(), error = %e, "Could not write the audit entry of Square off everything");
        }
        tracing::warn!(event = "everything.squared_off", runs = %runs, "Square off everything");
        for index in 0..self.runs.len() {
            if !matches!(self.runs[index].record.run.status(), RunStatus::Stopped(_)) {
                self.stop_one(index, "square_off_everything", trace_id).await;
            }
        }
        Ok(())
    }

    /// Set paper money (rule E9, PICK 24): once per account, before its first paper run.
    async fn set_paper_money(&mut self, account_id: Uuid, money: &str, trace_id: Uuid) -> Result<(), Problem> {
        let name = self.linked_account_name(account_id, trace_id)?;
        if self.periods.contains_key(&account_id) {
            return Err(conflict(
                "paper.money_set_already",
                format!(
                    "Paper money is already set for {name}. To change it, start a new paper period while nothing is open."
                ),
                trace_id,
            ));
        }
        let money = parse_paper_money(money).map_err(|why| money_problem(why, trace_id))?;
        self.add_period(account_id, &name, money, "paper.money_set", trace_id).await
    }

    /// Start a new paper period (rule E9): new money, booked P&L from zero, only while nothing is open on the
    /// account's paper ledger; the old period's records are kept.
    async fn new_period(&mut self, account_id: Uuid, money: &str, trace_id: Uuid) -> Result<(), Problem> {
        let name = self.linked_account_name(account_id, trace_id)?;
        if !self.periods.contains_key(&account_id) {
            return Err(conflict("paper.no_money_yet", format!("Set paper money for {name} first."), trace_id));
        }
        let money = parse_paper_money(money).map_err(|why| money_problem(why, trace_id))?;
        let holding: Vec<String> = self
            .runs
            .iter()
            .filter(|entry| entry.settings.account_id == account_id)
            .filter(|entry| {
                entry.is_busy()
                    || !self.ledger.open_lines_of(entry.run_id()).is_empty()
                    || !entry.extras().margin_blocked().is_zero()
            })
            .map(|entry| entry.settings.label.clone())
            .collect();
        if !holding.is_empty() {
            return Err(conflict(
                "paper.period_open",
                format!("Not while anything is open: {} on {name}. Square them off first.", holding.join(", ")),
                trace_id,
            ));
        }
        self.add_period(account_id, &name, money, "paper.period_started", trace_id).await
    }

    async fn add_period(
        &mut self,
        account_id: Uuid,
        name: &str,
        money: Decimal,
        event: &'static str,
        trace_id: Uuid,
    ) -> Result<(), Problem> {
        let now = self.now();
        let previous = self.periods.get(&account_id).map(|period| (period.number, period.money));
        let result: Result<crate::brokers::paper::Period, sqlx::Error> = async {
            let mut tx = self.deps.pool.begin().await?;
            let period = crate::brokers::paper::add_period(&mut tx, account_id, money, now).await?;
            let details = json!({
                "account_id": account_id,
                "account": name,
                "period": period.number,
                "money": money,
                "previous_period": previous.map(|(number, money)| json!({ "period": number, "money": money })),
            });
            let entry = store::run_audit(now, Actor::Operator, event, None, trace_id, details);
            audit::record(&mut tx, &entry).await?;
            tx.commit().await?;
            Ok(period)
        }
        .await;
        let period = result.map_err(|e| unsaved(&e, trace_id, "Could not save the paper money"))?;
        tracing::info!(event, account_id = %account_id, period = period.number, money = %money, "Paper money set");
        self.periods.insert(account_id, period);
        self.changed = true;
        Ok(())
    }

    fn linked_account_name(&self, account_id: Uuid, trace_id: Uuid) -> Result<String, Problem> {
        let account = self.deps.accounts.status().accounts.into_iter().find(|account| account.account_id == account_id);
        match account {
            None => Err(Problem::new(404, "paper.no_account", "There is no such client account.", trace_id)),
            Some(account) if account.state == AccountState::Unlinked => {
                Err(conflict("paper.account_unlinked", format!("{} is unlinked.", account.name), trace_id))
            }
            Some(account) => Ok(account.name),
        }
    }

    async fn write_switch(&self, switch: Switch, entry: &AuditEntry) -> Result<(), sqlx::Error> {
        let mut tx = self.deps.pool.begin().await?;
        store::write_switch(&mut tx, switch, entry).await?;
        tx.commit().await
    }

    /// An owner's action as a decision of the run (addendum D.2): its own number, so its orders can be traced. Without
    /// a number (the database is down) the action still goes ahead under its trace id.
    async fn owner_decision(
        &mut self,
        index: usize,
        asked: &'static str,
        decision: (&'static str, &'static str),
        trace_id: Uuid,
    ) -> Why {
        match self.record_decision(index, "owner", asked, decision).await {
            Some(why) => Why::new(why.decision_id, trace_id),
            None => Why::new(None, trace_id),
        }
    }

    /// The decision and trace id of the operation under way, or the action's own.
    fn operation_why_of(&self, index: usize, trace_id: Uuid) -> Why {
        let extras = self.runs[index].extras();
        Why::new(extras.decision_id, extras.trace_id.unwrap_or(trace_id))
    }

    fn owner_audit(&self, index: usize, event: &'static str, trace_id: Uuid, details: Value) -> AuditEntry {
        let entry = &self.runs[index];
        let mut details = details;
        if let Value::Object(map) = &mut details {
            map.insert("run_id".to_owned(), json!(entry.run_id()));
            map.insert("run_number".to_owned(), json!(entry.settings.run_number));
            map.insert("label".to_owned(), json!(entry.settings.label));
            map.insert("instrument".to_owned(), json!(entry.settings.instrument.to_string()));
            map.insert("account".to_owned(), json!(entry.settings.account_name));
            map.insert("mode".to_owned(), json!("paper"));
            map.insert("state".to_owned(), json!(entry.record.run.state().as_str()));
        }
        store::run_audit(self.now(), Actor::Operator, event, None, trace_id, details)
    }

    /// What the run's ledger lines hold, for an audit entry.
    fn holds_json(&self, index: usize) -> Value {
        let instrument = &self.runs[index].settings.instrument.name;
        let lines: Vec<Value> = self
            .ledger
            .open_lines_of(self.runs[index].run_id())
            .into_iter()
            .map(|line| json!({ "contract": super::cards::line_name(instrument, line), "units": line.units }))
            .collect();
        Value::Array(lines)
    }

    fn runs_not_stopped_json(&self) -> Value {
        let runs: Vec<Value> = self
            .runs
            .iter()
            .enumerate()
            .filter(|(_, entry)| !matches!(entry.record.run.status(), RunStatus::Stopped(_)))
            .map(|(index, entry)| json!({ "label": entry.settings.label, "state": entry.record.run.state().as_str(), "holds": self.holds_json(index) }))
            .collect();
        Value::Array(runs)
    }

    /// What taking the ledger's lines as the record gives (rule F4): the rules' legs and hedge, the contracts and the
    /// margin kept beside them. `Err` says why it cannot be taken.
    async fn take_plan(&self, index: usize) -> Result<TakePlan, String> {
        let entry = &self.runs[index];
        let run_id = entry.run_id();
        let lines = self.ledger.open_lines_of(run_id);
        let (direction, call, put, hedge) = match classify(&lines) {
            Holding::Nothing => return Ok(TakePlan::nothing()),
            Holding::Other => {
                return Err("Only a whole position can be taken: both legs with the same strike, expiry and quantity, with or without its hedge.".to_owned());
            }
            Holding::Whole { direction, call, put, hedge } => (direction, call, put, hedge),
        };
        let instrument = &entry.settings.instrument;
        let unknown = || "Its contracts are not known well enough to be taken; square it off instead.".to_owned();
        let call_contract = self.contract_of_line(instrument, call).ok_or_else(unknown)?;
        let put_contract = self.contract_of_line(instrument, put).ok_or_else(unknown)?;
        let units = u32::try_from(call.units.unsigned_abs()).map_err(|_| unknown())?;
        let lots = units / call_contract.lot_size.max(1);
        let pool = &self.deps.pool;
        let no_margin = || "The margin it was opened with is not known; square it off instead.".to_owned();
        let legs_margin =
            store::margin_of_line(pool, run_id, call.instrument_id).await.ok().flatten().ok_or_else(no_margin)?;
        let mut words = format!(
            "{}, {} in {}",
            words::direction_words(direction),
            words::lots_words(u64::from(lots)),
            call_contract.short_name(&instrument.name).trim_end_matches(" CE").trim_end_matches(" PE")
        );
        let (rules_hedge, held_hedge) = match hedge {
            None => (Hedge::None, None),
            Some(line) => {
                let contract = self.contract_of_line(instrument, line).ok_or_else(unknown)?;
                let margin = store::margin_of_line(pool, run_id, line.instrument_id)
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(no_margin)?;
                let bought_at =
                    store::last_fill_at(pool, run_id, line.instrument_id).await.ok().flatten().ok_or_else(unknown)?;
                let bought_on = crate::accounts::words::ist_date(bought_at);
                words.push_str(&format!(", with its hedge {}", contract.short_name(&instrument.name)));
                let hedge_units = u32::try_from(line.units.unsigned_abs()).map_err(|_| unknown())?;
                let hedge_lots = hedge_units / contract.lot_size.max(1);
                (
                    Hedge::Held { protects: direction, bought_on },
                    Some(HeldHedge { contract, units: hedge_units, lots: hedge_lots, margin }),
                )
            }
        };
        Ok(TakePlan {
            legs: Legs::Held { direction, expiry: call.expiry },
            hedge: rules_hedge,
            held_legs: Some(HeldLegs { call: call_contract, put: put_contract, units, lots, margin: legs_margin }),
            held_hedge,
            direction_name: Some(direction.as_str().to_owned()),
            words,
        })
    }
}

/// What Take it as the run's position gives the run.
#[derive(Debug, Clone)]
struct TakePlan {
    legs: Legs,
    hedge: Hedge,
    held_legs: Option<HeldLegs>,
    held_hedge: Option<HeldHedge>,
    direction_name: Option<String>,
    words: String,
}

impl TakePlan {
    fn nothing() -> Self {
        Self {
            legs: Legs::None,
            hedge: Hedge::None,
            held_legs: None,
            held_hedge: None,
            direction_name: None,
            words: "Nothing: the run holds nothing".to_owned(),
        }
    }
}

/// A6: the start setting applies at every start (a new run, and the restart after Modify).
fn set_start_gate(extras: &mut Extras, settings: &RunSettings, now: Timestamp) {
    extras.waits_for_side_begun_from = match StartGate::at_start(settings.start, now) {
        StartGate::Open => None,
        StartGate::WaitsForSideBegunFrom(at) => Some(at),
    };
}

/// What the record says, for Check positions.
fn record_words(entry: &Entry) -> String {
    let run = &entry.record.run;
    let extras = entry.extras();
    let instrument = &entry.settings.instrument.name;
    let legs = match (run.legs(), &extras.legs) {
        (Legs::Held { direction, .. }, Some(legs)) => format!(
            "{} in {}, {}",
            words::direction_words(direction),
            legs.call.short_name(instrument).trim_end_matches(" CE"),
            words::lots_words(u64::from(legs.lots))
        ),
        (Legs::Held { direction, .. }, None) => {
            format!("{} (its contracts are not known)", words::direction_words(direction))
        }
        (Legs::None, _) => "No legs".to_owned(),
    };
    let hedge = match (&extras.hedge, run.hedge()) {
        (Some(hedge), Hedge::Held { .. }) => format!(", hedge {}", hedge.contract.short_name(instrument)),
        (None, Hedge::Held { .. }) => ", a hedge (its contract is not known)".to_owned(),
        _ => String::new(),
    };
    let attention =
        run.attention().map_or(String::new(), |attention| format!(". {}", words::attention_words(attention)));
    format!("{legs}{hedge}{attention}")
}

/// E9: whole rupees above zero, as typed (with or without "₹" and digit grouping).
fn parse_paper_money(text: &str) -> Result<Decimal, &'static str> {
    let digits: String = text.trim().trim_start_matches('₹').chars().filter(|c| *c != ',' && *c != ' ').collect();
    let money: Decimal = digits.parse().map_err(|_| "Type whole rupees above zero.")?;
    if money <= Decimal::ZERO || !money.fract().is_zero() {
        return Err("Type whole rupees above zero.");
    }
    if money > MAX_PAPER_MONEY {
        return Err("Use at most ₹10,000 crore.");
    }
    Ok(money.trunc())
}

fn money_problem(why: &'static str, trace_id: Uuid) -> Problem {
    let mut fields = BTreeMap::new();
    fields.insert("money".to_owned(), why.to_owned());
    Problem::new(422, "paper.invalid_money", why, trace_id).with_fields(fields)
}

fn refuse_if_stopped(entry: &Entry, trace_id: Uuid) -> Result<(), Problem> {
    if matches!(entry.record.run.status(), RunStatus::Stopped(_)) {
        return Err(conflict("runs.stopped", "The run is stopped. Start a copy of it instead.", trace_id));
    }
    Ok(())
}

fn refuse_if_attention(entry: &Entry, trace_id: Uuid) -> Result<(), Problem> {
    if entry.record.run.attention().is_some() {
        return Err(conflict("runs.needs_attention", "The run needs attention: check its positions first.", trace_id));
    }
    Ok(())
}

fn conflict(code: &'static str, detail: impl Into<String>, trace_id: Uuid) -> Problem {
    Problem::new(409, code, detail, trace_id)
}

fn not_found(run_id: Uuid, trace_id: Uuid) -> Problem {
    Problem::new(404, "runs.not_found", format!("There is no strategy run {run_id}."), trace_id)
}

fn invalid(errors: FieldErrors, trace_id: Uuid) -> Problem {
    let fields: BTreeMap<String, String> =
        errors.0.into_iter().map(|(field, message)| (field.to_owned(), message)).collect();
    let detail = match fields.len() {
        1 => "One setting needs a change.".to_owned(),
        n => format!("{n} settings need a change."),
    };
    Problem::new(422, "runs.invalid", detail, trace_id).with_fields(fields)
}

fn unsaved(e: &sqlx::Error, trace_id: Uuid, what: &str) -> Problem {
    tracing::error!(event = "run.not_saved", trace_id = %trace_id.simple(), error = %e, "{what}");
    Problem::new(503, "runs.database", format!("{what}: {}.", db::describe(e)), trace_id)
}

#[cfg(test)]
mod tests {
    use rust_decimal_macros::dec;

    use super::*;

    #[test]
    fn e9_paper_money_is_whole_rupees_above_zero() {
        assert_eq!(parse_paper_money("₹2,00,00,000"), Ok(dec!(20000000)));
        assert_eq!(parse_paper_money(" 500000 "), Ok(dec!(500000)));
        assert!(parse_paper_money("0").is_err());
        assert!(parse_paper_money("1500.50").is_err());
        assert!(parse_paper_money("-5").is_err());
        assert!(parse_paper_money("lots").is_err());
        assert!(parse_paper_money("1,00,00,00,00,001").is_err());
        assert_eq!(MAX_PAPER_MONEY, dec!(100000000000));
    }
}
