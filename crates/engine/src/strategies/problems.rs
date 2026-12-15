//! The strategies service's refusals as problem answers (standard 12.3): plain words, a stable code and the trace id.

use uuid::Uuid;

use domain::strategy::StrategyName;

use crate::platform::db;
use crate::platform::keystore::KeyStoreError;
use crate::problem::Problem;

pub(super) fn invalid(trace_id: Uuid, code: &str, detail: impl Into<String>) -> Problem {
    Problem::new(400, code, detail, trace_id)
}

pub(super) fn name_taken(name: &StrategyName, trace_id: Uuid) -> Problem {
    Problem::new(
        409,
        "strategies.name_taken",
        format!("A strategy named {name} already exists (retired strategies keep their names)."),
        trace_id,
    )
}

pub(super) fn not_found(trace_id: Uuid) -> Problem {
    Problem::new(404, "strategies.not_found", "That strategy does not exist.", trace_id)
}

pub(super) fn key_store_problem(error: &KeyStoreError, trace_id: Uuid) -> Problem {
    tracing::warn!(event = "strategy.key_store_unavailable", trace_id = %trace_id.simple(), error = %error, "The key store cannot keep the secret code");
    Problem::new(
        503,
        "strategies.key_store_unavailable",
        format!(
            "The computer's key store is not available, so the secret code cannot be kept ({error}). Nothing was saved."
        ),
        trace_id,
    )
}

pub(super) fn save_failed(error: &sqlx::Error, trace_id: Uuid) -> Problem {
    tracing::error!(event = "strategy.save_failed", trace_id = %trace_id.simple(), error = %error, "Could not save the change");
    Problem::new(
        503,
        "strategies.save_failed",
        format!("The change could not be saved: {}. Nothing was changed.", db::describe(error)),
        trace_id,
    )
}

pub(super) fn unavailable(error: &sqlx::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "strategies.unavailable", trace_id = %trace_id.simple(), error = %error, "Could not read the strategies");
    Problem::new(
        503,
        "strategies.unavailable",
        format!("Could not read the strategies: {}.", db::describe(error)),
        trace_id,
    )
}
