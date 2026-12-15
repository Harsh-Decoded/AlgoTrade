//! What the alert address keeps in the database (brief ALG-7 part 7b, rules F1-F10; migration 0006): the address
//! setting with its allowed senders, the Let's Encrypt account, every certificate got and every try to get one. Every
//! setting change and every certificate got is audited in the same transaction (rule F10, addendum D.3). No private
//! key is ever stored here: those stay in the key store (rule F8).

use jiff::Timestamp;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use domain::alert_address::{AlertDomain, CertificateLife, RenewalWindow, SenderList};

use crate::audit::{self, Audit, Change};

/// The address setting (rules F1, F3, F5): the domain and port, both empty until saved, and the allowed senders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressRow {
    pub domain: Option<AlertDomain>,
    pub port: Option<u16>,
    pub senders: SenderList,
    pub updated_at: Timestamp,
}

/// The Let's Encrypt account (rule F4); its key is in the key store under [`account_key_entry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRecord {
    pub acme_account_id: Uuid,
    pub directory_url: String,
    pub account_url: String,
    pub terms_url: Option<String>,
    pub agreed_at: Timestamp,
}

/// A certificate got (rules F4 and F8); its private key is in the key store under [`certificate_key_entry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateRecord {
    pub certificate_id: Uuid,
    pub acme_account_id: Uuid,
    pub domain: String,
    pub chain_pem: String,
    pub issuer: String,
    pub life: CertificateLife,
    /// Let's Encrypt's suggested renewal window (rule F8), once asked.
    pub window: Option<RenewalWindow>,
    pub window_checked_at: Option<Timestamp>,
    pub got_at: Timestamp,
}

/// A first certificate, or the renewal of the one in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptKind {
    First,
    Renewal,
}

impl AttemptKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            AttemptKind::First => "first",
            AttemptKind::Renewal => "renewal",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [AttemptKind::First, AttemptKind::Renewal].into_iter().find(|k| k.as_str() == text)
    }
}

/// What came of a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptOutcome {
    Got,
    Failed,
    Cancelled,
    /// The app stopped before the try ended; marked at the next start.
    Interrupted,
}

impl AttemptOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            AttemptOutcome::Got => "got",
            AttemptOutcome::Failed => "failed",
            AttemptOutcome::Cancelled => "cancelled",
            AttemptOutcome::Interrupted => "interrupted",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [AttemptOutcome::Got, AttemptOutcome::Failed, AttemptOutcome::Cancelled, AttemptOutcome::Interrupted]
            .into_iter()
            .find(|o| o.as_str() == text)
    }
}

/// One try to get a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptRecord {
    pub attempt_id: Uuid,
    pub kind: AttemptKind,
    pub domain: String,
    pub port: u16,
    pub started_at: Timestamp,
    /// `None` while it runs.
    pub ended: Option<AttemptEnd>,
    pub trace_id: Uuid,
}

/// How a try ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptEnd {
    pub at: Timestamp,
    pub outcome: AttemptOutcome,
    /// Let's Encrypt's check reached its verdict and failed (counts against its 5 an hour, rule F4).
    pub check_failed: bool,
    /// Why it failed, in words.
    pub reason: Option<String>,
}

/// A message that came from outside this PC (rule F7: TradingView's first and last message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideMessage {
    pub received_at: Timestamp,
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub handled_us: i64,
}

/// The key store entry of the Let's Encrypt account key (its credentials, as instant-acme keeps them).
pub fn account_key_entry(acme_account_id: Uuid) -> String {
    format!("acme-account-{acme_account_id}.key")
}

/// The key store entry of a certificate's private key.
pub fn certificate_key_entry(certificate_id: Uuid) -> String {
    format!("certificate-{certificate_id}.key")
}

fn at(row: &PgRow, column: &str) -> Result<Timestamp, sqlx::Error> {
    Ok(row.try_get::<jiff_sqlx::Timestamp, _>(column)?.to_jiff())
}

fn at_or_none(row: &PgRow, column: &str) -> Result<Option<Timestamp>, sqlx::Error> {
    Ok(row.try_get::<Option<jiff_sqlx::Timestamp>, _>(column)?.map(|t| t.to_jiff()))
}

fn decode(column: &str, problem: impl std::fmt::Display) -> sqlx::Error {
    sqlx::Error::ColumnDecode { index: column.to_owned(), source: problem.to_string().into() }
}

