//! What client accounts keep in the database (brief ALG-6 rules A4, A6-A9, C2 and C6): the accounts without any key
//! or session value, the session log, each account's latest margin read, and the account history read back from the
//! audit log. Every change of an account is audited in the same transaction (decision 0010, addendum D.3).

use std::collections::HashMap;

use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row};
use url::Url;
use uuid::Uuid;

use domain::accounts::AccountName;

use super::reads::Read;
use crate::audit::{self, Actor, AuditEntry};
use crate::brokers::xts::interactive::{Balance, KeyKind};
use crate::brokers::{Provider, ServerAddress};
use crate::platform::config::TradingMode;

/// An account as the database keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub account_id: Uuid,
    pub name: AccountName,
    pub provider: Provider,
    pub server: ServerAddress,
    pub return_url: Url,
    pub client_code: String,
    pub key_kind: KeyKind,
    pub unlinked_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

impl AccountRow {
    /// The fields an audit entry shows (never a key, secret or session value).
    pub fn describe(&self) -> Value {
        json!({
            "name": self.name.as_str(),
            "provider": self.provider.as_str(),
            "server": self.server.to_string(),
            "return_url": self.return_url.as_str(),
            "client_code": self.client_code,
            "key_kind": self.key_kind.as_str(),
            "linked": self.unlinked_at.is_none(),
        })
    }
}

/// Every account, oldest first, with the time of its last finished login from the session log. Rows that no longer
/// read (a value outside today's rules) are left out and logged.
pub async fn load_accounts(pool: &PgPool) -> Result<Vec<(AccountRow, Option<Timestamp>)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT a.account_id, a.name, a.provider::text AS provider, a.server_url, a.return_url, a.client_code, \
                a.key_kind::text AS key_kind, a.unlinked_at, a.created_at, \
                (SELECT max(e.at) FROM broker_session_event e \
                  WHERE e.account_id = a.account_id AND e.event = 'broker_login.finished') AS last_login_at \
           FROM client_account a ORDER BY a.created_at, a.name",
    )
    .fetch_all(pool)
    .await?;
    let mut accounts = Vec::new();
    for row in rows {
        let account_id: Uuid = row.try_get("account_id")?;
        let read = || -> Option<AccountRow> {
            Some(AccountRow {
                account_id,
                name: AccountName::parse(&row.try_get::<String, _>("name").ok()?).ok()?,
                provider: Provider::parse(&row.try_get::<String, _>("provider").ok()?)?,
                server: ServerAddress::parse(&row.try_get::<String, _>("server_url").ok()?).ok()?,
                return_url: Url::parse(&row.try_get::<String, _>("return_url").ok()?).ok()?,
                client_code: row.try_get("client_code").ok()?,
                key_kind: KeyKind::parse(&row.try_get::<String, _>("key_kind").ok()?)?,
                unlinked_at: row
                    .try_get::<Option<jiff_sqlx::Timestamp>, _>("unlinked_at")
                    .ok()?
                    .map(jiff_sqlx::Timestamp::to_jiff),
                created_at: row.try_get::<jiff_sqlx::Timestamp, _>("created_at").ok()?.to_jiff(),
            })
        };
        match read() {
            Some(account) => {
                let last_login = row.try_get::<Option<jiff_sqlx::Timestamp>, _>("last_login_at")?;
                accounts.push((account, last_login.map(jiff_sqlx::Timestamp::to_jiff)));
            }
            None => {
                tracing::error!(event = "client_account.unreadable", account_id = %account_id, "A client account row could not be read; it is left out");
            }
        }
    }
    Ok(accounts)
}

/// Who and why, for the audit entries of one change.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub at: Timestamp,
    pub actor: Actor,
    pub mode: TradingMode,
    pub trace_id: Uuid,
}

impl Change {
    fn entry(&self, event: &'static str, details: Value) -> AuditEntry {
        AuditEntry {
            at: self.at,
            actor: self.actor,
            event,
            mode: self.mode,
            alert_id: None,
            decision_id: None,
            trace_id: self.trace_id,
            details,
        }
    }
}

