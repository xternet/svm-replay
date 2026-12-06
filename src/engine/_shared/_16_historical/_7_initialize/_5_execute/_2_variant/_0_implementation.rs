use super::*;

pub(in super::super) fn run_variant(
    descriptor: SessionInput,
    hydrated: SessionHydration,
    payload: &WhatIf,
    original_control: &Value,
    expected_start: Option<&Value>,
    config: &Config,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    let transactions = payload
        .transactions_base64
        .as_ref()
        .ok_or_else(|| invalid("initialized payload missing"))?;
    let mut session = VerifiedSession::open(
        descriptor,
        WorkerTransport::new(config.data_dir.join("scratch")).with_owner(config.owner.clone()),
        WorkerLimits::default(),
        budget.clone(),
    )?
    .with_hydration(hydrated)?;
    let pins = session.pins().clone();
    if expected_start.is_some_and(|hash| pins.get("initialStateSha256") != Some(hash)) {
        return Err(Error::new(
            "SESSION_INITIALIZATION_MISMATCH",
            "batch alternative did not start from the shared Bank",
        ));
    }
    let states = if payload.state_overrides.is_empty() {
        json!([])
    } else {
        let changed = session.request(
            SessionCommand::OverrideAccounts {
                entries: payload.state_overrides.clone(),
            },
            budget,
        )?;
        changed
            .get("stateOverrides")
            .filter(|value| value.is_array())
            .ok_or_else(|| invalid("native state override evidence missing"))?
            .clone()
    };
    let mut outputs = Vec::new();
    for wire in transactions {
        let output = session.request(
            SessionCommand::Send {
                transaction_base64: wire.clone(),
                sig_verify: false,
            },
            budget,
        )?;
        if !output["status"].is_string() || !output["logs"].is_array() {
            return Err(invalid("native payload execution output malformed").with_details(output));
        }
        outputs.push(output);
    }
    let state = session.request(SessionCommand::State, budget)?;
    session.close()?;
    let output = json!({"schema":"svm-initialized-slot-payload-output/v1","original":null,
            "originalControl":original_control,"pins":pins,"state":state,
            "whatIf":{"mode":"replace","stateOverrides":states,"transactions":outputs}});
    Ok(output)
}
