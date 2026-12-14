//! Start-up and the cross-cutting parts every module uses: paths, settings, logs and the database.

pub mod config;
pub mod db;
mod logfile;
pub mod logging;
pub mod paths;
pub mod redact;
pub mod startup;
