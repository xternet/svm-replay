use super::*;
use svm_replay_protocol::{transaction, StateOverride};

/// First round-trip adapter: classic Whirlpool Swap and two unsigned exact-input packets.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrcaRoundTrip {
    pub pool: String,
    pub input_mint: String,
    pub output_mint: String,
    pub buy_transaction_base64: String,
    pub sell_template_base64: String,
    pub state_overrides: Vec<StateOverride>,
}

#[derive(PartialEq, Eq)]
struct Accounts {
    payer: String,
    pool: String,
    user_a: String,
    vault_a: String,
    user_b: String,
    vault_b: String,
}

struct Leg {
    archive: Value,
    accounts: Accounts,
    amount: u64,
    a_to_b: bool,
    blockhash: String,
}

pub(in super::super::super) struct OrcaPlan {
    buy: Leg,
    sell: Leg,
}

impl OrcaRoundTrip {
    pub fn validate(&self) -> Result<(), Error> {
        self.plan().map(|_| ())
    }

    pub(in super::super::super) fn coverage_payload(&self) -> WhatIf {
        WhatIf {
            mode: WhatIfMode::Replace,
            transactions_base64: Some(vec![
                self.buy_transaction_base64.clone(),
                self.sell_template_base64.clone(),
            ]),
            state_overrides: self.state_overrides.clone(),
        }
    }

    pub(in super::super::super) fn plan(&self) -> Result<OrcaPlan, Error> {
        for key in [&self.pool, &self.input_mint, &self.output_mint] {
            history::address(key, 32)?;
        }
        if self.input_mint == self.output_mint {
            return Err(invalid("round-trip mints must differ"));
        }
        let buy = Leg::parse(&self.buy_transaction_base64)?;
        let sell = Leg::parse(&self.sell_template_base64)?;
        if buy.accounts != sell.accounts
            || buy.accounts.pool != self.pool
            || buy.blockhash != sell.blockhash
            || buy.amount == 0
            || sell.amount != 0
            || buy.a_to_b == sell.a_to_b
        {
            return Err(invalid("buy and zero-amount sell template must bind the same pool, payer, accounts and blockhash in opposing directions"));
        }
        let declared = [
            (&buy.accounts.payer, SYSTEM),
            (&buy.accounts.user_a, TOKEN),
            (&buy.accounts.user_b, TOKEN),
        ];
        if self.state_overrides.len() != declared.len()
            || declared
                .iter()
                .any(|(key, _)| *key == &self.input_mint || *key == &self.output_mint)
            || !declared.iter().all(|(key, owner)| {
                self.state_overrides.iter().any(|entry| {
                    &entry.pubkey == *key
                        && entry.owner.as_deref() == Some(*owner)
                        && entry.executable != Some(true)
                        && entry
                            .lamports
                            .as_deref()
                            .and_then(|amount| amount.parse::<u64>().ok())
                            .is_some_and(|amount| amount > 0)
                })
            })
        {
            return Err(invalid("round-trip overrides must fully fund only the synthetic payer and its two token accounts"));
        }
        for entry in &self.state_overrides {
            entry.validate()?;
        }
        Ok(OrcaPlan { buy, sell })
    }
}

impl Leg {
    fn parse(wire: &str) -> Result<Self, Error> {
        let archive = transaction::decode(wire)?;
        let signature = bs58::encode([0u8; 64]).into_string();
        let message = &archive["transaction"]["message"];
        let Some([instruction]) = message["instructions"].as_array().map(Vec::as_slice) else {
            return Err(unsupported());
        };
        if archive["version"] != "legacy"
            || archive["transaction"]["signatures"] != json!([signature])
        {
            return Err(unsupported());
        }
        let keys = message["accountKeys"].as_array().ok_or_else(unsupported)?;
        if keys
            .iter()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>()
            .len()
            != keys.len()
        {
            return Err(invalid("round-trip legacy account keys must be distinct"));
        }
        let address = |index: &Value| {
            index
                .as_u64()
                .and_then(|index| keys.get(index as usize))
                .and_then(Value::as_str)
        };
        let metas = instruction["accounts"]
            .as_array()
            .filter(|items| items.len() == 11)
            .ok_or_else(unsupported)?;
        let key = |role: usize| {
            address(&metas[role])
                .map(str::to_owned)
                .ok_or_else(unsupported)
        };
        let bytes = instruction_bytes(instruction)?;
        if address(&instruction["programIdIndex"]) != Some(WHIRLPOOL)
            || address(&metas[0]) != Some(TOKEN)
            || address(&metas[1]) != keys.first().and_then(Value::as_str)
            || bytes.len() != 42
            || bytes[..8] != discriminator(b"global:swap")
            || bytes[40] != 1
            || bytes[41] > 1
        {
            return Err(unsupported());
        }
        let accounts = Accounts {
            payer: key(1)?,
            pool: key(2)?,
            user_a: key(3)?,
            vault_a: key(4)?,
            user_b: key(5)?,
            vault_b: key(6)?,
        };
        // None of the declared synthetic accounts may also stand in for the pool, a vault, a tick array or the oracle.
        for role in [1, 3, 5] {
            if metas.iter().filter(|meta| *meta == &metas[role]).count() != 1 {
                return Err(invalid(
                    "synthetic payer and token accounts must not alias swap state",
                ));
            }
        }
        let blockhash = message["recentBlockhash"]
            .as_str()
            .ok_or_else(unsupported)?
            .to_owned();
        let amount = u64::from_le_bytes(bytes[8..16].try_into().map_err(|_| unsupported())?);
        Ok(Self {
            archive,
            accounts,
            amount,
            a_to_b: bytes[41] != 0,
            blockhash,
        })
    }
}

fn instruction_bytes(instruction: &Value) -> Result<Vec<u8>, Error> {
    bs58::decode(instruction["data"].as_str().ok_or_else(unsupported)?)
        .into_vec()
        .map_err(|_| unsupported())
}

fn unsupported() -> Error {
    Error::new(
        "UNSUPPORTED_ORCA_ROUND_TRIP",
        "expected one unsigned legacy classic SPL Orca Whirlpool exact-input Swap per leg",
    )
}

impl OrcaPlan {
    pub(in super::super) fn payer(&self) -> &str {
        &self.buy.accounts.payer
    }
    pub(in super::super) fn blockhash(&self) -> &str {
        &self.buy.blockhash
    }
    pub(in super::super) fn token_accounts(&self) -> (&str, &str) {
        let a = self.buy.accounts.user_a.as_str();
        let b = self.buy.accounts.user_b.as_str();
        if self.buy.a_to_b {
            (a, b)
        } else {
            (b, a)
        }
    }
    pub(in super::super) fn vaults(&self) -> (&str, &str) {
        let a = self.buy.accounts.vault_a.as_str();
        let b = self.buy.accounts.vault_b.as_str();
        if self.buy.a_to_b {
            (a, b)
        } else {
            (b, a)
        }
    }
    pub(in super::super) fn a_to_b(&self) -> bool {
        self.buy.a_to_b
    }
    pub(in super::super) fn sell_wire(&self, amount: u64) -> Result<String, Error> {
        if amount == 0 {
            return Err(invalid("sell requires a positive observed buy credit"));
        }
        let mut archive = self.sell.archive.clone();
        let ix = &mut archive["transaction"]["message"]["instructions"][0];
        let mut data = instruction_bytes(ix)?;
        data[8..16].copy_from_slice(&amount.to_le_bytes());
        ix["data"] = json!(bs58::encode(data).into_string());
        transaction::encode(&archive)
    }
}
