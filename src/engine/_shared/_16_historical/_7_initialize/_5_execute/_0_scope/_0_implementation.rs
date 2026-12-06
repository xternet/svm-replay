use super::*;

pub(in super::super) const MAX_BATCH: usize = svm_replay_protocol::MAX_BUNDLE;

pub(in super::super) fn batch_scope(
    base: &[String],
    variants: &[WhatIf],
    supports_overrides: bool,
) -> Result<Vec<String>, Error> {
    if !(1..=MAX_BATCH).contains(&variants.len()) {
        return Err(invalid(format!(
            "slot-start batch requires 1 to {MAX_BATCH} independent alternatives"
        )));
    }
    let mut union = BTreeSet::new();
    for variant in variants {
        if variant.mode != WhatIfMode::Replace
            || !variant
                .transactions_base64
                .as_ref()
                .is_some_and(|wires| wires.len() == 1)
        {
            return Err(invalid("each batch alternative requires one replacement transaction; use an ordered payload for sequences"));
        }
        // Evaluate each override in its own alternative. An override may omit
        // that alternative's unavailable before-image, never another's.
        union.extend(variant_scope(base, variant, supports_overrides)?);
    }
    Ok(union.into_iter().collect())
}

pub(in super::super) fn variant_scope(
    base: &[String],
    payload: &WhatIf,
    supports_overrides: bool,
) -> Result<Vec<String>, Error> {
    let mut accounts = base.to_vec();
    payload.validate()?;
    if !payload.state_overrides.is_empty() && !supports_overrides {
        return Err(Error::new(
            "CAPABILITY_UNAVAILABLE",
            "installed worker does not support initialized account overrides",
        ));
    }
    for entry in &payload.state_overrides {
        if !accounts.contains(&entry.pubkey) {
            accounts.push(entry.pubkey.clone());
        }
    }
    let transactions = payload
        .transactions_base64
        .as_ref()
        .ok_or_else(|| invalid("initialized-slot execution requires a transaction payload"))?;
    for wire in transactions {
        let decoded = svm_replay_protocol::transaction::decode(wire)?;
        let message = &decoded["transaction"]["message"];
        for key in message["accountKeys"]
            .as_array()
            .ok_or_else(|| invalid("payload keys missing"))?
        {
            let key = key
                .as_str()
                .ok_or_else(|| invalid("payload address malformed"))?;
            if !accounts.iter().any(|id| id == key) {
                accounts.push(key.into());
            }
        }
        for lookup in message["addressTableLookups"]
            .as_array()
            .ok_or_else(|| invalid("payload lookup tables missing"))?
        {
            let key = lookup["accountKey"]
                .as_str()
                .ok_or_else(|| invalid("payload lookup address missing"))?;
            if !accounts.iter().any(|id| id == key) {
                accounts.push(key.into());
            }
        }
    }
    // A complete replacement or explicit deletion defines the requested state
    // without claiming an unavailable historical before-image.
    accounts.retain(|key| {
        !payload.state_overrides.iter().any(|entry| {
            &entry.pubkey == key
                && (entry.owner.is_some() || entry.lamports.as_deref() == Some("0"))
        })
    });
    Ok(accounts)
}
