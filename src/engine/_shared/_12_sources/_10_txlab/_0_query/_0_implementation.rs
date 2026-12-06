use super::*;

const FEATURE_PROGRAM: &str = "Feature111111111111111111111111111111111111";

fn unsupported() -> SourceError {
    SourceError::new(
        "UNSUPPORTED_CAPABILITY",
        "RPC selector is not in the TxLab history v1 contract",
    )
}

pub(in super::super::super) fn holder_params(
    mint: &Value,
    at: &Value,
    limit: &Value,
) -> Result<Value> {
    address(mint, 32, "INVALID_QUERY", "archive holder mint")?;
    let at = slot(at, "INVALID_QUERY", "archive holder slot")?;
    let limit = limit
        .as_u64()
        .filter(|n| (1..=100).contains(n))
        .ok_or_else(|| {
            SourceError::new(
                "UNSUPPORTED_CAPABILITY",
                "TxLab holder ranking limit must be 1..=100",
            )
        })?;
    Ok(json!({"mint":mint,"slot":at,"limit":limit,"sortBy":"balance_desc"}))
}

pub(in super::super::super) fn query(rpc: &Value) -> Result<Value> {
    let bad = || SourceError::new("SOURCE_INTEGRITY", "invalid native history request");
    let method = rpc["method"].as_str().ok_or_else(bad)?;
    let params = &rpc["params"];
    let opt = &params[1];
    let (op, selector, expected) = match method {
        "getGenesisHash" => ("genesis", json!({}), json!([])),
        "getTransaction" if matches!(opt["encoding"].as_str(), Some("base64" | "json")) => {
            address(&params[0], 64, "INVALID_QUERY", "transaction signature")?;
            (
                "transaction",
                json!({"signature":params[0],"view":opt["encoding"]}),
                json!([params[0],{"commitment":"finalized","encoding":opt["encoding"],
                    "maxSupportedTransactionVersion":1}]),
            )
        }
        "getSignatureStatuses" => {
            let signatures = params[0]
                .as_array()
                .filter(|items| (1..=16).contains(&items.len()))
                .ok_or_else(unsupported)?;
            let mut seen = BTreeSet::new();
            for sig in signatures {
                address(sig, 64, "INVALID_QUERY", "status signature")?;
                require(
                    seen.insert(text(sig, "INVALID_QUERY", "status signature")?),
                    "INVALID_QUERY",
                    "duplicate status signature",
                )?;
            }
            (
                "signatureStatus",
                json!({"signatures":signatures}),
                json!([signatures,{"searchTransactionHistory":true}]),
            )
        }
        "getBlock" => {
            let view = match (opt["encoding"].as_str(), opt["transactionDetails"].as_str()) {
                (Some("json"), Some("none")) => "metadata",
                (Some("json"), Some("full")) => "json-full",
                (Some("base64"), Some("full")) => "base64-full",
                _ => return Err(unsupported()),
            };
            let target = slot(&params[0], "INVALID_QUERY", "block slot")?;
            (
                "block",
                json!({"slot":target,"view":view}),
                json!([target,{"commitment":"finalized","encoding":opt["encoding"],
                    "transactionDetails":opt["transactionDetails"],"rewards":true,
                    "maxSupportedTransactionVersion":1}]),
            )
        }
        "getAccountInfo" => {
            address(&params[0], 32, "INVALID_QUERY", "account pubkey")?;
            let (field, phase) = if opt.get("lastUpdateBeforeSlot").is_some() {
                ("lastUpdateBeforeSlot", "last-write-at-or-before-slot")
            } else {
                ("slot", "end-of-slot")
            };
            let boundary = slot(&opt[field], "INVALID_QUERY", "account boundary")?;
            let target = if field == "slot" {
                boundary
            } else {
                boundary.checked_sub(1).ok_or_else(unsupported)?
            };
            let mut options = json!({"commitment":"finalized","encoding":"base64"});
            options[field] = json!(boundary);
            (
                "accountAtSlot",
                json!({"slot":target,"phase":phase,"pubkeys":[params[0]]}),
                json!([params[0], options]),
            )
        }
        "getBlocks" => {
            let start = slot(&params[0], "INVALID_QUERY", "produced range start")?;
            let end = slot(&params[1], "INVALID_QUERY", "produced range end")?;
            require(
                end.checked_sub(start).is_some_and(|span| span < 2048),
                "UNSUPPORTED_CAPABILITY",
                "TxLab produced range exceeds 2048 slots",
            )?;
            (
                "producedSlots",
                json!({"startSlot":start,"endSlot":end}),
                json!([start,end,{"commitment":"finalized","minContextSlot":end}]),
            )
        }
        "getProgramAccounts" if params[0] == FEATURE_PROGRAM => {
            let min = slot(&opt["minContextSlot"], "INVALID_QUERY", "feature context")?;
            (
                "features",
                json!({"minContextSlot":min}),
                json!([FEATURE_PROGRAM,{"commitment":"finalized","encoding":"base64",
                    "withContext":true,"minContextSlot":min}]),
            )
        }
        "getTokenHoldersAtSlot" => {
            let expected = holder_params(&params["mint"], &params["slot"], &params["limit"])?;
            (
                "archiveLookup",
                json!({"method":method,"mint":expected["mint"],"slot":expected["slot"],"limit":expected["limit"]}),
                expected,
            )
        }
        "getSignaturesForAddress" => {
            address(&params[0], 32, "INVALID_QUERY", "archive address")?;
            let limit = opt["limit"]
                .as_u64()
                .filter(|n| (1..=100).contains(n))
                .ok_or_else(unsupported)?;
            let mut cfg = json!({"commitment":"finalized","limit":limit});
            let mut selector = json!({"method":method,"address":params[0],"limit":limit});
            for field in ["before", "until"] {
                if let Some(cursor) = opt.get(field) {
                    address(cursor, 64, "INVALID_QUERY", "archive signature cursor")?;
                    cfg[field] = cursor.clone();
                    selector[field] = cursor.clone();
                }
            }
            ("archiveLookup", selector, json!([params[0], cfg]))
        }
        _ => return Err(unsupported()),
    };
    require(
        *rpc == json!({"jsonrpc":"2.0","id":1,"method":method,"params":expected}),
        "UNSUPPORTED_CAPABILITY",
        "native RPC request does not match the TxLab selector",
    )?;
    let request_id = value_hash("txlab-wire-request/v1", rpc)?;
    Ok(json!({"schema":SCHEMA,"requestId":request_id,"network":NETWORK,"op":op,"params":selector}))
}
