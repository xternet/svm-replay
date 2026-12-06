use super::super::_0_invocations::Instruction;
use super::super::{Asset, Balance, Value, LEGACY_TOKEN, SYSTEM};
use serde_json::json;

pub(in super::super) struct Effect<'a> {
    pub asset: &'a Asset,
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub amount: u64,
    program: &'a str,
    path: Vec<usize>,
}

impl Effect<'_> {
    pub(in super::super) fn json(&self, keys: &[&str]) -> Value {
        let kind = match (self.from, self.to) {
            (Some(_), Some(_)) => "TRANSFER",
            (None, Some(_)) => "MINT",
            _ => "BURN",
        };
        json!({"kind":kind,"asset":self.asset.json(),"from":self.from.map(|i|keys[i]),
            "to":self.to.map(|i|keys[i]),"amountAtoms":self.amount.to_string(),
            "programId":self.program,"instructionPath":self.path})
    }
}

fn token_asset(balances: &[Balance], index: usize) -> Option<&Asset> {
    let mut found = balances
        .iter()
        .filter(|row| row.index == index && matches!(row.asset, Asset::Token { .. }));
    let row = found.next()?;
    if row.runtime_checked
        && found.next().is_none()
        && matches!(&row.asset, Asset::Token{program:Some(program),..} if program == LEGACY_TOKEN)
    {
        Some(&row.asset)
    } else {
        None
    }
}

pub(in super::super) fn effect<'a>(
    instruction: Instruction<'a>,
    keys: &[&str],
    balances: &'a [Balance],
) -> Option<Effect<'a>> {
    let Instruction {
        program,
        path,
        accounts,
        data,
    } = instruction;
    let (asset, from, to, amount) = if program == SYSTEM {
        // SystemInstruction::Transfer, bincode u32 discriminant and u64 lamports.
        if data.len() != 12 || data[..4] != [2, 0, 0, 0] {
            return None;
        }
        (
            &Asset::Sol,
            Some(*accounts.first()?),
            Some(*accounts.get(1)?),
            u64::from_le_bytes(data[4..12].try_into().ok()?),
        )
    } else if program == LEGACY_TOKEN {
        let variant = *data.first()?;
        let checked = matches!(variant, 12 | 14 | 15);
        if data.len() != if checked { 10 } else { 9 } {
            return None;
        }
        let first = *accounts.first()?;
        let second = *accounts.get(1)?;
        let (asset, from, to, mint_index) = match variant {
            3 | 12 => {
                let to = if checked { *accounts.get(2)? } else { second };
                let asset = token_asset(balances, first)?;
                if token_asset(balances, to)? != asset {
                    return None;
                }
                (asset, Some(first), Some(to), checked.then_some(second))
            }
            7 | 14 => (
                token_asset(balances, second)?,
                None,
                Some(second),
                Some(first),
            ),
            8 | 15 => (
                token_asset(balances, first)?,
                Some(first),
                None,
                Some(second),
            ),
            _ => return None,
        };
        let Asset::Token { mint, decimals, .. } = asset else {
            return None;
        };
        if mint_index.is_some_and(|i| keys[i] != mint) || (checked && data[9] != *decimals) {
            return None;
        }
        (
            asset,
            from,
            to,
            u64::from_le_bytes(data[1..9].try_into().ok()?),
        )
    } else {
        return None;
    };
    if amount == 0 || from == to {
        return None;
    }
    Some(Effect {
        asset,
        from,
        to,
        amount,
        program,
        path,
    })
}
