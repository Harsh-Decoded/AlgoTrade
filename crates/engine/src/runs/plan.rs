//! "What this run will do" and "What it waits for" beside the New strategy run form (brief ALG-8, screens; approved
//! preview docs/design/screens/new-strategy-run/2026-12-15_v1_preview.html): worked out from today's instrument list,
//! the prices, the paper ledger and the broker's margin calculator. For Mode Live (brief ALG-9 B1 to B3, B9; preview
//! docs/design/screens/live-trading/2026-12-17_v2_switch_and_new_strategy_run_preview.html) it says how the run's real
//! orders go, works the margin out from the broker's figures and lists what it needs to go live. Nothing is changed and
//! nothing is recorded. It runs in the caller's task, never in the runs service, so the calculator's 3 seconds never
//! hold up a run.

use domain::expiry::{ExpiryChoice, ExpiryReason, expiry_for_new_trade};
use domain::hedge::hedge_option;
use domain::instruments::{Instrument, InstrumentKey, SUBSCRIPTIONS_PER_RUN, SubscriptionBudget};
use domain::market_time::{MARKET_CLOSE, MARKET_OPEN, MarketMoment, ist_timestamp};
use domain::orders::{ContractSize, OptionType, split_lots};
use domain::side::Direction;
use domain::start::StartSetting;
use domain::strategy::{CandleLength, candle_end};
use jiff::civil::{Date, Time};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::opening::{MarginNow, Markets, OpeningKind, OpeningRequest, margin_now};
use super::settings::{RunForm, form_instrument, form_live_orders, parse_distance, parse_lots, parse_minute};
use super::store::{self, StoredMessage, StrategyFacts};
use super::{Published, words};
use crate::accounts::words::rupees;
use crate::accounts::{AccountState, AlgoChoice};
use crate::market_data::status::Connection;
use crate::market_data::words::{indian, ist_time};
use crate::platform::config::TradingMode;
use crate::platform::db;
use crate::problem::Problem;

/// The longest label (PICK 6).
const MAX_LABEL_CHARS: usize = 40;

/// The panel beside the New strategy run form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunPlan {
    /// The first free "<instrument> <strategy> #n" (PICK 6), once both are chosen.
    pub suggested_label: Option<String>,
    /// The day's lot size of the instrument's options, for "NIFTY lot size today: 65".
    pub lot_size: Option<u32>,
    /// The chosen strategy's name, candle and missing-signal times: the form's defaults (rule A2).
    pub strategy: Option<StrategyDefaults>,
    /// What the run will do: quantity, expiry, at start, margin, timed actions, prices.
    pub will_do: Vec<PlanLine>,
    pub waits_title: String,
    /// What it waits for, each ticked when ready.
    pub waits: Vec<WaitLine>,
    /// Why it cannot start; empty when it can.
    pub cannot_start: Vec<String>,
    pub worked_out_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StrategyDefaults {
    pub name: String,
    pub candle_minutes: i64,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
}

/// One line of "What this run will do".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanLine {
    /// `orders` (live only), `quantity`, `expiry`, `at_start`, `margin`, `timed` or `prices`.
    pub key: &'static str,
    pub label: &'static str,
    /// Said first, in the live colour: "Real orders at the broker for CLIENT-04." (brief ALG-9 B9).
    pub lead: Option<String>,
    pub words: String,
    /// `ok`, `note` (not worked out yet), `warn` or `error`.
    pub tone: &'static str,
}

/// One line of "What it waits for" (paper), or of "What it needs to go live" (brief ALG-9 B2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitLine {
    /// `market_data`, `login` or `paper_money`; for Live `live_switch`, `market_data`, `login` and `algo`.
    pub key: &'static str,
    pub done: bool,
    pub words: String,
}

/// What the panel reads before it works anything out.
struct Facts<'a> {
    form: &'a RunForm,
    moment: MarketMoment,
    /// The trading day a new trade would be made on: today before the close, else the next trading day.
    day: Date,
    instrument: Option<InstrumentKey>,
    strategy: Option<StrategyFacts>,
    /// The strategy's newest message of the day it would be followed on.
    message: Option<StoredMessage>,
    listed: Option<Instrument>,
    /// The day's list is in use and Market Data is connected.
    market_ready: bool,
    /// The chosen client account's id and name, once one is chosen and known.
    account_id: Option<Uuid>,
    account_name: Option<String>,
    account_unlinked: bool,
    logged_in: bool,
    /// `None` until paper money is set for the account.
    available: Option<Option<Decimal>>,
    lots: Option<u32>,
    /// Brief ALG-9 B1: Mode Live is chosen.
    live: bool,
    live_switch_on: bool,
    /// The chosen account's algo ID (D1) and today's login time.
    algo: Option<AlgoChoice>,
    logged_in_at: Option<Timestamp>,
}

