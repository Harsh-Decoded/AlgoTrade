//! Alert intake rules (addendum C.4, C.5; brief ALG-7 rules B2 and C2-C8): which fields a message must carry, the
//! checks a message from a known strategy goes through once its secret code matched, and whether it is new, a
//! duplicate, or older than the latest candle already received for its strategy and instrument.

use jiff::Timestamp;
use rust_decimal::Decimal;

use crate::code::Code;
use crate::market_time::{MESSAGES_TRADED_UNTIL, SPOT_CLOSE, ist_timestamp, market_time_zone};
use crate::secret::SecretText;
use crate::side::Side;
use crate::strategy::{
    CandleLength, EARLY_ALLOWANCE, ScriptVersion, Sides, StrategyName, candle_end, is_on_candles, plus,
};

/// B2: a price has at most this many decimals ...
const MAX_PRICE_DECIMALS: usize = 4;
/// ... and at most this many digits before the point (the database keeps numeric(14, 4)).
const MAX_PRICE_WHOLE_DIGITS: usize = 10;

/// The fields a message claims, as read from the request body before any check.
#[derive(Debug, Clone, Default)]
pub struct AlertFields {
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub side: Option<String>,
    pub previous_side: Option<String>,
    pub side_since: Option<String>,
    pub side_since_price: Option<String>,
    pub candle_time: Option<String>,
    pub script_version: Option<String>,
    pub secret: Option<SecretText>,
}

/// A checked message (B2). Its secret is returned apart by [`check_alert`], so the alert itself can be stored and
/// logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub strategy: StrategyName,
    pub instrument: Code,
    /// The strategy's current side, sent at every finished candle even when nothing changed (B1).
    pub side: Side,
    /// The side before the last change.
    pub previous_side: Side,
    /// When the current side began.
    pub side_since: Timestamp,
    /// The price when the current side began.
    pub side_since_price: Decimal,
    /// The candle that just finished, by its start (A7).
    pub candle_time: Timestamp,
    /// The version label of the script that sent it (Q-5, E4).
    pub script_version: ScriptVersion,
}

/// A field of the message (B2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Strategy,
    Instrument,
    Side,
    PreviousSide,
    SideSince,
    SideSincePrice,
    CandleTime,
    ScriptVersion,
    Secret,
}

impl Field {
    /// The field's name in the message.
    pub const fn as_str(self) -> &'static str {
        match self {
            Field::Strategy => "strategy",
            Field::Instrument => "instrument",
            Field::Side => "side",
            Field::PreviousSide => "previous_side",
            Field::SideSince => "side_since",
            Field::SideSincePrice => "side_since_price",
            Field::CandleTime => "candle_time",
            Field::ScriptVersion => "script_version",
            Field::Secret => "secret",
        }
    }
}

/// Why a message's fields do not make an alert.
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

const TIME_PROBLEM: &str = "must be a date and time with its offset, such as 2026-12-14T11:23:00+05:30";
const PRICE_PROBLEM: &str = "must be a number above 0 with at most 4 decimals, such as 24180.55";

/// C2 (addendum C.5): checks every field of B2, in the order B2 lists them; the first missing or invalid field rejects
/// the message, named. Unknown fields were already dropped by the reader. Returns the alert and, apart from it, the
/// secret to compare with the strategy's.
pub fn check_alert(fields: AlertFields) -> Result<(Alert, SecretText), AlertError> {
    let strategy_text = required(fields.strategy, Field::Strategy)?;
    let strategy = StrategyName::parse(&strategy_text).map_err(|e| invalid(Field::Strategy, e.problem()))?;
    let instrument = parse_code(fields.instrument, Field::Instrument)?;
    let side = parse_side(fields.side, Field::Side)?;
    let previous_side = parse_side(fields.previous_side, Field::PreviousSide)?;
    let side_since = parse_time(fields.side_since, Field::SideSince)?;
    let side_since_price = parse_price(fields.side_since_price)?;
    let candle_time = parse_time(fields.candle_time, Field::CandleTime)?;
    let version_text = required(fields.script_version, Field::ScriptVersion)?;
    let script_version = ScriptVersion::parse(&version_text).map_err(|e| invalid(Field::ScriptVersion, e.problem()))?;
    let secret = fields.secret.filter(|s| !s.is_empty()).ok_or(AlertError::Missing(Field::Secret))?;
    let alert =
        Alert { strategy, instrument, side, previous_side, side_since, side_since_price, candle_time, script_version };
    Ok((alert, secret))
}

