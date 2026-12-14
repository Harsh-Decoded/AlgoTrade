//! The commands the window calls (ui/src/lib/engine/api.ts). A failure answers with the engine's Problem shape
//! (RFC 9457, standard 12.3), so the window shows the same detail, code and trace id everywhere.

use engine::dashboard::DashboardSnapshot;
use engine::problem::Problem;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

use crate::state::{self, Shared};
use crate::view::AppStateView;

fn not_running() -> Problem {
    Problem::new(503, "desktop.not_running", "The engine is not running.", Uuid::new_v4())
}

#[tauri::command]
pub fn app_state(shared: State<'_, Shared>) -> AppStateView {
    shared.view()
}

#[tauri::command]
pub fn retry_startup(app: AppHandle, shared: State<'_, Shared>) -> AppStateView {
    state::retry(&app);
    shared.view()
}

#[tauri::command]
pub async fn dashboard(shared: State<'_, Shared>) -> Result<DashboardSnapshot, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    engine.dashboard().await
}

#[tauri::command]
pub fn check_database_now(shared: State<'_, Shared>) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.check_database_now();
    Ok(())
}

#[tauri::command]
pub fn open_log_folder(app: AppHandle, shared: State<'_, Shared>) -> Result<(), Problem> {
    let folder = shared.log_folder().ok_or_else(|| {
        Problem::new(
            409,
            "desktop.no_log_folder",
            "The log folder is not known yet: start-up has not run.",
            Uuid::new_v4(),
        )
    })?;
    app.opener().open_path(folder.to_string_lossy(), None::<&str>).map_err(|e| {
        let trace_id = Uuid::new_v4();
        tracing::warn!(event = "ui.open_failed", trace_id = %trace_id.simple(), folder = %folder.display(), error = %e, "Could not open the log folder");
        Problem::new(500, "desktop.open_failed", format!("The log folder {} could not be opened: {e}.", folder.display()), trace_id)
    })
}

/// Quit: the exit request stops the engine in order first (state::on_exit_requested).
#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}
