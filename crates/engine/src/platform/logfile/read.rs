//! The App log tab and the Live log (brief ALG-8c rules D1 to D3; decision 0010; PICK 68, 69): a day's log file read
//! from its end, at most a few MB a page, so a large file opens as fast as a small one; a level filter and a search
//! over the whole line; and the lines written since the Live log last looked. Reading only: nothing is changed or
//! deleted (Q-3). The lines were redacted when they were written (D3).

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::civil::Date;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::platform::logging::LOG_FILE_STEM;

/// Lines a page shows (rule D1).
pub const PAGE_LINES: usize = 100;
/// The most a page reads from a file (rule D1: "a few MB a page").
pub const PAGE_BYTES: u64 = 4 * 1024 * 1024;

/// The level filter (rule D1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelFilter {
    WarningsAndErrors,
    #[default]
    InfoAndUp,
    Everything,
}

impl LevelFilter {
    /// A line whose level cannot be read (cut short) is always shown.
    fn keeps(self, level: Option<&str>) -> bool {
        match (self, level) {
            (LevelFilter::Everything, _) | (_, None) => true,
            (LevelFilter::InfoAndUp, Some(level)) => matches!(level, "INFO" | "WARN" | "ERROR"),
            (LevelFilter::WarningsAndErrors, Some(level)) => matches!(level, "WARN" | "ERROR"),
        }
    }
}

/// The App log tab's page (rule D1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    /// The newest day with a file when left out.
    pub day: Option<Date>,
    #[serde(default)]
    pub level: LevelFilter,
    /// Any text of the line, case ignored; `D-5092` finds the lines of that decision.
    pub search: Option<String>,
    /// "Older": where the page before stopped, from [`LogPage::older`].
    pub before: Option<u64>,
}

/// The Live log's look at the newest lines (rule D2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveQuery {
    /// The day of the file the drawer follows; when a newer file has begun, the drawer starts on it.
    pub day: Option<Date>,
    /// The drawer's cursor from its last look; the newest lines when left out.
    pub after: Option<u64>,
    #[serde(default)]
    pub level: LevelFilter,
    pub search: Option<String>,
}

/// One field of a line as written: its name and its value in JSON (`"sell"`, `1755`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogField {
    pub name: String,
    pub value: String,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// Where the line starts in its file: its key on the screen.
    pub offset: u64,
    pub at: Option<Timestamp>,
    /// `TRACE`, `DEBUG`, `INFO`, `WARN` or `ERROR`, as written.
    pub level: Option<String>,
    pub event: Option<String>,
    pub message: Option<String>,
    pub mode: Option<String>,
    pub trace_id: Option<String>,
    pub decision_id: Option<i64>,
    pub run_id: Option<String>,
    /// Every field in the order written (standard 8.2), for the opened line.
    pub fields: Vec<LogField>,
    /// The line as written, for "Copy line".
    pub text: String,
    /// Not a whole log line (cut short by a power cut): shown as it is.
    pub unreadable: bool,
}

/// What a file holds, when a page read all of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct WholeFile {
    /// The lines the filters keep.
    pub matched: u64,
    pub warnings: u64,
    pub errors: u64,
}

/// One page of the App log tab, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogPage {
    /// The day shown; none when there is no log file at all.
    pub day: Option<Date>,
    /// The days with a file, newest first (rule D1; a day the app was off has none).
    pub days: Vec<Date>,
    pub file: Option<String>,
    pub size: u64,
    pub lines: Vec<LogLine>,
    /// Where "Older" goes on from; none at the start of the file.
    pub older: Option<u64>,
    /// The counts over the whole file when the first page read all of it (a file of a few MB or less).
    pub whole: Option<WholeFile>,
}

/// The Live log's newest lines (rule D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LivePage {
    pub day: Option<Date>,
    /// The lines written since the last look, newest first; at most a page.
    pub lines: Vec<LogLine>,
    /// Where the next look starts: the end of the last whole line read.
    pub cursor: u64,
}