fn required(value: Option<String>, field: Field) -> Result<String, AlertError> {
    value.filter(|v| !v.trim().is_empty()).ok_or(AlertError::Missing(field))
}

fn parse_code(value: Option<String>, field: Field) -> Result<Code, AlertError> {
    let text = required(value, field)?;
    Code::parse(&text).map_err(|e| invalid(field, e))
}

fn parse_side(value: Option<String>, field: Field) -> Result<Side, AlertError> {
    let text = required(value, field)?;
    Side::parse(&text).map_err(|e| invalid(field, e))
}

/// A time with its offset: +05:30, +0530 or Z (B2). A time without one is ambiguous, so it is refused rather than
/// guessed as IST.
fn parse_time(value: Option<String>, field: Field) -> Result<Timestamp, AlertError> {
    let text = required(value, field)?;
    text.trim().parse::<Timestamp>().map_err(|_| invalid(field, TIME_PROBLEM))
}

/// B2: a number above 0 with at most 4 decimals, written plainly ("24180.55"): no sign, exponent or separators.
fn parse_price(value: Option<String>) -> Result<Decimal, AlertError> {
    let text = required(value, Field::SideSincePrice)?;
    let text = text.trim();
    let (whole, decimals) = text.split_once('.').unwrap_or((text, ""));
    let plain = !whole.is_empty()
        && whole.len() <= MAX_PRICE_WHOLE_DIGITS
        && whole.bytes().all(|b| b.is_ascii_digit())
        && decimals.len() <= MAX_PRICE_DECIMALS
        && decimals.bytes().all(|b| b.is_ascii_digit())
        && (decimals.is_empty() == !text.contains('.'));
    let price = text.parse::<Decimal>().ok().filter(|price| plain && *price > Decimal::ZERO);
    price.ok_or_else(|| invalid(Field::SideSincePrice, PRICE_PROBLEM))
}

fn invalid(field: Field, problem: impl ToString) -> AlertError {
    AlertError::Invalid { field, problem: problem.to_string() }
}

/// The idempotency key of a message (rule C.4): strategy + instrument + candle time. The strategy is named by its key
/// ([`StrategyName::key`]), so "ADC TF" and "adc tf" are the same strategy.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DedupKey {
    pub strategy: String,
    pub instrument: Code,
    pub candle_time: Timestamp,
}

impl Alert {
    pub fn dedup_key(&self) -> DedupKey {
        DedupKey { strategy: self.strategy.key(), instrument: self.instrument.clone(), candle_time: self.candle_time }
    }
}

/// Why a message is ignored: recorded and not followed (C5-C8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    /// C8: a message with the same key was already received.
    Duplicate,
    /// C8: a later candle was already received for the same strategy and instrument.
    OlderCandle,
    /// C5: between 09:15 and 15:30 the candle time is not on the strategy's candles (the alert was probably made on a
    /// chart with other candles).
    NotOnCandles,
    /// C6: it arrived more than 20 seconds before its candle ends.
    CandleNotFinished,
    /// C7 (Q-14): it arrived more than one candle length after its candle ended.
    Late,
}

impl IgnoreReason {
    /// The stable reason code stored on the receipt.
    pub const fn as_str(self) -> &'static str {
        match self {
            IgnoreReason::Duplicate => "duplicate",
            IgnoreReason::OlderCandle => "older_candle",
            IgnoreReason::NotOnCandles => "not_on_candles",
            IgnoreReason::CandleNotFinished => "candle_not_finished",
            IgnoreReason::Late => "late",
        }
    }
}

/// What intake knows about a message's strategy once the secret code matched (rules C3-C7): the settings in force
/// when the message arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrategyFacts {
    pub candle: CandleLength,
    pub sides: Sides,
    /// C4: whether the strategy has an alert row for the message's instrument.
    pub mapped: bool,
}

/// Why a message from a known strategy, with the right secret code, is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageRejection {
    /// B2: side_since is after the end of the message's candle.
    SideSinceAfterCandle,
    /// C3, A8: a side the strategy does not send.
    SideNotSent,
    /// C4: the strategy has no alert row for the instrument.
    NotMapped,
}

