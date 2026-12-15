//! The desktop window (Tauri 2): starts the engine, shows the UI, forwards engine events (alerts also as desktop
//! notifications, decision 0011) and stops in order on quit. The window title and the user data folder come from the
//! brand file (decision 0022).

mod brand;
mod commands;
mod state;
mod view;

use engine::VersionInfo;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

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
    app.run(|handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            state::on_exit_requested(handle, &api);
        }
    });
}