fn read_address(row: &PgRow) -> Result<AddressRow, sqlx::Error> {
    let domain = row
        .try_get::<Option<String>, _>("domain")?
        .map(|text| AlertDomain::parse(&text).map_err(|e| decode("domain", e)))
        .transpose()?;
    let port = row
        .try_get::<Option<i32>, _>("port")?
        .map(|port| u16::try_from(port).map_err(|e| decode("port", e)))
        .transpose()?;
    let senders: Vec<String> = row.try_get("senders")?;
    let senders = SenderList::parse(&senders).map_err(|e| decode("senders", e))?;
    Ok(AddressRow { domain, port, senders, updated_at: at(row, "updated_at")? })
}

/// The address setting; written at the first start with TradingView's four addresses (rule F5's default) and no domain.
pub async fn ensure_address(pool: &PgPool, now: Timestamp) -> Result<AddressRow, sqlx::Error> {
    let defaults: Vec<String> = SenderList::tradingview().addresses().iter().map(ToString::to_string).collect();
    sqlx::query(
        "INSERT INTO alert_address (address_id, senders, created_at, updated_at) VALUES (1, $1, $2, $2) \
         ON CONFLICT (address_id) DO NOTHING",
    )
    .bind(&defaults)
    .bind(jiff_sqlx::Timestamp::from(now))
    .execute(pool)
    .await?;
    load_address(pool).await
}

pub async fn load_address(pool: &PgPool) -> Result<AddressRow, sqlx::Error> {
    let row = sqlx::query("SELECT domain, port, senders, updated_at FROM alert_address WHERE address_id = 1")
        .fetch_one(pool)
        .await?;
    read_address(&row)
}

/// Rules F1 and F3: the domain and port, with their audit entry.
pub async fn save_address(
    pool: &PgPool,
    domain: &AlertDomain,
    port: u16,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE alert_address SET domain = $1, port = $2, updated_at = $3 WHERE address_id = 1")
        .bind(domain.as_str())
        .bind(i32::from(port))
        .bind(jiff_sqlx::Timestamp::from(change.at))
        .execute(&mut *tx)
        .await?;
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Rule F5: the allowed senders, with their audit entry.
pub async fn save_senders(
    pool: &PgPool,
    senders: &SenderList,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let texts: Vec<String> = senders.addresses().iter().map(ToString::to_string).collect();
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE alert_address SET senders = $1, updated_at = $2 WHERE address_id = 1")
        .bind(&texts)
        .bind(jiff_sqlx::Timestamp::from(change.at))
        .execute(&mut *tx)
        .await?;
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Rule F4: the account, made once the owner agreed to the Subscriber Agreement.
pub async fn insert_account(
    pool: &PgPool,
    account: &AccountRecord,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO acme_account (acme_account_id, directory_url, account_url, terms_url, agreed_at, trace_id, \
         created_at) VALUES ($1, $2, $3, $4, $5, $6, $5)",
    )
    .bind(account.acme_account_id)
    .bind(&account.directory_url)
    .bind(&account.account_url)
    .bind(&account.terms_url)
    .bind(jiff_sqlx::Timestamp::from(account.agreed_at))
    .bind(change.trace_id)
    .execute(&mut *tx)
    .await?;
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// The newest account at this certificate authority, if one was made.
pub async fn account_for(pool: &PgPool, directory_url: &str) -> Result<Option<AccountRecord>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT acme_account_id, directory_url, account_url, terms_url, agreed_at FROM acme_account \
          WHERE directory_url = $1 ORDER BY agreed_at DESC LIMIT 1",
    )
    .bind(directory_url)
    .fetch_optional(pool)
    .await?;
    row.map(|row| {
        Ok(AccountRecord {
            acme_account_id: row.try_get("acme_account_id")?,
            directory_url: row.try_get("directory_url")?,
            account_url: row.try_get("account_url")?,
            terms_url: row.try_get("terms_url")?,
            agreed_at: at(&row, "agreed_at")?,
        })
    })
    .transpose()
}

fn read_certificate(row: &PgRow) -> Result<CertificateRecord, sqlx::Error> {
    let window = match (at_or_none(row, "window_start")?, at_or_none(row, "window_end")?) {
        (Some(start), Some(end)) => Some(RenewalWindow { start, end }),
        _ => None,
    };
    Ok(CertificateRecord {
        certificate_id: row.try_get("certificate_id")?,
        acme_account_id: row.try_get("acme_account_id")?,
        domain: row.try_get("domain")?,
        chain_pem: row.try_get("chain_pem")?,
        issuer: row.try_get("issuer")?,
        life: CertificateLife { not_before: at(row, "not_before")?, not_after: at(row, "not_after")? },
        window,
        window_checked_at: at_or_none(row, "window_checked_at")?,
        got_at: at(row, "got_at")?,
    })
}

