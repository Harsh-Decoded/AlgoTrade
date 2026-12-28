//! The missing-signal watch (plan p.10 "If messages stop", decision 19, safety rule 14; brief ALG-4 F1-F5).
//!
//! Each strategy sends one message per candle. When none arrives for one candle plus a short grace, the light turns
//! red, an alert goes out and no new trade is opened, but the position is kept; when messages stay missing past a
//! second limit, the run squares off and pauses (see [`crate::run::Run::on_signals_missing`]).

use jiff::{SignedDuration, Timestamp};

use crate::market_time::{MARKET_OPEN, MarketMoment, ist_timestamp};

/// A run's watch limits (plan p.23). The plan's defaults belong to each strategy: ADC TF 1 min 30 s and 5 min, EMA
/// Band 11 min and 30 min; they come with the strategy record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchSettings {
    /// No message for this long: red light, alert, no new trades.
    pub alert_after: SignedDuration,
    /// No message for this long: square off and pause.
    pub square_off_after: SignedDuration,
}

/// What the watch says about a run's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalWatch {
    /// The watch runs only while candles form, 09:15 to 15:30 (plan p.10; brief ALG-24 N4): TradingView sends nothing
    /// after the last candle's message.
    MarketClosed,
    /// Green light.
    OnTime,
    /// Red light since `since`: alert, no new trades, the position is kept.
    Late { since: Timestamp },
    /// Still missing since `since`: square off and pause the run.
    SquareOffDue { since: Timestamp },
}

impl SignalWatch {
    /// The stable name shown with the run's signal light.
    pub const fn as_str(self) -> &'static str {
        match self {
            SignalWatch::MarketClosed => "market_closed",
            SignalWatch::OnTime => "on_time",
            SignalWatch::Late { .. } => "late",
            SignalWatch::SquareOffDue { .. } => "square_off_due",
        }
    }

    /// Whether new trades are held back: a late run opens nothing new (rule F2).
    pub const fn holds_new_trades(self) -> bool {
        matches!(self, SignalWatch::Late { .. } | SignalWatch::SquareOffDue { .. })
    }
}

