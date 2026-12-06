use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};

fn key(byte: u8) -> String {
    bs58::encode([byte; 32]).into_string()
}

fn leg(a_to_b: bool, amount: u64, program: &str, payer: u8) -> String {
    let mut keys = vec![
        key(payer),
        key(2),
        key(3),
        key(4),
        key(5),
        key(6),
        key(7),
        key(8),
        key(9),
        key(10),
    ];
    keys.extend([TOKEN.to_owned(), program.to_owned()]);
    let mut data = Digest::of(b"global:swap").as_str()[..16]
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    data.extend(amount.to_le_bytes());
    data.extend(42u64.to_le_bytes());
    data.extend(9u128.to_le_bytes());
    data.extend([1, u8::from(a_to_b)]);
    svm_replay_protocol::transaction::encode(&json!({"version":"legacy","transaction":{
        "signatures":[bs58::encode([0u8;64]).into_string()],"message":{
        "header":{"numRequiredSignatures":1,"numReadonlySignedAccounts":0,"numReadonlyUnsignedAccounts":2},
        "accountKeys":keys,"recentBlockhash":key(11),"instructions":[{
            "programIdIndex":11,"accounts":[10,0,1,2,3,4,5,6,7,8,9],"data":bs58::encode(data).into_string(),
        }],"addressTableLookups":[]}}})).unwrap()
}

fn request() -> OrcaRoundTrip {
    OrcaRoundTrip {
        buy_transaction_base64: leg(true, 100, WHIRLPOOL, 1),
        sell_template_base64: leg(false, 0, WHIRLPOOL, 1),
        pool: key(2),
        input_mint: key(12),
        output_mint: key(13),
        state_overrides: [(1, SYSTEM), (3, TOKEN), (5, TOKEN)]
            .map(|(byte, owner)| svm_replay_protocol::StateOverride {
                pubkey: key(byte),
                lamports: Some("1000000".into()),
                owner: Some(owner.into()),
                executable: Some(false),
                rent_epoch: None,
                data_base64: None,
            })
            .into(),
    }
}

#[test]
fn resized_swap_uses_the_observed_credit_and_preserves_every_other_instruction_byte() {
    let request = request();
    let plan = request.plan().unwrap();
    let before = 9_007_199_254_740_992;
    let received = 77;
    let credited = buy_credit(before, before + received).unwrap();
    let actual = plan.sell_wire(credited).unwrap();
    assert_eq!(actual, leg(false, received, WHIRLPOOL, 1));
    assert!(plan.sell_wire(0).is_err());
    assert_eq!(buy_credit(before, before), None);
    assert_eq!(buy_credit(before, before - 1), None);
}

#[test]
fn round_trip_binds_same_payer_pool_and_opposing_classic_exact_input_packets() {
    let original = request();
    assert!(original.validate().is_ok());
    for wrong_leg in [
        leg(true, 0, WHIRLPOOL, 1),
        leg(false, 100, WHIRLPOOL, 1),
        leg(false, 0, WHIRLPOOL, 14),
        leg(false, 0, SYSTEM, 1),
    ] {
        let mut bad = original.clone();
        bad.sell_template_base64 = wrong_leg;
        assert!(bad.validate().is_err());
    }
    let mut bad = original.clone();
    bad.pool = key(14);
    assert!(bad.validate().is_err());
    let mut bad = original;
    bad.state_overrides[0].pubkey = key(4);
    assert!(bad.validate().is_err());
}

#[test]
fn native_credited_atoms_require_the_expected_account_mint_and_payer() {
    let mut raw = vec![0; 165];
    raw[..32].fill(13);
    raw[32..64].fill(1);
    let wide = u64::MAX - 4;
    raw[64..72].copy_from_slice(&wide.to_le_bytes());
    raw[108] = 1;
    let account = json!({"pubkey":key(5),"owner":TOKEN,"executable":false,"presence":"present","dataBase64":STANDARD.encode(raw)});
    assert_eq!(
        token_amount(&account, &key(5), &key(13), &key(1)).unwrap(),
        wide
    );
    assert!(token_amount(&account, &key(5), &key(12), &key(1)).is_err());
    assert!(token_amount(&account, &key(5), &key(13), &key(2)).is_err());
    let mut wrong_program = account;
    wrong_program["owner"] = json!(SYSTEM);
    assert!(token_amount(&wrong_program, &key(5), &key(13), &key(1)).is_err());
}
