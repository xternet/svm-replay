use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};

fn token(index: usize, amount: &str) -> Value {
    json!({"accountIndex":index,"mint":"mint","programId":LEGACY_TOKEN,
        "uiTokenAmount":{"amount":amount,"decimals":6}})
}

fn transfer(program: usize, source: usize, destination: usize, amount: u64) -> Value {
    let mut bytes = vec![3];
    bytes.extend(amount.to_le_bytes());
    json!({"programIdIndex":program,"accounts":[source,destination],
        "data":bs58::encode(bytes).into_string()})
}

fn fixture() -> (Value, Value) {
    let amount = 9_007_199_254_740_993u64;
    let legacy = LEGACY_TOKEN;
    let tx = json!({"transaction":{"message":{
        "accountKeys":["payer","source","destination",legacy,"router"],
        "instructions":[transfer(3,1,2,amount)]
    }},"meta":{"err":null,"fee":5000,"preBalances":[10000,23,42,1,1],
        "postBalances":[5000,23,42,1,1],
        "preTokenBalances":[token(1,&amount.to_string()),token(2,"0")],
        "postTokenBalances":[token(1,"0"),token(2,&amount.to_string())]}});
    let original = json!({"status":"ok","fee":"5000",
        "accountTransitions":[{"pubkey":"payer"},{"pubkey":"source"},{"pubkey":"destination"}],
        "logs":[format!("Program {legacy} invoke [1]"),format!("Program {legacy} success")],
        "instructionTrace":{"schema":"svm-inner-instructions/v1","groups":[]}});
    (tx, original)
}

#[test]
fn exact_amounts_and_fee_are_separate() {
    let (tx, original) = fixture();
    let flow = project(&tx, &original).unwrap();
    assert_eq!(
        flow["fees"],
        json!([{"payer":"payer","amountAtoms":"5000","decimals":9}])
    );
    assert_eq!(flow["transfers"][0]["amountAtoms"], "9007199254740993");
    assert_eq!(flow["transfers"][0]["instructionPath"], json!([0]));
    assert_eq!(flow["transfers"][0]["asset"]["mint"], "mint");
    assert_eq!(flow["transfers"][0]["asset"]["decimals"], 6);
    assert_eq!(flow["balances"][1]["deltaAtoms"], "-9007199254740993");
    assert_eq!(flow["unattributed"], json!([]));
}

#[test]
fn caught_failed_parent_discards_its_successful_token_cpi() {
    let (mut tx, mut original) = fixture();
    tx["transaction"]["message"]["instructions"] =
        json!([{"programIdIndex":4,"accounts":[],"data":""}]);
    let data = bs58::decode(
        transfer(3, 1, 2, 9_007_199_254_740_993)["data"]
            .as_str()
            .unwrap(),
    )
    .into_vec()
    .unwrap();
    tx["transaction"]["message"]["accountKeys"]
        .as_array_mut()
        .unwrap()
        .push(json!("catcher"));
    tx["meta"]["preBalances"]
        .as_array_mut()
        .unwrap()
        .push(json!(1));
    tx["meta"]["postBalances"]
        .as_array_mut()
        .unwrap()
        .push(json!(1));
    tx["transaction"]["message"]["instructions"][0]["programIdIndex"] = json!(5);
    original["instructionTrace"]["groups"] = json!([{"index":0,"instructions":[
        {"path":[0,0],"stackHeight":2,"programIdIndex":4,"accounts":[],"dataBase64":""},
        {"path":[0,0,0],"stackHeight":3,"programIdIndex":3,"accounts":[1,2],
            "dataBase64":STANDARD.encode(data)}
    ]}]);
    let legacy = LEGACY_TOKEN;
    original["logs"] = json!([
        "Program catcher invoke [1]",
        "Program router invoke [2]",
        format!("Program {legacy} invoke [3]"),
        format!("Program {legacy} success"),
        "Program router failed: custom program error: 0x1",
        "Program catcher success"
    ]);
    let flow = project(&tx, &original).unwrap();
    assert_eq!(flow["transfers"], json!([]));
    assert_eq!(flow["unattributed"].as_array().unwrap().len(), 2);

    original["logs"][4] = json!("Program router success");
    let committed = project(&tx, &original).unwrap();
    assert_eq!(
        committed["transfers"][0]["instructionPath"],
        json!([0, 0, 0])
    );
}

#[test]
fn only_fee_attributed_on_failed_transaction() {
    let (mut tx, mut original) = fixture();
    tx["meta"]["err"] = json!({"InstructionError":[0,{"Custom":1}]});
    tx["meta"]["postTokenBalances"] = tx["meta"]["preTokenBalances"].clone();
    original["status"] = json!("err");
    let flow = project(&tx, &original).unwrap();
    assert_eq!(flow["outcome"], "COMPLETED");
    assert_eq!(flow["status"], "FAILED");
    assert_eq!(flow["transfers"], json!([]));
    assert_eq!(flow["fees"][0]["amountAtoms"], "5000");
    assert_eq!(flow["unattributed"], json!([]));
}