impl MessageRejection {
    /// The stable reason code stored on the receipt.
    pub const fn as_str(self) -> &'static str {
        match self {
            MessageRejection::SideSinceAfterCandle => "invalid_side_since",
            MessageRejection::SideNotSent => "side_not_sent",
            MessageRejection::NotMapped => "not_mapped",
        }
    }
}

/// The outcome of [`check_message`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageVerdict {
    Reject(MessageRejection),
    Ignore(IgnoreReason),
    /// On to the same-candle rule (C8, [`intake_verdict`]), which needs the stored alerts.
    Proceed,
}

/// The checks that need the message's strategy, in this order; the first that fails decides: side_since not after the
/// candle's end (B2), a side the strategy sends (C3), an alert row for the instrument (C4), the strategy's candles
/// (C5), the candle finished (C6), not late (C7). `received_at` is when the message arrived on this PC's clock.
pub fn check_message(alert: &Alert, facts: &StrategyFacts, received_at: Timestamp) -> MessageVerdict {
    let end = candle_end(alert.candle_time, facts.candle);
    if alert.side_since > end {
        return MessageVerdict::Reject(MessageRejection::SideSinceAfterCandle);
    }
    if !facts.sides.sends(alert.side) {
        return MessageVerdict::Reject(MessageRejection::SideNotSent);
    }
    if !facts.mapped {
        return MessageVerdict::Reject(MessageRejection::NotMapped);
    }
    if !is_on_candles(alert.candle_time, facts.candle) {
        return MessageVerdict::Ignore(IgnoreReason::NotOnCandles);
    }
    if received_at < plus(end, -EARLY_ALLOWANCE) {
        return MessageVerdict::Ignore(IgnoreReason::CandleNotFinished);
    }
    if received_at > on_time_until(alert.candle_time, facts.candle) {
        return MessageVerdict::Ignore(IgnoreReason::Late);
    }
    MessageVerdict::Proceed
}

/// C7 (Q-14): the last moment a message about this candle is on time: one candle length after the candle ends, and for
/// the day's last candle at least until 15:32, while its message is still traded (brief ALG-24 N9). The strategy runs
/// use it too, for a message the app stopped before deciding (brief ALG-8 B7).
pub fn on_time_until(candle_time: Timestamp, candle: CandleLength) -> Timestamp {
    let end = candle_end(candle_time, candle);
    let until = plus(end, candle.duration());
    let ended = market_time_zone().to_datetime(end);
    if ended.time() == SPOT_CLOSE { until.max(ist_timestamp(ended.date(), MESSAGES_TRADED_UNTIL)) } else { until }
}

/// What intake does with a message that passed every other check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntakeVerdict {
    Accept,
    Ignore(IgnoreReason),
}

