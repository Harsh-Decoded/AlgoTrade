//! The clock and the market time zone. Code that needs the time takes a [`Clock`] so tests can fix it (standard
//! 5.15, 13.4); durations use `std::time::Instant` instead.

use std::fmt::Debug;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Gives the current time.
pub trait Clock: Send + Sync + Debug + 'static {
    fn now(&self) -> Timestamp;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// The exchange time zone, Asia/Kolkata (addendum C.8). The time zone data is bundled with the app, so this never
/// depends on the computer's own copy.
pub fn market_time_zone() -> TimeZone {
    static ZONE: LazyLock<TimeZone> =
        LazyLock::new(|| TimeZone::get("Asia/Kolkata").expect("the bundled time zone data holds Asia/Kolkata"));
    ZONE.clone()
}

/// The start of the market day (midnight IST) that `at` falls in.
pub fn start_of_market_day(at: Timestamp) -> Timestamp {
    let day = at.to_zoned_datetime(market_time_zone()).date();
    day.to_zoned_datetime(market_time_zone()).expect("midnight exists in IST, which has no daylight saving").timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_market_day_starts_at_midnight_ist() {
        let at: Timestamp = "2026-12-14T05:53:00Z".parse().unwrap();
        assert_eq!(start_of_market_day(at), "2026-12-13T18:30:00Z".parse::<Timestamp>().unwrap());
        // 23:59 IST still belongs to the same day; 00:00 IST starts the next one.
        let late: Timestamp = "2026-12-14T18:29:59Z".parse().unwrap();
        assert_eq!(start_of_market_day(late), "2026-12-13T18:30:00Z".parse::<Timestamp>().unwrap());
        let next: Timestamp = "2026-12-14T18:30:00Z".parse().unwrap();
        assert_eq!(start_of_market_day(next), next);
    }
}
