//! The latest price of every streamed instrument, in memory only (rule P8). Updates come from the stream and from
//! quotes; for each instrument the newest exchange time wins, a stream update of the held second is taken unless it
//! repeats the held one, and older or repeated updates are dropped and counted (rule P6, decision 0043). The stream's
//! own updates are also counted per second, for the Market Data screen and Check now (rule H3): when the last one
//! arrived, how many arrived in the last minute, and how far their exchange times run ahead of the PC clock (rule P7).

use std::collections::HashMap;
use std::sync::Mutex;

use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;

use crate::brokers::xts::InstrumentRef;
use crate::brokers::xts::quotes::Touchline;

/// "Updates in the last minute" counts this many seconds.
const COUNTED_SECONDS: usize = 60;
/// The PC clock check looks at the updates of the last 10 s: the freshest of them is the one closest to real time.
const CLOCK_SECONDS: i64 = 10;

/// The price book. Shared between the stream's task (writer) and the screens (readers); the lock is held only to
/// copy one entry in or out.
#[derive(Debug)]
pub struct PriceBook {
    inner: Mutex<Book>,
    /// Counts the updates taken, so a strategy run waiting for a price (brief ALG-8 C4 and C7) wakes at each one
    /// instead of polling.
    taken: watch::Sender<u64>,
}

impl Default for PriceBook {
    fn default() -> Self {
        Self { inner: Mutex::default(), taken: watch::Sender::new(0) }
    }
}

#[derive(Debug, Default)]
struct Book {
    latest: HashMap<InstrumentRef, Touchline>,
    dropped: u64,
    newest_update: Option<Timestamp>,
    feed: Feed,
}

/// The stream's updates, by the second they arrived in.
#[derive(Debug)]
struct Feed {
    last_received_at: Option<Timestamp>,
    /// For each slot, the Unix second it counts and what arrived in it.
    seconds: [Second; COUNTED_SECONDS],
}

#[derive(Debug, Clone, Copy, Default)]
struct Second {
    unix: i64,
    updates: u32,
    /// The largest (exchange time - arrival time) of the second's updates.
    lead: Option<SignedDuration>,
}

impl Default for Feed {
    fn default() -> Self {
        Self { last_received_at: None, seconds: [Second { unix: i64::MIN, ..Second::default() }; COUNTED_SECONDS] }
    }
}

/// What the stream delivered lately (Stream card, Check now).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedStats {
    /// When the last stream update arrived, on the PC clock.
    pub last_tick_at: Option<Timestamp>,
    /// Stream updates that arrived in the last 60 s, repeated and older ones included.
    pub updates_last_minute: u32,
    /// How far the freshest exchange time of the last 10 s ran ahead of its arrival (negative: behind). XTS gives
    /// whole seconds, so a PC clock in step reads between about -1 s and 0. `None` without updates in the last 10 s.
    pub clock_lead: Option<SignedDuration>,
}

