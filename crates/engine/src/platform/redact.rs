//! Names of values that must never reach a log line or a stored alert body (standard 8.4, decision 0010). Used by
//! the log formatter and the alert body reader; covered by the redaction tests in both.

/// What a redacted value is replaced with.
pub const REDACTED: &str = "[redacted]";

/// Parts of a field name that mark its value as sensitive. "token" covers the broker's access token and session token;
/// "return_address" the address the broker's login returns to, which carries the access token (brief ALG-6 rule E3);
/// "private_key", "key_pem", "pkcs8", "account_key" and "credentials" the certificate's private key and the Let's
/// Encrypt account key (brief ALG-7 rule G2).
const SENSITIVE_PARTS: [&str; 24] = [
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
    "unique_key",
    "uniquekey",
    "access_password",
    "accesspassword",
    "return_address",
    "returnaddress",
    "private_key",
    "privatekey",
    "key_pem",
    "keypem",
    "pkcs8",
    "account_key",
    "accountkey",
    "credentials",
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
            // the broker login (brief ALG-6 rule E3)
            "accessToken",
            "session_token",
            "uniqueKey",
            "accesspassword",
            "return_address",
            "returnAddress",
            // a strategy's secret code (brief ALG-7 rule A10)
            "secret_code",
            "secretCode",
            "demo_secret",
            // the certificate's private key and the Let's Encrypt account key (brief ALG-7 rule G2)
            "private_key",
            "privateKey",
            "key_pem",
            "keyPem",
            "key_pkcs8",
            "account_key",
            "accountKey",
            "credentials",
            "acme_credentials",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
        for name in ["strategy", "instrument", "side", "candle_time", "footprint", "spinner", "options"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
        // the message fields of brief ALG-7 rule B2 other than the secret
        for name in ["previous_side", "side_since", "side_since_price", "script_version", "name_in_messages"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
        // the alert address's public parts (brief ALG-7 part 7b)
        for name in ["domain", "port", "senders", "chain_pem", "certificate", "key_store", "not_after", "issuer"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
    }
}
