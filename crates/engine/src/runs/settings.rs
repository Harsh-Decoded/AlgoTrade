//! A strategy run's settings (plan p.23; brief ALG-8 A2 to A10, PICKs 1 to 6; brief ALG-9 B1, B3, B9): what the New
//! strategy run and Modify forms send, how each field is checked, and the settings a run keeps.

use std::collections::BTreeMap;

use domain::hedge::{HedgeMode, HedgeSettings};
use domain::instruments::{Exchange, InstrumentKey};
use domain::live::{LiveOrderType, LiveOrders, check_limit_room, check_retries_at_best, check_retry_after};
use domain::risk::MaxLoss;
use domain::run_settings::{
    RunLabel, SettingError, check_hedge_distance, check_hedge_times, check_lots, check_max_loss, check_timed_action,
};
use domain::start::StartSetting;
use domain::strategy::{CandleLength, check_watch_times};
use domain::watch::WatchSettings;
use jiff::civil::Time;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::platform::config::TradingMode;

/// The settings a run keeps (strategy_run), with the names of what it refers to for the screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSettings {
    pub run_id: Uuid,
    pub run_number: i32,
    pub label: String,
    pub strategy_id: Uuid,
    pub strategy_name: String,
    pub candle: CandleLength,
    pub alert_row_id: Uuid,
    pub instrument: InstrumentKey,
    pub account_id: Uuid,
    pub account_name: String,
    pub lots: u32,
    pub max_loss: Option<MaxLoss>,
    pub start: StartSetting,
    pub watch: WatchSettings,
    pub hedge: HedgeSettings,
    pub roll_at: Time,
    /// Paper or Live (brief ALG-9 B1); changed only by Modify, which squares off first (B4).
    pub mode: TradingMode,
    /// How a live run's orders go to the broker (B9); a paper run keeps the defaults, which Modify to Live shows.
    pub live_orders: LiveOrders,
    /// When the run started in its mode: a change of mode starts it again (B5).
    pub started_at: Timestamp,
    pub stopped_at: Option<Timestamp>,
}

/// The settings the forms send (New strategy run: all of them; Modify: the account, strategy and instrument are
/// ignored, rule F2). Numbers come as typed, so a field the person got wrong is answered next to it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunForm {
    pub label: String,
    /// `None` until a strategy is chosen: the window sends null, and the panel says to choose one.
    pub strategy_id: Option<Uuid>,
    pub exchange: String,
    pub instrument: String,
    /// `None` until a client account is chosen, as for the strategy.
    pub account_id: Option<Uuid>,
    pub lots: String,
    /// Empty for no limit.
    pub max_loss: String,
    /// `enter_at_once` (On) or `wait_for_new_side` (Off).
    pub start_setting: String,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
    pub hedge_on: bool,
    pub hedge_distance: String,
    /// "15:15".
    pub hedge_buy_at: String,
    pub hedge_sell_at: String,
    pub roll_at: String,
    /// `paper` (the default) or `live` (brief ALG-9 B1).
    #[serde(default = "paper_text")]
    pub mode: String,
    /// Live orders (B9), read only for a live run: `limit` or `market`, the room in % as typed, the retry wait in
    /// seconds and the tries at the best price.
    #[serde(default = "limit_text")]
    pub live_order_type: String,
    #[serde(default = "one_text")]
    pub live_limit_room: String,
    #[serde(default = "default_retry_after")]
    pub live_retry_after_secs: i64,
    #[serde(default = "default_retries_at_best")]
    pub live_retries_at_best: i64,
}

fn paper_text() -> String {
    TradingMode::Paper.as_str().to_owned()
}

fn limit_text() -> String {
    LiveOrderType::Limit.as_str().to_owned()
}

fn one_text() -> String {
    "1".to_owned()
}

fn default_retry_after() -> i64 {
    LiveOrders::default().retry_after_secs.into()
}

fn default_retries_at_best() -> i64 {
    LiveOrders::default().retries_at_best.into()
}

