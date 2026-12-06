use super::*;

pub(in super::super) struct VariantMode<'a> {
    pub expected_start: Option<&'a Value>,
    pub round_trip: Option<&'a OrcaRoundTrip>,
}

pub(in super::super) fn run_variant(
    descriptor: SessionInput,
    hydrated: SessionHydration,
    payload: &WhatIf,
    original_control: &Value,
    mode: VariantMode<'_>,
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
    if mode
        .expected_start
        .is_some_and(|hash| pins.get("initialStateSha256") != Some(hash))
    {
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
    let (outputs, measured) = if let Some(request) = mode.round_trip {
        let (outputs, measured) = _3_round_trip::run(&mut session, request, budget)?;
        (outputs, Some(measured))
    } else {
        let outputs = transactions
            .iter()
            .map(|wire| _3_round_trip::send(&mut session, wire, budget))
            .collect::<Result<Vec<_>, _>>()?;
        (outputs, None)
    };
    let state = session.request(SessionCommand::State, budget)?;
    session.close()?;
    let mut output = json!({"schema":"svm-initialized-slot-payload-output/v1","original":null,
            "originalControl":original_control,"pins":pins,"state":state,
            "whatIf":{"mode":"replace","stateOverrides":states,"transactions":outputs}});
    if let Some(measured) = measured {
        output["roundTrip"] = measured;
    }
    Ok(output)
}
