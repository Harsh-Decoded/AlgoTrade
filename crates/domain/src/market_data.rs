//! Market Data timing rules (brief ALG-5 rules K4, K5, K7, L3 and H1, PICK 4, 5 and 9; brief ALG-15 rule P5): when the
//! app logs in and downloads the day's list, how it reconnects the price stream, how fast it may subscribe prices, when
//! it stops logging in because another program uses the key, when it warns that the API access is about to end, and
//! when a price stream that is down turns the Data light red.

use std::collections::VecDeque;

use jiff::civil::{Date, Time};
use jiff::{SignedDuration, Span, Timestamp};

use crate::market_time::{MARKET_OPEN, MarketMoment, TradingCalendar, ist_timestamp};

/// K4: the morning login on each trading day, so one 24-hour session covers the whole market day.
pub const MORNING_LOGIN: Time = Time::constant(8, 25, 0, 0);

/// L3: the day's list is first tried at 08:30 IST (or at start-up or when Market Data connects, if later).
pub const LIST_DOWNLOAD_FROM: Time = Time::constant(8, 30, 0, 0);

/// L3: a failed or refused download is tried again 2 minutes later, all day if needed.
pub const LIST_RETRY_AFTER: SignedDuration = SignedDuration::from_mins(2);

/// K5: the waits before the first reconnect attempts after the stream is lost.
pub const RECONNECT_FIRST_WAITS: [SignedDuration; 5] = [
    SignedDuration::from_secs(1),
    SignedDuration::from_secs(2),
    SignedDuration::from_secs(4),
    SignedDuration::from_secs(8),
    SignedDuration::from_secs(16),
];

/// K5: after those, every 30 seconds, all day.
pub const RECONNECT_WAIT_AFTER: SignedDuration = SignedDuration::from_secs(30);

/// P5 (decision 0044): the broker's server takes at most this many instruments in one subscription request.
pub const SUBSCRIPTIONS_PER_REQUEST: usize = 100;

/// P5 (decision 0044): the least time between two subscription requests, to subscribe or to unsubscribe. The broker's
/// exact limit is not known (open question Q-29); this changes only with the owner's approval.
pub const SUBSCRIPTION_SPACING: SignedDuration = SignedDuration::from_secs(10);

/// P5: the waits before a subscription request goes again after its first refusals in a row ...
pub const SUBSCRIPTION_FIRST_RETRY_WAITS: [SignedDuration; 3] =
    [SUBSCRIPTION_SPACING, SignedDuration::from_secs(20), SignedDuration::from_secs(40)];

/// ... and after every further one.
pub const SUBSCRIPTION_RETRY_WAIT_AFTER: SignedDuration = SignedDuration::from_secs(60);

/// K4: our session ended by another login this many times ...
pub const SESSION_ENDINGS_LIMIT: usize = 3;

/// ... within this time means another program uses the key: the app stops logging in.
pub const SESSION_ENDINGS_WINDOW: SignedDuration = SignedDuration::from_mins(10);

/// K7, PICK 9: the app warns this many days before the Market Data API access ends.
pub const ACCESS_ENDING_WARNING_DAYS: i64 = 14;

/// H1: the price stream down for this long in market hours turns the Data light red (shorter drops are amber while it
/// reconnects).
pub const DOWN_TURNS_RED_AFTER: SignedDuration = SignedDuration::from_secs(60);

/// K5: the wait before reconnect attempt number `attempt`, counted from 1 after each loss: 1, 2, 4, 8 and 16 s, then
/// 30 s.
pub fn reconnect_wait(attempt: u32) -> SignedDuration {
    let index = attempt.checked_sub(1).and_then(|index| usize::try_from(index).ok());
    index.and_then(|index| RECONNECT_FIRST_WAITS.get(index)).copied().unwrap_or(RECONNECT_WAIT_AFTER)
}

/// P5: the wait before the next subscription request after `refusals` refusals in a row: 10, 20 and 40 s, then 60 s.
/// With none it is the spacing every request keeps.
pub fn subscription_wait(refusals: u32) -> SignedDuration {
    let index = usize::try_from(refusals.saturating_sub(1)).unwrap_or(usize::MAX);
    SUBSCRIPTION_FIRST_RETRY_WAITS.get(index).copied().unwrap_or(SUBSCRIPTION_RETRY_WAIT_AFTER)
}

/// K4: the next morning login after `now`: 08:25 IST today if today is a trading day and it is not yet 08:25,
/// otherwise 08:25 on the next trading day. No logins on other days unless the person presses Connect.
pub fn next_morning_login(now: Timestamp, calendar: &TradingCalendar) -> Timestamp {
    let moment = calendar.moment(now);
    let today = ist_timestamp(moment.date, MORNING_LOGIN);
    if moment.is_trading_day && now < today {
        today
    } else {
        ist_timestamp(calendar.next_trading_day(moment.date), MORNING_LOGIN)
    }
}

