use super::_0_implementation::discover_exact_slot;
use super::*;
use crate::shared::sources::alchemy::{
    AlchemyConfig, RpcHttpResponse, RpcTransport, SourceLimits, TransportFailure,
};
use serde_json::json;
use std::{sync::Arc, time::Duration};

struct ExactTransport(Value);
impl RpcTransport for ExactTransport {
    fn post(&self, raw: &[u8], _: Duration, _: u64) -> Result<RpcHttpResponse, TransportFailure> {
        let request = svm_replay_protocol::parse_json(raw).unwrap();
        let response = match request["method"].as_str().unwrap() {
            "getGenesisHash" => json!({"jsonrpc":"2.0","id":1,"result":key(1)}),
            "getBlock" => {
                assert_eq!(request["params"][0], 96);
                assert_eq!(request["params"][1]["commitment"], "finalized");
                self.0.clone()
            }
            other => panic!("unexpected lookup at slot start: {other}"),
        };
        Ok(RpcHttpResponse {
            status: 200,
            body: serde_json::to_vec(&response).unwrap(),
        })
    }
}

fn key(n: u8) -> String {
    bs58::encode([n; 32]).into_string()
}

fn source(block: Value) -> AlchemySource {
    AlchemySource::with_transport(
        AlchemyConfig {
            id: "exact-test".into(),
            version: "1".into(),
            expected_genesis_hash: key(1),
            first_slot: 90,
            last_slot: 100,
        },
        SourceLimits {
            max_requests: 2,
            max_account_reads: 1,
            max_download_bytes: 1_000_000,
            max_response_bytes: 100_000,
            deadline: Duration::from_secs(5),
        },
        Arc::new(ExactTransport(block)),
    )
    .unwrap()
}

fn block(parent: u64) -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":{"parentSlot":parent,"blockhash":key(4),
        "previousBlockhash":key(3),"blockHeight":80,"blockTime":123,"transactions":[],"rewards":[]}})
}

#[test]
fn exact_slot_uses_actual_skipped_parent_without_alternative_lookup() {
    let source = source(block(93));
    let (record, parent) = discover_exact_slot(96, &source).unwrap();
    assert_eq!(record["query"]["slot"], 96);
    assert_eq!(parent, 93);
    assert_eq!(source.counters().unwrap().requests, 2);
}

#[test]
fn exact_slot_never_falls_forward_or_accepts_invalid_parent() {
    for unavailable in [
        json!({"jsonrpc":"2.0","id":1,"result":null}),
        json!({"jsonrpc":"2.0","id":1,"error":{"code":-32007,"message":"slot skipped or missing"}}),
    ] {
        let source = source(unavailable);
        let error = discover_exact_slot(96, &source).unwrap_err();
        assert_eq!(error.code, "SOURCE_UNAVAILABLE");
        assert_eq!(source.counters().unwrap().requests, 2);
    }
    assert_eq!(
        discover_exact_slot(96, &source(block(96)))
            .unwrap_err()
            .code,
        "SOURCE_CONTEXT_MISMATCH"
    );
}
