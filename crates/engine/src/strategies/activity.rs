//! What the Strategies screen reads about the strategies' messages and history (brief ALG-7 rules C4, C10, D2-D4, E4):
//! each alert row's last accepted message and today's counts, the instruments messages named without a row, the
//! script version the messages name, the instrument list to add rows from, and each strategy's history from the audit
//! log. Reads only.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::Date;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use domain::instruments::{Exchange, UnderlyingKind};

/// The most history lines read per strategy.
const HISTORY_LINES: i64 = 30;
/// The most messages that were not followed listed per alert row.
const NOT_FOLLOWED_LINES: i64 = 5;

/// An alert row's last accepted message (rules C10, D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastMessage {
    pub side: String,
    pub candle_time: Timestamp,
    pub received_at: Timestamp,
    pub script_version: Option<String>,
    pub decision_id: i64,
    /// The sender's address, from the accepted receipt.
    pub remote_addr: Option<String>,
}

/// Each alert row's last accepted message.
pub async fn last_accepted(pool: &PgPool) -> Result<HashMap<Uuid, LastMessage>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT s.alert_row_id, l.side, l.candle_time, l.received_at, l.script_version, l.decision_id, \
                (SELECT r.remote_addr FROM alert_receipt r WHERE r.alert_id = l.alert_id AND r.outcome = 'accepted' \
                  LIMIT 1) AS remote_addr \
           FROM strategy_alert s \
           CROSS JOIN LATERAL (SELECT a.alert_id, a.side::text AS side, a.candle_time, a.received_at, \
                                      a.script_version, a.decision_id \
                                 FROM alert a WHERE a.alert_row_id = s.alert_row_id \
                                ORDER BY a.received_at DESC, a.alert_id DESC LIMIT 1) l \
          WHERE s.removed_at IS NULL",
    )
    .fetch_all(pool)
    .await?;
    let mut last = HashMap::new();
    for row in rows {
        last.insert(
            row.try_get("alert_row_id")?,
            LastMessage {
                side: row.try_get("side")?,
                candle_time: row.try_get::<jiff_sqlx::Timestamp, _>("candle_time")?.to_jiff(),
                received_at: row.try_get::<jiff_sqlx::Timestamp, _>("received_at")?.to_jiff(),
                script_version: row.try_get("script_version")?,
                decision_id: row.try_get("decision_id")?,
                remote_addr: row.try_get("remote_addr")?,
            },
        );
    }
    Ok(last)
}

/// A message of today that an alert row did not follow (ignored or rejected), for the row's "not followed" count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFollowed {
    pub received_at: Timestamp,
    /// `ignored` or `rejected`.
    pub outcome: String,
    pub reason: String,
    pub candle_time: Option<Timestamp>,
    /// A duplicate's alert, as D-number.
    pub decision_id: Option<i64>,
}

/// Today's counts of one alert row (rule D3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowCounts {
    pub accepted: i64,
    pub not_followed: i64,
    /// The newest few that were not followed, newest first.
    pub latest_not_followed: Vec<NotFollowed>,
}

/// Each alert row's counts since `since` (the start of the IST day).
pub async fn row_counts(pool: &PgPool, since: Timestamp) -> Result<HashMap<Uuid, RowCounts>, sqlx::Error> {
    let since = jiff_sqlx::Timestamp::from(since);
    let totals = sqlx::query(
        "SELECT alert_row_id, count(*) FILTER (WHERE outcome = 'accepted') AS accepted, \
                count(*) FILTER (WHERE outcome <> 'accepted') AS not_followed \
           FROM alert_receipt WHERE alert_row_id IS NOT NULL AND received_at >= $1 GROUP BY alert_row_id",
    )
    .bind(since)
    .fetch_all(pool)
    .await?;
    let mut counts: HashMap<Uuid, RowCounts> = HashMap::new();
    for row in totals {
        let entry = counts.entry(row.try_get("alert_row_id")?).or_default();
        entry.accepted = row.try_get("accepted")?;
        entry.not_followed = row.try_get("not_followed")?;
    }
    let latest = sqlx::query(
        "SELECT alert_row_id, received_at, outcome::text AS outcome, reason, candle_time, decision_id FROM ( \
            SELECT alert_row_id, received_at, outcome, reason, candle_time, decision_id, \
                   row_number() OVER (PARTITION BY alert_row_id ORDER BY received_at DESC, receipt_id DESC) AS n \
              FROM alert_receipt \
             WHERE alert_row_id IS NOT NULL AND received_at >= $1 AND outcome <> 'accepted') r \
          WHERE n <= $2 ORDER BY alert_row_id, n",
    )
    .bind(since)
    .bind(NOT_FOLLOWED_LINES)
    .fetch_all(pool)
    .await?;
    for row in latest {
        counts.entry(row.try_get("alert_row_id")?).or_default().latest_not_followed.push(NotFollowed {
            received_at: row.try_get::<jiff_sqlx::Timestamp, _>("received_at")?.to_jiff(),
            outcome: row.try_get("outcome")?,
            reason: row.try_get("reason")?,
            candle_time: row
                .try_get::<Option<jiff_sqlx::Timestamp>, _>("candle_time")?
                .map(jiff_sqlx::Timestamp::to_jiff),
            decision_id: row.try_get("decision_id")?,
        });
    }
    Ok(counts)
}

/// Rule C4: an instrument a strategy's messages named today without an alert row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotMapped {
    pub instrument: String,
    pub count: i64,
    pub last_at: Timestamp,
}

