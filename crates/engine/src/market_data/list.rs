//! The day's list in the service (rules L1-L3, L7 and L8): read back from its saved file after a restart, otherwise
//! downloaded from 08:30 IST (or when Market Data connects, if later) and tried again every 2 minutes until a list
//! passes its checks. Picked instruments that cannot be traded, and lot size or freeze quantity changes on them,
//! raise alerts.

use std::sync::Arc;

use jiff::civil::Date;
use uuid::Uuid;

use domain::instruments::{ListChange, check_instrument};

use super::service::{ListAttempt, ListTask, Notice, Service};
use super::words::{self, AlertLevel};
use crate::events::EngineEvent;
use crate::instruments::daily::{self, DownloadContext, Downloaded, ListFailure};

impl Service {
    /// After a restart, today's list comes from its saved file (rule L3: one download per trading day).
    pub async fn read_back_list(&mut self, trace_id: Uuid) {
        match daily::read_back(&self.deps.pool, &self.deps.list_dir, self.day).await {
            Ok(Some(list)) => {
                tracing::info!(event = "instrument_list.read_back", trace_id = %trace_id.simple(), trading_day = %list.trading_day, file = %list.file_name, "Today's instrument list was read back from its saved file");
                self.list = Some(Arc::new(list));
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(event = "instrument_list.read_back_failed", trace_id = %trace_id.simple(), error = %e, "Today's saved list cannot be read; it is downloaded again");
            }
        }
        match daily::last_list_day_before(&self.deps.pool, self.day).await {
            Ok(day) => self.last_list_day = day,
            Err(e) => {
                tracing::warn!(event = "instrument_list.history_failed", trace_id = %trace_id.simple(), error = %e, "Could not read the last list's day");
            }
        }
    }

    /// Starts a download with the current session, in the background.
    pub fn start_list_download(&mut self, trace_id: Uuid) {
        let Some(session) = self.session.clone() else { return };
        if self.list_task.is_some() {
            return;
        }
        self.next_task_id += 1;
        let task_id = self.next_task_id;
        let now = self.now();
        let trading_day = self.day;
        let pool = self.deps.pool.clone();
        let calendar = Arc::clone(&self.deps.calendar);
        let list_dir = self.deps.list_dir.clone();
        let clock = Arc::clone(&self.deps.clock);
        let notices = self.notices_tx.clone();
        let handle = tokio::spawn(async move {
            let context = DownloadContext {
                pool: &pool,
                client: &session.client,
                token: &session.token,
                calendar: &calendar.trading,
                list_dir: &list_dir,
                trading_day,
                started_at: now,
                trace_id,
            };
            let result = daily::download(context, || clock.now()).await;
            let _ = notices.send(Notice::ListDone { task_id, trading_day, trace_id, result: Box::new(result) });
        });
        self.list_task = Some(ListTask { id: task_id, since: now, handle });
        self.list_tries = self.list_tries.saturating_add(1);
        tracing::info!(event = "instrument_list.downloading", trace_id = %trace_id.simple(), trading_day = %trading_day, try_number = self.list_tries, "Downloading today's instrument list");
    }

    pub async fn on_list_done(
        &mut self,
        task_id: u64,
        trading_day: Date,
        trace_id: Uuid,
        result: Result<Downloaded, ListFailure>,
    ) {
        if self.list_task.as_ref().is_none_or(|task| task.id != task_id) {
            return;
        }
        self.list_task = None;
        if trading_day != self.day {
            return;
        }
        match result {
            Ok(downloaded) => self.list_in_use(downloaded, trace_id).await,
            Err(failure) => self.list_failed(failure, trace_id).await,
        }
    }

    async fn list_in_use(&mut self, downloaded: Downloaded, trace_id: Uuid) {
        let Downloaded { list, spot_quotes } = downloaded;
        for quote in spot_quotes {
            self.prices.update(quote);
        }
        let list = Arc::new(list);
        let detail = words::downloaded_detail(&list);
        self.log("instrument_list.downloaded", &detail, trace_id).await;
        tracing::info!(
            event = "instrument_list.downloaded",
            trace_id = %trace_id.simple(),
            trading_day = %list.trading_day,
            instruments = list.list.instruments.len(),
            contracts = list.list.contracts(),
            skipped_rows = list.list.skipped_rows,
            changes = list.changes.len(),
            file = %list.file_name,
            "Today's instrument list is in use"
        );
        for change in &list.changes {
            tracing::info!(event = "instrument_list.changed", trace_id = %trace_id.simple(), instrument = %change.instrument(), change = change.code(), detail = %change, "The instrument list changed");
        }
        self.list = Some(Arc::clone(&list));
        self.list_failure = None;
        self.alert_picked(&list.changes, trace_id).await;
        self.sync(trace_id, false).await;
        self.deps.bus.publish(EngineEvent::Instruments);
    }

    /// Rule L7 and PICK 9: a picked instrument that cannot be traded today, or whose lot size or freeze quantity
    /// changed, raises an alert.
    async fn alert_picked(&mut self, changes: &[ListChange], trace_id: Uuid) {
        let Some(list) = self.list.clone() else { return };
        for pick in self.picks.clone() {
            let problems = match list.list.get(&pick.key) {
                Some(instrument) => check_instrument(instrument, self.day, &self.deps.calendar.trading)
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                None => vec!["it is gone from today's instrument list".to_owned()],
            };
            if !problems.is_empty() {
                let reasons = problems.join("; ");
                tracing::error!(event = "instrument.not_tradable", trace_id = %trace_id.simple(), instrument = %pick.key, reasons = %reasons, "A picked instrument cannot be traded today");
                self.log("instrument.not_tradable", &format!("{}: {reasons}", pick.key.name), trace_id).await;
                self.alert(
                    AlertLevel::Error,
                    format!("{} is not tradable today", pick.key.name),
                    format!(
                        "{}. Nothing new opens on {} until this is fixed.",
                        words::sentence(&reasons),
                        pick.key.name
                    ),
                );
            }
            for change in changes.iter().filter(|change| change.instrument() == &pick.key) {
                if matches!(change, ListChange::LotSize { .. } | ListChange::FreezeQuantity { .. }) {
                    self.alert(AlertLevel::Warning, words::change_title(change), words::change_text(change));
                }
            }
        }
    }

    async fn list_failed(&mut self, failure: ListFailure, trace_id: Uuid) {
        let now = self.now();
        let session_ended = failure.is_session_ended();
        self.list_failure = Some(ListAttempt { at: now, reason: failure.code(), detail: failure.to_string() });
        let next = self.list_due_at(now).map(words::ist_time).unwrap_or_default();
        let (event, what) = if matches!(failure, ListFailure::Rejected(_)) {
            ("instrument_list.rejected", "Today's instrument list was refused")
        } else {
            ("instrument_list.failed", "Today's instrument list could not be downloaded")
        };
        let detail = if next.is_empty() { failure.to_string() } else { format!("{failure}; next try {next}") };
        self.log(event, &detail, trace_id).await;
        tracing::warn!(event, trace_id = %trace_id.simple(), reason = failure.code(), error = %failure, try_number = self.list_tries, "{what}; tried again in 2 minutes");
        if session_ended && let ListFailure::Xts(error) = &failure {
            let reason = error.to_string();
            self.session_ended(&reason, trace_id).await;
        }
    }
}
