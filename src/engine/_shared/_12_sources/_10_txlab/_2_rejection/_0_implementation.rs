use super::*;

const DOCS: &str = "https://github.com/xternet/svm-replay/blob/main/docs/providers.md";
const OWN_KEY_HINT: &str = "--provider alchemy --key env:API_ALCHEMY";
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

pub(in super::super) fn rejection(
    status: u16,
    error: &Value,
    retry_after: Option<u64>,
) -> SourceError {
    let (code, fallback_reason) = match (status, error["code"].as_str()) {
        (429, Some("RATE_LIMITED")) => ("SOURCE_RATE_LIMIT", "RATE_LIMITED"),
        (429, Some("BUDGET_EXHAUSTED")) => ("SOURCE_RATE_LIMIT", "BUDGET_EXHAUSTED"),
        (503, Some("SOURCE_TIMEOUT")) => ("SOURCE_TIMEOUT", "SOURCE_TIMEOUT"),
        (503, Some("RESOURCE_LIMITED")) => ("RESOURCE_LIMITED", "RESOURCE_LIMITED"),
        (404 | 503, Some("SOURCE_UNAVAILABLE")) => ("SOURCE_UNAVAILABLE", "SOURCE_UNAVAILABLE"),
        (422, Some("UNSUPPORTED_CAPABILITY")) => {
            ("UNSUPPORTED_CAPABILITY", "UNSUPPORTED_CAPABILITY")
        }
        (413, Some("RESPONSE_TOO_LARGE")) => ("SOURCE_RESOURCE_LIMIT", "RESPONSE_TOO_LARGE"),
        (413, Some("REQUEST_TOO_LARGE")) => ("SOURCE_RESOURCE_LIMIT", "REQUEST_TOO_LARGE"),
        (400, Some("INVALID_QUERY")) => ("INVALID_QUERY", "INVALID_QUERY"),
        (502, Some("SOURCE_INTEGRITY")) => ("SOURCE_INTEGRITY", "SOURCE_INTEGRITY"),
        _ => ("SOURCE_HTTP_ERROR", "TXLAB_HTTP_FAILURE"),
    };
    let mut details = json!({"httpStatus":status, "reason":fallback_reason});
    if let Some(seconds) = retry_after.filter(|&n| n <= MAX_SAFE_INTEGER).or_else(|| {
        error["retryAfterSeconds"]
            .as_u64()
            .filter(|&n| n <= MAX_SAFE_INTEGER)
    }) {
        details["retryAfterSeconds"] = json!(seconds);
    }

    let reason = error["reason"].as_str();
    if matches!(
        (status, fallback_reason, reason),
        (
            429,
            "RATE_LIMITED",
            Some("IP_RATE_LIMIT" | "GLOBAL_RATE_LIMIT" | "QUEUE_BUSY" | "UPSTREAM_THROTTLED")
        ) | (429, "BUDGET_EXHAUSTED", Some("DAILY_BUDGET"))
            | (503, "RESOURCE_LIMITED", Some("RESOURCE_PRESSURE"))
            | (503, "SOURCE_TIMEOUT", Some("UPSTREAM_TIMEOUT"))
            | (503, "SOURCE_UNAVAILABLE", Some("API_UNAVAILABLE"))
    ) {
        details["providerCode"] = json!(fallback_reason);
        details["reason"] = json!(reason);
        details["ownKeyHint"] = json!(OWN_KEY_HINT);
        if error["docsUrl"] == DOCS {
            details["docsUrl"] = json!(DOCS);
        }
        if let Some(message) = error["message"].as_str().filter(|message| {
            !message.is_empty()
                && message.len() <= 512
                && message.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        }) {
            return SourceError::new(code, message).details(details);
        }
    }

    SourceError::new(code, "TxLab history request rejected").details(details)
}

pub(in super::super::super) fn transport_error(
    code: &'static str,
    mut details: Value,
) -> SourceError {
    details["ownKeyHint"] = json!(OWN_KEY_HINT);
    details["docsUrl"] = json!(DOCS);
    let message = if code == "SOURCE_TIMEOUT" {
        "The TxLab history request timed out"
    } else {
        "The TxLab history API is unreachable"
    };
    SourceError::new(code, message).details(details)
}
