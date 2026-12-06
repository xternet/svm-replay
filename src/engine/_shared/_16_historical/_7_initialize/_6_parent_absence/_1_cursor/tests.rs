use super::_0_implementation::{queries, value_pin};
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

const GENESIS: &str = "11111111111111111111111111111111";
const KEY: &str = "SysvarC1ock11111111111111111111111111111111";
const PARENT: u64 = 20;
const WRITE: u64 = 10;

fn tx(pre: u64, post: u64) -> Value {
    json!({"transaction":{"message":{"accountKeys":[KEY]}},
        "meta":{"preBalances":[pre],"postBalances":[post]}})
}

fn target(txs: Vec<Value>) -> Value {
    json!({"result":{"transactions":txs,"rewards":[]}})
}

fn proof_and_input(txs: Vec<Value>) -> (CursorAbsenceProof, Value, Vec<Value>) {
    let raw = serde_json::to_vec(&json!({"result":{"transactions":txs,"rewards":[]}})).unwrap();
    let proof = CursorAbsenceProof {
        pubkey: KEY.into(),
        write_slot: WRITE,
        write_block_sha256: Digest::of(&raw),
        cursor_sha256: Digest::of(b"archived cursor response"),
    };
    let block = json!({"rawBase64":STANDARD.encode(raw)});
    let cursor = json!({"pubkey":KEY,"sourceSlot":WRITE,"presence":"absent"});
    let (cq, bq) = queries(&proof, GENESIS, PARENT);
    let observations = vec![
        json!({"status":"AVAILABLE","query":cq,"valueSha256":value_pin(&cursor),"evidenceHashes":[proof.cursor_sha256]}),
        json!({"status":"AVAILABLE","query":bq,"valueSha256":value_pin(&block)}),
    ];
    (proof, json!({"cursor":cursor,"block":block}), observations)
}

fn accounts() -> Vec<Value> {
    vec![json!({"pubkey":KEY,"sourceSlot":PARENT,"role":"application","presence":"absent"})]
}

#[test]
fn admits_only_pinned_absent_cursor_with_corroborating_last_post_zero() {
    let (proof, evidence, obs) = proof_and_input(vec![tx(1, 0), tx(0, 0)]);
    let t = target(vec![]);
    let before = accounts();
    let unchanged = validate(None, None, &[], GENESIS, PARENT, &before, &t).unwrap();
    assert_eq!(unchanged.as_ref(), before.as_slice());
    assert!(validate(
        Some(&proof),
        Some(&evidence),
        &obs,
        GENESIS,
        PARENT,
        &accounts(),
        &t
    )
    .unwrap()
    .is_empty());
    assert!(validate(Some(&proof), None, &obs, GENESIS, PARENT, &accounts(), &t).is_err());
    let mut unpinned = obs.clone();
    unpinned[0]["evidenceHashes"] = json!([]);
    assert!(validate(
        Some(&proof),
        Some(&evidence),
        &unpinned,
        GENESIS,
        PARENT,
        &accounts(),
        &t
    )
    .is_err());
    for bad in [vec![], vec![tx(1, 0), tx(0, 2)]] {
        let (proof, evidence, obs) = proof_and_input(bad);
        assert!(validate(
            Some(&proof),
            Some(&evidence),
            &obs,
            GENESIS,
            PARENT,
            &accounts(),
            &t
        )
        .is_err());
    }
}

#[test]
fn cursor_proof_cannot_hide_a_contradictory_target_observation() {
    let (proof, evidence, obs) = proof_and_input(vec![tx(1, 0)]);
    let mismatch = target(vec![tx(3, 0)]);
    let error = validate(
        Some(&proof),
        Some(&evidence),
        &obs,
        GENESIS,
        PARENT,
        &accounts(),
        &mismatch,
    )
    .unwrap_err();
    assert_eq!(error.details.unwrap()["historicalPreLamports"], "3");
    let mut rewarded = target(vec![]);
    rewarded["result"]["rewards"] = json!([{"pubkey":KEY}]);
    assert!(validate(
        Some(&proof),
        Some(&evidence),
        &obs,
        GENESIS,
        PARENT,
        &accounts(),
        &rewarded
    )
    .is_err());
    let mut wrong_cursor = evidence.clone();
    wrong_cursor["cursor"]["sourceSlot"] = json!(PARENT + 1);
    assert!(validate(
        Some(&proof),
        Some(&wrong_cursor),
        &obs,
        GENESIS,
        PARENT,
        &accounts(),
        &target(vec![])
    )
    .is_err());
}
