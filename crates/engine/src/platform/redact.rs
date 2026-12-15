//! Names of values that must never reach a log line or a stored alert body (standard 8.4, decision 0010). Used by
//! the log formatter and the alert body reader; covered by the redaction tests in both.

/// What a redacted value is replaced with.
pub const REDACTED: &str = "[redacted]";

/// Parts of a field name that mark its value as sensitive.
const SENSITIVE_PARTS: [&str; 10] = [
    "secret",
    "password",
    "passwd",
    "token",
    "api_key",
    "apikey",
    "app_key",
    "appkey",
    "authorization",
    "account_number",
];

/// Field names that are sensitive only as a whole word (a part match would hit ordinary words).
const SENSITIVE_WORDS: [&str; 2] = ["otp", "pin"];

/// Whether a field with this name holds a value that must not be written anywhere.
pub fn is_sensitive_key(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SENSITIVE_PARTS.iter().any(|part| name.contains(part))
        || name.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| SENSITIVE_WORDS.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_secrets_tokens_passwords_and_account_numbers() {
        for name in [
            "secret",
            "Secret",
            "db_password",
            "access_token",
            "api_key",
            "appKey",
            "app_key",
            "secretKey",
            "Authorization",
            "account_number",
            "otp",
            "login_pin",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
        for name in ["strategy", "instrument", "side", "candle_time", "footprint", "spinner", "options"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
    }
}
