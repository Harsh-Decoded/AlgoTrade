//! Strategies (brief ALG-7 part 7a, rules A5-A10, B2, C5-C7, D2, D4, E3 and E4; PICK 1-6, 9, 12, 13, 15, 17 and 19;
//! decision 0029). A strategy's rules live and run in TradingView (plan p.6, decisions 14 and 15): the app keeps a
//! short record of each strategy (its name, candle length, the sides it sends and the missing-signal times its new runs
//! start with) and checks every message against it. The engine stores the records, keeps each secret code in the
//! computer's key store and applies these rules to every message ([`crate::alert::check_message`]).

use std::fmt;

use jiff::civil::Time;
use jiff::{SignedDuration, Timestamp};
use thiserror::Error;

use crate::code::Code;
use crate::market_time::{MARKET_OPEN, MarketMoment, SPOT_CLOSE, ist_timestamp, market_time_zone};
use crate::side::Side;
use crate::watch::{SignalWatch, WatchSettings, check_signals};

/// A6, PICK 2: a strategy's name has at most this many characters.
pub const MAX_NAME_CHARS: usize = 32;

/// A7: the minutes from the 09:15 open to the 15:30 close, in which the day's candles fall.
pub const SESSION_MINUTES: i64 = 375;

/// A9, PICK 5: the missing-signal times can be at most this long.
pub const MAX_WATCH_TIME: SignedDuration = SignedDuration::from_mins(120);

/// C6, PICK 13: a message may arrive this much before its candle ends, for this PC's clock being a little behind
/// TradingView's; earlier, it is "candle not finished".
pub const EARLY_ALLOWANCE: SignedDuration = SignedDuration::from_secs(20);

/// A4 (plan p.10 and p.23): ADC TF's missing-signal times, 1 min 30 s and 5 min.
pub const ADC_TF_WATCH: WatchSettings =
    WatchSettings { alert_after: SignedDuration::from_secs(90), square_off_after: SignedDuration::from_mins(5) };

/// A4 (plan p.10 and p.23): EMA Band's missing-signal times, 11 min and 30 min.
pub const EMA_BAND_WATCH: WatchSettings =
    WatchSettings { alert_after: SignedDuration::from_mins(11), square_off_after: SignedDuration::from_mins(30) };

/// A10, PICK 6: a secret code is this many letters and digits, made by the app.
pub const SECRET_CODE_LEN: usize = 32;

/// E3, PICK 19: a script copy's text is at most 1 MB.
pub const MAX_SCRIPT_BYTES: usize = 1_048_576;
/// E3, PICK 19: a script copy keeps at most this many values.
pub const MAX_SCRIPT_VALUES: usize = 50;
/// E3: a value's name has at most this many characters ...
pub const MAX_VALUE_NAME_CHARS: usize = 40;
/// ... and its value at most this many.
pub const MAX_VALUE_CHARS: usize = 120;
/// E3: the longest file name kept with a copy.
pub const MAX_FILE_NAME_CHARS: usize = 255;

/// B2, E3: a version label has at most this many characters.
pub const MAX_VERSION_CHARS: usize = 32;

/// A6, PICK 2: the strategy's name, which every message carries ("ADC TF"): 1 to 32 letters, digits, spaces, "-" or
/// "_" once the spaces around it are dropped. Names are matched whatever their letter case ([`StrategyName::key`]),
/// so two strategies cannot have names that differ only in case; the name keeps the case you typed. It cannot change
/// once saved, because TradingView alerts and the stored records carry it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StrategyName(String);

/// Why a typed name cannot be used. The words are shown next to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StrategyNameError {
    #[error("Give the strategy a name, such as ADC TF.")]
    Empty,
    #[error("The name can have at most 32 characters.")]
    TooLong,
    #[error("The name can hold only letters, digits, spaces, - and _.")]
    BadCharacter,
}

impl StrategyNameError {
    /// The same problem as the end of a sentence about a message's field: "strategy may only hold ...".
    pub const fn problem(self) -> &'static str {
        match self {
            StrategyNameError::Empty => "is empty",
            StrategyNameError::TooLong => "is longer than 32 characters",
            StrategyNameError::BadCharacter => "may only hold letters, digits, spaces, '-' and '_'",
        }
    }
}

