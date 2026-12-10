use serde_json::{json, Value};
use svm_replay_protocol::Error;

/// Pre-execution errors have no durable engine receipt.
pub(crate) fn error_receipt(error: Error) -> Value {
    let temporary_outage = error.code == "SOURCE_UNAVAILABLE"
        && error
            .details
            .as_ref()
            .and_then(|details| details["httpStatus"].as_u64())
            == Some(503);
    let outcome = if temporary_outage {
        "ERROR"
    } else if error.code.starts_with("UNSUPPORTED_")
        || matches!(
            error.code.as_str(),
            "SOURCE_UNAVAILABLE" | "CAPABILITY_UNAVAILABLE"
        )
    {
        "UNSUPPORTED"
    } else if error.code == "NEEDS_INPUT" {
        "NEEDS_INPUT"
    } else if matches!(error.code.as_str(), "CANCELLED" | "WORKER_CANCELLED") {
        "CANCELLED"
    } else if matches!(
        error.code.as_str(),
        "SOURCE_DEADLINE" | "SOURCE_TIMEOUT" | "WORKER_TIMEOUT"
    ) {
        "TIMEOUT"
    } else {
        "ERROR"
    };
    json!({"schema":"svm-replay-cli-error/v1","outcome":outcome,"error":error})
}
