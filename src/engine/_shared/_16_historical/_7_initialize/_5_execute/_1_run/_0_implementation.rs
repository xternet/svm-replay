use super::*;

enum Mode<'a> {
    Initialized,
    SlotStart,
    Batch,
    RoundTrip(&'a OrcaRoundTrip),
}

pub fn execute(
    input: InitializationRequest,
    payload: WhatIf,
    config: &Config,
    sources: CompositeSource,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    execute_payloads(
        input,
        std::slice::from_ref(&payload),
        config,
        sources,
        budget,
        Mode::Initialized,
    )
}

/// One-shot simulation from a pinned, initialized Bank; never an archived fill.
pub fn execute_slot_start(
    input: InitializationRequest,
    payload: WhatIf,
    config: &Config,
    sources: CompositeSource,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    if payload.mode != WhatIfMode::Replace {
        return Err(invalid(
            "slot-start execution requires a replacement payload",
        ));
    }
    execute_payloads(
        input,
        std::slice::from_ref(&payload),
        config,
        sources,
        budget,
        Mode::SlotStart,
    )
}

/// Independently simulate alternatives, starting each from one immutable Bank.
pub fn execute_batch(
    input: InitializationRequest,
    variants: &[WhatIf],
    config: &Config,
    sources: CompositeSource,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    execute_payloads(input, variants, config, sources, budget, Mode::Batch)
}

/// Execute the sell sized from the buy's observed net credit in the same disposable Bank.
pub fn execute_round_trip(
    input: InitializationRequest,
    request: &OrcaRoundTrip,
    config: &Config,
    sources: CompositeSource,
    budget: &ExecutionBudget,
) -> Result<Value, Error> {
    request.validate()?;
    execute_payloads(
        input,
        &[request.coverage_payload()],
        config,
        sources,
        budget,
        Mode::RoundTrip(request),
    )
}

