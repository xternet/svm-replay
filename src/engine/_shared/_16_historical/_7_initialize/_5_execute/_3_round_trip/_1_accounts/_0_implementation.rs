use super::*;

fn bytes(image: &Value, pubkey: &str, owner: &str) -> Result<Vec<u8>, Error> {
    if image["pubkey"] != pubkey
        || image["presence"] != "present"
        || image["owner"] != owner
        || image["executable"] != false
    {
        return Err(Error::new(
            "UNSUPPORTED_ORCA_ROUND_TRIP_ACCOUNT",
            format!("missing or incompatible native account {pubkey}"),
        ));
    }
    history::data(
        image["dataBase64"]
            .as_str()
            .ok_or_else(|| invalid("native account data missing"))?,
    )
}

pub(in super::super) fn assert_pool(
    image: &Value,
    request: &OrcaRoundTrip,
    plan: &OrcaPlan,
) -> Result<(), Error> {
    let data = bytes(image, &request.pool, WHIRLPOOL)?;
    if data.len() != 653 || data[..8] != discriminator(b"account:Whirlpool") {
        return Err(Error::new(
            "UNSUPPORTED_ORCA_ROUND_TRIP_ACCOUNT",
            "native pool is not a classic Whirlpool account",
        ));
    }
    let (in_vault, out_vault) = plan.vaults();
    let (mint_a, mint_b, vault_a, vault_b) = if plan.a_to_b() {
        (
            &request.input_mint,
            &request.output_mint,
            in_vault,
            out_vault,
        )
    } else {
        (
            &request.output_mint,
            &request.input_mint,
            out_vault,
            in_vault,
        )
    };
    for (offset, expected) in [
        (101, mint_a.as_str()),
        (133, vault_a),
        (181, mint_b.as_str()),
        (213, vault_b),
    ] {
        if bs58::encode(&data[offset..offset + 32]).into_string() != expected {
            return Err(invalid(
                "native Whirlpool mint or vault differs from the round-trip packets",
            ));
        }
    }
    Ok(())
}

pub(in super::super) fn token_amount(
    image: &Value,
    pubkey: &str,
    mint: &str,
    payer: &str,
) -> Result<u64, Error> {
    let data = bytes(image, pubkey, TOKEN)?;
    if data.len() != 165
        || data[108] != 1
        || bs58::encode(&data[..32]).into_string() != mint
        || bs58::encode(&data[32..64]).into_string() != payer
    {
        return Err(Error::new(
            "UNSUPPORTED_ORCA_ROUND_TRIP_ACCOUNT",
            "expected a classic initialized token account for the declared mint and payer",
        ));
    }
    Ok(u64::from_le_bytes(
        data[64..72]
            .try_into()
            .map_err(|_| invalid("token amount missing"))?,
    ))
}
