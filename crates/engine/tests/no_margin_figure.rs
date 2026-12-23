//! Trades without the broker's margin figure, through the whole engine against the pretend XTS and a throwaway database
//! (brief ALG-19; decision 0047; rules Y1 to Y7; addendum G.3, G.4): the pretend calculator refuses every question, as the
//! owner's broker's does since 2026-12-23. On paper an entry, a reverse, the 15:15 hedge and the 13:30 roll go ahead
//! without the check and block no paper money, a restart and Check positions keep "not known", and the next figure is
//! checked again. A live run does the same while the broker's margin available is read, and sends nothing without it; a
//! Sell leg the broker then refuses sells the Buy leg back and pauses the run. The clock is a test clock and the pretend
//! prices carry its time. Needs `just db-up`; `just test` loads APP_DB_PASSWORD and APP_DEMO_SECRET from .env.

mod support;

use std::time::Duration;

use engine::reporting::DayQuery;
use engine::reporting::chain::ChainStep;
use engine::runs::RunForm;
use fake_xts::{Call, Failure, Fills, MarginAnswer};
use rust_decimal::Decimal;

use support::days::{FRI, MON, NEXT_EXPIRY, TUE, ema_band, ema_band_closes, ten_minute_candle};
use support::live::LiveOrderRow;
use support::paper::Paper;
use support::{ist, monday, monday_at, wait_for_notice};

/// The reason the app gives for the pretend calculator's refusal: the words of the owner's broker on 2026-12-23.
const REFUSED: &str = "the broker refused the margin check: Request Failed (e-calculatemargin-0003)";

/// The margin of an opening as its order intent keeps it.
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct OpeningMargin {
    outcome: String,
    required: Option<String>,
    available: Option<String>,
    freed: Option<String>,
    detail: Option<String>,
}

async fn opening_margins(paper: &Paper) -> Vec<OpeningMargin> {
    sqlx::query_as(
        "SELECT outcome, margin_required::text AS required, margin_available::text AS available, \
                margin_freed::text AS freed, margin_detail AS detail \
           FROM order_intent WHERE step IN ('open_legs', 'buy_hedge') ORDER BY created_at, decision_id",
    )
    .fetch_all(&mut paper.app.db().await)
    .await
    .unwrap()
}

async fn newest_margin(paper: &Paper) -> OpeningMargin {
    opening_margins(paper).await.pop().expect("an opening")
}