/// The certificate in use for a domain: the newest got for it.
pub async fn newest_certificate(pool: &PgPool, domain: &str) -> Result<Option<CertificateRecord>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT certificate_id, acme_account_id, domain, chain_pem, issuer, not_before, not_after, window_start, \
                window_end, window_checked_at, got_at \
           FROM alert_certificate WHERE domain = $1 ORDER BY got_at DESC LIMIT 1",
    )
    .bind(domain)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(read_certificate).transpose()
}

/// Rule F8: a new certificate, the try that got it and its audit entry, in one transaction.
pub async fn store_certificate(
    pool: &PgPool,
    certificate: &CertificateRecord,
    attempt_id: Uuid,
    change: Change,
    audits: &[Audit],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO alert_certificate (certificate_id, acme_account_id, domain, chain_pem, issuer, not_before, \
         not_after, got_at, trace_id, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $8, $8)",
    )
    .bind(certificate.certificate_id)
    .bind(certificate.acme_account_id)
    .bind(&certificate.domain)
    .bind(&certificate.chain_pem)
    .bind(&certificate.issuer)
    .bind(jiff_sqlx::Timestamp::from(certificate.life.not_before))
    .bind(jiff_sqlx::Timestamp::from(certificate.life.not_after))
    .bind(jiff_sqlx::Timestamp::from(certificate.got_at))
    .bind(change.trace_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE certificate_attempt SET finished_at = $2, outcome = 'got', certificate_id = $3, updated_at = $2 \
          WHERE attempt_id = $1 AND finished_at IS NULL",
    )
    .bind(attempt_id)
    .bind(jiff_sqlx::Timestamp::from(certificate.got_at))
    .bind(certificate.certificate_id)
    .execute(&mut *tx)
    .await?;
    audit::record_all(&mut tx, change, audits).await?;
    tx.commit().await
}

/// Rule F8: Let's Encrypt's renewal window for a certificate, as last asked (`None` when it gave none).
pub async fn set_window(
    pool: &PgPool,
    certificate_id: Uuid,
    window: Option<RenewalWindow>,
    checked_at: Timestamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE alert_certificate SET window_start = $2, window_end = $3, window_checked_at = $4, updated_at = $4 \
          WHERE certificate_id = $1",
    )
    .bind(certificate_id)
    .bind(window.map(|w| jiff_sqlx::Timestamp::from(w.start)))
    .bind(window.map(|w| jiff_sqlx::Timestamp::from(w.end)))
    .bind(jiff_sqlx::Timestamp::from(checked_at))
    .execute(pool)
    .await
    .map(drop)
}

pub async fn start_attempt(pool: &PgPool, attempt: &AttemptRecord) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO certificate_attempt (attempt_id, kind, domain, port, started_at, trace_id, created_at, \
         updated_at) VALUES ($1, $2, $3, $4, $5, $6, $5, $5)",
    )
    .bind(attempt.attempt_id)
    .bind(attempt.kind.as_str())
    .bind(&attempt.domain)
    .bind(i32::from(attempt.port))
    .bind(jiff_sqlx::Timestamp::from(attempt.started_at))
    .bind(attempt.trace_id)
    .execute(pool)
    .await
    .map(drop)
}

/// Ends a try that got no certificate (a got one ends in [`store_certificate`]).
pub async fn finish_attempt(pool: &PgPool, attempt_id: Uuid, end: &AttemptEnd) -> Result<(), sqlx::Error> {
    debug_assert_ne!(end.outcome, AttemptOutcome::Got, "a got certificate is stored with its try");
    sqlx::query(
        "UPDATE certificate_attempt SET finished_at = $2, outcome = $3, check_failed = $4, reason = $5, \
         updated_at = $2 WHERE attempt_id = $1 AND finished_at IS NULL",
    )
    .bind(attempt_id)
    .bind(jiff_sqlx::Timestamp::from(end.at))
    .bind(end.outcome.as_str())
    .bind(end.check_failed)
    .bind(end.reason.as_deref().map(|reason| clip(reason, 1000)))
    .execute(pool)
    .await
    .map(drop)
}

/// Tries the app could not finish because it stopped: marked interrupted at the next start.
pub async fn interrupt_open_attempts(pool: &PgPool, now: Timestamp) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE certificate_attempt SET finished_at = greatest($1, started_at), outcome = 'interrupted', \
         reason = 'The app stopped before the certificate was got.', updated_at = $1 WHERE finished_at IS NULL",
    )
    .bind(jiff_sqlx::Timestamp::from(now))
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Rule F4: Let's Encrypt's checks for a domain that failed after `since` (it allows 5 an hour). A failure exactly an
/// hour old no longer counts, so a try is free at the time the screen gives.
pub async fn failed_checks_since(pool: &PgPool, domain: &str, since: Timestamp) -> Result<Vec<Timestamp>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT finished_at FROM certificate_attempt WHERE domain = $1 AND check_failed AND finished_at > $2 \
          ORDER BY finished_at",
    )
    .bind(domain)
    .bind(jiff_sqlx::Timestamp::from(since))
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| at(row, "finished_at")).collect()
}

