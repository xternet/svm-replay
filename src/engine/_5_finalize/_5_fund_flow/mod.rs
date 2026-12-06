//! Project a pinned historical original without running a bank or using current state.
use serde_json::{json, Value};
use svm_replay_protocol::{Digest, Error};

mod _0_receipt;
mod _1_balances;
mod _2_attribution;
pub use _0_receipt::project_file;
use _1_balances::{balances, Asset};
use _2_attribution::attribute;

const SYSTEM: &str = "11111111111111111111111111111111";
const LEGACY_TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";

fn invalid(detail: impl Into<String>) -> Error {
    Error::new("FUND_FLOW_EVIDENCE", detail)
}

fn array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], Error> {
    value[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(format!("missing or invalid {field}")))
}

fn project(transaction: &Value, original: &Value) -> Result<Value, Error> {
    let meta = &transaction["meta"];
    let success = match (original["status"].as_str(), meta.get("err")) {
        (Some("ok"), Some(Value::Null)) => true,
        (Some("err"), Some(value)) if !value.is_null() => false,
        _ => return Err(invalid("original status and archived error disagree")),
    };
    let fee = crate::shared::diff::exact_u64(&original["fee"]).map_err(invalid)?;
    if crate::shared::diff::exact_u64(&meta["fee"]).map_err(invalid)? != fee {
        return Err(invalid("original fee and archived fee disagree"));
    }
    let message = &transaction["transaction"]["message"];
    let (keys, balances) = balances(message, meta, original)?;
    let (transfers, mint_burn, unattributed, trace_attribution) =
        attribute(success, fee, message, original, &keys, &balances);
    let balances: Vec<_> = balances
        .iter()
        .filter(|row| row.delta() != Some(0))
        .map(|row| row.json(&keys))
        .collect();
    Ok(json!({
        "schema":"svm-fund-flow/v1", "outcome":"COMPLETED",
        "status":if success {"SUCCEEDED"} else {"FAILED"},
        "fees":[{"payer":keys[0],"amountAtoms":fee.to_string(),"decimals":9}],
        "balances":balances,"transfers":transfers,"mintBurn":mint_burn,
        "unattributed":unattributed,"innerInstructionAttribution":trace_attribution
    }))
}

#[cfg(test)]
mod tests;
