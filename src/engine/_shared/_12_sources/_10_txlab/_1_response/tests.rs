use super::super::_0_query::query;
use super::*;

#[test]
fn txlab_limit_matrix_preserves_typed_provider_diagnostics() {
    const DOCS: &str = "https://github.com/xternet/svm-replay/blob/main/docs/providers.md";
    const HINT: &str = "--provider alchemy --key env:API_ALCHEMY";
    let fixture = parse_json(include_bytes!("../wire-genesis.json")).unwrap();
    let rpc = &fixture["upstreamRequest"];
    let plan = query(rpc).unwrap();
    for (status, wire_code, reason, delay, mapped, text) in [
        (
            429,
            "RATE_LIMITED",
            "IP_RATE_LIMIT",
            37,
            "SOURCE_RATE_LIMIT",
            "The TxLab quota for this IP is full",
        ),
        (
            429,
            "RATE_LIMITED",
            "GLOBAL_RATE_LIMIT",
            29,
            "SOURCE_RATE_LIMIT",
            "The TxLab service-wide quota is full",
        ),
        (
            429,
            "RATE_LIMITED",
            "QUEUE_BUSY",
            1,
            "SOURCE_RATE_LIMIT",
            "The TxLab history queue is busy",
        ),
        (
            429,
            "BUDGET_EXHAUSTED",
            "DAILY_BUDGET",
            120,
            "SOURCE_RATE_LIMIT",
            "The TxLab daily history budget is exhausted",
        ),
        (
            503,
            "RESOURCE_LIMITED",
            "RESOURCE_PRESSURE",
            5,
            "RESOURCE_LIMITED",
            "TxLab history is under resource pressure",
        ),
        (
            503,
            "SOURCE_TIMEOUT",
            "UPSTREAM_TIMEOUT",
            5,
            "SOURCE_TIMEOUT",
            "The TxLab history request timed out",
        ),
        (
            503,
            "SOURCE_UNAVAILABLE",
            "API_UNAVAILABLE",
            5,
            "SOURCE_UNAVAILABLE",
            "The TxLab history API is temporarily unavailable",
        ),
        (
            429,
            "RATE_LIMITED",
            "UPSTREAM_THROTTLED",
            11,
            "SOURCE_RATE_LIMIT",
            "The upstream history provider is throttling TxLab",
        ),
    ] {
        let unit = if delay == 1 { "second" } else { "seconds" };
        let message =
            format!("{text}, so retry in {delay} {unit} or use your own Alchemy key with {HINT}.");
        let body = json!({"schema":SCHEMA,"requestId":null,"error":{
            "code":wire_code,"reason":reason,"message":message,"retryAfterSeconds":delay,"docsUrl":DOCS
        }});
        let failure = decode(&plan, rpc, status, body.to_string().as_bytes(), None).unwrap_err();
        assert_eq!(failure.code, mapped, "{reason}");
        assert_eq!(failure.message, message, "{reason}");
        let details = failure.details.unwrap();
        assert_eq!(details["providerCode"], wire_code, "{reason}");
        assert_eq!(details["reason"], reason);
        assert_eq!(details["retryAfterSeconds"], delay);
        assert_eq!(details["httpStatus"], status);
        assert_eq!(details["docsUrl"], DOCS);
        assert_eq!(details["ownKeyHint"], HINT);
    }
}

#[test]
fn txlab_retry_after_header_takes_priority_and_removes_control_text() {
    let fixture = parse_json(include_bytes!("../wire-genesis.json")).unwrap();
    let rpc = &fixture["upstreamRequest"];
    let plan = query(rpc).unwrap();
    let body = json!({"schema":SCHEMA, "requestId":null,"error":{
        "code":"RATE_LIMITED","reason":"QUEUE_BUSY","message":"bad\x1b[31m",
        "retryAfterSeconds":1,"docsUrl":"https://unrelated.example/",
    }});
    let failure = decode(&plan, rpc, 429, body.to_string().as_bytes(), Some(7)).unwrap_err();
    assert_eq!(failure.message, "TxLab history request rejected");
    let details = failure.details.unwrap();
    assert_eq!(details["retryAfterSeconds"], 7);
    assert_eq!(details["reason"], "QUEUE_BUSY");
    assert!(details.get("docsUrl").is_none());
}