#[test]
fn missing_metadata_and_net_mismatch_are_not_transfers() {
    let (mut tx, original) = fixture();
    tx["meta"]["postTokenBalances"] = json!([token(1, "0"), token(2, "99")]);
    let mismatch = project(&tx, &original).unwrap();
    assert_eq!(mismatch["transfers"], json!([]));
    assert_eq!(mismatch["unattributed"].as_array().unwrap().len(), 2);
    tx["meta"]["postTokenBalances"] = json!([token(1, "0")]);
    let missing = project(&tx, &original).unwrap();
    assert_eq!(missing["transfers"], json!([]));
    assert_eq!(missing["balances"][2]["account"], "destination");
    assert!(missing["balances"][2]["postAtoms"].is_null());
    assert!(missing["balances"][2]["deltaAtoms"].is_null());
}

#[test]
fn test_receipt_rejects_bad_pin_before_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("receipt.json");
    std::fs::write(&path, b"not the expected bytes").unwrap();
    let err = project_file(&path, &Digest::of(b"expected")).unwrap_err();
    assert_eq!(err.code, "FUND_FLOW_INTEGRITY");
}

#[test]
fn separates_mint_and_burn_from_transfers() {
    let (mut tx, mut original) = fixture();
    tx["transaction"]["message"]["accountKeys"][4] = json!("mint");
    let mint_burn = |tag, accounts, amount: u64| {
        let data = [vec![tag], amount.to_le_bytes().to_vec(), vec![6]].concat();
        json!({"programIdIndex":3,"accounts":accounts,"data":bs58::encode(data).into_string()})
    };
    tx["transaction"]["message"]["instructions"] =
        json!([mint_burn(14, [4, 1], 11), mint_burn(15, [1, 4], 7)]);
    tx["meta"]["preTokenBalances"] = json!([token(1, "100")]);
    tx["meta"]["postTokenBalances"] = json!([token(1, "104")]);
    original["logs"] = json!([
        format!("Program {LEGACY_TOKEN} invoke [1]"),
        "Program log: success",
        format!("Program {LEGACY_TOKEN} success"),
        format!("Program {LEGACY_TOKEN} invoke [1]"),
        format!("Program {LEGACY_TOKEN} success")
    ]);
    let flow = project(&tx, &original).unwrap();
    assert_eq!(flow["transfers"], json!([]));
    assert_eq!(flow["mintBurn"][0]["kind"], "MINT");
    assert_eq!(flow["mintBurn"][0]["amountAtoms"], "11");
    assert_eq!(flow["mintBurn"][1]["kind"], "BURN");
    assert_eq!(flow["mintBurn"][1]["amountAtoms"], "7");
    assert_eq!(flow["balances"][1]["deltaAtoms"], "4");
    assert_eq!(flow["innerInstructionAttribution"], "MATCHED");
    assert_eq!(flow["unattributed"], json!([]));
}

#[test]
fn separates_native_transfer_and_fee_but_does_not_infer_token_2022() {
    let (mut tx, mut original) = fixture();
    let token_2022 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
    tx["transaction"]["message"]["accountKeys"][3] = json!(token_2022);
    tx["transaction"]["message"]["accountKeys"][4] = json!(SYSTEM);
    for side in ["preTokenBalances", "postTokenBalances"] {
        for row in tx["meta"][side].as_array_mut().unwrap() {
            row["programId"] = json!(token_2022);
        }
    }
    let bytes = [2u32.to_le_bytes().to_vec(), 17u64.to_le_bytes().to_vec()].concat();
    tx["transaction"]["message"]["instructions"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"programIdIndex":4,"accounts":[0,1],"data":bs58::encode(bytes).into_string()}),
        );
    tx["meta"]["postBalances"][0] = json!(4983);
    tx["meta"]["postBalances"][1] = json!(40);
    original["logs"] = json!([
        format!("Program {token_2022} invoke [1]"),
        format!("Program {token_2022} success"),
        format!("Program {SYSTEM} invoke [1]"),
        format!("Program {SYSTEM} success")
    ]);
    let flow = project(&tx, &original).unwrap();
    assert_eq!(flow["transfers"].as_array().unwrap().len(), 1);
    assert_eq!(flow["transfers"][0]["asset"]["kind"], "SOL");
    assert_eq!(flow["transfers"][0]["amountAtoms"], "17");
    assert_eq!(flow["fees"][0]["amountAtoms"], "5000");
    assert_eq!(flow["unattributed"].as_array().unwrap().len(), 2);
}
