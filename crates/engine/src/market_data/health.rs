//! The prices' health and the window that follows spot (rules P3, P4, P7, C5, C6, H1 and H2). Checked after every
//! change of the service and every second while Market Data is set up: the window moves when spot has gone far enough,
//! changes of the prices' health are written to the connection log, a red Data light alerts once per reason in 10
//! minutes, and the calendar's warnings are sent as alerts at start-up and at 08:25 IST on weekdays.

use std::collections::HashMap;

use jiff::civil::{Date, Weekday};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use uuid::Uuid;

use domain::calendar::{CalendarWarning, market_seems_closed};
use domain::instruments::{SpotSource, stream_strikes, window_needs_move};
use domain::market_data::{MORNING_LOGIN, next_morning_login};
use domain::market_time::{MARKET_OPEN, MarketMoment, ist_timestamp};
use domain::prices::{MAX_CLOCK_LEAD, SPOT_MAX_AGE, SpotFreshness, spot_freshness};
use domain::strike::{PLAN_STRIKE_WINDOW_PERCENT, atm_strike};

use super::plan::spot_ref;
use super::service::Service;
use super::status::{LightLevel, ListView, MarketDataStatus, PricesHealth};
use super::words::{self, AlertLevel};
use crate::instruments::daily::DayList;

/// How often the health is checked while Market Data is set up.
const CHECK_EVERY: SignedDuration = SignedDuration::from_secs(1);
/// A red light's reason alerts again only after this long (rule H2).
const ALERT_AGAIN_AFTER: SignedDuration = SignedDuration::from_mins(10);

/// What the health check remembers between checks.
#[derive(Debug, Default)]
pub(super) struct Watch {
    pub next_check_at: Option<Timestamp>,
    /// The next time the calendar's warnings are sent as alerts; `None` until the first check, which sends them.
    pub next_reminder_at: Option<Timestamp>,
    /// The prices' health at the last check.
    prices: Option<PricesHealth>,
    /// The red light's reason at the last check, as rule H2 alerts it (`alert_reason`).
    light: Option<&'static str>,
    /// When each red reason last alerted.
    alerted: HashMap<&'static str, Timestamp>,
}

/// A window that moves with spot.
struct WindowMove {
    spot: crate::brokers::xts::InstrumentRef,
    to: Decimal,
    detail: String,
}

impl Service {
    /// The health check: run after every change and every second while Market Data is set up.
    pub async fn check_health(&mut self) {
        let now = self.now();
        if self.stream_joined {
            self.down_since = None;
        } else if self.down_since.is_none() {
            self.down_since = Some(now);
        }
        self.follow_windows().await;
        self.remind_calendar(now);
        let status = self.status();
        self.log_prices_change(&status.prices, now).await;
        self.alert_red_light(&status, now).await;
        self.health.next_check_at = if self.is_set_up() { now.checked_add(CHECK_EVERY).ok() } else { None };
    }

    /// Today's list, while one is in use.
    pub fn todays_list(&self) -> Option<&std::sync::Arc<DayList>> {
        self.list.as_ref().filter(|list| list.trading_day == self.day)
    }

    /// The spots of the picked instruments that stream, in pick order.
    pub fn picked_spots(&self) -> Vec<SpotSource> {
        let Some(list) = self.todays_list() else { return Vec::new() };
        self.plan
            .picks
            .iter()
            .filter(|pick| !pick.refs.is_empty())
            .filter_map(|pick| list.list.get(&pick.key)?.spot.clone())
            .collect()
    }

    /// The exchange time of a spot's latest update.
    pub fn spot_update(&self, spot: &SpotSource) -> Option<Timestamp> {
        self.prices.get(&spot_ref(spot)).and_then(|touchline| touchline.updated_at)
    }

