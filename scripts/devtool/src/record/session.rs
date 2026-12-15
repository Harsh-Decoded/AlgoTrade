//! The recording file (every secret replaced before a line is written) and the REST calls that write into it.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use reqwest::Method;
use rustls::ClientConfig;
use serde_json::{Value, json};

use engine::brokers::ServerAddress;
use engine::brokers::xts::API_PATH;
use engine::platform::config::Secret;

use super::RECORDINGS_DIR;
use crate::setup::DEV_DIR;

/// One JSON line per answer and frame; every secret is replaced before a line is written.
pub(super) struct Recording {
    file: BufWriter<File>,
    pub(super) path: PathBuf,
    redactions: Vec<(String, &'static str)>,
    lines: u64,
}

impl Recording {
    pub(super) fn create() -> Result<Self, String> {
        let dir = Path::new(DEV_DIR).join(RECORDINGS_DIR);
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let stamp = Timestamp::now().in_tz("Asia/Kolkata").map_err(|e| e.to_string())?.strftime("%Y-%m-%d_%H%M%S");
        let path = dir.join(format!("xts-{stamp}.jsonl"));
        let file = File::create_new(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        Ok(Self { file: BufWriter::new(file), path, redactions: Vec::new(), lines: 0 })
    }

    /// From now on `secret` is written as `placeholder`, also where it appears escaped inside a JSON text.
    pub(super) fn redact(&mut self, secret: &str, placeholder: &'static str) {
        if secret.is_empty() {
            return;
        }
        let escaped = serde_json::to_string(secret).unwrap_or_default();
        let escaped = escaped.trim_matches('"');
        if escaped != secret {
            self.redactions.push((escaped.to_owned(), placeholder));
        }
        self.redactions.push((secret.to_owned(), placeholder));
    }

    fn write(&mut self, line: &Value) -> Result<(), String> {
        let mut text = line.to_string();
        for (secret, placeholder) in &self.redactions {
            text = text.replace(secret.as_str(), placeholder);
        }
        writeln!(self.file, "{text}").map_err(|e| format!("cannot write {}: {e}", self.path.display()))?;
        self.lines += 1;
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<(PathBuf, u64), String> {
        self.file.flush().map_err(|e| format!("cannot write {}: {e}", self.path.display()))?;
        Ok((self.path, self.lines))
    }
}

/// An XTS answer as received.
pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) ms: u128,
    /// The parsed body: XTS's `{type, code, description, result}`, or the raw text when it is not JSON.
    pub(super) body: Value,
}

impl Answer {
    pub(super) async fn of(request: reqwest::RequestBuilder) -> Self {
        let started = Instant::now();
        match request.send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                let text = response.text().await.unwrap_or_default();
                let body = serde_json::from_str(&text).unwrap_or(Value::String(text));
                Answer { status, ms: started.elapsed().as_millis(), body }
            }
            Err(e) => Answer { status: 0, ms: started.elapsed().as_millis(), body: json!({ "error": e.to_string() }) },
        }
    }

    /// The `result` of a successful answer (XTS sometimes wraps the answer in a one-element list).
    pub(super) fn result(&self) -> Option<&Value> {
        let answer = match &self.body {
            Value::Array(items) if items.len() == 1 => &items[0],
            other => other,
        };
        (answer.get("type").and_then(Value::as_str) == Some("success")).then(|| answer.get("result")).flatten()
    }
}

/// Whether an answer's body goes into the recording whole, or its caller keeps a sample (the instrument list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Body {
    Whole,
    Sample,
}

pub(super) struct Session {
    pub(super) http: reqwest::Client,
    pub(super) server: ServerAddress,
    pub(super) tls: Arc<ClientConfig>,
    pub(super) recording: Recording,
    pub(super) token: Option<Secret>,
    /// Lines of the summary, printed and written last.
    pub(super) summary: Vec<String>,
}

impl Session {
    pub(super) async fn call(
        &mut self,
        name: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
        limit: Duration,
    ) -> Answer {
        self.call_keeping(name, method, path, body, limit, Body::Whole).await
    }

    pub(super) async fn call_keeping(
        &mut self,
        name: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
        limit: Duration,
        keep: Body,
    ) -> Answer {
        let (path_only, query) = path.split_once('?').unwrap_or((path, ""));
        let mut url = self.server.join(&format!("{API_PATH}{path_only}"));
        if !query.is_empty() {
            url.set_query(Some(query));
        }
        let mut request = self.http.request(method.clone(), url).timeout(limit);
        if let Some(token) = &self.token {
            request = request.header("authorization", token.expose());
        }
        if let Some(body) = &body {
            request = request.json(body);
        }
        let answer = Answer::of(request).await;
        // the instrument list is far too large to keep whole: its caller writes a sample instead
        let kept = match keep {
            Body::Whole => answer.body.clone(),
            Body::Sample => json!("(a sample follows in the master_sample line)"),
        };
        let line = json!({
            "kind": "rest", "at": Timestamp::now(), "name": name, "method": method.as_str(), "path": path,
            "request": body, "status": answer.status, "ms": answer.ms, "body": kept,
        });
        self.write(&line);
        answer
    }

    pub(super) fn write(&mut self, line: &Value) {
        if let Err(e) = self.recording.write(line) {
            eprintln!("devtool: {e}");
        }
    }

    pub(super) fn say(&mut self, line: String) {
        println!("{line}");
        self.summary.push(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_secret_is_replaced_before_a_line_is_written_also_when_escaped() {
        let dir = std::env::temp_dir().join(format!("xts-record-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.jsonl");
        let mut recording = Recording {
            file: BufWriter::new(File::create(&path).unwrap()),
            path: path.clone(),
            redactions: Vec::new(),
            lines: 0,
        };
        recording.redact("tok.en-123", "<token>");
        recording.redact("se\"cret", "<secret>");
        recording.redact("", "<user>");
        recording.write(&json!({ "body": "token tok.en-123 and se\"cret", "nested": { "t": "tok.en-123" } })).unwrap();
        let (path, lines) = recording.finish().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(lines, 1);
        assert!(!text.contains("tok.en-123") && !text.contains(r#"se\"cret"#) && !text.contains("se\"cret"), "{text}");
        assert!(text.contains("<token>") && text.contains("<secret>"));
        fs::remove_dir_all(dir).unwrap();
    }
}
