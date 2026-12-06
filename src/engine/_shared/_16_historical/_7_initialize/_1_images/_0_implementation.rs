use super::super::_6_parent_absence::{_1_cursor, coverage, unproved};
use super::*;

pub(in super::super) struct Images {
    pub accounts: Vec<Value>,
    pub clock: Value,
    pub initialized: Value,
    pub restart: Value,
    pub migrations: Value,
    pub parent_absence_evidence: Option<Value>,
    pub cursor_absence_evidence: Option<Value>,
}

pub(in super::super) fn acquire(
    input: &InitializationRequest,
    block: &Value,
    history: &mut History<'_>,
) -> Result<Images, Error> {
    let parent = position(block, input.after_slot, input.slot)?;
    let mut roles = Roles::default();
    roles
        .sysvars
        .extend(sysvars::GENERIC_SYSVARS.iter().map(|id| (*id).to_owned()));
    let mut keys = BTreeSet::from([
        "SysvarRent111111111111111111111111111111111".to_owned(),
        "SysvarLastRestartS1ot1111111111111111111111".to_owned(),
    ]);
    keys.extend(
        input
            .extra_accounts
            .iter()
            .filter(|id| id.as_str() != CLOCK)
            .cloned(),
    );
    let mut accounts = Vec::new();
    loop {
        let missing = keys
            .iter()
            .filter(|id| !accounts.iter().any(|a: &Value| a["pubkey"] == **id))
            .cloned()
            .collect::<Vec<_>>();
        if missing.is_empty() {
            break;
        }
        for key in missing {
            let mut account = history.account(&key, parent, &roles)?;
            if let Some(link) = history::program_data_address(&account)? {
                roles.program_data.insert(link.clone());
                keys.insert(link);
            }
            if account["presence"] == "present" && account["executable"] == true {
                account["role"] = json!("program");
                let owner = account["owner"]
                    .as_str()
                    .ok_or_else(|| invalid("program owner missing"))?;
                if [
                    "BPFLoader1111111111111111111111111111111111",
                    "BPFLoader2111111111111111111111111111111111",
                    history::UPGRADEABLE_LOADER,
                    "LoaderV411111111111111111111111111111111111",
                ]
                .contains(&owner)
                {
                    keys.insert(owner.to_owned());
                }
            }
            accounts.push(account);
        }
        // Discover ProgramData and implicit-loader images before inspecting an
        // executable; an unresolved frontier is not a missing program binary.
        if keys
            .iter()
            .any(|id| !accounts.iter().any(|a| a["pubkey"] == *id))
        {
            continue;
        }
        let programs = accounts
            .iter()
            .filter(|a| a["executable"] == true)
            .map(|a| {
                a["pubkey"]
                    .as_str()
                    .ok_or_else(|| invalid("program address missing"))
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>, _>>()?;
        keys.extend(imports::dedicated_inputs(&programs, &accounts)?);
    }
    for account in &mut accounts {
        let key = account["pubkey"]
            .as_str()
            .ok_or_else(|| invalid("account address missing"))?
            .to_owned();
        if roles.program_data.contains(&key) {
            account["role"] = json!("programdata");
        }
    }
    // Archive nulls need a transaction-balance witness, possibly corroborated
    // by the most recent archived write under an explicit cursor pin.
    let cursor_absence_evidence = input
        .cursor_absence_proof
        .as_ref()
        .map(|proof| _1_cursor::acquire(proof, history, parent))
        .transpose()?;
    let coverage_accounts = _1_cursor::validate(
        input.cursor_absence_proof.as_ref(),
        cursor_absence_evidence.as_ref(),
        &history.sources.observations(),
        &input.genesis_hash,
        parent,
        &accounts,
        block,
    )?;
    let parent_absence_evidence = match coverage(&coverage_accounts, block, parent, None) {
        Ok(()) => None,
        Err(error) if unproved(&error) => {
            let Some(pin) = &input.parent_block_sha256 else {
                return Err(error);
            };
            let query = json!({"kind":"block","genesisHash":input.genesis_hash,"slot":parent,"blockEvidenceSha256":pin});
            let value = history.read(&query)?["value"].clone();
            coverage(&coverage_accounts, block, parent, Some((&value, pin)))?;
            Some(value)
        }
        Err(error) => return Err(error),
    };
    let migrations = migration::program_migration_context(
        &json!({"slot":input.slot,"parentSlot":parent,
        "blockSourceHash":input.block_sha256,"envelope":block,"runtime":input.runtime_binding,"requestedPubkeys":keys}),
    )?;
    migration::validate_program_migration_parents(&migrations, &accounts)?;
    let mut target = Vec::new();
    for account in &accounts {
        let id = account["pubkey"]
            .as_str()
            .ok_or_else(|| invalid("account address missing"))?;
        if sysvars::BANK_INITIALIZED_SYSVARS.contains(&id) {
            target.push(history.account(id, input.slot, &roles)?);
        }
    }
    let initialized = sysvars::bind_bank_initialized_sysvars(&accounts, &target, input.slot)?;
    let accounts = initialized["accounts"]
        .as_array()
        .ok_or_else(|| invalid("initialized images missing"))?
        .clone();
    let clock = history.account(CLOCK, input.slot, &roles)?;
    sysvars::validate_target_clock(&clock, input.slot)?;
    let restart = restart::prepare_last_restart_from_observation(
        target
            .iter()
            .find(|a| a["pubkey"] == "SysvarLastRestartS1ot1111111111111111111111")
            .ok_or_else(|| invalid("initialized restart image missing"))?,
        &history
            .sources
            .observations()
            .iter()
            .filter_map(|o| o["evidenceHashes"].as_array())
            .flatten()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| invalid("evidence hash missing"))
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>, _>>()?,
    )?;
    Ok(Images {
        accounts,
        clock,
        initialized,
        restart,
        migrations,
        parent_absence_evidence,
        cursor_absence_evidence,
    })
}
