//! The day's instrument list (rules L1-L3, L8, L9; PICK 5 and 8): downloaded from the Market Data provider, checked,
//! kept as a compressed file in the data folder with its SHA-256 in the database, summarised per instrument for the
//! screens and the next day's changes, and read back from the file after a restart (one download per trading day).

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::OnceLock;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use thiserror::Error;
use uuid::Uuid;

use domain::instruments::{
    ContractIndex, ExpiryKind, ExpirySummary, InstrumentKey, InstrumentList, InstrumentSummary, ListChange,
    ListRejected, UnderlyingKind, build_list, changes, summarize,
};
use domain::market_time::TradingCalendar;
use domain::orders::ContractSize;
use domain::strike::PLAN_STRIKE_WINDOW_PERCENT;

use crate::brokers::xts::master::{IndexLists, read_index_entry, read_master};
use crate::brokers::xts::quotes::Touchline;
use crate::brokers::xts::rest::{XtsClient, XtsError};
use crate::brokers::xts::{InstrumentRef, Segment};
use crate::instruments::picks::read_exchange;
use crate::platform::config::Secret;

/// The provider's name in file names.
const PROVIDER: &str = "xts";
const INDEX_LIST_NSE: &str = "== index_list NSECM";
const INDEX_LIST_BSE: &str = "== index_list BSECM";
const MASTER: &str = "== master";
/// The longest detail kept with a download row.
const DETAIL_CHARS: usize = 400;

/// The list in use today, with what the screens show about it.
#[derive(Debug, Clone)]
pub struct DayList {
    pub trading_day: Date,
    pub download_id: Uuid,
    pub downloaded_at: Timestamp,
    pub list: InstrumentList,
    pub summaries: BTreeMap<InstrumentKey, InstrumentSummary>,
    /// Since `previous_day`'s list (rule L8).
    pub changes: Vec<ListChange>,
    pub previous_day: Option<Date>,
    pub file_name: String,
    pub file_bytes: u64,
    /// The list's contracts by instrument id, made the first time a screen names a broker's contract (brief ALG-6
    /// rule C3). Start it as `OnceLock::new()`.
    pub(crate) contracts: OnceLock<ContractIndex>,
}

impl DayList {
    /// The list's contracts by exchange and instrument id, for naming the broker's orders and positions.
    pub fn contracts(&self) -> &ContractIndex {
        self.contracts.get_or_init(|| ContractIndex::new(&self.list))
    }
}

/// A download's result: the list now in use, and the spot quotes read for it, which the price book takes.
#[derive(Debug, Clone)]
pub struct Downloaded {
    pub list: DayList,
    pub spot_quotes: Vec<Touchline>,
}

/// Why no list came into use.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ListFailure {
    #[error("{0}")]
    Rejected(ListRejected),
    #[error("{0}")]
    Xts(XtsError),
    #[error("the list could not be saved: {0}")]
    Save(String),
    #[error("the saved list could not be read: {0}")]
    Damaged(String),
}

impl ListFailure {
    /// The reason stored with the download row.
    pub const fn code(&self) -> &'static str {
        match self {
            ListFailure::Rejected(rejected) => rejected.code(),
            ListFailure::Xts(error) => error.code(),
            ListFailure::Save(_) => "save_failed",
            ListFailure::Damaged(_) => "damaged",
        }
    }

    /// Whether the session must be renewed before trying again.
    pub fn is_session_ended(&self) -> bool {
        matches!(self, ListFailure::Xts(XtsError::SessionEnded { .. }))
    }
}

/// What a download needs.
#[derive(Debug, Clone, Copy)]
pub struct DownloadContext<'a> {
    pub pool: &'a PgPool,
    pub client: &'a XtsClient,
    pub token: &'a Secret,
    pub calendar: &'a TradingCalendar,
    pub list_dir: &'a Path,
    pub trading_day: Date,
    pub started_at: Timestamp,
    pub trace_id: Uuid,
}