/// Works the panel out (brief ALG-8 screens): reads only.
pub async fn work_out(pool: &PgPool, markets: &Markets, runs: &Published, form: &RunForm) -> Result<RunPlan, Problem> {
    let trace_id = Uuid::new_v4();
    let facts = read_facts(pool, markets, runs, form).await.map_err(|e| unreadable(&e, trace_id))?;
    let expiry = facts.listed.as_ref().and_then(|listed| expiry_on(listed, facts.day, markets));
    let size = facts.listed.as_ref().and_then(|listed| size_of(listed, expiry.map(|choice| choice.expiry)));
    let direction = facts.message.as_ref().and_then(|message| Direction::of(message.side));
    let mut cannot_start = cannot_start(&facts, markets);
    let prices = prices_line(markets, runs);
    if prices.tone == "error" {
        cannot_start.push(prices.words.clone());
    }
    let mut will_do = vec![
        quantity_line(facts.lots, size, facts.listed.is_some()),
        expiry_line(&facts, expiry),
        at_start_line(&facts, markets),
        margin_line(&facts, markets, direction).await,
        timed_line(&facts, markets, expiry, direction),
        prices,
    ];
    if facts.live {
        will_do.insert(0, orders_line(&facts));
    }
    let waits = if facts.live { live_wait_lines(&facts) } else { wait_lines(&facts) };
    let waits_title = waits_title(&facts, &waits);
    Ok(RunPlan {
        suggested_label: suggested_label(&facts, runs),
        lot_size: size.map(|size| size.lot_size),
        strategy: facts.strategy.as_ref().map(|strategy| StrategyDefaults {
            name: strategy.name.clone(),
            candle_minutes: strategy.candle_minutes,
            alert_after_secs: strategy.alert_after_secs,
            square_off_after_secs: strategy.square_off_after_secs,
        }),
        will_do,
        waits_title,
        waits,
        cannot_start,
        worked_out_at: facts.moment.at,
    })
}

async fn read_facts<'a>(
    pool: &PgPool,
    markets: &Markets,
    runs: &Published,
    form: &'a RunForm,
) -> Result<Facts<'a>, sqlx::Error> {
    let moment = markets.calendar.trading.moment(markets.clock.now());
    let calendar = &markets.calendar.trading;
    let day = if moment.is_trading_day && moment.time < MARKET_CLOSE {
        moment.date
    } else {
        calendar.next_trading_day(moment.date)
    };
    let instrument = form_instrument(form);
    let strategy = match (&instrument, form.strategy_id) {
        (Some(instrument), Some(strategy_id)) => store::strategy_for_run(pool, strategy_id, instrument).await?,
        _ => None,
    };
    // The day whose messages count: today once the market has opened, else the last trading day (rule A12).
    let session = if moment.is_trading_day && moment.time >= MARKET_OPEN {
        moment.date
    } else {
        calendar.previous_trading_day(moment.date)
    };
    let message = match strategy.as_ref().and_then(|strategy| strategy.alert_row_id) {
        Some(alert_row_id) => store::newest_message(pool, alert_row_id, ist_timestamp(session, MARKET_OPEN)).await?,
        None => None,
    };
    let published = markets.market_data.published();
    let list = published.list.as_ref().filter(|list| list.trading_day == moment.date || !moment.is_trading_day);
    let listed = list.zip(instrument.as_ref()).and_then(|(list, key)| list.list.get(key).cloned());
    let market_ready = list.is_some() && matches!(published.status.connection, Connection::Connected { .. });
    let account =
        markets.accounts.status().accounts.into_iter().find(|account| Some(account.account_id) == form.account_id);
    let account_id = account.as_ref().map(|account| account.account_id);
    let logged_in = account_id.is_some_and(|id| markets.accounts.watch().borrow().sessions.contains_key(&id));
    let ledger = runs.ledgers.iter().find(|ledger| Some(ledger.account_id) == account_id);
    let algo = account.as_ref().map(|account| account.algo.clone());
    let logged_in_at = account.as_ref().and_then(|account| account.logged_in_at);
    Ok(Facts {
        form,
        moment,
        day,
        instrument,
        strategy,
        message,
        listed,
        market_ready,
        account_unlinked: account.as_ref().is_some_and(|account| account.state == AccountState::Unlinked),
        account_id,
        account_name: account.map(|account| account.name),
        logged_in,
        available: ledger.and_then(|ledger| ledger.period.as_ref().map(|_| ledger.available)),
        lots: parse_lots(&form.lots).ok(),
        live: TradingMode::parse(&form.mode) == Some(TradingMode::Live),
        live_switch_on: runs.live_switch.on,
        algo,
        logged_in_at,
    })
}

