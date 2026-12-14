//! The strategies whose alerts are accepted, with their secret codes. This version knows only the DEMO strategy, set
//! up from APP_DEMO_SECRET to try the alert path in development; the strategies brief replaces this with stored
//! strategy records.

use domain::code::Code;

use crate::platform::config::StrategySecret;

#[derive(Debug, Clone, Default)]
pub struct StrategyBook {
    entries: Vec<StrategySecret>,
}

impl StrategyBook {
    pub fn new(entries: Vec<StrategySecret>) -> Self {
        Self { entries }
    }

    pub fn find(&self, code: &Code) -> Option<&StrategySecret> {
        self.entries.iter().find(|entry| &entry.code == code)
    }

    /// Every known secret value, so a body that carries one in an unexpected place is still redacted before storing.
    pub fn secret_values(&self) -> Vec<&str> {
        self.entries.iter().map(|entry| entry.secret.expose()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