/// Downloads, checks and keeps the day's list (rules L1-L3). Every try is recorded, whatever its outcome; the caller
/// gets the list in use or why there is none.
pub async fn download(context: DownloadContext<'_>, now: impl Fn() -> Timestamp) -> Result<Downloaded, ListFailure> {
    let result = fetch_and_keep(&context, &now).await;
    if let Err(failure) = &result {
        let detail = clip(&failure.to_string());
        let outcome = if matches!(failure, ListFailure::Rejected(_)) { "rejected" } else { "failed" };
        let recorded = sqlx::query(
            "INSERT INTO instrument_list_download (download_id, trading_day, started_at, finished_at, outcome, reason, \
             detail, trace_id) VALUES ($1, $2, $3, $4, $5::instrument_list_outcome, $6, $7, $8)",
        )
        .bind(Uuid::new_v4())
        .bind(jiff_sqlx::Date::from(context.trading_day))
        .bind(jiff_sqlx::Timestamp::from(context.started_at))
        .bind(jiff_sqlx::Timestamp::from(now().max(context.started_at)))
        .bind(outcome)
        .bind(failure.code())
        .bind(&detail)
        .bind(context.trace_id)
        .execute(context.pool)
        .await;
        if let Err(e) = recorded {
            tracing::error!(event = "instrument_list.record_failed", trace_id = %context.trace_id.simple(), error = %e, "Could not record the failed download");
        }
    }
    result
}

async fn fetch_and_keep(
    context: &DownloadContext<'_>,
    now: &impl Fn() -> Timestamp,
) -> Result<Downloaded, ListFailure> {
    let (client, token) = (context.client, context.token);
    let nse = client.index_list(token, Segment::NseCash).await.map_err(ListFailure::Xts)?;
    let bse = client.index_list(token, Segment::BseCash).await.map_err(ListFailure::Xts)?;
    let master = client.master(token, &Segment::ALL).await.map_err(ListFailure::Xts)?;
    let text = SavedList { nse, bse, master };
    let list = text.read(context.trading_day)?;
    let spot_quotes = spot_quotes(client, token, &list).await.map_err(ListFailure::Xts)?;
    let spots: HashMap<InstrumentRef, Decimal> =
        spot_quotes.iter().map(|quote| (quote.instrument, quote.last_price)).collect();
    let summaries = summaries(&list, &spots, context.trading_day, context.calendar);
    let file_name = format!("{}_{PROVIDER}.txt.gz", context.trading_day);
    let header = format!(
        "# instrument list | provider {PROVIDER} | trading day {} | downloaded {}",
        context.trading_day, context.started_at
    );
    let (sha256, bytes) = save_file(context.list_dir.join(&file_name), header, text).await?;
    let download_id = Uuid::new_v4();
    let downloaded_at = now().max(context.started_at);
    store_in_use(
        context,
        &DownloadRow { download_id, downloaded_at, file_name: &file_name, sha256, bytes },
        &list,
        &summaries,
    )
    .await
    .map_err(|e| ListFailure::Save(e.to_string()))?;
    let (previous_day, changes) = changes_since_last_list(context.pool, context.trading_day, &summaries)
        .await
        .map_err(|e| ListFailure::Save(e.to_string()))?;
    let list = DayList {
        trading_day: context.trading_day,
        download_id,
        downloaded_at,
        list,
        summaries,
        changes,
        previous_day,
        file_name,
        file_bytes: bytes,
        contracts: OnceLock::new(),
    };
    Ok(Downloaded { list, spot_quotes })
}

