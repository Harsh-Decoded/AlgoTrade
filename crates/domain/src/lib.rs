//! Pure trading rules (decision 0009). Everything here is deterministic and free of I/O, clocks and storage, so each
//! rule of the plan can be tested on its own. The engine crate holds the adapters (HTTP, database, broker).
//! docs/rules/trading-rules.txt links every rule of the plan to the module and the tests that carry it.

pub mod accounts;
pub mod alert;
pub mod alert_address;
pub mod calendar;
pub mod code;
pub mod decision;
pub mod expiry;
pub mod hedge;
pub mod instruments;
pub mod live;
pub mod market_data;
pub mod market_time;
pub mod orders;
pub mod paper;
pub mod prices;
pub mod risk;
pub mod run;
pub mod run_settings;
pub mod secret;
pub mod side;
pub mod start;
pub mod strategy;
pub mod strike;
pub mod trades;
pub mod watch;