/// Rule C2: the expiry a new trade would use on `day`.
fn expiry_on(listed: &Instrument, day: Date, markets: &Markets) -> Option<ExpiryChoice> {
    let expiries: Vec<Date> = listed.expiries.keys().copied().collect();
    expiry_for_new_trade(day, &expiries, &markets.calendar.trading)
}

/// The lot size and freeze quantity of the expiry's options (the nearest listed expiry's when none is chosen).
fn size_of(listed: &Instrument, expiry: Option<Date>) -> Option<ContractSize> {
    let series = match expiry {
        Some(expiry) => listed.expiries.get(&expiry),
        None => listed.expiries.values().next(),
    }?;
    series.strikes.values().find_map(|pair| pair.call.as_ref().or(pair.put.as_ref())).map(|contract| contract.size)
}

/// Rules A9, A11, PICKs 5 and 7: why the run cannot start.
fn cannot_start(facts: &Facts<'_>, markets: &Markets) -> Vec<String> {
    let mut reasons = Vec::new();
    match (&facts.instrument, &facts.strategy) {
        (None, _) => reasons.push("Choose an instrument.".to_owned()),
        (Some(_), None) => reasons.push("Choose a strategy.".to_owned()),
        (Some(instrument), Some(strategy)) => {
            if strategy.retired {
                reasons.push(format!("{} is retired: use it again on Strategies first.", strategy.name));
            }
            if strategy.alert_row_id.is_none() {
                reasons.push(format!(
                    "{} has no alert row for {}: add one on Strategies.",
                    strategy.name, instrument.name
                ));
            }
        }
    }
    if let Some(instrument) = &facts.instrument {
        let status = markets.market_data.status();
        let picked = status
            .picks
            .iter()
            .any(|pick| pick.exchange == instrument.exchange.as_str() && pick.name == instrument.name);
        if !picked {
            reasons.push(format!("{} is not picked: pick it on Instruments first.", instrument.name));
        }
    }
    match &facts.account_name {
        None => reasons.push("Choose a client account.".to_owned()),
        Some(name) if facts.account_unlinked => {
            reasons.push(format!("{name} is unlinked: link it again on Client account."))
        }
        Some(_) if facts.live => {}
        Some(name) if facts.available.is_none() => {
            reasons.push(format!("No paper money for {name}: set it on Paper trading."))
        }
        Some(_) => {}
    }
    if facts.live {
        live_cannot_start(facts, &mut reasons);
    }
    reasons
}

/// Brief ALG-9 B1 to B3 (PICK 95): a live run starts only when all of these pass; it never starts and waits.
fn live_cannot_start(facts: &Facts<'_>, reasons: &mut Vec<String>) {
    if !facts.live_switch_on {
        reasons.push(words::LIVE_SWITCH_OFF.to_owned());
    }
    if !facts.market_ready {
        reasons.push(words::LIVE_NEEDS_MARKET_DATA.to_owned());
    }
    if facts.lots.is_some_and(|lots| lots != 1) {
        reasons.push(words::LIVE_STARTS_WITH_ONE_LOT.to_owned());
    }
    if let Some(name) = facts.account_name.as_deref().filter(|_| !facts.account_unlinked) {
        if !facts.logged_in {
            reasons.push(words::live_needs_login(name));
        }
        if !facts.algo.as_ref().is_some_and(AlgoChoice::is_ready) {
            reasons.push(words::live_needs_algo(name));
        }
    }
    if form_live_orders(facts.form).is_none() {
        reasons.push("Correct the Live orders fields.".to_owned());
    }
}

