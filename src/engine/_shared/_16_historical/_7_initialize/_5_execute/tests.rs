use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use svm_replay_protocol::{StateOverride, WhatIfMode};

fn key(byte: u8) -> String {
    bs58::encode([byte; 32]).into_string()
}

fn variant(keys: &[u8], complete_override: Option<u8>) -> WhatIf {
    // Legacy message with one required signer, static keys and no instructions.
    let mut packet = vec![1];
    packet.extend([0; 64]);
    packet.extend([1, 0, 0, keys.len() as u8]);
    for &byte in keys {
        packet.extend([byte; 32]);
    }
    packet.extend([9; 32]);
    packet.push(0);
    WhatIf {
        mode: WhatIfMode::Replace,
        transactions_base64: Some(vec![STANDARD.encode(packet)]),
        state_overrides: complete_override
            .into_iter()
            .map(|byte| StateOverride {
                pubkey: key(byte),
                owner: Some(key(0)),
                lamports: Some("1".into()),
                executable: None,
                rent_epoch: None,
                data_base64: None,
            })
            .collect(),
    }
}

#[test]
fn batch_preserves_shared_requirements_despite_an_override_in_one_variant() {
    let variants = [
        variant(&[1, 2, 3], Some(2)),
        variant(&[1, 2, 4], None),
        variant(&[5, 6], Some(5)),
    ];
    let scope = batch_scope(&[], &variants, true).unwrap();
    assert_eq!(
        scope.into_iter().collect::<BTreeSet<_>>(),
        [1, 2, 3, 4, 6].map(key).into_iter().collect()
    );
}

#[test]
fn batch_refuses_empty_oversized_ordered_or_unavailable_override_requests() {
    let one = variant(&[1], None);
    let mut ordered = one.clone();
    ordered
        .transactions_base64
        .as_mut()
        .unwrap()
        .extend(one.transactions_base64.clone().unwrap());
    assert!(batch_scope(&[], &[], true).is_err());
    assert!(batch_scope(&[], &vec![one; MAX_BATCH + 1], true).is_err());
    assert!(batch_scope(&[], &[ordered], true).is_err());
    assert_eq!(
        batch_scope(&[], &[variant(&[2], Some(2))], false)
            .unwrap_err()
            .code,
        "CAPABILITY_UNAVAILABLE"
    );
}