/// Each strategy's messages rejected as not mapped since `since`, per instrument, most recent first.
pub async fn not_mapped(pool: &PgPool, since: Timestamp) -> Result<HashMap<Uuid, Vec<NotMapped>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT strategy_id, upper(instrument) AS instrument, count(*) AS count, max(received_at) AS last_at \
           FROM alert_receipt \
          WHERE strategy_id IS NOT NULL AND reason = 'not_mapped' AND instrument IS NOT NULL AND received_at >= $1 \
          GROUP BY strategy_id, upper(instrument) ORDER BY last_at DESC",
    )
    .bind(jiff_sqlx::Timestamp::from(since))
    .fetch_all(pool)
    .await?;
    let mut by_strategy: HashMap<Uuid, Vec<NotMapped>> = HashMap::new();
    for row in rows {
        by_strategy.entry(row.try_get("strategy_id")?).or_default().push(NotMapped {
            instrument: row.try_get("instrument")?,
            count: row.try_get("count")?,
            last_at: row.try_get::<jiff_sqlx::Timestamp, _>("last_at")?.to_jiff(),
        });
    }
    Ok(by_strategy)
}

/// Rule E4: the script version a strategy's newest accepted message names, and since when its messages name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageVersion {
    pub version: String,
    pub since: Timestamp,
}

/// Each strategy's message version.
pub async fn message_versions(pool: &PgPool) -> Result<HashMap<Uuid, MessageVersion>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT s.strategy_id, l.script_version, \
                (SELECT min(a.received_at) FROM alert a \
                  WHERE a.strategy_id = s.strategy_id AND a.script_version = l.script_version \
                    AND a.received_at > coalesce((SELECT max(b.received_at) FROM alert b \
                                                   WHERE b.strategy_id = s.strategy_id \
                                                     AND b.script_version <> l.script_version), '-infinity')) AS since \
           FROM strategy s \
           CROSS JOIN LATERAL (SELECT script_version FROM alert \
                                WHERE strategy_id = s.strategy_id AND script_version IS NOT NULL \
                                ORDER BY received_at DESC, alert_id DESC LIMIT 1) l",
    )
    .fetch_all(pool)
    .await?;
    let mut versions = HashMap::new();
    for row in rows {
        let since: Option<jiff_sqlx::Timestamp> = row.try_get("since")?;
        if let Some(since) = since {
            versions.insert(
                row.try_get("strategy_id")?,
                MessageVersion { version: row.try_get("script_version")?, since: since.to_jiff() },
            );
        }
    }
    Ok(versions)
}

/// One instrument of the latest instrument list, to add an alert row for (rule D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListInstrument {
    pub exchange: Exchange,
    pub name: String,
    pub kind: UnderlyingKind,
    /// Picked on the Instruments screen, so its option prices are read.
    pub picked: bool,
}

/// The latest instrument list (today's, or the last one before it, rule D2): its day and instruments.
pub async fn latest_list(pool: &PgPool) -> Result<Option<(Date, Vec<ListInstrument>)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT d.trading_day, d.exchange, d.name, d.kind::text AS kind, (p.pick_id IS NOT NULL) AS picked \
           FROM instrument_day d \
           LEFT JOIN instrument_pick p ON p.exchange = d.exchange AND p.name = d.name AND p.unpicked_at IS NULL \
          WHERE d.trading_day = (SELECT max(trading_day) FROM instrument_day) \
          ORDER BY d.kind, d.name, d.exchange",
    )
    .fetch_all(pool)
    .await?;
    let mut day = None;
    let mut instruments = Vec::new();
    for row in rows {
        day = Some(row.try_get::<jiff_sqlx::Date, _>("trading_day")?.to_jiff());
        let kind = match row.try_get::<String, _>("kind")?.as_str() {
            "index" => UnderlyingKind::Index,
            _ => UnderlyingKind::Stock,
        };
        if let Some(exchange) = Exchange::parse(&row.try_get::<String, _>("exchange")?) {
            instruments.push(ListInstrument {
                exchange,
                name: row.try_get("name")?,
                kind,
                picked: row.try_get("picked")?,
            });
        }
    }
    Ok(day.map(|day| (day, instruments)))
}

/// One line of a strategy's history (the Strategies screen), from the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub audit_id: i64,
    pub at: Timestamp,
    pub event: String,
    pub details: Value,
}

/// Each strategy's history, newest first, at most 30 lines per strategy.
pub async fn read_history(pool: &PgPool) -> Result<HashMap<Uuid, Vec<HistoryEntry>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT audit_id, at, event, details FROM ( \
            SELECT audit_id, at, event, details, \
                   row_number() OVER (PARTITION BY details ->> 'strategy_id' ORDER BY at DESC, audit_id DESC) AS n \
              FROM audit_event \
             WHERE (event LIKE 'strategy.%' OR event LIKE 'strategy_alert.%' OR event LIKE 'strategy_script.%') \
               AND details ? 'strategy_id') h \
          WHERE n <= $1 ORDER BY at DESC, audit_id DESC",
    )
    .bind(HISTORY_LINES)
    .fetch_all(pool)
    .await?;
    let mut history: HashMap<Uuid, Vec<HistoryEntry>> = HashMap::new();
    for row in rows {
        let details: Value = row.try_get("details")?;
        let Some(strategy_id) = details.get("strategy_id").and_then(Value::as_str).and_then(|id| id.parse().ok())
        else {
            continue;
        };
        history.entry(strategy_id).or_default().push(HistoryEntry {
            audit_id: row.try_get("audit_id")?,
            at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
            event: row.try_get("event")?,
            details,
        });
    }
    Ok(history)
}
