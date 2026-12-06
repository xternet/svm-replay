use super::*;

pub fn prepare(
    signature: &str,
    source: &AlchemySource,
    catalog: &InstalledCatalog,
    replacement: Option<String>,
    overrides: Option<Value>,
    limits: Limits,
) -> Result<HistoricalRequest, Error> {
    prepare_with_registry(
        signature,
        source,
        catalog,
        replacement,
        overrides,
        limits,
        &Registry::bundled()?,
    )
}

fn binding(
    slot: u64,
    genesis: &str,
    catalog: &InstalledCatalog,
    registry: &Registry,
    required: &[&str],
) -> Result<(String, Value), Error> {
    registry.select_installed(slot, genesis, &catalog.manifest.workers, required)
}

fn genesis(record: &Value) -> Result<&str, Error> {
    record["query"]["genesisHash"]
        .as_str()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "block source network missing"))
}

pub(in super::super) fn raw_block(record: &Value) -> Result<Vec<u8>, Error> {
    let bytes = record
        .pointer("/provenance/responseBodyBase64")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "block evidence missing"))?;
    STANDARD
        .decode(bytes)
        .map_err(|e| Error::new("SOURCE_INTEGRITY", e.to_string()))
}

pub fn prepare_initialization_with_registry(
    after: u64,
    source: &AlchemySource,
    catalog: &InstalledCatalog,
    limits: Limits,
    registry: &Registry,
) -> Result<crate::shared::historical::InitializationRequest, Error> {
    limits.validate()?;
    let record = source.discover_next_block(after).map_err(source_error)?;
    initialization_from_block(
        &record,
        after,
        format!("after-slot-{after}"),
        catalog,
        limits,
        registry,
    )
}

pub(in super::super) fn initialization_from_block(
    record: &Value,
    after_slot: u64,
    request_id: String,
    catalog: &InstalledCatalog,
    limits: Limits,
    registry: &Registry,
) -> Result<crate::shared::historical::InitializationRequest, Error> {
    let slot = record["query"]["slot"]
        .as_u64()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "selected produced slot missing"))?;
    let genesis = genesis(record)?;
    let (family, runtime_binding) = binding(
        slot,
        genesis,
        catalog,
        registry,
        &["native-initialized-slot/v1"],
    )?;
    let raw = raw_block(record)?;
    let request = crate::shared::historical::InitializationRequest {
        schema: "svm-historical-initialization-request/v1".into(),
        request_id,
        family,
        genesis_hash: genesis.into(),
        after_slot,
        slot,
        raw_block_base64: STANDARD.encode(&raw),
        block_sha256: svm_replay_protocol::Digest::of(&raw),
        parent_block_sha256: None,
        cursor_absence_proof: None,
        runtime_binding,
        extra_accounts: Vec::new(),
        limits,
    };
    request.validate()?;
    Ok(request)
}

fn from_block(
    signature: &str,
    record: &Value,
    family: String,
    binding: Value,
    replacement: Option<String>,
    overrides: Option<Value>,
    limits: Limits,
) -> Result<HistoricalRequest, Error> {
    let raw = raw_block(record)?;
    let genesis_hash = genesis(record)?.to_owned();
    let request = HistoricalRequest {
        schema: "svm-replay-historical/v1".into(),
        request_id: format!("tx-{signature}"),
        family,
        genesis_hash,
        candidate: boundary(&raw, signature, &binding)?,
        runtime_binding: binding,
        replacement_transaction_base64: replacement,
        requested_account_overrides: overrides,
        what_if: None,
        extra_accounts: Vec::new(),
        after_slot: None,
        bank_inputs: Vec::new(),
        metadata_policy: MetadataPolicy::ArchivedComputeMeterWarning,
        limits,
    };
    request.validate()?;
    Ok(request)
}

pub fn prepare_with_registry(
    signature: &str,
    source: &AlchemySource,
    catalog: &InstalledCatalog,
    replacement: Option<String>,
    overrides: Option<Value>,
    limits: Limits,
    registry: &Registry,
) -> Result<HistoricalRequest, Error> {
    limits.validate()?;
    crate::shared::progress::phase(crate::shared::progress::Phase::LocatingTransaction);
    let lookup = source
        .discover_transaction(signature)
        .map_err(source_error)?;
    let slot = lookup["slot"]
        .as_u64()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "lookup slot missing"))?;
    let record = source.discover_block(slot).map_err(source_error)?;
    let raw = raw_block(&record)?;
    let required = if needs_v1(&raw, signature)? {
        &["native-transaction-v1/v1"][..]
    } else {
        &[][..]
    };
    let (family, binding) = binding(slot, genesis(&record)?, catalog, registry, required)?;
    from_block(
        signature,
        &record,
        family,
        binding,
        replacement,
        overrides,
        limits,
    )
}

pub(super) fn needs_v1(raw: &[u8], signature: &str) -> Result<bool, Error> {
    let block = svm_replay_protocol::parse_json(raw)?;
    let rows = block["result"]["transactions"]
        .as_array()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "full block transactions missing"))?;
    // Earlier block transactions may not be part of the selected dependency prefix.
    for tx in rows {
        if tx
            .pointer("/transaction/signatures/0")
            .and_then(Value::as_str)
            == Some(signature)
        {
            return Ok(tx["version"].as_u64() == Some(1));
        }
    }
    Err(Error::new(
        "HISTORICAL_BOUNDARY",
        "signature missing from finalized block",
    ))
}

pub fn prepare_after_slot_with_registry(
    after: u64,
    source: &AlchemySource,
    catalog: &InstalledCatalog,
    replacement: Option<String>,
    overrides: Option<Value>,
    limits: Limits,
    registry: &Registry,
) -> Result<HistoricalRequest, Error> {
    limits.validate()?;
    crate::shared::progress::phase(crate::shared::progress::Phase::LocatingTransaction);
    let record = source.discover_next_block(after).map_err(source_error)?;
    let slot = record["query"]["slot"]
        .as_u64()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "selected produced slot missing"))?;
    let raw = raw_block(&record)?;
    let block = svm_replay_protocol::parse_json(&raw)?;
    let transactions = block["result"]["transactions"]
        .as_array()
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "full block transactions missing"))?;
    let first = transactions.first().ok_or_else(|| Error::new("UNSUPPORTED_HISTORICAL_BOUNDARY",
        format!("produced slot {slot} is empty; initialized empty-block boundaries are not available yet")))?;
    let signature = first
        .pointer("/transaction/signatures/0")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "first archived signature missing"))?;
    let required = if first["version"].as_u64() == Some(1) {
        &["native-transaction-v1/v1"][..]
    } else {
        &[][..]
    };
    let (family, binding) = binding(slot, genesis(&record)?, catalog, registry, required)?;
    let mut request = from_block(
        signature,
        &record,
        family,
        binding,
        replacement,
        overrides,
        limits,
    )?;
    request.after_slot = Some(after);
    request.request_id = format!("after-slot-{after}");
    request.validate()?;
    Ok(request)
}
