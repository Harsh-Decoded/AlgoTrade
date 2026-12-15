//! Where the engine keeps its files. The desktop shell picks the data folder (decision 0023, pick 6): the user data
//! folder named after the product, or `.dev/` in development.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub settings_file: PathBuf,
    pub log_dir: PathBuf,
    /// The day's instrument lists, one compressed file per trading day (brief ALG-5, rule L9).
    pub list_dir: PathBuf,
}

impl AppPaths {
    pub const SETTINGS_FILE: &'static str = "settings.toml";
    pub const LOG_DIR: &'static str = "logs";
    pub const LIST_DIR: &'static str = "instrument-lists";

    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            settings_file: data_dir.join(Self::SETTINGS_FILE),
            log_dir: data_dir.join(Self::LOG_DIR),
            list_dir: data_dir.join(Self::LIST_DIR),
        }
    }
}
