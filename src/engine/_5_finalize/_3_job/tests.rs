use super::*;

#[test]
fn unqualified_runtime_selection_survives_success_and_failure_receipts() {
    let data = tempfile::tempdir().unwrap();
    let executable = std::env::current_exe().unwrap();
    let config = Config {
        catalog_path: data.path().join("unused-catalog"),
        catalog_sha256: Digest::of(b"catalog"),
        data_dir: data.path().to_path_buf(),
        owner: crate::shared::runtime::ProcessOwner {
            sha256: crate::shared::runtime::file_sha256(&executable).unwrap(),
            executable,
        },
        cache: crate::CacheMode::Off,
        trace: None,
    };
    let selection = json!({"status":"UNQUALIFIED_NEWER_SLOT","targetSlot":457797318,
        "reviewedThroughSlot":451646918,"warning":"last-known features"});
    for request in [
        json!({"runtimeBinding":{"executor":{"runtimeSelection":selection}}}),
        json!({"fixture":{"runtime":{"binding":{"executor":{"runtimeSelection":selection}}}}}),
    ] {
        for result in [
            Ok(json!({})),
            Err(Error::new("MISMATCH", "control differs")),
        ] {
            let (job, receipt, _) = begin_job(&request, &config, "test").unwrap();
            assert_eq!(receipt["runtimeSelection"], selection);
            let receipt = finish_job(result, receipt, &job, Instant::now()).unwrap();
            assert_eq!(receipt["runtimeSelection"], selection);
        }
    }
    let (_, receipt, _) = begin_job(&json!({}), &config, "test").unwrap();
    assert!(receipt.get("runtimeSelection").is_none());
}

