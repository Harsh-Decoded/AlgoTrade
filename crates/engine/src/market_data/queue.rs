//! What is subscribed and which request goes next (rules P5 and K5; brief ALG-15, decision 0044). The broker's server
//! takes at most 100 instruments in a request and refuses requests that come too close together, so they go one at a
//! time, at least 10 seconds apart, and a refused one goes again after a growing wait. Pure: what still has to go is
//! worked out from the plan each time it is asked, so nothing waits that the plan no longer wants; the service sends
//! what this says and reports the answer.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;

use domain::instruments::InstrumentKey;
use domain::market_data::{SUBSCRIPTIONS_PER_REQUEST, subscription_wait};

use super::plan::{Group, StreamPlan};
use super::status::RequestProblem;
use crate::brokers::xts::InstrumentRef;

/// A request that subscribes, and whom its instruments are for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Subscribe {
    pub instruments: Vec<InstrumentRef>,
    pub carries: Vec<Group>,
}

/// What goes to the server next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Request {
    Subscribe(Subscribe),
    Unsubscribe(Vec<InstrumentRef>),
}

/// The subscriptions of the session, and the pace of the requests that change them.
#[derive(Debug, Default)]
pub(super) struct Subscriptions {
    /// What the server has accepted in this session.
    accepted: BTreeSet<InstrumentRef>,
    /// Of `accepted`, what has to go again because the stream was connected anew (rule K5).
    to_restore: BTreeSet<InstrumentRef>,
    /// What the server refuses for good: left out of the plan while the plan asks the same of it.
    refused: BTreeMap<Group, Refusal>,
    /// Every group goes in requests of its own, since a request that carried several was refused for good: only the
    /// one the server refuses is then left out.
    apart: bool,
    /// Accepted requests that carried strikes of a pick whose strikes do not all stream yet.
    sent: BTreeMap<InstrumentKey, usize>,
    /// The next request goes no earlier than this.
    next_at: Option<Timestamp>,
    /// Requests that failed in a row.
    failures: u32,
    /// Why the last request has to go again.
    problem: Option<RequestProblem>,
}

/// A group the server refused for good.
#[derive(Debug)]
struct Refusal {
    asked: Vec<InstrumentRef>,
    reason: String,
}

impl Subscriptions {
    pub fn streams(&self, instrument: &InstrumentRef) -> bool {
        self.accepted.contains(instrument) && !self.to_restore.contains(instrument)
    }

    /// How many stream now.
    pub fn in_use(&self) -> usize {
        self.accepted.len().saturating_sub(self.to_restore.len())
    }

    /// How many the server holds for this session, when that is known: after a reconnect only once everything went
    /// again, since the server may or may not have kept it.
    pub fn held_by_server(&self) -> Option<usize> {
        self.to_restore.is_empty().then_some(self.accepted.len())
    }

    /// Whether everything in `refs` streams.
    pub fn streams_all(&self, refs: &[InstrumentRef]) -> bool {
        refs.iter().all(|instrument| self.streams(instrument))
    }

    /// The requests that subscribe what the plan wants and does not stream yet, in the order they go.
    pub fn waiting(&self, plan: &StreamPlan) -> Vec<Subscribe> {
        let mut requests: Vec<Subscribe> = Vec::new();
        let mut planned: BTreeSet<InstrumentRef> = BTreeSet::new();
        for (group, refs) in plan.groups() {
            for instrument in refs {
                if self.streams(instrument) || !planned.insert(*instrument) {
                    continue;
                }
                let room = requests.last_mut().filter(|request| {
                    request.instruments.len() < SUBSCRIPTIONS_PER_REQUEST
                        && (!self.apart || request.carries.last() == Some(&group))
                });
                match room {
                    Some(request) => {
                        request.instruments.push(*instrument);
                        if request.carries.last() != Some(&group) {
                            request.carries.push(group.clone());
                        }
                    }
                    None => requests.push(Subscribe { instruments: vec![*instrument], carries: vec![group.clone()] }),
                }
            }
        }
        requests
    }

