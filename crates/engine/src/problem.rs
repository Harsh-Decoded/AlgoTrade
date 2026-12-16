//! Error bodies in the RFC 9457 "problem details" shape (decision 0019), used by the alert receiver and the desktop
//! commands alike. Each carries a stable module code and the trace id, so a reported error leads to its log lines
//! (standard 9.10, 12.3). JSON field names are snake_case in every contract of this project.

use std::collections::BTreeMap;

use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// No problem-type pages exist, so this is always `about:blank` and `title` is the HTTP status phrase.
    #[serde(rename = "type")]
    pub problem_type: &'static str,
    pub title: &'static str,
    pub status: u16,
    /// A plain sentence for the person reading it: what went wrong and what to do.
    pub detail: String,
    /// Stable machine-readable code, `<module>.<reason>`, such as `signals.not_authorised`.
    pub code: String,
    /// Written as 32 hex digits, the way every log line writes it, so the two can be matched.
    #[serde(with = "uuid::serde::simple")]
    pub trace_id: Uuid,
    /// A form's problems, field by field, in the words shown next to each field (an RFC 9457 extension member); only
    /// on a form's answer. Boxed, so every result that can fail with a problem stays small.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Box<BTreeMap<String, String>>>,
}

impl Problem {
    pub fn new(status: u16, code: impl Into<String>, detail: impl Into<String>, trace_id: Uuid) -> Self {
        Self {
            problem_type: "about:blank",
            title: status_phrase(status),
            status,
            detail: detail.into(),
            code: code.into(),
            trace_id,
            fields: None,
        }
    }

    /// The same problem with a form's field problems.
    #[must_use]
    pub fn with_fields(mut self, fields: BTreeMap<String, String>) -> Self {
        self.fields = Some(Box::new(fields));
        self
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}, trace id {})", self.detail, self.code, self.trace_id.simple())
    }
}

impl std::error::Error for Problem {}

const fn status_phrase(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}