    /// How fresh the streaming prices are (rules P3, P7 and C6). The picked instruments' spots decide; with nothing
    /// picked, the header's spots are stale only when both are. From 15:30 the spots stand still and the picked options
    /// decide (brief ALG-24 N5).
    pub fn prices_health(&self, moment: &MarketMoment) -> PricesHealth {
        if !self.stream_joined {
            return PricesHealth::NotStreaming;
        }
        if !moment.is_market_open() {
            return PricesHealth::MarketClosed;
        }
        if self.prices.feed(moment.at).clock_lead.is_some_and(|lead| lead > MAX_CLOCK_LEAD) {
            return PricesHealth::ClockBehind;
        }
        if !moment.is_spot_open() {
            return self.options_health(moment);
        }
        let picked = self.picked_spots();
        if picked.is_empty() {
            let header: Vec<(&SpotSource, Option<Timestamp>)> =
                self.header_spots.iter().map(|spot| (spot, self.spot_update(spot))).collect();
            return judge_spots(moment, &header, Judge::StaleWhenEvery);
        }
        let updates: Vec<(&SpotSource, Option<Timestamp>)> =
            picked.iter().map(|spot| (spot, self.spot_update(spot))).collect();
        let newest = updates.iter().filter_map(|(_, at)| *at).max();
        if market_seems_closed(moment, newest) {
            return PricesHealth::NotMoving;
        }
        judge_spots(moment, &updates, Judge::StaleWhenAny)
    }

    /// The prices from 15:30, while only options trade: stale once no option of a picked instrument has been updated
    /// for more than 60 s, any one instrument as with the spots (rule P3). A run's held contracts belong to a picked
    /// instrument.
    fn options_health(&self, moment: &MarketMoment) -> PricesHealth {
        for pick in &self.plan.picks {
            let updates = pick.refs.iter().skip(1).filter_map(|option| self.prices.get(option)?.updated_at);
            if let Some(newest) = updates.max()
                && moment.at.duration_since(newest) > SPOT_MAX_AGE
            {
                let open = ist_timestamp(moment.date, MARKET_OPEN);
                let name = format!("{} option prices", pick.key.name);
                return PricesHealth::Stale { name, since: Some(newest).filter(|at| *at >= open) };
            }
        }
        PricesHealth::SpotEnded
    }

    /// Rule P4: a picked instrument's window follows spot once the strike choice's window around today's ATM reaches a
    /// strike that does not stream (see [`window_needs_move`]).
    async fn follow_windows(&mut self) {
        if self.session.is_none() || !self.stream_joined {
            return;
        }
        let Some(list) = self.todays_list().cloned() else { return };
        let calendar = &self.deps.calendar.trading;
        let mut moves: Vec<WindowMove> = Vec::new();
        for pick in self.plan.picks.iter().filter(|pick| pick.readiness.is_ready()) {
            let Some(instrument) = list.list.get(&pick.key) else { continue };
            let Some(spot) = instrument.spot.as_ref().map(spot_ref) else { continue };
            let (Some(placed_at), Some(now)) =
                (self.anchors.get(&spot).copied(), self.prices.get(&spot).map(|touchline| touchline.last_price))
            else {
                continue;
            };
            let expiries = instrument.todays_expiries(self.day, calendar);
            let windows: Vec<Vec<Decimal>> = expiries
                .streamed()
                .iter()
                .filter_map(|expiry| instrument.expiries.get(expiry))
                .map(domain::instruments::ExpirySeries::listed_strikes)
                .collect();
            let needs_move =
                windows.iter().any(|strikes| window_needs_move(strikes, placed_at, now, PLAN_STRIKE_WINDOW_PERCENT));
            if !needs_move {
                continue;
            }
            let main = expiries
                .new_trades
                .and_then(|choice| instrument.expiries.get(&choice.expiry))
                .map(domain::instruments::ExpirySeries::listed_strikes)
                .or_else(|| windows.first().cloned())
                .unwrap_or_default();
            moves.push(WindowMove { spot, to: now, detail: moved_detail(&pick.key.name, &main, placed_at, now) });
        }
        if moves.is_empty() {
            return;
        }
        let trace_id = Uuid::new_v4();
        for window in &moves {
            self.anchors.insert(window.spot, window.to);
        }
        self.sync(trace_id).await;
        for window in moves {
            tracing::info!(event = "market_data.window_moved", trace_id = %trace_id.simple(), detail = %window.detail, "A picked instrument's window followed spot");
            self.log("market_data.window_moved", &window.detail, trace_id).await;
        }
    }