impl StrategyName {
    pub fn parse(text: &str) -> Result<Self, StrategyNameError> {
        let name = text.trim();
        if name.is_empty() {
            return Err(StrategyNameError::Empty);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(StrategyNameError::TooLong);
        }
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_')) {
            return Err(StrategyNameError::BadCharacter);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name in upper case: how a message's strategy is matched, and what no two strategies may share (A6).
    pub fn key(&self) -> String {
        self.0.to_ascii_uppercase()
    }

    /// Whether `other` names the same strategy: the same letters, whatever their case.
    pub fn same_as(&self, other: &StrategyName) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl fmt::Display for StrategyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A7, PICK 3: a strategy's candle length, one of TradingView's minute charts. Candles count from 09:15 IST, as
/// TradingView draws NSE and BSE charts, and a candle is named by its start: the 10:00 one-minute candle closes at
/// 10:01 (plan p.3 and p.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CandleLength {
    One,
    Two,
    Three,
    Five,
    Ten,
    Fifteen,
    Thirty,
    Sixty,
}

impl CandleLength {
    pub const ALL: [CandleLength; 8] = [
        CandleLength::One,
        CandleLength::Two,
        CandleLength::Three,
        CandleLength::Five,
        CandleLength::Ten,
        CandleLength::Fifteen,
        CandleLength::Thirty,
        CandleLength::Sixty,
    ];

    /// The length for a number of minutes, if it is one of the eight.
    pub fn from_minutes(minutes: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|length| length.minutes() == minutes)
    }

    pub const fn minutes(self) -> i64 {
        match self {
            CandleLength::One => 1,
            CandleLength::Two => 2,
            CandleLength::Three => 3,
            CandleLength::Five => 5,
            CandleLength::Ten => 10,
            CandleLength::Fifteen => 15,
            CandleLength::Thirty => 30,
            CandleLength::Sixty => 60,
        }
    }

    pub const fn duration(self) -> SignedDuration {
        SignedDuration::from_mins(self.minutes())
    }

    /// A7: one message per candle from 09:15 to 15:30, the last candle ending at 15:30 even when it is shorter: ADC TF
    /// (1 minute) 375 a day, EMA Band (10 minutes) 38.
    pub const fn messages_per_day(self) -> i64 {
        (SESSION_MINUTES + self.minutes() - 1) / self.minutes()
    }

    /// A7: the day's last candle, by its start: ADC TF 15:29, EMA Band 15:25.
    pub fn last_candle(self) -> Time {
        let after_open = SignedDuration::from_mins((self.messages_per_day() - 1) * self.minutes());
        MARKET_OPEN.checked_add(after_open).expect("the last candle starts before 15:30")
    }
}

/// Whether an IST time of day falls in the candles' session, from 09:15 up to (not including) 15:30.
fn in_session(time: Time) -> bool {
    time >= MARKET_OPEN && time < SPOT_CLOSE
}

/// C5, PICK 12: whether a candle time falls on the strategy's candles. Between 09:15 and 15:30 IST a candle starts at
/// 09:15 or a whole number of candle lengths after it; at other hours (a special session) any whole minute passes.
pub fn is_on_candles(candle_time: Timestamp, length: CandleLength) -> bool {
    let time = candle_time.to_zoned_datetime(market_time_zone()).time();
    if time.second() != 0 || time.subsec_nanosecond() != 0 {
        return false;
    }
    if !in_session(time) {
        return true;
    }
    let minutes_after_open = (i64::from(time.hour()) * 60 + i64::from(time.minute()))
        - (i64::from(MARKET_OPEN.hour()) * 60 + i64::from(MARKET_OPEN.minute()));
    minutes_after_open % length.minutes() == 0
}

/// A7: when the candle that starts at `candle_time` ends: one candle length later, except that a candle of the
/// session ends at 15:30 at the latest (EMA Band's 15:25 candle ends at 15:30, after 5 minutes).
pub fn candle_end(candle_time: Timestamp, length: CandleLength) -> Timestamp {
    let full = plus(candle_time, length.duration());
    let zoned = candle_time.to_zoned_datetime(market_time_zone());
    if in_session(zoned.time()) { full.min(ist_timestamp(zoned.date(), SPOT_CLOSE)) } else { full }
}

/// `at` moved by `by`, held at the ends of the supported range: a message may carry any time, and arithmetic on it
/// must never fail.
pub(crate) fn plus(at: Timestamp, by: SignedDuration) -> Timestamp {
    at.checked_add(by).unwrap_or(if by.is_negative() { Timestamp::MIN } else { Timestamp::MAX })
}

/// A8, PICK 4: the sides a strategy sends; all three by default. A message with any other side is rejected (C3), so
/// a long-only strategy can never be sent Short by a script mistake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sides {
    long: bool,
    short: bool,
    flat: bool,
}

/// No side was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("Pick at least one side the strategy sends.")]
pub struct NoSide;

