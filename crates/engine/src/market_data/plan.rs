//! Which prices stream (rules P4, P5 and I3; PICK 2, 3 and 6): the header spots, then each picked instrument's spot
//! and option window, in pick order, as far as the subscription limit allows with everyone at their busiest. Pure:
//! the service subscribes what the plan says.

use std::collections::BTreeSet;

use jiff::civil::Date;
use rust_decimal::Decimal;

use domain::instruments::{
    Instrument, InstrumentKey, PickedStream, SpotSource, SubscriptionBudget, SubscriptionNeed, check_instrument,
    stream_strikes, subscription_need,
};
use domain::market_time::TradingCalendar;
use domain::strike::PLAN_STRIKE_WINDOW_PERCENT;

use super::status::Readiness;
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::instruments::daily::DayList;
use crate::instruments::picks::Pick;

/// A spot alone takes one subscription.
const SPOT_ONLY: SubscriptionNeed = SubscriptionNeed { today: 1, normal: 1, normal_strikes: 0, busiest: 1 };

/// What the plan is made from.
#[derive(Clone, Copy)]
pub(super) struct PlanInput<'a> {
    /// Today's list, if one is in use.
    pub list: Option<&'a DayList>,
    pub today: Date,
    pub calendar: &'a TradingCalendar,
    /// Oldest pick first.
    pub picks: &'a [Pick],
    /// NIFTY 50 and SENSEX for the header, once the index list has given their ids.
    pub header_spots: &'a [SpotSource],
    pub spot_price: &'a dyn Fn(&SpotSource) -> Option<Decimal>,
    pub limit: Option<u32>,
    /// The contracts the strategy runs hold or are trading (brief ALG-8 J2): they always stream.
    pub held: &'a BTreeSet<InstrumentRef>,
    /// Strategy runs that are not stopped (PICK 36).
    pub runs: u32,
}

/// Whom a subscription is for, in the order they are sent (rule P5): a strategy run must be able to close what it holds
/// (brief ALG-8 J2), so the held contracts go first, then the header's spots, then the picks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    Held,
    Header,
    Pick(InstrumentKey),
}

impl Group {
    /// As the connection log names it.
    pub fn name(&self) -> &str {
        match self {
            Group::Held => "strategy runs' held contracts",
            Group::Header => "header spots",
            Group::Pick(key) => &key.name,
        }
    }
}

/// What streams.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct StreamPlan {
    pub header: Vec<InstrumentRef>,
    /// The strategy runs' held contracts (brief ALG-8 J2), streamed whatever the windows hold.
    pub held: Vec<InstrumentRef>,
    /// In pick order.
    pub picks: Vec<PickPlan>,
    /// Every picked instrument at its busiest at once, with the header spots (PICK 3).
    pub busiest: u32,
    /// What streams today for the picks that fit.
    pub today: u32,
}

impl StreamPlan {
    /// Everything the plan streams.
    pub fn wanted(&self) -> BTreeSet<InstrumentRef> {
        self.header.iter().chain(&self.held).chain(self.picks.iter().flat_map(|pick| &pick.refs)).copied().collect()
    }

    /// Everything the plan streams, group by group in the order it is sent, picks in pick order. An instrument can be
    /// in more than one group.
    pub fn groups(&self) -> impl Iterator<Item = (Group, &[InstrumentRef])> {
        let first = [(Group::Held, self.held.as_slice()), (Group::Header, self.header.as_slice())];
        first.into_iter().chain(self.picks.iter().map(|pick| (Group::Pick(pick.key.clone()), pick.refs.as_slice())))
    }

    /// What the plan streams for one group; nothing when the group is not in the plan.
    pub fn refs(&self, group: &Group) -> &[InstrumentRef] {
        match group {
            Group::Held => &self.held,
            Group::Header => &self.header,
            Group::Pick(key) => self.pick(key).map_or(&[], |pick| &pick.refs),
        }
    }

    /// Takes a group out of what streams because XTS refuses it: a picked instrument is then not ready, never half a
    /// window (PICK 3).
    pub fn leave_out(&mut self, group: &Group, reason: &str) {
        match group {
            Group::Held => self.held.clear(),
            Group::Header => self.header.clear(),
            Group::Pick(key) => {
                if let Some(pick) = self.picks.iter_mut().find(|pick| &pick.key == key) {
                    pick.refs.clear();
                    pick.readiness =
                        Readiness::NotStreaming { reason: format!("XTS refused its subscriptions: {reason}") };
                }
            }
        }
    }

