//! The trading engine (decision 0009): settings, logs, database, alert receiver and the trading chain. The desktop
//! shell starts it with [`start`] and talks to it through the [`Engine`] handle; the engine knows nothing about the
//! window or the brand (decision 0022).

pub mod accounts;
pub mod alert_address;
pub mod audit;
pub mod brokers;
pub mod clock;
pub mod dashboard;
pub mod engine;
pub mod events;
pub mod health;
pub mod instruments;
pub mod market_data;
pub mod notifications;
pub mod platform;
pub mod problem;
pub mod reporting;
pub mod runs;
pub mod signals;
pub mod strategies;

pub use engine::{About, Engine};
pub use platform::startup::{Check, CheckName, CheckState, EngineOptions, StartupReport, VersionInfo, start};
