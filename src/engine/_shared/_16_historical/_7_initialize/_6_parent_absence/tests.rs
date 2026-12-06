use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

const PARENT: u64 = 10;
const KEY: &str = "11111111111111111111111111111111";

fn tx(pre: u64, post: u64) -> Value {
    json!({"transaction":{"message":{"accountKeys":[KEY]}},
        "meta":{"preBalances":[pre],"postBalances":[post]}})
}

fn target(txs: Vec<Value>) -> Value {
    json!({"result":{"previousBlockhash":"actual-parent","transactions":txs,"rewards":[]}})
}

fn parent(txs: Vec<Value>) -> Value {
    json!({"result":{"blockhash":"actual-parent","transactions":txs,"rewards":[]}})
}

fn absent() -> Vec<Value> {
    vec![json!({"pubkey":KEY,"role":"application","presence":"absent"})]
}

fn check(target: &Value, parent: Value) -> Result<(), Error> {
    let bytes = serde_json::to_vec(&parent).unwrap();
    let raw = json!({"rawBase64":STANDARD.encode(&bytes)});
    coverage(&absent(), target, PARENT, Some((&raw, &Digest::of(bytes))))
}

#[test]
fn parent_absence_is_opt_in_and_requires_the_last_post_balance_to_be_zero() {
    let t = target(vec![]);
    let error = coverage(&absent(), &t, PARENT, None).unwrap_err();
    assert!(unproved(&error));
    check(&t, parent(vec![tx(1, 2), tx(2, 0)])).unwrap();
    assert!(unproved(
        &check(&t, parent(vec![tx(1, 0), tx(0, 3)])).unwrap_err()
    ));
    assert!(unproved(&check(&t, parent(vec![])).unwrap_err()));
}

#[test]
fn parent_absence_cannot_override_a_nonzero_target_observation() {
    let e = check(&target(vec![tx(3, 0)]), parent(vec![tx(1, 0)])).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_HISTORICAL_ACCOUNT");
    assert_eq!(e.details.unwrap()["historicalPreLamports"], "3");
}

#[test]
fn parent_absence_requires_linked_unrewarded_exact_evidence() {
    let t = target(vec![]);
    let mut p = parent(vec![tx(1, 0)]);
    p["result"]["blockhash"] = json!("wrong-parent");
    assert_eq!(check(&t, p).unwrap_err().code, "SOURCE_CONTEXT_MISMATCH");
    let mut p = parent(vec![tx(1, 0)]);
    p["result"]["rewards"] = json!([{"pubkey":KEY}]);
    assert!(unproved(&check(&t, p).unwrap_err()));
    let mut t = target(vec![]);
    t["result"]["rewards"] = json!([{"pubkey":KEY}]);
    assert!(unproved(&check(&t, parent(vec![tx(1, 0)])).unwrap_err()));
    let raw =
        json!({"rawBase64":STANDARD.encode(serde_json::to_vec(&parent(vec![tx(1,0)])).unwrap())});
    assert_eq!(
        coverage(
            &absent(),
            &target(vec![]),
            PARENT,
            Some((&raw, &Digest::of(b"wrong pin")))
        )
        .unwrap_err()
        .code,
        "SOURCE_INTEGRITY"
    );
}