/// Reads back the day's list in use from its saved file, after a restart (rule L3: one download per trading day).
/// `None` when no list is in use for the day.
pub async fn read_back(pool: &PgPool, list_dir: &Path, trading_day: Date) -> Result<Option<DayList>, ListFailure> {
    let row = sqlx::query(
        "SELECT download_id, finished_at, file_name, file_sha256, file_bytes FROM instrument_list_download \
         WHERE trading_day = $1 AND outcome = 'in_use'",
    )
    .bind(jiff_sqlx::Date::from(trading_day))
    .fetch_optional(pool)
    .await
    .map_err(|e| ListFailure::Damaged(e.to_string()))?;
    let Some(row) = row else { return Ok(None) };
    let download_id: Uuid = row.get("download_id");
    let finished_at: jiff_sqlx::Timestamp = row.get("finished_at");
    let file_name: String = row.get("file_name");
    let sha256: String = row.get("file_sha256");
    let file_bytes: i64 = row.get("file_bytes");
    let path = list_dir.join(&file_name);
    let text = tokio::task::spawn_blocking(move || read_file(&path, &sha256))
        .await
        .map_err(|e| ListFailure::Damaged(e.to_string()))??;
    let list = text.read(trading_day)?;
    let summaries = read_summaries(pool, trading_day).await.map_err(|e| ListFailure::Damaged(e.to_string()))?;
    let (previous_day, changes) = changes_since_last_list(pool, trading_day, &summaries)
        .await
        .map_err(|e| ListFailure::Damaged(e.to_string()))?;
    Ok(Some(DayList {
        trading_day,
        download_id,
        downloaded_at: finished_at.to_jiff(),
        list,
        summaries,
        changes,
        previous_day,
        file_name,
        file_bytes: u64::try_from(file_bytes).unwrap_or(0),
        contracts: OnceLock::new(),
    }))
}

/// The day of the last list in use before `trading_day`, if any.
pub async fn last_list_day_before(pool: &PgPool, trading_day: Date) -> Result<Option<Date>, sqlx::Error> {
    let day: Option<jiff_sqlx::Date> = sqlx::query_scalar(
        "SELECT max(trading_day) FROM instrument_list_download WHERE outcome = 'in_use' AND trading_day < $1",
    )
    .bind(jiff_sqlx::Date::from(trading_day))
    .fetch_one(pool)
    .await?;
    Ok(day.map(|day| day.to_jiff()))
}

/// The three parts of a download, as kept in the saved file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SavedList {
    nse: Vec<String>,
    bse: Vec<String>,
    master: String,
}

impl SavedList {
    fn read(&self, trading_day: Date) -> Result<InstrumentList, ListFailure> {
        let indices = IndexLists {
            nse: self.nse.iter().filter_map(|entry| read_index_entry(entry)).collect(),
            bse: self.bse.iter().filter_map(|entry| read_index_entry(entry)).collect(),
        };
        build_list(trading_day, read_master(&self.master, &indices)).map_err(ListFailure::Rejected)
    }

    fn to_text(&self, header: &str) -> String {
        let mut text = String::with_capacity(self.master.len() + 4096);
        for line in [header, INDEX_LIST_NSE].into_iter().chain(self.nse.iter().map(String::as_str)) {
            text.push_str(line);
            text.push('\n');
        }
        for line in [INDEX_LIST_BSE].into_iter().chain(self.bse.iter().map(String::as_str)) {
            text.push_str(line);
            text.push('\n');
        }
        text.push_str(MASTER);
        text.push('\n');
        text.push_str(&self.master);
        text
    }

    fn from_text(text: &str) -> Option<Self> {
        let (_, rest) = text.split_once(&format!("{INDEX_LIST_NSE}\n"))?;
        let (nse, rest) = rest.split_once(&format!("{INDEX_LIST_BSE}\n"))?;
        let (bse, master) =
            rest.split_once(&format!("{MASTER}\n")).or_else(|| rest.strip_suffix(MASTER).map(|bse| (bse, "")))?;
        let lines = |part: &str| part.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect();
        Some(Self { nse: lines(nse), bse: lines(bse), master: master.to_owned() })
    }
}

