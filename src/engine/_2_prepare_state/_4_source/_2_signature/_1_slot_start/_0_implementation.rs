use super::*;
use serde_json::json;

/// Acquire the exact finalized produced slot, never a successor or an original signature.
pub fn prepare_slot_start_with_registry(
    slot: u64,
    source: &AlchemySource,
    catalog: &InstalledCatalog,
    limits: Limits,
    registry: &Registry,
) -> Result<InitializationRequest, Error> {
    limits.validate()?;
    let (record, parent) = discover_exact_slot(slot, source)?;
    initialization_from_block(
        &record,
        parent,
        format!("slot-start-{slot}"),
        catalog,
        limits,
        registry,
    )
}

pub(super) fn discover_exact_slot(
    slot: u64,
    source: &AlchemySource,
) -> Result<(Value, u64), Error> {
    if !(1..=9_007_199_254_740_991).contains(&slot) {
        return Err(Error::new(
            "INVALID_SELECTOR",
            "slot start requires a positive safe integer",
        ));
    }
    let record = source.discover_block(slot).map_err(|error| {
        let rpc_code = error
            .details
            .as_ref()
            .and_then(|d| d.pointer("/rpcCode"))
            .and_then(Value::as_i64);
        if error.code == "SOURCE_UNAVAILABLE"
            || (error.code == "SOURCE_RPC_ERROR"
                && matches!(rpc_code, Some(-32004 | -32007 | -32009)))
        {
            Error::new(
                "SOURCE_UNAVAILABLE",
                format!("finalized block for exact slot {slot} is unavailable"),
            )
            .with_details(json!({"slot":slot,"sourceError":error}))
        } else {
            source_error(error)
        }
    })?;
    if record["query"]["slot"].as_u64() != Some(slot) {
        return Err(Error::new(
            "SOURCE_CONTEXT_MISMATCH",
            "exact slot source returned a different slot",
        ));
    }
    let raw = raw_block(&record)?;
    let block = svm_replay_protocol::parse_json(&raw)?;
    let parent = block["result"]["parentSlot"]
        .as_u64()
        .filter(|parent| *parent < slot)
        .ok_or_else(|| {
            Error::new(
                "SOURCE_CONTEXT_MISMATCH",
                "exact slot block has no prior parent",
            )
        })?;
    Ok((record, parent))
}
