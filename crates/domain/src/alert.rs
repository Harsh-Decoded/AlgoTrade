//! Alert intake rules (addendum C.4, C.5): which fields an alert must carry, and whether a checked alert is new, a
//! duplicate, or older than the latest candle already received for its strategy and instrument.

use jiff::Timestamp;

use crate::code::Code;
use crate::secret::SecretText;
use crate::side::Side;

/// The fields an alert claims, as read from the request body before any check.
#[derive(Debug, Clone, Default)]
pub struct AlertFields {
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub side: Option<String>,
    pub candle_time: Option<String>,
    pub secret: Option<SecretText>,
}

/// A checked alert. Its secret is returned apart by [`check_alert`], so the alert itself can be stored and logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub strategy: Code,
    pub instrument: Code,
    pub side: Side,
    /// When the candle that produced the alert started or closed, as the strategy reports it; RFC 3339 with offset.
    pub candle_time: Timestamp,
}

/// A field of the alert payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Strategy,
    Instrument,
    Side,
    CandleTime,
    Secret,
}

impl Field {
    /// The field's name in the payload.
    pub const fn as_str(self) -> &'static str {
        match self {
            Field::Strategy => "strategy",
            Field::Instrument => "instrument",
            Field::Side => "side",
            Field::CandleTime => "candle_time",
            Field::Secret => "secret",
        }
    }
}

/// Why an alert's fields do not make an alert.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AlertError {
    #[error("{} is missing", .0.as_str())]
    Missing(Field),
    #[error("{} {problem}", field.as_str())]
    Invalid { field: Field, problem: String },
}

impl AlertError {
    pub fn field(&self) -> Field {
        match self {
            AlertError::Missing(field) | AlertError::Invalid { field, .. } => *field,
        }
    }

    /// The stable reason code stored on the receipt and sent back to the sender: `missing_<field>` or
    /// `invalid_<field>`.
    pub fn reason_code(&self) -> String {
        match self {
            AlertError::Missing(field) => format!("missing_{}", field.as_str()),
            AlertError::Invalid { field, .. } => format!("invalid_{}", field.as_str()),
        }
    }
}

/// Checks the claimed fields (rule C.5: missing fields reject; unknown fields were already dropped by the reader).
/// Returns the alert and, apart from it, the secret to compare with the strategy's.
pub fn check_alert(fields: AlertFields) -> Result<(Alert, SecretText), AlertError> {
    let strategy = parse_code(fields.strategy, Field::Strategy)?;
    let instrument = parse_code(fields.instrument, Field::Instrument)?;
    let side_text = required(fields.side, Field::Side)?;
    let side = Side::parse(&side_text).map_err(|e| invalid(Field::Side, e))?;
    let candle_text = required(fields.candle_time, Field::CandleTime)?;
    let candle_time = candle_text.trim().parse::<Timestamp>().map_err(|_| AlertError::Invalid {
        field: Field::CandleTime,
        problem: "must be a date and time with its offset, such as 2026-12-14T11:23:00+05:30".to_owned(),
    })?;
    let secret = fields.secret.filter(|s| !s.is_empty()).ok_or(AlertError::Missing(Field::Secret))?;
    Ok((Alert { strategy, instrument, side, candle_time }, secret))
}

fn required(value: Option<String>, field: Field) -> Result<String, AlertError> {
    value.filter(|v| !v.trim().is_empty()).ok_or(AlertError::Missing(field))
}

fn parse_code(value: Option<String>, field: Field) -> Result<Code, AlertError> {
    let text = required(value, field)?;
    Code::parse(&text).map_err(|e| invalid(field, e))
}

fn invalid(field: Field, problem: impl ToString) -> AlertError {
    AlertError::Invalid { field, problem: problem.to_string() }
}

/// The idempotency key of an alert (rule C.4): strategy + instrument + candle time.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DedupKey {
    pub strategy: Code,
    pub instrument: Code,
    pub candle_time: Timestamp,
}

impl Alert {
    pub fn dedup_key(&self) -> DedupKey {
        DedupKey { strategy: self.strategy.clone(), instrument: self.instrument.clone(), candle_time: self.candle_time }
    }
}

/// What intake does with a checked alert whose secret matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntakeVerdict {
    Accept,
    Ignore(IgnoreReason),
}

/// Why a checked alert is ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    /// An alert with the same key was already received.
    Duplicate,
    /// A later candle was already received for the same strategy and instrument.
    OlderCandle,
}

impl IgnoreReason {
    /// The stable reason code stored on the receipt.
    pub const fn as_str(self) -> &'static str {
        match self {
            IgnoreReason::Duplicate => "duplicate",
            IgnoreReason::OlderCandle => "older_candle",
        }
    }
}

