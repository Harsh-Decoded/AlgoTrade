//! The commands of the records screens (brief ALG-8b; decision 0032): Orders, Trades, Trade history and its roll log,
//! read from what the strategy runs store. Positions needs none: it is worked out from the runs' cards, which the
//! window already follows (`runs_snapshot`). Read-only: nothing here sends, changes or cancels an order (8a H1). The
//! screens read again when the `records` engine event says an order, fill, cancel, order intent or trade mark was
//! written.

use engine::problem::Problem;
use engine::reporting::{DayQuery, HistoryQuery, OrdersPage, RollLog, TradeDetail, TradeHistory, TradesPage};
use tauri::State;
use uuid::Uuid;

use crate::state::Shared;

fn not_running() -> Problem {
    Problem::new(503, "desktop.not_running", "The engine is not running.", Uuid::new_v4())
}

/// Orders: one client account's orders of one IST day, newest first, 100 a page (rules C1 to C5).
#[tauri::command]
pub async fn records_orders(shared: State<'_, Shared>, query: DayQuery) -> Result<OrdersPage, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().orders(&query).await
}

/// Trades: one client account's fills of one IST day, newest first, 100 a page (rules D1 to D4).
#[tauri::command]
pub async fn records_trades(shared: State<'_, Shared>, query: DayQuery) -> Result<TradesPage, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().fills(&query).await
}

/// Trade history: the finished trades of a date range, with the results per run and the total line (rules E1 to E5).
#[tauri::command]
pub async fn records_trade_history(shared: State<'_, Shared>, query: HistoryQuery) -> Result<TradeHistory, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().trade_history(&query).await
}

/// What made one trade's P&L, step by step (rule E6).
#[tauri::command]
pub async fn records_trade_detail(
    shared: State<'_, Shared>,
    account_id: Uuid,
    run_id: Uuid,
    number: u32,
) -> Result<TradeDetail, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().trade_detail(account_id, run_id, number).await
}

/// The roll log of a date range (rule E7).
#[tauri::command]
pub async fn records_roll_log(shared: State<'_, Shared>, query: HistoryQuery) -> Result<RollLog, Problem> {
    shared.engine().ok_or_else(not_running)?.reporting().roll_log(&query).await
}