    /// Each picked instrument's share of the subscriptions, in pick order, for checking a new pick (PICK 3).
    pub fn streams(&self) -> Vec<PickedStream> {
        self.picks.iter().filter_map(|pick| pick.stream.clone()).collect()
    }

    pub fn pick(&self, key: &InstrumentKey) -> Option<&PickPlan> {
        self.picks.iter().find(|pick| &pick.key == key)
    }
}

/// One picked instrument's part of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PickPlan {
    pub key: InstrumentKey,
    /// What streams for it: its spot first, then the calls and puts of its window. Empty when nothing can.
    pub refs: Vec<InstrumentRef>,
    /// What it is once all of `refs` stream.
    pub readiness: Readiness,
    /// Its share of the subscriptions; `None` when nothing of it can stream.
    pub stream: Option<PickedStream>,
}

/// Works out what streams (rule P4) and which picks fit the limit at their busiest (rule P5). When the busiest total
/// has grown past the limit, the instruments picked last stop streaming and are not ready; the others carry on.
pub(super) fn plan(input: &PlanInput<'_>) -> StreamPlan {
    let mut picks: Vec<PickPlan> = input.picks.iter().map(|pick| pick_plan(input, &pick.key)).collect();
    let streams: Vec<PickedStream> = picks.iter().filter_map(|pick| pick.stream.clone()).collect();
    let budget =
        SubscriptionBudget { header_spots: input.header_spots, picked: &streams, limit: input.limit, runs: input.runs };
    let fitting = budget.fitting_picks();
    let mut seen = 0;
    for pick in picks.iter_mut().filter(|pick| pick.stream.is_some()) {
        seen += 1;
        if seen > fitting {
            pick.refs.clear();
            pick.readiness = Readiness::NotStreaming { reason: over_limit(input.limit) };
        }
    }
    let fitting_budget = SubscriptionBudget { picked: &streams[..fitting], ..budget };
    StreamPlan {
        header: input.header_spots.iter().map(spot_ref).collect(),
        held: input.held.iter().copied().collect(),
        picks,
        busiest: budget.busiest_total(),
        today: fitting_budget.today_total(),
    }
}

/// The plan for one picked instrument: nothing without today's list; only its spot while it is not tradable (PICK 6)
/// or its spot price is not known yet; otherwise its spot and window.
fn pick_plan(input: &PlanInput<'_>, key: &InstrumentKey) -> PickPlan {
    let nothing = |readiness| PickPlan { key: key.clone(), refs: Vec::new(), readiness, stream: None };
    let Some(list) = input.list else {
        return nothing(Readiness::Waiting { reason: "today's instrument list is not here yet".to_owned() });
    };
    let Some(instrument) = list.list.get(key) else {
        return nothing(Readiness::NotTradable { reasons: vec!["it is gone from today's instrument list".to_owned()] });
    };
    let problems = check_instrument(instrument, input.today, input.calendar);
    let Some(spot) = instrument.spot.clone() else {
        return nothing(Readiness::NotTradable { reasons: problems.iter().map(ToString::to_string).collect() });
    };
    let spot_only = |readiness| PickPlan {
        key: key.clone(),
        refs: vec![spot_ref(&spot)],
        readiness,
        stream: Some(PickedStream { instrument: key.clone(), spot: spot.clone(), need: SPOT_ONLY }),
    };
    if !problems.is_empty() {
        return spot_only(Readiness::NotTradable { reasons: problems.iter().map(ToString::to_string).collect() });
    }
    let Some(price) = (input.spot_price)(&spot) else {
        return spot_only(Readiness::Waiting { reason: "waiting for its spot price".to_owned() });
    };
    let need = subscription_need(instrument, price, input.today, input.calendar, PLAN_STRIKE_WINDOW_PERCENT);
    let mut refs = vec![spot_ref(&spot)];
    refs.extend(window_refs(instrument, price, input.today, input.calendar));
    PickPlan {
        key: key.clone(),
        refs,
        readiness: Readiness::Ready,
        stream: Some(PickedStream { instrument: key.clone(), spot, need }),
    }
}