/// Rule C8 (addendum C.4): a message whose key was already received is a duplicate, and one older than the latest
/// candle received for its strategy and instrument is out of date; both are ignored. Anything else is accepted (C9).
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
    use jiff::civil::{date, time};
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::market_time::ist_timestamp;

    fn ist(h: i8, m: i8, s: i8) -> Timestamp {
        ist_timestamp(date(2026, 12, 14), time(h, m, s, 0))
    }

    /// The brief's example message: ADC TF, NIFTY, Long since 09:42 at 24180.55, the 10:00 candle.
    fn fields() -> AlertFields {
        AlertFields {
            strategy: Some("ADC TF".to_owned()),
            instrument: Some("NIFTY".to_owned()),
            side: Some("long".to_owned()),
            previous_side: Some("short".to_owned()),
            side_since: Some("2026-12-14T09:42:00+05:30".to_owned()),
            side_since_price: Some("24180.55".to_owned()),
            candle_time: Some("2026-12-14T10:00:00+05:30".to_owned()),
            script_version: Some("2026-12-14.1".to_owned()),
            secret: Some(SecretText::new("s3cret")),
        }
    }

    fn reason(change: impl FnOnce(&mut AlertFields)) -> String {
        let mut given = fields();
        change(&mut given);
        check_alert(given).unwrap_err().reason_code()
    }

    #[test]
    fn b2_reads_a_complete_message_and_keeps_the_secret_apart() {
        let (alert, secret) = check_alert(fields()).unwrap();
        assert_eq!(alert.strategy.as_str(), "ADC TF");
        assert_eq!(alert.instrument.as_str(), "NIFTY");
        assert_eq!((alert.side, alert.previous_side), (Side::Long, Side::Short));
        assert_eq!(alert.side_since, ist(9, 42, 0));
        assert_eq!(alert.side_since_price, dec!(24180.55));
        assert_eq!(alert.candle_time, ist(10, 0, 0));
        assert_eq!(alert.script_version.as_str(), "2026-12-14.1");
        assert!(secret.matches("s3cret"));
    }

    #[test]
    fn b2_sides_in_any_letter_case_and_times_with_any_written_offset() {
        let mut given = fields();
        given.side = Some("FLAT".to_owned());
        given.previous_side = Some(" Long ".to_owned());
        given.side_since = Some("2026-12-14T09:42:00+0530".to_owned());
        given.candle_time = Some("2026-12-14T04:30:00Z".to_owned());
        let (alert, _) = check_alert(given).unwrap();
        assert_eq!((alert.side, alert.previous_side), (Side::Flat, Side::Long));
        assert_eq!(alert.side_since, ist(9, 42, 0));
        assert_eq!(alert.candle_time, ist(10, 0, 0));
    }

    #[test]
    fn c2_rejects_a_message_with_a_missing_field_and_names_it() {
        assert_eq!(reason(|f| f.strategy = None), "missing_strategy");
        assert_eq!(reason(|f| f.instrument = Some("  ".to_owned())), "missing_instrument");
        assert_eq!(reason(|f| f.side = None), "missing_side");
        assert_eq!(reason(|f| f.previous_side = None), "missing_previous_side");
        assert_eq!(reason(|f| f.side_since = None), "missing_side_since", "brief example");
        assert_eq!(reason(|f| f.side_since_price = None), "missing_side_since_price");
        assert_eq!(reason(|f| f.candle_time = None), "missing_candle_time");
        assert_eq!(reason(|f| f.script_version = None), "missing_script_version");
        assert_eq!(reason(|f| f.secret = Some(SecretText::new(""))), "missing_secret");
    }

    #[test]
    fn c2_rejects_an_invalid_field_and_names_it() {
        assert_eq!(reason(|f| f.strategy = Some("ADC/TF".to_owned())), "invalid_strategy");
        assert_eq!(reason(|f| f.instrument = Some("NIFTY 50".to_owned())), "invalid_instrument");
        assert_eq!(reason(|f| f.side = Some("buy".to_owned())), "invalid_side");
        assert_eq!(reason(|f| f.previous_side = Some("up".to_owned())), "invalid_previous_side");
        // A time without its offset is ambiguous, so it is refused rather than guessed as IST.
        assert_eq!(reason(|f| f.candle_time = Some("2026-12-14T10:00:00".to_owned())), "invalid_candle_time");
        assert_eq!(reason(|f| f.side_since = Some("yesterday".to_owned())), "invalid_side_since");
        assert_eq!(reason(|f| f.script_version = Some("v".repeat(33))), "invalid_script_version");
        let mut given = fields();
        given.strategy = Some("ADC/TF".to_owned());
        assert_eq!(
            check_alert(given).unwrap_err().to_string(),
            "strategy may only hold letters, digits, spaces, '-' and '_'"
        );
    }

    #[test]
    fn b2_the_price_is_a_plain_number_above_0_with_at_most_4_decimals() {
        let price = |text: &str| {
            let mut given = fields();
            given.side_since_price = Some(text.to_owned());
            check_alert(given).map(|(alert, _)| alert.side_since_price).map_err(|e| e.reason_code())
        };
        assert_eq!(price("24180.55"), Ok(dec!(24180.55)));
        assert_eq!(price("24180"), Ok(dec!(24180)));
        assert_eq!(price("0.0005"), Ok(dec!(0.0005)));
        for bad in ["0", "0.0", "-5", "+5", "24180.55555", "2.4e4", "24_180", "24180.", ".5", "1,000", "12345678901"] {
            assert_eq!(price(bad), Err("invalid_side_since_price".to_owned()), "{bad:?}");
        }
    }

    fn adc_tf(mapped: bool) -> StrategyFacts {
        StrategyFacts { candle: CandleLength::One, sides: Sides::ALL, mapped }
    }

    fn ema_band() -> StrategyFacts {
        StrategyFacts { candle: CandleLength::Ten, sides: Sides::ALL, mapped: true }
    }

    /// The brief's example message for another candle; its side began at 09:42, or at the candle's start if earlier.
    fn message(candle: Timestamp) -> Alert {
        let (mut alert, _) = check_alert(fields()).unwrap();
        alert.candle_time = candle;
        alert.side_since = alert.side_since.min(candle);
        alert
    }

    #[test]
    fn c9_the_brief_example_arriving_at_10_01_02_goes_on_to_be_accepted() {
        assert_eq!(check_message(&message(ist(10, 0, 0)), &adc_tf(true), ist(10, 1, 2)), MessageVerdict::Proceed);
    }

    #[test]
    fn b2_side_since_may_not_be_after_the_candles_end() {
        let mut alert = message(ist(10, 0, 0));
        alert.side_since = ist(10, 1, 0);
        assert_eq!(check_message(&alert, &adc_tf(true), ist(10, 1, 2)), MessageVerdict::Proceed, "at the end is fine");
        alert.side_since = ist(10, 1, 1);
        assert_eq!(
            check_message(&alert, &adc_tf(true), ist(10, 1, 2)),
            MessageVerdict::Reject(MessageRejection::SideSinceAfterCandle)
        );
        assert_eq!(MessageRejection::SideSinceAfterCandle.as_str(), "invalid_side_since");
    }

    #[test]
    fn c3_rejects_a_side_the_strategy_does_not_send() {
        let long_only = StrategyFacts { sides: Sides::new(true, false, true).unwrap(), ..adc_tf(true) };
        let mut alert = message(ist(10, 0, 0));
        alert.side = Side::Short;
        assert_eq!(
            check_message(&alert, &long_only, ist(10, 1, 2)),
            MessageVerdict::Reject(MessageRejection::SideNotSent)
        );
    }

    #[test]
    fn c4_rejects_an_instrument_without_an_alert_row() {
        assert_eq!(
            check_message(&message(ist(10, 0, 0)), &adc_tf(false), ist(10, 1, 2)),
            MessageVerdict::Reject(MessageRejection::NotMapped)
        );
    }

    #[test]
    fn c5_ignores_ema_bands_09_20_candle_as_not_on_its_candles() {
        assert_eq!(
            check_message(&message(ist(9, 20, 0)), &ema_band(), ist(9, 30, 2)),
            MessageVerdict::Ignore(IgnoreReason::NotOnCandles)
        );
    }

    #[test]
    fn c6_ignores_adc_tfs_10_00_candle_at_10_00_30_and_accepts_it_from_10_00_40() {
        let alert = message(ist(10, 0, 0));
        assert_eq!(
            check_message(&alert, &adc_tf(true), ist(10, 0, 30)),
            MessageVerdict::Ignore(IgnoreReason::CandleNotFinished)
        );
        assert_eq!(
            check_message(&alert, &adc_tf(true), ist(10, 0, 39)),
            MessageVerdict::Ignore(IgnoreReason::CandleNotFinished)
        );
        assert_eq!(check_message(&alert, &adc_tf(true), ist(10, 0, 40)), MessageVerdict::Proceed, "20 s before");
        assert_eq!(check_message(&alert, &adc_tf(true), ist(10, 0, 41)), MessageVerdict::Proceed, "brief example");
    }

    #[test]
    fn c7_adc_tfs_10_00_candle_is_accepted_at_10_02_00_and_late_at_10_02_01() {
        let alert = message(ist(10, 0, 0));
        assert_eq!(check_message(&alert, &adc_tf(true), ist(10, 2, 0)), MessageVerdict::Proceed);
        assert_eq!(check_message(&alert, &adc_tf(true), ist(10, 2, 1)), MessageVerdict::Ignore(IgnoreReason::Late));
        // The same limit decides a message the app stopped before deciding (brief ALG-8 B7).
        assert_eq!(on_time_until(ist(10, 0, 0), CandleLength::One), ist(10, 2, 0));
    }

    #[test]
    fn n9_adc_tfs_last_candle_is_on_time_while_its_message_is_still_traded() {
        // The 15:29 candle ends at 15:30:00; its message is traded when it comes by 15:32 (brief ALG-24 N9).
        let alert = message(ist(15, 29, 0));
        assert_eq!(check_message(&alert, &adc_tf(true), ist(15, 32, 0)), MessageVerdict::Proceed);
        assert_eq!(check_message(&alert, &adc_tf(true), ist(15, 32, 1)), MessageVerdict::Ignore(IgnoreReason::Late));
        assert_eq!(on_time_until(ist(15, 28, 0), CandleLength::One), ist(15, 30, 0), "the candle before it as always");
        assert_eq!(on_time_until(ist(15, 25, 0), CandleLength::Ten), ist(15, 40, 0), "one length is longer than that");
    }

    #[test]
    fn c7_ema_bands_10_05_candle_is_accepted_at_10_25_00_and_late_at_10_25_01() {
        let alert = message(ist(10, 5, 0));
        assert_eq!(check_message(&alert, &ema_band(), ist(10, 25, 0)), MessageVerdict::Proceed);
        assert_eq!(check_message(&alert, &ema_band(), ist(10, 25, 1)), MessageVerdict::Ignore(IgnoreReason::Late));
    }

    #[test]
    fn a7_ema_bands_15_25_candle_ends_at_15_30_and_its_message_at_15_30_03_is_accepted() {
        let alert = message(ist(15, 25, 0));
        assert_eq!(check_message(&alert, &ema_band(), ist(15, 30, 3)), MessageVerdict::Proceed);
        assert_eq!(
            check_message(&alert, &ema_band(), ist(15, 29, 39)),
            MessageVerdict::Ignore(IgnoreReason::CandleNotFinished)
        );
        assert_eq!(check_message(&alert, &ema_band(), ist(15, 40, 0)), MessageVerdict::Proceed, "one length after");
    }

    #[test]
    fn the_checks_run_in_order_and_the_first_that_fails_decides() {
        // Not mapped and late: rejected as not mapped (C4 comes before C7).
        assert_eq!(
            check_message(&message(ist(10, 0, 0)), &adc_tf(false), ist(11, 0, 0)),
            MessageVerdict::Reject(MessageRejection::NotMapped)
        );
        // Off the candles and early: ignored as off the candles (C5 before C6).
        assert_eq!(
            check_message(&message(ist(10, 1, 0)), &ema_band(), ist(10, 0, 0)),
            MessageVerdict::Ignore(IgnoreReason::NotOnCandles)
        );
    }

    #[test]
    fn c8_accepts_the_first_message_and_a_later_candle() {
        let t = ist(11, 23, 0);
        assert_eq!(intake_verdict(false, None, t), IntakeVerdict::Accept);
        assert_eq!(intake_verdict(false, Some(ist(11, 22, 0)), t), IntakeVerdict::Accept);
    }

    #[test]
    fn c8_ignores_the_same_candle_again_and_an_older_candle() {
        let t = ist(10, 2, 0);
        assert_eq!(intake_verdict(true, Some(t), t), IntakeVerdict::Ignore(IgnoreReason::Duplicate));
        assert_eq!(intake_verdict(false, Some(t), ist(10, 1, 0)), IntakeVerdict::Ignore(IgnoreReason::OlderCandle));
    }

    fn mixed_case(text: &str, upper: &[bool]) -> String {
        text.chars()
            .zip(upper.iter().cycle())
            .map(|(c, &up)| if up { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() })
            .collect()
    }

    proptest! {
        /// The same message keeps the same key however the sender writes the names (letter case, spaces around them)
        /// and whatever offset it writes the candle time in (rule C.4).
        #[test]
        fn dedup_key_is_stable_across_letter_case_spaces_and_offsets(
            strategy in "[A-Za-z0-9_-]{1,12}( [A-Za-z0-9_-]{1,12})?",
            instrument in "[A-Za-z0-9_-]{1,32}",
            upper in proptest::collection::vec(any::<bool>(), 1..8),
            seconds in 1_600_000_000i64..2_000_000_000i64,
            offset_minutes in -720i32..=840,
            pad in 0usize..3,
        ) {
            let candle = Timestamp::from_second(seconds).unwrap();
            let offset = jiff::tz::Offset::from_seconds(offset_minutes * 60).unwrap();
            let spaces = " ".repeat(pad);
            let with = |strategy: String, instrument: String, candle_text: String| {
                let mut given = fields();
                given.strategy = Some(strategy);
                given.instrument = Some(instrument);
                given.candle_time = Some(candle_text);
                check_alert(given).unwrap().0.dedup_key()
            };
            let plain = with(strategy.clone(), instrument.clone(), candle.to_string());
            let varied = with(
                format!("{spaces}{}{spaces}", mixed_case(&strategy, &upper)),
                mixed_case(&instrument, &upper),
                candle.display_with_offset(offset).to_string(),
            );
            prop_assert_eq!(plain, varied);
        }
    }
}
