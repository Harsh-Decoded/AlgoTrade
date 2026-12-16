//! The tray (brief ALG-8 K1, K2; PICK 37; flow answer 5): closing the window keeps the app running in the tray, so
//! alerts, timers, the missing-signal watch and the minute match carry on. The tray menu opens the window, or opens it
//! with the Stop new orders or Quit dialog: only Quit asks first, and the window asks (it names the runs that hold
//! positions). The first close to the tray shows a desktop notification. Where the desktop shows no tray (some Linux
//! desktops), closing the window asks whether to quit instead, so the app is never left running out of reach.

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::menu::{Menu, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, CloseRequestApi, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::state::Shared;

/// The window hears the tray's menu, and a close where there is no tray, as `tray-action`.
pub const TRAY_ACTION_EVENT: &str = "tray-action";

const OPEN: &str = "tray.open";
const STOP_NEW_ORDERS: &str = "tray.stop_new_orders";
const QUIT: &str = "tray.quit";

/// What the window should open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayAction {
    /// The Stop new orders dialog (rule F5).
    StopNewOrders,
    /// The Quit dialog, from the tray's menu.
    Quit,
    /// The Quit dialog, because the window was closed on a desktop without a tray (K2).
    QuitWithoutTray,
}

/// Managed state: whether the tray icon exists, and whether the first close to it has been told (PICK 37).
pub struct Tray {
    icon: Option<TrayIcon>,
    product: String,
    told: AtomicBool,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray")
            .field("icon", &self.icon.as_ref().map(|icon| icon.id().clone()))
            .field("product", &self.product)
            .field("told", &self.told)
            .finish()
    }
}

/// Builds the tray icon with its menu. Without one (the desktop's tray library is missing), the app runs without a
/// tray and closing the window asks to quit.
pub fn build(app: &AppHandle, product: &str) -> Tray {
    let icon = match build_icon(app, product) {
        Ok(icon) => Some(icon),
        Err(why) => {
            tracing::warn!(event = "tray.unavailable", reason = %why, "No tray icon: closing the window asks to quit");
            None
        }
    };
    Tray { icon, product: product.to_owned(), told: AtomicBool::new(false) }
}

fn build_icon(app: &AppHandle, product: &str) -> Result<TrayIcon, String> {
    let open =
        MenuItem::with_id(app, OPEN, format!("Open {product}"), true, None::<&str>).map_err(|e| e.to_string())?;
    let stop =
        MenuItem::with_id(app, STOP_NEW_ORDERS, "Stop new orders…", true, None::<&str>).map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, QUIT, "Quit…", true, None::<&str>).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(app, &[&open, &stop, &quit]).map_err(|e| e.to_string())?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(product)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        });
    if let Some(image) = app.default_window_icon() {
        builder = builder.icon(image.clone());
    }
    // On Linux the tray library is loaded when the first icon is built, and its loader panics when the desktop has no
    // AppIndicator library: that means no tray, not a failed start. The panic stays inside this call.
    match panic::catch_unwind(AssertUnwindSafe(|| builder.build(app))) {
        Ok(Ok(icon)) => Ok(icon),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("the desktop's tray library (AppIndicator) could not be loaded".to_owned()),
    }
}

fn on_menu(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        OPEN => show_window(app),
        STOP_NEW_ORDERS => ask_window(app, TrayAction::StopNewOrders),
        QUIT => ask_window(app, TrayAction::Quit),
        _ => {}
    }
}

/// The main window's close button (K1, K2). While no engine runs (start-up failed or is still under way), closing
/// quits as before: nothing would carry on in the tray.
pub fn on_close_requested(app: &AppHandle, api: &CloseRequestApi) {
    if app.state::<Shared>().engine().is_none() {
        return;
    }
    let tray = app.state::<Tray>();
    if tray.icon.is_some() && tray_shows() {
        api.prevent_close();
        if let Some(window) = app.get_webview_window("main")
            && let Err(e) = window.hide()
        {
            tracing::warn!(event = "ui.hide_failed", error = %e, "Could not hide the window");
            return;
        }
        tracing::info!(event = "window.to_tray", "The window was closed; the app keeps running in the tray");
        if !tray.told.swap(true, Ordering::Relaxed) {
            notify_in_tray(app, &tray.product);
        }
        return;
    }
    api.prevent_close();
    ask_window(app, TrayAction::QuitWithoutTray);
}

fn notify_in_tray(app: &AppHandle, product: &str) {
    let shown = app
        .notification()
        .builder()
        .title(format!("{product} keeps running"))
        .body("Alerts, timers and the minute match carry on. Open it, or quit, from its tray icon.")
        .show();
    if let Err(e) = shown {
        tracing::warn!(event = "ui.notification_failed", error = %e, "Could not show a desktop notification");
    }
}

/// Shows the main window in front.
pub fn show_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let shown = window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus());
    if let Err(e) = shown {
        tracing::warn!(event = "ui.show_failed", error = %e, "Could not show the window");
    }
}

/// Shows the main window and has it open a dialog.
fn ask_window(app: &AppHandle, action: TrayAction) {
    show_window(app);
    if let Err(e) = app.emit_to("main", TRAY_ACTION_EVENT, action) {
        tracing::warn!(event = "ui.emit_failed", error = %e, "Could not ask the window to open a dialog");
    }
}

/// Whether the desktop shows tray icons now. On Linux an icon shows only where a StatusNotifier host runs (KDE,
/// Ubuntu's desktop, most panels); without one it would be invisible and a hidden window out of reach.
#[cfg(target_os = "linux")]
fn tray_shows() -> bool {
    use std::time::Duration;

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    const ASK_TIMEOUT: Duration = Duration::from_millis(500);
    let Ok(bus) = dbus::blocking::Connection::new_session() else {
        return false;
    };
    let proxy = bus.with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", ASK_TIMEOUT);
    proxy
        .method_call::<(bool,), _, _, _>("org.freedesktop.DBus", "NameHasOwner", (WATCHER,))
        .is_ok_and(|(owned,)| owned)
}

#[cfg(not(target_os = "linux"))]
fn tray_shows() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window opens its dialogs from these names (ui/src/lib/engine/live.ts): Stop new orders (F5) and Quit (K1),
    /// which says why it asks when the desktop shows no tray (K2).
    #[test]
    fn k1_k2_tray_actions_are_named_as_the_window_listens_for_them() {
        let name = |action| serde_json::to_string(&action).unwrap();
        assert_eq!(name(TrayAction::StopNewOrders), "\"stop_new_orders\"");
        assert_eq!(name(TrayAction::Quit), "\"quit\"");
        assert_eq!(name(TrayAction::QuitWithoutTray), "\"quit_without_tray\"");
        assert_eq!(TRAY_ACTION_EVENT, "tray-action");
    }
}