#[tokio::test]
async fn y1_y2_y3_a_paper_run_opens_without_a_figure_blocks_nothing_and_the_next_figure_is_checked_again() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);

    // New strategy run says so before a start.
    let plan = paper.app.engine.runs().plan(&paper.form("NIFTY ADC TF #2")).await.unwrap();
    let margin = plan.will_do.iter().find(|line| line.key == "margin").expect("a margin line");
    let said = format!("Not known, {REFUSED}. A paper trade opens without it · ₹");
    assert!(margin.words.starts_with(&said) && margin.tone == "warn", "{margin:?}");

    let decision_id = paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    assert_eq!((card.status, card.margin_blocked, card.margin_not_known), ("following", Decimal::ZERO, true));
    let ledger = paper.app.engine.runs().published().ledgers.remove(0);
    assert_eq!((ledger.blocked, ledger.available), (Decimal::ZERO, ledger.balance), "nothing is taken off");
    let kept = newest_margin(&paper).await;
    assert_eq!(
        (kept.outcome.as_str(), kept.required.as_deref(), kept.detail.as_deref()),
        ("placed", None, Some(REFUSED))
    );

    // The event log, the decision's chain, Orders and Trade history each say it.
    let events = paper.app.engine.runs().detail(run_id).await.unwrap().events;
    let entering = events.iter().find(|line| line.event == "run.entering_long").expect("the entry's line");
    let words = format!("margin not known, {REFUSED}");
    assert_eq!(
        (entering.detail.as_deref(), entering.detail_tone),
        (Some(words.as_str()), Some("warn")),
        "{entering:?}"
    );
    let reporting = paper.app.engine.reporting();
    let chain = reporting.chain(decision_id).await.unwrap();
    let plan = chain.steps.iter().find_map(|step| if let ChainStep::Plan(plan) = step { Some(plan) } else { None });
    let plan = plan.expect("the opening's plan");
    assert_eq!(
        (plan.outcome.as_str(), plan.margin_required, plan.margin_detail.as_deref()),
        ("placed", None, Some(REFUSED))
    );
    let picked = DayQuery {
        account_id: paper.account_id,
        day: Some(monday()),
        decision_id: Some(decision_id),
        ..DayQuery::default()
    };
    let decision = reporting.orders(&picked).await.unwrap().decision.expect("the picked decision");
    assert!(decision.margin_not_known && decision.margin_required.is_none(), "{decision:?}");
    let entry = reporting.trade_detail(paper.account_id, run_id, 1).await.unwrap().steps.remove(0);
    assert!(entry.margin_not_known && entry.margin.is_none(), "{entry:?}");

    // Y1: the calculator works again, so the next opening is checked and blocks its margin. The legs it closes free none.
    paper.fake.set_margin_answer(MarginAnswer::Normal);
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Short", "Long", "11:24").await;
    let card = paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;
    assert!(card.margin_blocked > Decimal::ZERO && !card.margin_not_known, "{card:#?}");
    let kept = newest_margin(&paper).await;
    assert_eq!((kept.outcome.as_str(), kept.detail.as_deref()), ("placed", None));
    assert_eq!(kept.required.as_deref().map(str::parse), Some(Ok(card.margin_blocked)));
    assert_eq!(kept.freed.as_deref().map(str::parse), Some(Ok(Decimal::ZERO)));
    assert_eq!(paper.fake.interactive_stats().order_calls, 0, "a paper run sends nothing to the broker");
    paper.stop().await;
}

#[tokio::test]
async fn y2_a_calculator_that_is_too_slow_or_refuses_the_contract_holds_neither_an_entry_nor_a_reverse_back() {
    let paper = Paper::start().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    let run_id = paper.start_run().await;
    paper.fake.fail_next(Call::Margin, Failure::Delay(Duration::from_secs(4)), 1);
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;
    let kept = newest_margin(&paper).await;
    assert_eq!(kept.detail.as_deref(), Some("the broker’s margin calculator did not answer within 3 seconds"));

    paper.fake.set_margin_answer(MarginAnswer::Refused);
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Short", "Long", "11:24").await;
    let card = paper.wait_card(run_id, "Short on paper", |card| card.state == "short").await;
    assert_eq!((card.margin_blocked, card.margin_not_known), (Decimal::ZERO, true));
    let kept = newest_margin(&paper).await;
    let refused = Some("the broker refused the margin check: Order not allowed in this contract");
    assert_eq!((kept.outcome.as_str(), kept.required, kept.detail.as_deref()), ("placed", None, refused));
    paper.stop().await;
}

#[tokio::test]
async fn y2_the_15_15_hedge_and_the_13_30_roll_go_ahead_without_a_figure() {
    // The plan's expiry week (p.17-18): Long in the 15 Dec expiry from Friday 15:05, a hedge over the weekend and one on
    // Monday night, and on Tuesday, expiry day, the 13:30 roll into 22 Dec.
    let paper = Paper::start_on(FRI, ema_band()).await;
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);
    paper.prices_at(ist(FRI, 15, 0, 0)).await;
    let form = RunForm { alert_after_secs: 11 * 60, square_off_after_secs: 30 * 60, ..paper.form("NIFTY EMA Band #1") };
    let run_id = paper.start_run_with(form).await;
    for day in [FRI, MON, TUE] {
        if day != FRI {
            paper.morning(day).await;
        }
        let closes = ema_band_closes()
            .into_iter()
            .filter(|&close| close != (15, 30) && (day != FRI || close >= (15, 5)) && (day != TUE || close < (13, 30)));
        for close in closes {
            paper.prices_at(ist(day, close.0, close.1, 0)).await;
            let decision_id = paper.post_on(day, "Long", "Flat", (FRI, "09:15"), &ten_minute_candle(close)).await;
            paper.settle(run_id, decision_id).await;
        }
        let hedged = paper.card(run_id).positions.iter().any(|line| line.kind == "hedge" && !line.waiting);
        assert_eq!(hedged, day != TUE, "{day}: a hedge is held from 15:15 and sold the next morning");
    }
    paper.prices_at(ist(TUE, 13, 30, 0)).await;
    let card = paper
        .wait_card(run_id, "Long in 22 Dec after the roll", |card| {
            let rolled = |line: &engine::runs::PositionLine| line.expiry == NEXT_EXPIRY && line.average_price.is_some();
            card.state == "long" && card.decision_id.is_none() && card.positions.iter().all(rolled)
        })
        .await;
    assert_eq!((card.status, card.margin_blocked, card.margin_not_known), ("following", Decimal::ZERO, true));
    let kept = opening_margins(&paper).await;
    assert_eq!(kept.len(), 4, "the entry, two hedges and the roll: {kept:#?}");
    for margin in &kept {
        let shown = (margin.outcome.as_str(), margin.required.as_deref(), margin.detail.as_deref());
        assert_eq!(shown, ("placed", None, Some(REFUSED)));
    }
    paper.stop().await;
}