/// Checks a run's messages at `moment` (rules F1-F5). `last_message_at` is when the last message of the run's strategy
/// and instrument was received, followed or not; `watching_since` is when the run started or was last resumed.
/// The time without a message counts from the latest of those two and today's 09:15 open, so the market-closed hours
/// never count: ADC TF is late at 09:16:30 if no message has come since the open (decision 0026). It ends at 15:30 with
/// the last candle, although options trade until 15:45 (brief ALG-24 N4).
pub fn check_signals(
    last_message_at: Option<Timestamp>,
    watching_since: Timestamp,
    moment: &MarketMoment,
    settings: &WatchSettings,
) -> SignalWatch {
    if !moment.is_spot_open() {
        return SignalWatch::MarketClosed;
    }
    let open_today = ist_timestamp(moment.date, MARKET_OPEN);
    let counted_from = [Some(open_today), Some(watching_since), last_message_at].into_iter().flatten().max();
    let counted_from = counted_from.unwrap_or(open_today);
    let silent_for = moment.at.duration_since(counted_from);
    if silent_for >= settings.square_off_after {
        SignalWatch::SquareOffDue { since: counted_from + settings.square_off_after }
    } else if silent_for >= settings.alert_after {
        SignalWatch::Late { since: counted_from + settings.alert_after }
    } else {
        SignalWatch::OnTime
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Date, Time, date};

    use super::*;
    use crate::market_time::TradingCalendar;

    const ADC_TF: WatchSettings =
        WatchSettings { alert_after: SignedDuration::from_secs(90), square_off_after: SignedDuration::from_mins(5) };
    const EMA_BAND: WatchSettings =
        WatchSettings { alert_after: SignedDuration::from_mins(11), square_off_after: SignedDuration::from_mins(30) };

    const DAY: Date = date(2026, 12, 14);

    fn at(h: i8, m: i8, s: i8) -> Timestamp {
        ist_timestamp(DAY, Time::constant(h, m, s, 0))
    }

    fn watch(last: Option<Timestamp>, now: Timestamp, settings: &WatchSettings) -> SignalWatch {
        let started = ist_timestamp(date(2026, 12, 11), Time::constant(9, 0, 0, 0));
        check_signals(last, started, &TradingCalendar::default().moment(now), settings)
    }

    #[test]
    fn plan_example_signals_stop_13_02_red_at_13_03_30_green_again_at_13_05() {
        let last = Some(at(13, 2, 0));
        assert_eq!(watch(last, at(13, 3, 29), &ADC_TF), SignalWatch::OnTime);
        assert_eq!(watch(last, at(13, 3, 30), &ADC_TF), SignalWatch::Late { since: at(13, 3, 30) });
        assert_eq!(watch(last, at(13, 4, 59), &ADC_TF), SignalWatch::Late { since: at(13, 3, 30) });
        // The 13:05 message turns the light green; the side is matched as usual (nothing traded if still Long).
        assert_eq!(watch(Some(at(13, 5, 0)), at(13, 5, 1), &ADC_TF), SignalWatch::OnTime);
    }

    #[test]
    fn adc_tf_squares_off_after_5_minutes_without_a_message() {
        let last = Some(at(13, 2, 0));
        assert_eq!(watch(last, at(13, 6, 59), &ADC_TF), SignalWatch::Late { since: at(13, 3, 30) });
        assert_eq!(watch(last, at(13, 7, 0), &ADC_TF), SignalWatch::SquareOffDue { since: at(13, 7, 0) });
    }

    #[test]
    fn ema_band_is_late_after_11_minutes_and_squares_off_after_30() {
        let last = Some(at(11, 0, 0));
        assert_eq!(watch(last, at(11, 10, 59), &EMA_BAND), SignalWatch::OnTime);
        assert_eq!(watch(last, at(11, 11, 0), &EMA_BAND), SignalWatch::Late { since: at(11, 11, 0) });
        assert_eq!(watch(last, at(11, 30, 0), &EMA_BAND), SignalWatch::SquareOffDue { since: at(11, 30, 0) });
    }

    #[test]
    fn n4_the_watch_runs_only_while_candles_form() {
        assert_eq!(watch(Some(at(15, 30, 0)), at(16, 0, 0), &ADC_TF), SignalWatch::MarketClosed);
        // The options trade until 15:45, but no message follows the last candle's: silence is no fault.
        let last = Some(at(15, 30, 36));
        for (minute, second) in [(30, 0), (32, 10), (35, 40), (44, 59)] {
            assert_eq!(watch(last, at(15, minute, second), &ADC_TF), SignalWatch::MarketClosed, "15:{minute}");
        }
        assert_eq!(watch(Some(at(15, 27, 0)), at(15, 29, 59), &ADC_TF), SignalWatch::Late { since: at(15, 28, 30) });
        assert_eq!(watch(None, at(9, 14, 59), &ADC_TF), SignalWatch::MarketClosed);
    }

    #[test]
    fn the_day_counts_from_09_15_so_adc_tf_is_late_at_09_16_30_without_a_message() {
        // Yesterday's last message (the 15:29 candle) does not make the morning late at once.
        let yesterday = Some(ist_timestamp(date(2026, 12, 11), Time::constant(15, 30, 0, 0)));
        assert_eq!(watch(yesterday, at(9, 15, 0), &ADC_TF), SignalWatch::OnTime);
        assert_eq!(watch(yesterday, at(9, 16, 29), &ADC_TF), SignalWatch::OnTime);
        assert_eq!(watch(yesterday, at(9, 16, 30), &ADC_TF), SignalWatch::Late { since: at(9, 16, 30) });
        assert_eq!(watch(Some(at(9, 16, 0)), at(9, 16, 30), &ADC_TF), SignalWatch::OnTime, "the 09:16 message came");
    }

    #[test]
    fn the_watch_counts_from_a_resume_not_from_before_it() {
        let resumed = at(12, 0, 0);
        let moment = TradingCalendar::default().moment(at(12, 1, 0));
        assert_eq!(check_signals(Some(at(11, 0, 0)), resumed, &moment, &ADC_TF), SignalWatch::OnTime);
    }

    #[test]
    fn a_late_run_holds_back_new_trades() {
        assert!(!SignalWatch::OnTime.holds_new_trades());
        assert!(SignalWatch::Late { since: at(13, 3, 30) }.holds_new_trades());
        assert!(SignalWatch::SquareOffDue { since: at(13, 7, 0) }.holds_new_trades());
    }
}
