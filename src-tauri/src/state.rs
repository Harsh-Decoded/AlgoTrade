//! The desktop shell's state machine: starting, running (an engine), failed (the start-up report), stopping. Every
//! change is sent to the window as `app-state`; engine events are forwarded as `engine-event`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use engine::events::EngineEvent;
use engine::{Check, CheckName, CheckState, Engine, EngineOptions, StartupReport, VersionInfo};
use tauri::{AppHandle, Emitter, ExitRequestApi, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::view::{AppStateView, PhaseView, about_view, report_view};

/// Window events: the shell's state, each engine event, and "events were dropped, read the snapshot again".
pub const APP_STATE_EVENT: &str = "app-state";
pub const ENGINE_EVENT: &str = "engine-event";
pub const ENGINE_LAGGED_EVENT: &str = "engine-lagged";

#[derive(Debug)]
enum Phase {
    Starting,
    Running(Engine),
    Failed(StartupReport),
    Stopping,
    /// The engine has stopped; the next exit request is let through.
    Stopped,
}

#[derive(Debug)]
struct Current {
    phase: Phase,
    revision: u64,
}

/// The folders the shell finds for the engine.
#[derive(Debug)]
pub struct Folders {
    /// The data folder; None when the operating system gives no user data folder (start-up then reports it).
    pub data_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// The PostgreSQL an installed copy carries (brief ALG-10 rule C1); None when run from the source code.
    pub postgres: Option<PathBuf>,
}

/// Shared with every command through Tauri's managed state.
#[derive(Debug)]
pub struct Shared {
    current: Mutex<Current>,
    /// None when the user data folder could not be found; start-up then reports it.
    options: Option<EngineOptions>,
    home: Option<PathBuf>,
    version: VersionInfo,
}

impl Shared {
    pub fn new(folders: Folders, version: VersionInfo, product: &str) -> Self {
        let Folders { data_dir, home, postgres } = folders;
        Self {
            current: Mutex::new(Current { phase: Phase::Starting, revision: 0 }),
            options: data_dir.map(|data_dir| EngineOptions {
                data_dir,
                version: version.clone(),
                product: product.to_owned(),
                clock: None,
                lookup: None,
                postgres,
                database_keys: None,
            }),
            home,
            version,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Current> {
        // a panic while the lock was held leaves a phase that is still whole: keep going with it
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, phase: Phase) {
        let mut current = self.lock();
        current.phase = phase;
        current.revision += 1;
    }

    pub fn view(&self) -> AppStateView {
        let current = self.lock();
        let home = self.home.as_deref();
        let phase = match &current.phase {
            Phase::Starting => PhaseView::Starting,
            Phase::Running(engine) => {
                PhaseView::Running { about: about_view(&engine.about(), home), health: engine.health() }
            }
            Phase::Failed(report) => PhaseView::Failed { report: report_view(report, home) },
            Phase::Stopping | Phase::Stopped => PhaseView::Stopping,
        };
        AppStateView { revision: current.revision, version: self.version.clone(), phase }
    }

    /// The running engine, if any.
    pub fn engine(&self) -> Option<Engine> {
        match &self.lock().phase {
            Phase::Running(engine) => Some(engine.clone()),
            _ => None,
        }
    }

    /// The log folder: known once start-up has run (or failed).
    pub fn log_folder(&self) -> Option<PathBuf> {
        match &self.lock().phase {
            Phase::Running(engine) => Some(engine.about().log_folder),
            Phase::Failed(report) => Some(report.log_folder.clone()),
            _ => None,
        }
    }
}

fn shared(app: &AppHandle) -> tauri::State<'_, Shared> {
    app.state::<Shared>()
}

fn announce(app: &AppHandle) {
    if let Err(e) = app.emit(APP_STATE_EVENT, shared(app).view()) {
        tracing::warn!(event = "ui.emit_failed", error = %e, "Could not tell the window the app state");
    }
}

/// Starts the engine in the background; the window hears `app-state` when it runs or fails.
pub fn start(app: &AppHandle) {
    shared(app).set(Phase::Starting);
    announce(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match shared(&app).options.clone() {
            Some(options) => engine::start(&options).await,
            None => Err(no_data_folder()),
        };
        match result {
            Ok(engine) => {
                forward_events(&app, &engine);
                shared(&app).set(Phase::Running(engine));
            }
            Err(report) => shared(&app).set(Phase::Failed(report)),
        }
        announce(&app);
    });
}

/// Retry after a failed start-up; anything else is left as it is.
pub fn retry(app: &AppHandle) {
    if matches!(shared(app).lock().phase, Phase::Failed(_)) {
        start(app);
    }
}

/// Every engine event goes to the window, in order. A window that falls behind loses the oldest events and is told
/// to read the Dashboard snapshot again.
fn forward_events(app: &AppHandle, engine: &Engine) {
    let mut events = engine.subscribe();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    emit_event(&app, &event);
                    // The test alert of Settings reaches the desktop like any alert (brief ALG-8c rule F3).
                    if let EngineEvent::Notice { title, text, .. } | EngineEvent::TestNotice { title, text, .. } =
                        &event
                    {
                        notify_desktop(&app, title, text);
                    }
                }
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(
                        event = "ui.events_lagged",
                        missed,
                        "The window fell behind; it reads the Dashboard again"
                    );
                    let _ = app.emit(ENGINE_LAGGED_EVENT, missed);
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// An alert also goes to the desktop's notifications (decision 0011; brief ALG-5 rule H2) while the window is not in
/// front, where the in-app alert is already seen. A desktop without a notification service only logs it.
fn notify_desktop(app: &AppHandle, title: &str, text: &str) {
    let in_front = app.get_webview_window("main").and_then(|window| window.is_focused().ok()).unwrap_or(false);
    if in_front {
        return;
    }
    if let Err(e) = app.notification().builder().title(title).body(text).show() {
        tracing::warn!(event = "ui.notification_failed", error = %e, "Could not show a desktop notification");
    }
}

fn emit_event(app: &AppHandle, event: &EngineEvent) {
    if let Err(e) = app.emit(ENGINE_EVENT, event) {
        tracing::warn!(event = "ui.emit_failed", error = %e, "Could not pass an engine event to the window");
    }
}

/// Closing the window or Quit: a running engine stops in order first (no new alerts, queued decisions finished,
/// `app.stop` audited, standard 9.8), then the app exits.
pub fn on_exit_requested(app: &AppHandle, api: &ExitRequestApi) {
    let state = shared(app);
    let engine = {
        let mut current = state.lock();
        match std::mem::replace(&mut current.phase, Phase::Stopping) {
            Phase::Running(engine) => {
                current.revision += 1;
                engine
            }
            // already stopping: wait for it
            Phase::Stopping => {
                api.prevent_exit();
                return;
            }
            // nothing runs (starting, failed or stopped): let the exit through
            other => {
                current.phase = other;
                return;
            }
        }
    };
    api.prevent_exit();
    announce(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        engine.shutdown().await;
        shared(&app).set(Phase::Stopped);
        app.exit(0);
    });
}

