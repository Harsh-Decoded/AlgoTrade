//! The clock and the market time zone. Code that needs the time takes a [`Clock`] so tests can fix it (standard
//! 5.15, 13.4); durations use `std::time::Instant` instead.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;

/// The exchange time zone lives with the trading rules (one source of truth, standard 4.3).
pub use domain::market_time::market_time_zone;

/// The longest the system clock sleeps before looking at the time again, so a PC clock set forward or back (or a
/// computer waking from sleep) is noticed within a minute.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// A wait for a moment of the clock.
pub type Sleep<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// Gives the current time, and waits for a time (timers such as the 08:25 login).
pub trait Clock: Send + Sync + Debug + 'static {
    fn now(&self) -> Timestamp;

    /// Ends at `at` or a little after it; at once when `at` has passed.
    fn sleep_until(&self, at: Timestamp) -> Sleep<'_>;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn sleep_until(&self, at: Timestamp) -> Sleep<'_> {
        Box::pin(async move {
            loop {
                let left = at.duration_since(Timestamp::now());
                if left <= SignedDuration::ZERO {
                    return;
                }
                let left = Duration::try_from(left).unwrap_or(LONGEST_SLEEP);
                tokio::time::sleep(left.min(LONGEST_SLEEP)).await;
            }
        })
    }
}

/// A clock that moves only when told: for tests of timers (addendum G.5: 08:25, 08:30, 09:15).
#[derive(Debug)]
pub struct ManualClock {
    now: Mutex<Timestamp>,
    moved: watch::Sender<Timestamp>,
}

impl ManualClock {
    pub fn new(at: Timestamp) -> Self {
        Self { now: Mutex::new(at), moved: watch::Sender::new(at) }
    }

    /// Sets the time; waits that have come due end.
    pub fn set(&self, at: Timestamp) {
        *self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = at;
        self.moved.send_replace(at);
    }

    pub fn advance(&self, by: SignedDuration) {
        let next = self.now().checked_add(by).expect("the test clock stays within the supported range");
        self.set(next);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        *self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn sleep_until(&self, at: Timestamp) -> Sleep<'_> {
        let mut moved = self.moved.subscribe();
        Box::pin(async move {
            // The clock is never dropped while a test runs, so the wait ends only when the time comes.
            let _ = moved.wait_for(|now| *now >= at).await;
        })
    }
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

    #[tokio::test]
    async fn a_manual_clock_wait_ends_when_the_time_is_set_past_it() {
        let start: Timestamp = "2026-12-14T02:50:00Z".parse().unwrap();
        let clock = std::sync::Arc::new(ManualClock::new(start));
        let waiting = {
            let clock = std::sync::Arc::clone(&clock);
            tokio::spawn(async move { clock.sleep_until("2026-12-14T02:55:00Z".parse().unwrap()).await })
        };
        clock.advance(SignedDuration::from_mins(4));
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        clock.advance(SignedDuration::from_mins(1));
        tokio::time::timeout(Duration::from_secs(1), waiting).await.unwrap().unwrap();
        clock.sleep_until(start).await;
    }

    #[tokio::test]
    async fn the_system_clock_does_not_wait_for_a_time_that_has_passed() {
        let past: Timestamp = "2020-01-01T00:00:00Z".parse().unwrap();
        tokio::time::timeout(Duration::from_millis(100), SystemClock.sleep_until(past)).await.unwrap();
    }
}
