//! The Audit log tab (brief ALG-8c rule E1, PICK 70): every audit entry as it was written, newest first, with who,
//! what in words and its event name, its mode, its decision number and its details. Filters: one IST day or all days,
//! who, and the kind of event. Reading only: the entries are never changed or deleted (decision 0010).

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgExecutor, PgPool, Row};

/// Rows a page shows (rule A1, PICK 60).
pub const PAGE_ROWS: i64 = 100;

/// The kinds of the kind filter (rule E1) and the first word of their events' names.
pub const KINDS: [(&str, &[&str]); 7] = [
    ("messages", &["alert", "decision"]),
    ("runs", &["run", "paper", "new_orders", "everything"]),
    ("strategies", &["strategy", "strategy_alert", "strategy_script"]),
    ("accounts", &["client_account", "broker"]),
    ("market_data", &["market_data", "instrument", "instrument_list"]),
    ("alert_address", &["receiver", "certificate"]),
    ("app", &["app"]),
];

/// The filters (rule E1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    /// One IST day; today when left out.
    pub day: Option<Date>,
    /// Every day instead of one.
    #[serde(default)]
    pub all_days: bool,
    /// `operator` (You), `system` (the app) or `tradingview`; everyone when left out.
    pub who: Option<String>,
    /// One of [`KINDS`]; every kind when left out.
    pub kind: Option<String>,
    /// From 0.
    pub page: Option<u32>,
}

/// One audit entry as the tab shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AuditRow {
    pub audit_id: i64,
    pub at: Timestamp,
    /// `operator`, `system` or `tradingview`.
    pub actor: String,
    /// The stable event name, such as `broker.logged_in`.
    pub event: String,
    /// What happened in words; the event name when it has none.
    pub words: String,
    pub mode: String,
    pub decision_id: Option<i64>,
    /// As written; never a secret (the writers pass checked, redacted values only).
    pub details: Value,
}

/// The who chips' counts for the day and kind picked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct WhoCounts {
    pub all: i64,
    pub operator: i64,
    pub system: i64,
    pub tradingview: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AuditPage {
    /// The day shown; `None` for all days.
    pub day: Option<Date>,
    pub rows: Vec<AuditRow>,
    pub counts: WhoCounts,
    /// The entries the filters keep, on every page.
    pub total: i64,
    pub page: u32,
    pub page_rows: i64,
    /// When the first entry was written, for the day picker; `None` before any.
    pub first_at: Option<Timestamp>,
}

/// The time range of a day, or of all days.
pub type Range = Option<(Timestamp, Timestamp)>;

/// The prefixes of a kind; every event for an unknown or missing kind.
fn prefixes(kind: Option<&str>) -> Option<Vec<String>> {
    let (_, prefixes) = KINDS.iter().find(|(name, _)| Some(*name) == kind)?;
    Some(prefixes.iter().map(|prefix| (*prefix).to_owned()).collect())
}

/// One page of the tab, with the who counts.
pub async fn page(
    pool: &PgPool,
    query: &AuditQuery,
    day: Option<Date>,
    range: Range,
) -> Result<AuditPage, sqlx::Error> {
    let (from, to) = range.map_or((None, None), |(from, to)| (Some(from), Some(to)));
    let from = from.map(jiff_sqlx::Timestamp::from);
    let to = to.map(jiff_sqlx::Timestamp::from);
    let kinds = prefixes(query.kind.as_deref());
    let who = query.who.as_deref().filter(|who| matches!(*who, "operator" | "system" | "tradingview"));
    let page = query.page.unwrap_or(0);
    let rows = sqlx::query(
        "SELECT audit_id, at, actor::text AS actor, event, mode::text AS mode, decision_id, details FROM audit_event \
         WHERE ($1::timestamptz IS NULL OR at >= $1) AND ($2::timestamptz IS NULL OR at < $2) \
           AND ($3::text[] IS NULL OR split_part(event, '.', 1) = ANY($3)) \
           AND ($4::text IS NULL OR actor = $4::audit_actor) \
         ORDER BY at DESC, audit_id DESC LIMIT $5 OFFSET $6",
    )
    .bind(from)
    .bind(to)
    .bind(&kinds)
    .bind(who)
    .bind(PAGE_ROWS)
    .bind(i64::from(page) * PAGE_ROWS)
    .fetch_all(pool)
    .await?;
    let rows = rows.iter().map(audit_row).collect::<Result<Vec<_>, _>>()?;
    let (all, operator, system, tradingview): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE actor = 'operator'), count(*) FILTER (WHERE actor = 'system'), \
                count(*) FILTER (WHERE actor = 'tradingview') FROM audit_event \
         WHERE ($1::timestamptz IS NULL OR at >= $1) AND ($2::timestamptz IS NULL OR at < $2) \
           AND ($3::text[] IS NULL OR split_part(event, '.', 1) = ANY($3))",
    )
    .bind(from)
    .bind(to)
    .bind(&kinds)
    .fetch_one(pool)
    .await?;
    let total = match who {
        Some("operator") => operator,
        Some("system") => system,
        Some(_) => tradingview,
        None => all,
    };
    let first_at: Option<jiff_sqlx::Timestamp> =
        sqlx::query_scalar("SELECT min(at) FROM audit_event").fetch_one(pool).await?;
    let counts = WhoCounts { all, operator, system, tradingview };
    let first_at = first_at.map(jiff_sqlx::Timestamp::to_jiff);
    Ok(AuditPage { day, rows, counts, total, page, page_rows: PAGE_ROWS, first_at })
}