fn execute_payloads(
    mut input: InitializationRequest,
    variants: &[WhatIf],
    config: &Config,
    sources: CompositeSource,
    budget: &ExecutionBudget,
    mode: Mode<'_>,
) -> Result<Value, Error> {
    let exact = !matches!(mode, Mode::Initialized);
    let batch = matches!(mode, Mode::Batch);
    let round_trip = if let Mode::RoundTrip(request) = mode {
        Some(request)
    } else {
        None
    };
    let supports_overrides = input.runtime_binding["executor"]["m9Build"]["capabilities"]
        .as_array()
        .is_some_and(|caps| caps.iter().any(|cap| cap == "native-account-overrides/v1"));
    input.extra_accounts = if batch {
        batch_scope(&input.extra_accounts, variants, supports_overrides)?
    } else {
        variant_scope(&input.extra_accounts, &variants[0], supports_overrides)?
    };
    let slot_start = if exact {
        Some(input.slot_start_boundary()?)
    } else {
        None
    };
    let journal = sources.fresh_journal();
    let canonical = initialize(input.clone(), config, sources, budget)?;
    if canonical["outcome"] != "COMPLETED" {
        return Ok(canonical);
    }
    let path: PathBuf = canonical["receiptPath"]
        .as_str()
        .ok_or_else(|| invalid("initialization receipt path missing"))?
        .into();
    let catalog = load_catalog(&config.catalog_path, &config.catalog_sha256)?;
    let worker = catalog
        .manifest
        .workers
        .iter()
        .find(|w| w.family == input.family)
        .ok_or_else(|| invalid("initialized worker missing from catalog"))?;
    let descriptor = SessionInput {
        schema: "svm-historical-session-input/v1".into(),
        receipt_sha256: file_sha256(&path).map_err(protocol_error)?,
        receipt_path: path,
        worker_path: catalog.root.join(&worker.file),
        after: false,
    };
    let started = Instant::now();
    let mut request = json!({"requestId":input.request_id,"initialization":descriptor});
    let scope = if batch {
        request["variants"] = json!(variants);
        "slot-start-independent-batch/v1"
    } else if let Some(round_trip) = round_trip {
        request["roundTrip"] = json!(round_trip);
        "slot-start-orca-round-trip/v1"
    } else {
        request["payload"] = json!(&variants[0]);
        if exact {
            "slot-start-synthetic-payload/v1"
        } else {
            "initialized-slot-payload/v1"
        }
    };
    if let Some(boundary) = &slot_start {
        request["replayBoundary"] = json!(boundary);
    }
    let (root, mut receipt, _coordinator) = job::begin_job(&request, config, scope)?;
    if slot_start.is_some() {
        receipt["replayBoundary"] = request["replayBoundary"].clone();
        receipt["bankInitialization"] = json!({"receiptPath":descriptor.receipt_path,
            "receiptSha256":descriptor.receipt_sha256,"blockEvidenceSha256":input.block_sha256,
            "outputSha256":canonical["output"]["sha256"],"verification":canonical["verification"]});
        let hash_field = if round_trip.is_some() {
            "syntheticInputSha256s"
        } else {
            "syntheticTransactionSha256s"
        };
        receipt[hash_field] = json!(variants
            .iter()
            .flat_map(|payload| payload.transactions_base64.iter().flatten())
            .map(|wire| { history::data(wire).map(Digest::of) })
            .collect::<Result<Vec<_>, _>>()?);
    }
    receipt["worker"] = canonical["worker"].clone();
    receipt["runtime"] = canonical["runtime"].clone();
    if let Some(selection) = canonical.get("runtimeSelection") {
        receipt["runtimeSelection"] = selection.clone();
    }
    receipt["verification"] = if exact {
        json!({"status":"NOT_APPLICABLE","reason":"synthetic counterfactual, not an archived transaction"})
    } else {
        canonical["verification"].clone()
    };
    receipt["originalControl"] = canonical["originalControl"].clone();
    receipt["reconstructedFromSources"] = json!(true);
    let result = (|| {
        let hash = write_json(&root.join("payload-request.json"), &request)?;
        receipt["payloadRequest"] = json!({"file":"payload-request.json","sha256":hash});
        let mut outputs = Vec::new();
        let mut expected = None;
        let original = &canonical["originalControl"];
        for (index, variant) in variants.iter().enumerate() {
            let start = Instant::now();
            let hydrated = SessionHydration::initialized(
                input.clone(),
                config.clone(),
                journal.fresh_journal(),
            )?;
            let mut output = run_variant(
                descriptor.clone(),
                hydrated,
                variant,
                original,
                super::VariantMode {
                    expected_start: expected.as_ref(),
                    round_trip,
                },
                config,
                budget,
            )?;
            if batch {
                let initial = output["pins"]["initialStateSha256"].clone();
                expected = Some(initial);
                output["variantIndex"] = json!(index);
                output["elapsedMs"] = json!(start.elapsed().as_millis());
            }
            outputs.push(output);
        }
        let mut output = if batch {
            json!({"schema":"svm-slot-start-batch-output/v1","original":null,"originalControl":original,
                "initialStateSha256":expected,"variants":outputs})
        } else {
            outputs
                .pop()
                .ok_or_else(|| invalid("initialized payload produced no output"))?
        };
        if exact {
            receipt["prefixTransactionsExecuted"] = json!(0);
            output["replayBoundary"] = receipt["replayBoundary"].clone();
            output["prefixTransactionsExecuted"] = json!(0);
        }
        if (batch || round_trip.is_some())
            && serde_json::to_vec(&output)
                .map_err(|error| invalid(error.to_string()))?
                .len()
                > input.limits.max_output_bytes as usize
        {
            return Err(Error::new(
                "OUTPUT_LIMIT",
                "slot-start output exceeds the requested byte limit",
            ));
        }
        Ok(output)
    })();
    if exact {
        receipt["sourceDiagnostics"] = match journal.diagnostics() {
            Ok(value) => value,
            Err(error) => json!({"status":"ERROR","error":error}),
        };
    }
    job::finish_job(result, receipt, &root, started)
}