/// The days with a log file in `dir`, newest first.
pub fn days(dir: &Path) -> io::Result<Vec<Date>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let prefix = format!("{LOG_FILE_STEM}.");
    let mut days: Vec<Date> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.strip_prefix(&prefix)?.strip_suffix(".log")?.parse().ok()
        })
        .collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    Ok(days)
}

fn file_name(day: Date) -> String {
    format!("{LOG_FILE_STEM}.{day}.log")
}

fn path_of(dir: &Path, day: Date) -> PathBuf {
    dir.join(file_name(day))
}

/// A page of one day's file (rule D1).
pub fn page(dir: &Path, query: &LogQuery) -> io::Result<LogPage> {
    let days = days(dir)?;
    let Some(day) = query.day.or_else(|| days.first().copied()) else {
        return Ok(LogPage { day: None, days, file: None, size: 0, lines: Vec::new(), older: None, whole: None });
    };
    let file = file_name(day);
    let mut source = match File::open(path_of(dir, day)) {
        Ok(source) => source,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(LogPage {
                day: Some(day),
                days,
                file: None,
                size: 0,
                lines: Vec::new(),
                older: None,
                whole: None,
            });
        }
        Err(e) => return Err(e),
    };
    let size = source.metadata()?.len();
    let filter = Filter::new(query.level, query.search.as_deref());
    let read = page_of(&mut source, size, query.before, &filter)?;
    Ok(LogPage {
        day: Some(day),
        days,
        file: Some(file),
        size,
        lines: read.lines,
        older: read.older,
        whole: read.whole,
    })
}

/// The lines written since the drawer's last look (rule D2).
pub fn live(dir: &Path, query: &LiveQuery) -> io::Result<LivePage> {
    let Some(day) = days(dir)?.first().copied() else {
        return Ok(LivePage { day: None, lines: Vec::new(), cursor: 0 });
    };
    // A new day began a new file: start on it.
    let after = if query.day == Some(day) { query.after } else { None };
    let mut source = match File::open(path_of(dir, day)) {
        Ok(source) => source,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(LivePage { day: Some(day), lines: Vec::new(), cursor: 0 });
        }
        Err(e) => return Err(e),
    };
    let size = source.metadata()?.len();
    let filter = Filter::new(query.level, query.search.as_deref());
    let (lines, cursor) = live_of(&mut source, size, after, &filter)?;
    Ok(LivePage { day: Some(day), lines, cursor })
}

/// What a page read.
#[derive(Debug, Default)]
struct PageRead {
    lines: Vec<LogLine>,
    older: Option<u64>,
    whole: Option<WholeFile>,
}

/// The newest lines before `before` (the end of the file when none) that the filter keeps, reading at most
/// [`PAGE_BYTES`].
fn page_of(source: &mut (impl Read + Seek), size: u64, before: Option<u64>, filter: &Filter) -> io::Result<PageRead> {
    let end = before.unwrap_or(size).min(size);
    let start = end.saturating_sub(PAGE_BYTES);
    let bytes = read_range(source, start, end)?;
    let window = Window::split(start, &bytes, true);
    let matched: Vec<&(u64, &[u8])> = window.lines.iter().filter(|(_, line)| filter.keeps(line)).collect();
    let shown: Vec<&(u64, &[u8])> = matched.iter().rev().take(PAGE_LINES).copied().collect();
    let older = if matched.len() > PAGE_LINES {
        shown.last().map(|(offset, _)| *offset)
    } else {
        (window.first_whole > 0).then_some(window.first_whole)
    };
    let whole = (before.is_none() && window.first_whole == 0).then(|| WholeFile {
        matched: matched.len() as u64,
        warnings: window.lines.iter().filter(|(_, line)| level_of(line) == Some("WARN")).count() as u64,
        errors: window.lines.iter().filter(|(_, line)| level_of(line) == Some("ERROR")).count() as u64,
    });
    let lines = shown.into_iter().flat_map(|(offset, line)| read_lines(*offset, line)).collect();
    Ok(PageRead { lines, older, whole })
}