/// The audit entries that carry a decision number (the Event log's chain, rule C2).
pub async fn of_decision(executor: impl PgExecutor<'_>, decision_id: i64) -> Result<Vec<AuditRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT audit_id, at, actor::text AS actor, event, mode::text AS mode, decision_id, details FROM audit_event \
         WHERE decision_id = $1 ORDER BY at, audit_id",
    )
    .bind(decision_id)
    .fetch_all(executor)
    .await?;
    rows.iter().map(audit_row).collect()
}

fn audit_row(row: &sqlx::postgres::PgRow) -> Result<AuditRow, sqlx::Error> {
    let event: String = row.try_get("event")?;
    let details: Value = row.try_get("details")?;
    Ok(AuditRow {
        audit_id: row.try_get("audit_id")?,
        at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
        actor: row.try_get("actor")?,
        words: words(&event, &details),
        event,
        mode: row.try_get("mode")?,
        decision_id: row.try_get("decision_id")?,
        details,
    })
}

/// What an audit entry says, in words (rule E1): every event the app writes, with what it names; an event without
/// words shows its name.
pub fn words(event: &str, details: &Value) -> String {
    let text = |name: &str| details.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    let with = |words: &str, name: &str| {
        let named = text(name);
        if named.is_empty() { words.to_owned() } else { format!("{words}: {named}") }
    };
    match event {
        "app.start" => "App started".to_owned(),
        "app.stop" => "App stopped".to_owned(),
        "alert.received" => {
            let parts = [text("strategy"), text("instrument"), side_words(&text("side"))];
            format!(
                "Alert received: {}",
                parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
            )
        }
        "alert.rejected" => {
            let reason = text("reason").replace('_', " ");
            if reason.is_empty() { "Alert rejected".to_owned() } else { format!("Alert rejected: {reason}") }
        }
        "alert.duplicate" => "Alert ignored: the same candle again".to_owned(),
        "alert.older_candle" => "Alert ignored: an older candle".to_owned(),
        "alert.not_on_candles" => "Alert ignored: not on the strategy’s candles".to_owned(),
        "alert.candle_not_finished" => "Alert ignored: the candle had not finished".to_owned(),
        "alert.late" => "Alert ignored: late".to_owned(),
        "decision.recorded" => "Decision recorded".to_owned(),
        "run.started" => with("Run started", "label"),
        "run.modified" => with("Run settings changed", "label"),
        "run.paused" => with("Run paused", "label"),
        "run.resumed" => with("Run resumed", "label"),
        "run.stopped" => with("Run stopped", "label"),
        "run.positions_checked" => with("Positions checked", "label"),
        "everything.squared_off" => "Square off everything".to_owned(),
        "new_orders.stopped" => "New orders stopped".to_owned(),
        "new_orders.allowed" => "New orders allowed".to_owned(),
        "paper.money_set" => money_words("Paper money set", details),
        "paper.period_started" => money_words("New paper period", details),
        "strategy.added" => with("Strategy added", "name"),
        "strategy.changed" => with("Strategy changed", "strategy"),
        "strategy.retired" => with("Strategy retired", "strategy"),
        "strategy.used_again" => with("Strategy used again", "strategy"),
        "strategy.secret_made" => with("Secret code made", "strategy"),
        "strategy.secret_replaced" => with("New secret code", "strategy"),
        "strategy_alert.added" => format!("Alert mapping added: {} · {}", text("strategy"), text("instrument")),
        "strategy_alert.removed" => format!("Alert mapping removed: {} · {}", text("strategy"), text("instrument")),
        "strategy_script.added" => format!("Script copy added: {} {}", text("strategy"), text("version")),
        "client_account.added" => with("Client account added", "name"),
        "client_account.changed" => with("Client account changed", "name"),
        "client_account.keys_saved" => format!("{} key and secret saved in this computer’s key store", text("name")),
        "client_account.keys_removed" => {
            format!("{} key and secret removed from this computer’s key store", text("name"))
        }
        "client_account.unlinked" => with("Client account unlinked", "name"),
        "broker.logged_in" => with("Logged in to the broker", "name"),
        "broker.logged_out" => with("Logged out of the broker", "name"),
        "market_data.source_saved" => "Market Data source saved".to_owned(),
        "market_data.keys_saved" => "Market Data key and secret saved in this computer’s key store".to_owned(),
        "market_data.logged_in" => "Logged in to Market Data".to_owned(),
        "market_data.logged_out" => "Logged out of Market Data".to_owned(),
        "instrument.picked" => format!("Instrument picked: {} ({})", text("name"), text("exchange")),
        "instrument.unpicked" => format!("Instrument no longer picked: {} ({})", text("name"), text("exchange")),
        "receiver.address_changed" => "Alert address changed".to_owned(),
        "receiver.senders_changed" => "Allowed senders changed".to_owned(),
        "certificate.account_made" => "Let’s Encrypt account made".to_owned(),
        "certificate.got" => with("Certificate received", "domain"),
        other => other.to_owned(),
    }
}

