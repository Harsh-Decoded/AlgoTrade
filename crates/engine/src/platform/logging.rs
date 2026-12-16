//! The app log (decision 0010): JSON lines in daily files rolled at midnight IST in the data folder, plus a readable
//! copy on the console when one is attached (development). Every line carries the mandatory fields of standard 8.2;
//! values with sensitive names are replaced (standard 8.4). The audit log is separate: an append-only database table.

use std::fmt;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use jiff::Timestamp;
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::field::MakeExt;
use tracing_subscriber::fmt::format::{JsonFields, Writer};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormattedFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Registry, reload};

use super::config::LogLevel;
use super::logfile::IstDailyFile;
use super::redact::{REDACTED, is_sensitive_key};

/// Log files are named `app.<IST date>.log` (neutral on purpose, decision 0022).
pub const LOG_FILE_STEM: &str = "app";
/// Optional developer override of the level filter, such as "debug,sqlx=info".
pub const LOG_FILTER_VAR: &str = "APP_LOG";
/// Libraries that are too chatty below WARN.
const QUIET_LIBRARIES: &str = "sqlx=warn,hyper=warn,hyper_util=warn,tower=warn,tao=warn,wry=warn";

/// The fixed fields every line carries.
#[derive(Debug, Clone)]
pub struct LogIdentity {
    pub service: &'static str,
    /// Version and commit, such as "0.1.0+7f3c2e1".
    pub version: String,
    /// "dev" or "prod" (standard 8.2).
    pub environment: &'static str,
    /// "paper" or "live" (standard 8.2, addendum F.1).
    pub mode: &'static str,
}

#[derive(Debug)]
struct Logging {
    filter: reload::Handle<EnvFilter, Registry>,
    guard: Mutex<Option<WorkerGuard>>,
    dir: PathBuf,
}

static LOGGING: OnceLock<Logging> = OnceLock::new();

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("Cannot create the log folder {}: {source}.", path.display())]
    Folder { path: PathBuf, source: std::io::Error },
    #[error("Cannot write in the log folder {}: {source}.", path.display())]
    NotWritable { path: PathBuf, source: std::io::Error },
    #[error("Cannot start the app log: {0}.")]
    Init(String),
}

/// Starts the app log once per process and returns today's log file. A later call (a start-up retry) keeps the same
/// files and only applies the level.
pub fn init(dir: &Path, level: LogLevel, identity: LogIdentity) -> Result<PathBuf, LogError> {
    // Two start-ups at once (tests) must not both try to install the global subscriber.
    static STARTING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = STARTING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(logging) = LOGGING.get() {
        set_level(level);
        return Ok(IstDailyFile::path_at(&logging.dir, LOG_FILE_STEM, Timestamp::now()));
    }
    std::fs::create_dir_all(dir).map_err(|source| LogError::Folder { path: dir.to_path_buf(), source })?;
    let today = IstDailyFile::path_at(dir, LOG_FILE_STEM, Timestamp::now());
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&today)
        .map_err(|source| LogError::NotWritable { path: dir.to_path_buf(), source })?;

    let (writer, guard) = tracing_appender::non_blocking(IstDailyFile::new(dir, LOG_FILE_STEM));
    let (filter, handle) = reload::Layer::new(level_filter(level));
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .fmt_fields(JsonFields::new())
        .event_format(JsonLine::new(identity));
    // The readable console copy redacts the same field names as the files.
    let console_fields = tracing_subscriber::fmt::format::debug_fn(|writer, field, value| match field.name() {
        "message" => write!(writer, "{value:?}"),
        name if is_sensitive_key(name) => write!(writer, "{name}={REDACTED}"),
        name => write!(writer, "{name}={value:?}"),
    })
    .delimited(" ");
    let console_layer = std::io::stderr()
        .is_terminal()
        .then(|| tracing_subscriber::fmt::layer().with_writer(std::io::stderr).fmt_fields(console_fields).compact());
    Registry::default()
        .with(filter)
        .with(file_layer)
        .with(console_layer)
        .try_init()
        .map_err(|e| LogError::Init(e.to_string()))?;

    LOGGING
        .set(Logging { filter: handle, guard: Mutex::new(Some(guard)), dir: dir.to_path_buf() })
        .map_err(|_| LogError::Init("started twice at the same time".to_owned()))?;
    install_panic_hook();
    Ok(today)
}

