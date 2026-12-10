use serde_json::Value;

#[cfg(test)]
mod tests;

pub(super) fn provider_failure_message(error: &Value) -> String {
    let details = &error["details"];
    let message = error["message"].as_str().expect("typed provider message");
    let summary = message
        .split_once(", so retry in ")
        .map_or(message, |(summary, _)| summary);
    let summary = summary.trim_end_matches(['.', '!', '?']);
    let retry = match details["retryAfterSeconds"].as_u64() {
        Some(1) => "retry in 1 second".to_owned(),
        Some(seconds) => format!("retry in {seconds} seconds"),
        None => "retry when the service is reachable".to_owned(),
    };
    let hint = details["ownKeyHint"]
        .as_str()
        .expect("typed provider key hint");
    format!("{summary}, so {retry} or use your own Alchemy key with {hint}.")
}

pub(crate) fn temporary_provider_error(value: &Value) -> Option<&Value> {
    fn temporary(error: &&Value) -> bool {
        matches!(
            error["code"].as_str(),
            Some(
                "SOURCE_RATE_LIMIT"
                    | "RESOURCE_LIMITED"
                    | "SOURCE_TIMEOUT"
                    | "SOURCE_UNAVAILABLE"
                    | "SOURCE_TRANSPORT"
            )
        ) && error["message"].as_str().is_some()
            && error["details"]["ownKeyHint"] == "--provider alchemy --key env:API_ALCHEMY"
    }
    let error = value.get("error")?;
    Some(error)
        .filter(temporary)
        .or_else(|| error.pointer("/details/sourceError").filter(temporary))
}
