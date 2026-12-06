use super::_0_implementation::fixture_capabilities;
use serde_json::json;

#[test]
fn recovered_sysvar_requires_explicit_worker_capability() {
    let fixture = json!({"runtime":{"slotHashesData":{}}});
    assert_eq!(
        fixture_capabilities(&fixture, &[]).unwrap_err().code,
        "UNSUPPORTED_RUNTIME_CAPABILITY"
    );
    assert!(fixture_capabilities(&fixture, &["proven-slot-hashes-cache/v1".into()]).is_ok());
    assert!(fixture_capabilities(&json!({"runtime":{}}), &[]).is_ok());
}

#[test]
fn only_selected_v1_wires_require_a_v1_capable_worker() {
    use svm_replay_protocol::transaction::encode;
    let wire = |version| {
        let key = "11111111111111111111111111111111";
        let signature = bs58::encode([0; 64]).into_string();
        encode(&json!({"version":version,"transaction":{
            "signatures":[signature],
            "message":{"header":{"numRequiredSignatures":1,"numReadonlySignedAccounts":0,
                "numReadonlyUnsignedAccounts":0},"accountKeys":[key],"recentBlockhash":key,
                "instructions":[],"addressTableLookups":[],
                "transactionConfig":{"priorityFee":null,"computeUnitLimit":null,"loadedAccountsDataSizeLimit":null,"heapSize":null}}
        }})).unwrap()
    };
    let legacy = wire(json!("legacy"));
    let v1 = wire(json!(1));
    let mut fixture = json!({"target":{"transactionBase64":legacy,"prefixTransactionsBase64":[]}});
    assert!(fixture_capabilities(&fixture, &[]).is_ok());
    fixture["target"]["prefixTransactionsBase64"] = json!([v1]);
    assert_eq!(
        fixture_capabilities(&fixture, &[]).unwrap_err().code,
        "UNSUPPORTED_TRANSACTION_VERSION"
    );
    assert!(fixture_capabilities(&fixture, &["native-transaction-v1/v1".into()]).is_ok());
    fixture["target"]["prefixTransactionsBase64"] = json!([]);
    fixture["target"]["transactionBase64"] = json!(v1);
    assert_eq!(
        fixture_capabilities(&fixture, &[]).unwrap_err().code,
        "UNSUPPORTED_TRANSACTION_VERSION"
    );
}
