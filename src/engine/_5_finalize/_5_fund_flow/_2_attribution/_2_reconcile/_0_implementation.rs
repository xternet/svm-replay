use super::super::{
    Asset, Balance, Value,
    _0_invocations::settled,
    _1_effects::{effect, Effect},
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub(in super::super::super) fn attribute(
    success: bool,
    fee: u64,
    message: &Value,
    original: &Value,
    keys: &[&str],
    balances: &[Balance],
) -> (Vec<Value>, Vec<Value>, Vec<Value>, &'static str) {
    let (instructions, trace) = if success {
        settled(message, original, keys)
    } else {
        (Vec::new(), "REVERTED")
    };
    let effects: Vec<Effect<'_>> = instructions
        .into_iter()
        .filter_map(|instruction| effect(instruction, keys, balances))
        .collect();
    let mut expected = BTreeMap::new();
    let mut touched = BTreeSet::new();
    expected.insert((&Asset::Sol, 0), -i128::from(fee));
    for flow in &effects {
        if let Some(from) = flow.from {
            touched.insert((flow.asset, from));
            *expected.entry((flow.asset, from)).or_default() -= i128::from(flow.amount);
        }
        if let Some(to) = flow.to {
            touched.insert((flow.asset, to));
            *expected.entry((flow.asset, to)).or_default() += i128::from(flow.amount);
        }
    }
    let unresolved_assets: BTreeSet<_> = balances
        .iter()
        .filter_map(|row| {
            let key = (&row.asset, row.index);
            let predicted = expected.get(&key).copied().unwrap_or_default();
            (row.delta() != Some(predicted) || (touched.contains(&key) && !row.runtime_checked))
                .then_some(&row.asset)
        })
        .collect();
    let mut transfers = Vec::new();
    let mut mint_burn = Vec::new();
    for flow in effects {
        if !unresolved_assets.contains(flow.asset) {
            if flow.from.is_some() && flow.to.is_some() {
                transfers.push(flow.json(keys));
            } else {
                mint_burn.push(flow.json(keys));
            }
        }
    }
    let unattributed = balances
        .iter()
        .filter_map(|row| {
            if !unresolved_assets.contains(&row.asset) {
                return None;
            }
            let fee_only = if row.asset == Asset::Sol && row.index == 0 {
                -i128::from(fee)
            } else {
                0
            };
            let delta = row.delta().map(|v| v - fee_only);
            if delta == Some(0) {
                return None;
            }
            Some(
                json!({"asset":row.asset.json(),"account":keys[row.index],"accountIndex":row.index,
            "unattributedDeltaAtoms":delta.map(|v|v.to_string()),
            "reason":if row.delta().is_none() {"BALANCE_METADATA_INCOMPLETE"}
                else if !row.runtime_checked {"BALANCE_NOT_REPLAY_CHECKED"}
                else {"NOT_RECONCILED_WITH_SUPPORTED_INSTRUCTIONS"}}),
            )
        })
        .collect();
    (transfers, mint_burn, unattributed, trace)
}
