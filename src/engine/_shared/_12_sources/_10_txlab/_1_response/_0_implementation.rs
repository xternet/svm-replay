use super::*;

pub(in super::super::super) fn decode(
    plan: &Value,
    rpc: &Value,
    status: u16,
    body: &[u8],
) -> Result<Vec<u8>> {
    if (300..400).contains(&status) {
        return Err(
            SourceError::new("SOURCE_HTTP_ERROR", "TxLab history redirect refused")
                .details(json!({"httpStatus":status})),
        );
    }
    let body = parse_json(body)
        .map_err(|_| SourceError::new("SOURCE_INTEGRITY", "invalid TxLab history JSON"))?;
    require(
        body["schema"] == SCHEMA,
        "SOURCE_INTEGRITY",
        "TxLab reply schema mismatch",
    )?;
    let request_id = body.get("requestId");
    require(
        request_id == plan.get("requestId") || (status != 200 && request_id == Some(&Value::Null)),
        "SOURCE_INTEGRITY",
        "TxLab reply request ID mismatch",
    )?;
    if status != 200 {
        return Err(rejection(status, &body["error"]));
    }
    object(
        &body,
        &[
            "schema",
            "requestId",
            "network",
            "genesisHash",
            "op",
            "params",
            "observations",
        ],
        "SOURCE_INTEGRITY",
        "TxLab reply envelope",
    )?;
    require(
        body["network"] == NETWORK
            && body["genesisHash"] == GENESIS
            && body["op"] == plan["op"]
            && body["params"] == plan["params"],
        "SOURCE_INTEGRITY",
        "TxLab reply source or selector mismatch",
    )?;
    let obs = body["observations"]
        .as_array()
        .filter(|items| items.len() == 1)
        .ok_or_else(|| SourceError::new("SOURCE_INTEGRITY", "expected one TxLab observation"))?;
    let obs = &obs[0];
    object(
        obs,
        &["method", "params", "slot", "rawBase64", "sha256"],
        "SOURCE_INTEGRITY",
        "TxLab observation",
    )?;
    require(
        obs["method"] == rpc["method"] && obs["params"] == rpc["params"],
        "SOURCE_INTEGRITY",
        "TxLab upstream method or params mismatch",
    )?;
    let raw = canonical_base64(&obs["rawBase64"], "TxLab observation raw bytes")?;
    require(
        obs["sha256"] == json!(Digest::of(&raw)),
        "SOURCE_INTEGRITY",
        "TxLab observation digest mismatch",
    )?;
    let upstream = parse_json(&raw)
        .map_err(|_| SourceError::new("SOURCE_INTEGRITY", "invalid TxLab upstream JSON"))?;
    require(
        upstream.is_object()
            && upstream["jsonrpc"] == "2.0"
            && upstream["id"] == 1
            && upstream.get("result").is_some_and(|v| !v.is_null())
            && upstream.get("error").is_none(),
        "SOURCE_INTEGRITY",
        "TxLab upstream response envelope mismatch",
    )?;
    require(
        obs.get("slot") == Some(&observed_slot(plan, &upstream["result"])?),
        "SOURCE_INTEGRITY",
        "TxLab upstream slot differs from observation",
    )?;
    Ok(raw)
}

pub(in super::super::super) fn holder_slot(params: &Value, result: &Value) -> Result<Value> {
    let observed = slot(&result["slot"], "SOURCE_INTEGRITY", "holder result slot")?;
    let expected = slot(&params["slot"], "SOURCE_INTEGRITY", "holder query slot")?;
    require(
        observed == expected && result["mint"] == params["mint"],
        "SOURCE_CONTEXT_MISMATCH",
        "TxLab holder ranking differs from its mint or slot",
    )?;
    let limit = params["limit"]
        .as_u64()
        .ok_or_else(|| SourceError::new("SOURCE_INTEGRITY", "holder query has no limit"))?;
    require(
        result["holders"]
            .as_array()
            .is_some_and(|holders| holders.len() as u64 <= limit),
        "SOURCE_INTEGRITY",
        "TxLab holder ranking missing or over its limit",
    )?;
    Ok(json!(observed))
}

fn observed_slot(plan: &Value, result: &Value) -> Result<Value> {
    let selector = &plan["params"];
    let scope = || SourceError::new("SOURCE_INTEGRITY", "invalid TxLab observation context");
    let value = match plan["op"].as_str() {
        Some("genesis") => {
            require(
                result == GENESIS,
                "SOURCE_CONTEXT_MISMATCH",
                "TxLab upstream is not mainnet",
            )?;
            return Ok(Value::Null);
        }
        Some("transaction") => &result["slot"],
        Some("block") => &selector["slot"],
        Some("signatureStatus" | "accountAtSlot" | "features") => &result["context"]["slot"],
        Some("archiveLookup") if selector["method"] == "getTokenHoldersAtSlot" => {
            return holder_slot(selector, result);
        }
        Some("producedSlots" | "archiveLookup") => return Ok(Value::Null),
        _ => return Err(scope()),
    };
    let observed = slot(value, "SOURCE_INTEGRITY", "TxLab observed slot")?;
    match plan["op"].as_str() {
        Some("accountAtSlot") => {
            let target = slot(
                &selector["slot"],
                "SOURCE_INTEGRITY",
                "account selector slot",
            )?;
            require(
                if selector["phase"] == "end-of-slot" {
                    observed == target
                } else {
                    observed <= target
                },
                "SOURCE_CONTEXT_MISMATCH",
                "TxLab account slot outside selected boundary",
            )?;
        }
        Some("features") => {
            let min = slot(
                &selector["minContextSlot"],
                "SOURCE_INTEGRITY",
                "feature context lower bound",
            )?;
            require(
                observed >= min,
                "SOURCE_CONTEXT_MISMATCH",
                "stale TxLab feature context",
            )?;
        }
        _ => {}
    }
    Ok(json!(observed))
}

fn rejection(status: u16, error: &Value) -> SourceError {
    let (code, reason) = match (status, error["code"].as_str()) {
        (429, Some("RATE_LIMITED")) => ("SOURCE_RATE_LIMIT", "RATE_LIMITED"),
        (429, Some("BUDGET_EXHAUSTED")) => ("SOURCE_RATE_LIMIT", "BUDGET_EXHAUSTED"),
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
    let mut details = json!({"httpStatus":status,"reason":reason});
    if let Some(seconds) = error["retryAfterSeconds"]
        .as_u64()
        .filter(|n| *n <= 9_007_199_254_740_991)
    {
        details["retryAfterSeconds"] = json!(seconds);
    }
    SourceError::new(code, "TxLab history request rejected").details(details)
}
