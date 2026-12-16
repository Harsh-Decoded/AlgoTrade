//! Keeps each alert in the database as it is raised (brief ALG-8c rule B1, PICK 61). It follows the engine's events
//! like the window does, so no service waits for it: a pop-up and a desktop notification never depend on the write.
//! When the database cannot take an alert, the alert is written to the app log instead.

use sqlx::PgPool;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

use super::store::{self, NewNotice};
use crate::events::{EngineEvent, EventBus};
use crate::platform::config::TradingMode;

#[derive(Debug)]
pub(crate) struct Keeper {
    pub pool: PgPool,
    /// To say an alert was kept, so the bell reads again.
    pub bus: EventBus,
    pub mode: TradingMode,
    pub events: broadcast::Receiver<EngineEvent>,
    pub stopped: watch::Receiver<bool>,
}

impl Keeper {
    pub(crate) fn spawn(self) -> JoinHandle<()> {
        tokio::spawn(self.run())
    }

    async fn run(mut self) {
        loop {
            tokio::select! {
                biased;
                event = self.events.recv() => match event {
                    Ok(event) => self.keep(event).await,
                    Err(RecvError::Lagged(missed)) => {
                        // The alerts still popped up; only their kept copies are missing.
                        tracing::warn!(event = "notice.missed", missed, "Events came faster than they could be kept; alerts among them were not kept");
                    }
                    Err(RecvError::Closed) => return,
                },
                _ = self.stopped.changed() => {
                    self.keep_the_rest().await;
                    return;
                }
            }
        }
    }

    /// At shutdown: the alerts raised while the services stopped.
    async fn keep_the_rest(&mut self) {
        loop {
            match self.events.try_recv() {
                Ok(event) => self.keep(event).await,
                Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            }
        }
    }

    async fn keep(&self, event: EngineEvent) {
        let notice = match &event {
            EngineEvent::Notice { level, title, text, at, link } => NewNotice {
                at: *at,
                level,
                title,
                text,
                link: link.as_ref().map(|link| (link.label.as_str(), link.href.as_str())),
                test: false,
            },
            EngineEvent::TestNotice { title, text, at } => {
                NewNotice { at: *at, level: "warning", title, text, link: None, test: true }
            }
            _ => return,
        };
        match store::insert(&self.pool, &notice, self.mode).await {
            Ok(notice_id) => {
                tracing::debug!(event = "notice.kept", notice_id, level = notice.level, "Alert kept");
                self.bus.publish(EngineEvent::NoticeKept { notice_id });
            }
            Err(e) => {
                // Rule B1: the alert itself goes to the app log, so it is not lost.
                tracing::error!(
                    event = "notice.not_kept",
                    level = notice.level,
                    title = notice.title,
                    text = notice.text,
                    raised_at = %notice.at,
                    error = %e,
                    "Could not keep an alert in the database; here it is"
                );
            }
        }
    }
}