/// Brief ALG-9 B9 (Q-22): "Real orders at the broker for CLIENT-04." and how they go.
fn orders_line(facts: &Facts<'_>) -> PlanLine {
    let name = facts.account_name.as_deref().unwrap_or("the client account");
    let lead = Some(format!("Real orders at the broker for {name}."));
    match form_live_orders(facts.form) {
        Some(orders) => {
            PlanLine { key: "orders", label: "Orders", lead, words: words::live_orders_words(&orders), tone: "ok" }
        }
        None => PlanLine {
            key: "orders",
            label: "Orders",
            lead,
            words: "worked out once the Live orders fields are right".to_owned(),
            tone: "note",
        },
    }
}

/// "10 lots = 650 units: one order per leg (freeze quantity 1,800 units, 27 lots)" (rules A4, C1).
fn quantity_line(lots: Option<u32>, size: Option<ContractSize>, listed: bool) -> PlanLine {
    let line = |words: String, tone| PlanLine { key: "quantity", label: "Quantity", lead: None, words, tone };
    let Some(size) = size else {
        let words = if listed {
            "today’s list gives no lot size for it"
        } else {
            "worked out once today’s instrument list is in use"
        };
        return line(words.to_owned(), "note");
    };
    let Some(lots) = lots else {
        return line(
            format!("whole lots from 1 to 1,000; today 1 lot = {} units", indian(units(size.lot_size))),
            "note",
        );
    };
    let Ok(largest) = size.largest_child_lots() else {
        return line("today’s list gives a lot size of 0: nothing can be ordered".to_owned(), "error");
    };
    let children = split_lots(lots, largest);
    let total = indian(units(lots.saturating_mul(size.lot_size)));
    let freeze = format!(
        "freeze quantity {} units, {}",
        indian(units(size.freeze_quantity)),
        words::lots_words(u64::from(largest))
    );
    let orders = match children.as_slice() {
        [_] => "one order per leg".to_owned(),
        _ => format!(
            "{} orders per leg of {} lots",
            children.len(),
            and_list(&children.iter().map(|lots| indian(units(*lots))).collect::<Vec<_>>())
        ),
    };
    line(format!("{} = {total} units: {orders} ({freeze})", words::lots_words(u64::from(lots))), "ok")
}

/// "22 Dec: today is the 15 Dec expiry, so a new trade uses the next one" (rule C2).
fn expiry_line(facts: &Facts<'_>, expiry: Option<ExpiryChoice>) -> PlanLine {
    let line = |words: String, tone| PlanLine { key: "expiry", label: "Expiry", lead: None, words, tone };
    let Some(listed) = &facts.listed else {
        return line("worked out once today’s instrument list is in use".to_owned(), "note");
    };
    let Some(choice) = expiry else {
        return line("today’s list has no usable expiry: nothing new can be opened".to_owned(), "error");
    };
    let nearest = listed.expiries.keys().copied().find(|expiry| *expiry >= facts.day);
    let on = if facts.day == facts.moment.date { "today".to_owned() } else { day_words(facts.day) };
    let words = match (choice.reason, nearest) {
        (ExpiryReason::Nearest, _) | (_, None) => format!("{}: the nearest expiry", short_date(choice.expiry)),
        (ExpiryReason::ExpiryDay, Some(nearest)) => format!(
            "{}: {on} is the {} expiry, so a new trade uses the next one",
            short_date(choice.expiry),
            short_date(nearest)
        ),
        (ExpiryReason::DayBeforeExpiry, Some(nearest)) => format!(
            "{}: the {} expiry is the next trading day after {on}, so a new trade uses the next one",
            short_date(choice.expiry),
            short_date(nearest)
        ),
    };
    line(words, "ok")
}

