//! Strategies and the alert mapping (brief ALG-7 part 7a, rules A1-A13, D1-D5, E1-E4; decision 0029). A strategy is
//! a short record of a TradingView script: its name, candle length, the sides it sends, its missing-signal times and
//! its secret code (kept only in the computer's key store). Its alert rows say which instruments' messages it may send;
//! its script copies are dated records. Every change is audited in the same transaction, then a new strategy book goes
//! to alert intake, which checks each message with the settings in force when it arrives.
//!
//! Nothing here trades (rule G1) and nothing is deleted (rule G3).

pub mod activity;
mod problems;
pub mod records;
mod rows;
pub mod view;

use std::collections::HashMap;
use std::sync::Arc;

use rand::distr::{Alphanumeric, SampleString};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::{Mutex, watch};
use uuid::Uuid;

use domain::code::Code;
use domain::instruments::Exchange;
use domain::strategy::{
    CandleLength, Preset, RowLight, SECRET_CODE_LEN, Sides, StrategyName, check_watch_times, row_light,
};
use domain::watch::WatchSettings;

use self::problems::{invalid, key_store_problem, name_taken, not_found, save_failed, unavailable};
use self::records::{AlertRow, Change, StrategyRow};
pub use self::rows::{InstrumentOption, InstrumentOptions, ScriptForm, ScriptText, ValueForm};
use self::view::{QuietRow, StrategiesView, ViewInput};
use crate::audit::Actor;
use crate::clock::{Clock, start_of_market_day};
use crate::events::{EngineEvent, EventBus};
use crate::instruments::calendar::Calendar;
use crate::platform::config::{Secret, TradingMode};
use crate::platform::keystore::KeyStore;
use crate::problem::Problem;
use crate::runs::{self, store::Using};
use crate::signals::strategies::{BookEntry, SecretCode, StrategyBook};

/// The DEMO strategy's name (rule A13).
pub const DEMO_NAME: &str = "DEMO";
/// The DEMO strategy's one alert row (rule A13).
const DEMO_INSTRUMENT: &str = "NIFTY";

/// What the strategies service needs.
#[derive(Debug, Clone)]
pub struct StrategiesDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub calendar: Arc<Calendar>,
    /// The strategies' key store ("<product> Strategies"): each strategy's secret code.
    pub keys: KeyStore,
    pub bus: EventBus,
    pub mode: TradingMode,
    /// Rule A13: the DEMO strategy's secret code, in a development build whose settings give APP_DEMO_SECRET.
    pub demo: Option<Secret>,
    /// Where the local receiver listens, such as "127.0.0.1:8442/hooks/tradingview".
    pub receiver: String,
}

/// The handle the engine keeps. Cheap to clone; every clone is the same service.
#[derive(Debug, Clone)]
pub struct Strategies {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    deps: StrategiesDeps,
    book: watch::Sender<Arc<StrategyBook>>,
    /// One change at a time. Holds the secret codes the service has read from or written to the key store, so a new
    /// book does not read them all again.
    codes: Mutex<HashMap<Uuid, Secret>>,
}

/// Add strategy's form (rules A5-A9).
#[derive(Debug, Clone, Deserialize)]
pub struct StrategyForm {
    pub preset: String,
    pub name: String,
    #[serde(flatten)]
    pub settings: SettingsForm,
}

/// The settings a strategy's Edit dialog changes (rules A7-A9); the name stays (rule A6).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct SettingsForm {
    pub candle_minutes: i64,
    pub sends_long: bool,
    pub sends_short: bool,
    pub sends_flat: bool,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
}

impl Strategies {
    /// Starts the service: makes the DEMO strategy when the build and settings ask for it (rule A13), reads every
    /// strategy with its secret code and publishes the first book. Fails only when the database cannot be read.
    pub async fn start(deps: StrategiesDeps) -> Result<Self, sqlx::Error> {
        let (book, _) = watch::channel(Arc::new(StrategyBook::default()));
        let service = Self { inner: Arc::new(Inner { deps, book, codes: Mutex::new(HashMap::new()) }) };
        if service.inner.deps.demo.is_some() {
            service.make_demo().await?;
        }
        let mut codes = service.inner.codes.lock().await;
        let book = service.load_book(&mut codes).await?;
        tracing::info!(
            event = "strategy.book_loaded",
            strategies = book.entries().len(),
            accepting = book.active_count(),
            demo = service.inner.deps.demo.is_some(),
            "Strategies read"
        );
        service.inner.book.send_replace(Arc::new(book));
        drop(codes);
        Ok(service)
    }