/// The calls and puts that stream for `instrument` with spot at `spot` (rule P4): the window of each expiry that
/// streams today. The same strikes [`subscription_need`] counts.
pub(super) fn window_refs(
    instrument: &Instrument,
    spot: Decimal,
    today: Date,
    calendar: &TradingCalendar,
) -> Vec<InstrumentRef> {
    let segment = Segment::fo(instrument.key.exchange);
    let mut refs = Vec::new();
    for expiry in instrument.todays_expiries(today, calendar).streamed() {
        let Some(series) = instrument.expiries.get(&expiry) else { continue };
        let strikes = series.listed_strikes();
        for strike in stream_strikes(&strikes, spot, PLAN_STRIKE_WINDOW_PERCENT) {
            let Some(pair) = series.strikes.get(strike) else { continue };
            refs.extend(
                pair.options().map(|contract| InstrumentRef { segment, instrument_id: contract.instrument_id }),
            );
        }
    }
    refs
}

pub(super) fn spot_ref(spot: &SpotSource) -> InstrumentRef {
    InstrumentRef { segment: Segment::cash(spot.exchange), instrument_id: spot.instrument_id }
}

fn over_limit(limit: Option<u32>) -> String {
    let limit = limit.map_or_else(|| "the limit".to_owned(), |limit| format!("the limit of {limit}"));
    format!(
        "the instruments picked before it take {limit} subscriptions at their busiest. Unpick another instrument, or \
         ask your broker to raise the limit for your Market Data key"
    )
}

/// The words of a refused pick (PICK 3), as the approved Instruments screen shows them.
pub(super) fn refusal(name: &str, need: &SubscriptionNeed, free: u32, limit: u32, others: &[&str]) -> String {
    let why = if need.busiest > need.normal { " (two expiries stream on the day before its expiry)" } else { "" };
    let busiest = need.busiest;
    if others.is_empty() {
        return format!(
            "{name} needs up to {busiest} subscriptions{why}. Only {free} of your {limit} are free. Ask your broker to \
             raise the limit for your Market Data key."
        );
    }
    let their = if others.len() == 1 { "its" } else { "their" };
    format!(
        "{name} needs up to {busiest} subscriptions{why}. With {} at {their} busiest, {free} of your {limit} are free. \
         Unpick another instrument, or ask your broker to raise the limit for your Market Data key.",
        join_names(others)
    )
}

