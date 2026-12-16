//! What the window is told about the shell's state: the JSON shapes of ui/src/lib/engine/types.ts. Paths under the
//! home folder are shown from `~`, which is shorter and keeps the user name out of copied details.

use std::path::{MAIN_SEPARATOR, Path};

use engine::health::Health;
use engine::platform::config::TradingMode;
use engine::{About, Check, StartupReport, VersionInfo};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct AppStateView {
    /// Grows with every change, so the window never takes an older answer over a newer one.
    pub revision: u64,
    pub version: VersionInfo,
    #[serde(flatten)]
    pub phase: PhaseView,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PhaseView {
    Starting,
    Running {
        about: AboutView,
        health: Health,
    },
    Failed {
        report: ReportView,
    },
    /// Quitting: the engine stops in order, then the app exits.
    Stopping,
}

#[derive(Debug, Clone, Serialize)]
pub struct AboutView {
    pub version: String,
    pub commit: String,
    pub built_at: String,
    pub mode: TradingMode,
    pub database: String,
    pub alert_receiver: String,
    pub settings_file: String,
    pub log_folder: String,
    pub log_file: String,
    pub log_level: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportView {
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
    pub checks: Vec<Check>,
    pub settings_file: String,
    pub log_folder: String,
    pub log_file: Option<String>,
}

/// A path as shown: `~/…` under the home folder, else in full.
pub fn shown_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Free text with the home folder written as `~` wherever a path inside it appears.
pub fn shown_text(text: &str, home: Option<&Path>) -> String {
    match home {
        Some(home) => text.replace(&format!("{}{MAIN_SEPARATOR}", home.display()), &format!("~{MAIN_SEPARATOR}")),
        None => text.to_owned(),
    }
}

pub fn about_view(about: &About, home: Option<&Path>) -> AboutView {
    AboutView {
        version: about.version.clone(),
        commit: about.commit.clone(),
        built_at: about.built_at.clone(),
        mode: about.mode,
        database: about.database.clone(),
        alert_receiver: about.alert_receiver.clone(),
        settings_file: shown_path(&about.settings_file, home),
        log_folder: shown_path(&about.log_folder, home),
        log_file: shown_path(&about.log_file, home),
        log_level: about.log_level,
    }
}

pub fn report_view(report: &StartupReport, home: Option<&Path>) -> ReportView {
    ReportView {
        trace_id: report.trace_id,
        checks: report.checks.iter().map(|c| Check { detail: shown_text(&c.detail, home), ..c.clone() }).collect(),
        settings_file: shown_path(&report.settings_file, home),
        log_folder: shown_path(&report.log_folder, home),
        log_file: report.log_file.as_deref().map(|p| shown_path(p, home)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn home() -> PathBuf {
        PathBuf::from(format!("{MAIN_SEPARATOR}home{MAIN_SEPARATOR}smit"))
    }

    #[test]
    fn shows_paths_under_home_from_the_tilde() {
        let file = home().join("AlgoTrade").join("settings.toml");
        assert_eq!(
            shown_path(&file, Some(&home())),
            format!("~{MAIN_SEPARATOR}AlgoTrade{MAIN_SEPARATOR}settings.toml")
        );
        assert_eq!(shown_path(&home(), Some(&home())), "~");
    }

    #[test]
    fn leaves_other_paths_and_lookalike_folders_whole() {
        let other = PathBuf::from(format!("{MAIN_SEPARATOR}opt{MAIN_SEPARATOR}data"));
        assert_eq!(shown_path(&other, Some(&home())), other.display().to_string());
        let lookalike = format!("{}x{MAIN_SEPARATOR}logs", home().display());
        assert_eq!(shown_text(&lookalike, Some(&home())), lookalike);
    }

    #[test]
    fn shortens_paths_inside_sentences() {
        let text =
            format!("Cannot read {}{MAIN_SEPARATOR}AlgoTrade{MAIN_SEPARATOR}settings.toml: missing.", home().display());
        assert_eq!(
            shown_text(&text, Some(&home())),
            format!("Cannot read ~{MAIN_SEPARATOR}AlgoTrade{MAIN_SEPARATOR}settings.toml: missing.")
        );
    }
}