impl Sides {
    /// Long, Short and Flat: what both plan strategies send (plan p.11).
    pub const ALL: Sides = Sides { long: true, short: true, flat: true };

    pub fn new(long: bool, short: bool, flat: bool) -> Result<Self, NoSide> {
        if long || short || flat { Ok(Self { long, short, flat }) } else { Err(NoSide) }
    }

    pub const fn sends(self, side: Side) -> bool {
        match side {
            Side::Long => self.long,
            Side::Short => self.short,
            Side::Flat => self.flat,
        }
    }

    /// The sides sent, in the order Long, Short, Flat.
    pub fn list(self) -> Vec<Side> {
        [Side::Long, Side::Short, Side::Flat].into_iter().filter(|side| self.sends(*side)).collect()
    }
}

/// Why the two missing-signal times cannot be used. The words are shown next to the fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WatchTimesError {
    #[error("The alert time must be longer than one candle.")]
    AlertWithinCandle,
    #[error("The square-off time must be longer than the alert time.")]
    SquareOffNotAfterAlert,
    #[error("Both times can be at most 120 minutes.")]
    TooLong,
}

/// A9, PICK 5: the alert time must be longer than one candle and the square-off time longer than the alert time; both
/// at most 120 minutes. The plan's values fit (A4).
pub fn check_watch_times(length: CandleLength, watch: &WatchSettings) -> Result<(), WatchTimesError> {
    if watch.alert_after > MAX_WATCH_TIME || watch.square_off_after > MAX_WATCH_TIME {
        return Err(WatchTimesError::TooLong);
    }
    if watch.alert_after <= length.duration() {
        return Err(WatchTimesError::AlertWithinCandle);
    }
    if watch.square_off_after <= watch.alert_after {
        return Err(WatchTimesError::SquareOffNotAfterAlert);
    }
    Ok(())
}

/// A5, PICK 1: what "Add strategy" offers to fill the form with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    AdcTf,
    EmaBand,
    Other,
}

/// A preset's values; every one can be changed before saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresetFill {
    pub preset: Preset,
    /// The name the form starts with; empty for Other.
    pub name: &'static str,
    pub candle: Option<CandleLength>,
    pub sides: Sides,
    pub watch: Option<WatchSettings>,
    /// The plan's script values (p.12-14), for the first script copy (E2).
    pub script_values: &'static [(&'static str, &'static str)],
}

/// Plan p.12-13: the values ADC TF's script runs with.
const ADC_TF_VALUES: [(&str, &str); 6] = [
    ("Slow view candles", "30 minutes"),
    ("Lead factor", "1.27"),
    ("Slow average", "63 candles of HLC3"),
    ("Fast view averages", "14, from 5 to 300 candles"),
    ("Base average", "113 candles"),
    ("Trend average", "last 30 calendar days"),
];

/// Plan p.13-14: the values EMA Band's script runs with, its profit lock included.
const EMA_BAND_VALUES: [(&str, &str); 6] = [
    ("Band averages", "14 candles of highs and of lows"),
    ("Signal line", "5 candles of closes"),
    ("Trend candles", "30 minutes"),
    ("Trend average", "100 candles"),
    ("Lock switches on", "at 2.5% profit"),
    ("Lock keeps", "65% of the best profit"),
];

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::AdcTf, Preset::EmaBand, Preset::Other];

    /// The stable name used by the screens.
    pub const fn as_str(self) -> &'static str {
        match self {
            Preset::AdcTf => "adc_tf",
            Preset::EmaBand => "ema_band",
            Preset::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.as_str() == text)
    }

    /// A5: ADC TF and EMA Band from the plan (1- and 10-minute candles, all three sides, the times of A4, the script
    /// values of p.12-14); Other blank but for the sides, all three by default (A8).
    pub const fn fill(self) -> PresetFill {
        match self {
            Preset::AdcTf => PresetFill {
                preset: self,
                name: "ADC TF",
                candle: Some(CandleLength::One),
                sides: Sides::ALL,
                watch: Some(ADC_TF_WATCH),
                script_values: &ADC_TF_VALUES,
            },
            Preset::EmaBand => PresetFill {
                preset: self,
                name: "EMA Band",
                candle: Some(CandleLength::Ten),
                sides: Sides::ALL,
                watch: Some(EMA_BAND_WATCH),
                script_values: &EMA_BAND_VALUES,
            },
            Preset::Other => {
                PresetFill { preset: self, name: "", candle: None, sides: Sides::ALL, watch: None, script_values: &[] }
            }
        }
    }
}