/// L3: when the next list download is due. `list_day` is the trading day of the list in use and `last_failure` the
/// time of the last download that failed or was refused. On a trading day without its list: from 08:30, and 2
/// minutes after a failure; the time may have passed, and then the download is due now. Otherwise 08:30 on the next
/// trading day: one download per trading day.
pub fn next_list_download(
    now: Timestamp,
    calendar: &TradingCalendar,
    list_day: Option<Date>,
    last_failure: Option<Timestamp>,
) -> Timestamp {
    let moment = calendar.moment(now);
    if moment.is_trading_day && list_day != Some(moment.date) {
        let from = ist_timestamp(moment.date, LIST_DOWNLOAD_FROM);
        let retry = last_failure.and_then(|failed| failed.checked_add(LIST_RETRY_AFTER).ok());
        return retry.map_or(from, |retry| retry.max(from));
    }
    ist_timestamp(calendar.next_trading_day(moment.date), LIST_DOWNLOAD_FROM)
}

/// K4: the times another login ended our session. Three within 10 minutes means another program uses the key; the
/// app then stops logging in, turns Data red and alerts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionEndings {
    recent: VecDeque<Timestamp>,
}

impl SessionEndings {
    /// Records an ending at `at`. True when it makes 3 within 10 minutes.
    pub fn record(&mut self, at: Timestamp) -> bool {
        self.recent.push_back(at);
        while let Some(first) = self.recent.front()
            && at.duration_since(*first) > SESSION_ENDINGS_WINDOW
        {
            self.recent.pop_front();
        }
        self.recent.len() >= SESSION_ENDINGS_LIMIT
    }

    /// Forgets the endings: after the person connects again.
    pub fn clear(&mut self) {
        self.recent.clear();
    }
}

/// H1: when the Data light turns red for a price stream that has been down since `down_since`, if it is still down:
/// 60 s of market hours after it went down; time before the open does not count. `None` when the market does not open
/// again today.
pub fn down_turns_red_at(moment: &MarketMoment, down_since: Timestamp) -> Option<Timestamp> {
    if !moment.is_trading_day {
        return None;
    }
    let open = ist_timestamp(moment.date, MARKET_OPEN);
    let red_at = down_since.max(open).checked_add(DOWN_TURNS_RED_AFTER).ok()?;
    let close = ist_timestamp(moment.date, crate::market_time::MARKET_CLOSE);
    (red_at < close).then_some(red_at)
}

/// H1: whether a price stream down since `down_since` turns the Data light red at `moment`: down for 60 s or more of
/// today's market hours.
pub fn is_down_too_long(moment: &MarketMoment, down_since: Timestamp) -> bool {
    moment.is_market_open() && down_turns_red_at(moment, down_since).is_some_and(|red_at| moment.at >= red_at)
}

