//! The login window (brief ALG-6 rules B2, B3 and B7; decision 0028): a second window that shows the broker's own
//! login page, where the person types their user ID, password and TOTP. The app adds no script to that page and reads
//! nothing typed in it: it only sees the addresses the window is sent to. When the broker sends the window to the
//! account's return URL, the app hands that address (which carries the access token) to the accounts service and
//! closes the window before the address loads, so any return URL registered with the key works.
//!
//! The window opens only https pages (plain http only on the login page's own server, when the account's server was
//! typed as http://: brief ALG-11 rule H3), refuses pop-ups, downloads and device permissions, keeps nothing on disk
//! (a private session each time) and is named in no capability, so the broker's page cannot call the app's commands
//! (Tauri refuses commands from remote pages that no capability names).
//! Closing it cancels the login; it closes by itself when the login ends some other way (Cancel login, the 10-minute
//! limit). The return address is never logged or shown.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use engine::accounts::{Accounts, CancelReason, LoginStage, LoginStart, address_without_query};
use engine::problem::Problem;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use uuid::Uuid;

/// The window's first size and the smallest it can be made.
const SIZE: (f64, f64) = (960.0, 720.0);
const MIN_SIZE: (f64, f64) = (640.0, 480.0);
/// Every login window's label starts with this, followed by the login id.
const LABEL_PREFIX: &str = "login-";

/// One login window's state, shared by its handlers.
struct Watched {
    start: LoginStart,
    /// Set once the broker sent the window to the return URL: the window then closes without cancelling.
    returned: AtomicBool,
}

impl Watched {
    fn login_id(&self) -> Uuid {
        self.start.login_id
    }
}

fn label(login_id: Uuid) -> String {
    format!("{LABEL_PREFIX}{}", login_id.simple())
}

/// "Log in to CLIENT-04 — https://xts.example.com/interactive/thirdparty": the page's address without the part after
/// "?", so the person can see whose page it is (rule B7) while the API key in the query stays out of sight.
fn title(account_name: &str, page: &Url) -> String {
    format!("Log in to {account_name} — {}", address_without_query(page))
}

/// Whether the accounts service still waits for the broker's page in this login.
fn still_waiting(accounts: &Accounts, login_id: Uuid) -> bool {
    accounts.status().login.is_some_and(|login| login.login_id == login_id && login.stage == LoginStage::Waiting)
}

/// Opens the login window for a login that waits for the broker's page. If the window cannot be opened, the login is
/// cancelled and the problem says why.
pub fn open(app: &AppHandle, accounts: &Accounts, start: LoginStart) -> Result<(), Problem> {
    let login_id = start.login_id;
    let watched = Arc::new(Watched { start, returned: AtomicBool::new(false) });
    match build(app, accounts, &watched) {
        Ok(()) => {
            close_when_done(app, accounts, login_id);
            Ok(())
        }
        Err(e) => {
            let trace_id = Uuid::new_v4();
            tracing::error!(event = "broker_login.window_failed", trace_id = %trace_id.simple(), login_id = %login_id, error = %e, "The login window could not be opened");
            let accounts = accounts.clone();
            tauri::async_runtime::spawn(async move {
                let _ = accounts.cancel_login(login_id, CancelReason::WindowFailed).await;
            });
            Err(Problem::new(
                500,
                "desktop.login_window_failed",
                format!("The login window could not be opened: {e}. Nothing was kept."),
                trace_id,
            ))
        }
    }
}

fn build(app: &AppHandle, accounts: &Accounts, watched: &Arc<Watched>) -> tauri::Result<()> {
    let start = &watched.start;
    let login_id = watched.login_id();
    let account_name = start.account_name.clone();
    let mut builder = WebviewWindowBuilder::new(app, label(login_id), WebviewUrl::External(start.page().clone()))
        .title(title(&account_name, start.page()))
        .inner_size(SIZE.0, SIZE.1)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .incognito(true)
        .devtools(false)
        .focused(true)
        .on_navigation(navigation_handler(app, accounts, watched))
        .on_new_window(move |url, _features| {
            tracing::info!(event = "broker_login.popup_refused", login_id = %login_id, scheme = url.scheme(), host = url.host_str().unwrap_or_default(), "The login window refused a new window");
            NewWindowResponse::Deny
        })
        .on_download(move |_webview, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                tracing::info!(event = "broker_login.download_refused", login_id = %login_id, scheme = url.scheme(), host = url.host_str().unwrap_or_default(), "The login window refused a download");
            }
            false
        })
        .on_permission_request(move |_webview, kind| {
            tracing::info!(event = "broker_login.permission_refused", login_id = %login_id, permission = %kind, "The login window refused a permission request");
            PermissionResponse::Deny
        })
        .on_page_load({
            let accounts = accounts.clone();
            let watched = Arc::clone(watched);
            move |window, payload| {
                let url = payload.url();
                if watched.start.is_return_address(url) || !watched.start.may_open(url) {
                    return;
                }
                match payload.event() {
                    // the title follows the page in the window (rule B7)
                    PageLoadEvent::Started => {
                        let _ = window.set_title(&title(&watched.start.account_name, url));
                    }
                    PageLoadEvent::Finished => accounts.login_page_opened(watched.login_id()),
                }
            }
        });
    // in front of the app's window, so the login window is not lost behind it
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main)?;
    }
    let window = builder.center().build()?;
    let accounts = accounts.clone();
    let watched = Arc::clone(watched);
    window.on_window_event(move |event| {
        if !matches!(event, WindowEvent::Destroyed) || watched.returned.load(Ordering::SeqCst) {
            return;
        }
        // closed before the broker returned: the login is cancelled and nothing is kept
        let login_id = watched.login_id();
        if still_waiting(&accounts, login_id) {
            let accounts = accounts.clone();
            tauri::async_runtime::spawn(async move {
                let _ = accounts.cancel_login(login_id, CancelReason::WindowClosed).await;
            });
        }
    });
    tracing::info!(event = "broker_login.window_opened", login_id = %login_id, "The login window opened");
    Ok(())
}