/// Rule C.4: an alert whose key was already received is a duplicate, and one older than the latest candle received
/// for its strategy and instrument is out of date; both are ignored. Anything else is accepted.
pub fn intake_verdict(
    already_received: bool,
    latest_candle: Option<Timestamp>,
    candle_time: Timestamp,
) -> IntakeVerdict {
    if already_received {
        return IntakeVerdict::Ignore(IgnoreReason::Duplicate);
    }
    match latest_candle {
        Some(latest) if candle_time <= latest => IntakeVerdict::Ignore(IgnoreReason::OlderCandle),
        _ => IntakeVerdict::Accept,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn fields(strategy: &str, instrument: &str, side: &str, candle_time: &str, secret: &str) -> AlertFields {
        AlertFields {
            strategy: Some(strategy.to_owned()),
            instrument: Some(instrument.to_owned()),
            side: Some(side.to_owned()),
            candle_time: Some(candle_time.to_owned()),
            secret: Some(SecretText::new(secret)),
        }
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn reads_a_complete_alert_and_keeps_the_secret_apart() {
        let (alert, secret) =
            check_alert(fields("demo", "nifty", "Long", "2026-12-14T11:23:00+05:30", "s3cret")).unwrap();
        assert_eq!(alert.strategy.as_str(), "DEMO");
        assert_eq!(alert.instrument.as_str(), "NIFTY");
        assert_eq!(alert.side, Side::Long);
        assert_eq!(alert.candle_time, at("2026-12-14T05:53:00Z"));
        assert!(secret.matches("s3cret"));
    }

    #[test]
    fn rejects_an_alert_with_a_missing_field_and_names_it() {
        type Blank = fn(&mut AlertFields);
        let cases: [(Blank, &str); 5] = [
            (|f| f.strategy = None, "missing_strategy"),
            (|f| f.instrument = Some("  ".to_owned()), "missing_instrument"),
            (|f| f.side = None, "missing_side"),
            (|f| f.candle_time = None, "missing_candle_time"),
            (|f| f.secret = Some(SecretText::new("")), "missing_secret"),
        ];
        for (blank, reason) in cases {
            let mut given = fields("DEMO", "NIFTY", "Long", "2026-12-14T11:23:00+05:30", "s3cret");
            blank(&mut given);
            assert_eq!(check_alert(given).unwrap_err().reason_code(), reason);
        }
    }

    #[test]
    fn rejects_a_bad_side_code_or_candle_time() {
        let bad_side = check_alert(fields("DEMO", "NIFTY", "buy", "2026-12-14T11:23:00+05:30", "s")).unwrap_err();
        assert_eq!(bad_side.reason_code(), "invalid_side");
        let bad_code =
            check_alert(fields("DEMO STRATEGY", "NIFTY", "Long", "2026-12-14T11:23:00+05:30", "s")).unwrap_err();
        assert_eq!(bad_code.reason_code(), "invalid_strategy");
        // A time without its offset is ambiguous, so it is refused rather than guessed as IST.
        let no_offset = check_alert(fields("DEMO", "NIFTY", "Long", "2026-12-14T11:23:00", "s")).unwrap_err();
        assert_eq!(no_offset.reason_code(), "invalid_candle_time");
    }

    #[test]
    fn accepts_the_first_alert_and_a_later_candle() {
        let t = at("2026-12-14T05:53:00Z");
        assert_eq!(intake_verdict(false, None, t), IntakeVerdict::Accept);
        assert_eq!(intake_verdict(false, Some(at("2026-12-14T05:52:00Z")), t), IntakeVerdict::Accept);
    }

    #[test]
    fn ignores_the_same_alert_again() {
        let t = at("2026-12-14T05:53:00Z");
        assert_eq!(intake_verdict(true, Some(t), t), IntakeVerdict::Ignore(IgnoreReason::Duplicate));
    }

    #[test]
    fn ignores_an_alert_for_an_older_candle() {
        let latest = at("2026-12-14T05:53:00Z");
        let older = at("2026-12-14T05:52:00Z");
        assert_eq!(intake_verdict(false, Some(latest), older), IntakeVerdict::Ignore(IgnoreReason::OlderCandle));
    }

    fn mixed_case(text: &str, upper: &[bool]) -> String {
        text.chars()
            .zip(upper.iter().cycle())
            .map(|(c, &up)| if up { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() })
            .collect()
    }

    proptest! {
        /// The same alert keeps the same key however the sender writes the codes (letter case, spaces) and whatever
        /// offset it writes the candle time in (rule C.4).
        #[test]
        fn dedup_key_is_stable_across_letter_case_spaces_and_offsets(
            strategy in "[A-Za-z0-9_-]{1,32}",
            instrument in "[A-Za-z0-9_-]{1,32}",
            upper in proptest::collection::vec(any::<bool>(), 1..8),
            seconds in 1_600_000_000i64..2_000_000_000i64,
            offset_minutes in -720i32..=840,
            pad in 0usize..3,
        ) {
            let candle = Timestamp::from_second(seconds).unwrap();
            let utc_text = candle.to_string();
            let offset = jiff::tz::Offset::from_seconds(offset_minutes * 60).unwrap();
            let offset_text = candle.display_with_offset(offset).to_string();
            let spaces = " ".repeat(pad);

            let (plain, _) = check_alert(fields(&strategy, &instrument, "long", &utc_text, "s")).unwrap();
            let (varied, _) = check_alert(fields(
                &format!("{spaces}{}{spaces}", mixed_case(&strategy, &upper)),
                &mixed_case(&instrument, &upper),
                "LONG",
                &offset_text,
                "s",
            ))
            .unwrap();
            prop_assert_eq!(plain.dedup_key(), varied.dedup_key());
        }
    }
}