/// The report shown when the operating system gives no user data folder (and APP_DATA_DIR is not set).
fn no_data_folder() -> StartupReport {
    let check = |name, state, detail: &str| Check { name, state, detail: detail.to_owned() };
    StartupReport {
        trace_id: Uuid::new_v4(),
        checks: vec![
            check(
                CheckName::Settings,
                CheckState::Failed,
                "The user data folder could not be found. Set APP_DATA_DIR to a folder for the settings and logs, then press Retry.",
            ),
            check(CheckName::LogFolder, CheckState::Skipped, "Not checked yet: it waits for the settings."),
            check(CheckName::Database, CheckState::Skipped, "Not checked yet: it waits for the settings."),
            check(CheckName::AlertReceiver, CheckState::Skipped, "Not checked yet: it waits for the database."),
        ],
        settings_file: PathBuf::new(),
        log_folder: PathBuf::new(),
        log_file: None,
    }
}

/// The PostgreSQL an installed copy carries (brief ALG-10 rule C1): the installer puts it in `postgresql/` among the
/// app's resources. A debug build runs from the source code and uses the development database ("just db-up").
pub fn bundled_postgres(app: &AppHandle) -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    app.path().resource_dir().ok().map(|dir| dir.join(BUNDLED_POSTGRES_FOLDER))
}

/// The resource folder that holds PostgreSQL; src-tauri/tauri.release.conf.json puts it there.
const BUNDLED_POSTGRES_FOLDER: &str = "postgresql";

/// The data folder: APP_DATA_DIR when set (development: .dev), else the user data folder named after the product
/// (decision 0023, pick 6).
pub fn data_dir(app: &AppHandle, data_folder: &str) -> Option<PathBuf> {
    match std::env::var_os("APP_DATA_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => std::path::absolute(Path::new(&dir)).ok(),
        None => app.path().data_dir().ok().map(|dir| dir.join(data_folder)),
    }
}