/// What the run does with the strategy's side when it starts (rules A6, A12; PICK 8).
fn at_start_line(facts: &Facts<'_>, markets: &Markets) -> PlanLine {
    let line = |words: String, tone| PlanLine { key: "at_start", label: "At start", lead: None, words, tone };
    let Some(strategy) = facts.strategy.as_ref().filter(|strategy| strategy.alert_row_id.is_some()) else {
        return line("worked out once a strategy with an alert row is chosen".to_owned(), "note");
    };
    let name = &strategy.name;
    let Some(message) = &facts.message else {
        return line(format!("no message from {name} yet today: the run follows its first message"), "ok");
    };
    let side = message.side;
    let Some(direction) = Direction::of(side) else {
        return line(format!("{name} says Flat: the run holds nothing until a Long or Short message"), "ok");
    };
    let side_words = side.label();
    let start = StartSetting::parse(&facts.form.start_setting).unwrap_or(StartSetting::EnterAtOnce);
    if start == StartSetting::WaitForNewSide {
        return line(
            format!("{name} says {side_words}: with the start setting Off, the run waits for a new side"),
            "ok",
        );
    }
    let enters = format!("the run enters {}", words::direction_words(direction));
    if !facts.moment.is_market_open() {
        let day = markets.calendar.trading.next_trading_day(facts.moment.date);
        let open_day = if facts.moment.is_trading_day && facts.moment.time < MARKET_OPEN {
            "today".to_owned()
        } else {
            day_words(day)
        };
        return line(
            format!("{name} says {side_words}: the run keeps this message and {enters} at 09:15 {open_day}"),
            "ok",
        );
    }
    let candle = CandleLength::from_minutes(strategy.candle_minutes);
    let about = candle.and_then(|candle| next_message_at(&facts.moment, candle));
    let when = about.map_or_else(String::new, |at| format!(" (about {})", ist_time(at)));
    line(format!("{name} says {side_words}: {enters} at its next message{when}"), "ok")
}

/// When the strategy's next message is due: one second after the candle under way ends (rule A7).
fn next_message_at(moment: &MarketMoment, candle: CandleLength) -> Option<Timestamp> {
    let open = ist_timestamp(moment.date, MARKET_OPEN);
    let since_open = moment.at.duration_since(open).as_secs();
    let length = candle.duration().as_secs();
    if since_open < 0 || length <= 0 {
        return None;
    }
    let start = open.checked_add(SignedDuration::from_secs(since_open / length * length)).ok()?;
    candle_end(start, candle).checked_add(SignedDuration::from_secs(1)).ok()
}

/// "₹11,31,200.00 a trade needs now (broker's calculator) · ₹61,74,871.50 available" (rules C6, E7).
async fn margin_line(facts: &Facts<'_>, markets: &Markets, direction: Option<Direction>) -> PlanLine {
    let line = |words: String, tone| PlanLine { key: "margin", label: "Margin", lead: None, words, tone };
    let (Some(account_id), Some(name)) = (facts.account_id, &facts.account_name) else {
        return line("worked out once a client account is chosen".to_owned(), "note");
    };
    if facts.live {
        return live_margin_line(facts, markets, direction, account_id).await;
    }
    let Some(available) = facts.available else {
        return line(format!("no paper money set for {name}"), "error");
    };
    let available_words = available.map_or_else(
        || "available not known while P&L is unknown".to_owned(),
        |money| format!("{} available", rupees(money)),
    );
    let (Some(instrument), Some(lots)) = (&facts.instrument, facts.lots) else {
        return line(format!("worked out once the instrument and quantity are set · {available_words}"), "note");
    };
    if !facts.market_ready {
        return line(
            format!("worked out once Market Data is connected and today’s list is in use · {available_words}"),
            "note",
        );
    }
    if !facts.logged_in {
        return line(
            format!("worked out by the broker’s calculator once {name} is logged in today · {available_words}"),
            "note",
        );
    }
    let request = OpeningRequest {
        kind: OpeningKind::Legs(direction.unwrap_or(Direction::Long)),
        instrument: instrument.clone(),
        account_id,
        lots,
        hedge_distance: Decimal::ZERO,
        live: false,
    };
    match margin_now(markets, &request).await {
        MarginNow::Needs { required, .. } if available.is_some_and(|money| required > money) => line(
            format!(
                "{} a trade needs now (broker’s calculator) · only {available_words}: an opening now would pause the run (margin short)",
                rupees(required)
            ),
            "warn",
        ),
        MarginNow::Needs { required, .. } => {
            line(format!("{} a trade needs now (broker’s calculator) · {available_words}", rupees(required)), "ok")
        }
        MarginNow::NotKnown { why, .. } => {
            line(format!("Not known, {why}. A paper trade opens without it · {available_words}"), "warn")
        }
        MarginNow::NoStrike => line(
            format!("no strike qualifies on this moment’s prices; worked out again shortly · {available_words}"),
            "note",
        ),
        MarginNow::Unknown(detail) => {
            line(format!("could not be worked out now: {detail} · {available_words}"), "warn")
        }
    }
}