/// The whole lines after `after` (or the newest lines) that the filter keeps, newest first, and where the next look
/// starts. A line still being written waits for the next look.
fn live_of(
    source: &mut (impl Read + Seek),
    size: u64,
    after: Option<u64>,
    filter: &Filter,
) -> io::Result<(Vec<LogLine>, u64)> {
    // A cursor past the end belongs to a file that was replaced: start again from its newest lines.
    let after = after.filter(|after| *after <= size);
    let start = match after {
        Some(after) if size - after <= PAGE_BYTES => after,
        _ => size.saturating_sub(PAGE_BYTES),
    };
    let bytes = read_range(source, start, size)?;
    // Only whole lines: the bytes after the last line end are read again next time.
    let whole_end = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
    let cut_first = after != Some(start);
    let window = Window::split(start, &bytes[..whole_end], cut_first);
    let cursor = if whole_end == 0 { after.unwrap_or(start) } else { start + whole_end as u64 };
    let lines = window
        .lines
        .iter()
        .rev()
        .filter(|(_, line)| filter.keeps(line))
        .take(PAGE_LINES)
        .flat_map(|(offset, line)| read_lines(*offset, line))
        .collect();
    Ok((lines, cursor))
}

fn read_range(source: &mut (impl Read + Seek), start: u64, end: u64) -> io::Result<Vec<u8>> {
    source.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(usize::try_from(end - start).unwrap_or(0));
    source.take(end - start).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The lines of a window of a file, oldest first, with their offsets.
struct Window<'a> {
    /// Where the first whole line starts.
    first_whole: u64,
    lines: Vec<(u64, &'a [u8])>,
}

impl<'a> Window<'a> {
    /// `cut_first`: the window may start inside a line, which belongs to the page before it.
    fn split(start: u64, bytes: &'a [u8], cut_first: bool) -> Self {
        let mut from = 0;
        if cut_first
            && start > 0
            && let Some(at) = bytes.iter().position(|byte| *byte == b'\n')
        {
            from = at + 1;
        }
        let first_whole = start + from as u64;
        let mut lines = Vec::new();
        let mut offset = first_whole;
        for line in bytes[from..].split(|byte| *byte == b'\n') {
            let length = line.len() as u64 + 1;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if !line.iter().all(u8::is_ascii_whitespace) {
                lines.push((offset, line));
            }
            offset += length;
        }
        Window { first_whole, lines }
    }
}

/// The level filter and the search (rule D1).
#[derive(Debug)]
struct Filter {
    level: LevelFilter,
    search: Search,
}

#[derive(Debug)]
enum Search {
    Nothing,
    /// `D-5092`: the lines of that decision.
    Decision(i64),
    /// Any other text, in lower case.
    Text(String),
}

impl Filter {
    fn new(level: LevelFilter, search: Option<&str>) -> Self {
        let search = match search.map(str::trim).filter(|text| !text.is_empty()) {
            None => Search::Nothing,
            Some(text) => match decision_number(text) {
                Some(decision_id) => Search::Decision(decision_id),
                None => Search::Text(text.to_ascii_lowercase()),
            },
        };
        Self { level, search }
    }

    fn keeps(&self, line: &[u8]) -> bool {
        if !self.level.keeps(level_of(line)) {
            return false;
        }
        match &self.search {
            Search::Nothing => true,
            Search::Decision(decision_id) => decision_of(line) == Some(*decision_id),
            Search::Text(text) => String::from_utf8_lossy(line).to_ascii_lowercase().contains(text.as_str()),
        }
    }
}

/// `D-5092` or `d-5092` (as the app writes decision numbers); plain numbers are searched as text.
fn decision_number(text: &str) -> Option<i64> {
    let digits = text.strip_prefix("D-").or_else(|| text.strip_prefix("d-"))?;
    digits.parse().ok().filter(|number| *number > 0)
}

/// The level as written (`"level":"INFO"`), read without parsing the line.
fn level_of(line: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(field_start(line, b"\"level\":\"")?).ok()?;
    text.split('"').next()
}

/// The decision number as written (`"decision_id":5092`), read without parsing the line.
fn decision_of(line: &[u8]) -> Option<i64> {
    let rest = field_start(line, b"\"decision_id\":")?;
    let rest = rest.strip_prefix(b"\"").unwrap_or(rest);
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()
}

fn field_start<'a>(line: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let at = line.windows(key.len()).position(|window| window == key)?;
    Some(&line[at + key.len()..])
}

