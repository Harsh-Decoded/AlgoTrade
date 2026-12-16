//! Start-up and the cross-cutting parts every module uses: paths, settings, logs and the database.

pub mod config;
pub mod db;
pub mod keystore;
pub mod logfile;
pub mod logging;
pub mod own_database;
pub mod paths;
pub mod redact;
pub mod startup;
pub mod tls;