/// Brief ALG-9 C3: "₹1,13,120.00 a trade needs now (broker’s calculator) · ₹18,42,310.40 available at the broker".
async fn live_margin_line(
    facts: &Facts<'_>,
    markets: &Markets,
    direction: Option<Direction>,
    account_id: Uuid,
) -> PlanLine {
    let line = |words: String, tone| PlanLine { key: "margin", label: "Margin", lead: None, words, tone };
    let name = facts.account_name.as_deref().unwrap_or_default();
    let (Some(instrument), Some(lots)) = (&facts.instrument, facts.lots) else {
        return line("worked out once the instrument and quantity are set".to_owned(), "note");
    };
    if !facts.market_ready {
        return line("worked out once Market Data is connected and today’s list is in use".to_owned(), "note");
    }
    if !facts.logged_in {
        return line(format!("worked out once {name} is logged in"), "note");
    }
    let request = OpeningRequest {
        kind: OpeningKind::Legs(direction.unwrap_or(Direction::Long)),
        instrument: instrument.clone(),
        account_id,
        lots,
        hedge_distance: Decimal::ZERO,
        live: true,
    };
    match margin_now(markets, &request).await {
        MarginNow::Needs { required, broker_available: Some(available), .. } if required > available => line(
            format!(
                "{} a trade needs now (broker’s calculator) · only {} available at the broker: an opening now would pause the run (margin short)",
                rupees(required),
                rupees(available)
            ),
            "warn",
        ),
        MarginNow::Needs { required, broker_available: Some(available), .. } => line(
            format!(
                "{} a trade needs now (broker’s calculator) · {} available at the broker",
                rupees(required),
                rupees(available)
            ),
            "ok",
        ),
        MarginNow::NotKnown { why, broker_available: Some(available) } => line(
            format!(
                "Not known, {why}. A live trade goes out without it; the broker checks each order itself · {} available at the broker",
                rupees(available)
            ),
            "warn",
        ),
        MarginNow::Needs { .. } | MarginNow::NotKnown { .. } => {
            line("could not be worked out now: the broker gave no margin available".to_owned(), "warn")
        }
        MarginNow::NoStrike => {
            line("no strike qualifies on this moment’s prices; worked out again shortly".to_owned(), "note")
        }
        MarginNow::Unknown(detail) => line(format!("could not be worked out now: {detail}"), "warn"),
    }
}

/// "15:15 buy hedge, PE about 3% below spot, 22 Dec · Wed 09:16 sell it · Tue 22 Dec 13:30 roll" (rules D1 to D9).
fn timed_line(
    facts: &Facts<'_>,
    markets: &Markets,
    expiry: Option<ExpiryChoice>,
    direction: Option<Direction>,
) -> PlanLine {
    let calendar = &markets.calendar.trading;
    let mut parts = Vec::new();
    let buy_at = parse_minute(&facts.form.hedge_buy_at);
    let sell_at = parse_minute(&facts.form.hedge_sell_at);
    match (facts.form.hedge_on, buy_at, sell_at) {
        (false, _, _) => parts.push("no overnight hedge".to_owned()),
        (true, Some(buy_at), Some(sell_at)) => {
            let today = facts.moment.is_trading_day && facts.moment.time < buy_at;
            let buy_day = if today { facts.moment.date } else { calendar.next_trading_day(facts.moment.date) };
            let distance = parse_distance(&facts.form.hedge_distance)
                .map_or_else(|_| "?".to_owned(), |d| d.normalize().to_string());
            let option = match direction {
                Some(direction) => hedge_words(hedge_option(direction), &distance),
                None => format!(
                    "{} (Long) or {} (Short)",
                    hedge_words(OptionType::Put, &distance),
                    hedge_words(OptionType::Call, &distance)
                ),
            };
            let hedge_expiry = facts.listed.as_ref().and_then(|listed| expiry_on(listed, buy_day, markets));
            let of_expiry = hedge_expiry.map_or_else(String::new, |choice| format!(", {}", short_date(choice.expiry)));
            let when = if today { minute(buy_at) } else { format!("{} {}", day_words(buy_day), minute(buy_at)) };
            parts.push(format!("{when} buy hedge, {option}{of_expiry}"));
            let sale_day = calendar.next_trading_day(buy_day);
            parts.push(format!("{} {} sell it", weekday(sale_day), minute(sell_at)));
        }
        (true, _, _) => parts.push("hedge times to be set".to_owned()),
    }
    if let (Some(choice), Some(roll_at)) = (expiry, parse_minute(&facts.form.roll_at)) {
        parts.push(format!("{} {} roll", day_words(choice.expiry), minute(roll_at)));
    }
    PlanLine { key: "timed", label: "Timed", lead: None, words: parts.join(" · "), tone: "ok" }
}