/// The checked settings of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedForm {
    pub label: RunLabel,
    pub strategy_id: Uuid,
    pub instrument: InstrumentKey,
    pub account_id: Uuid,
    pub lots: u32,
    pub max_loss: Option<MaxLoss>,
    pub start: StartSetting,
    pub watch: WatchSettings,
    pub hedge: HedgeSettings,
    pub roll_at: Time,
    pub mode: TradingMode,
    pub live_orders: LiveOrders,
}

/// What is wrong with a form, field by field, in the words shown next to each field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FieldErrors(pub BTreeMap<&'static str, String>);

impl FieldErrors {
    pub fn add(&mut self, field: &'static str, message: impl Into<String>) {
        self.0.entry(field).or_insert_with(|| message.into());
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Checks every field (rules A4 to A10). `candle` is the strategy's candle length, for the missing-signal limits
/// (rule A7); the label's uniqueness and the references are checked by the service.
pub fn check_form(form: &RunForm, candle: CandleLength) -> Result<CheckedForm, FieldErrors> {
    let mut errors = FieldErrors::default();
    let mut note = |field: &'static str, error: SettingError| errors.add(field, error.to_string());
    let label = RunLabel::parse(&form.label).map_err(|e| note("label", e)).ok();
    let lots = parse_lots(&form.lots).map_err(|e| note("lots", e)).ok();
    let max_loss = parse_rupees(&form.max_loss).and_then(check_max_loss).map_err(|e| note("max_loss", e)).ok();
    let distance = parse_distance(&form.hedge_distance).map_err(|e| note("hedge_distance", e)).ok();
    let mut time = |field: &'static str, text: &str| {
        parse_minute(text)
            .ok_or(SettingError::TimedAction)
            .and_then(check_timed_action)
            .map_err(|e| note(field, e))
            .ok()
    };
    let buy_at = time("hedge_buy_at", &form.hedge_buy_at);
    let sell_at = time("hedge_sell_at", &form.hedge_sell_at);
    let roll_at = time("roll_at", &form.roll_at);
    if let (Some(buy_at), Some(sell_at)) = (buy_at, sell_at)
        && let Err(e) = check_hedge_times(buy_at, sell_at)
    {
        note("hedge_buy_at", e);
    }
    let start = StartSetting::parse(&form.start_setting);
    if start.is_none() {
        errors.add("start_setting", "Choose On or Off.");
    }
    let instrument = form_instrument(form);
    if instrument.is_none() {
        errors.add("instrument", "Choose an instrument.");
    }
    if form.strategy_id.is_none() {
        errors.add("strategy_id", "Choose a strategy.");
    }
    if form.account_id.is_none() {
        errors.add("account_id", "Choose a client account.");
    }
    let watch = WatchSettings {
        alert_after: SignedDuration::from_secs(form.alert_after_secs),
        square_off_after: SignedDuration::from_secs(form.square_off_after_secs),
    };
    if let Err(e) = check_watch_times(candle, &watch) {
        errors.add("alert_after_secs", e.to_string());
    }
    let mode = TradingMode::parse(&form.mode);
    if mode.is_none() {
        errors.add("mode", "Choose Paper or Live.");
    }
    let live_orders = match mode {
        Some(TradingMode::Live) => check_live_orders(form, &mut errors),
        _ => Some(LiveOrders::default()),
    };
    let chosen = form.strategy_id.zip(form.account_id);
    let modes = mode.zip(live_orders);
    match (label, lots, max_loss, distance, buy_at, sell_at, roll_at, start, instrument, chosen, modes) {
        (
            Some(label),
            Some(lots),
            Some(max_loss),
            Some(distance),
            Some(buy_at),
            Some(sell_at),
            Some(roll_at),
            Some(start),
            Some(instrument),
            Some((strategy_id, account_id)),
            Some((mode, live_orders)),
        ) if errors.is_empty() => Ok(CheckedForm {
            label,
            strategy_id,
            instrument,
            account_id,
            lots,
            max_loss,
            start,
            watch,
            hedge: HedgeSettings {
                mode: if form.hedge_on { HedgeMode::On } else { HedgeMode::Off },
                distance_percent: distance,
                buy_at,
                sell_at,
            },
            roll_at,
            mode,
            live_orders,
        }),
        _ => Err(errors),
    }
}

/// The form's live orders when every field is right (the New strategy run panel's words).
pub fn form_live_orders(form: &RunForm) -> Option<LiveOrders> {
    check_live_orders(form, &mut FieldErrors::default())
}

/// B9 (PICK 115): a live run's order settings, each wrong one answered next to its field.
fn check_live_orders(form: &RunForm, errors: &mut FieldErrors) -> Option<LiveOrders> {
    let order_type = LiveOrderType::parse(&form.live_order_type);
    if order_type.is_none() {
        errors.add("live_order_type", "Choose Limit or Market.");
    }
    let room = form
        .live_limit_room
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse::<Decimal>()
        .map_err(|_| domain::live::LiveSettingError::LimitRoom)
        .and_then(check_limit_room)
        .map_err(|e| errors.add("live_limit_room", e.to_string()))
        .ok();
    let retry_after = check_retry_after(form.live_retry_after_secs)
        .map_err(|e| errors.add("live_retry_after_secs", e.to_string()))
        .ok();
    let retries = check_retries_at_best(form.live_retries_at_best)
        .map_err(|e| errors.add("live_retries_at_best", e.to_string()))
        .ok();
    Some(LiveOrders {
        order_type: order_type?,
        limit_room_percent: room?,
        retry_after_secs: retry_after?,
        retries_at_best: retries?,
    })
}

/// The quantity as typed: whole lots, "1,000" allowed (rule A4).
pub fn parse_lots(text: &str) -> Result<u32, SettingError> {
    text.trim().replace(',', "").parse::<i64>().map_err(|_| SettingError::Lots).and_then(check_lots)
}

/// The hedge distance as typed: "3", "3.0" or "3 %" (rule A2).
pub fn parse_distance(text: &str) -> Result<Decimal, SettingError> {
    text.trim()
        .trim_end_matches('%')
        .trim()
        .parse::<Decimal>()
        .map_err(|_| SettingError::HedgeDistance)
        .and_then(check_hedge_distance)
}

/// The form's instrument, when its exchange and name are given.
pub fn form_instrument(form: &RunForm) -> Option<InstrumentKey> {
    let exchange = match form.exchange.as_str() {
        "NSE" => Exchange::Nse,
        "BSE" => Exchange::Bse,
        _ => return None,
    };
    let name = form.instrument.trim();
    (!name.is_empty()).then(|| InstrumentKey::new(exchange, name))
}

/// Modify's checked settings, kept with the run's record until it has squared off (rule F2), so a restart in between
/// loses nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSettings {
    pub label: String,
    pub lots: u32,
    pub max_loss: Option<Decimal>,
    pub start_setting: String,
    pub alert_after_secs: i64,
    pub square_off_after_secs: i64,
    pub hedge_on: bool,
    pub hedge_distance: Decimal,
    pub hedge_buy_at: String,
    pub hedge_sell_at: String,
    pub roll_at: String,
    /// Brief ALG-9 B4, B9: the mode and live orders after the square-off.
    #[serde(default = "paper_text")]
    pub mode: String,
    #[serde(default = "limit_text")]
    pub live_order_type: String,
    #[serde(default = "Decimal::default")]
    pub live_limit_room_pct: Decimal,
    #[serde(default)]
    pub live_retry_after_secs: u32,
    #[serde(default)]
    pub live_retries_at_best: u32,
}

