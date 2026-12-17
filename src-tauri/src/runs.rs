//! The commands of the strategy runs screens (brief ALG-8 part 8a): Running strategies, New strategy run, Paper
//! trading, the header's Stop new orders and Live switch (brief ALG-9 A1 to A5) and the tray's dialogs. Every action goes to the engine's runs service, which
//! checks it, saves it with its audit entry and answers with the engine's Problem shape on a refusal (standard 12.3).
//! The screens then follow the `runs` engine event.

use engine::problem::Problem;
use engine::runs::{FillsPage, PositionsCheck, Published, RunDetail, RunForm, RunPlan};
use tauri::State;
use uuid::Uuid;

use crate::state::Shared;

fn not_running() -> Problem {
    Problem::new(503, "desktop.not_running", "The engine is not running.", Uuid::new_v4())
}

/// Every run's card, the paper ledgers, the day's schedule and the Stop new orders switch, as last published.
#[tauri::command]
pub fn runs_snapshot(shared: State<'_, Shared>) -> Result<Published, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.runs().published())
}

/// One run with its event log (rule I5).
#[tauri::command]
pub async fn run_detail(shared: State<'_, Shared>, run_id: Uuid) -> Result<RunDetail, Problem> {
    shared.engine().ok_or_else(not_running)?.runs().detail(run_id).await
}

/// The New strategy run panel for the form as it stands: what the run will do and what it waits for.
#[tauri::command]
pub async fn run_plan(shared: State<'_, Shared>, form: RunForm) -> Result<RunPlan, Problem> {
    shared.engine().ok_or_else(not_running)?.runs().plan(&form).await
}

/// "Start run" (rules A1 to A13), after the window has asked.
#[tauri::command]
pub async fn run_start(shared: State<'_, Shared>, form: RunForm) -> Result<Uuid, Problem> {
    shared.engine().ok_or_else(not_running)?.runs().start_run(form).await
}

/// Modify's "Save" (rule F2): the run squares off, then starts again with the new settings.
#[tauri::command]
pub async fn run_modify(shared: State<'_, Shared>, run_id: Uuid, form: RunForm) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().modify(run_id, form).await
}

/// "Pause signals" (rule F1).
#[tauri::command]
pub async fn run_pause(shared: State<'_, Shared>, run_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().pause(run_id).await
}

/// "Resume" (rule F1).
#[tauri::command]
pub async fn run_resume(shared: State<'_, Shared>, run_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().resume(run_id).await
}

/// "Stop & square off" (rule F3), after the window has asked.
#[tauri::command]
pub async fn run_stop(shared: State<'_, Shared>, run_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().stop_run(run_id).await
}

/// "Check positions" (rule F4): what the paper ledger holds for the run; for a live run, what the broker holds too
/// (brief ALG-9 E5).
#[tauri::command]
pub async fn run_check_positions(shared: State<'_, Shared>, run_id: Uuid) -> Result<PositionsCheck, Problem> {
    shared.engine().ok_or_else(not_running)?.runs().check_positions(run_id).await
}

/// Check positions: "Take it as the run's record" (rule F4).
#[tauri::command]
pub async fn run_take_position(shared: State<'_, Shared>, run_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().take_position(run_id).await
}

/// Check positions: "Square off what the ledger holds" (rule F4); for a live run, what the broker still holds for it.
#[tauri::command]
pub async fn run_square_off_leftovers(shared: State<'_, Shared>, run_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().square_off_leftovers(run_id).await
}

/// The header's Live switch: "Turn on live trading" after the owner typed LIVE in its dialog (brief ALG-9 A2).
#[tauri::command]
pub async fn live_turn_on(shared: State<'_, Shared>, typed: String) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().turn_on_live(typed).await
}

/// The header's Live switch: "Turn off live trading", refused while a live run is not stopped (brief ALG-9 A3).
#[tauri::command]
pub async fn live_turn_off(shared: State<'_, Shared>) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().turn_off_live().await
}

/// "Stop new orders" (rule F5), with the owner's choice for the hedge buys and the rolls.
#[tauri::command]
pub async fn new_orders_stop(shared: State<'_, Shared>, hedge_buys_run: bool, rolls_run: bool) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().stop_new_orders(hedge_buys_run, rolls_run).await
}

/// "Allow new orders" (rule F5), after the window has asked.
#[tauri::command]
pub async fn new_orders_allow(shared: State<'_, Shared>) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().allow_new_orders().await
}

/// "Square off everything" (rule F6), after the window has asked.
#[tauri::command]
pub async fn square_off_everything(shared: State<'_, Shared>) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().square_off_everything().await
}

/// "Set paper money" (rule E9).
#[tauri::command]
pub async fn paper_money_set(shared: State<'_, Shared>, account_id: Uuid, money: String) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().set_paper_money(account_id, money).await
}

/// "Start a new paper period" (rule E9), after the window has asked.
#[tauri::command]
pub async fn paper_new_period(shared: State<'_, Shared>, account_id: Uuid, money: String) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.runs().new_period(account_id, money).await
}

/// Paper trading's simulated fills of the account's paper period in use, newest first (rule E7).
#[tauri::command]
pub async fn paper_fills(shared: State<'_, Shared>, account_id: Uuid) -> Result<FillsPage, Problem> {
    shared.engine().ok_or_else(not_running)?.runs().fills(account_id).await
}