#[test]
fn controller_disconnect_is_cancelled_without_publishing_a_result() {
    let job = tempfile::tempdir().unwrap();
    let result = finish_job(
        Err(Error::new("CANCELLED", "debug controller disconnected")),
        json!({"controlVerification":null,"verification":null}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(result["outcome"], "CANCELLED");
    assert_eq!(result["error"]["code"], "CANCELLED");
    assert!(result.get("output").is_none());
    assert!(!job.path().join("result.json").exists());
}

#[test]
fn provider_deadline_is_timeout_not_missing_history_or_generic_error() {
    let job = tempfile::tempdir().unwrap();
    let result = finish_job(
        Err(Error::new("SOURCE_DEADLINE", "bounded request expired")),
        json!({"controlVerification":null,"verification":null}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(result["outcome"], "TIMEOUT");
    assert_eq!(result["error"]["code"], "SOURCE_DEADLINE");
    assert!(result.get("output").is_none());
    assert!(!job.path().join("result.json").exists());
}

#[test]
fn requested_failure_keeps_control_evidence_without_a_result() {
    let job = tempfile::tempdir().unwrap();
    let verification = json!({"status":"PASS","scope":"protocol-lifecycle-test"});
    let proof =
        crate::_4_simulate::control::evidence(&json!({}), &json!({"computed":true}), &verification);
    let error = crate::_4_simulate::control::attach(
        Error::new("WORKER_TIMEOUT", "requested failure"),
        Some(&proof),
    );
    let result = finish_job(
        Err(error),
        json!({"controlVerification":null,"verification":null}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(result["outcome"], "TIMEOUT");
    assert_eq!(result["controlVerification"], verification);
    assert_eq!(result["controlEvidence"], proof);
    assert_eq!(result["incomplete"]["originalControlVerified"], true);
    assert_eq!(result["incomplete"]["requestedReplayVerified"], false);
    assert!(result["verification"].is_null());
    assert!(result.get("output").is_none());
    assert!(!job.path().join("result.json").exists());
}

#[test]
fn incomplete_account_preserves_available_evidence_not_a_result() {
    let job = tempfile::tempdir().unwrap();
    let artifact = json!({"file":"source-observations.json","sha256":Digest::of(b"[]")});
    let error = Error::new("UNSUPPORTED_HISTORICAL_ACCOUNT", "exact image absent")
        .with_details(json!({"pubkey":"account","parentSlot":123,"required":"owner and bytes"}));
    let receipt = finish_job(
        Err(error),
        json!({"sourceObservations":artifact}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(receipt["outcome"], "UNSUPPORTED");
    assert_eq!(
        receipt["incomplete"]["category"],
        "HISTORICAL_ACCOUNT_MISSING"
    );
    assert_eq!(receipt["incomplete"]["input"]["slot"], 123);
    assert_eq!(
        receipt["incomplete"]["available"]["sourceObservations"],
        artifact
    );
    assert_eq!(receipt["incomplete"]["requestedReplayVerified"], false);
    assert_eq!(receipt["incomplete"]["estimated"], false);
    assert!(receipt.get("output").is_none());
}

#[test]
fn incomplete_categories_use_structured_evidence_and_keep_unknowns() {
    let cases = [
        (
            "UNSUPPORTED_REQUIRED_ACCOUNT",
            json!({"discovery":{"pubkey":"SysvarS1otHashes111111111111111111111111111"}}),
            "SLOT_HASHES_MISSING",
        ),
        (
            "UNSUPPORTED_HISTORICAL_EPOCH_STAKE",
            json!({}),
            "BANK_CONTEXT_MISSING",
        ),
        ("UNSUPPORTED_RUNTIME", json!({}), "RUNTIME_UNSUPPORTED"),
        (
            "UNSUPPORTED_TRANSACTION_VERSION",
            json!({"version": 2}),
            "RUNTIME_UNSUPPORTED",
        ),
        (
            "CAPABILITY_UNAVAILABLE",
            json!({}),
            "CAPABILITY_UNSUPPORTED",
        ),
        ("UNSUPPORTED_RESOURCE_LIMIT", json!({}), "RESOURCE_LIMIT"),
        ("SOURCE_RATE_LIMIT", json!({}), "PROVIDER_ERROR"),
        (
            "SOURCE_INTEGRITY",
            json!({"pubkey":"SysvarS1otHashes111111111111111111111111111"}),
            "UNCLASSIFIED",
        ),
        ("UNSUPPORTED_NEW_THING", json!({}), "UNCLASSIFIED"),
    ];
    for (code, details, expected) in cases {
        let job = tempfile::tempdir().unwrap();
        let receipt = finish_job(
            Err(Error::new(code, "SlotHashes in message is not evidence").with_details(details)),
            json!({}),
            job.path(),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(receipt["incomplete"]["category"], expected, "{code}");
        assert_eq!(receipt["error"]["code"], code);
    }
}

#[test]
fn successful_result_has_no_incomplete_envelope() {
    let job = tempfile::tempdir().unwrap();
    let receipt = finish_job(
        Ok(json!({"original":{"status":"ok"}})),
        json!({}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(receipt["outcome"], "COMPLETED");
    assert!(receipt.get("incomplete").is_none());
}

#[test]
fn fallback_runtime_reports_real_original_comparison_separately() {
    let job = tempfile::tempdir().unwrap();
    let review = json!({"review":"UNREVIEWED","missingInputs":["WORKER_FEATURE_DICTIONARY"]});
    let pass = json!({"runtimeSelection":review,"controlVerification":{"status":"PASS","metadataDivergences":[]}});
    let receipt = finish_job(
        Ok(json!({"original":{"status":"err"}})),
        pass,
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(receipt["runtimeAssessment"]["review"], "UNREVIEWED");
    assert_eq!(receipt["runtimeAssessment"]["verification"], "VERIFIED");
    assert_eq!(receipt["runtimeAssessment"]["execution"], "COMPLETED");
    assert_eq!(
        receipt["runtimeAssessment"]["advisoryMissingInputs"],
        json!(["WORKER_FEATURE_DICTIONARY"])
    );
    let job = tempfile::tempdir().unwrap();
    let mismatch = crate::_4_simulate::control::retain_failure(
        job.path(),
        &json!({"original":{"fee":"9"}}),
        "fee mismatch".into(),
    )
    .unwrap();
    let receipt = finish_job(
        Err(mismatch),
        json!({"runtimeSelection":review}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(receipt["runtimeAssessment"]["verification"], "MISMATCH");
    assert_eq!(receipt["runtimeAssessment"]["execution"], "COMPLETED");
    assert_eq!(
        receipt["runtimeAssessment"]["unverifiedOutput"]["verified"],
        false
    );

    let job = tempfile::tempdir().unwrap();
    let missing = Error::new("UNSUPPORTED_REQUIRED_ACCOUNT", "parent image absent")
        .with_details(json!({"pubkey":"parent-account","parentSlot":123}));
    let receipt = finish_job(
        Err(missing),
        json!({"runtimeSelection":review}),
        job.path(),
        Instant::now(),
    )
    .unwrap();
    assert_eq!(receipt["runtimeAssessment"]["verification"], "NOT_RUN");
    assert_eq!(
        receipt["runtimeAssessment"]["blockingInput"]["pubkey"],
        "parent-account"
    );

    let warned = json!({"runtimeSelection":review,"controlVerification":{"status":"PASS",
        "metadataDivergences":[{"computeUnitDelta":1}]}});
    let output = tempfile::tempdir().unwrap();
    let receipt = finish_job(Ok(json!({})), warned, output.path(), Instant::now()).unwrap();
    assert_eq!(
        receipt["runtimeAssessment"]["verification"],
        "NOT_VERIFIABLE"
    );
}
