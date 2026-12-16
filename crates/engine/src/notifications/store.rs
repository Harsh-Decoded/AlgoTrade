//! The kept alerts in the `notice` table (migration 0009): written once, read for the bell and the Alerts tab.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

use crate::events::NoticeLink;
use crate::platform::config::TradingMode;

/// Rows a page of the Alerts tab shows (rule B3, PICK 63).
pub const PAGE_ROWS: i64 = 100;
/// Alerts the bell's list shows (rule B2, PICK 62).
pub const BELL_ROWS: i64 = 20;

/// An alert to keep, as it was raised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNotice<'a> {
    pub at: Timestamp,
    /// `warning` or `error`.
    pub level: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    /// The button: its words and the page it opens.
    pub link: Option<(&'a str, &'a str)>,
    pub test: bool,
}

/// A kept alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptAlert {
    pub notice_id: i64,
    pub at: Timestamp,
    /// `warning` or `error` (shown as Warning and Urgent, rule B3).
    pub level: String,
    pub title: String,
    pub text: String,
    pub link: Option<NoticeLink>,
    /// A test alert from Settings (rule F3).
    pub test: bool,
}

/// The Alerts tab's filter (rule B3): a level chip and a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsQuery {
    /// `error` (Urgent) or `warning` (Warnings); every alert when left out.
    pub level: Option<String>,
    /// From 0.
    pub page: Option<u32>,
}

/// How many alerts each level chip holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct AlertCounts {
    pub all: i64,
    pub urgent: i64,
    pub warnings: i64,
}

/// One page of the Alerts tab, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertsPage {
    pub rows: Vec<KeptAlert>,
    pub counts: AlertCounts,
    /// The alerts the filter keeps, on every page.
    pub total: i64,
    pub page: u32,
    pub page_rows: i64,
}

/// The bell (rule B2): the newest alerts, and how many this PC has not shown yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BellSummary {
    pub newest: Vec<KeptAlert>,
    pub unseen: i64,
    /// Whether one of the unseen alerts is urgent (an error): the count is red, otherwise amber.
    pub urgent: bool,
}

/// Keeps one alert; returns its number.
pub async fn insert(pool: &PgPool, notice: &NewNotice<'_>, mode: TradingMode) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO notice (at, level, title, text, link_label, link_href, test, mode) \
         VALUES ($1, $2::notice_level, $3, $4, $5, $6, $7, $8::trading_mode) RETURNING notice_id",
    )
    .bind(jiff_sqlx::Timestamp::from(notice.at))
    .bind(notice.level)
    .bind(notice.title)
    .bind(notice.text)
    .bind(notice.link.map(|(label, _)| label))
    .bind(notice.link.map(|(_, href)| href))
    .bind(notice.test)
    .bind(mode.as_str())
    .fetch_one(pool)
    .await
}

pub async fn bell(pool: &PgPool, seen_through: Option<i64>) -> Result<BellSummary, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT notice_id, at, level::text AS level, title, text, link_label, link_href, test FROM notice \
         ORDER BY at DESC, notice_id DESC LIMIT $1",
    )
    .bind(BELL_ROWS)
    .fetch_all(pool)
    .await?;
    let newest = rows.iter().map(kept).collect::<Result<Vec<_>, _>>()?;
    let (unseen, urgent): (i64, Option<bool>) =
        sqlx::query_as("SELECT count(*), bool_or(level = 'error') FROM notice WHERE notice_id > $1")
            .bind(seen_through.unwrap_or(0))
            .fetch_one(pool)
            .await?;
    Ok(BellSummary { newest, unseen, urgent: urgent.unwrap_or(false) })
}

pub async fn page(pool: &PgPool, query: &AlertsQuery) -> Result<AlertsPage, sqlx::Error> {
    let level = query.level.as_deref().filter(|level| matches!(*level, "error" | "warning"));
    let page = query.page.unwrap_or(0);
    let rows = sqlx::query(
        "SELECT notice_id, at, level::text AS level, title, text, link_label, link_href, test FROM notice \
         WHERE $1::notice_level IS NULL OR level = $1::notice_level ORDER BY at DESC, notice_id DESC LIMIT $2 OFFSET $3",
    )
    .bind(level)
    .bind(PAGE_ROWS)
    .bind(i64::from(page) * PAGE_ROWS)
    .fetch_all(pool)
    .await?;
    let rows = rows.iter().map(kept).collect::<Result<Vec<_>, _>>()?;
    let (all, urgent, warnings): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE level = 'error'), count(*) FILTER (WHERE level = 'warning') \
         FROM notice",
    )
    .fetch_one(pool)
    .await?;
    let total = match level {
        Some("error") => urgent,
        Some(_) => warnings,
        None => all,
    };
    Ok(AlertsPage { rows, counts: AlertCounts { all, urgent, warnings }, total, page, page_rows: PAGE_ROWS })
}

fn kept(row: &sqlx::postgres::PgRow) -> Result<KeptAlert, sqlx::Error> {
    let label: Option<String> = row.try_get("link_label")?;
    let href: Option<String> = row.try_get("link_href")?;
    Ok(KeptAlert {
        notice_id: row.try_get("notice_id")?,
        at: row.try_get::<jiff_sqlx::Timestamp, _>("at")?.to_jiff(),
        level: row.try_get("level")?,
        title: row.try_get("title")?,
        text: row.try_get("text")?,
        link: label.zip(href).map(|(label, href)| NoticeLink { label, href }),
        test: row.try_get("test")?,
    })
}
