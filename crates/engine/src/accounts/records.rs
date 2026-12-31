//! What client accounts keep in the database (brief ALG-6 rules A4, A6-A9, C2 and C6): the accounts without any key
//! or session value, the session log, each account's latest margin read, and the account history read back from the
//! audit log. Every change of an account is audited in the same transaction (decision 0010, addendum D.3).

use std::collections::HashMap;

use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use url::Url;
use uuid::Uuid;

use domain::accounts::AccountName;

use super::reads::Read;
use crate::audit;
use crate::brokers::xts::interactive::{Balance, KeyKind};
use crate::brokers::{ApiVersion, Provider, ServerAddress};

/// An account as the database keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub account_id: Uuid,
    pub name: AccountName,
    pub provider: Provider,
    pub server: ServerAddress,
    /// What its login sends as the API version; `None` sends none (brief ALG-12 V1-V4).
    pub api_version: Option<ApiVersion>,
    /// How its login is made (brief ALG-13 W1).
    pub login_method: LoginMethod,
    /// The switch "Log in by itself" (brief ALG-25 J11): the app makes its login; counts only with the key and secret.
    pub log_in_by_itself: bool,
    /// The broker's page returns here; kept for the page, unused by the key-and-secret login (W5).
    pub return_url: Url,
    pub client_code: String,
    pub key_kind: KeyKind,
    /// What its live orders carry for the broker's algo ID (brief ALG-9 D1).
    pub algo: AlgoChoice,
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
            "api_version": self.api_version.as_ref().map(ApiVersion::as_str),
            "login_method": self.login_method.as_str(),
            "log_in_by_itself": self.log_in_by_itself,
            "return_url": self.return_url.as_str(),
            "client_code": self.client_code,
            "key_kind": self.key_kind.as_str(),
            "algo": self.algo.describe(),
            "linked": self.unlinked_at.is_none(),
        })
    }
}

/// How an account's login is made (brief ALG-13 rules W1-W3; decision 0042), picked on its form under "Log in with":
/// the session login with the key and secret only, or the broker's own login page in the login window (decision 0028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    KeyAndSecret,
    BrokerPage,
}

impl LoginMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            LoginMethod::KeyAndSecret => "key_and_secret",
            LoginMethod::BrokerPage => "broker_page",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [LoginMethod::KeyAndSecret, LoginMethod::BrokerPage].into_iter().find(|method| method.as_str() == text)
    }
}

/// Brief ALG-9 D1 (Q-1; PICK 109): what an account's live orders carry for the broker's algo ID: nothing set yet, the
/// owner's "My broker does not need an algo ID for these orders", or the ID and category the broker gave. A run goes
/// live on the account only once it is set or marked not needed (B2).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum AlgoChoice {
    #[default]
    NotSet,
    NotNeeded,
    Set {
        id: String,
        category: Option<String>,
    },
}

impl AlgoChoice {
    /// The most characters an algo ID or category may have.
    pub const MAX_CHARS: usize = 64;

    /// The owner's input on Client accounts: "not needed" ticked, or an ID with an optional category; neither leaves it
    /// not set. The error says what to fix.
    pub fn parse(id: &str, category: &str, not_needed: bool) -> Result<Self, &'static str> {
        let (id, category) = (id.trim(), category.trim());
        let fits = |text: &str| text.chars().count() <= Self::MAX_CHARS && !text.chars().any(char::is_control);
        if !fits(id) || !fits(category) {
            return Err("An algo ID or category has at most 64 characters and no line breaks.");
        }
        match (not_needed, id.is_empty()) {
            (true, true) if category.is_empty() => Ok(AlgoChoice::NotNeeded),
            (true, _) => Err("Leave the algo ID and category empty when your broker does not need them."),
            (false, true) if category.is_empty() => Ok(AlgoChoice::NotSet),
            (false, true) => Err("Type the algo ID that goes with the category."),
            (false, false) => {
                Ok(AlgoChoice::Set { id: id.to_owned(), category: (!category.is_empty()).then(|| category.to_owned()) })
            }
        }
    }

    /// Reads the database's columns.
    pub fn from_columns(id: Option<String>, category: Option<String>, not_needed: bool) -> Self {
        match id {
            Some(id) => AlgoChoice::Set { id, category },
            None if not_needed => AlgoChoice::NotNeeded,
            None => AlgoChoice::NotSet,
        }
    }

    /// Set, or marked not needed (B2).
    pub const fn is_ready(&self) -> bool {
        !matches!(self, AlgoChoice::NotSet)
    }

    /// The algo ID and category every live order on the account carries, when set (D1).
    pub fn order_fields(&self) -> (Option<String>, Option<String>) {
        match self {
            AlgoChoice::Set { id, category } => (Some(id.clone()), category.clone()),
            _ => (None, None),
        }
    }

    fn columns(&self) -> (Option<&str>, Option<&str>, bool) {
        match self {
            AlgoChoice::NotSet => (None, None, false),
            AlgoChoice::NotNeeded => (None, None, true),
            AlgoChoice::Set { id, category } => (Some(id), category.as_deref(), false),
        }
    }

    pub fn describe(&self) -> Value {
        match self {
            AlgoChoice::NotSet => json!({ "choice": "not_set" }),
            AlgoChoice::NotNeeded => json!({ "choice": "not_needed" }),
            AlgoChoice::Set { id, category } => json!({ "choice": "set", "id": id, "category": category }),
        }
    }
}