    /// The next request: first what the plan wants, then the end of what it no longer wants; the other way round when
    /// the key's limit has no room for both.
    pub fn next(&self, plan: &StreamPlan, limit: Option<u32>) -> Option<Request> {
        let wanted = plan.wanted();
        let unwanted: Vec<InstrumentRef> =
            self.accepted.difference(&wanted).copied().take(SUBSCRIPTIONS_PER_REQUEST).collect();
        let subscribe = self.waiting(plan).into_iter().next();
        match subscribe {
            Some(request) if unwanted.is_empty() || self.has_room(&request, limit) => Some(Request::Subscribe(request)),
            _ if !unwanted.is_empty() => Some(Request::Unsubscribe(unwanted)),
            _ => None,
        }
    }

    fn has_room(&self, request: &Subscribe, limit: Option<u32>) -> bool {
        let new = request.instruments.iter().filter(|instrument| !self.accepted.contains(instrument)).count();
        let limit = limit.map_or(usize::MAX, |limit| usize::try_from(limit).unwrap_or(usize::MAX));
        self.accepted.len().saturating_add(new) <= limit
    }

    /// How far a pick's strikes are: the requests that went through for it and all it takes, those included.
    pub fn progress(&self, key: &InstrumentKey, plan: &StreamPlan) -> (usize, usize) {
        let group = Group::Pick(key.clone());
        let sent = self.sent.get(key).copied().unwrap_or(0);
        let waiting = self.waiting(plan).iter().filter(|request| request.carries.contains(&group)).count();
        (sent, sent + waiting)
    }

    /// The next request goes no earlier than this; `None` when it may go at once.
    pub fn next_at(&self) -> Option<Timestamp> {
        self.next_at
    }

    pub fn problem(&self) -> Option<&RequestProblem> {
        self.problem.as_ref()
    }

    /// Leaves out of a new plan what the server refuses for good, as long as the plan asks the same of it, and forgets
    /// the picks that are gone.
    pub fn apply_to(&mut self, plan: &mut StreamPlan) {
        self.refused.retain(|group, refusal| plan.refs(group) == refusal.asked);
        for (group, refusal) in &self.refused {
            plan.leave_out(group, &refusal.reason);
        }
        self.sent.retain(|key, _| plan.pick(key).is_some());
    }

    /// The server took a request that subscribes.
    pub fn subscribed(&mut self, request: &Subscribe, now: Timestamp) {
        for instrument in &request.instruments {
            self.accepted.insert(*instrument);
            self.to_restore.remove(instrument);
        }
        for group in &request.carries {
            if let Group::Pick(key) = group {
                *self.sent.entry(key.clone()).or_default() += 1;
            }
        }
        self.accepted_at(now);
    }

    /// The picks a request completed: their strikes all stream now.
    pub fn completed(&mut self, request: &Subscribe, plan: &StreamPlan) -> Vec<InstrumentKey> {
        let mut completed = Vec::new();
        for group in &request.carries {
            if let Group::Pick(key) = group
                && self.streams_all(plan.refs(group))
            {
                self.sent.remove(key);
                completed.push(key.clone());
            }
        }
        completed
    }

    /// The server ended these subscriptions, or never will: they are no longer ours.
    pub fn unsubscribed(&mut self, instruments: &[InstrumentRef], now: Timestamp) {
        for instrument in instruments {
            self.accepted.remove(instrument);
            self.to_restore.remove(instrument);
        }
        self.accepted_at(now);
    }

    fn accepted_at(&mut self, now: Timestamp) {
        self.failures = 0;
        self.problem = None;
        self.wait_from(now);
    }

    /// A request failed and goes again: gives when.
    pub fn failed(&mut self, problem: RequestProblem, now: Timestamp) -> Timestamp {
        self.failures = self.failures.saturating_add(1);
        self.problem = Some(problem);
        self.wait_from(now)
    }

    fn wait_from(&mut self, now: Timestamp) -> Timestamp {
        let next_at = now.checked_add(subscription_wait(self.failures)).unwrap_or(now);
        self.next_at = Some(next_at);
        next_at
    }

    /// From now on every group goes in requests of its own (see `apart`).
    pub fn send_apart(&mut self) {
        self.apart = true;
    }

    /// The server refused a group's request for good: it is left out of the plan until the plan asks something else of
    /// it or the stream is connected anew.
    pub fn refused_for_good(&mut self, group: Group, plan: &StreamPlan, reason: String, now: Timestamp) {
        let asked = plan.refs(&group).to_vec();
        self.refused.insert(group, Refusal { asked, reason });
        self.accepted_at(now);
    }

