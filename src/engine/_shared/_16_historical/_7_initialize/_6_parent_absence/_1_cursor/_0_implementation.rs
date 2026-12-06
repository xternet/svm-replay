use super::*;

pub(super) fn queries(proof: &CursorAbsenceProof, genesis: &str, parent: u64) -> (Value, Value) {
    (
        json!({"kind":"account","genesisHash":genesis,"slot":parent,
            "pubkey":proof.pubkey,"phase":"last-write-at-or-before-slot"}),
        json!({"kind":"block","genesisHash":genesis,"slot":proof.write_slot,
            "blockEvidenceSha256":proof.write_block_sha256}),
    )
}

pub(super) fn value_pin(value: &Value) -> Digest {
    Digest::of(format!("m11-source-value/v1\n{value}\n"))
}

pub(in super::super::super) fn acquire(
    proof: &CursorAbsenceProof,
    history: &mut History<'_>,
    parent: u64,
) -> Result<Value, Error> {
    let (cursor_query, block_query) = queries(proof, &history.genesis, parent);
    let mut cursor = history.read(&cursor_query)?["value"].clone();
    cursor
        .as_object_mut()
        .ok_or_else(|| invalid("archived cursor value missing"))?
        .remove("role");
    let block = history.read(&block_query)?["value"].clone();
    Ok(json!({"cursor":cursor,"block":block}))
}

pub(in super::super::super) fn validate<'a>(
    proof: Option<&CursorAbsenceProof>,
    evidence: Option<&Value>,
    journal: &[Value],
    genesis: &str,
    parent: u64,
    accounts: &'a [Value],
    target: &Value,
) -> Result<Cow<'a, [Value]>, Error> {
    let (proof, evidence) = match (proof, evidence) {
        (None, None) => return Ok(Cow::Borrowed(accounts)),
        (Some(proof), Some(evidence)) => (proof, evidence),
        _ => {
            return Err(invalid(
                "cursor absence proof and retained evidence must both be present",
            ))
        }
    };
    let image = accounts
        .iter()
        .find(|row| {
            row["pubkey"] == proof.pubkey
                && row["role"] == "application"
                && row["presence"] == "absent"
                && row["sourceSlot"] == parent
        })
        .ok_or_else(|| invalid("cursor absence requires an exact-parent null application image"))?;
    match coverage(std::slice::from_ref(image), target, parent, None) {
        Ok(()) => {}
        Err(error) if unproved(&error) => {}
        Err(error) => return Err(error),
    }
    let cursor = &evidence["cursor"];
    let closure = &evidence["block"];
    if proof.write_slot >= parent
        || *cursor
            != json!({"pubkey":proof.pubkey,
        "sourceSlot":proof.write_slot,"presence":"absent"})
    {
        return Err(invalid(
            "cursor absence value does not match the pinned write",
        ));
    }

    let (cursor_query, block_query) = queries(proof, genesis, parent);
    let cursor_pin = value_pin(cursor);
    let block_pin = value_pin(closure);
    if !journal.iter().any(|entry| {
        entry["status"] == "AVAILABLE"
            && entry["query"] == cursor_query
            && entry["valueSha256"] == cursor_pin.as_str()
            && entry["evidenceHashes"]
                .as_array()
                .is_some_and(|pins| pins.iter().any(|p| p == proof.cursor_sha256.as_str()))
    }) || !journal.iter().any(|entry| {
        entry["status"] == "AVAILABLE"
            && entry["query"] == block_query
            && entry["valueSha256"] == block_pin.as_str()
    }) {
        return Err(invalid(
            "cursor absence evidence lacks its pinned independent source reads",
        ));
    }
    let raw = history::data(
        closure["rawBase64"]
            .as_str()
            .ok_or_else(|| invalid("cursor witness block bytes missing"))?,
    )?;
    if Digest::of(&raw) != proof.write_block_sha256 {
        return Err(invalid("cursor witness block bytes differ from their pin"));
    }
    let block = svm_replay_protocol::parse_json(&raw)?;
    let mut balances = BTreeMap::from([(proof.pubkey.as_str(), None)]);
    exclude_rewards(&target["result"], &mut balances)?;
    end_balances(&block["result"], &mut balances)?;
    if balances.get(proof.pubkey.as_str()) != Some(&Some(0)) {
        return Err(invalid(
            "cursor write has no corroborating last post-balance zero",
        ));
    }
    Ok(Cow::Owned(
        accounts
            .iter()
            .filter(|row| row["pubkey"] != proof.pubkey)
            .cloned()
            .collect(),
    ))
}