/// Every account, oldest first, with the time of its last finished login from the session log. Rows that no longer
/// read (a value outside today's rules) are left out and logged.
pub async fn load_accounts(pool: &PgPool) -> Result<Vec<(AccountRow, Option<Timestamp>)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT a.account_id, a.name, a.provider::text AS provider, a.server_url, a.api_version, a.login_method, \
                a.log_in_by_itself, a.return_url, \
                a.client_code, a.key_kind::text AS key_kind, a.algo_id, a.algo_category, a.algo_not_needed, \
                a.unlinked_at, a.created_at, \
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
                api_version: match row.try_get::<Option<String>, _>("api_version").ok()? {
                    Some(text) => Some(ApiVersion::parse(&text).ok().flatten()?),
                    None => None,
                },
                login_method: LoginMethod::parse(&row.try_get::<String, _>("login_method").ok()?)?,
                log_in_by_itself: row.try_get("log_in_by_itself").ok()?,
                return_url: Url::parse(&row.try_get::<String, _>("return_url").ok()?).ok()?,
                client_code: row.try_get("client_code").ok()?,
                key_kind: KeyKind::parse(&row.try_get::<String, _>("key_kind").ok()?)?,
                algo: AlgoChoice::from_columns(
                    row.try_get("algo_id").ok()?,
                    row.try_get("algo_category").ok()?,
                    row.try_get("algo_not_needed").ok()?,
                ),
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

pub use crate::audit::{Audit, Change};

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
         created_at, updated_at, api_version, login_method, log_in_by_itself) \
         VALUES ($1, $2, $3::broker_provider, $4, $5, $6, $7::broker_key_kind, $8, $8, $9, $10, $11)",
    )
    .bind(account.account_id)
    .bind(account.name.as_str())
    .bind(account.provider.as_str())
    .bind(account.server.to_string())
    .bind(account.return_url.as_str())
    .bind(&account.client_code)
    .bind(account.key_kind.as_str())
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .bind(account.api_version.as_ref().map(ApiVersion::as_str))
    .bind(account.login_method.as_str())
    .bind(account.log_in_by_itself)
    .execute(&mut *tx)
    .await?;
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Saves an account's new state (name, return URL, server, API version, way to log in, its switch, client code, linked
/// or not), with its audit entries.
pub async fn update_account(
    pool: &PgPool,
    account: &AccountRow,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE client_account SET name = $2, server_url = $3, return_url = $4, client_code = $5, \
         key_kind = $6::broker_key_kind, unlinked_at = $7, updated_at = $8, algo_id = $9, algo_category = $10, \
         algo_not_needed = $11, api_version = $12, login_method = $13, log_in_by_itself = $14 WHERE account_id = $1",
    )
    .bind(account.account_id)
    .bind(account.name.as_str())
    .bind(account.server.to_string())
    .bind(account.return_url.as_str())
    .bind(&account.client_code)
    .bind(account.key_kind.as_str())
    .bind(account.unlinked_at.map(jiff_sqlx::Timestamp::from))
    .bind(jiff_sqlx::Timestamp::from(change.at))
    .bind(account.algo.columns().0)
    .bind(account.algo.columns().1)
    .bind(account.algo.columns().2)
    .bind(account.api_version.as_ref().map(ApiVersion::as_str))
    .bind(account.login_method.as_str())
    .bind(account.log_in_by_itself)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Audit entries that go with no database change of their own: a login or logout of an account already saved.
pub async fn audit_only(pool: &PgPool, change: Change, audits: &[Audit]) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    audit::record_all(&mut conn, change, audits).await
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

/// The account history, newest first, at most `limit` lines. `product` is the app's name, for the logins it made.
pub async fn read_history(pool: &PgPool, limit: i64, product: &str) -> Result<Vec<HistoryRow>, sqlx::Error> {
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
                detail: super::words::history_detail(&event, &details, product),
                account_id: text("account_id").parse().ok(),
                account_name: text("name"),
                event,
            })
        })
        .collect()
}