/// One audit entry to write with a change: its event name and details.
pub type Audit = (&'static str, Value);

/// A new account after its first login (rules A4 and A6), with its audit entries.
pub async fn insert_account(
    pool: &PgPool,
    account: &AccountRow,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO client_account (account_id, name, provider, server_url, return_url, client_code, key_kind, \
         created_at, updated_at) VALUES ($1, $2, $3::broker_provider, $4, $5, $6, $7::broker_key_kind, $8, $8)",
    )
    .bind(account.account_id)
    .bind(account.name.as_str())
    .bind(account.provider.as_str())
    .bind(account.server.to_string())
    .bind(account.return_url.as_str())
    .bind(&account.client_code)
    .bind(account.key_kind.as_str())
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .execute(&mut *tx)
    .await?;
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Saves an account's new state (name, return URL, server, client code, linked or not), with its audit entries.
pub async fn update_account(
    pool: &PgPool,
    account: &AccountRow,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE client_account SET name = $2, server_url = $3, return_url = $4, client_code = $5, \
         key_kind = $6::broker_key_kind, unlinked_at = $7, updated_at = $8 WHERE account_id = $1",
    )
    .bind(account.account_id)
    .bind(account.name.as_str())
    .bind(account.server.to_string())
    .bind(account.return_url.as_str())
    .bind(&account.client_code)
    .bind(account.key_kind.as_str())
    .bind(account.unlinked_at.map(jiff_sqlx::Timestamp::from))
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    write_audits(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Audit entries that go with no database change of their own: a login or logout of an account already saved.
pub async fn audit_only(pool: &PgPool, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    write_audits(&mut conn, change, audits).await
}

async fn write_audits(conn: &mut PgConnection, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    for (event, details) in audits {
        audit::record(conn, &change.entry(event, details.clone())).await?;
    }
    Ok(())
}

/// One line of the session log (rule C6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionLogRow {
    pub event_id: i64,
    pub account_id: Option<Uuid>,
    pub account_name: String,
    pub at: Timestamp,
    pub event: String,
    pub detail: String,
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
}

/// What a session log line is about.
#[derive(Debug, Clone, Copy)]
pub struct LogLine<'a> {
    pub account_id: Option<Uuid>,
    pub account_name: &'a str,
    pub at: Timestamp,
    pub event: &'a str,
    pub detail: &'a str,
    pub trace_id: Uuid,
}

pub async fn append_log(pool: &PgPool, line: LogLine<'_>) -> Result<SessionLogRow, sqlx::Error> {
    let detail: String = line.detail.chars().take(400).collect();
    let account_name: String = line.account_name.chars().take(32).collect();
    let event_id: i64 = sqlx::query_scalar(
        "INSERT INTO broker_session_event (account_id, account_name, at, event, detail, trace_id) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING event_id",
    )
    .bind(line.account_id)
    .bind(&account_name)
    .bind(jiff_sqlx::Timestamp::from(line.at))
    .bind(line.event)
    .bind(&detail)
    .bind(line.trace_id)
    .fetch_one(pool)
    .await?;
    Ok(SessionLogRow {
        event_id,
        account_id: line.account_id,
        account_name,
        at: line.at,
        event: line.event.to_owned(),
        detail,
        trace_id: line.trace_id,
    })
}

/// The session log since `since` (the start of the IST day), newest first, at most `limit` lines.
pub async fn read_log(pool: &PgPool, since: Timestamp, limit: i64) -> Result<Vec<SessionLogRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT event_id, account_id, account_name, at, event, detail, trace_id FROM broker_session_event \
          WHERE at >= $1 ORDER BY at DESC, event_id DESC LIMIT $2",
    )
    .bind(jiff_sqlx::Timestamp::from(since))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(|row| log_row(&row)).collect()
}

/// One account's session log, any day, newest first, at most `limit` lines (the Interactive API screen, rule C6).
pub async fn read_account_log(pool: &PgPool, account_id: Uuid, limit: i64) -> Result<Vec<SessionLogRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT event_id, account_id, account_name, at, event, detail, trace_id FROM broker_session_event \
          WHERE account_id = $1 ORDER BY at DESC, event_id DESC LIMIT $2",
    )
    .bind(account_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(|row| log_row(&row)).collect()
}

