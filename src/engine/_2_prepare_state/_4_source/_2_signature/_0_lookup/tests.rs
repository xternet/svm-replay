use super::_0_implementation::needs_v1;
use serde_json::{json, Value};

#[test]
fn archived_earlier_v1_does_not_require_a_v1_worker_for_v0_target() {
    // Mainnet 478172519 had a v0 target and ten unrelated v1 predecessors.
    let mut txs: Vec<Value> = (0..15)
        .map(|index| {
            let v1 = [0, 2, 3, 5, 6, 7, 8, 10, 12, 14].contains(&index);
            json!({"version":u8::from(v1),"transaction":{"signatures":[index.to_string()]}})
        })
        .collect();
    txs.push(json!({"version":0,"transaction":{"signatures":["target"]}}));
    let bytes =
        |txs: &[Value]| serde_json::to_vec(&json!({"result":{"transactions":txs}})).unwrap();
    assert!(!needs_v1(&bytes(&txs), "target").unwrap());
    assert!(needs_v1(&bytes(&txs), "14").unwrap());
    txs[15]["version"] = json!(1);
    assert!(needs_v1(&bytes(&txs), "target").unwrap());
}