    /// The strategy book in force, for alert intake.
    pub fn book(&self) -> watch::Receiver<Arc<StrategyBook>> {
        self.inner.book.subscribe()
    }

    fn deps(&self) -> &StrategiesDeps {
        &self.inner.deps
    }

    fn change(&self, actor: Actor) -> Change {
        Change { at: self.deps().clock.now(), actor, mode: self.deps().mode, trace_id: Uuid::new_v4() }
    }

    /// Rule A13: the DEMO strategy (1-minute candles, every side, the ADC TF times, alert row NIFTY), made once in the
    /// development database. A strategy of the operator's named DEMO is left alone.
    async fn make_demo(&self) -> Result<(), sqlx::Error> {
        let name = StrategyName::parse(DEMO_NAME).expect("DEMO is a valid name");
        let pool = &self.deps().pool;
        if let Some(strategy_id) = records::find_by_name(pool, &name).await? {
            let development: bool = sqlx::query_scalar("SELECT development FROM strategy WHERE strategy_id = $1")
                .bind(strategy_id)
                .fetch_one(pool)
                .await?;
            if !development {
                tracing::warn!(event = "strategy.demo_name_taken", strategy_id = %strategy_id, "A strategy named DEMO exists, so no DEMO strategy is made");
            }
            return Ok(());
        }
        let change = self.change(Actor::System);
        let strategy = StrategyRow {
            strategy_id: Uuid::now_v7(),
            name,
            preset: Preset::Other,
            candle: CandleLength::One,
            sides: Sides::ALL,
            watch: domain::strategy::ADC_TF_WATCH,
            development: true,
            added_at: change.at,
            retired_at: None,
        };
        let row = AlertRow {
            alert_row_id: Uuid::now_v7(),
            strategy_id: strategy.strategy_id,
            exchange: Exchange::Nse,
            instrument: DEMO_INSTRUMENT.to_owned(),
            name_in_messages: Code::parse(DEMO_INSTRUMENT).expect("NIFTY is a valid code"),
            added_at: change.at,
        };
        let audits = [
            ("strategy.added", with_strategy(&strategy, strategy.describe())),
            ("strategy_alert.added", with_strategy(&strategy, row.describe())),
        ];
        records::insert_strategy(pool, &strategy, &[row], change, &audits).await?;
        tracing::info!(event = "strategy.demo_made", strategy_id = %strategy.strategy_id, "DEMO strategy made from the development settings");
        Ok(())
    }

    /// Reads every strategy, its rows and newest copy, and its secret code: the DEMO strategy's from the settings,
    /// the others' from `codes` or else the key store. The DEMO strategy is left out when the settings do not give it.
    async fn load_book(&self, codes: &mut HashMap<Uuid, Secret>) -> Result<StrategyBook, sqlx::Error> {
        let pool = &self.deps().pool;
        let strategies = records::load_strategies(pool).await?;
        let rows = records::load_rows(pool).await?;
        let scripts = records::load_scripts(pool).await?;
        let mut entries = Vec::new();
        for strategy in strategies {
            let secret = if strategy.development {
                match &self.deps().demo {
                    Some(code) => SecretCode::Known(code.clone()),
                    None => continue,
                }
            } else {
                self.secret_of(strategy.strategy_id, codes).await
            };
            let strategy_rows = rows
                .iter()
                .filter(|row| row.strategy_id == strategy.strategy_id)
                .map(|row| (row.name_in_messages.clone(), row.alert_row_id))
                .collect();
            let newest_copy =
                scripts.iter().find(|copy| copy.strategy_id == strategy.strategy_id).map(|copy| copy.version.clone());
            entries.push(BookEntry {
                strategy_id: strategy.strategy_id,
                name: strategy.name,
                candle: strategy.candle,
                sides: strategy.sides,
                retired: strategy.retired_at.is_some(),
                development: strategy.development,
                secret,
                rows: strategy_rows,
                newest_copy,
            });
        }
        Ok(StrategyBook::new(entries))
    }