    /// The calendar's warnings (rule C5) as alerts: at start-up and at 08:25 IST on every weekday.
    fn remind_calendar(&mut self, now: Timestamp) {
        if self.health.next_reminder_at.is_some_and(|at| at > now) {
            return;
        }
        let today = self.deps.calendar.trading.moment(now).date;
        for warning in self.deps.calendar.warnings(today) {
            let (level, title, text) = calendar_alert(warning, today);
            tracing::info!(event = "market_data.alert", reason = warning.event(), "{title}");
            self.alert(level, title, text);
        }
        self.health.next_reminder_at = Some(next_weekday_reminder(now));
    }

    /// Writes the changes of the prices' health to the connection log.
    async fn log_prices_change(&mut self, prices: &PricesHealth, now: Timestamp) {
        let Some(previous) = self.health.prices.replace(prices.clone()) else { return };
        if &previous == prices {
            return;
        }
        let line = match (&previous, prices) {
            (PricesHealth::MarketClosed | PricesHealth::Opening, PricesHealth::Fresh) => {
                Some(("market_data.market_open", "prices fresh".to_owned()))
            }
            (
                PricesHealth::Stale { .. } | PricesHealth::NotMoving | PricesHealth::ClockBehind,
                PricesHealth::Fresh | PricesHealth::SpotEnded,
            ) => Some(("market_data.prices_fresh", "prices fresh again".to_owned())),
            (PricesHealth::Fresh | PricesHealth::Opening, PricesHealth::SpotEnded) => {
                Some(("market_data.spot_ended", "spot ended at 15:30 IST; options trade until 15:45 IST".to_owned()))
            }
            (PricesHealth::Stale { .. }, PricesHealth::Stale { .. }) => None,
            (_, PricesHealth::Stale { name, since }) => {
                Some(("market_data.prices_stale", words::stale_detail(name, *since)))
            }
            (_, PricesHealth::NotMoving) => Some((
                "market_data.prices_not_moving",
                "no picked instrument's spot has moved since 09:15 IST; is the market closed today?".to_owned(),
            )),
            (_, PricesHealth::ClockBehind) => {
                let lead = self.prices.feed(now).clock_lead.unwrap_or(MAX_CLOCK_LEAD);
                Some((
                    "market_data.clock_behind",
                    format!("price times run {} s ahead of the PC clock", lead.as_secs()),
                ))
            }
            (
                PricesHealth::Fresh
                | PricesHealth::Opening
                | PricesHealth::SpotEnded
                | PricesHealth::Stale { .. }
                | PricesHealth::NotMoving
                | PricesHealth::ClockBehind,
                PricesHealth::MarketClosed,
            ) => Some(("market_data.market_closed", self.closed_detail(now))),
            _ => None,
        };
        let Some((event, detail)) = line else { return };
        let trace_id = Uuid::new_v4();
        if matches!(event, "market_data.prices_stale" | "market_data.prices_not_moving" | "market_data.clock_behind") {
            tracing::warn!(event, trace_id = %trace_id.simple(), detail = %detail, "The prices' health changed");
        } else {
            tracing::info!(event, trace_id = %trace_id.simple(), detail = %detail, "The prices' health changed");
        }
        self.log(event, &detail, trace_id).await;
    }

