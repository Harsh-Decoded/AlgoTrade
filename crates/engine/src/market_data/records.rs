//! What Market Data keeps in the database: the provider and server address (rule K2) and the connection log (rule
//! K5). Changes to the settings are audited in the same transaction (decision 0010).

use jiff::Timestamp;
use serde::Serialize;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit::{self, Actor, AuditEntry};
use crate::brokers::ServerAddress;
use crate::platform::config::TradingMode;

/// The Market Data provider. XTS is the first; screens say "Market Data", not the provider's name (rule K1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Xts,
}

impl Provider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Provider::Xts => "xts",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Provider::Xts => "XTS",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        (text == "xts").then_some(Provider::Xts)
    }
}

/// The saved provider and server address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub provider: Provider,
    pub server: ServerAddress,
}

pub async fn load_source(pool: &PgPool) -> Result<Option<Source>, sqlx::Error> {
    let row = sqlx::query("SELECT provider::text AS provider, server_url FROM market_data_source WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(row.and_then(|row| {
        let provider = Provider::parse(&row.get::<String, _>("provider"))?;
        let server = ServerAddress::parse(&row.get::<String, _>("server_url")).ok()?;
        Some(Source { provider, server })
    }))
}

/// Saves the provider and server, with the audit entries for them and for the keys (never their values).
pub async fn save_source(
    pool: &PgPool,
    source: &Source,
    before: Option<&Source>,
    at: Timestamp,
    mode: TradingMode,
    trace_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO market_data_source (id, provider, server_url) VALUES (1, $1::market_data_provider, $2) \
         ON CONFLICT (id) DO UPDATE SET provider = EXCLUDED.provider, server_url = EXCLUDED.server_url, \
         updated_at = now()",
    )
    .bind(source.provider.as_str())
    .bind(source.server.to_string())
    .execute(&mut *tx)
    .await?;
    let describe = |source: Option<&Source>| {
        source.map(|s| json!({ "provider": s.provider.as_str(), "server": s.server.to_string() }))
    };
    if before != Some(source) {
        let entry = AuditEntry {
            at,
            actor: Actor::Operator,
            event: "market_data.source_saved",
            mode,
            alert_id: None,
            decision_id: None,
            trace_id,
            details: json!({ "before": describe(before), "after": describe(Some(source)) }),
        };
        audit::record(&mut tx, &entry).await?;
    }
    let keys = AuditEntry {
        at,
        actor: Actor::Operator,
        event: "market_data.keys_saved",
        mode,
        alert_id: None,
        decision_id: None,
        trace_id,
        details: json!({ "provider": source.provider.as_str(), "kept_in": "key_store" }),
    };
    audit::record(&mut tx, &keys).await?;
    tx.commit().await
}

/// One line of the connection log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogRow {
    pub event_id: i64,
    pub at: Timestamp,
    pub event: String,
    pub detail: String,
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
}

pub async fn append_log(
    pool: &PgPool,
    at: Timestamp,
    event: &str,
    detail: &str,
    trace_id: Uuid,
) -> Result<LogRow, sqlx::Error> {
    let detail: String = detail.chars().take(400).collect();
    let event_id: i64 = sqlx::query_scalar(
        "INSERT INTO market_data_event (at, event, detail, trace_id) VALUES ($1, $2, $3, $4) RETURNING event_id",
    )
    .bind(jiff_sqlx::Timestamp::from(at))
    .bind(event)
    .bind(&detail)
    .bind(trace_id)
    .fetch_one(pool)
    .await?;
    Ok(LogRow { event_id, at, event: event.to_owned(), detail, trace_id })
}

/// The log since `since`, newest first, at most `limit` lines.
pub async fn read_log(pool: &PgPool, since: Timestamp, limit: i64) -> Result<Vec<LogRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT event_id, at, event, detail, trace_id FROM market_data_event WHERE at >= $1 \
         ORDER BY at DESC, event_id DESC LIMIT $2",
    )
    .bind(jiff_sqlx::Timestamp::from(since))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(LogRow {
                event_id: row.try_get("event_id")?,
                at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
                event: row.try_get("event")?,
                detail: row.try_get("detail")?,
                trace_id: row.try_get("trace_id")?,
            })
        })
        .collect()
}

/// Audits a login or logout of Market Data (brief ALG-5, audit events).
pub async fn audit_session(
    pool: &PgPool,
    event: &'static str,
    actor: Actor,
    at: Timestamp,
    mode: TradingMode,
    trace_id: Uuid,
    details: serde_json::Value,
) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let entry = AuditEntry { at, actor, event, mode, alert_id: None, decision_id: None, trace_id, details };
    audit::record(&mut conn, &entry).await
}
