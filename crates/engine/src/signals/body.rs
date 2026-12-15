//! Reads an alert body: the claimed fields for the checks, and a copy with every secret removed for the records
//! (decision 0023, pick 8; rule C.5: unknown fields are ignored, missing fields reject; brief ALG-7 rule B2: the
//! message's fields).

use domain::alert::AlertFields;
use domain::secret::SecretText;
use jiff::Timestamp;
use serde_json::Value;

use crate::platform::redact::{REDACTED, is_sensitive_key};

/// The largest body read; anything longer is rejected (an alert is a few hundred bytes).
pub const MAX_BODY_BYTES: usize = 4096;
/// Claimed texts are kept up to this many characters on the receipt.
const MAX_CLAIM_CHARS: usize = 64;

/// What a receipt keeps of the claimed fields, whatever the outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claimed {
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub side: Option<String>,
    pub candle_time: Option<Timestamp>,
}

#[derive(Debug)]
pub struct ReadBody {
    /// The fields to check; `None` when the body is not a JSON object.
    pub fields: Option<AlertFields>,
    pub claimed: Claimed,
    /// The body with secrets removed, at most [`MAX_BODY_BYTES`], for the receipt.
    pub stored: String,
    /// The same as JSON, uncut, for the alert row; `None` when the body is not a JSON object.
    pub redacted: Option<Value>,
}

/// Reads a body of at most [`MAX_BODY_BYTES`]. `secrets` are the known secret values: any string holding one is
/// replaced too, wherever it sits.
pub fn read(bytes: &[u8], secrets: &[&str]) -> ReadBody {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(bytes) else {
        return ReadBody {
            fields: None,
            claimed: Claimed::default(),
            stored: format!("[not JSON, {} bytes]", bytes.len()),
            redacted: None,
        };
    };
    let text = |name: &str| {
        object.get(name).map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
    };
    let fields = AlertFields {
        strategy: text("strategy"),
        instrument: text("instrument"),
        side: text("side"),
        previous_side: text("previous_side"),
        side_since: text("side_since"),
        side_since_price: text("side_since_price"),
        candle_time: text("candle_time"),
        script_version: text("script_version"),
        secret: text("secret").map(SecretText::new),
    };
    let mut redacted = Value::Object(object);
    redact(&mut redacted, secrets);
    // Claimed texts come from the redacted copy, so a secret sent in the wrong field is not kept either.
    let claim = |name: &str| {
        redacted.get(name).map(|value| cut_chars(&value.as_str().map_or_else(|| value.to_string(), str::to_owned)))
    };
    let claimed = Claimed {
        strategy: claim("strategy"),
        instrument: claim("instrument"),
        side: claim("side"),
        candle_time: fields.candle_time.as_deref().and_then(|t| t.trim().parse().ok()),
    };
    let stored = cut_bytes(serde_json::to_string(&redacted).unwrap_or_default());
    ReadBody { fields: Some(fields), claimed, stored, redacted: Some(redacted) }
}

/// The stored body of a request that was too large to read.
pub fn too_large_body() -> String {
    format!("[too large, over {MAX_BODY_BYTES} bytes]")
}

fn redact(value: &mut Value, secrets: &[&str]) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map.iter_mut() {
                if is_sensitive_key(name) {
                    *inner = Value::String(REDACTED.to_owned());
                } else {
                    redact(inner, secrets);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, secrets)),
        Value::String(text) if secrets.iter().any(|secret| !secret.is_empty() && text.contains(secret)) => {
            *text = REDACTED.to_owned();
        }
        _ => {}
    }
}

fn cut_chars(text: &str) -> String {
    text.trim().chars().take(MAX_CLAIM_CHARS).collect()
}

fn cut_bytes(mut text: String) -> String {
    if text.len() > MAX_BODY_BYTES {
        let mut end = MAX_BODY_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn reads_the_fields_and_keeps_no_secret() {
        let body = format!(
            r#"{{"strategy":"ADC TF","instrument":"NIFTY","side":"Long","previous_side":"short","side_since":"2026-12-14T09:42:00+05:30","side_since_price":24180.55,"candle_time":"2026-12-14T11:23:00+05:30","script_version":"2026-12-14.1","secret":"{SECRET}","note":"x"}}"#
        );
        let read = read(body.as_bytes(), &[SECRET]);
        let fields = read.fields.unwrap();
        assert_eq!(fields.strategy.as_deref(), Some("ADC TF"));
        assert_eq!(fields.previous_side.as_deref(), Some("short"));
        assert_eq!(fields.side_since.as_deref(), Some("2026-12-14T09:42:00+05:30"));
        assert_eq!(fields.side_since_price.as_deref(), Some("24180.55"), "a number is read as its text");
        assert_eq!(fields.script_version.as_deref(), Some("2026-12-14.1"));
        assert!(fields.secret.unwrap().matches(SECRET));
        assert_eq!(read.claimed.candle_time, Some("2026-12-14T05:53:00Z".parse().unwrap()));
        assert!(!read.stored.contains(SECRET), "{}", read.stored);
        assert!(read.stored.contains(r#""secret":"[redacted]""#), "{}", read.stored);
        assert!(!read.redacted.unwrap().to_string().contains(SECRET));
    }

    #[test]
    fn removes_a_secret_found_anywhere_in_the_body() {
        let body = format!(r#"{{"strategy":"DEMO","extra":["{SECRET}",{{"auth_token":"t"}}],"msg":"key={SECRET}"}}"#);
        let read = read(body.as_bytes(), &[SECRET]);
        assert!(!read.stored.contains(SECRET), "{}", read.stored);
        assert!(!read.stored.contains(r#""t""#), "{}", read.stored);
    }

    #[test]
    fn keeps_only_the_size_of_a_body_that_is_not_a_json_object() {
        for body in [&b"side=Long&secret=abc"[..], b"[1,2]", b"{\"strategy\":"] {
            let read = read(body, &[]);
            assert!(read.fields.is_none());
            assert_eq!(read.stored, format!("[not JSON, {} bytes]", body.len()));
        }
    }

    #[test]
    fn keeps_no_secret_sent_in_another_field() {
        let body = format!(r#"{{"strategy":"{SECRET}","side":"Long"}}"#);
        let read = read(body.as_bytes(), &[SECRET]);
        assert_eq!(read.claimed.strategy.as_deref(), Some(REDACTED));
        assert_eq!(read.claimed.side.as_deref(), Some("Long"));
    }

    #[test]
    fn cuts_long_claimed_texts() {
        let long = "A".repeat(200);
        let body = format!(r#"{{"strategy":"{long}"}}"#);
        assert_eq!(read(body.as_bytes(), &[]).claimed.strategy.unwrap().len(), 64);
    }
}