    /// The stream is connected anew: everything accepted before goes again (rule K5), and what the server refused is
    /// tried once more.
    pub fn restore_all(&mut self) {
        self.to_restore = self.accepted.clone();
        self.refused.clear();
        self.apart = false;
        self.sent.clear();
    }

    /// The session ended: the next one starts with nothing subscribed. The wait stays, because the server counts the
    /// requests of the user, whatever the session.
    pub fn clear(&mut self) {
        *self =
            Self { next_at: self.next_at, failures: self.failures, problem: self.problem.take(), ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use domain::instruments::Exchange;
    use jiff::SignedDuration;

    use super::super::plan::PickPlan;
    use super::super::status::Readiness;
    use super::*;
    use crate::brokers::xts::Segment;

    fn nifty() -> InstrumentKey {
        InstrumentKey::new(Exchange::Nse, "NIFTY")
    }

    fn sensex() -> InstrumentKey {
        InstrumentKey::new(Exchange::Bse, "SENSEX")
    }

    fn nifty_spot() -> InstrumentRef {
        InstrumentRef { segment: Segment::NseCash, instrument_id: 26000 }
    }

    fn sensex_spot() -> InstrumentRef {
        InstrumentRef { segment: Segment::BseCash, instrument_id: 26065 }
    }

    /// A picked instrument's spot and `options` calls and puts, numbered from 1.
    fn pick(key: InstrumentKey, spot: InstrumentRef, options: u64) -> PickPlan {
        let segment = Segment::fo(key.exchange);
        let mut refs = vec![spot];
        refs.extend((1..=options).map(|instrument_id| InstrumentRef { segment, instrument_id }));
        PickPlan { key, refs, readiness: Readiness::Ready, stream: None }
    }

    /// NIFTY on its expiry day: 181 subscriptions, its spot included; the header adds SENSEX's spot.
    fn nifty_day() -> StreamPlan {
        StreamPlan {
            header: vec![nifty_spot(), sensex_spot()],
            picks: vec![pick(nifty(), nifty_spot(), 180)],
            ..StreamPlan::default()
        }
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(1_797_306_000 + second).unwrap()
    }

    fn too_soon() -> RequestProblem {
        RequestProblem { refused: true, reason: "too many subscription requests (e-apirl-0004)".to_owned() }
    }

    fn next_subscribe(subscriptions: &Subscriptions, plan: &StreamPlan) -> Subscribe {
        match subscriptions.next(plan, Some(500)) {
            Some(Request::Subscribe(request)) => request,
            other => panic!("expected a request that subscribes, got {other:?}"),
        }
    }

    /// Sends every waiting request at `now`; the pace is not looked at.
    fn send_all(subscriptions: &mut Subscriptions, plan: &StreamPlan, now: Timestamp) {
        while let Some(Request::Subscribe(request)) = subscriptions.next(plan, Some(500)) {
            subscriptions.subscribed(&request, now);
            subscriptions.completed(&request, plan);
        }
    }

    #[test]
    fn p5_subscriptions_go_in_requests_of_at_most_100_and_each_instrument_once() {
        let plan = nifty_day();
        let requests = Subscriptions::default().waiting(&plan);
        let sizes: Vec<usize> = requests.iter().map(|request| request.instruments.len()).collect();
        assert_eq!(sizes, [100, 82], "182 in all: NIFTY's spot is in the header and in its window, and goes once");
        assert_eq!(requests[0].carries, [Group::Header, Group::Pick(nifty())]);
        assert_eq!(requests[1].carries, [Group::Pick(nifty())]);
        assert_eq!(requests[0].instruments[..2], [nifty_spot(), sensex_spot()]);
    }

    #[test]
    fn j2_the_runs_held_contracts_go_first_then_the_header_then_the_picks_oldest_first() {
        let held = InstrumentRef { segment: Segment::NseFo, instrument_id: 150 };
        let mut plan = nifty_day();
        plan.held = vec![held];
        plan.picks.push(pick(sensex(), sensex_spot(), 170));
        let requests = Subscriptions::default().waiting(&plan);
        assert_eq!(requests[0].instruments[0], held);
        let carries: Vec<&[Group]> = requests.iter().map(|request| request.carries.as_slice()).collect();
        let (nifty, sensex) = (Group::Pick(nifty()), Group::Pick(sensex()));
        assert_eq!(
            carries,
            [
                &[Group::Held, Group::Header, nifty.clone()][..],
                &[nifty, sensex.clone()][..],
                &[sensex.clone()][..],
                &[sensex][..]
            ]
        );
        assert_eq!(requests.iter().map(|request| request.instruments.len()).sum::<usize>(), 352);
    }

    #[test]
    fn p5_the_next_request_waits_10_seconds_and_a_refused_one_10_20_and_40_then_60() {
        let plan = nifty_day();
        let mut subscriptions = Subscriptions::default();
        assert_eq!(subscriptions.next_at(), None, "the first request goes at once");
        let first = next_subscribe(&subscriptions, &plan);
        subscriptions.subscribed(&first, at(0));
        assert_eq!(subscriptions.next_at(), Some(at(10)));
        let second = next_subscribe(&subscriptions, &plan);
        let mut now = at(10);
        for wait in [10, 20, 40, 60, 60] {
            let next_at = subscriptions.failed(too_soon(), now);
            assert_eq!(next_at.duration_since(now), SignedDuration::from_secs(wait));
            assert_eq!(subscriptions.next_at(), Some(next_at));
            assert_eq!(next_subscribe(&subscriptions, &plan), second, "the same request goes again");
            assert_eq!(subscriptions.problem(), Some(&too_soon()));
            now = next_at;
        }
        subscriptions.subscribed(&second, now);
        assert_eq!(subscriptions.problem(), None);
        assert_eq!(
            subscriptions.next_at(),
            Some(now + SignedDuration::from_secs(10)),
            "back to 10 s once one is taken"
        );
        assert_eq!(subscriptions.next(&plan, Some(500)), None, "everything streams");
    }

    #[test]
    fn i3_a_pick_counts_the_requests_that_carry_its_strikes_and_is_complete_with_the_last() {
        let plan = nifty_day();
        let mut subscriptions = Subscriptions::default();
        assert_eq!(subscriptions.progress(&nifty(), &plan), (0, 2));
        let first = next_subscribe(&subscriptions, &plan);
        subscriptions.subscribed(&first, at(0));
        assert_eq!(subscriptions.completed(&first, &plan), []);
        assert_eq!(subscriptions.progress(&nifty(), &plan), (1, 2));
        assert_eq!(subscriptions.in_use(), 100);
        let second = next_subscribe(&subscriptions, &plan);
        subscriptions.subscribed(&second, at(10));
        assert_eq!(subscriptions.completed(&second, &plan), [nifty()]);
        assert!(subscriptions.streams_all(&plan.picks[0].refs));
        assert_eq!(subscriptions.in_use(), 182);
    }

    #[test]
    fn k5_after_a_reconnect_nothing_counts_as_streaming_until_it_went_again() {
        let mut plan = nifty_day();
        plan.picks.push(pick(sensex(), sensex_spot(), 138));
        let mut subscriptions = Subscriptions::default();
        send_all(&mut subscriptions, &plan, at(0));
        assert_eq!(subscriptions.held_by_server(), Some(320));
        subscriptions.restore_all();
        assert_eq!((subscriptions.in_use(), subscriptions.held_by_server()), (0, None));
        assert_eq!(subscriptions.waiting(&plan).len(), 4);
        for second in [0, 10] {
            let request = next_subscribe(&subscriptions, &plan);
            subscriptions.subscribed(&request, at(second));
            subscriptions.completed(&request, &plan);
        }
        assert_eq!(subscriptions.in_use(), 200);
        assert!(subscriptions.streams_all(&plan.picks[0].refs), "NIFTY is back after the second request");
        assert_eq!(subscriptions.progress(&sensex(), &plan), (1, 3), "SENSEX's strikes go in requests 2, 3 and 4");
        send_all(&mut subscriptions, &plan, at(20));
        assert_eq!(subscriptions.held_by_server(), Some(320));
    }

    #[test]
    fn p5_what_is_no_longer_wanted_ends_after_what_is_wanted_streams_unless_the_limit_has_no_room() {
        let mut plan = nifty_day();
        let mut subscriptions = Subscriptions::default();
        send_all(&mut subscriptions, &plan, at(0));
        plan.picks = vec![pick(sensex(), sensex_spot(), 90)];
        assert!(matches!(subscriptions.next(&plan, None), Some(Request::Subscribe(_))), "the limit is not known");
        assert!(matches!(subscriptions.next(&plan, Some(272)), Some(Request::Subscribe(_))), "182 + 90 fit");
        let Some(Request::Unsubscribe(first)) = subscriptions.next(&plan, Some(271)) else {
            panic!("no room for 90 more: NIFTY's strikes end first");
        };
        assert_eq!(first.len(), 100, "at most 100 in a request, also to unsubscribe");
        assert!(!first.contains(&nifty_spot()), "the header still shows NIFTY 50");
        subscriptions.unsubscribed(&first, at(10));
        assert_eq!(subscriptions.next_at(), Some(at(20)), "the pace is the same");
        send_all(&mut subscriptions, &plan, at(20));
        let Some(Request::Unsubscribe(rest)) = subscriptions.next(&plan, Some(271)) else {
            panic!("the other 80 end once SENSEX streams");
        };
        assert_eq!(rest.len(), 80);
        subscriptions.unsubscribed(&rest, at(30));
        assert_eq!(subscriptions.next(&plan, Some(271)), None);
        assert_eq!(subscriptions.in_use(), 92);
    }

    #[test]
    fn p5_after_a_refusal_for_good_each_group_goes_alone_and_only_the_refused_one_is_left_out() {
        let mut plan = nifty_day();
        plan.picks.push(pick(sensex(), sensex_spot(), 10));
        let mut subscriptions = Subscriptions::default();
        subscriptions.send_apart();
        let carries: Vec<Vec<Group>> =
            subscriptions.waiting(&plan).into_iter().map(|request| request.carries).collect();
        let (nifty_group, sensex_group) = (Group::Pick(nifty()), Group::Pick(sensex()));
        let expected = [Group::Header, nifty_group.clone(), nifty_group.clone(), sensex_group.clone()];
        assert_eq!(carries, expected.map(|group| vec![group]));

        let refusal = "Invalid instrument (e-instrument-0001)".to_owned();
        let asked = plan.clone();
        subscriptions.refused_for_good(nifty_group.clone(), &asked, refusal, at(0));
        subscriptions.apply_to(&mut plan);
        assert!(plan.picks[0].refs.is_empty(), "never half a window");
        assert!(matches!(&plan.picks[0].readiness, Readiness::NotStreaming { reason }
            if reason == "XTS refused its subscriptions: Invalid instrument (e-instrument-0001)"));
        assert_eq!(plan.picks[1], asked.picks[1], "SENSEX carries on");
        send_all(&mut subscriptions, &plan, at(10));
        assert_eq!(subscriptions.next(&plan, None), None, "the refused window is not asked for again and again");

        let mut moved = asked.clone();
        moved.picks[0].refs.pop();
        subscriptions.apply_to(&mut moved);
        assert_eq!(moved.picks[0].refs.len(), 180, "it is asked for again once it is not the same any more");
        let mut again = asked.clone();
        subscriptions.refused_for_good(nifty_group, &asked, "again".to_owned(), at(20));
        subscriptions.restore_all();
        subscriptions.apply_to(&mut again);
        assert_eq!(again, asked, "and after the stream is connected anew");
    }

    #[test]
    fn k4_a_new_session_starts_with_nothing_subscribed_and_keeps_the_wait() {
        let plan = nifty_day();
        let mut subscriptions = Subscriptions::default();
        let first = next_subscribe(&subscriptions, &plan);
        subscriptions.subscribed(&first, at(0));
        subscriptions.failed(too_soon(), at(10));
        subscriptions.failed(too_soon(), at(20));
        subscriptions.clear();
        assert_eq!(subscriptions.in_use(), 0);
        assert_eq!(subscriptions.progress(&nifty(), &plan), (0, 2));
        assert_eq!(
            subscriptions.next_at(),
            Some(at(40)),
            "the server counts the user's requests, whatever the session"
        );
    }
}
