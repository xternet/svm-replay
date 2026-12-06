use super::*;

pub(in super::super) fn run(
    request: InitializationRequest,
    payload: Option<Payload>,
    config: &Config,
    sources: CompositeSource,
    cancellation: CancellationToken,
    retain: bool,
    exact: bool,
) -> Result<(Value, Option<SessionHydration>), Error> {
    let budget = ExecutionBudget::new(
        Duration::from_millis(request.limits.timeout_ms),
        cancellation,
    )
    .map_err(svm_replay_engine::shared::runtime::protocol_error)?;
    if retain {
        if payload.is_some() {
            return Err(Error::new(
                "INVALID_SESSION_INPUT",
                "session initialization cannot execute a payload",
            ));
        }
        let hydration = SessionHydration::initialized(
            request.clone(),
            config.clone(),
            sources.fresh_journal(),
        )?;
        Ok((
            historical::initialize(request, config, sources, &budget)?,
            Some(hydration),
        ))
    } else {
        let payload = payload.ok_or_else(|| {
            Error::new(
                "INVALID_REQUEST",
                "slot initialization requires a transaction payload or session mode",
            )
        })?;
        let receipt = match payload {
            Payload::Batch(batch) => {
                historical::execute_slot_start_batch(request, &batch, config, sources, &budget)?
            }
            Payload::RoundTrip(round_trip) => historical::execute_slot_start_round_trip(
                request,
                &round_trip,
                config,
                sources,
                &budget,
            )?,
            Payload::Single(payload) if exact => {
                historical::execute_slot_start_payload(request, payload, config, sources, &budget)?
            }
            Payload::Single(payload) => {
                historical::execute_initialized_payload(request, payload, config, sources, &budget)?
            }
        };
        Ok((receipt, None))
    }
}