    /// "next open Tue 15 Dec, 09:15 IST; next login 08:25".
    fn closed_detail(&self, now: Timestamp) -> String {
        let calendar = &self.deps.calendar.trading;
        let next_open = words::ist_day_time(calendar.next_open(now));
        if self.is_set_up() {
            let login = next_morning_login(now, calendar);
            format!("next open {next_open}; next login {}", words::ist_hour_minute(login))
        } else {
            format!("next open {next_open}")
        }
    }

    /// Rule H2: a red light alerts, once per reason in 10 minutes. The reasons that alert on their own (login refused,
    /// another program using the key), the calendar's reminder (today unknown) and your own Disconnect do not.
    async fn alert_red_light(&mut self, status: &MarketDataStatus, now: Timestamp) {
        let reason = alert_reason(status);
        let previous = std::mem::replace(&mut self.health.light, reason);
        let Some(code) = reason.filter(|code| previous != Some(*code)) else {
            return;
        };
        if code == "no_list" {
            self.log(
                "instrument_list.missing",
                "no list for today by 09:15 IST; tried again every 2 minutes",
                Uuid::new_v4(),
            )
            .await;
        }
        let alerted_lately =
            self.health.alerted.get(code).is_some_and(|at| now.duration_since(*at) < ALERT_AGAIN_AFTER);
        if alerted_lately {
            return;
        }
        let clock_lead = self.prices.feed(now).clock_lead.map(|lead| lead.as_secs());
        if let Some((title, text)) = words::red_alert(&status.light, &status.connection, &status.list, clock_lead) {
            self.health.alerted.insert(code, now);
            tracing::warn!(event = "market_data.alert", reason = code, "{title}");
            self.alert(AlertLevel::Error, title, text);
        }
    }
}

/// The red light's reason as rule H2 alerts it; none while the light is not red. Started after 09:15, the app has no
/// list until its first download ends, so the light is red for those seconds; that alerts only once a try has failed.
fn alert_reason(status: &MarketDataStatus) -> Option<&'static str> {
    let first_list_try = matches!(status.list, ListView::Waiting { .. } | ListView::Downloading { tries: 0 | 1, .. });
    let red = status.light.level == LightLevel::Error && !(status.light.code == "no_list" && first_list_try);
    red.then_some(status.light.code)
}

/// How a group of spots is judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Judge {
    /// The picked instruments' spots: any stale one makes prices stale (rule P3).
    StaleWhenAny,
    /// The header's spots, with nothing picked: stale only when every one is.
    StaleWhenEvery,
}

fn judge_spots(moment: &MarketMoment, spots: &[(&SpotSource, Option<Timestamp>)], judge: Judge) -> PricesHealth {
    let open = ist_timestamp(moment.date, MARKET_OPEN);
    let judged: Vec<(&SpotSource, Option<Timestamp>, SpotFreshness)> =
        spots.iter().map(|(spot, at)| (*spot, *at, spot_freshness(moment, *at))).collect();
    if judged.iter().any(|(_, _, freshness)| *freshness == SpotFreshness::AheadOfClock) {
        return PricesHealth::ClockBehind;
    }
    let stale: Vec<&(&SpotSource, Option<Timestamp>, SpotFreshness)> =
        judged.iter().filter(|(_, _, freshness)| *freshness == SpotFreshness::Stale).collect();
    let is_stale = match judge {
        Judge::StaleWhenAny => !stale.is_empty(),
        Judge::StaleWhenEvery => !judged.is_empty() && stale.len() == judged.len(),
    };
    if let Some((spot, at, _)) = stale.first().filter(|_| is_stale) {
        return PricesHealth::Stale { name: spot.name.clone(), since: at.filter(|at| *at >= open) };
    }
    let fresh = judged.iter().filter(|(_, _, freshness)| *freshness == SpotFreshness::Fresh).count();
    let opening = judged.iter().any(|(_, _, freshness)| *freshness == SpotFreshness::Opening);
    match judge {
        Judge::StaleWhenAny if opening => PricesHealth::Opening,
        Judge::StaleWhenEvery if opening && fresh == 0 => PricesHealth::Opening,
        _ => PricesHealth::Fresh,
    }
}