/// The folder the app log is written in, once started (tests in one process share the first one).
pub fn folder() -> Option<PathBuf> {
    LOGGING.get().map(|logging| logging.dir.clone())
}

/// Applies a new level (settings changed between start-up attempts).
pub fn set_level(level: LogLevel) {
    if let Some(logging) = LOGGING.get()
        && let Err(e) = logging.filter.modify(|filter| *filter = level_filter(level))
    {
        tracing::warn!(event = "log.level_unchanged", error = %e, "Could not change the log level");
    }
}

/// Writes out every buffered line. Call once, as the process ends; nothing is logged to the files afterwards.
pub fn flush() {
    if let Some(logging) = LOGGING.get() {
        // Dropping the guard waits for the writer thread to write what it holds.
        drop(logging.guard.lock().unwrap_or_else(|p| p.into_inner()).take());
    }
}

fn level_filter(level: LogLevel) -> EnvFilter {
    std::env::var(LOG_FILTER_VAR)
        .ok()
        .and_then(|directives| EnvFilter::try_new(directives).ok())
        .unwrap_or_else(|| EnvFilter::new(format!("{},{QUIET_LIBRARIES}", level.as_str())))
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        tracing::error!(event = "app.panic", location = %location, "The app hit an internal error: {info}");
        previous(info);
    }));
}

/// Formats one event as a JSON line with the fields of standard 8.2. Fields of the enclosing spans (trace_id,
/// decision_id, alert_id) are merged in, inner spans winning.
#[derive(Debug)]
struct JsonLine {
    identity: LogIdentity,
    /// Trace id for lines outside any traced work, so every line still has one.
    process_trace_id: String,
}

impl JsonLine {
    fn new(identity: LogIdentity) -> Self {
        Self { identity, process_trace_id: uuid::Uuid::new_v4().simple().to_string() }
    }
}

impl<S> FormatEvent<S, JsonFields> for JsonLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, JsonFields>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let mut fields = Map::new();
        if let Some(scope) = ctx.event_scope() {
            for span in scope.from_root() {
                let extensions = span.extensions();
                if let Some(formatted) = extensions.get::<FormattedFields<JsonFields>>()
                    && let Ok(Value::Object(span_fields)) = serde_json::from_str::<Value>(&formatted.fields)
                {
                    fields.extend(span_fields);
                }
            }
        }
        event.record(&mut JsonVisitor(&mut fields));
        for (name, value) in fields.iter_mut() {
            if is_sensitive_key(name) {
                *value = Value::String(REDACTED.to_owned());
            }
        }

        let mut line = Map::new();
        line.insert("ts".into(), Value::String(format!("{:.3}", Timestamp::now())));
        line.insert("level".into(), Value::String(meta.level().as_str().to_owned()));
        line.insert("service".into(), Value::String(self.identity.service.to_owned()));
        line.insert("version".into(), Value::String(self.identity.version.clone()));
        line.insert("environment".into(), Value::String(self.identity.environment.to_owned()));
        line.insert("mode".into(), Value::String(self.identity.mode.to_owned()));
        let trace_id = fields.remove("trace_id").unwrap_or_else(|| Value::String(self.process_trace_id.clone()));
        line.insert("trace_id".into(), trace_id);
        let event_name = fields.remove("event").unwrap_or_else(|| Value::String(meta.target().to_owned()));
        line.insert("event".into(), event_name);
        line.insert("message".into(), fields.remove("message").unwrap_or(Value::String(String::new())));
        line.insert("target".into(), Value::String(meta.target().to_owned()));
        line.extend(fields);

        let text = serde_json::to_string(&line).map_err(|_| fmt::Error)?;
        writeln!(writer, "{text}")
    }
}

