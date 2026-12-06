use super::*;
use std::collections::BTreeMap;

pub(in super::super::super) fn unproved(error: &Error) -> bool {
    error.code == "UNSUPPORTED_HISTORICAL_ACCOUNT"
        && error
            .details
            .as_ref()
            .is_some_and(|d| d["reason"] == "unproven-account-absence")
}

fn array<'a>(value: &'a Value, label: &str) -> Result<&'a [Value], Error> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Error::new("SOURCE_INTEGRITY", format!("missing {label}")))
}

pub(in super::super::super) fn coverage(
    accounts: &[Value],
    target: &Value,
    parent_slot: u64,
    evidence: Option<(&Value, &Digest)>,
) -> Result<(), Error> {
    let target = &target["result"];
    let txs = array(&target["transactions"], "target transactions")?;
    let error = match history::assert_account_coverage(accounts, txs, parent_slot) {
        Ok(()) => return Ok(()),
        Err(error) if unproved(&error) => error,
        Err(error) => return Err(error),
    };
    let Some((value, pin)) = evidence else {
        return Err(error);
    };
    let raw = history::data(
        value["rawBase64"]
            .as_str()
            .ok_or_else(|| Error::new("SOURCE_INTEGRITY", "parent block bytes missing"))?,
    )?;
    if Digest::of(&raw) != *pin {
        return Err(Error::new(
            "SOURCE_INTEGRITY",
            "parent block differs from the explicit pin",
        ));
    }
    let body = svm_replay_protocol::parse_json(&raw)?;
    let parent = &body["result"];
    if body.get("error").is_some()
        || !parent["blockhash"].is_string()
        || parent["blockhash"] != target["previousBlockhash"]
    {
        return Err(Error::new(
            "SOURCE_CONTEXT_MISMATCH",
            "absence proof does not match the target's actual parent",
        ));
    }
    let mut absent = BTreeMap::new();
    for row in accounts {
        if row["presence"] == "absent" && row["role"] == "application" {
            let key = row["pubkey"]
                .as_str()
                .ok_or_else(|| invalid("missing absent account key"))?;
            absent.insert(key, None);
        }
    }
    exclude_rewards(target, &mut absent)?;
    end_balances(parent, &mut absent)?;
    let remaining = accounts
        .iter()
        .filter(|row| {
            let Some(key) = row["pubkey"].as_str() else {
                return true;
            };
            !absent.get(key).is_some_and(|last| *last == Some(0))
        })
        .cloned()
        .collect::<Vec<_>>();
    history::assert_account_coverage(&remaining, txs, parent_slot)
}

pub(in super::super) fn exclude_rewards(
    block: &Value,
    absent: &mut BTreeMap<&str, Option<u64>>,
) -> Result<(), Error> {
    // Block-level rewards need not appear in transaction post balances.
    for reward in array(&block["rewards"], "block rewards")? {
        let key = reward["pubkey"]
            .as_str()
            .ok_or_else(|| invalid("missing reward account key"))?;
        absent.remove(key);
    }
    Ok(())
}

pub(in super::super) fn end_balances(
    block: &Value,
    absent: &mut BTreeMap<&str, Option<u64>>,
) -> Result<(), Error> {
    exclude_rewards(block, absent)?;
    for tx in array(&block["transactions"], "witness block transactions")? {
        let mut keys = array(
            &tx["transaction"]["message"]["accountKeys"],
            "parent account keys",
        )?
        .iter()
        .collect::<Vec<_>>();
        let meta = &tx["meta"];
        if let Some(loaded) = meta
            .get("loadedAddresses")
            .filter(|loaded| !loaded.is_null())
        {
            keys.extend(array(&loaded["writable"], "parent loaded writable keys")?);
            keys.extend(array(&loaded["readonly"], "parent loaded readonly keys")?);
        }
        let post = array(&meta["postBalances"], "parent post balances")?;
        if keys.len() != post.len() {
            return Err(Error::new(
                "SOURCE_INTEGRITY",
                "parent balance/account length differs",
            ));
        }
        for (key, value) in keys.into_iter().zip(post) {
            let key = key
                .as_str()
                .ok_or_else(|| invalid("missing parent transaction account key"))?;
            if let Some(last) = absent.get_mut(key) {
                *last = Some(
                    crate::shared::diff::exact_u64(value)
                        .map_err(|detail| Error::new("SOURCE_INTEGRITY", detail))?,
                );
            }
        }
    }
    Ok(())
}