/// Rule B2: the return address is caught before it loads; rule B7: only pages the window may open are loaded.
fn navigation_handler(
    app: &AppHandle,
    accounts: &Accounts,
    watched: &Arc<Watched>,
) -> impl Fn(&Url) -> bool + Send + 'static {
    let app = app.clone();
    let accounts = accounts.clone();
    let watched = Arc::clone(watched);
    move |url: &Url| {
        if watched.start.is_return_address(url) {
            if !watched.returned.swap(true, Ordering::SeqCst) {
                let (app, accounts, login_id, returned) =
                    (app.clone(), accounts.clone(), watched.login_id(), url.clone());
                tauri::async_runtime::spawn(async move {
                    close(&app, login_id);
                    // a failure is in the published status (the dialog shows it) and in the service's log
                    if let Err(problem) = accounts.login_returned(login_id, returned).await {
                        tracing::debug!(event = "broker_login.return_failed", login_id = %login_id, code = %problem.code, trace_id = %problem.trace_id.simple(), "The login did not finish");
                    }
                });
            }
            return false;
        }
        if !watched.start.may_open(url) {
            tracing::warn!(event = "broker_login.page_refused", login_id = %watched.login_id(), scheme = url.scheme(), host = url.host_str().unwrap_or_default(), "The login window refused a page it may not open");
            return false;
        }
        true
    }
}

/// Closes the window once the login no longer waits for the broker's page: it finished, was cancelled in the app or
/// ran out of time.
fn close_when_done(app: &AppHandle, accounts: &Accounts, login_id: Uuid) {
    let app = app.clone();
    let accounts = accounts.clone();
    let mut published = accounts.watch();
    tauri::async_runtime::spawn(async move {
        loop {
            published.borrow_and_update();
            if !still_waiting(&accounts, login_id) || published.changed().await.is_err() {
                close(&app, login_id);
                return;
            }
        }
    });
}

/// Closes a login's window, if it is still open.
pub fn close(app: &AppHandle, login_id: Uuid) {
    if let Some(window) = app.get_webview_window(&label(login_id))
        && let Err(e) = window.destroy()
    {
        tracing::warn!(event = "broker_login.window_close_failed", login_id = %login_id, error = %e, "Could not close the login window");
    }
}

/// Brings a login's window to the front ("Show login window").
pub fn show(app: &AppHandle, login_id: Uuid) -> Result<(), Problem> {
    let window = app.get_webview_window(&label(login_id)).ok_or_else(|| {
        Problem::new(404, "desktop.no_login_window", "The login window is no longer open.", Uuid::new_v4())
    })?;
    let _ = window.unminimize();
    let _ = window.show();
    window.set_focus().map_err(|e| {
        Problem::new(
            500,
            "desktop.login_window_failed",
            format!("The login window could not be shown: {e}."),
            Uuid::new_v4(),
        )
    })
}

/// Closes every login window: the app's own window has closed, so the app is quitting.
pub fn close_all(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(LABEL_PREFIX) {
            let _ = window.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b7_the_title_names_the_account_and_the_page_without_its_query() {
        let page = Url::parse("https://xts.example.com/interactive/thirdparty?appKey=key-value-1&returnURL=x").unwrap();
        let shown = title("CLIENT-04", &page);
        assert_eq!(shown, "Log in to CLIENT-04 — https://xts.example.com/interactive/thirdparty");
        assert!(!shown.contains("key-value-1"));
    }

    #[test]
    fn each_login_has_its_own_window_label() {
        let id = Uuid::parse_str("0b6c7d1e-2f3a-4b5c-8d9e-0f1a2b3c4d5e").unwrap();
        assert_eq!(label(id), "login-0b6c7d1e2f3a4b5c8d9e0f1a2b3c4d5e");
        assert!(label(id).starts_with(LABEL_PREFIX));
    }
}