#[tokio::test]
async fn y3_a_restart_and_check_positions_keep_a_position_whose_margin_is_not_known() {
    let paper = Paper::start().await;
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);
    paper.prices_at(monday_at(15, 13, 5)).await;
    let run_id = paper.start_run().await;
    paper.post_side("Long", "15:12").await;
    paper.wait_card(run_id, "Long on paper", |card| card.state == "long").await;

    // The hedge's buy order waits for an ask when the app stops, so the run needs attention when it is back.
    paper.fake.set_asks(false);
    paper.prices_at(monday_at(15, 14, 5)).await;
    paper.post_held("Long", "Flat", "15:12", "15:13").await;
    paper.prices_at(monday_at(15, 15, 0)).await;
    paper.wait_orders(run_id, 3).await;
    let paper = paper.restart().await;
    let card = paper.wait_card_quietly(run_id, "needs attention", |card| card.attention.is_some()).await;
    assert_eq!((card.margin_blocked, card.margin_not_known), (Decimal::ZERO, true), "the restart keeps it");

    // Check positions finds both legs on the paper ledger and takes them, as it takes a position with a figure.
    let runs = paper.app.engine.runs();
    let check = runs.check_positions(run_id).await.unwrap();
    assert_eq!((check.ledger_holds, check.can_take, check.cannot_take.as_deref()), ("whole_position", true, None));
    runs.take_position(run_id).await.unwrap();
    let card = paper.wait_card_quietly(run_id, "taken and paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.margin_blocked, card.margin_not_known), ("long", Decimal::ZERO, true));
    paper.stop().await;
}

async fn live_paper() -> Paper {
    let paper = Paper::start().await;
    paper.go_live().await;
    paper.prices_at(monday_at(11, 24, 5)).await;
    paper
}

#[tokio::test]
async fn y2_y5_a_live_run_trades_without_a_figure_but_not_without_the_brokers_margin_available() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let mut events = paper.app.engine.subscribe();
    // Y5: neither the calculator's figure nor the margin available comes: nothing is sent and the run pauses.
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);
    paper.fake.set_net_margin_available(Some("unreadable"));
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused", |card| card.status == "paused").await;
    assert_eq!((card.state, card.status_reason), ("flat", Some("margin_not_checked")));
    let notice = wait_for_notice(&mut events, "Margin could not be checked").await;
    let (why, after) =
        ("The broker’s net margin available could not be read: ", "Nothing was sent and the run is paused.");
    assert!(notice.text.starts_with(why) && notice.text.ends_with(after), "{notice:?}");
    assert_eq!(paper.fake.interactive_stats().order_calls, 0, "nothing was sent");

    // Y2: the margin available is read again; the calculator still gives no figure and both legs go out.
    paper.fake.set_net_margin_available(Some("342118.50"));
    let plan = paper.app.engine.runs().plan(&paper.live_form("NIFTY live #2")).await.unwrap();
    let margin = plan.will_do.iter().find(|line| line.key == "margin").expect("a margin line");
    let said = format!(
        "Not known, {REFUSED}. A live trade goes out without it; the broker checks each order itself · ₹3,42,118.50 \
         available at the broker"
    );
    assert_eq!((margin.words.as_str(), margin.tone), (said.as_str(), "warn"));
    paper.app.engine.runs().resume(run_id).await.unwrap();
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Long", "Long", "11:24").await;
    let card = paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;
    assert!(card.margin_not_known && card.status == "following", "{card:#?}");
    let legs: Vec<_> = paper.live_orders(run_id).await.iter().map(|o| (o.side.clone(), o.filled_units)).collect();
    assert_eq!(legs, [("buy".to_owned(), 65), ("sell".to_owned(), 65)]);
    let kept = newest_margin(&paper).await;
    let shown = (kept.outcome.as_str(), kept.required.as_deref(), kept.available.as_deref(), kept.detail.as_deref());
    assert_eq!(shown, ("placed", None, Some("342118.50"), Some(REFUSED)));
    paper.stop().await;
}