/// The newest tries for a domain, newest first.
pub async fn latest_attempts(pool: &PgPool, domain: &str, limit: i64) -> Result<Vec<AttemptRecord>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT attempt_id, kind, domain, port, started_at, finished_at, outcome, check_failed, reason, trace_id \
           FROM certificate_attempt WHERE domain = $1 ORDER BY started_at DESC, attempt_id DESC LIMIT $2",
    )
    .bind(domain)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(read_attempt).collect()
}

fn read_attempt(row: &PgRow) -> Result<AttemptRecord, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let port: i32 = row.try_get("port")?;
    let ended = match (at_or_none(row, "finished_at")?, row.try_get::<Option<String>, _>("outcome")?) {
        (Some(at), Some(outcome)) => Some(AttemptEnd {
            at,
            outcome: AttemptOutcome::parse(&outcome).ok_or_else(|| decode("outcome", outcome))?,
            check_failed: row.try_get("check_failed")?,
            reason: row.try_get("reason")?,
        }),
        _ => None,
    };
    Ok(AttemptRecord {
        attempt_id: row.try_get("attempt_id")?,
        kind: AttemptKind::parse(&kind).ok_or_else(|| decode("kind", kind))?,
        domain: row.try_get("domain")?,
        port: u16::try_from(port).map_err(|e| decode("port", e))?,
        started_at: at(row, "started_at")?,
        ended,
        trace_id: row.try_get("trace_id")?,
    })
}

// A receipt "from outside this PC" is one whose sender's address is not a loopback one: the local receiver hears only
// loopback senders, so every other receipt came through the internet listener. The queries below say it as
// `remote_addr !~ '^(127\.|\[::1\]|::1)'`.

fn read_outside(row: &PgRow) -> Result<OutsideMessage, sqlx::Error> {
    Ok(OutsideMessage {
        received_at: at(row, "received_at")?,
        strategy: row.try_get("strategy")?,
        instrument: row.try_get("instrument")?,
        handled_us: row.try_get("handled_us")?,
    })
}

/// Rule F7: the first and the last message from outside this PC, whatever their result.
pub async fn outside_messages(pool: &PgPool) -> Result<(Option<OutsideMessage>, Option<OutsideMessage>), sqlx::Error> {
    let first = sqlx::query(
        "SELECT received_at, strategy, instrument, handled_us FROM alert_receipt \
          WHERE remote_addr !~ '^(127\\.|\\[::1\\]|::1)' ORDER BY received_at ASC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    let last = sqlx::query(
        "SELECT received_at, strategy, instrument, handled_us FROM alert_receipt \
          WHERE remote_addr !~ '^(127\\.|\\[::1\\]|::1)' ORDER BY received_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok((first.as_ref().map(read_outside).transpose()?, last.as_ref().map(read_outside).transpose()?))
}

/// The last message from each address outside this PC that ever sent one (the Allowed senders card's "Last message").
pub async fn last_from_outside(pool: &PgPool) -> Result<Vec<(String, Timestamp)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (address) address, received_at \
           FROM (SELECT split_part(remote_addr, ':', 1) AS address, received_at FROM alert_receipt \
                  WHERE remote_addr !~ '^(127\\.|\\[::1\\]|::1)') r \
          ORDER BY address, received_at DESC",
    )
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| Ok((row.try_get("address")?, at(row, "received_at")?))).collect()
}

/// A reason cut to the column's limit, on a character boundary.
fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_outcomes_read_back() {
        for kind in [AttemptKind::First, AttemptKind::Renewal] {
            assert_eq!(AttemptKind::parse(kind.as_str()), Some(kind));
        }
        for outcome in
            [AttemptOutcome::Got, AttemptOutcome::Failed, AttemptOutcome::Cancelled, AttemptOutcome::Interrupted]
        {
            assert_eq!(AttemptOutcome::parse(outcome.as_str()), Some(outcome));
        }
        assert_eq!(AttemptKind::parse("other"), None);
    }

    #[test]
    fn key_store_entries_name_the_record() {
        let id = Uuid::nil();
        assert_eq!(account_key_entry(id), "acme-account-00000000-0000-0000-0000-000000000000.key");
        assert_eq!(certificate_key_entry(id), "certificate-00000000-0000-0000-0000-000000000000.key");
    }

    #[test]
    fn a_long_reason_is_cut_on_a_character() {
        assert_eq!(clip("ab€d", 3), "ab€");
    }
}