impl PriceBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// An update from an answer to a call (a quote, a subscription answer): taken unless the book already holds a
    /// newer or equal one for the instrument. True when taken.
    pub fn update(&self, touchline: Touchline) -> bool {
        let taken = self.lock().take(touchline, Source::Answer);
        self.note(taken);
        taken
    }

    /// An update from the price stream that arrived at `received_at`: counted for the feed figures, then taken unless
    /// the book holds a newer one or this one repeats it (rule P6). True when taken.
    pub fn record_tick(&self, touchline: Touchline, received_at: Timestamp) -> bool {
        let mut book = self.lock();
        let lead = touchline.updated_at.map(|at| at.duration_since(received_at));
        book.feed.count(received_at, lead);
        let taken = book.take(touchline, Source::Stream);
        drop(book);
        self.note(taken);
        taken
    }

    /// Changes each time an update is taken: a waiter calls `changed()` on it and then reads the prices it needs.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.taken.subscribe()
    }

    fn note(&self, taken: bool) {
        if taken {
            self.taken.send_modify(|count| *count = count.wrapping_add(1));
        }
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

    /// The stream's figures at `now`.
    pub fn feed(&self, now: Timestamp) -> FeedStats {
        self.lock().feed.stats(now)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Book> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Where an update came from (rule P6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The price stream: one connection, its updates in the order XTS sends them.
    Stream,
    /// An answer to a call, which may have been read before what the stream has already delivered.
    Answer,
}

impl Book {
    fn take(&mut self, touchline: Touchline, source: Source) -> bool {
        let is_newer = match self.latest.get(&touchline.instrument) {
            Some(held) => is_newer(&touchline, held, source),
            None => true,
        };
        if !is_newer {
            self.dropped += 1;
            return false;
        }
        if let Some(at) = touchline.updated_at {
            self.newest_update = Some(self.newest_update.map_or(at, |newest| newest.max(at)));
        }
        self.latest.insert(touchline.instrument, touchline);
        true
    }
}

impl Feed {
    fn count(&mut self, received_at: Timestamp, lead: Option<SignedDuration>) {
        self.last_received_at = Some(self.last_received_at.map_or(received_at, |last| last.max(received_at)));
        let unix = received_at.as_second();
        let slot = &mut self.seconds[slot_of(unix)];
        if slot.unix != unix {
            *slot = Second { unix, updates: 0, lead: None };
        }
        slot.updates = slot.updates.saturating_add(1);
        slot.lead = match (slot.lead, lead) {
            (Some(held), Some(new)) => Some(held.max(new)),
            (held, new) => held.or(new),
        };
    }

    fn stats(&self, now: Timestamp) -> FeedStats {
        let now_unix = now.as_second();
        let within =
            |seconds: i64| move |slot: &&Second| slot.unix <= now_unix && now_unix.saturating_sub(slot.unix) < seconds;
        let counted = i64::try_from(COUNTED_SECONDS).unwrap_or(i64::MAX);
        FeedStats {
            last_tick_at: self.last_received_at,
            updates_last_minute: self.seconds.iter().filter(within(counted)).map(|slot| slot.updates).sum(),
            clock_lead: self.seconds.iter().filter(within(CLOCK_SECONDS)).filter_map(|slot| slot.lead).max(),
        }
    }
}

fn slot_of(unix: i64) -> usize {
    let slots = i64::try_from(COUNTED_SECONDS).unwrap_or(1);
    usize::try_from(unix.rem_euclid(slots)).unwrap_or(0)
}

/// Rule P6. An update with an exchange time is newer when its time is later. XTS times are whole seconds and a busy
/// contract changes several times within one (the owner's probe of 2026-12-22: about 39 NIFTY 50 updates a second), so
/// a stream update of the held second is newer too, unless it repeats the held one exactly: the stream delivers in
/// order. An answer to a call needs a later second, as it may have been read before the stream's update. One without a
/// time never replaces one with a time, and replaces one without when its price differs (the only way to tell it is
/// new).
fn is_newer(update: &Touchline, held: &Touchline, source: Source) -> bool {
    match (update.updated_at, held.updated_at) {
        (Some(new), Some(old)) => new > old || (new == old && source == Source::Stream && update != held),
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
    const SENSEX: InstrumentRef = InstrumentRef { segment: Segment::BseCash, instrument_id: 26065 };

    fn tick(price: i64, at: Option<&str>) -> Touchline {
        Touchline {
            instrument: NIFTY,
            last_price: Decimal::from(price),
            last_traded_at: None,
            updated_at: at.map(|at| at.parse().unwrap()),
            close: None,
            bid: None,
            ask: None,
        }
    }

    fn time(text: &str) -> Timestamp {
        text.parse().unwrap()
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

    #[test]
    fn p6_a_stream_update_of_the_held_second_is_taken_unless_it_repeats_the_held_one() {
        // NIFTY 50 at 09:56:53 IST: XTS gives whole seconds and sent about 39 updates a second (probe, 2026-12-22).
        let book = PriceBook::new();
        let arrived = time("2026-12-22T04:26:53.400Z");
        assert!(book.record_tick(tick(25_444, Some("2026-12-22T04:26:53Z")), arrived));
        assert!(book.record_tick(tick(25_446, Some("2026-12-22T04:26:53Z")), arrived), "a later price, same second");
        assert_eq!(book.get(&NIFTY).unwrap().last_price, Decimal::from(25_446));
        let mut bid_moved = tick(25_446, Some("2026-12-22T04:26:53Z"));
        bid_moved.bid = Some(Decimal::from(25_445));
        assert!(book.record_tick(bid_moved, arrived), "only the best bid changed");
        assert_eq!(book.get(&NIFTY).unwrap().bid, Some(Decimal::from(25_445)));
        let mut repeat = tick(25_446, Some("2026-12-22T04:26:53Z"));
        repeat.bid = Some(Decimal::from(25_445));
        assert!(!book.record_tick(repeat, arrived), "an exact repeat");
        assert!(!book.record_tick(tick(25_440, Some("2026-12-22T04:26:52Z")), arrived), "an older second");
        assert_eq!(book.get(&NIFTY).unwrap().last_price, Decimal::from(25_446));
        assert_eq!(book.dropped(), 2);
    }

    #[test]
    fn p6_an_answer_of_the_held_second_does_not_replace_the_streams_price() {
        // A quote may have been read before the stream's update of the same second, so it needs a later second.
        let book = PriceBook::new();
        let arrived = time("2026-12-22T04:26:53.400Z");
        book.record_tick(tick(25_446, Some("2026-12-22T04:26:53Z")), arrived);
        assert!(!book.update(tick(25_444, Some("2026-12-22T04:26:53Z"))));
        assert_eq!(book.get(&NIFTY).unwrap().last_price, Decimal::from(25_446));
        assert!(book.update(tick(25_450, Some("2026-12-22T04:26:54Z"))), "a later second");
        assert!(book.record_tick(tick(25_451, Some("2026-12-22T04:26:54Z")), arrived), "the stream after an answer");
        assert_eq!(book.get(&NIFTY).unwrap().last_price, Decimal::from(25_451));
    }

    #[test]
    fn h3_the_feed_counts_the_stream_updates_of_the_last_minute_dropped_ones_included() {
        let book = PriceBook::new();
        let start = time("2026-12-14T05:54:00.200Z");
        for second in 0..90 {
            let at = start + SignedDuration::from_secs(second);
            book.record_tick(tick(24_000 + second, Some(&at.to_string())), at);
            book.record_tick(tick(24_000 + second, Some(&at.to_string())), at);
        }
        let now = start + SignedDuration::from_secs(89);
        let stats = book.feed(now);
        assert_eq!(stats.updates_last_minute, 120, "two a second, the repeated ones counted too");
        assert_eq!(stats.last_tick_at, Some(now));
        assert_eq!(book.feed(now + SignedDuration::from_secs(120)).updates_last_minute, 0, "two minutes of silence");
        book.update(tick(1, Some("2026-12-14T05:56:00Z")));
        assert_eq!(book.feed(now).updates_last_minute, 120, "quotes are not stream updates");
    }

    #[test]
    fn p7_the_clock_lead_is_the_freshest_exchange_time_of_the_last_10_seconds_against_the_pc_clock() {
        let book = PriceBook::new();
        let arrived = time("2026-12-14T05:54:31.482Z");
        // XTS times are whole seconds: an update of 11:24:31 IST arriving at 11:24:31.482 leads by -0.482 s.
        book.record_tick(tick(1, Some("2026-12-14T05:54:31Z")), arrived);
        let mut sensex = tick(2, Some("2026-12-14T05:54:29Z"));
        sensex.instrument = SENSEX;
        book.record_tick(sensex, arrived);
        assert_eq!(book.feed(arrived).clock_lead, Some(SignedDuration::from_millis(-482)));
        let later = arrived + SignedDuration::from_secs(10);
        assert_eq!(book.feed(later).clock_lead, None, "nothing in the last 10 s");
        let ahead = time("2026-12-14T05:54:40Z");
        let mut early = tick(3, Some("2026-12-14T05:54:47Z"));
        early.instrument = SENSEX;
        book.record_tick(early, ahead);
        assert_eq!(book.feed(ahead).clock_lead, Some(SignedDuration::from_secs(7)), "the PC clock is 7 s behind");
    }
}
