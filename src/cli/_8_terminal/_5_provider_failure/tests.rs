use super::*;
use serde_json::json;

#[test]
fn txlab_temporary_failure_formats_one_line_and_uses_header_delay() {
    let value = json!({"outcome":"TIMEOUT","error":{
        "code":"SOURCE_TIMEOUT",
        "message":"The TxLab history request timed out, so retry in 5 seconds or use your own Alchemy key with --provider alchemy --key env:API_ALCHEMY.",
        "details":{"providerCode":"SOURCE_TIMEOUT","reason":"UPSTREAM_TIMEOUT","retryAfterSeconds":7,
            "ownKeyHint":"--provider alchemy --key env:API_ALCHEMY"}
    }});
    let error = temporary_provider_error(&value).unwrap();
    let actual = provider_failure_message(error);
    assert_eq!(actual, "The TxLab history request timed out, so retry in 7 seconds or use your own Alchemy key with --provider alchemy --key env:API_ALCHEMY.");
    assert!(!actual.contains('\n'));
}

#[test]
fn txlab_temporary_failure_without_http_delay_does_not_invent_one() {
    let value = json!({"outcome":"ERROR","error":{
        "code":"SOURCE_TRANSPORT",
        "message":"The TxLab history API is unreachable",
        "details":{"ownKeyHint":"--provider alchemy --key env:API_ALCHEMY"}
    }});
    let error = temporary_provider_error(&value).unwrap();
    assert_eq!(provider_failure_message(error), "The TxLab history API is unreachable, so retry when the service is reachable or use your own Alchemy key with --provider alchemy --key env:API_ALCHEMY.");
    let other =
        json!({"outcome":"ERROR","error":{"code":"SOURCE_RATE_LIMIT","message":"Alchemy quota"}});
    assert!(temporary_provider_error(&other).is_none());
}
