//! The secret code each alert carries (addendum C.5): compared in constant time and never shown.

use std::fmt;

use subtle::ConstantTimeEq;

/// The secret text taken from an alert. `Debug` never shows the value, so it cannot reach a log line by accident;
/// there is no `Display` and no way to read it back.
#[derive(Clone)]
pub struct SecretText(String);

impl SecretText {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether this is `expected`. Texts of equal length are compared in constant time; a different length is
    /// rejected at once, which tells a guesser nothing useful because every secret is generated at one fixed length.
    pub fn matches(&self, expected: &str) -> bool {
        self.0.as_bytes().ct_eq(expected.as_bytes()).into()
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretText([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_exact_secret() {
        let given = SecretText::new("k3y-0f-the-demo-strategy");
        assert!(given.matches("k3y-0f-the-demo-strategy"));
        assert!(!given.matches("k3y-0f-the-demo-strategz"));
        assert!(!given.matches("k3y-0f-the-demo-strateg"));
        assert!(!given.matches(""));
    }

    #[test]
    fn never_shows_the_value() {
        let shown = format!("{:?}", SecretText::new("do-not-print-me"));
        assert!(!shown.contains("do-not-print-me"), "{shown}");
    }
}
