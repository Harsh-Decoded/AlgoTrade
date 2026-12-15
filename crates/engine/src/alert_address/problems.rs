//! The alert address service's refusals as problem answers (standard 12.3): plain words, a stable code and the trace id.

use jiff::Timestamp;
use uuid::Uuid;

use crate::market_data::words::ist_time;
use crate::platform::db;
use crate::platform::keystore::KeyStoreError;
use crate::problem::Problem;

pub(super) fn invalid(trace_id: Uuid, code: &str, detail: impl Into<String>) -> Problem {
    Problem::new(400, code, detail, trace_id)
}

pub(super) fn not_saved(trace_id: Uuid) -> Problem {
    Problem::new(
        409,
        "alert_address.not_saved",
        "Save the alert domain and the port on this PC first (steps 1 and 2).",
        trace_id,
    )
}

pub(super) fn busy(trace_id: Uuid) -> Problem {
    Problem::new(
        409,
        "alert_address.getting",
        "A certificate is being got. Wait for it, or cancel it, then try again.",
        trace_id,
    )
}

pub(super) fn not_listening(problem: &str, trace_id: Uuid) -> Problem {
    Problem::new(
        409,
        "alert_address.not_listening",
        format!("{problem} Let's Encrypt's check needs this PC to listen on the port."),
        trace_id,
    )
}

pub(super) fn not_agreed(trace_id: Uuid) -> Problem {
    Problem::new(
        400,
        "alert_address.not_agreed",
        "Tick \"I agree to Let's Encrypt's Subscriber Agreement\" first.",
        trace_id,
    )
}

/// Rule F4: Let's Encrypt allows 5 failed checks an hour for one domain.
pub(super) fn too_many_checks(free_at: Timestamp, trace_id: Uuid) -> Problem {
    Problem::new(
        429,
        "alert_address.too_many_checks",
        format!(
            "Let's Encrypt allows 5 failed checks an hour for one domain, and 5 failed in the last hour. Fix the router \
             and firewall rules, then try again after {} IST.",
            ist_time(free_at)
        ),
        trace_id,
    )
}

pub(super) fn no_certificate(trace_id: Uuid) -> Problem {
    Problem::new(409, "alert_address.no_certificate", "There is no certificate to renew yet. Get one first.", trace_id)
}

pub(super) fn key_store_problem(error: &KeyStoreError, trace_id: Uuid) -> Problem {
    tracing::warn!(event = "certificate.key_store_unavailable", trace_id = %trace_id.simple(), error = %error, "The key store cannot keep the certificate's keys");
    Problem::new(
        503,
        "alert_address.key_store_unavailable",
        format!(
            "The computer's key store is not available, so the certificate's private key cannot be kept ({error}). \
             Nothing was asked of Let's Encrypt."
        ),
        trace_id,
    )
}

pub(super) fn save_failed(error: &sqlx::Error, trace_id: Uuid) -> Problem {
    tracing::error!(event = "alert_address.save_failed", trace_id = %trace_id.simple(), error = %error, "Could not save the change");
    Problem::new(
        503,
        "alert_address.save_failed",
        format!("The change could not be saved: {}. Nothing was changed.", db::describe(error)),
        trace_id,
    )
}

pub(super) fn unavailable(error: &sqlx::Error) -> Problem {
    let trace_id = Uuid::new_v4();
    tracing::warn!(event = "alert_address.unavailable", trace_id = %trace_id.simple(), error = %error, "Could not read the alert address");
    Problem::new(
        503,
        "alert_address.unavailable",
        format!("Could not read the alert address: {}.", db::describe(error)),
        trace_id,
    )
}