    async fn secret_of(&self, strategy_id: Uuid, codes: &mut HashMap<Uuid, Secret>) -> SecretCode {
        if let Some(code) = codes.get(&strategy_id) {
            return SecretCode::Known(code.clone());
        }
        match self.deps().keys.load_text(&secret_entry(strategy_id)).await {
            Ok(Some(code)) => {
                codes.insert(strategy_id, code.clone());
                SecretCode::Known(code)
            }
            Ok(None) => {
                tracing::warn!(event = "strategy.secret_missing", strategy_id = %strategy_id, "The key store has no secret code for this strategy; its messages are rejected");
                SecretCode::Missing
            }
            Err(e) => {
                tracing::warn!(event = "strategy.key_store_unavailable", strategy_id = %strategy_id, error = %e, "The key store cannot be read; this strategy's messages are rejected");
                SecretCode::Unreadable(e.to_string())
            }
        }
    }

    /// After a change: a new book for intake, and the Strategies screen reads its view again.
    async fn publish(&self, codes: &mut HashMap<Uuid, Secret>, trace_id: Uuid) {
        match self.load_book(codes).await {
            Ok(book) => {
                self.inner.book.send_replace(Arc::new(book));
            }
            Err(e) => {
                // The change is saved; intake keeps the book before it until the next change or restart.
                tracing::error!(event = "strategy.book_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the strategies again after a change");
            }
        }
        self.deps().bus.publish(EngineEvent::Strategies);
    }

    /// The Strategies screen (brief ALG-7).
    pub async fn view(&self) -> Result<StrategiesView, Problem> {
        let pool = &self.deps().pool;
        let now = self.deps().clock.now();
        let since = start_of_market_day(now);
        let read = async {
            Ok::<_, sqlx::Error>((
                records::load_strategies(pool).await?,
                records::load_rows(pool).await?,
                records::load_scripts(pool).await?,
                activity::last_accepted(pool).await?,
                activity::row_counts(pool, since).await?,
                activity::not_mapped(pool, since).await?,
                activity::message_versions(pool).await?,
                activity::latest_list(pool).await?,
                activity::read_history(pool).await?,
            ))
        };
        let (strategies, rows, scripts, last, counts, not_mapped, versions, list, history) =
            read.await.map_err(|e| unavailable(&e))?;
        let book = Arc::clone(&self.inner.book.borrow());
        let calendar = &self.deps().calendar.trading;
        Ok(view::strategies_view(ViewInput {
            now,
            moment: calendar.moment(now),
            next_open: calendar.next_open(now),
            book: &book,
            strategies,
            rows,
            scripts,
            last,
            counts,
            not_mapped,
            versions,
            list,
            history,
            key_store: self.deps().keys.kind().as_str(),
            receiver: self.deps().receiver.clone(),
        }))
    }

    /// Rule H1 (PICK 26): the alert rows quiet past their strategy's alert time between 09:15 and 15:30, in the order
    /// the Strategies screen lists them. Outside those hours none is, and nothing is read.
    pub async fn quiet_rows(&self) -> Result<Vec<QuietRow>, sqlx::Error> {
        let moment = self.deps().calendar.trading.moment(self.deps().clock.now());
        if !moment.is_spot_open() {
            return Ok(Vec::new());
        }
        let pool = &self.deps().pool;
        let strategies = records::load_strategies(pool).await?;
        let rows = records::load_rows(pool).await?;
        let last = activity::last_accepted(pool).await?;
        let book = Arc::clone(&self.inner.book.borrow());
        let mut quiet = Vec::new();
        for strategy in strategies.iter().filter(|strategy| strategy.retired_at.is_none()) {
            if !book.entries().iter().any(|entry| entry.strategy_id == strategy.strategy_id) {
                continue;
            }
            for row in rows.iter().filter(|row| row.strategy_id == strategy.strategy_id) {
                let last_accepted = last.get(&row.alert_row_id).map(|last| last.received_at);
                if let RowLight::Quiet { last_today } = row_light(last_accepted, &moment, &strategy.watch) {
                    quiet.push(QuietRow {
                        strategy: strategy.name.to_string(),
                        instrument: row.instrument.clone(),
                        last_today,
                    });
                }
            }
        }
        Ok(quiet)
    }

