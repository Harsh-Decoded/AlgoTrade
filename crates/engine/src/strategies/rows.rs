//! Alert rows and script copies (brief ALG-7 rules D1-D5, E1-E4). An alert row says which instrument's messages a
//! strategy may send, by the name the messages carry; rows come from the latest instrument list and a removed row keeps
//! its records. A script copy is a dated record of the script that runs in TradingView, kept as it was saved.

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use domain::instruments::Exchange;
use domain::strategy::{check_script_copy, name_in_messages};

use super::problems::{invalid, save_failed, unavailable};
use super::records::{self, AlertRow, ScriptRow};
use super::{Strategies, activity, view, with_strategy};
use crate::audit::Actor;
use crate::problem::Problem;
use crate::runs::{self, store::Using};

/// Add script copy's form (rule E3).
#[derive(Debug, Clone, Deserialize)]
pub struct ScriptForm {
    pub version: String,
    pub text: String,
    pub file_name: Option<String>,
    pub values: Vec<ValueForm>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ValueForm {
    pub name: String,
    pub value: String,
}

/// A script copy with its text, for View (rule E3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptText {
    #[serde(flatten)]
    pub copy: view::ScriptCopyView,
    pub strategy_id: Uuid,
    /// Whether it is the strategy's newest copy ("in use").
    pub in_use: bool,
    pub text: String,
}

/// An instrument Add alert offers (rule D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstrumentOption {
    pub exchange: &'static str,
    pub name: String,
    /// `index` or `stock`.
    pub kind: &'static str,
    pub picked: bool,
    /// What its messages must carry (rule D2).
    pub name_in_messages: String,
}

/// The instruments Add alert offers: the latest list's (rule D2; today's list not downloaded yet: the last one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstrumentOptions {
    /// The list's trading day; `None` when no list was ever downloaded.
    pub list_day: Option<jiff::civil::Date>,
    pub is_today: bool,
    pub instruments: Vec<InstrumentOption>,
}