/// "NIFTY", "NIFTY and SENSEX", "NIFTY, SENSEX and BANKEX".
pub(super) fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use domain::instruments::{Exchange, ListInput, ListedOption, OptionContract, UnderlyingKind, build_list};
    use domain::orders::{ContractSize, OptionType};
    use jiff::civil::date;
    use rust_decimal_macros::dec;
    use uuid::Uuid;

    use super::*;

    fn nifty() -> InstrumentKey {
        InstrumentKey::new(Exchange::Nse, "NIFTY")
    }

    fn sensex() -> InstrumentKey {
        InstrumentKey::new(Exchange::Bse, "SENSEX")
    }

    fn nifty_spot() -> SpotSource {
        SpotSource { exchange: Exchange::Nse, instrument_id: 26000, name: "NIFTY 50".to_owned() }
    }

    fn sensex_spot() -> SpotSource {
        SpotSource { exchange: Exchange::Bse, instrument_id: 26065, name: "SENSEX".to_owned() }
    }

    /// Calls and puts from `low` to `high`, `gap` apart, for each expiry.
    fn rows(
        key: &InstrumentKey,
        spot: &SpotSource,
        expiries: &[Date],
        (low, high, gap): (i64, i64, i64),
    ) -> Vec<ListedOption> {
        let mut rows = Vec::new();
        let mut id = u64::from(key.exchange == Exchange::Bse) * 1_000_000;
        for expiry in expiries {
            let mut strike = low;
            while strike <= high {
                for option in [OptionType::Call, OptionType::Put] {
                    id += 1;
                    let contract = OptionContract {
                        instrument_id: id,
                        symbol: format!("{}{expiry}{strike}{}", key.name, option.as_str()),
                        expiry: *expiry,
                        strike: Decimal::from(strike),
                        option,
                        size: ContractSize { lot_size: 65, freeze_quantity: 1801 },
                        tick_size: dec!(0.05),
                    };
                    rows.push(ListedOption {
                        instrument: key.clone(),
                        kind: UnderlyingKind::Index,
                        spot: Some(spot.clone()),
                        contract,
                    });
                }
                strike += gap;
            }
        }
        rows
    }

    /// Mon 14 Dec 2026, the trading day before NIFTY's Tue 15 Dec expiry: NIFTY streams two expiries today.
    fn day_list() -> DayList {
        let mut options = rows(
            &nifty(),
            &nifty_spot(),
            &[date(2026, 12, 15), date(2026, 12, 22), date(2026, 12, 29)],
            (20_000, 28_000, 50),
        );
        options.extend(rows(
            &sensex(),
            &sensex_spot(),
            &[date(2026, 12, 17), date(2026, 12, 24), date(2026, 12, 31)],
            (70_000, 90_000, 100),
        ));
        let list = build_list(date(2026, 12, 14), ListInput { options, ..ListInput::default() }).unwrap();
        DayList {
            trading_day: date(2026, 12, 14),
            download_id: Uuid::nil(),
            downloaded_at: "2026-12-14T03:00:07Z".parse().unwrap(),
            list,
            summaries: Default::default(),
            changes: Vec::new(),
            previous_day: None,
            file_name: "2026-12-14_xts.txt.gz".to_owned(),
            file_bytes: 1,
            contracts: std::sync::OnceLock::new(),
        }
    }

    fn pick(key: InstrumentKey, minute: i64) -> Pick {
        Pick {
            pick_id: Uuid::nil(),
            key,
            picked_at: jiff::Timestamp::from_second(1_765_000_000 + minute * 60).unwrap(),
        }
    }

    fn calendar() -> TradingCalendar {
        TradingCalendar::new([date(2026, 12, 25)])
    }

    fn prices(spot: &SpotSource) -> Option<Decimal> {
        match spot.instrument_id {
            26000 => Some(dec!(24238.65)),
            26065 => Some(dec!(79912.40)),
            _ => None,
        }
    }

    fn input<'a>(
        list: Option<&'a DayList>,
        picks: &'a [Pick],
        calendar: &'a TradingCalendar,
        limit: Option<u32>,
        header: &'a [SpotSource],
    ) -> PlanInput<'a> {
        static NONE_HELD: BTreeSet<InstrumentRef> = BTreeSet::new();
        PlanInput {
            list,
            today: date(2026, 12, 14),
            calendar,
            picks,
            header_spots: header,
            spot_price: &prices,
            limit,
            held: &NONE_HELD,
            runs: 0,
        }
    }

    #[test]
    fn p4_nifty_streams_its_spot_and_the_window_of_both_expiries_on_the_day_before_expiry() {
        let (list, calendar) = (day_list(), calendar());
        let picks = [pick(nifty(), 0)];
        let header = [nifty_spot(), sensex_spot()];
        let plan = plan(&input(Some(&list), &picks, &calendar, None, &header));
        let nifty = &plan.picks[0];
        assert_eq!(nifty.readiness, Readiness::Ready);
        assert_eq!(nifty.refs[0], InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 });
        // 23200 to 25300: 43 strikes, a call and a put each, for 15 Dec and 22 Dec.
        assert_eq!(nifty.refs.len(), 1 + 43 * 2 * 2);
        assert_eq!(nifty.stream.as_ref().unwrap().need.today, 173);
        assert_eq!(plan.header.len(), 2);
        // The header's NIFTY 50 is NIFTY's spot: counted once.
        assert_eq!(plan.today, 173 + 1);
        assert_eq!(plan.wanted().len(), 173 + 1);
    }

    #[test]
    fn p5_the_instrument_picked_last_stops_streaming_when_the_busiest_total_passes_the_limit() {
        let (list, calendar) = (day_list(), calendar());
        let picks = [pick(nifty(), 0), pick(sensex(), 1)];
        let header = [nifty_spot(), sensex_spot()];
        let all = plan(&input(Some(&list), &picks, &calendar, Some(1000), &header));
        assert!(all.picks.iter().all(|pick| pick.readiness == Readiness::Ready));
        let tight = plan(&input(Some(&list), &picks, &calendar, Some(350), &header));
        assert_eq!(tight.picks[0].readiness, Readiness::Ready);
        assert!(matches!(tight.picks[1].readiness, Readiness::NotStreaming { .. }));
        assert!(tight.picks[1].refs.is_empty(), "never half a window");
        assert_eq!(tight.busiest, all.busiest, "the screens still show what every pick needs at its busiest");
        assert!(tight.busiest > 350);
    }

    #[test]
    fn i3_picks_wait_for_the_list_and_the_spot_price() {
        let calendar = calendar();
        let picks = [pick(nifty(), 0)];
        let no_list = plan(&input(None, &picks, &calendar, None, &[]));
        assert!(matches!(no_list.picks[0].readiness, Readiness::Waiting { .. }));
        assert!(no_list.picks[0].refs.is_empty() && no_list.picks[0].stream.is_none());

        let list = day_list();
        let no_price: &dyn Fn(&SpotSource) -> Option<Decimal> = &|_| None;
        let waiting = plan(&PlanInput { spot_price: no_price, ..input(Some(&list), &picks, &calendar, None, &[]) });
        assert!(matches!(waiting.picks[0].readiness, Readiness::Waiting { .. }));
        assert_eq!(waiting.picks[0].refs.len(), 1, "its spot streams, which brings its price");
    }

    #[test]
    fn l7_a_picked_instrument_gone_from_the_list_or_failing_its_checks_is_not_tradable() {
        let (list, calendar) = (day_list(), calendar());
        let gone = [pick(InstrumentKey::new(Exchange::Nse, "MIDCPNIFTY"), 0)];
        let plan_gone = plan(&input(Some(&list), &gone, &calendar, None, &[]));
        assert!(
            matches!(&plan_gone.picks[0].readiness, Readiness::NotTradable { reasons } if reasons[0].contains("gone"))
        );

        // A calendar with 22 Dec as a holiday makes NIFTY's 22 Dec expiry fall on a closed day.
        let closed = TradingCalendar::new([date(2026, 12, 22), date(2026, 12, 25)]);
        let picks = [pick(nifty(), 0)];
        let failing = plan(&input(Some(&list), &picks, &closed, None, &[]));
        assert!(matches!(&failing.picks[0].readiness, Readiness::NotTradable { .. }));
        assert_eq!(failing.picks[0].refs.len(), 1, "only its spot streams until it is tradable again");
    }

    #[test]
    fn j2_held_contracts_stream_outside_the_window_and_each_run_keeps_room_for_its_legs_and_hedge() {
        let (list, calendar) = (day_list(), calendar());
        let picks = [pick(nifty(), 0)];
        let header = [nifty_spot(), sensex_spot()];
        let without = plan(&input(Some(&list), &picks, &calendar, None, &header));
        // Ids 1 and 2 are the 20000 call and put of 15 Dec: far below today's window (23200 to 25300).
        let far_call = InstrumentRef { segment: Segment::NseFo, instrument_id: 1 };
        let far_put = InstrumentRef { segment: Segment::NseFo, instrument_id: 2 };
        assert!(!without.wanted().contains(&far_call), "outside the window, nothing streams it");
        let held = BTreeSet::from([far_call, far_put]);
        let with = plan(&PlanInput { held: &held, runs: 2, ..input(Some(&list), &picks, &calendar, None, &header) });
        assert!(with.wanted().contains(&far_call) && with.wanted().contains(&far_put), "held legs always stream");
        assert_eq!(with.picks, without.picks, "the windows stay as they were");
        assert_eq!(with.busiest, without.busiest + 2 * 3, "two runs keep room for two legs and a hedge each");
    }

    #[test]
    fn p5_a_refused_pick_says_what_it_needs_and_what_is_free() {
        let need = SubscriptionNeed { today: 95, normal: 95, normal_strikes: 47, busiest: 189 };
        assert_eq!(
            refusal("BANKNIFTY", &need, 58, 500, &["NIFTY", "SENSEX"]),
            "BANKNIFTY needs up to 189 subscriptions (two expiries stream on the day before its expiry). With NIFTY \
             and SENSEX at their busiest, 58 of your 500 are free. Unpick another instrument, or ask your broker to \
             raise the limit for your Market Data key."
        );
        assert!(refusal("SENSEX", &need, 177, 350, &["NIFTY"]).contains("With NIFTY at its busiest, 177 of your 350"));
        assert!(refusal("NIFTY", &need, 2, 3, &[]).starts_with("NIFTY needs up to 189 subscriptions"));
        assert_eq!(join_names(&["A", "B", "C"]), "A, B and C");
    }
}