    /// Rules A5-A10: a new strategy with a new secret code. The code goes to the key store first; if the strategy
    /// cannot be saved the code is taken out again.
    pub async fn add(&self, form: StrategyForm) -> Result<Uuid, Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let preset = Preset::parse(&form.preset)
            .ok_or_else(|| invalid(trace_id, "strategies.invalid_preset", "Pick ADC TF, EMA Band or Other."))?;
        let name =
            StrategyName::parse(&form.name).map_err(|e| invalid(trace_id, "strategies.invalid_name", e.to_string()))?;
        let (candle, sides, watch) = checked_settings(form.settings, trace_id)?;
        if records::find_by_name(&self.deps().pool, &name).await.map_err(|e| unavailable(&e))?.is_some() {
            return Err(name_taken(&name, trace_id));
        }
        let strategy = StrategyRow {
            strategy_id: Uuid::now_v7(),
            name,
            preset,
            candle,
            sides,
            watch,
            development: false,
            added_at: change.at,
            retired_at: None,
        };
        let id = strategy.strategy_id;
        let code = new_secret_code();
        self.deps().keys.save_text(&secret_entry(id), &code).await.map_err(|e| key_store_problem(&e, trace_id))?;
        let audits = [
            ("strategy.added", with_strategy(&strategy, strategy.describe())),
            (
                "strategy.secret_made",
                with_strategy(&strategy, json!({ "key_store": self.deps().keys.kind().as_str() })),
            ),
        ];
        if let Err(e) = records::insert_strategy(&self.deps().pool, &strategy, &[], change, &audits).await {
            self.take_out_code(id, trace_id).await;
            if records::is_unique_violation(&e) {
                return Err(name_taken(&strategy.name, trace_id));
            }
            return Err(save_failed(&e, trace_id));
        }
        codes.insert(id, code);
        tracing::info!(event = "strategy.added", trace_id = %trace_id.simple(), strategy_id = %id, name = %strategy.name, "Strategy added");
        self.publish(&mut codes, trace_id).await;
        Ok(id)
    }

    /// Rules A7-A9: new candle length, sides or missing-signal times. Messages are checked with the new settings from
    /// the moment they are saved.
    pub async fn edit(&self, strategy_id: Uuid, form: SettingsForm) -> Result<(), Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let before = self.changeable(strategy_id, trace_id).await?;
        let (candle, sides, watch) = checked_settings(form, trace_id)?;
        let after = StrategyRow { candle, sides, watch, ..before.clone() };
        if after == before {
            return Ok(());
        }
        if after.candle != before.candle {
            let what = format!("The candle length of {}", before.name);
            runs::refuse_if_used(&self.deps().pool, Using::Strategy(strategy_id), &what, trace_id).await?;
        }
        let details = json!({ "before": before.describe(), "after": after.describe() });
        let audits = [("strategy.changed", with_strategy(&after, details))];
        records::update_strategy(&self.deps().pool, &after, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        tracing::info!(event = "strategy.changed", trace_id = %trace_id.simple(), strategy_id = %strategy_id, "Strategy settings changed");
        self.publish(&mut codes, trace_id).await;
        Ok(())
    }

    /// Rule A11: a retired strategy accepts no messages and keeps everything; retiring it again does nothing.
    pub async fn retire(&self, strategy_id: Uuid) -> Result<(), Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let before = self.editable(strategy_id, trace_id).await?;
        if before.retired_at.is_some() {
            return Ok(());
        }
        runs::refuse_if_used(&self.deps().pool, Using::Strategy(strategy_id), &before.name.to_string(), trace_id)
            .await?;
        let after = StrategyRow { retired_at: Some(change.at), ..before };
        let audits = [("strategy.retired", with_strategy(&after, json!({})))];
        records::update_strategy(&self.deps().pool, &after, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        tracing::info!(event = "strategy.retired", trace_id = %trace_id.simple(), strategy_id = %strategy_id, "Strategy retired");
        self.publish(&mut codes, trace_id).await;
        Ok(())
    }

    /// Rule A11: "Use again" brings a retired strategy back with its name and secret code.
    pub async fn use_again(&self, strategy_id: Uuid) -> Result<(), Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let before = self.editable(strategy_id, trace_id).await?;
        if before.retired_at.is_none() {
            return Ok(());
        }
        let after = StrategyRow { retired_at: None, ..before };
        let audits = [("strategy.used_again", with_strategy(&after, json!({})))];
        records::update_strategy(&self.deps().pool, &after, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        tracing::info!(event = "strategy.used_again", trace_id = %trace_id.simple(), strategy_id = %strategy_id, "Strategy used again");
        self.publish(&mut codes, trace_id).await;
        Ok(())
    }

    /// Rule A10: a new secret code replaces the old one at once; messages with the old code are rejected from then
    /// on. If the change cannot be audited, the old code is put back.
    pub async fn new_code(&self, strategy_id: Uuid) -> Result<(), Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let strategy = self.changeable(strategy_id, trace_id).await?;
        let entry = secret_entry(strategy_id);
        let old = match codes.get(&strategy_id) {
            Some(code) => Some(code.clone()),
            None => self.deps().keys.load_text(&entry).await.ok().flatten(),
        };
        let code = new_secret_code();
        self.deps().keys.save_text(&entry, &code).await.map_err(|e| key_store_problem(&e, trace_id))?;
        let audits = [(
            "strategy.secret_replaced",
            with_strategy(&strategy, json!({ "key_store": self.deps().keys.kind().as_str() })),
        )];
        if let Err(e) = records::audit_only(&self.deps().pool, change, &audits).await {
            let put_back = match &old {
                Some(old) => self.deps().keys.save_text(&entry, old).await,
                None => self.deps().keys.remove(&entry).await,
            };
            if let Err(put_back) = put_back {
                // The new code stays in force; the book below follows the key store.
                codes.insert(strategy_id, code);
                tracing::error!(event = "strategy.key_store_restore_failed", trace_id = %trace_id.simple(), strategy_id = %strategy_id, error = %put_back, "Could not put the old secret code back");
                self.publish(&mut codes, trace_id).await;
            }
            return Err(save_failed(&e, trace_id));
        }
        codes.insert(strategy_id, code);
        tracing::info!(event = "strategy.secret_replaced", trace_id = %trace_id.simple(), strategy_id = %strategy_id, "New secret code made");
        self.publish(&mut codes, trace_id).await;
        Ok(())
    }

    /// The secret code, for Copy: the desktop puts it on the clipboard and never shows it (rule A10). The DEMO
    /// strategy's code comes from the development settings and retired strategies' codes wait for Use again, so
    /// neither is given.
    pub async fn secret_code(&self, strategy_id: Uuid) -> Result<Secret, Problem> {
        let trace_id = Uuid::new_v4();
        let book = Arc::clone(&self.inner.book.borrow());
        let entry =
            book.entries().iter().find(|entry| entry.strategy_id == strategy_id).ok_or_else(|| not_found(trace_id))?;
        if entry.development || entry.retired {
            return Err(Problem::new(
                409,
                "strategies.no_copy",
                format!("{}'s secret code cannot be copied here.", entry.name),
                trace_id,
            ));
        }
        match &entry.secret {
            SecretCode::Known(code) => {
                tracing::info!(event = "strategy.secret_copied", trace_id = %trace_id.simple(), strategy_id = %strategy_id, "Secret code copied");
                Ok(code.clone())
            }
            SecretCode::Missing => Err(Problem::new(
                404,
                "strategies.secret_missing",
                "The key store has no secret code for this strategy. Make a new code.",
                trace_id,
            )),
            SecretCode::Unreadable(problem) => Err(Problem::new(
                503,
                "strategies.key_store_unavailable",
                format!("The computer's key store cannot be read: {problem}."),
                trace_id,
            )),
        }
    }

    /// A strategy the operator may change: not the DEMO strategy (rule A13).
    async fn editable(&self, strategy_id: Uuid, trace_id: Uuid) -> Result<StrategyRow, Problem> {
        let strategies = records::load_strategies(&self.deps().pool).await.map_err(|e| unavailable(&e))?;
        let strategy = strategies
            .into_iter()
            .find(|strategy| strategy.strategy_id == strategy_id)
            .ok_or_else(|| not_found(trace_id))?;
        if strategy.development {
            let detail = "The DEMO strategy comes from the development settings and cannot be changed.";
            return Err(Problem::new(409, "strategies.read_only", detail, trace_id));
        }
        Ok(strategy)
    }

    /// A strategy whose settings, code, rows and copies may change: editable and not retired (rule A11).
    async fn changeable(&self, strategy_id: Uuid, trace_id: Uuid) -> Result<StrategyRow, Problem> {
        let strategy = self.editable(strategy_id, trace_id).await?;
        if strategy.retired_at.is_some() {
            let detail = format!("{} is retired. Use it again first.", strategy.name);
            return Err(Problem::new(409, "strategies.retired", detail, trace_id));
        }
        Ok(strategy)
    }

    /// Takes a new strategy's code out of the key store after its strategy could not be saved.
    async fn take_out_code(&self, strategy_id: Uuid, trace_id: Uuid) {
        if let Err(e) = self.deps().keys.remove(&secret_entry(strategy_id)).await {
            tracing::error!(event = "strategy.key_store_restore_failed", trace_id = %trace_id.simple(), strategy_id = %strategy_id, error = %e, "Could not take the unused secret code out of the key store");
        }
    }
}

