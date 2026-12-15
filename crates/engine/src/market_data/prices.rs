//! The latest price of every streamed instrument, in memory only (rule P8). Updates come from the stream and from
//! quotes; for each instrument the newest exchange time wins, and older or repeated updates are dropped and counted
//! (rule P6).

use std::collections::HashMap;
use std::sync::Mutex;

use jiff::Timestamp;

use crate::brokers::xts::InstrumentRef;
use crate::brokers::xts::quotes::Touchline;

/// The price book. Shared between the stream's task (writer) and the screens (readers); the lock is held only to
/// copy one entry in or out.
#[derive(Debug, Default)]
pub struct PriceBook {
    inner: Mutex<Book>,
}

#[derive(Debug, Default)]
struct Book {
    latest: HashMap<InstrumentRef, Touchline>,
    dropped: u64,
    newest_update: Option<Timestamp>,
}

impl PriceBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes an update unless the book already holds a newer or equal one for the instrument. True when taken.
    pub fn update(&self, touchline: Touchline) -> bool {
        let mut book = self.lock();
        let is_newer = match book.latest.get(&touchline.instrument) {
            Some(held) => is_newer(&touchline, held),
            None => true,
        };
        if !is_newer {
            book.dropped += 1;
            return false;
        }
        if let Some(at) = touchline.updated_at {
            book.newest_update = Some(book.newest_update.map_or(at, |newest| newest.max(at)));
        }
        book.latest.insert(touchline.instrument, touchline);
        true
    }

    pub fn get(&self, instrument: &InstrumentRef) -> Option<Touchline> {
        self.lock().latest.get(instrument).cloned()
    }

    /// Updates dropped as older or repeated (rule P6).
    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }

    /// The newest exchange time of any update.
    pub fn newest_update(&self) -> Option<Timestamp> {
        self.lock().newest_update
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Book> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// An update with an exchange time is newer when its time is later; one without a time never replaces one with a
/// time, and replaces one without when its price differs (the only way to tell it is new).
fn is_newer(update: &Touchline, held: &Touchline) -> bool {
    match (update.updated_at, held.updated_at) {
        (Some(new), Some(old)) => new > old,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => update.last_price != held.last_price,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;
    use crate::brokers::xts::Segment;

    const NIFTY: InstrumentRef = InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 };

    fn tick(price: i64, at: Option<&str>) -> Touchline {
        Touchline {
            instrument: NIFTY,
            last_price: Decimal::from(price),
            last_traded_at: None,
            updated_at: at.map(|at| at.parse().unwrap()),
            close: None,
        }
    }

    #[test]
    fn p6_the_newest_exchange_time_wins_and_older_or_repeated_updates_are_counted() {
        let book = PriceBook::new();
        assert!(book.update(tick(24_238, Some("2026-12-14T05:30:01Z"))));
        assert!(!book.update(tick(24_100, Some("2026-12-14T05:30:00Z"))), "older");
        assert!(!book.update(tick(24_238, Some("2026-12-14T05:30:01Z"))), "repeated");
        assert!(book.update(tick(24_240, Some("2026-12-14T05:30:02Z"))));
        assert_eq!(book.get(&NIFTY).unwrap().last_price, Decimal::from(24_240));
        assert_eq!(book.dropped(), 2);
        assert_eq!(book.newest_update(), Some("2026-12-14T05:30:02Z".parse().unwrap()));
    }

    #[test]
    fn p6_an_update_without_a_time_never_replaces_one_with_a_time() {
        let book = PriceBook::new();
        book.update(tick(1, Some("2026-12-14T05:30:01Z")));
        assert!(!book.update(tick(2, None)));
        let untimed = PriceBook::new();
        assert!(untimed.update(tick(1, None)));
        assert!(!untimed.update(tick(1, None)));
        assert!(untimed.update(tick(2, None)));
    }
}