impl Strategies {
    /// The instruments Add alert offers (rule D2).
    pub async fn instrument_options(&self) -> Result<InstrumentOptions, Problem> {
        let list = activity::latest_list(&self.deps().pool).await.map_err(|e| unavailable(&e))?;
        let today = self.deps().calendar.trading.moment(self.deps().clock.now()).date;
        Ok(match list {
            None => InstrumentOptions { list_day: None, is_today: false, instruments: Vec::new() },
            Some((day, instruments)) => InstrumentOptions {
                list_day: Some(day),
                is_today: day == today,
                instruments: instruments
                    .into_iter()
                    .filter_map(|item| {
                        let code = name_in_messages(&item.name)?;
                        Some(InstrumentOption {
                            exchange: item.exchange.as_str(),
                            kind: item.kind.as_str(),
                            picked: item.picked,
                            name_in_messages: code.to_string(),
                            name: item.name,
                        })
                    })
                    .collect(),
            },
        })
    }
    /// Rule D2: an alert row for an instrument of the latest instrument list.
    pub async fn add_alert(&self, strategy_id: Uuid, exchange: &str, instrument: &str) -> Result<Uuid, Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let strategy = self.changeable(strategy_id, trace_id).await?;
        let exchange = Exchange::parse(exchange)
            .ok_or_else(|| invalid(trace_id, "strategies.unknown_exchange", "Pick an instrument from the list."))?;
        let list = activity::latest_list(&self.deps().pool).await.map_err(|e| unavailable(&e))?;
        let listed = list.as_ref().and_then(|(_, instruments)| {
            instruments.iter().find(|item| item.exchange == exchange && item.name == instrument)
        });
        let Some(listed) = listed else {
            let detail = format!("{instrument} ({exchange}) is not in the instrument list. Pick one from the list.");
            return Err(invalid(trace_id, "strategies.not_in_list", detail));
        };
        let code = name_in_messages(&listed.name).ok_or_else(|| {
            invalid(trace_id, "strategies.invalid_instrument", format!("{instrument} has no name messages can carry."))
        })?;
        let row = AlertRow {
            alert_row_id: Uuid::now_v7(),
            strategy_id,
            exchange,
            instrument: listed.name.clone(),
            name_in_messages: code,
            added_at: change.at,
        };
        let audits = [("strategy_alert.added", with_strategy(&strategy, row.describe()))];
        if let Err(e) = records::add_row(&self.deps().pool, &row, change, &audits).await {
            if records::is_unique_violation(&e) {
                let detail = format!("{} already has an alert for {}.", strategy.name, row.name_in_messages);
                return Err(Problem::new(409, "strategies.row_exists", detail, trace_id));
            }
            return Err(save_failed(&e, trace_id));
        }
        tracing::info!(event = "strategy_alert.added", trace_id = %trace_id.simple(), strategy_id = %strategy_id, alert_row_id = %row.alert_row_id, instrument = %row.name_in_messages, "Alert row added");
        self.publish(&mut codes, trace_id).await;
        Ok(row.alert_row_id)
    }

    /// Rule D5: removes an alert row; its records stay, and its messages are rejected as not mapped from then on.
    pub async fn remove_alert(&self, strategy_id: Uuid, alert_row_id: Uuid) -> Result<(), Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let strategy = self.changeable(strategy_id, trace_id).await?;
        let rows = records::load_rows(&self.deps().pool).await.map_err(|e| unavailable(&e))?;
        let row = rows
            .into_iter()
            .find(|row| row.alert_row_id == alert_row_id && row.strategy_id == strategy_id)
            .ok_or_else(|| Problem::new(404, "strategies.row_not_found", "That alert row is not in use.", trace_id))?;
        let what = format!("The alert row {} of {}", row.name_in_messages, strategy.name);
        runs::refuse_if_used(&self.deps().pool, Using::AlertRow(alert_row_id), &what, trace_id).await?;
        let audits = [("strategy_alert.removed", with_strategy(&strategy, row.describe()))];
        records::remove_row(&self.deps().pool, alert_row_id, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        tracing::info!(event = "strategy_alert.removed", trace_id = %trace_id.simple(), strategy_id = %strategy_id, alert_row_id = %alert_row_id, "Alert row removed");
        self.publish(&mut codes, trace_id).await;
        Ok(())
    }

    /// Rule E3: keeps a dated script copy. A copy that holds the strategy's secret code is refused: the code belongs
    /// in the script's settings in TradingView, never in a record.
    pub async fn add_script(&self, strategy_id: Uuid, form: ScriptForm) -> Result<Uuid, Problem> {
        let mut codes = self.inner.codes.lock().await;
        let change = self.change(Actor::Operator);
        let trace_id = change.trace_id;
        let strategy = self.changeable(strategy_id, trace_id).await?;
        let values: Vec<(String, String)> = form.values.into_iter().map(|value| (value.name, value.value)).collect();
        let copy = check_script_copy(&form.version, &form.text, form.file_name.as_deref(), &values)
            .map_err(|e| invalid(trace_id, "strategies.invalid_script", e.to_string()))?;
        let holds_code = codes.get(&strategy_id).is_some_and(|code| {
            let code = code.expose();
            copy.text.contains(code) || copy.values.iter().any(|value| value.value.contains(code))
        });
        if holds_code {
            let detail = "The script holds the strategy's secret code. Take it out before saving: the code belongs in \
                          the script's settings in TradingView.";
            return Err(invalid(trace_id, "strategies.script_holds_secret", detail));
        }
        let script = ScriptRow {
            script_id: Uuid::now_v7(),
            strategy_id,
            version: copy.version,
            file_name: copy.file_name,
            values: copy.values,
            bytes: i64::try_from(copy.text.len()).unwrap_or(i64::MAX),
            added_at: change.at,
        };
        let details = json!({
            "script_id": script.script_id,
            "version": script.version.as_str(),
            "values": script.values.len(),
            "bytes": script.bytes,
            "file_name": script.file_name,
        });
        let audits = [("strategy_script.added", with_strategy(&strategy, details))];
        records::insert_script(&self.deps().pool, &script, &copy.text, change, &audits)
            .await
            .map_err(|e| save_failed(&e, trace_id))?;
        tracing::info!(event = "strategy_script.added", trace_id = %trace_id.simple(), strategy_id = %strategy_id, script_id = %script.script_id, version = %script.version, "Script copy added");
        self.publish(&mut codes, trace_id).await;
        Ok(script.script_id)
    }

    /// One script copy with its text (View, rule E3).
    pub async fn script(&self, script_id: Uuid) -> Result<ScriptText, Problem> {
        let trace_id = Uuid::new_v4();
        let pool = &self.deps().pool;
        let (copy, text) =
            records::load_script(pool, script_id).await.map_err(|e| unavailable(&e))?.ok_or_else(|| {
                Problem::new(404, "strategies.script_not_found", "That script copy does not exist.", trace_id)
            })?;
        let newest = records::load_scripts(pool)
            .await
            .map_err(|e| unavailable(&e))?
            .into_iter()
            .find(|other| other.strategy_id == copy.strategy_id)
            .map(|other| other.script_id);
        Ok(ScriptText {
            strategy_id: copy.strategy_id,
            in_use: newest == Some(copy.script_id),
            copy: view::ScriptCopyView {
                script_id: copy.script_id,
                added_at: copy.added_at,
                version: copy.version.to_string(),
                file_name: copy.file_name.clone(),
                bytes: copy.bytes,
                values: copy
                    .values
                    .iter()
                    .map(|value| view::ValueView { name: value.name.clone(), value: value.value.clone() })
                    .collect(),
            },
            text,
        })
    }
}