/// Compresses and writes the list (through a temporary file, so a half-written file never has the final name);
/// gives the SHA-256 and size of the stored bytes.
async fn save_file(path: PathBuf, header: String, text: SavedList) -> Result<(String, u64), ListFailure> {
    tokio::task::spawn_blocking(move || -> Result<(String, u64), String> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(text.to_text(&header).as_bytes()).map_err(|e| e.to_string())?;
        let bytes = encoder.finish().map_err(|e| e.to_string())?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let partial = path.with_extension("partial");
        std::fs::write(&partial, &bytes).map_err(|e| format!("{}: {e}", partial.display()))?;
        std::fs::rename(&partial, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok((sha256_hex(&bytes), u64::try_from(bytes.len()).unwrap_or(u64::MAX)))
    })
    .await
    .map_err(|e| ListFailure::Save(e.to_string()))?
    .map_err(ListFailure::Save)
}

fn read_file(path: &Path, expected_sha256: &str) -> Result<SavedList, ListFailure> {
    let bytes = std::fs::read(path).map_err(|e| ListFailure::Damaged(format!("{}: {e}", path.display())))?;
    if sha256_hex(&bytes) != expected_sha256 {
        return Err(ListFailure::Damaged(format!("{} has changed since it was saved", path.display())));
    }
    let mut text = String::new();
    GzDecoder::new(bytes.as_slice()).read_to_string(&mut text).map_err(|e| ListFailure::Damaged(e.to_string()))?;
    SavedList::from_text(&text).ok_or_else(|| ListFailure::Damaged(format!("{} is not a saved list", path.display())))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The spot quotes of the list's instruments now (for the strike gap near spot, rule L5, and the screens).
pub async fn spot_quotes(
    client: &XtsClient,
    token: &Secret,
    list: &InstrumentList,
) -> Result<Vec<Touchline>, XtsError> {
    let mut refs: Vec<InstrumentRef> = list
        .instruments
        .values()
        .filter_map(|instrument| instrument.spot.as_ref())
        .map(|spot| InstrumentRef { segment: Segment::cash(spot.exchange), instrument_id: spot.instrument_id })
        .collect();
    refs.sort();
    refs.dedup();
    client.quotes(token, &refs).await
}

fn summaries(
    list: &InstrumentList,
    spots: &HashMap<InstrumentRef, Decimal>,
    today: Date,
    calendar: &TradingCalendar,
) -> BTreeMap<InstrumentKey, InstrumentSummary> {
    list.instruments
        .values()
        .map(|instrument| {
            let spot = instrument.spot.as_ref().and_then(|spot| {
                spots.get(&InstrumentRef { segment: Segment::cash(spot.exchange), instrument_id: spot.instrument_id })
            });
            let summary = summarize(instrument, spot.copied(), today, calendar, PLAN_STRIKE_WINDOW_PERCENT);
            (instrument.key.clone(), summary)
        })
        .collect()
}

/// One stored expiry of a day summary.
#[derive(Debug, Serialize, Deserialize)]
struct StoredExpiry {
    expiry: Date,
    kind: String,
    lot_size: Option<u32>,
    freeze_quantity: Option<u32>,
    tick_size: Option<String>,
    strikes: u32,
    strike_gap: Option<String>,
}

impl StoredExpiry {
    fn new(summary: &ExpirySummary) -> Self {
        Self {
            expiry: summary.expiry,
            kind: summary.kind.as_str().to_owned(),
            lot_size: summary.size.map(|size| size.lot_size),
            freeze_quantity: summary.size.map(|size| size.freeze_quantity),
            tick_size: summary.tick_size.map(|tick| tick.to_string()),
            strikes: summary.strikes,
            strike_gap: summary.strike_gap.map(|gap| gap.to_string()),
        }
    }

    fn summary(&self) -> ExpirySummary {
        let decimal = |text: &Option<String>| text.as_deref().and_then(|text| Decimal::from_str(text).ok());
        ExpirySummary {
            expiry: self.expiry,
            kind: if self.kind == ExpiryKind::Weekly.as_str() { ExpiryKind::Weekly } else { ExpiryKind::Monthly },
            size: self
                .lot_size
                .zip(self.freeze_quantity)
                .map(|(lot_size, freeze_quantity)| ContractSize { lot_size, freeze_quantity }),
            tick_size: decimal(&self.tick_size),
            strikes: self.strikes,
            strike_gap: decimal(&self.strike_gap),
        }
    }
}

/// The parts of a list in use that its download row keeps.
struct DownloadRow<'a> {
    download_id: Uuid,
    downloaded_at: Timestamp,
    file_name: &'a str,
    sha256: String,
    bytes: u64,
}

