//! Alert intake (addendum E, "signals"): the HTTP receiver, the payload checks, the intake transaction and the
//! decision worker. Safety-critical (addendum B.1): every change here is R3.

pub mod body;
pub mod decisions;
pub mod intake;
pub mod internet;
pub mod received;
pub mod receiver;
mod store;
pub mod strategies;
