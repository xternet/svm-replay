use super::*;

fn genesis_fixture() -> Value {
    parse_json(include_bytes!("wire-genesis.json")).unwrap()
}

fn reply_for(rpc: &Value, plan: &Value, observed_slot: Value, raw: &[u8]) -> Value {
    json!({
        "schema":SCHEMA,"requestId":plan["requestId"],"network":NETWORK,
        "genesisHash":GENESIS,"op":plan["op"],"params":plan["params"],
        "observations":[{"method":rpc["method"],"params":rpc["params"],"slot":observed_slot,
            "rawBase64":STANDARD.encode(raw),"sha256":Digest::of(raw)}],
    })
}

#[test]
fn txlab_server_genesis_fixture_preserves_upstream_wire() {
    let mut fixture = genesis_fixture();
    let rpc = fixture["upstreamRequest"].clone();
    let plan = query(&rpc).unwrap();
    let raw = fixture["upstreamBody"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    fixture["request"]["requestId"] = plan["requestId"].clone();
    assert_eq!(plan, fixture["request"]);
    fixture["response"]["requestId"] = plan["requestId"].clone();
    assert_eq!(
        decode(
            &fixture["request"],
            &rpc,
            200,
            &fixture["response"].to_string().into_bytes(),
            None
        )
        .unwrap(),
        raw
    );
}

#[test]
fn txlab_account_cursor_read_is_singleton_and_rejects_context_or_digest_changes() {
    let rpc = json!({"jsonrpc":"2.0","id":1,"method":"getAccountInfo","params":[
        "11111111111111111111111111111111",{"commitment":"finalized",
            "encoding":"base64","lastUpdateBeforeSlot":10}
    ]});
    let plan = query(&rpc).unwrap();
    assert_eq!(plan["op"], "accountAtSlot");
    assert_eq!(
        plan["params"],
        json!({"slot":9,"phase":"last-write-at-or-before-slot",
        "pubkeys":["11111111111111111111111111111111"]})
    );
    let raw = br#"{ "jsonrpc":"2.0","id":1,"result":{"context":{"slot":8},"value":null} }"#;
    let valid = reply_for(&rpc, &plan, json!(8), raw);
    assert_eq!(
        decode(&plan, &rpc, 200, valid.to_string().as_bytes(), None).unwrap(),
        raw
    );
    let mut changed = valid.clone();
    changed["observations"][0]["slot"] = json!(9);
    assert_eq!(
        decode(&plan, &rpc, 200, changed.to_string().as_bytes(), None)
            .unwrap_err()
            .code,
        "SOURCE_INTEGRITY"
    );
    changed = valid.clone();
    changed["observations"][0]["sha256"] = json!(Digest::of(b"changed"));
    assert_eq!(
        decode(&plan, &rpc, 200, changed.to_string().as_bytes(), None)
            .unwrap_err()
            .code,
        "SOURCE_INTEGRITY"
    );
    changed = valid;
    changed["requestId"] = json!("wrong");
    assert_eq!(
        decode(&plan, &rpc, 200, changed.to_string().as_bytes(), None)
            .unwrap_err()
            .code,
        "SOURCE_INTEGRITY"
    );
}

#[test]
fn txlab_429_is_typed_bounded_and_redacted() {
    let fixture = genesis_fixture();
    let rpc = &fixture["upstreamRequest"];
    let plan = query(rpc).unwrap();
    for id in [plan["requestId"].clone(), Value::Null] {
        let err = json!({"schema":SCHEMA,"requestId":id,"error":{
            "code":"BUDGET_EXHAUSTED","message":"untrusted-provider-echo","retryAfterSeconds":61
        }});
        let failure = decode(&plan, rpc, 429, err.to_string().as_bytes(), None).unwrap_err();
        assert_eq!(failure.code, "SOURCE_RATE_LIMIT");
        assert_eq!(failure.details.unwrap()["retryAfterSeconds"], 61);
        assert!(!failure.message.contains("untrusted-provider-echo"));
    }
}

struct RecordedProxy(std::sync::Mutex<Vec<Value>>);

const ACCOUNT: &[u8] = br#"{"jsonrpc":"2.0", "id":1,"result":{"context":{"slot":9},"value":{"owner":"11111111111111111111111111111111","data":["","base64"],"executable":false,"lamports":15,"rentEpoch":18446744073709551615}}}"#;

const MINT: &str = "So11111111111111111111111111111111111111112";
const HOLDERS: &[u8] = br#"{"jsonrpc":"2.0", "id":1,"result":{"mint":"So11111111111111111111111111111111111111112","slot":9,"holders":[{"holder":"11111111111111111111111111111111","balanceRaw":"300"}]}}"#;

impl alchemy::RpcTransport for RecordedProxy {
    fn post(
        &self,
        request: &[u8],
        _timeout: std::time::Duration,
        cap: u64,
    ) -> std::result::Result<alchemy::RpcHttpResponse, alchemy::TransportFailure> {
        let plan = parse_json(request).unwrap();
        self.0.lock().unwrap().push(plan.clone());
        let reply = match plan["op"].as_str().unwrap() {
            "genesis" => {
                let mut reply = genesis_fixture()["response"].clone();
                reply["requestId"] = plan["requestId"].clone();
                reply
            }
            "accountAtSlot" => reply_for(
                &json!({"jsonrpc":"2.0","id":1,"method":"getAccountInfo","params":[
                    "11111111111111111111111111111111",{"slot":9,"commitment":"finalized","encoding":"base64"}
                ]}),
                &plan,
                json!(9),
                ACCOUNT,
            ),
            "archiveLookup" => {
                let p = &plan["params"];
                assert_eq!(p["method"], "getTokenHoldersAtSlot");
                reply_for(
                    &json!({"jsonrpc":"2.0","id":1,"method":"getTokenHoldersAtSlot","params":{
                        "mint":p["mint"],"slot":p["slot"],"limit":p["limit"],"sortBy":"balance_desc"
                    }}),
                    &plan,
                    json!(9),
                    HOLDERS,
                )
            }
            op => panic!("unexpected fixture operation {op}"),
        };
        let body = reply.to_string().into_bytes();
        assert!(body.len() as u64 <= cap);
        Ok(alchemy::RpcHttpResponse { status: 200, body })
    }
}

#[test]
fn txlab_native_account_retains_exact_id_one_and_charges_outer_wire() {
    use std::{sync::Arc, time::Duration};

    let proxy = Arc::new(RecordedProxy(std::sync::Mutex::new(Vec::new())));
    let source = alchemy::AlchemySource::with_txlab_transport(
        alchemy::SourceLimits {
            max_requests: 3,
            max_account_reads: 1,
            max_download_bytes: 4096,
            max_response_bytes: 2048,
            deadline: Duration::from_secs(2),
        },
        proxy.clone(),
    )
    .unwrap();
    let selector = json!({"genesisHash":GENESIS,"kind":"account","slot":9,"phase":"end-slot",
        "pubkey":"11111111111111111111111111111111"});
    let record = source.inspect(&selector).unwrap().unwrap();
    assert_eq!(source.identity()["kind"], "txlab-historical");
    assert_eq!(record["value"]["lamports"], "15");
    assert_eq!(record["value"]["rentEpoch"], "18446744073709551615");
    let proof = &record["provenance"];
    assert_eq!(proof["schema"], PROVENANCE);
    assert_eq!(proof["request"]["id"], 1);
    assert_eq!(proof["responseSha256"], json!(Digest::of(ACCOUNT)));
    assert_eq!(
        canonical_base64(&proof["responseBodyBase64"], "test").unwrap(),
        ACCOUNT
    );
    let counters = source.counters().unwrap();
    assert_eq!(counters.requests, 2);
    assert_eq!(counters.account_reads, 1);
    let raw_genesis = genesis_fixture()["upstreamBody"].as_str().unwrap().len();
    assert!(counters.downloaded_bytes > (ACCOUNT.len() + raw_genesis) as u64);
    assert_eq!(counters.downloaded_bytes, counters.charged_bytes);
    let plans = proxy.0.lock().unwrap();
    assert_eq!(
        plans[1]["params"],
        json!({"slot":9,"phase":"end-of-slot",
        "pubkeys":["11111111111111111111111111111111"]})
    );
}

#[test]
fn txlab_archive_holders_replays_exact_ranking_and_refuses_uncovered_selectors() {
    use std::{sync::Arc, time::Duration};

    let proxy = Arc::new(RecordedProxy(std::sync::Mutex::new(Vec::new())));
    let scratch = tempfile::tempdir().unwrap();
    let store = svm_replay_store::Store::open(scratch.path()).unwrap();
    let source = alchemy::AlchemySource::with_txlab_transport(
        alchemy::SourceLimits {
            max_requests: 3,
            max_account_reads: 1,
            max_download_bytes: 8192,
            max_response_bytes: 2048,
            deadline: Duration::from_secs(2),
        },
        proxy.clone(),
    )
    .unwrap()
    .with_discovery_cache(store);
    let mut selector = json!({"kind":"tokenHolders","mint":MINT,"slot":9,"limit":101});
    assert_eq!(
        source.archive(&selector).unwrap_err().code,
        "UNSUPPORTED_CAPABILITY"
    );
    assert_eq!(source.counters().unwrap().requests, 0);

    selector["limit"] = json!(2);
    let expected = parse_json(HOLDERS).unwrap()["result"].clone();
    assert_eq!(source.archive(&selector).unwrap(), expected);
    assert_eq!(source.archive(&selector).unwrap(), expected);
    assert_eq!(source.counters().unwrap().requests, 2);
    selector["slot"] = json!(10);
    assert_eq!(
        source.archive(&selector).unwrap_err().code,
        "SOURCE_CONTEXT_MISMATCH"
    );
    assert_eq!(source.counters().unwrap().requests, 3);
}