/// Collects an event's fields as JSON values.
struct JsonVisitor<'a>(&'a mut Map<String, Value>);

impl Visit for JsonVisitor<'_> {
    fn record_f64(&mut self, field: &Field, value: f64) {
        let value = serde_json::Number::from_f64(value).map_or_else(|| Value::String(value.to_string()), Value::Number);
        self.0.insert(field.name().to_owned(), value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), Value::from(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        // The whole cause chain (standard 8.4).
        let mut text = value.to_string();
        let mut source = value.source();
        while let Some(cause) = source {
            text.push_str(": ");
            text.push_str(&cause.to_string());
            source = cause.source();
        }
        self.0.insert(field.name().to_owned(), Value::String(text));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_owned(), Value::String(format!("{value:?}")));
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Captured {
        type Writer = Captured;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    fn capture(log: impl FnOnce()) -> Vec<Value> {
        let captured = Captured::default();
        let identity = LogIdentity { service: "app", version: "0.1.0+test".into(), environment: "test", mode: "paper" };
        let subscriber = Registry::default().with(
            tracing_subscriber::fmt::layer()
                .with_writer(captured.clone())
                .fmt_fields(JsonFields::new())
                .event_format(JsonLine::new(identity)),
        );
        tracing::subscriber::with_default(subscriber, log);
        let bytes = captured.0.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    #[test]
    fn writes_every_mandatory_field_and_the_span_trace_id() {
        let lines = capture(|| {
            let span = tracing::info_span!("alert", trace_id = "4bf92f3577b34da6a3ce929d0e0e4736", decision_id = 1046);
            let _entered = span.enter();
            tracing::info!(event = "alert.received", strategy = "DEMO", handled_us = 2_811, "Alert accepted");
        });
        let line = &lines[0];
        for field in ["ts", "level", "service", "version", "environment", "mode", "trace_id", "event", "message"] {
            assert!(line.get(field).is_some(), "{field} missing in {line}");
        }
        assert_eq!(line["trace_id"], "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(line["event"], "alert.received");
        assert_eq!(line["message"], "Alert accepted");
        assert_eq!(line["decision_id"], 1046);
        assert_eq!(line["handled_us"], 2_811);
        let ts = line["ts"].as_str().unwrap();
        assert!(ts.ends_with('Z') && ts.len() == "2026-12-14T05:53:05.094Z".len(), "UTC with milliseconds: {ts}");
    }

    #[test]
    fn redacts_secrets_tokens_passwords_and_the_broker_login_values() {
        let lines = capture(|| {
            let span = tracing::info_span!("login", access_token = "tok-in-span-123");
            let _entered = span.enter();
            tracing::warn!(
                event = "test.redaction",
                secret = "s3cret-value",
                db_password = "pw-value",
                api_key = "key-value",
                account_number = "1234567890",
                session_token = "v2.local.session-value",
                return_address = "https://broker-login.invalid/return?accessToken=at-value",
                unique_key = "uk-value",
                "Checking redaction"
            );
        });
        let text = lines[0].to_string();
        for leaked in [
            "s3cret-value",
            "pw-value",
            "key-value",
            "1234567890",
            "tok-in-span-123",
            "session-value",
            "at-value",
            "uk-value",
        ] {
            assert!(!text.contains(leaked), "{leaked} leaked: {text}");
        }
        assert_eq!(lines[0]["secret"], REDACTED);
        assert_eq!(lines[0]["access_token"], REDACTED);
        assert_eq!(lines[0]["return_address"], REDACTED, "brief ALG-6 rule E3");
    }

    #[test]
    fn gives_lines_outside_traced_work_a_trace_id_and_an_event_name() {
        let lines = capture(|| tracing::info!("No event name given"));
        assert_eq!(lines[0]["trace_id"].as_str().unwrap().len(), 32);
        assert_eq!(lines[0]["event"], module_path!());
    }
}
