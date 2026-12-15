//! The desktop window (Tauri 2): starts the engine, shows the UI, forwards engine events (alerts also as desktop
//! notifications, decision 0011) and stops in order on quit. The window title and the user data folder come from the
//! brand file (decision 0022).

mod brand;
mod commands;
mod login_window;
mod state;
mod view;

use engine::VersionInfo;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::brand::Brand;
use crate::state::Shared;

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

pub fn run() {
    let brand = Brand::load();
    let app = tauri::Builder::default()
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
        ])
        .setup(move |app| {
            let handle = app.handle();
            let data_dir = state::data_dir(handle, &brand.data_folder);
            app.manage(Shared::new(data_dir, app.path().home_dir().ok(), version(), &brand.product));
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(&brand.product)
                .inner_size(WINDOW_SIZE.0, WINDOW_SIZE.1)
                .min_inner_size(MIN_WINDOW_SIZE.0, MIN_WINDOW_SIZE.1)
                .build()?;
            state::start(handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the desktop window could not be built");
    app.run(|handle, event| match event {
        RunEvent::ExitRequested { api, .. } => state::on_exit_requested(handle, &api),
        // the app's window closed: a login window open beside it closes too, so the app can quit
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == "main" => {
            login_window::close_all(handle);
        }
        _ => {}
    });
}