/// The key store entry of a strategy's secret code.
fn secret_entry(strategy_id: Uuid) -> String {
    format!("{strategy_id}.secret")
}

/// Rule A10, PICK 6: 32 random letters and digits from the operating system's random source (through the thread's
/// generator, which it seeds).
fn new_secret_code() -> Secret {
    Secret::new(Alphanumeric.sample_string(&mut rand::rng(), SECRET_CODE_LEN))
}

/// Rules A7-A9: the settings of Add strategy and Edit, checked.
fn checked_settings(form: SettingsForm, trace_id: Uuid) -> Result<(CandleLength, Sides, WatchSettings), Problem> {
    let candle = CandleLength::from_minutes(form.candle_minutes).ok_or_else(|| {
        invalid(trace_id, "strategies.invalid_candle", "Pick a candle length: 1, 2, 3, 5, 10, 15, 30 or 60 minutes.")
    })?;
    let sides = Sides::new(form.sends_long, form.sends_short, form.sends_flat)
        .map_err(|e| invalid(trace_id, "strategies.no_side", e.to_string()))?;
    let watch = WatchSettings {
        alert_after: jiff::SignedDuration::from_secs(form.alert_after_secs),
        square_off_after: jiff::SignedDuration::from_secs(form.square_off_after_secs),
    };
    if form.alert_after_secs <= 0 || form.square_off_after_secs <= 0 {
        return Err(invalid(trace_id, "strategies.invalid_times", "Give both missing-signal times."));
    }
    check_watch_times(candle, &watch).map_err(|e| invalid(trace_id, "strategies.invalid_times", e.to_string()))?;
    Ok((candle, sides, watch))
}