/// D2, PICK 15: an instrument's name as messages carry it: the list's name with any character other than a letter,
/// digit, "-" or "_" turned into "_" (M&M becomes M_M; NIFTY stays NIFTY). `None` when the result is not a code (more
/// than 32 characters).
pub fn name_in_messages(list_name: &str) -> Option<Code> {
    let text: String = list_name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    Code::parse(&text).ok()
}

/// A10, PICK 6: whether a text has the form of a secret code the app makes: 32 letters and digits.
pub fn is_secret_code(text: &str) -> bool {
    text.len() == SECRET_CODE_LEN && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// B2, E3, E4: a script's version label, such as 2026-12-14.1: 1 to 32 characters once the spaces around it are
/// dropped, no control characters. A message names the version of the script that sent it; a script copy carries one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScriptVersion(String);

/// Why a version label cannot be used. The words are shown next to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ScriptVersionError {
    #[error("Give the copy a version label, such as 2026-12-14.1.")]
    Empty,
    #[error("The version label can have at most 32 characters.")]
    TooLong,
    #[error("The version label cannot hold tabs, line breaks or other control characters.")]
    ControlCharacters,
}

impl ScriptVersionError {
    /// The same problem as the end of a sentence about a message's field: "script_version is empty".
    pub const fn problem(self) -> &'static str {
        match self {
            ScriptVersionError::Empty => "is empty",
            ScriptVersionError::TooLong => "is longer than 32 characters",
            ScriptVersionError::ControlCharacters => "may not hold control characters",
        }
    }
}

impl ScriptVersion {
    pub fn parse(text: &str) -> Result<Self, ScriptVersionError> {
        let label = text.trim();
        if label.is_empty() {
            return Err(ScriptVersionError::Empty);
        }
        if label.chars().count() > MAX_VERSION_CHARS {
            return Err(ScriptVersionError::TooLong);
        }
        if label.chars().any(char::is_control) {
            return Err(ScriptVersionError::ControlCharacters);
        }
        Ok(Self(label.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScriptVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// E4 (Q-5 answered 2026-12-15): whether a message's script version calls for the "add a copy of the script" alert:
/// it differs from the newest copy's version label, or the strategy has no copy yet. The message itself is checked and
/// followed as usual: trading goes on.
pub fn version_needs_copy(message: &ScriptVersion, newest_copy: Option<&ScriptVersion>) -> bool {
    newest_copy != Some(message)
}

/// One value a script runs with, kept as a record (E2): "Lead factor" "1.27".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptValue {
    pub name: String,
    pub value: String,
}

/// A checked script copy (E3), ready to keep. It is never changed once kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCopy {
    pub version: ScriptVersion,
    pub text: String,
    /// The file it was read from, when it was chosen rather than pasted.
    pub file_name: Option<String>,
    pub values: Vec<ScriptValue>,
}

/// Why a script copy cannot be kept. The words are shown in the dialog.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScriptCopyError {
    #[error("{0}")]
    Version(ScriptVersionError),
    #[error("Paste the script or choose its file.")]
    NoText,
    #[error("The script is larger than 1 MB.")]
    TooLarge,
    #[error("The script is not plain text.")]
    NotText,
    #[error("Choose a .pine or .txt file.")]
    FileType,
    #[error("A copy can keep at most 50 values.")]
    TooManyValues,
    #[error("Value {row}: give both its name and its value.")]
    ValueHalfFilled { row: usize },
    #[error("Value {row}: the name can have at most 40 characters and the value at most 120.")]
    ValueTooLong { row: usize },
    #[error("Value {row}: tabs, line breaks and other control characters cannot be kept.")]
    ValueControlCharacters { row: usize },
}

/// E3, PICK 19: checks a script copy: a version label, the text pasted or read from a .pine or .txt file (at most 1
/// MB), and up to 50 values, each a name and a value. Rows left empty in both are dropped; rows count from 1.
pub fn check_script_copy(
    version: &str,
    text: &str,
    file_name: Option<&str>,
    values: &[(String, String)],
) -> Result<ScriptCopy, ScriptCopyError> {
    let version = ScriptVersion::parse(version).map_err(ScriptCopyError::Version)?;
    if text.trim().is_empty() {
        return Err(ScriptCopyError::NoText);
    }
    if text.len() > MAX_SCRIPT_BYTES {
        return Err(ScriptCopyError::TooLarge);
    }
    if text.contains('\0') {
        return Err(ScriptCopyError::NotText);
    }
    let file_name = match file_name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => {
            let lower = name.to_ascii_lowercase();
            let is_script_file = lower.ends_with(".pine") || lower.ends_with(".txt");
            let is_plain_name = name.chars().count() <= MAX_FILE_NAME_CHARS
                && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\'));
            if !is_script_file || !is_plain_name {
                return Err(ScriptCopyError::FileType);
            }
            Some(name.to_owned())
        }
        None => None,
    };
    let mut kept = Vec::new();
    for (index, (name, value)) in values.iter().enumerate() {
        let row = index + 1;
        let (name, value) = (name.trim(), value.trim());
        if name.is_empty() && value.is_empty() {
            continue;
        }
        if name.is_empty() || value.is_empty() {
            return Err(ScriptCopyError::ValueHalfFilled { row });
        }
        if name.chars().count() > MAX_VALUE_NAME_CHARS || value.chars().count() > MAX_VALUE_CHARS {
            return Err(ScriptCopyError::ValueTooLong { row });
        }
        if name.chars().chain(value.chars()).any(char::is_control) {
            return Err(ScriptCopyError::ValueControlCharacters { row });
        }
        kept.push(ScriptValue { name: name.to_owned(), value: value.to_owned() });
    }
    if kept.len() > MAX_SCRIPT_VALUES {
        return Err(ScriptCopyError::TooManyValues);
    }
    Ok(ScriptCopy { version, text: text.to_owned(), file_name, values: kept })
}