#[tokio::test]
async fn y4_a_sell_leg_the_broker_refuses_sells_the_buy_leg_back_and_pauses_the_run() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    let mut events = paper.app.engine.subscribe();
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);
    paper.fake.set_fills(Fills::RejectShorts("RMS: Margin Exceeds, Required 1,24,300.00"));
    paper.post_side("Long", "11:23").await;
    let card = paper.wait_card(run_id, "paused and flat", |card| card.status == "paused" && card.state == "flat").await;
    assert_eq!((card.status_reason, card.positions.len()), (Some("order_failed"), 0), "{card:#?}");
    let orders = paper.live_orders(run_id).await;
    let sent: Vec<_> = orders.iter().map(|order| (LiveOrderRow::leg(order), order.state.as_deref())).collect();
    assert_eq!(
        sent,
        [
            (("buy", "call", 1), Some("filled")),
            (("sell", "put", 1), Some("rejected")),
            (("sell", "call", 1), Some("filled"))
        ],
        "the refused put is not sent again"
    );
    let notice = wait_for_notice(&mut events, "entry failed").await;
    assert!(notice.title.contains("LIVE, CLIENT-04") && notice.text.contains("RMS: Margin Exceeds"), "{notice:?}");

    // It waits for Resume: the next message sends nothing.
    paper.prices_at(monday_at(11, 25, 5)).await;
    let decision_id = paper.post_side_after("Long", "Long", "11:24").await;
    assert_eq!(paper.settle(run_id, decision_id).await.0, "no_action");
    assert_eq!(paper.live_orders(run_id).await.len(), 3);
    paper.stop().await;
}

#[tokio::test]
async fn y7_a_live_reverse_goes_ahead_when_what_its_closing_legs_free_is_not_known() {
    let paper = live_paper().await;
    let run_id = paper.start_live_run(paper.live_form("NIFTY ADC TF live")).await;
    paper.fake.set_margin_answer(MarginAnswer::RequestFailed);
    paper.post_side("Long", "11:23").await;
    paper.wait_card(run_id, "Long at the broker", |card| card.state == "long").await;

    // The calculator works again, and says more than the broker has available now, with the Long legs still held.
    paper.fake.set_margin_answer(MarginAnswer::Normal);
    paper.fake.set_net_margin_available(Some("50000.00"));
    paper.prices_at(monday_at(11, 25, 5)).await;
    paper.post_side_after("Short", "Long", "11:24").await;
    let card = paper.wait_card(run_id, "Short at the broker", |card| card.state == "short").await;
    assert!(!card.margin_not_known, "the new legs have a figure");
    let kept = newest_margin(&paper).await;
    assert_eq!((kept.outcome.as_str(), kept.available.as_deref(), kept.freed), ("placed", Some("50000.00"), None));
    let detail = kept.detail.expect("why it was not checked");
    let words = "₹50,000.00 available, but what the legs it closes free is not known";
    assert!(kept.required.is_some() && detail.ends_with(words), "{detail}");
    paper.stop().await;
}
