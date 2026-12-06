use super::*;

fn vote_free() -> (Value, Value) {
    let (mut block, selector, _) = block_context();
    let system = "11111111111111111111111111111111";
    let transfer = bs58::encode([2, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0]).into_string();
    for (index, tx) in block["result"]["transactions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        tx["version"] = json!(1);
        tx["meta"]["fee"] = json!(if index == 2 { 17 } else { 7 });
        tx["transaction"]["signatures"] = if index == 2 {
            json!([key(7)])
        } else {
            json!([key(10 + index as u8)])
        };
        tx["transaction"]["message"] = json!({
            "header":{"numRequiredSignatures":1,"numReadonlySignedAccounts":0,"numReadonlyUnsignedAccounts":1},
            "accountKeys":[key(2),key(5),system], "recentBlockhash":key(6),
            "instructions":[{"programIdIndex":2,"accounts":[0,1],"data":transfer}],
            "transactionConfig":{"priorityFee":null,"computeUnitLimit":150,
                "loadedAccountsDataSizeLimit":32768,"heapSize":null}
        });
    }
    block["result"]["transactions"][2]["transaction"]["message"]["transactionConfig"]
        ["priorityFee"] = json!(10);
    (block, selector)
}

fn derive(block: &Value, selector: &Value) -> Result<Value, svm_replay_engine::Error> {
    derive_historical_bank_context(
        block,
        selector,
        &hash(serde_json::to_vec(block).unwrap()),
        &[],
    )
}

#[test]
fn vote_free_block_uses_other_plain_transfers() {
    let (block, selector) = vote_free();
    let context = derive(&block, &selector).unwrap();
    assert_eq!(context["lamportsPerSignature"], 7);
    assert_eq!(context["feeWitnessCount"], 2);
    assert_eq!(context["feeWitnessIndicesHash"], hash("[0,1]"));
    assert_eq!(
        context["sourceKind"],
        "canonical-block-lineage-and-ordinary-fees-v1"
    );
    assert_eq!(
        context["derivationHash"],
        historical_bank_context_hash(&context).unwrap()
    );
}

#[test]
fn vote_free_block_rejects_conflict_priority_nonce_and_self_witness() {
    let (block, selector) = vote_free();
    let mut conflicting = block.clone();
    conflicting["result"]["transactions"][1]["meta"]["fee"] = json!(8);
    assert!(derive(&conflicting, &selector).is_err());

    let mut unsupported = block.clone();
    let transactions = unsupported["result"]["transactions"]
        .as_array_mut()
        .unwrap();
    transactions[0]["transaction"]["message"]["transactionConfig"]["priorityFee"] = json!(1);
    transactions[1]["transaction"]["message"]["instructions"][0]["data"] =
        json!(bs58::encode([4, 0, 0, 0]).into_string());
    assert!(derive(&unsupported, &selector).is_err());
    unsupported["result"]["transactions"][2]["transaction"]["message"]["transactionConfig"]
        ["priorityFee"] = Value::Null;
    assert!(derive(&unsupported, &selector).is_err());
}

#[test]
fn prioritized_v1_vote_instruction_cannot_override_plain_fee_witnesses() {
    let (mut block, selector) = vote_free();
    let transactions = block["result"]["transactions"].as_array_mut().unwrap();
    let mut vote = transactions[2].clone();
    vote["transaction"]["signatures"] = json!([key(12)]);
    vote["transaction"]["message"]["accountKeys"][2] =
        json!("Vote111111111111111111111111111111111111111");
    transactions.push(vote);
    let context = derive(&block, &selector).unwrap();
    assert_eq!(context["lamportsPerSignature"], 7);
    assert_eq!(context["feeWitnessCount"], 2);
}

#[test]
fn vote_free_non_transfer_witnesses_need_no_fee_affecting_instructions() {
    let (mut block, selector) = vote_free();
    for (index, version) in [json!("legacy"), json!(1)].into_iter().enumerate() {
        let tx = &mut block["result"]["transactions"][index];
        tx["version"] = version;
        let message = &mut tx["transaction"]["message"];
        message["accountKeys"][2] = json!(key(13));
        if index == 0 {
            message.as_object_mut().unwrap().remove("transactionConfig");
        }
    }
    let context = derive(&block, &selector).unwrap();
    assert_eq!(context["lamportsPerSignature"], 7);
    assert_eq!(context["feeWitnessCount"], 2);

    block["result"]["transactions"][0]["transaction"]["message"]["accountKeys"][2] =
        json!("ComputeBudget111111111111111111111111111111");
    block["result"]["transactions"][1]["transaction"]["message"]["accountKeys"][2] =
        json!("Ed25519SigVerify111111111111111111111111111");
    assert!(derive(&block, &selector).is_err());
}
