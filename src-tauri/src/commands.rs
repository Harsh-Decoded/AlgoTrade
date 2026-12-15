//! The commands the window calls (ui/src/lib/engine/api.ts). A failure answers with the engine's Problem shape
//! (RFC 9457, standard 12.3), so the window shows the same detail, code and trace id everywhere.

use domain::instruments::{Exchange, InstrumentKey};
use engine::accounts::view::BrokerView;
use engine::accounts::{
    AccountsStatus, AddAccount, CancelReason, EditAccount, HistoryRow, LinkAgain, LoginStart, SessionLogRow,
};
use engine::dashboard::DashboardSnapshot;
use engine::instruments::screen::{InstrumentDetails, InstrumentsView};
use engine::market_data::{CheckReport, LogRow, MarketDataStatus, PricesView, SetUp, TickersView};
use engine::platform::config::Secret;
use engine::problem::Problem;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

use crate::login_window;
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

/// The Client accounts screen's state, the header's account picker and the Broker light (brief ALG-6 part 6a).
#[tauri::command]
pub fn accounts_status(shared: State<'_, Shared>) -> Result<AccountsStatus, Problem> {
    Ok(shared.engine().ok_or_else(not_running)?.accounts().status())
}

/// The account history from the audit log, newest first.
#[tauri::command]
pub async fn accounts_history(shared: State<'_, Shared>) -> Result<Vec<HistoryRow>, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().history().await
}

/// Today's broker session log for every account, newest first.
#[tauri::command]
pub async fn accounts_log(shared: State<'_, Shared>) -> Result<Vec<SessionLogRow>, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts_log().await
}

/// Opens the login window for a login that waits for the broker's page, then answers with the status that shows it.
fn opened(app: &AppHandle, shared: &State<'_, Shared>, start: LoginStart) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    login_window::open(app, engine.accounts(), start)?;
    Ok(engine.accounts().status())
}

/// "Log in" in the Add account dialog (rules A3 and B2): the key and secret go straight into the engine's `Secret`,
/// which never shows them; they are kept only once the login works.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // one argument per field of the dialog, as the window sends them
pub async fn account_add(
    app: AppHandle,
    shared: State<'_, Shared>,
    provider: String,
    name: String,
    server: String,
    key: String,
    secret: String,
    return_url: String,
) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let request = AddAccount { provider, name, server, key: Secret::new(key), secret: Secret::new(secret), return_url };
    let start = engine.accounts().add(request).await?;
    opened(&app, &shared, start)
}

/// "Log in" or "Log in again" with the saved keys (rule B5).
#[tauri::command]
pub async fn account_log_in(
    app: AppHandle,
    shared: State<'_, Shared>,
    account_id: Uuid,
) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let start = engine.accounts().log_in(account_id).await?;
    opened(&app, &shared, start)
}

/// "Link again" for an unlinked account (rule A9): the keys typed again and a new login.
#[tauri::command]
pub async fn account_link_again(
    app: AppHandle,
    shared: State<'_, Shared>,
    account_id: Uuid,
    server: String,
    key: String,
    secret: String,
    return_url: String,
) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let request = LinkAgain { account_id, server, key: Secret::new(key), secret: Secret::new(secret), return_url };
    let start = engine.accounts().link_again(request).await?;
    opened(&app, &shared, start)
}

/// "Save" in the Edit dialog (rule A8): a new name or return URL is saved at once; a new server, key or secret opens
/// the login window. An empty key or secret keeps the saved one.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // one argument per field of the dialog, as the window sends them
pub async fn account_edit(
    app: AppHandle,
    shared: State<'_, Shared>,
    account_id: Uuid,
    name: String,
    server: String,
    key: String,
    secret: String,
    return_url: String,
) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let typed = |text: String| (!text.trim().is_empty()).then(|| Secret::new(text));
    let request = EditAccount { account_id, name, server, key: typed(key), secret: typed(secret), return_url };
    match engine.accounts().edit(request).await? {
        Some(start) => opened(&app, &shared, start),
        None => Ok(engine.accounts().status()),
    }
}

/// "Cancel login" while the broker's page waits, or Cancel on a dealer key's client choice: nothing is kept.
#[tauri::command]
pub async fn account_cancel_login(
    app: AppHandle,
    shared: State<'_, Shared>,
    login_id: Uuid,
) -> Result<AccountsStatus, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    let status = engine.accounts().cancel_login(login_id, CancelReason::YouCancelled).await;
    login_window::close(&app, login_id);
    status
}

/// "Show login window": brings the login window to the front.
#[tauri::command]
pub fn account_show_login_window(app: AppHandle, login_id: Uuid) -> Result<(), Problem> {
    login_window::show(&app, login_id)
}

/// A dealer key's client for the account (rule A6).
#[tauri::command]
pub async fn account_pick_client(
    shared: State<'_, Shared>,
    login_id: Uuid,
    client_code: String,
) -> Result<AccountsStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().pick_client(login_id, client_code).await
}

/// "Log out": ends the account's API session at the broker and removes it from the key store (rule B4).
#[tauri::command]
pub async fn account_log_out(shared: State<'_, Shared>, account_id: Uuid) -> Result<AccountsStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().log_out(account_id).await
}

/// "Unlink" (rule A9): logs out and removes the key, secret and session; the account stays, unlinked.
#[tauri::command]
pub async fn account_unlink(shared: State<'_, Shared>, account_id: Uuid) -> Result<AccountsStatus, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().unlink(account_id).await
}

/// The Interactive API screen's view of an account (rules C1-C5). The screen asks every few seconds while it shows
/// the account, and each ask keeps its reads going: the margin every 15 s, the order book and positions every 10 s
/// (rules C2 and C3).
#[tauri::command]
pub fn interactive_view(shared: State<'_, Shared>, account_id: Uuid) -> Result<BrokerView, Problem> {
    let engine = shared.engine().ok_or_else(not_running)?;
    engine.accounts().keep_reading(account_id);
    engine.broker_view(account_id)
}

/// One account's session log, any day, newest first (rule C6).
#[tauri::command]
pub async fn account_log(shared: State<'_, Shared>, account_id: Uuid) -> Result<Vec<SessionLogRow>, Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().account_log(account_id).await
}

/// "Check margin" (rule C2): answers once the read has ended; the screen shows its result.
#[tauri::command]
pub async fn account_check_margin(shared: State<'_, Shared>, account_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().check_margin(account_id).await
}

/// "Try now" after a failed read (rules C2 and C3): reads the margin, order book and positions now.
#[tauri::command]
pub async fn account_refresh_now(shared: State<'_, Shared>, account_id: Uuid) -> Result<(), Problem> {
    shared.engine().ok_or_else(not_running)?.accounts().refresh_now(account_id).await
}
