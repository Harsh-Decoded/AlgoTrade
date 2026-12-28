//! The desktop window (Tauri 2): starts the engine, shows the UI, forwards engine events (alerts also as desktop
//! notifications, decision 0011), keeps running in the tray when the window is closed (brief ALG-8 K1) and stops in
//! order on quit. Opened a second time, it shows the window of the copy that runs (brief ALG-21). The window title and
//! the user data folder come from the brand file (decision 0022).

mod brand;
mod commands;
mod login_window;
mod logs;
mod records;
mod runs;
mod state;
mod tray;
mod view;

use engine::VersionInfo;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::brand::Brand;
use crate::state::{Folders, Shared};

/// The window's first size: the agreed 1366 × 768 screen; it cannot shrink below 1024 × 640.
const WINDOW_SIZE: (f64, f64) = (1366.0, 768.0);
const MIN_WINDOW_SIZE: (f64, f64) = (1024.0, 640.0);

fn version() -> VersionInfo {
    VersionInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: env!("APP_COMMIT").to_owned(),
        built_at: env!("APP_BUILT_AT").to_owned(),
        environment: if cfg!(debug_assertions) { "dev" } else { "prod" },
    }
}

/// Linux: the end of the desktop session, or `kill`, sends SIGTERM; the app then stops in order as on Quit, so its
/// own database stops cleanly too (brief ALG-10 rule C6). Quit's question about runs holding positions is not asked:
/// nobody is there to answer it.
#[cfg(unix)]
fn quit_on_terminate(app: tauri::AppHandle) {
    use tokio::signal::unix::{SignalKind, signal};
    tauri::async_runtime::spawn(async move {
        let mut terminate = match signal(SignalKind::terminate()) {
            Ok(terminate) => terminate,
            Err(e) => {
                tracing::warn!(event = "app.signal_unavailable", error = %e, "Cannot listen for SIGTERM; it ends the app at once");
                return;
            }
        };
        if terminate.recv().await.is_some() {
            tracing::info!(event = "app.terminate_requested", "Asked to stop (SIGTERM): stopping in order, as on Quit");
            app.exit(0);
        }
    });
}

/// Rules S2 and S4 (brief ALG-21): a second start of the app has ended by itself; this running copy shows its window,
/// also when it was closed to the tray.
fn on_opened_again(app: &tauri::AppHandle) {
    tracing::info!(event = "app.opened_again", "The app was opened again while it runs: showing its window");
    tray::show_window(app);
}

pub fn run() {
    let brand = Brand::load();
    let app = tauri::Builder::default()
        // Rule S1 (brief ALG-21, K-73): one copy runs per user of the computer. First of all plugins, so a second start
        // ends before it touches the settings, the log, the database or the alert port.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _folder| on_opened_again(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_state,
            commands::retry_startup,
            commands::dashboard,
            commands::check_database_now,
            commands::open_log_folder,
            commands::quit,
            commands::market_data_status,
            commands::market_data_set_up,
            commands::market_data_connect,
            commands::market_data_disconnect,
            commands::market_data_reconnect,
            commands::market_data_retry_now,
            commands::market_data_log,
            commands::market_data_prices,
            commands::market_data_tickers,
            commands::market_data_check,
            commands::instruments,
            commands::instrument_details,
            commands::instrument_pick,
            commands::instrument_unpick,
            commands::accounts_status,
            commands::accounts_history,
            commands::accounts_log,
            commands::account_add,
            commands::account_log_in,
            commands::account_link_again,
            commands::account_edit,
            commands::account_cancel_login,
            commands::account_show_login_window,
            commands::account_pick_client,
            commands::account_log_out,
            commands::account_unlink,
            commands::interactive_view,
            commands::account_log,
            commands::account_check_margin,
            commands::account_refresh_now,
            commands::strategies_view,
            commands::strategy_instruments,
            commands::strategy_add,
            commands::strategy_edit,
            commands::strategy_retire,
            commands::strategy_use_again,
            commands::strategy_new_code,
            commands::strategy_copy_secret,
            commands::strategy_alert_add,
            commands::strategy_alert_remove,
            commands::strategy_script_add,
            commands::strategy_script,
            commands::alert_address_status,
            commands::alert_address_view,
            commands::alert_address_save,
            commands::alert_address_save_senders,
            commands::alert_address_get_certificate,
            commands::alert_address_open_terms,
            commands::alert_address_renew_now,
            commands::alert_address_cancel,
            commands::alert_address_check_again,
            commands::received,
            commands::received_detail,
            runs::runs_snapshot,
            runs::run_detail,
            runs::run_plan,
            runs::run_start,
            runs::run_modify,
            runs::run_pause,
            runs::run_resume,
            runs::run_stop,
            runs::run_check_positions,
            runs::run_take_position,
            runs::run_square_off_leftovers,
            runs::live_turn_on,
            runs::live_turn_off,
            runs::new_orders_stop,
            runs::new_orders_allow,
            runs::square_off_everything,
            runs::paper_money_set,
            runs::paper_new_period,
            runs::paper_fills,
            records::records_orders,
            records::records_trades,
            records::records_trade_history,
            records::records_trade_detail,
            records::records_roll_log,
            logs::alerts_bell,
            logs::alerts_page,
            logs::alerts_try,
            logs::event_log_decisions,
            logs::event_log_chain,
            logs::app_log_page,
            logs::app_log_live,
            logs::audit_log_page,
        ])
        .setup(move |app| {
            let handle = app.handle();
            let folders = Folders {
                data_dir: state::data_dir(handle, &brand.data_folder),
                home: app.path().home_dir().ok(),
                postgres: state::bundled_postgres(handle),
            };
            app.manage(Shared::new(folders, version(), &brand.product));
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(&brand.product)
                .inner_size(WINDOW_SIZE.0, WINDOW_SIZE.1)
                .min_inner_size(MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1)
                .build()?;
            app.manage(tray::build(handle, &brand.product));
            state::start(handle);
            #[cfg(unix)]
            quit_on_terminate(handle.clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the desktop window could not be built");
    app.run(|handle, event| match event {
        RunEvent::ExitRequested { api, .. } => state::on_exit_requested(handle, &api),
        // closing the window keeps the app running in the tray (brief ALG-8 K1, K2)
        RunEvent::WindowEvent { label, event: WindowEvent::CloseRequested { api, .. }, .. } if label == "main" => {
            tray::on_close_requested(handle, &api);
        }
        // the app's window closed: a login window open beside it closes too, so the app can quit
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "main" => {
            login_window::close_all(handle);
        }
        _ => {}
    });
}
