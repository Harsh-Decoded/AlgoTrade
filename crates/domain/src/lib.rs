//! Pure trading rules (decision 0009). Everything here is deterministic and free of I/O, clocks and storage, so each
//! rule of the plan can be tested on its own. The engine crate holds the adapters (HTTP, database, broker).

pub mod alert;
pub mod code;
pub mod decision;
pub mod secret;
pub mod side;