impl PendingSettings {
    pub fn of(checked: &CheckedForm) -> Self {
        Self {
            label: checked.label.as_str().to_owned(),
            lots: checked.lots,
            max_loss: checked.max_loss.map(MaxLoss::rupees),
            start_setting: checked.start.as_str().to_owned(),
            alert_after_secs: checked.watch.alert_after.as_secs(),
            square_off_after_secs: checked.watch.square_off_after.as_secs(),
            hedge_on: checked.hedge.mode == HedgeMode::On,
            hedge_distance: checked.hedge.distance_percent,
            hedge_buy_at: minute_text(checked.hedge.buy_at),
            hedge_sell_at: minute_text(checked.hedge.sell_at),
            roll_at: minute_text(checked.roll_at),
            mode: checked.mode.as_str().to_owned(),
            live_order_type: checked.live_orders.order_type.as_str().to_owned(),
            live_limit_room_pct: checked.live_orders.limit_room_percent,
            live_retry_after_secs: checked.live_orders.retry_after_secs,
            live_retries_at_best: checked.live_orders.retries_at_best,
        }
    }

    /// The mode after the square-off; `None` if it cannot be read back.
    pub fn mode(&self) -> Option<TradingMode> {
        TradingMode::parse(&self.mode)
    }

    /// The run's settings with these applied and the new start; `None` if a saved value cannot be read back.
    pub fn applied_to(&self, settings: &RunSettings, started_at: Timestamp) -> Option<RunSettings> {
        let max_loss = match self.max_loss {
            None => None,
            Some(rupees) => Some(MaxLoss::new(rupees).ok()?),
        };
        let mode = self.mode()?;
        let live_orders = match mode {
            TradingMode::Paper => LiveOrders::default(),
            TradingMode::Live => LiveOrders {
                order_type: LiveOrderType::parse(&self.live_order_type)?,
                limit_room_percent: check_limit_room(self.live_limit_room_pct).ok()?,
                retry_after_secs: check_retry_after(self.live_retry_after_secs.into()).ok()?,
                retries_at_best: check_retries_at_best(self.live_retries_at_best.into()).ok()?,
            },
        };
        Some(RunSettings {
            label: self.label.clone(),
            lots: self.lots,
            max_loss,
            start: StartSetting::parse(&self.start_setting)?,
            watch: WatchSettings {
                alert_after: SignedDuration::from_secs(self.alert_after_secs),
                square_off_after: SignedDuration::from_secs(self.square_off_after_secs),
            },
            hedge: HedgeSettings {
                mode: if self.hedge_on { HedgeMode::On } else { HedgeMode::Off },
                distance_percent: self.hedge_distance,
                buy_at: parse_minute(&self.hedge_buy_at)?,
                sell_at: parse_minute(&self.hedge_sell_at)?,
            },
            roll_at: parse_minute(&self.roll_at)?,
            mode,
            live_orders,
            started_at,
            ..settings.clone()
        })
    }
}

