//! The plan's worked days as the integration tests replay them, on paper (paper_days.rs) and with a live run
//! (live_runs.rs): the week of the plan's sample on the test calendar, EMA Band's strategy, and the messages of a
//! replay, each sent as its candle closes.

use jiff::civil::{Date, date};
use uuid::Uuid;

use engine::strategies::{SettingsForm, StrategyForm};

use super::ist;
use super::paper::Paper;

/// The week of the plan's sample (p.17-18) on the test calendar: NIFTY's weekly expiry is Tuesday 15 Dec 2026, the
/// next one Tuesday 22 Dec.
pub const FRI: Date = date(2026, 12, 11);
pub const MON: Date = date(2026, 12, 14);
pub const TUE: Date = date(2026, 12, 15);
pub const WED: Date = date(2026, 12, 16);
pub const EXPIRY: Date = TUE;
pub const NEXT_EXPIRY: Date = date(2026, 12, 22);

/// EMA Band (plan p.10): 10-minute candles; red after 11 minutes without a message, square off after 30.
pub fn ema_band() -> StrategyForm {
    StrategyForm {
        preset: "other".into(),
        name: "EMA Band".into(),
        settings: SettingsForm {
            candle_minutes: 10,
            sends_long: true,
            sends_short: true,
            sends_flat: true,
            alert_after_secs: 11 * 60,
            square_off_after_secs: 30 * 60,
        },
    }
}

/// One minute's message of a replay: when it is received (IST, on the replay's day) and what it says.
pub struct Minute {
    pub received: (i8, i8),
    pub side: &'static str,
    pub previous: &'static str,
    pub since: &'static str,
}

/// ADC TF's messages received at each minute from `from` to `to` (both included): `side` since the candle starting at
/// `since`, after `previous`.
pub fn every_minute(
    from: (i8, i8),
    to: (i8, i8),
    side: &'static str,
    previous: &'static str,
    since: &'static str,
) -> Vec<Minute> {
    let first = i16::from(from.0) * 60 + i16::from(from.1);
    let last = i16::from(to.0) * 60 + i16::from(to.1);
    (first..=last)
        .map(|minute| Minute {
            received: (i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap()),
            side,
            previous,
            since,
        })
        .collect()
}

/// "HH:MM" of the 1-minute candle that closed at `received`.
fn closed_candle(received: (i8, i8)) -> String {
    let minute = i16::from(received.0) * 60 + i16::from(received.1) - 1;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// Sends each message at its minute, as its candle closes, and waits until the run has acted on it; returns each
/// message's time with the run's action and reason.
pub async fn replay(paper: &Paper, run_id: Uuid, day: Date, minutes: &[Minute]) -> Vec<((i8, i8), String, String)> {
    let mut decided = Vec::with_capacity(minutes.len());
    for minute in minutes {
        let (hour, min) = minute.received;
        paper.prices_at(ist(day, hour, min, 0)).await;
        let candle = closed_candle(minute.received);
        let decision_id = paper.post_on(day, minute.side, minute.previous, (day, minute.since), &candle).await;
        let (action, reason) = paper.settle(run_id, decision_id).await;
        decided.push((minute.received, action, reason));
    }
    decided
}

/// EMA Band's message times on a day: each 10-minute candle's close from 09:25 to 15:25, then the last candle's at
/// 15:30, which is still followed (brief ALG-24 N9).
pub fn ema_band_closes() -> Vec<(i8, i8)> {
    let mut closes: Vec<(i8, i8)> = (0..=36i16)
        .map(|candle| {
            let minute = 9 * 60 + 25 + 10 * candle;
            (i8::try_from(minute / 60).unwrap(), i8::try_from(minute % 60).unwrap())
        })
        .collect();
    closes.push((15, 30));
    closes
}

/// "HH:MM" of the 10-minute candle that closed at `close`; the day's last candle starts at 15:25 and closes at
/// 15:30, where spot ends.
pub fn ten_minute_candle(close: (i8, i8)) -> String {
    if close == (15, 30) {
        return "15:25".to_owned();
    }
    let minute = i16::from(close.0) * 60 + i16::from(close.1) - 10;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}
