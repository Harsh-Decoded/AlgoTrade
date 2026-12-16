//! The commands of Logs and alerts, the bell, the Live log drawer and Settings' test alert (brief ALG-8c; decision
//! 0033). Read-only, except the test alert, which only raises an alert: nothing here sends, changes or cancels an
//! order or changes a run (8a H1). The screens read again when the `notice_kept` engine event says an alert was kept.

use engine::audit::read::{AuditPage, AuditQuery};
use engine::notifications::{AlertsPage, AlertsQuery, BellSummary, TestAlert};
use engine::platform::logfile::read::{LivePage, LiveQuery, LogPage, LogQuery};
use engine::problem::Problem;
use engine::reporting::{DecisionChain, DecisionsPage, DecisionsQuery};
use tauri::State;
use uuid::Uuid;

use crate::state::Shared;

fn not_running() -> Problem {
    Problem::new(503, "desktop.not_running", "The engine is not running.", Uuid::new_v4())
}

/// The bell: the newest alerts and how many came after the newest one this PC has shown (rule B2).
#[tauri::command]
pub async fn alerts_bell(shared: State<'_, Shared>, seen_through: Option<i64>) -> Result<BellSummary, Problem> {
    shared.engine().ok_or_else(not_running)?.notifications().bell(seen_through).await
}

/// The Alerts tab: every kept alert, newest first, 100 a page (rule B3).
#[tauri::command]
pub async fn alerts_page(shared: State<'_, Shared>, query: AlertsQuery) -> Result<AlertsPage, Problem> {
    shared.engine().ok_or_else(not_running)?.notifications().alerts(&query).await
}

/// Settings' "Try an alert": a test alert in 5 seconds, kept marked as a test (rule F3).
#[tauri::command]
pub async fn alerts_try(shared: State<'_, Shared>) -> Result<TestAlert, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.notifications().try_alert().await)
}

/// The Event log's list: one IST day's decisions, newest first (rule C1).
#[tauri::command]
pub async fn event_log_decisions(shared: State<'_, Shared>, query: DecisionsQuery) -> Result<DecisionsPage, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().decisions(&query).await
}

/// One decision's whole chain (rules C2 to C4).
#[tauri::command]
pub async fn event_log_chain(shared: State<'_, Shared>, decision_id: i64) -> Result<DecisionChain, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().chain(decision_id).await
}

/// The App log tab: a page of one day's log file, newest first (rule D1).
#[tauri::command]
pub async fn app_log_page(shared: State<'_, Shared>, query: LogQuery) -> Result<LogPage, Problem> {
    shared.engine().ok_or_else(not_running)?.app_log(query).await
}

/// The Live log drawer: the lines written since its last look (rule D2).
#[tauri::command]
pub async fn app_log_live(shared: State<'_, Shared>, query: LiveQuery) -> Result<LivePage, Problem> {
    shared.engine().ok_or_else(not_running)?.live_log(query).await
}

/// The Audit log tab (rule E1).
#[tauri::command]
pub async fn audit_log_page(shared: State<'_, Shared>, query: AuditQuery) -> Result<AuditPage, Problem> {
    shared.engine().ok_or_else(not_running)?.audit_log(&query).await
}