/// An audit entry's details with the strategy's id and name, so the strategy's history finds it.
fn with_strategy(strategy: &StrategyRow, mut details: serde_json::Value) -> serde_json::Value {
    if let Some(map) = details.as_object_mut() {
        map.insert("strategy_id".to_owned(), json!(strategy.strategy_id));
        map.insert("strategy".to_owned(), json!(strategy.name.as_str()));
    }
    details
}

#[cfg(test)]
mod tests {
    use domain::strategy::is_secret_code;

    use super::*;

    #[test]
    fn a10_a_new_secret_code_is_32_random_letters_and_digits() {
        let first = new_secret_code();
        let second = new_secret_code();
        assert!(is_secret_code(first.expose()), "{}", first.expose().len());
        assert_ne!(first.expose(), second.expose());
    }

    #[test]
    fn a9_settings_are_checked_with_the_domain_rules() {
        let trace_id = Uuid::new_v4();
        let form = SettingsForm {
            candle_minutes: 1,
            sends_long: true,
            sends_short: true,
            sends_flat: true,
            alert_after_secs: 90,
            square_off_after_secs: 300,
        };
        assert!(checked_settings(form, trace_id).is_ok());
        let codes = [
            (SettingsForm { candle_minutes: 4, ..form }, "strategies.invalid_candle"),
            (SettingsForm { sends_long: false, sends_short: false, sends_flat: false, ..form }, "strategies.no_side"),
            (SettingsForm { alert_after_secs: 60, ..form }, "strategies.invalid_times"),
            (SettingsForm { square_off_after_secs: 90, ..form }, "strategies.invalid_times"),
            (SettingsForm { square_off_after_secs: 7201, ..form }, "strategies.invalid_times"),
            (SettingsForm { alert_after_secs: -5, ..form }, "strategies.invalid_times"),
        ];
        for (form, code) in codes {
            assert_eq!(checked_settings(form, trace_id).unwrap_err().code, code, "{form:?}");
        }
    }
}