/// A line's fields, in the order written (the JSON object of standard 8.2).
struct Ordered(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;

        impl<'de> Visitor<'de> for Fields {
            type Value = Ordered;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a log line's JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry::<String, Value>()? {
                    fields.push(field);
                }
                Ok(Ordered(fields))
            }
        }

        deserializer.deserialize_map(Fields)
    }
}

/// The fields every line carries (standard 8.2), shown first in this order; the others follow as written.
const FIXED_FIELDS: [&str; 10] =
    ["ts", "level", "service", "version", "environment", "mode", "trace_id", "event", "message", "target"];

/// One line of the file as shown, newest first. A line cut short by a power cut has the next start's first line
/// written straight after it: that line is found again and shown on its own, after the cut part.
fn read_lines(offset: u64, line: &[u8]) -> Vec<LogLine> {
    if let Some(read) = read_line(offset, line) {
        return vec![read];
    }
    let starts = line.windows(2).enumerate().skip(1).filter(|(_, pair)| *pair == b"{\"").map(|(at, _)| at);
    for at in starts.collect::<Vec<_>>().into_iter().rev() {
        if let Some(rest) = read_line(offset + at as u64, &line[at..]) {
            return vec![rest, cut_line(offset, &line[..at])];
        }
    }
    vec![cut_line(offset, line)]
}

fn cut_line(offset: u64, line: &[u8]) -> LogLine {
    LogLine {
        offset,
        at: None,
        level: level_of(line).map(str::to_owned),
        event: None,
        message: None,
        mode: None,
        trace_id: None,
        decision_id: None,
        run_id: None,
        fields: Vec::new(),
        text: String::from_utf8_lossy(line).into_owned(),
        unreadable: true,
    }
}

