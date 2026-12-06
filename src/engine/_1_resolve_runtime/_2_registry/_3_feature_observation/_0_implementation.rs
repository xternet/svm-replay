use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use svm_replay_protocol::{parse_json, Digest, Error};

const FEATURE_PROGRAM: &str = "Feature111111111111111111111111111111111111";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super::super) struct FeatureObservation {
    genesis_hash: String,
    response_base64: String,
    response_sha256: Digest,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new("RUNTIME_FEATURE_INTEGRITY", message)
}

impl FeatureObservation {
    pub(in super::super::super) fn sha256(&self) -> &Digest {
        &self.response_sha256
    }

    pub(in super::super::super) fn active_at(
        &self,
        genesis: &str,
        target: u64,
    ) -> Result<Option<(u64, BTreeMap<String, u64>)>, Error> {
        if self.genesis_hash != genesis {
            return Err(invalid("feature observation is from another genesis"));
        }
        let raw = STANDARD
            .decode(&self.response_base64)
            .map_err(|error| invalid(error.to_string()))?;
        if Digest::of(&raw) != self.response_sha256 || STANDARD.encode(&raw) != self.response_base64
        {
            return Err(invalid("feature observation bytes differ from the pin"));
        }
        let result = parse_json(&raw)?;
        let context = result["context"]["slot"]
            .as_u64()
            .ok_or_else(|| invalid("no feature context slot"))?;
        if context < target {
            return Ok(None);
        }
        let accounts = result["value"]
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| invalid("feature observation lacks accounts"))?;
        let mut seen = BTreeSet::new();
        let mut active = BTreeMap::new();
        for row in accounts {
            let id = row["pubkey"]
                .as_str()
                .ok_or_else(|| invalid("missing Feature program account ID"))?;
            crate::shared::history::address(id, 32)
                .map_err(|_| invalid(format!("invalid feature {id}")))?;
            if !seen.insert(id) {
                return Err(invalid(format!("duplicate feature {id}")));
            }
            let account = &row["account"];
            if account["owner"] != FEATURE_PROGRAM || account["executable"] != false {
                return Err(invalid(format!("invalid owner or executable bit for {id}")));
            }
            let data = account["data"]
                .as_array()
                .filter(|v| v.len() == 2 && v[1] == "base64")
                .and_then(|v| v[0].as_str())
                .ok_or_else(|| invalid(format!("invalid data envelope for {id}")))?;
            let bytes = STANDARD
                .decode(data)
                .map_err(|_| invalid(format!("invalid base64 for {id}")))?;
            let Some((&tag, tail)) = bytes.split_first() else {
                return Err(invalid(format!("empty Feature account {id}")));
            };
            let word: [u8; 8] = tail
                .try_into()
                .map_err(|_| invalid(format!("invalid Feature account size for {id}")))?;
            let activation = u64::from_le_bytes(word);
            match tag {
                0 if activation == 0 => {}
                1 if activation <= target => {
                    active.insert(id.to_owned(), activation);
                }
                1 if activation <= context => {}
                _ => return Err(invalid(format!("invalid feature activation for {id}"))),
            }
        }
        Ok(Some((context, active)))
    }
}
