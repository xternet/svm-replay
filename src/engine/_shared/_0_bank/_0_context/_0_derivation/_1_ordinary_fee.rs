use super::{_0_implementation::resolve, *};

pub(super) fn v1_priority_is_zero(message: &Value) -> bool {
    message
        .get("transactionConfig")
        .and_then(|config| config.get("priorityFee"))
        .is_some_and(|priority| priority.is_null() || priority.as_u64() == Some(0))
}

/// A witness excludes messages with non-signature fees or a durable nonce.
/// Legacy/v0 have zero priority price without a compute-budget instruction;
/// v1 can set a priority fee in the message config independently of instructions.
pub(super) fn signature_count(tx: &Value) -> Result<Option<u64>> {
    let meta = field(tx, "meta")?;
    if !field(meta, "err")?.is_null() {
        return Ok(None);
    }
    let transaction = field(tx, "transaction")?;
    let message = field(transaction, "message")?;
    let config = message.get("transactionConfig");
    match tx.get("version") {
        Some(version) if version == "legacy" || version.as_u64() == Some(0) => {
            if config.is_some_and(|value| !value.is_null()) {
                return Ok(None);
            }
        }
        Some(version) if version.as_u64() == Some(1) => {
            if !v1_priority_is_zero(message) {
                return Ok(None);
            }
        }
        _ => return Ok(None),
    }
    let instructions = resolve(tx)?;
    if instructions.iter().any(|instruction| {
        matches!(
            instruction.program.as_str(),
            "ComputeBudget111111111111111111111111111111"
                | "Ed25519SigVerify111111111111111111111111111"
                | "KeccakSecp256k11111111111111111111111111111"
                | "Secp256r1SigVerify1111111111111111111111111"
        ) || (instruction.program == "11111111111111111111111111111111"
            && instruction.data.starts_with(&4u32.to_le_bytes()))
    }) {
        return Ok(None);
    }
    pubkey(field(message, "recentBlockhash")?)?;
    let signatures = integer(field(field(message, "header")?, "numRequiredSignatures")?)?;
    check(
        signatures > 0 && signatures == array(field(transaction, "signatures")?)?.len() as u64,
        "ordinary fee witness signature count differs",
    )?;
    Ok(Some(signatures))
}