/// "Long", "Short", "Flat"; as sent otherwise.
fn side_words(side: &str) -> String {
    match side {
        "long" => "Long".to_owned(),
        "short" => "Short".to_owned(),
        "flat" => "Flat".to_owned(),
        other => other.to_owned(),
    }
}

/// "Paper money set for CLIENT-04: ₹50,00,000.00".
fn money_words(words: &str, details: &Value) -> String {
    let account = details.get("account").and_then(Value::as_str).unwrap_or_default();
    let money = details.get("money").and_then(|money| match money {
        Value::String(text) => text.parse::<Decimal>().ok(),
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        _ => None,
    });
    match money {
        Some(money) => format!("{words} for {account}: {}", crate::accounts::words::rupees(money)),
        None => format!("{words} for {account}"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn e1_every_entry_says_what_happened_with_what_it_names() {
        let received =
            json!({"strategy": "ADC TF", "instrument": "NIFTY", "side": "long", "remote_addr": "52.89.214.238"});
        assert_eq!(words("alert.received", &received), "Alert received: ADC TF · NIFTY · Long");
        assert_eq!(words("decision.recorded", &json!({"action": "no_action"})), "Decision recorded");
        let login = json!({"name": "CLIENT-04", "purpose": "log_in", "client_code": "DEMO412"});
        assert_eq!(words("broker.logged_in", &login), "Logged in to the broker: CLIENT-04");
        assert_eq!(words("run.started", &json!({"label": "NIFTY ADC TF #1"})), "Run started: NIFTY ADC TF #1");
        let money = json!({"account": "CLIENT-04", "money": "20000000"});
        assert_eq!(words("paper.money_set", &money), "Paper money set for CLIENT-04: ₹2,00,00,000.00");
        let script = json!({"strategy": "EMA Band", "version": "2026-12-11.1"});
        assert_eq!(words("strategy_script.added", &script), "Script copy added: EMA Band 2026-12-11.1");
        let pick = json!({"name": "BANKNIFTY", "exchange": "NSE"});
        assert_eq!(words("instrument.picked", &pick), "Instrument picked: BANKNIFTY (NSE)");
        assert_eq!(words("alert.rejected", &json!({"reason": "wrong_secret"})), "Alert rejected: wrong secret");
    }

    #[test]
    fn e1_an_event_without_words_shows_its_name() {
        assert_eq!(words("something.new", &json!({})), "something.new");
    }

    #[test]
    fn e1_each_kind_names_the_events_it_covers_and_an_unknown_kind_covers_all() {
        assert_eq!(prefixes(Some("accounts")), Some(vec!["client_account".to_owned(), "broker".to_owned()]));
        assert_eq!(prefixes(Some("app")), Some(vec!["app".to_owned()]));
        assert_eq!(prefixes(Some("nothing")), None);
        assert_eq!(prefixes(None), None);
    }
}