/// "NIFTY: ATM 24200 to 24250: strike 25300 added, 23150 removed".
fn moved_detail(name: &str, strikes: &[Decimal], from: Decimal, to: Decimal) -> String {
    let before = stream_strikes(strikes, from, PLAN_STRIKE_WINDOW_PERCENT);
    let after = stream_strikes(strikes, to, PLAN_STRIKE_WINDOW_PERCENT);
    let added: Vec<Decimal> = after.iter().filter(|strike| before.binary_search(strike).is_err()).copied().collect();
    let removed: Vec<Decimal> = before.iter().filter(|strike| after.binary_search(strike).is_err()).copied().collect();
    let atm = |spot: Decimal| {
        atm_strike(spot, strikes.iter().copied()).map_or_else(|| "none".to_owned(), |atm| atm.normalize().to_string())
    };
    let mut changes = Vec::new();
    if !added.is_empty() {
        changes.push(format!("{} added", strike_range(&added, true)));
    }
    if !removed.is_empty() {
        changes.push(format!("{} removed", strike_range(&removed, changes.is_empty())));
    }
    let changes = if changes.is_empty() { "the same strikes".to_owned() } else { changes.join(", ") };
    format!("{name}: ATM {} to {}: {changes}", atm(from), atm(to))
}

/// "strike 25300", "strikes 25300 to 25400"; without the word after the first part of a sentence ("23150").
fn strike_range(strikes: &[Decimal], with_word: bool) -> String {
    let text = |strike: &Decimal| strike.normalize().to_string();
    match strikes {
        [] => String::new(),
        [one] if with_word => format!("strike {}", text(one)),
        [one] => text(one),
        [first, .., last] if with_word => format!("strikes {} to {}", text(first), text(last)),
        [first, .., last] => format!("{} to {}", text(first), text(last)),
    }
}

/// The alert for a calendar warning (rule C5).
fn calendar_alert(warning: CalendarWarning, today: Date) -> (AlertLevel, String, String) {
    match warning {
        CalendarWarning::YearMissing { year } if year == today.year() => (
            AlertLevel::Error,
            format!("{year} holiday file missing"),
            format!(
                "No holiday file covers {year}, so its weekdays open nothing new until the file is added. It is \
                 built from the exchanges' holiday circulars, and you approve it first."
            ),
        ),
        CalendarWarning::YearMissing { year } => {
            let new_year = Date::new(year, 1, 1).map_or_else(|_| year.to_string(), words::day_date);
            (
                AlertLevel::Warning,
                format!("{year} holiday file missing"),
                format!(
                    "The {year} holiday file is missing: it is needed before {new_year}. It is built from the \
                     exchanges' holiday circulars, and you approve it first. Until it is added, the weekdays of {year} \
                     open nothing new."
                ),
            )
        }
        CalendarWarning::DayUnknown { date } => (
            AlertLevel::Error,
            "Today is not covered by a holiday file".to_owned(),
            format!(
                "No holiday file covers {}, so the app cannot tell whether the market is open: nothing new opens \
                 today. The year's file is added once you approve it.",
                words::day_date(date)
            ),
        ),
    }
}