/// D4, PICK 17: an alert row's on-time light. It shows only; no alert goes out for it (the runs' own watch, with its
/// alerts and square-off, comes with step 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowLight {
    /// Grey: outside 09:15 to 15:30, the hours in which candles end and messages come.
    MarketClosed,
    /// Green: the last accepted message is younger than the strategy's alert time.
    OnTime,
    /// Amber: no accepted message for longer than the alert time; `last_today` is the last one since today's open, if
    /// any ("no message since 10:41:02"), else none has come since the open.
    Quiet { last_today: Option<Timestamp> },
}

/// D4, PICK 17, C10: the light of an alert row whose last accepted message arrived at `last_accepted`. From 09:15 to
/// 15:30 on a trading day it is green while that message is younger than the strategy's missing-signal alert time,
/// amber after that or when none has come since the open (counted from 09:15, as the runs' watch counts, ALG-4 F1),
/// grey outside those hours. Only accepted messages count: ignored and rejected ones never make a row green.
pub fn row_light(last_accepted: Option<Timestamp>, moment: &MarketMoment, watch: &WatchSettings) -> RowLight {
    let open_today = ist_timestamp(moment.date, MARKET_OPEN);
    match check_signals(last_accepted, open_today, moment, watch) {
        SignalWatch::MarketClosed => RowLight::MarketClosed,
        SignalWatch::OnTime => RowLight::OnTime,
        SignalWatch::Late { .. } | SignalWatch::SquareOffDue { .. } => {
            RowLight::Quiet { last_today: last_accepted.filter(|at| *at >= open_today) }
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Date, date, time};

    use super::*;
    use crate::market_time::TradingCalendar;

    const DAY: Date = date(2026, 12, 14);

    fn ist(h: i8, m: i8, s: i8) -> Timestamp {
        ist_timestamp(DAY, time(h, m, s, 0))
    }

    #[test]
    fn a6_a_name_holds_letters_digits_spaces_dashes_and_underscores_and_keeps_its_case() {
        let name = StrategyName::parse("  ADC TF ").unwrap();
        assert_eq!(name.as_str(), "ADC TF");
        assert_eq!(StrategyName::parse("EMA Band").unwrap().as_str(), "EMA Band");
        assert_eq!(StrategyName::parse("trend_15-b").unwrap().as_str(), "trend_15-b");
        assert!(StrategyName::parse(&"A".repeat(MAX_NAME_CHARS)).is_ok());
    }

    #[test]
    fn a6_a_name_is_refused_when_empty_too_long_or_holding_other_characters() {
        assert_eq!(StrategyName::parse("   "), Err(StrategyNameError::Empty));
        assert_eq!(StrategyName::parse(&"A".repeat(MAX_NAME_CHARS + 1)), Err(StrategyNameError::TooLong));
        for odd in ["ADC/TF", "ADC.TF", "ADC\tTF", "ÉMA", "M&M"] {
            assert_eq!(StrategyName::parse(odd), Err(StrategyNameError::BadCharacter), "{odd:?}");
        }
        assert_eq!(StrategyNameError::BadCharacter.problem(), "may only hold letters, digits, spaces, '-' and '_'");
    }

    #[test]
    fn a6_names_are_matched_whatever_their_letter_case() {
        let name = StrategyName::parse("EMA Band").unwrap();
        assert_eq!(name.key(), "EMA BAND");
        assert!(name.same_as(&StrategyName::parse("ema band").unwrap()));
        assert!(!name.same_as(&StrategyName::parse("EMA  Band").unwrap()), "spaces inside count");
    }

    #[test]
    fn a7_candle_lengths_are_the_eight_minute_charts() {
        let minutes: Vec<i64> = CandleLength::ALL.iter().map(|c| c.minutes()).collect();
        assert_eq!(minutes, [1, 2, 3, 5, 10, 15, 30, 60]);
        assert_eq!(CandleLength::from_minutes(10), Some(CandleLength::Ten));
        assert_eq!(CandleLength::from_minutes(4), None);
        assert_eq!(CandleLength::from_minutes(0), None);
    }

    #[test]
    fn a7_messages_per_day_and_the_last_candle_from_the_09_15_open() {
        let session = SPOT_CLOSE.since(MARKET_OPEN).unwrap().total(jiff::Unit::Minute).unwrap();
        assert_eq!(session, 375.0, "SESSION_MINUTES matches the candles' hours");
        assert_eq!((CandleLength::One.messages_per_day(), CandleLength::One.last_candle()), (375, time(15, 29, 0, 0)));
        assert_eq!((CandleLength::Ten.messages_per_day(), CandleLength::Ten.last_candle()), (38, time(15, 25, 0, 0)));
        assert_eq!(
            (CandleLength::Fifteen.messages_per_day(), CandleLength::Fifteen.last_candle()),
            (25, time(15, 15, 0, 0))
        );
        assert_eq!(
            (CandleLength::Sixty.messages_per_day(), CandleLength::Sixty.last_candle()),
            (7, time(15, 15, 0, 0))
        );
        assert_eq!((CandleLength::Two.messages_per_day(), CandleLength::Two.last_candle()), (188, time(15, 29, 0, 0)));
    }

    #[test]
    fn c5_candles_start_at_09_15_and_every_candle_length_after_it() {
        assert!(is_on_candles(ist(9, 15, 0), CandleLength::Ten));
        assert!(is_on_candles(ist(10, 5, 0), CandleLength::Ten));
        assert!(is_on_candles(ist(15, 25, 0), CandleLength::Ten));
        assert!(!is_on_candles(ist(9, 20, 0), CandleLength::Ten), "brief example: EMA Band's 09:20 is off its candles");
        assert!(!is_on_candles(ist(10, 0, 0), CandleLength::Ten));
        assert!(is_on_candles(ist(10, 0, 0), CandleLength::One));
        assert!(is_on_candles(ist(10, 15, 0), CandleLength::Sixty));
        assert!(!is_on_candles(ist(10, 0, 0), CandleLength::Sixty));
    }

    #[test]
    fn c5_outside_09_15_to_15_30_any_whole_minute_passes_and_a_part_minute_never_does() {
        assert!(is_on_candles(ist(15, 30, 0), CandleLength::Ten), "from the close a special session's minute passes");
        assert!(is_on_candles(ist(18, 47, 0), CandleLength::Ten));
        assert!(is_on_candles(ist(9, 14, 0), CandleLength::Fifteen));
        assert!(!is_on_candles(ist(10, 5, 30), CandleLength::One));
        assert!(!is_on_candles(ist(18, 47, 1), CandleLength::Ten));
    }

    #[test]
    fn a7_a_candle_ends_one_length_later_and_the_last_one_at_15_30() {
        assert_eq!(candle_end(ist(10, 0, 0), CandleLength::One), ist(10, 1, 0), "the 10:00 candle closes at 10:01");
        assert_eq!(candle_end(ist(10, 5, 0), CandleLength::Ten), ist(10, 15, 0));
        assert_eq!(candle_end(ist(15, 25, 0), CandleLength::Ten), ist(15, 30, 0), "after 5 minutes");
        assert_eq!(candle_end(ist(15, 15, 0), CandleLength::Sixty), ist(15, 30, 0));
        assert_eq!(candle_end(ist(18, 0, 0), CandleLength::Fifteen), ist(18, 15, 0), "a special session's candle");
        assert_eq!(candle_end(Timestamp::MAX, CandleLength::Sixty), Timestamp::MAX, "never fails on an odd time");
    }

    #[test]
    fn a8_sides_sent_are_all_three_by_default_and_never_none() {
        assert_eq!(Sides::ALL.list(), [Side::Long, Side::Short, Side::Flat]);
        let long_only = Sides::new(true, false, true).unwrap();
        assert!(long_only.sends(Side::Long) && long_only.sends(Side::Flat) && !long_only.sends(Side::Short));
        assert_eq!(Sides::new(false, false, false), Err(NoSide));
    }

    #[test]
    fn a9_the_missing_signal_times_must_exceed_one_candle_then_each_other_and_stay_within_120_minutes() {
        let times = |alert: i64, square: i64| WatchSettings {
            alert_after: SignedDuration::from_secs(alert),
            square_off_after: SignedDuration::from_secs(square),
        };
        assert_eq!(check_watch_times(CandleLength::One, &ADC_TF_WATCH), Ok(()), "the plan's ADC TF times fit");
        assert_eq!(check_watch_times(CandleLength::Ten, &EMA_BAND_WATCH), Ok(()), "the plan's EMA Band times fit");
        assert_eq!(check_watch_times(CandleLength::One, &times(60, 300)), Err(WatchTimesError::AlertWithinCandle));
        assert_eq!(check_watch_times(CandleLength::Ten, &times(600, 1800)), Err(WatchTimesError::AlertWithinCandle));
        assert_eq!(check_watch_times(CandleLength::One, &times(90, 90)), Err(WatchTimesError::SquareOffNotAfterAlert));
        assert_eq!(check_watch_times(CandleLength::Sixty, &times(3700, 7201)), Err(WatchTimesError::TooLong));
        assert_eq!(check_watch_times(CandleLength::Sixty, &times(3700, 7200)), Ok(()));
    }

    #[test]
    fn a5_the_presets_fill_the_plans_strategies_and_other_is_blank() {
        let adc = Preset::AdcTf.fill();
        assert_eq!(
            (adc.name, adc.candle, adc.sides, adc.watch),
            ("ADC TF", Some(CandleLength::One), Sides::ALL, Some(ADC_TF_WATCH))
        );
        assert_eq!(adc.script_values[1], ("Lead factor", "1.27"));
        let ema = Preset::EmaBand.fill();
        assert_eq!((ema.name, ema.candle, ema.watch), ("EMA Band", Some(CandleLength::Ten), Some(EMA_BAND_WATCH)));
        assert_eq!(ema.script_values.len(), 6);
        let other = Preset::Other.fill();
        assert_eq!((other.name, other.candle, other.watch, other.script_values.len()), ("", None, None, 0));
        assert_eq!(other.sides, Sides::ALL, "A8: all three sides by default");
        assert!(Preset::ALL.iter().all(|p| Preset::parse(p.as_str()) == Some(*p)));
    }

    #[test]
    fn d2_the_name_in_messages_turns_other_characters_into_underscores() {
        assert_eq!(name_in_messages("NIFTY").unwrap().as_str(), "NIFTY");
        assert_eq!(name_in_messages("M&M").unwrap().as_str(), "M_M");
        assert_eq!(name_in_messages("BAJAJ-AUTO").unwrap().as_str(), "BAJAJ-AUTO");
        assert_eq!(name_in_messages("NIFTY NXT 50").unwrap().as_str(), "NIFTY_NXT_50");
        assert_eq!(name_in_messages(&"X".repeat(33)), None);
    }

    #[test]
    fn a10_a_secret_code_is_32_letters_and_digits() {
        assert!(is_secret_code("aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1dF"));
        assert!(!is_secret_code("aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1d"), "31 characters");
        assert!(!is_secret_code("aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1d-"));
    }

    #[test]
    fn e3_a_version_label_is_1_to_32_characters_without_control_characters() {
        assert_eq!(ScriptVersion::parse(" 2026-12-14.1 ").unwrap().as_str(), "2026-12-14.1");
        assert_eq!(ScriptVersion::parse(""), Err(ScriptVersionError::Empty));
        assert_eq!(ScriptVersion::parse(&"v".repeat(33)), Err(ScriptVersionError::TooLong));
        assert_eq!(ScriptVersion::parse("v1\nv2"), Err(ScriptVersionError::ControlCharacters));
    }

    #[test]
    fn e4_a_version_that_differs_from_the_newest_copy_or_no_copy_at_all_calls_for_a_copy() {
        let v = |text: &str| ScriptVersion::parse(text).unwrap();
        assert!(!version_needs_copy(&v("2026-12-14.1"), Some(&v("2026-12-14.1"))));
        assert!(version_needs_copy(&v("2026-12-15.1"), Some(&v("2026-12-14.1"))), "brief example");
        assert!(version_needs_copy(&v("2026-12-14.1"), None), "no copy yet");
    }

    fn values(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn e3_a_script_copy_keeps_its_label_text_file_name_and_filled_values() {
        let copy = check_script_copy(
            "2026-12-14.1",
            "//@version=6\nindicator(\"ADC TF\")\n",
            Some("adc-tf.pine"),
            &values(&[("Lead factor", "1.27"), ("", ""), (" Base average ", " 113 candles ")]),
        )
        .unwrap();
        assert_eq!(copy.version.as_str(), "2026-12-14.1");
        assert_eq!(copy.file_name.as_deref(), Some("adc-tf.pine"));
        assert_eq!(copy.values.len(), 2, "the empty row is dropped");
        assert_eq!(copy.values[1], ScriptValue { name: "Base average".into(), value: "113 candles".into() });
        assert!(check_script_copy("v1", "text", Some("ADC.TXT"), &[]).is_ok(), "any letter case of .txt");
    }

    #[test]
    fn e3_a_script_copy_is_refused_without_text_over_1_mb_or_with_odd_files_and_values() {
        assert_eq!(check_script_copy("v1", "  \n", None, &[]), Err(ScriptCopyError::NoText));
        assert_eq!(
            check_script_copy("v1", &"x".repeat(MAX_SCRIPT_BYTES + 1), None, &[]),
            Err(ScriptCopyError::TooLarge)
        );
        assert!(check_script_copy("v1", &"x".repeat(MAX_SCRIPT_BYTES), None, &[]).is_ok(), "1 MB exactly");
        assert_eq!(check_script_copy("v1", "a\0b", None, &[]), Err(ScriptCopyError::NotText));
        assert_eq!(check_script_copy("v1", "x", Some("script.js"), &[]), Err(ScriptCopyError::FileType));
        assert_eq!(check_script_copy("v1", "x", Some("../adc.pine"), &[]), Err(ScriptCopyError::FileType));
        assert_eq!(check_script_copy("", "x", None, &[]), Err(ScriptCopyError::Version(ScriptVersionError::Empty)));
        assert_eq!(
            check_script_copy("v1", "x", None, &values(&[("Lead factor", "")])),
            Err(ScriptCopyError::ValueHalfFilled { row: 1 })
        );
        assert_eq!(
            check_script_copy("v1", "x", None, &values(&[("a", "1"), ("b", &"9".repeat(121))])),
            Err(ScriptCopyError::ValueTooLong { row: 2 })
        );
        let many: Vec<(String, String)> = (0..51).map(|i| (format!("v{i}"), "1".to_owned())).collect();
        assert_eq!(check_script_copy("v1", "x", None, &many), Err(ScriptCopyError::TooManyValues));
    }

    #[test]
    fn d4_a_row_is_green_while_its_last_accepted_message_is_younger_than_the_alert_time() {
        let moment = |at| TradingCalendar::default().moment(at);
        let last = Some(ist(10, 41, 2));
        assert_eq!(row_light(last, &moment(ist(10, 42, 31)), &ADC_TF_WATCH), RowLight::OnTime);
        assert_eq!(
            row_light(last, &moment(ist(10, 42, 32)), &ADC_TF_WATCH),
            RowLight::Quiet { last_today: last },
            "\"no message since 10:41:02\""
        );
        assert_eq!(row_light(last, &moment(ist(10, 51, 0)), &EMA_BAND_WATCH), RowLight::OnTime);
    }

    #[test]
    fn d4_a_row_without_a_message_since_the_open_turns_amber_after_the_alert_time_and_grey_when_closed() {
        let moment = |at| TradingCalendar::default().moment(at);
        let yesterday = Some(ist_timestamp(date(2026, 12, 11), time(15, 30, 0, 0)));
        assert_eq!(row_light(yesterday, &moment(ist(9, 16, 29)), &ADC_TF_WATCH), RowLight::OnTime);
        assert_eq!(row_light(yesterday, &moment(ist(9, 16, 30)), &ADC_TF_WATCH), RowLight::Quiet { last_today: None });
        assert_eq!(row_light(None, &moment(ist(11, 0, 0)), &ADC_TF_WATCH), RowLight::Quiet { last_today: None });
        assert_eq!(row_light(None, &moment(ist(16, 0, 0)), &ADC_TF_WATCH), RowLight::MarketClosed);
        let saturday = ist_timestamp(date(2026, 12, 19), time(11, 0, 0, 0));
        assert_eq!(row_light(None, &moment(saturday), &ADC_TF_WATCH), RowLight::MarketClosed);
    }
}