/// Rule J2 (PICK 36): whether one more run fits the Market Data subscriptions at the busiest.
fn prices_line(markets: &Markets, runs: &Published) -> PlanLine {
    let published = markets.market_data.published();
    let not_stopped = runs.runs.iter().filter(|card| card.stopped_at.is_none()).count();
    let budget = SubscriptionBudget {
        header_spots: &published.header_spots,
        picked: &published.pick_streams,
        limit: published.status.subscriptions.limit,
        runs: u32::try_from(not_stopped).unwrap_or(u32::MAX),
    };
    let line = |words: String, tone| PlanLine { key: "prices", label: "Prices", lead: None, words, tone };
    match (budget.check_new_run(), budget.limit) {
        (Err((needs, free)), _) => {
            line(format!("needs {needs} more Market Data subscriptions at the busiest; {free} are free"), "error")
        }
        (Ok(()), Some(_)) => line(format!("{SUBSCRIPTIONS_PER_RUN} more Market Data subscriptions: fits"), "ok"),
        (Ok(()), None) => line(
            format!("{SUBSCRIPTIONS_PER_RUN} more Market Data subscriptions; the key’s limit is not known yet"),
            "note",
        ),
    }
}

/// Rule A11 (PICK 7): Market Data and the day's list, the account's login, its paper money.
fn wait_lines(facts: &Facts<'_>) -> Vec<WaitLine> {
    let name = facts.account_name.as_deref().unwrap_or("the client account");
    let market_words = if facts.market_ready {
        "Market Data connected, today’s list in use"
    } else {
        "Market Data connected and today’s list in use"
    };
    let login_words = if facts.logged_in {
        format!("{name} logged in today")
    } else {
        format!("{name} logged in today (needs today’s login)")
    };
    let money_words = match facts.available {
        Some(Some(available)) => format!("Paper money for {name}: {} available", rupees(available)),
        Some(None) => format!("Paper money for {name}: available not known while P&L is unknown"),
        None => format!("Paper money for {name}"),
    };
    vec![
        WaitLine { key: "market_data", done: facts.market_ready, words: market_words.to_owned() },
        WaitLine { key: "login", done: facts.logged_in, words: login_words },
        WaitLine { key: "paper_money", done: facts.available.is_some(), words: money_words },
    ]
}

/// Brief ALG-9 B2 (PICK 95): what a run needs to go live, each ticked when it passes.
fn live_wait_lines(facts: &Facts<'_>) -> Vec<WaitLine> {
    let name = facts.account_name.as_deref().unwrap_or("the client account");
    let switch_words =
        if facts.live_switch_on { "Live trading is on" } else { "Live trading is on (turn it on in the header)" };
    let login_words = match facts.logged_in_at.filter(|_| facts.logged_in) {
        Some(at) => format!("{name} logged in today at {}", ist_time(at)),
        None => format!("{name} logged in today"),
    };
    let algo_words = match &facts.algo {
        Some(AlgoChoice::Set { id, category: Some(category) }) => {
            format!("Algo ID for {name}’s orders: {id} · category {category}")
        }
        Some(AlgoChoice::Set { id, category: None }) => format!("Algo ID for {name}’s orders: {id}"),
        Some(AlgoChoice::NotNeeded) => format!("Algo ID for {name}’s orders: not needed (your broker’s word)"),
        Some(AlgoChoice::NotSet) | None => format!("Algo ID for {name}’s orders: not set"),
    };
    vec![
        WaitLine { key: "live_switch", done: facts.live_switch_on, words: switch_words.to_owned() },
        WaitLine {
            key: "market_data",
            done: facts.market_ready,
            words: "Market Data connected, today’s list in use".to_owned(),
        },
        WaitLine { key: "login", done: facts.logged_in, words: login_words },
        WaitLine { key: "algo", done: facts.algo.as_ref().is_some_and(AlgoChoice::is_ready), words: algo_words },
    ]
}