/// The next 08:25 IST on a weekday after `now`.
fn next_weekday_reminder(now: Timestamp) -> Timestamp {
    let today = now.to_zoned_datetime(domain::market_time::market_time_zone()).date();
    let mut day = today;
    for _ in 0..8 {
        let at = ist_timestamp(day, MORNING_LOGIN);
        if at > now && !matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday) {
            return at;
        }
        day = day.tomorrow().unwrap_or(day);
    }
    ist_timestamp(day, MORNING_LOGIN)
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Time, date};
    use rust_decimal_macros::dec;

    use super::*;
    use domain::instruments::Exchange;
    use domain::market_time::TradingCalendar;

    fn nifty_50() -> SpotSource {
        SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() }
    }

    fn sensex() -> SpotSource {
        SpotSource { exchange: Exchange::Bse, instrument_id: 26065, name: "SENSEX".to_owned() }
    }

    fn at(time: &str) -> Timestamp {
        let local: Time = time.parse().unwrap();
        ist_timestamp(date(2026, 12, 14), local)
    }

    fn moment(time: &str) -> MarketMoment {
        TradingCalendar::default().moment(at(time))
    }

    #[test]
    fn p3_any_stale_picked_spot_makes_prices_stale_but_the_header_spots_only_when_both_are() {
        let (nifty, sensex) = (nifty_50(), sensex());
        let spots = [(&nifty, Some(at("10:41:07"))), (&sensex, Some(at("10:42:00")))];
        let now = moment("10:42:10");
        assert_eq!(
            judge_spots(&now, &spots, Judge::StaleWhenAny),
            PricesHealth::Stale { name: "NIFTY 50".to_owned(), since: Some(at("10:41:07")) }
        );
        assert_eq!(judge_spots(&now, &spots, Judge::StaleWhenEvery), PricesHealth::Fresh);
        let both_old = [(&nifty, Some(at("10:41:07"))), (&sensex, Some(at("10:41:05")))];
        assert!(matches!(judge_spots(&now, &both_old, Judge::StaleWhenEvery), PricesHealth::Stale { .. }));
    }

    #[test]
    fn p3_an_update_before_the_open_waits_for_the_first_minute_and_then_is_stale_since_the_open() {
        let nifty = nifty_50();
        let spots = [(&nifty, Some(at("09:08:00")))];
        assert_eq!(judge_spots(&moment("09:15:30"), &spots, Judge::StaleWhenAny), PricesHealth::Opening);
        assert_eq!(
            judge_spots(&moment("09:16:01"), &spots, Judge::StaleWhenAny),
            PricesHealth::Stale { name: "NIFTY 50".to_owned(), since: None }
        );
        assert_eq!(words::stale_detail("NIFTY 50", None), "NIFTY 50 not updated since the open");
    }

    #[test]
    fn p7_a_spot_time_more_than_5_seconds_ahead_of_the_clock_means_check_the_pc_clock() {
        let nifty = nifty_50();
        let spots = [(&nifty, Some(at("10:00:07")))];
        assert_eq!(judge_spots(&moment("10:00:01"), &spots, Judge::StaleWhenAny), PricesHealth::ClockBehind);
    }

    #[test]
    fn p4_the_log_says_how_the_window_moved() {
        let strikes: Vec<Decimal> = (0..=60).map(|n| dec!(23000) + Decimal::from(n * 50)).collect();
        assert_eq!(
            moved_detail("NIFTY", &strikes, dec!(24238.65), dec!(24390)),
            "NIFTY: ATM 24250 to 24400: strikes 25350 to 25450 added, 23200 to 23300 removed"
        );
        assert_eq!(strike_range(&[dec!(25300)], true), "strike 25300");
        assert_eq!(strike_range(&[dec!(23150)], false), "23150");
    }

    #[test]
    fn c5_calendar_reminders_come_at_0825_on_weekdays() {
        let friday_evening = ist_timestamp(date(2026, 12, 18), Time::constant(18, 0, 0, 0));
        assert_eq!(next_weekday_reminder(friday_evening), ist_timestamp(date(2026, 12, 21), MORNING_LOGIN));
        let monday_early = ist_timestamp(date(2026, 12, 21), Time::constant(7, 0, 0, 0));
        assert_eq!(next_weekday_reminder(monday_early), ist_timestamp(date(2026, 12, 21), MORNING_LOGIN));
        let (level, title, text) = calendar_alert(CalendarWarning::YearMissing { year: 2027 }, date(2026, 12, 15));
        assert_eq!((level, title.as_str()), (AlertLevel::Warning, "2027 holiday file missing"));
        assert!(text.contains("needed before Fri 1 Jan 2027"), "{text}");
    }
}