/// Whole rupees as typed, with or without "₹" and Indian or plain digit grouping; empty is no limit.
fn parse_rupees(text: &str) -> Result<Option<Decimal>, SettingError> {
    let digits: String = text.trim().trim_start_matches('₹').chars().filter(|c| *c != ',' && *c != ' ').collect();
    if digits.is_empty() {
        return Ok(None);
    }
    digits.parse::<Decimal>().map(Some).map_err(|_| SettingError::MaxLoss)
}

/// "15:15" as a time of day; seconds are not taken (whole minutes, PICK 4).
pub fn parse_minute(text: &str) -> Option<Time> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let hours: i8 = hours.parse().ok()?;
    let minutes: i8 = minutes.parse().ok()?;
    Time::new(hours, minutes, 0, 0).ok()
}

/// "15:15", as the forms show a time.
pub fn minute_text(time: Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

#[cfg(test)]
mod tests {
    use jiff::civil::time;
    use rust_decimal_macros::dec;

    use super::*;

    fn plan_form() -> RunForm {
        RunForm {
            label: "NIFTY ADC TF #1".to_owned(),
            strategy_id: Some(Uuid::nil()),
            exchange: "NSE".to_owned(),
            instrument: "NIFTY".to_owned(),
            account_id: Some(Uuid::nil()),
            lots: "77".to_owned(),
            max_loss: "₹1,50,000".to_owned(),
            start_setting: "enter_at_once".to_owned(),
            alert_after_secs: 90,
            square_off_after_secs: 300,
            hedge_on: true,
            hedge_distance: "3".to_owned(),
            hedge_buy_at: "15:15".to_owned(),
            hedge_sell_at: "09:16".to_owned(),
            roll_at: "13:30".to_owned(),
            mode: "paper".to_owned(),
            live_order_type: "limit".to_owned(),
            live_limit_room: "1".to_owned(),
            live_retry_after_secs: 10,
            live_retries_at_best: 1,
        }
    }

    #[test]
    fn a2_the_plans_settings_pass() {
        let checked = check_form(&plan_form(), CandleLength::One).unwrap();
        assert_eq!(checked.lots, 77);
        assert_eq!(checked.max_loss.map(MaxLoss::rupees), Some(dec!(150000)));
        assert_eq!(checked.hedge.distance_percent, dec!(3));
        assert_eq!(
            (checked.hedge.buy_at, checked.hedge.sell_at, checked.roll_at),
            (time(15, 15, 0, 0), time(9, 16, 0, 0), time(13, 30, 0, 0))
        );
        assert_eq!(checked.start, StartSetting::EnterAtOnce);
    }

    /// The form as the window sends it before a client account and a strategy are chosen: it is read (the New strategy
    /// run panel's "invalid args `form` for command `run_plan`" of 2026-12-17), and each is asked for next to its field.
    #[test]
    fn a9_a11_a_form_without_a_client_account_or_strategy_is_read_and_each_is_asked_for() {
        let mut sent = plan_form_json();
        sent["strategy_id"] = serde_json::Value::Null;
        sent["account_id"] = serde_json::Value::Null;
        let form: RunForm = serde_json::from_value(sent).unwrap();
        let errors = check_form(&form, CandleLength::One).unwrap_err().0;
        assert_eq!(errors.get("strategy_id").map(String::as_str), Some("Choose a strategy."));
        assert_eq!(errors.get("account_id").map(String::as_str), Some("Choose a client account."));
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    /// The plan's form as the window sends it (snake_case JSON, ids as text).
    fn plan_form_json() -> serde_json::Value {
        serde_json::json!({
            "label": "NIFTY ADC TF #1",
            "strategy_id": "6f1b9a52-3c1d-4e0a-9f55-2d7c8e4b1a01",
            "exchange": "NSE",
            "instrument": "NIFTY",
            "account_id": "0b7e4c2d-8a19-4f63-b5d0-91e2c3f4a5b6",
            "lots": "77",
            "max_loss": "₹1,50,000",
            "start_setting": "enter_at_once",
            "alert_after_secs": 90,
            "square_off_after_secs": 300,
            "hedge_on": true,
            "hedge_distance": "3",
            "hedge_buy_at": "15:15",
            "hedge_sell_at": "09:16",
            "roll_at": "13:30"
        })
    }

    #[test]
    fn a2_the_form_the_window_sends_is_read_with_its_ids() {
        let form: RunForm = serde_json::from_value(plan_form_json()).unwrap();
        let checked = check_form(&form, CandleLength::One).unwrap();
        assert_eq!(checked.strategy_id.to_string(), "6f1b9a52-3c1d-4e0a-9f55-2d7c8e4b1a01");
        assert_eq!(checked.account_id.to_string(), "0b7e4c2d-8a19-4f63-b5d0-91e2c3f4a5b6");
    }

    #[test]
    fn a4_to_a10_each_wrong_field_is_answered_next_to_it() {
        let mut form = plan_form();
        form.label = "NIFTY/1".to_owned();
        form.lots = "0".to_owned();
        form.max_loss = "1500.50".to_owned();
        form.hedge_distance = "12".to_owned();
        form.hedge_buy_at = "09:00".to_owned();
        form.roll_at = "13:30:15".to_owned();
        form.alert_after_secs = 30;
        let errors = check_form(&form, CandleLength::One).unwrap_err().0;
        for field in ["label", "lots", "max_loss", "hedge_distance", "hedge_buy_at", "roll_at", "alert_after_secs"] {
            assert!(errors.contains_key(field), "{field}: {errors:?}");
        }
    }

    #[test]
    fn b1_a_form_without_a_mode_is_paper_with_the_default_live_orders() {
        let form: RunForm = serde_json::from_value(plan_form_json()).unwrap();
        let checked = check_form(&form, CandleLength::One).unwrap();
        assert_eq!((checked.mode, checked.live_orders), (TradingMode::Paper, LiveOrders::default()));
    }

    #[test]
    fn b9_a_live_forms_orders_are_checked_and_a_paper_forms_are_not() {
        let mut form = plan_form();
        form.mode = "live".to_owned();
        form.live_order_type = "market".to_owned();
        form.live_limit_room = "2.5 %".to_owned();
        form.live_retry_after_secs = 15;
        form.live_retries_at_best = 0;
        let checked = check_form(&form, CandleLength::One).unwrap();
        assert_eq!(checked.mode, TradingMode::Live);
        let expected = LiveOrders {
            order_type: LiveOrderType::Market,
            limit_room_percent: dec!(2.5),
            retry_after_secs: 15,
            retries_at_best: 0,
        };
        assert_eq!(checked.live_orders, expected);
        form.live_order_type = "stop".to_owned();
        form.live_limit_room = "5.05".to_owned();
        form.live_retry_after_secs = 4;
        form.live_retries_at_best = 6;
        let errors = check_form(&form, CandleLength::One).unwrap_err().0;
        for field in ["live_order_type", "live_limit_room", "live_retry_after_secs", "live_retries_at_best"] {
            assert!(errors.contains_key(field), "{field}: {errors:?}");
        }
        form.mode = "paper".to_owned();
        assert_eq!(check_form(&form, CandleLength::One).unwrap().live_orders, LiveOrders::default());
        form.mode = "real".to_owned();
        assert!(check_form(&form, CandleLength::One).unwrap_err().0.contains_key("mode"));
    }

    #[test]
    fn b4_modifys_pending_mode_and_live_orders_are_applied_after_the_square_off() {
        let mut form = plan_form();
        form.mode = "live".to_owned();
        form.live_retries_at_best = 3;
        let checked = check_form(&form, CandleLength::One).unwrap();
        let pending = PendingSettings::of(&checked);
        let saved: PendingSettings = serde_json::from_value(serde_json::to_value(&pending).unwrap()).unwrap();
        let settings = RunSettings {
            run_id: Uuid::nil(),
            run_number: 12,
            label: "NIFTY ADC TF #1".to_owned(),
            strategy_id: Uuid::nil(),
            strategy_name: "ADC TF".to_owned(),
            candle: CandleLength::One,
            alert_row_id: Uuid::nil(),
            instrument: InstrumentKey::new(Exchange::Nse, "NIFTY"),
            account_id: Uuid::nil(),
            account_name: "CLIENT-04".to_owned(),
            lots: 77,
            max_loss: None,
            start: StartSetting::EnterAtOnce,
            watch: checked.watch,
            hedge: checked.hedge,
            roll_at: checked.roll_at,
            mode: TradingMode::Paper,
            live_orders: LiveOrders::default(),
            started_at: Timestamp::UNIX_EPOCH,
            stopped_at: None,
        };
        let after = saved.applied_to(&settings, Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(after.mode, TradingMode::Live);
        assert_eq!(after.live_orders.retries_at_best, 3);
    }

    #[test]
    fn a5_an_empty_max_loss_is_no_limit_and_a8_the_hedge_is_bought_after_its_sale() {
        let mut form = plan_form();
        form.max_loss = String::new();
        assert_eq!(check_form(&form, CandleLength::One).unwrap().max_loss, None);
        form.hedge_buy_at = "09:16".to_owned();
        form.hedge_sell_at = "15:15".to_owned();
        let errors = check_form(&form, CandleLength::One).unwrap_err().0;
        assert_eq!(
            errors.get("hedge_buy_at").map(String::as_str),
            Some("The hedge buy time must be later than its sell time.")
        );
    }
}
