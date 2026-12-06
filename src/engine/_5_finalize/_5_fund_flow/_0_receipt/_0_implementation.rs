use super::super::{array, invalid, project, Digest, Error, Value};
use crate::shared::runtime::read_bounded_file;
use serde_json::json;
use std::path::{Component, Path};
use svm_replay_protocol::{parse_json, PreparedRequest};

const MAX_JSON: usize = 256 * 1024 * 1024;

fn integrity(detail: impl Into<String>) -> Error {
    Error::new("FUND_FLOW_INTEGRITY", detail)
}

fn read_pinned(path: &Path, digest: &Digest, limit: usize) -> Result<Vec<u8>, Error> {
    let bytes = read_bounded_file(path, limit)
        .map_err(|error| Error::new("FUND_FLOW_IO", format!("{}: {error}", path.display())))?;
    if &Digest::of(&bytes) != digest {
        return Err(integrity(format!("{} SHA-256 mismatch", path.display())));
    }
    Ok(bytes)
}

fn artifact(root: &Path, receipt: &Value, field: &str) -> Result<Vec<u8>, Error> {
    let reference = &receipt[field];
    let path = reference["file"]
        .as_str()
        .map(Path::new)
        .ok_or_else(|| integrity(format!("{field} has no file reference")))?;
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(integrity(format!("{field} must name a job-local file")));
    }
    let path = root
        .join(path)
        .canonicalize()
        .map_err(|error| Error::new("FUND_FLOW_IO", format!("{field}: {error}")))?;
    if path.parent() != Some(root) {
        return Err(integrity(format!("{field} escapes the job directory")));
    }
    let hash = reference["sha256"]
        .as_str()
        .ok_or_else(|| integrity(format!("{field} has no SHA-256")))?;
    read_pinned(&path, &Digest::new(hash)?, MAX_JSON)
}

/// Read the original from a completed, digest-pinned replay job. Counterfactuals are ignored.
pub fn project_file(receipt_path: &Path, expected: &Digest) -> Result<Value, Error> {
    let path = receipt_path.canonicalize().map_err(|error| {
        Error::new(
            "FUND_FLOW_IO",
            format!("{}: {error}", receipt_path.display()),
        )
    })?;
    let receipt_bytes = read_pinned(&path, expected, 16 * 1024 * 1024)?;
    let receipt = parse_json(&receipt_bytes)?;
    let control = &receipt["controlVerification"];
    let divergence_free = match control["schema"].as_str() {
        Some("svm-simulate-m6-verification/v1") => control.get("metadataDivergences").is_none(),
        Some("svm-simulate-m6-verification/v2") => control["metadataDivergences"]
            .as_array()
            .is_some_and(Vec::is_empty),
        _ => false,
    };
    if receipt["schema"] != "svm-replay-receipt/v1"
        || receipt["outcome"] != "COMPLETED"
        || receipt["currentStateFallback"] != false
        || receipt["verification"]["status"] != "PASS"
        || control["status"] != "PASS"
        || !divergence_free
    {
        return Err(invalid(
            "need a completed, divergence-free verified historical original",
        ));
    }
    let directory = path
        .parent()
        .ok_or_else(|| integrity("job has no directory"))?;
    let prepared = PreparedRequest::parse(&artifact(directory, &receipt, "preparedRequest")?)?;
    let output = parse_json(&artifact(directory, &receipt, "output")?)?;
    let raw = prepared.archived_block()?;
    let block = &raw["result"];
    let candidate = &prepared.candidate;
    let target = &prepared.fixture["target"];
    let index = candidate["transactionIndex"]
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .ok_or_else(|| invalid("invalid target transaction index"))?;
    let tx = array(block, "transactions")?
        .get(index)
        .ok_or_else(|| invalid("missing target transaction"))?;
    let signature = candidate["targetSignature"]
        .as_str()
        .ok_or_else(|| invalid("missing target signature"))?;
    let slot = candidate["slot"]
        .as_u64()
        .ok_or_else(|| invalid("missing target slot"))?;
    let block_hash = block["blockhash"]
        .as_str()
        .ok_or_else(|| invalid("missing block hash"))?;
    if receipt["requestId"] != prepared.request_id
        || candidate["transactionIndex"] != target["index"]
        || candidate["transactionIndex"] != output["targetIndex"]
        || target["signature"] != signature
        || target["targetSlot"] != slot
        || tx["transaction"]["signatures"][0] != signature
        || output["targetSignature"] != signature
        || output["schema"] != "svm-simulate-m6-executor-output/v1"
        || !output["runtimeBindingHash"].is_string()
        || output["runtimeBindingHash"] != control["runtimeBindingHash"]
    {
        return Err(integrity(
            "receipt, runtime or target transaction identity mismatch",
        ));
    }
    let mut flow = project(tx, &output["original"])?;
    flow["provenance"] = json!({
        "receiptSha256":expected,"preparedRequestSha256":receipt["preparedRequest"]["sha256"],
        "resultSha256":receipt["output"]["sha256"],"blockSourceSha256":prepared.block_sha256,
        "blockHash":block_hash,"slot":slot,"transactionIndex":index,"signature":signature,
        "runtimeBindingHash":output["runtimeBindingHash"],"execution":"ORIGINAL"
    });
    Ok(flow)
}