/// A whole log line; `None` when it is not one.
fn read_line(offset: u64, line: &[u8]) -> Option<LogLine> {
    let text = String::from_utf8_lossy(line).into_owned();
    let Ok(Ordered(mut fields)) = serde_json::from_slice::<Ordered>(line) else {
        return None;
    };
    // The file writes the fields in name order; the fixed ones are shown first, as standard 8.2 lists them.
    fields.sort_by_key(|(name, _)| FIXED_FIELDS.iter().position(|fixed| fixed == name).unwrap_or(FIXED_FIELDS.len()));
    let text_of = |name: &str| {
        fields.iter().find(|(field, _)| field == name).and_then(|(_, value)| match value {
            Value::String(text) => Some(text.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        })
    };
    let decision_id = fields.iter().find(|(field, _)| field == "decision_id").and_then(|(_, value)| match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    });
    Some(LogLine {
        offset,
        at: text_of("ts").and_then(|ts| ts.parse().ok()),
        level: text_of("level"),
        event: text_of("event"),
        message: text_of("message"),
        mode: text_of("mode"),
        trace_id: text_of("trace_id"),
        decision_id,
        run_id: text_of("run_id"),
        fields: fields.iter().map(|(name, value)| LogField { name: name.clone(), value: value.to_string() }).collect(),
        text,
        unreadable: false,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// A line as the app writes it (platform/logging.rs): the fields in name order.
    fn line(at: &str, level: &str, event: &str, decision_id: Option<i64>) -> String {
        let mut fields = serde_json::Map::new();
        for (name, value) in [
            ("ts", at),
            ("level", level),
            ("service", "app"),
            ("version", "0.1.0+test"),
            ("environment", "test"),
            ("mode", "paper"),
            ("trace_id", "5c1e93fa7d0b4e21a8c6f2d95b3e7a40"),
            ("event", event),
            ("message", "A line"),
            ("target", "engine::test"),
        ] {
            fields.insert(name.to_owned(), Value::from(value));
        }
        if let Some(decision_id) = decision_id {
            fields.insert("decision_id".to_owned(), Value::from(decision_id));
        }
        format!("{}\n", Value::Object(fields))
    }

    /// `count` lines, one a millisecond from 09:15 IST, every tenth a warning, each of decision 5000 + i / 4.
    fn file(count: usize) -> Vec<u8> {
        let start: Timestamp = "2026-12-15T03:45:00Z".parse().unwrap();
        let mut text = String::new();
        for i in 0..count {
            let at = start.checked_add(jiff::SignedDuration::from_millis(i as i64)).unwrap();
            let level = if i % 10 == 9 { "WARN" } else { "INFO" };
            text.push_str(&line(&format!("{at:.3}"), level, "run.decided", Some(5000 + (i / 4) as i64)));
        }
        text.into_bytes()
    }

    fn read(bytes: &[u8], before: Option<u64>, filter: &Filter) -> PageRead {
        page_of(&mut Cursor::new(bytes), bytes.len() as u64, before, filter).unwrap()
    }

    fn everything() -> Filter {
        Filter::new(LevelFilter::Everything, None)
    }

    #[test]
    fn d1_reads_the_newest_lines_first_100_a_page_and_older_goes_on_to_the_first_line() {
        let bytes = file(250);
        let first = read(&bytes, None, &everything());
        assert_eq!(first.lines.len(), PAGE_LINES);
        assert_eq!(first.lines[0].at.unwrap().to_string(), "2026-12-15T03:45:00.249Z", "newest first");
        assert_eq!(first.whole, Some(WholeFile { matched: 250, warnings: 25, errors: 0 }));
        let second = read(&bytes, first.older, &everything());
        assert_eq!(second.lines[0].at.unwrap().to_string(), "2026-12-15T03:45:00.149Z", "no line twice or missed");
        assert_eq!(second.whole, None);
        let third = read(&bytes, second.older, &everything());
        assert_eq!(third.lines.len(), 50);
        assert_eq!(third.lines.last().unwrap().offset, 0);
        assert_eq!(third.older, None, "the start of the file");
    }

    #[test]
    fn d1_the_level_filter_keeps_warnings_and_errors_or_info_and_up() {
        let mut bytes = file(40);
        bytes.extend(line("2026-12-15T03:46:00.000Z", "DEBUG", "records.read", None).bytes());
        bytes.extend(line("2026-12-15T03:46:00.001Z", "ERROR", "notice.not_kept", None).bytes());
        let warnings = read(&bytes, None, &Filter::new(LevelFilter::WarningsAndErrors, None));
        assert_eq!(warnings.lines.len(), 5);
        assert_eq!(warnings.lines[0].level.as_deref(), Some("ERROR"));
        assert_eq!(warnings.whole, Some(WholeFile { matched: 5, warnings: 4, errors: 1 }));
        let info = read(&bytes, None, &Filter::new(LevelFilter::InfoAndUp, None));
        assert_eq!(info.lines.len(), 41, "everything but the DEBUG line");
        assert_eq!(read(&bytes, None, &everything()).lines.len(), 42);
    }

    #[test]
    fn d1_searches_the_whole_line_and_d_numbers_find_their_decision() {
        let bytes = file(40);
        let decision = read(&bytes, None, &Filter::new(LevelFilter::Everything, Some("D-5003")));
        assert_eq!(decision.lines.len(), 4);
        assert!(decision.lines.iter().all(|line| line.decision_id == Some(5003)));
        // As text, "5003" is also found inside other numbers of the line, as on the approved preview.
        let text = read(&bytes, None, &Filter::new(LevelFilter::Everything, Some("5003")));
        assert_eq!(text.lines.len(), 4);
        let event = read(&bytes, None, &Filter::new(LevelFilter::Everything, Some("RUN.DECIDED")));
        assert_eq!(event.lines.len(), 40, "case ignored");
        let trace = read(&bytes, None, &Filter::new(LevelFilter::Everything, Some("5c1e93fa7d0b4e21")));
        assert_eq!(trace.whole.unwrap().matched, 40);
        assert!(read(&bytes, None, &Filter::new(LevelFilter::Everything, Some("D-9999"))).lines.is_empty());
    }

    #[test]
    fn d1_an_opened_line_shows_every_field_the_fixed_ones_first() {
        let bytes = line("2026-12-15T03:45:04.259Z", "INFO", "order.sent", Some(5092));
        let page = read(bytes.as_bytes(), None, &everything());
        let line = &page.lines[0];
        let names: Vec<&str> = line.fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "ts",
                "level",
                "service",
                "version",
                "environment",
                "mode",
                "trace_id",
                "event",
                "message",
                "target",
                "decision_id"
            ]
        );
        assert_eq!(line.fields[1].value, "\"INFO\"");
        assert_eq!(line.fields[10].value, "5092");
        assert_eq!(line.decision_id, Some(5092));
        assert_eq!(line.event.as_deref(), Some("order.sent"));
        assert_eq!(line.mode.as_deref(), Some("paper"));
        assert_eq!(line.text, bytes.trim_end(), "as written");
        assert!(line.text.starts_with("{\"decision_id\":5092,"), "the file writes the fields in name order");
        assert!(!line.unreadable);
    }

    #[test]
    fn edge_a_line_cut_short_by_a_power_cut_is_shown_as_it_is_marked_unreadable() {
        let mut bytes = file(3).into_bytes_cut();
        // The app started again and wrote on after the cut line.
        bytes.extend(line("2026-12-15T04:10:00.000Z", "INFO", "app.start", None).bytes());
        let page = read(&bytes, None, &everything());
        assert_eq!(page.lines.len(), 4);
        assert_eq!(page.lines[0].event.as_deref(), Some("app.start"), "the line after the cut is not lost");
        let cut = &page.lines[1];
        assert!(cut.unreadable, "{}", cut.text);
        assert!(cut.text.starts_with("{\"decision_id\":5000,") && cut.text.len() == 120, "{}", cut.text);
        assert_eq!(cut.level.as_deref(), Some("INFO"), "what can be read of it still filters");
        assert!(page.lines.iter().filter(|line| line.unreadable).count() == 1);
    }

    trait CutLast {
        fn into_bytes_cut(self) -> Vec<u8>;
    }

    impl CutLast for Vec<u8> {
        /// Cuts the last line in the middle, without its line end.
        fn into_bytes_cut(mut self) -> Vec<u8> {
            let last_start = self[..self.len() - 1].iter().rposition(|byte| *byte == b'\n').unwrap() + 1;
            self.truncate(last_start + 120);
            self
        }
    }

    /// Counts what is read from the file.
    struct Counting<R> {
        inner: R,
        read: u64,
    }

    impl<R: Read> Read for Counting<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.read += n as u64;
            Ok(n)
        }
    }

    impl<R: Seek> Seek for Counting<R> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    #[test]
    fn edge_a_large_file_reads_a_few_mb_a_page_from_its_end_and_older_goes_on() {
        // About 24 MB of lines (a day at debug level).
        let bytes = file(100_000);
        assert!(bytes.len() as u64 > 5 * PAGE_BYTES);
        let mut source = Counting { inner: Cursor::new(&bytes), read: 0 };
        let started = std::time::Instant::now();
        let first = page_of(&mut source, bytes.len() as u64, None, &everything()).unwrap();
        let took = started.elapsed();
        assert!(source.read <= PAGE_BYTES, "read {} bytes", source.read);
        assert_eq!(first.lines.len(), PAGE_LINES);
        assert_eq!(first.whole, None, "too large to count without reading it all");
        assert!(took.as_millis() < 1_000, "{took:?}");
        // A rare search reads a window at a time; Older goes on where the window stopped.
        let mut source = Counting { inner: Cursor::new(&bytes), read: 0 };
        let rare = Filter::new(LevelFilter::Everything, Some("D-5003"));
        let window = page_of(&mut source, bytes.len() as u64, None, &rare).unwrap();
        assert!(source.read <= PAGE_BYTES);
        assert!(window.lines.is_empty());
        let mut before = window.older;
        let mut found = Vec::new();
        while let Some(at) = before {
            let next = read(&bytes, Some(at), &rare);
            found.extend(next.lines);
            before = next.older;
        }
        assert_eq!(found.len(), 4, "each line once, across the windows");
    }

    #[test]
    fn d2_the_live_log_returns_only_lines_written_since_its_last_look_and_waits_for_a_whole_line() {
        let mut bytes = file(5);
        let (lines, cursor) = live_of(&mut Cursor::new(&bytes), bytes.len() as u64, None, &everything()).unwrap();
        assert_eq!(lines.len(), 5);
        assert_eq!(cursor, bytes.len() as u64);
        let (none, same) = live_of(&mut Cursor::new(&bytes), bytes.len() as u64, Some(cursor), &everything()).unwrap();
        assert!(none.is_empty());
        assert_eq!(same, cursor);
        // A new line and half of the next one.
        let next = line("2026-12-15T03:45:01.000Z", "INFO", "match.done", None);
        let half = line("2026-12-15T03:45:01.001Z", "INFO", "run.decided", Some(5009));
        bytes.extend(next.bytes());
        bytes.extend(&half.as_bytes()[..40]);
        let (new, moved) = live_of(&mut Cursor::new(&bytes), bytes.len() as u64, Some(cursor), &everything()).unwrap();
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].event.as_deref(), Some("match.done"));
        assert_eq!(moved, cursor + next.len() as u64, "the half line waits");
        bytes.extend(&half.as_bytes()[40..]);
        let (rest, end) = live_of(&mut Cursor::new(&bytes), bytes.len() as u64, Some(moved), &everything()).unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].decision_id, Some(5009));
        assert_eq!(end, bytes.len() as u64);
        // A cursor past the end (a new file) starts again from the newest lines.
        let (again, _) =
            live_of(&mut Cursor::new(&bytes), bytes.len() as u64, Some(end + 1_000), &everything()).unwrap();
        assert_eq!(again.len(), 7);
    }

    #[test]
    fn d1_lists_the_days_with_a_file_newest_first() {
        let dir = std::env::temp_dir().join(format!("app-log-days-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["app.2026-12-14.log", "app.2026-12-15.log", "app.2026-12-11.log", "notes.txt", "app.x.log"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let days = days(&dir).unwrap();
        assert_eq!(
            days,
            [jiff::civil::date(2026, 12, 15), jiff::civil::date(2026, 12, 14), jiff::civil::date(2026, 12, 11)]
        );
        let page = page(&dir, &LogQuery { day: Some(jiff::civil::date(2026, 12, 12)), ..LogQuery::default() }).unwrap();
        assert!(page.lines.is_empty() && page.file.is_none(), "a day the app was off has no file");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(super::days(&dir).unwrap().is_empty(), "no folder yet");
    }
}