/// K7, PICK 9: whether the Market Data API access, which ends on `ends_on`, ends within 14 days of `today` (or has
/// ended).
pub fn access_ends_soon(today: Date, ends_on: Date) -> bool {
    ends_on.checked_sub(Span::new().days(ACCESS_ENDING_WARNING_DAYS)).is_ok_and(|warn_from| today >= warn_from)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn ist(text: &str) -> Timestamp {
        let local: jiff::civil::DateTime = text.parse().unwrap();
        ist_timestamp(local.date(), local.time())
    }

    /// A made-up holiday on Wed 16 Dec 2026.
    fn calendar() -> TradingCalendar {
        TradingCalendar::new([date(2026, 12, 16)])
    }

    #[test]
    fn k5_reconnect_waits_are_1_2_4_8_and_16_seconds_then_every_30_seconds() {
        let waits: Vec<i64> = (1..=8).map(|attempt| reconnect_wait(attempt).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(reconnect_wait(0), RECONNECT_WAIT_AFTER, "no attempt 0: the safe long wait");
    }

    #[test]
    fn p5_subscription_requests_go_10_seconds_apart_and_after_refusals_10_20_and_40_then_60() {
        let waits: Vec<i64> = (0..=6).map(|refusals| subscription_wait(refusals).as_secs()).collect();
        assert_eq!(waits, [10, 10, 20, 40, 60, 60, 60], "none refused, then after each refusal in a row");
        assert_eq!(SUBSCRIPTIONS_PER_REQUEST, 100);
    }

    #[test]
    fn k4_the_morning_login_is_at_08_25_on_trading_days_only() {
        let calendar = calendar();
        assert_eq!(next_morning_login(ist("2026-12-14T07:00:00"), &calendar), ist("2026-12-14T08:25:00"));
        assert_eq!(next_morning_login(ist("2026-12-14T08:25:00"), &calendar), ist("2026-12-15T08:25:00"));
        assert_eq!(next_morning_login(ist("2026-12-15T20:00:00"), &calendar), ist("2026-12-17T08:25:00"), "holiday");
        assert_eq!(next_morning_login(ist("2026-12-19T08:00:00"), &calendar), ist("2026-12-21T08:25:00"), "Saturday");
    }

    #[test]
    fn l3_the_list_is_first_tried_at_08_30_then_every_2_minutes_until_one_passes() {
        let calendar = calendar();
        let monday = date(2026, 12, 14);
        assert_eq!(next_list_download(ist("2026-12-14T07:10:00"), &calendar, None, None), ist("2026-12-14T08:30:00"));
        let failed = ist("2026-12-14T08:30:04");
        assert_eq!(
            next_list_download(ist("2026-12-14T08:30:05"), &calendar, None, Some(failed)),
            ist("2026-12-14T08:32:04")
        );
        let yesterdays = Some(date(2026, 12, 11));
        assert_eq!(
            next_list_download(ist("2026-12-14T08:31:00"), &calendar, yesterdays, None),
            ist("2026-12-14T08:30:00"),
            "already due: the last list is from Friday"
        );
        assert_eq!(
            next_list_download(ist("2026-12-14T08:31:00"), &calendar, Some(monday), None),
            ist("2026-12-15T08:30:00"),
            "one download per trading day"
        );
    }

    #[test]
    fn l3_a_start_after_08_30_downloads_at_once_and_an_old_failure_does_not_delay_it() {
        let calendar = calendar();
        let yesterday_failure = Some(ist("2026-12-11T15:00:00"));
        let now = ist("2026-12-14T11:00:00");
        assert_eq!(next_list_download(now, &calendar, None, yesterday_failure), ist("2026-12-14T08:30:00"));
    }

    #[test]
    fn l3_no_download_on_holidays_and_weekends() {
        let calendar = calendar();
        let tuesday = Some(date(2026, 12, 15));
        assert_eq!(
            next_list_download(ist("2026-12-16T09:00:00"), &calendar, tuesday, None),
            ist("2026-12-17T08:30:00"),
            "Wednesday is a holiday"
        );
        let friday = Some(date(2026, 12, 18));
        assert_eq!(
            next_list_download(ist("2026-12-19T09:00:00"), &calendar, friday, None),
            ist("2026-12-21T08:30:00"),
            "Saturday"
        );
    }

    #[test]
    fn k4_three_session_endings_within_10_minutes_mean_another_program_uses_the_key() {
        let mut endings = SessionEndings::default();
        assert!(!endings.record(ist("2026-12-14T10:00:00")));
        assert!(!endings.record(ist("2026-12-14T10:04:00")));
        assert!(endings.record(ist("2026-12-14T10:10:00")), "the third within 10 minutes");
    }

    #[test]
    fn k4_endings_further_apart_than_10_minutes_do_not_count_together() {
        let mut endings = SessionEndings::default();
        assert!(!endings.record(ist("2026-12-14T10:00:00")));
        assert!(!endings.record(ist("2026-12-14T10:06:00")));
        assert!(!endings.record(ist("2026-12-14T10:10:01")), "the first is more than 10 minutes back");
        assert!(endings.record(ist("2026-12-14T10:12:00")));
        endings.clear();
        assert!(!endings.record(ist("2026-12-14T10:13:00")));
    }

    #[test]
    fn h1_a_stream_down_for_60_seconds_in_market_hours_turns_data_red() {
        let calendar = calendar();
        let lost = ist("2026-12-14T10:02:11");
        let at = |text| calendar.moment(ist(text));
        assert_eq!(down_turns_red_at(&at("2026-12-14T10:02:52"), lost), Some(ist("2026-12-14T10:03:11")));
        assert!(!is_down_too_long(&at("2026-12-14T10:03:10"), lost));
        assert!(is_down_too_long(&at("2026-12-14T10:03:11"), lost));
    }

    #[test]
    fn h1_time_before_the_open_and_after_the_close_does_not_count() {
        let calendar = calendar();
        let at = |text| calendar.moment(ist(text));
        let since_dawn = ist("2026-12-14T07:00:00");
        assert_eq!(down_turns_red_at(&at("2026-12-14T08:00:00"), since_dawn), Some(ist("2026-12-14T09:16:00")));
        assert!(!is_down_too_long(&at("2026-12-14T09:15:59"), since_dawn));
        assert!(is_down_too_long(&at("2026-12-14T09:16:00"), since_dawn));
        let at_the_end_of_spot = ist("2026-12-14T15:29:30");
        assert_eq!(
            down_turns_red_at(&at("2026-12-14T15:29:40"), at_the_end_of_spot),
            Some(ist("2026-12-14T15:30:30")),
            "the options trade until 15:45 (brief ALG-24 N2)"
        );
        let near_close = ist("2026-12-14T15:44:30");
        assert_eq!(down_turns_red_at(&at("2026-12-14T15:44:40"), near_close), None, "the close comes first");
        assert!(!is_down_too_long(&at("2026-12-14T16:00:00"), since_dawn), "after the close");
        assert!(!is_down_too_long(&at("2026-12-16T11:00:00"), since_dawn), "a holiday");
        assert_eq!(down_turns_red_at(&at("2026-12-16T11:00:00"), since_dawn), None);
    }

    #[test]
    fn k7_the_api_access_end_is_warned_14_days_ahead() {
        let ends_on = date(2026, 9, 29);
        assert!(!access_ends_soon(date(2026, 9, 14), ends_on));
        assert!(access_ends_soon(date(2026, 9, 15), ends_on));
        assert!(access_ends_soon(date(2026, 9, 29), ends_on));
        assert!(access_ends_soon(date(2026, 10, 1), ends_on), "already ended");
    }
}