fn log_row(row: &sqlx::postgres::PgRow) -> Result<SessionLogRow, sqlx::Error> {
    Ok(SessionLogRow {
        event_id: row.try_get("event_id")?,
        account_id: row.try_get("account_id")?,
        account_name: row.try_get("account_name")?,
        at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
        event: row.try_get("event")?,
        detail: row.try_get("detail")?,
        trace_id: row.try_get("trace_id")?,
    })
}

/// Keeps an account's latest margin read (rule C2), replacing the one before.
pub async fn save_margin(pool: &PgPool, account_id: Uuid, read: &Read<Balance>) -> Result<(), sqlx::Error> {
    let balance = &read.value;
    sqlx::query(
        "INSERT INTO client_account_margin (account_id, read_at, cash_available, collateral, margin_used, \
         net_margin_available, mtm) VALUES ($1, $2, $3::numeric, $4::numeric, $5::numeric, $6::numeric, $7::numeric) \
         ON CONFLICT (account_id) DO UPDATE SET read_at = EXCLUDED.read_at, cash_available = EXCLUDED.cash_available, \
         collateral = EXCLUDED.collateral, margin_used = EXCLUDED.margin_used, \
         net_margin_available = EXCLUDED.net_margin_available, mtm = EXCLUDED.mtm, updated_at = now()",
    )
    .bind(account_id)
    .bind(jiff_sqlx::Timestamp::from(read.at))
    .bind(balance.cash_available.to_string())
    .bind(balance.collateral.to_string())
    .bind(balance.margin_used.to_string())
    .bind(balance.net_margin_available.to_string())
    .bind(balance.mtm.map(|mtm| mtm.to_string()))
    .execute(pool)
    .await
    .map(drop)
}

/// Every account's latest margin read. A row whose amounts no longer read is left out.
pub async fn load_margins(pool: &PgPool) -> Result<HashMap<Uuid, Read<Balance>>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT account_id, read_at, cash_available::text AS cash_available, collateral::text AS collateral, \
                margin_used::text AS margin_used, net_margin_available::text AS net_margin_available, mtm::text AS mtm \
           FROM client_account_margin",
    )
    .fetch_all(pool)
    .await?;
    let mut margins = HashMap::new();
    for row in rows {
        let account_id: Uuid = row.try_get("account_id")?;
        let amount = |name: &str| row.try_get::<String, _>(name).ok().and_then(|text| text.parse::<Decimal>().ok());
        let read = || -> Option<Read<Balance>> {
            Some(Read {
                at: row.try_get::<jiff_sqlx::Timestamp, _>("read_at").ok()?.to_jiff(),
                value: Balance {
                    cash_available: amount("cash_available")?,
                    collateral: amount("collateral")?,
                    margin_used: amount("margin_used")?,
                    net_margin_available: amount("net_margin_available")?,
                    mtm: amount("mtm"),
                    realized_mtm: None,
                    unrealized_mtm: None,
                },
            })
        };
        if let Some(read) = read() {
            margins.insert(account_id, read);
        }
    }
    Ok(margins)
}

/// One line of the account history (the Client accounts screen), from the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryRow {
    pub audit_id: i64,
    pub at: Timestamp,
    /// Such as `client_account.added` or `broker.logged_in`.
    pub event: String,
    pub account_id: Option<Uuid>,
    pub account_name: String,
    /// What it was, in a few words, such as "client DEMO412, investor key". Never a key, secret or session value.
    pub detail: String,
}

/// The account history, newest first, at most `limit` lines.
pub async fn read_history(pool: &PgPool, limit: i64) -> Result<Vec<HistoryRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT audit_id, at, event, details FROM audit_event \
          WHERE event LIKE 'client_account.%' OR event LIKE 'broker.%' ORDER BY at DESC, audit_id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            let event: String = row.try_get("event")?;
            let details: Value = row.try_get("details")?;
            let text = |name: &str| details.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
            Ok(HistoryRow {
                audit_id: row.try_get("audit_id")?,
                at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
                detail: super::words::history_detail(&event, &details),
                account_id: text("account_id").parse().ok(),
                account_name: text("name"),
                event,
            })
        })
        .collect()
}