/// Writes the download row and the day summaries in one transaction (standard 11.7).
async fn store_in_use(
    context: &DownloadContext<'_>,
    row: &DownloadRow<'_>,
    list: &InstrumentList,
    summaries: &BTreeMap<InstrumentKey, InstrumentSummary>,
) -> Result<(), sqlx::Error> {
    let mut tx = context.pool.begin().await?;
    let detail = format!("{} instruments, {} contracts", list.instruments.len(), list.contracts());
    sqlx::query(
        "INSERT INTO instrument_list_download (download_id, trading_day, started_at, finished_at, outcome, reason, \
         detail, contracts, skipped_rows, file_name, file_sha256, file_bytes, trace_id) \
         VALUES ($1, $2, $3, $4, 'in_use', 'in_use', $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(row.download_id)
    .bind(jiff_sqlx::Date::from(context.trading_day))
    .bind(jiff_sqlx::Timestamp::from(context.started_at))
    .bind(jiff_sqlx::Timestamp::from(row.downloaded_at))
    .bind(clip(&detail))
    .bind(i32::try_from(list.contracts()).unwrap_or(i32::MAX))
    .bind(i32::try_from(list.skipped_rows).unwrap_or(i32::MAX))
    .bind(row.file_name)
    .bind(&row.sha256)
    .bind(i64::try_from(row.bytes).unwrap_or(i64::MAX))
    .bind(context.trace_id)
    .execute(&mut *tx)
    .await?;
    for summary in summaries.values() {
        let expiries: Vec<StoredExpiry> = summary.expiries.iter().map(StoredExpiry::new).collect();
        let problems: Vec<_> =
            summary.problems.iter().map(|p| json!({ "code": p.code(), "text": p.to_string() })).collect();
        sqlx::query(
            "INSERT INTO instrument_day (trading_day, exchange, name, download_id, kind, spot_name, strike_gap, \
             expiries, problems) VALUES ($1, $2, $3, $4, $5::underlying_kind, $6, $7::numeric, $8, $9)",
        )
        .bind(jiff_sqlx::Date::from(context.trading_day))
        .bind(summary.key.exchange.as_str())
        .bind(&summary.key.name)
        .bind(row.download_id)
        .bind(summary.kind.as_str())
        .bind(summary.spot_name.as_deref())
        .bind(summary.strike_gap.map(|gap| gap.to_string()))
        .bind(serde_json::to_value(&expiries).unwrap_or_default())
        .bind(serde_json::Value::Array(problems))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// A day's stored summaries. Problems are not read back: the caller checks the list again (rule L7 is
/// deterministic), and the changes do not depend on them.
async fn read_summaries(
    pool: &PgPool,
    trading_day: Date,
) -> Result<BTreeMap<InstrumentKey, InstrumentSummary>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT exchange, name, kind::text AS kind, spot_name, strike_gap::text AS strike_gap, expiries \
         FROM instrument_day WHERE trading_day = $1",
    )
    .bind(jiff_sqlx::Date::from(trading_day))
    .fetch_all(pool)
    .await?;
    let mut summaries = BTreeMap::new();
    for row in rows {
        let key = InstrumentKey::new(read_exchange(&row.get::<String, _>("exchange"))?, row.get::<String, _>("name"));
        let expiries: Vec<StoredExpiry> =
            serde_json::from_value(row.get("expiries")).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
        let summary = InstrumentSummary {
            key: key.clone(),
            kind: if row.get::<String, _>("kind") == "stock" { UnderlyingKind::Stock } else { UnderlyingKind::Index },
            spot_name: row.get("spot_name"),
            strike_gap: row.get::<Option<String>, _>("strike_gap").and_then(|gap| Decimal::from_str(&gap).ok()),
            expiries: expiries.iter().map(StoredExpiry::summary).collect(),
            problems: Vec::new(),
        };
        summaries.insert(key, summary);
    }
    Ok(summaries)
}

/// What changed since the last list in use before `trading_day` (rule L8).
async fn changes_since_last_list(
    pool: &PgPool,
    trading_day: Date,
    today: &BTreeMap<InstrumentKey, InstrumentSummary>,
) -> Result<(Option<Date>, Vec<ListChange>), sqlx::Error> {
    let Some(previous_day) = last_list_day_before(pool, trading_day).await? else {
        return Ok((None, Vec::new()));
    };
    let before: Vec<InstrumentSummary> = read_summaries(pool, previous_day).await?.into_values().collect();
    let now: Vec<InstrumentSummary> = today.values().cloned().collect();
    Ok((Some(previous_day), changes(&before, &now, trading_day)))
}

fn clip(text: &str) -> String {
    text.chars().take(DETAIL_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SavedList {
        SavedList {
            nse: vec!["NIFTY 50_26000".to_owned(), "NIFTY BANK_26001".to_owned()],
            bse: vec!["SENSEX_26065".to_owned()],
            master: "NSEFO|1|2|NIFTY\nNSEFO|2|2|NIFTY".to_owned(),
        }
    }

    #[test]
    fn l9_the_saved_text_reads_back_as_it_was() {
        let text = sample().to_text("# header");
        assert!(text.starts_with("# header\n== index_list NSECM\nNIFTY 50_26000\n"));
        assert_eq!(SavedList::from_text(&text), Some(sample()));
        let empty = SavedList { nse: vec![], bse: vec![], master: String::new() };
        assert_eq!(SavedList::from_text(&empty.to_text("# h")), Some(empty));
        assert_eq!(SavedList::from_text("not a list"), None);
    }

    #[test]
    fn l9_a_saved_file_is_checked_against_its_checksum() {
        let folder = std::env::temp_dir().join(format!("algotrade-list-{}", Uuid::new_v4().simple()));
        let path = folder.join("2026-12-14_xts.txt.gz");
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let (sha256, bytes) = runtime.block_on(save_file(path.clone(), "# h".to_owned(), sample())).unwrap();
        assert!(bytes > 0);
        assert_eq!(read_file(&path, &sha256).unwrap(), sample());
        assert!(matches!(read_file(&path, &"0".repeat(64)), Err(ListFailure::Damaged(_))));
        assert!(!path.with_extension("partial").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn l9_stored_expiries_keep_sizes_ticks_and_gaps() {
        let summary = ExpirySummary {
            expiry: jiff::civil::date(2026, 12, 15),
            kind: ExpiryKind::Weekly,
            size: Some(ContractSize { lot_size: 65, freeze_quantity: 1801 }),
            tick_size: Some(Decimal::new(5, 2)),
            strikes: 182,
            strike_gap: Some(Decimal::from(50)),
        };
        let stored: StoredExpiry =
            serde_json::from_value(serde_json::to_value(StoredExpiry::new(&summary)).unwrap()).unwrap();
        assert_eq!(stored.summary(), summary);
        let disagreeing = ExpirySummary { size: None, ..summary.clone() };
        assert_eq!(StoredExpiry::new(&disagreeing).summary(), disagreeing);
    }

    #[test]
    fn failure_reasons_have_stable_codes() {
        assert_eq!(ListFailure::Rejected(ListRejected::NoOptions).code(), "no_options");
        assert_eq!(ListFailure::Xts(XtsError::Timeout { secs: 180 }).code(), "timeout");
        assert_eq!(ListFailure::Save(String::new()).code(), "save_failed");
        assert!(
            ListFailure::Xts(XtsError::SessionEnded { code: String::new(), description: String::new() })
                .is_session_ended()
        );
    }
}
