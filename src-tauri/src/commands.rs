//! The commands the window calls (ui/src/lib/engine/api.ts). A failure answers with the engine's Problem shape
//! (RFC 9457, standard 12.3), so the window shows the same detail, code and trace id everywhere.

use domain::instruments::{Exchange, InstrumentKey};
use engine::dashboard::DashboardSnapshot;
use engine::instruments::screen::{InstrumentDetails, InstrumentsView};
use engine::market_data::{CheckReport, LogRow, MarketDataStatus, PricesView, SetUp, TickersView};
use engine::platform::config::Secret;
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

/// The Market Data screen's state: connection, session, stream, today's list, subscriptions, picks, Data light.
#[tauri::command]
pub fn market_data_status(shared: State<'_, Shared>) -> Result<MarketDataStatus, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.market_data().status())
}

/// "Test and connect" (rule K2). The key and secret go straight into the engine's `Secret`, which never shows them;
/// they are kept only if the login works.
#[tauri::command]
pub async fn market_data_set_up(
    shared: State<'_, Shared>,
    provider: String,
    server: String,
    key: String,
    secret: String,
) -> Result<MarketDataStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let request = SetUp { provider, server, key: Secret::new(key), secret: Secret::new(secret) };
    engine.market_data().set_up(request).await
}

#[tauri::command]
pub async fn market_data_connect(shared: State<'_, Shared>) -> Result<MarketDataStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data().connect().await
}

#[tauri::command]
pub async fn market_data_disconnect(shared: State<'_, Shared>) -> Result<MarketDataStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data().disconnect().await
}

#[tauri::command]
pub async fn market_data_reconnect(shared: State<'_, Shared>) -> Result<MarketDataStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data().reconnect().await
}

/// "Try now" on the reconnecting banner and on a failing list download.
#[tauri::command]
pub async fn market_data_retry_now(shared: State<'_, Shared>) -> Result<MarketDataStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data().retry_now().await
}

/// Today's connection log, newest first.
#[tauri::command]
pub async fn market_data_log(shared: State<'_, Shared>) -> Result<Vec<LogRow>, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data_log().await
}

/// The Market Data screen's price cards: spots, the picked instruments' option windows, the stream's figures.
#[tauri::command]
pub fn market_data_prices(shared: State<'_, Shared>) -> Result<PricesView, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.market_data().prices_view())
}

/// The header's tickers: NIFTY 50 and SENSEX.
#[tauri::command]
pub fn market_data_tickers(shared: State<'_, Shared>) -> Result<TickersView, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.market_data().tickers())
}

/// Check now (rule H3).
#[tauri::command]
pub async fn market_data_check(shared: State<'_, Shared>) -> Result<CheckReport, Problem> {
    shared.engine().ok_or_else(not_running)?.market_data().check().await
}

/// The Instruments screen: today's list, the picked instruments, the changes since the last list, the calendar.
#[tauri::command]
pub fn instruments(shared: State<'_, Shared>) -> Result<InstrumentsView, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.instruments())
}

/// One instrument's details panel.
#[tauri::command]
pub fn instrument_details(
    shared: State<'_, Shared>,
    exchange: String,
    name: String,
) -> Result<InstrumentDetails, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    engine.instrument_details(&instrument_key(&exchange, name)?)
}

/// Pick an instrument (rule I1): it streams within the subscription limit.
#[tauri::command]
pub async fn instrument_pick(
    shared: State<'_, Shared>,
    exchange: String,
    name: String,
) -> Result<MarketDataStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    engine.market_data().pick(instrument_key(&exchange, name)?).await
}

/// Unpick an instrument (rule I1): its subscriptions end.
#[tauri::command]
pub async fn instrument_unpick(
    shared: State<'_, Shared>,
    exchange: String,
    name: String,
) -> Result<MarketDataStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    engine.market_data().unpick(instrument_key(&exchange, name)?).await
}

fn instrument_key(exchange: &str, name: String) -> Result<InstrumentKey, Problem> {
    let exchange = Exchange::parse(exchange).ok_or_else(|| {
        Problem::new(
            400,
            "instruments.unknown_exchange",
            format!("Unknown exchange “{exchange}”: NSE or BSE."),
            Uuid::new_v4(),
        )
    })?;
    Ok(InstrumentKey::new(exchange, name))
}