fn waits_title(facts: &Facts<'_>, waits: &[WaitLine]) -> String {
    if facts.live {
        return match waits.iter().filter(|wait| !wait.done).count() {
            0 => "Nothing missing: it can start now".to_owned(),
            1 => "It cannot start live: 1 thing missing".to_owned(),
            missing => format!("It cannot start live: {missing} things missing"),
        };
    }
    if facts.account_name.is_some() && facts.available.is_none() {
        return "It cannot start without paper money".to_owned();
    }
    if waits.iter().all(|wait| wait.done) {
        return "Nothing: it can start now".to_owned();
    }
    "It can start now; it then waits for what is not ticked".to_owned()
}

/// PICK 6: "<instrument> <strategy> #n", the first n free among every run's label (stopped runs too).
fn suggested_label(facts: &Facts<'_>, runs: &Published) -> Option<String> {
    let (instrument, strategy) = (facts.instrument.as_ref()?, facts.strategy.as_ref()?);
    let stem: String = format!("{} {}", instrument.name, strategy.name)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
        .collect();
    let taken: Vec<String> = runs.runs.iter().map(|card| card.label.to_lowercase()).collect();
    (1..=runs.runs.len() + 1).find_map(|number| {
        let suffix = format!(" #{number}");
        let room = MAX_LABEL_CHARS.saturating_sub(suffix.len());
        let label = format!("{}{suffix}", stem.chars().take(room).collect::<String>().trim_end());
        (!taken.contains(&label.to_lowercase())).then_some(label)
    })
}

fn unreadable(e: &sqlx::Error, trace_id: Uuid) -> Problem {
    tracing::warn!(event = "run.plan_unavailable", trace_id = %trace_id.simple(), error = %e, "Could not work out the new run's plan");
    Problem::new(
        503,
        "runs.records_unavailable",
        format!("Could not read what the panel needs: {}.", db::describe(e)),
        trace_id,
    )
}

fn units(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// "27, 27 and 23".
fn and_list(items: &[String]) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
    }
}

fn hedge_words(option: OptionType, distance: &str) -> String {
    let place = if option == OptionType::Put { "below" } else { "above" };
    format!("{} about {distance}% {place} spot", option.as_str())
}

/// "15 Dec".
fn short_date(date: Date) -> String {
    date.strftime("%-d %b").to_string()
}

/// "Tue 22 Dec".
fn day_words(date: Date) -> String {
    date.strftime("%a %-d %b").to_string()
}

/// "Wed".
fn weekday(date: Date) -> String {
    date.strftime("%a").to_string()
}

/// "15:15".
fn minute(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn and_list_joins_the_last_with_and() {
        assert_eq!(and_list(&["27".to_owned()]), "27");
        assert_eq!(and_list(&["27".to_owned(), "27".to_owned(), "23".to_owned()]), "27, 27 and 23");
    }

    #[test]
    fn a4_c1_the_quantity_says_units_and_child_orders() {
        let size = ContractSize { lot_size: 65, freeze_quantity: 1800 };
        let one = quantity_line(Some(10), Some(size), true);
        assert_eq!(one.words, "10 lots = 650 units: one order per leg (freeze quantity 1,800 units, 27 lots)");
        let three = quantity_line(Some(77), Some(size), true);
        assert_eq!(
            three.words,
            "77 lots = 5,005 units: 3 orders per leg of 27, 27 and 23 lots (freeze quantity 1,800 units, 27 lots)"
        );
        let single = quantity_line(Some(1), Some(size), true);
        assert_eq!(single.words, "1 lot = 65 units: one order per leg (freeze quantity 1,800 units, 27 lots)");
        assert_eq!(quantity_line(None, Some(size), true).tone, "note");
        assert_eq!(quantity_line(Some(10), None, false).words, "worked out once today’s instrument list is in use");
    }

    #[test]
    fn a7_the_next_message_is_due_a_second_after_the_candle_under_way_ends() {
        let date = jiff::civil::date(2026, 12, 15);
        let at = ist_timestamp(date, Time::constant(11, 24, 31, 0));
        let moment = MarketMoment { at, date, time: Time::constant(11, 24, 31, 0), is_trading_day: true };
        assert_eq!(
            next_message_at(&moment, CandleLength::One),
            Some(ist_timestamp(date, Time::constant(11, 25, 1, 0)))
        );
        assert_eq!(
            next_message_at(&moment, CandleLength::Five),
            Some(ist_timestamp(date, Time::constant(11, 25, 1, 0)))
        );
        assert_eq!(
            next_message_at(&moment, CandleLength::Ten),
            Some(ist_timestamp(date, Time::constant(11, 25, 1, 0)))
        );
    }
}
