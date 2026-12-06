use super::super::{array, invalid, Error, Value};
use crate::shared::diff::exact_u64;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in super::super) enum Asset {
    Sol,
    Token {
        mint: String,
        decimals: u8,
        program: Option<String>,
    },
}

impl Asset {
    pub(in super::super) fn json(&self) -> Value {
        match self {
            Self::Sol => json!({"kind":"SOL","decimals":9}),
            Self::Token {
                mint,
                decimals,
                program,
            } => json!({"kind":"TOKEN","mint":mint,"decimals":decimals,"programId":program}),
        }
    }
}

pub(in super::super) struct Balance {
    pub asset: Asset,
    pub index: usize,
    pub pre: Option<u64>,
    pub post: Option<u64>,
    pub runtime_checked: bool,
}
impl Balance {
    pub(in super::super) fn delta(&self) -> Option<i128> {
        Some(i128::from(self.post?) - i128::from(self.pre?))
    }
    pub(in super::super) fn json(&self, keys: &[&str]) -> Value {
        let delta = self.delta();
        let direction = match delta {
            Some(value) if value > 0 => "IN",
            Some(value) if value < 0 => "OUT",
            Some(_) => "UNCHANGED",
            None => "UNKNOWN",
        };
        json!({"asset":self.asset.json(),"accountIndex":self.index,"account":keys[self.index],
            "preAtoms":self.pre.map(|v|v.to_string()),"postAtoms":self.post.map(|v|v.to_string()),
            "deltaAtoms":delta.map(|v|v.to_string()),"direction":direction,
            "evidence":if self.runtime_checked {"ARCHIVE_AND_REPLAY"} else {"ARCHIVE_ONLY"}})
    }
}

type TokenRows = BTreeMap<(Asset, usize), u64>;

fn tokens(meta: &Value, field: &str, count: usize) -> Result<TokenRows, Error> {
    let field_value = &meta[field];
    if field_value.is_null() {
        return Ok(BTreeMap::new());
    }
    let mut rows = BTreeMap::new();
    let mut indices = BTreeSet::new();
    for row in array(meta, field)? {
        let index = row["accountIndex"]
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .filter(|&index| index < count)
            .ok_or_else(|| invalid(format!("invalid {field} account index")))?;
        if !indices.insert(index) {
            return Err(invalid(format!("duplicate {field} account index {index}")));
        }
        let mint = row["mint"]
            .as_str()
            .filter(|mint| !mint.is_empty())
            .ok_or_else(|| invalid(format!("missing {field} mint at {index}")))?;
        let decimals = row["uiTokenAmount"]["decimals"]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(|| invalid(format!("invalid {field} decimals at {index}")))?;
        let program = row["programId"].as_str().map(str::to_owned);
        let amount = exact_u64(&row["uiTokenAmount"]["amount"]).map_err(invalid)?;
        rows.insert(
            (
                Asset::Token {
                    mint: mint.to_owned(),
                    decimals,
                    program,
                },
                index,
            ),
            amount,
        );
    }
    Ok(rows)
}

pub(in super::super) fn balances<'a>(
    message: &'a Value,
    meta: &'a Value,
    original: &Value,
) -> Result<(Vec<&'a str>, Vec<Balance>), Error> {
    let mut key_rows: Vec<_> = array(message, "accountKeys")?.iter().collect();
    let loaded = &meta["loadedAddresses"];
    if loaded.is_object() {
        key_rows.extend(array(loaded, "writable")?);
        key_rows.extend(array(loaded, "readonly")?);
    } else if !loaded.is_null() {
        return Err(invalid("invalid loaded addresses"));
    }
    let keys = key_rows
        .iter()
        .map(|key| {
            key.as_str()
                .ok_or_else(|| invalid("expected compiled account keys"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pre = array(meta, "preBalances")?;
    let post = array(meta, "postBalances")?;
    if keys.is_empty() || keys.len() != pre.len() || keys.len() != post.len() {
        return Err(invalid("archive account and balance lengths disagree"));
    }
    let checked = array(original, "accountTransitions")?
        .iter()
        .map(|row| {
            row["pubkey"]
                .as_str()
                .ok_or_else(|| invalid("missing transition pubkey"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut balances = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        balances.push(Balance {
            asset: Asset::Sol,
            index,
            pre: Some(exact_u64(&pre[index]).map_err(invalid)?),
            post: Some(exact_u64(&post[index]).map_err(invalid)?),
            runtime_checked: checked.contains(key),
        });
    }
    let before = tokens(meta, "preTokenBalances", keys.len())?;
    let after = tokens(meta, "postTokenBalances", keys.len())?;
    for (asset, index) in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
        let key = (asset.clone(), *index);
        let lamports = &balances[*index];
        let pre = before
            .get(&key)
            .copied()
            .or((lamports.pre == Some(0)).then_some(0));
        let post = after
            .get(&key)
            .copied()
            .or((lamports.post == Some(0)).then_some(0));
        balances.push(Balance {
            asset: asset.clone(),
            index: *index,
            pre,
            post,
            runtime_checked: lamports.runtime_checked && pre.is_some() && post.is_some(),
        });
    }
    Ok((keys, balances))
}
