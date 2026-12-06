use super::*;
use crate::_1_resolve_runtime::registry::Registry;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use svm_replay_protocol::{worker::WorkerDescriptor, Digest};

const GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";

fn worker(registry: &Registry, slot: u64) -> WorkerDescriptor {
    let profile = registry.profile(slot).unwrap();
    let source = registry.executor(&profile.executor_source_id).unwrap();
    WorkerDescriptor {
        family: source["packageName"].as_str().unwrap().into(),
        executor_source_id: profile.executor_source_id.clone(),
        source_sha256: Digest::new(source["reviewedSourceSha256"].as_str().unwrap()).unwrap(),
        file: "review-test".into(),
        sha256: Digest::of(b"worker sample"),
        build_hash: Digest::of(b"build sample"),
        capabilities: vec!["guarded-generic-sysvars/v1".into()],
    }
}

#[test]
fn reviewed_binding_is_unchanged() {
    let registry = Registry::bundled().unwrap();
    let slot = registry.window.earliest_slot;
    let worker = worker(&registry, slot);
    let alternative = self::worker(&registry, registry.window.latest_slot);
    let (family, binding) = registry
        .select_installed(slot, GENESIS, &[alternative, worker.clone()], &[])
        .unwrap();
    assert_eq!(family, worker.family);
    assert_eq!(binding, registry.bind(slot, &worker).unwrap());
}

#[test]
fn missing_review_picks_nearest_installed_capable_profile() {
    let registry = Registry::bundled().unwrap();
    let slot = registry.window.earliest_slot - 1;
    let mut near = worker(&registry, slot + 1);
    let mut far = worker(&registry, registry.window.latest_slot);
    far.capabilities.push("needed-format".into());
    let (family, binding) = registry
        .select_installed(slot, GENESIS, &[far.clone(), near.clone()], &[])
        .unwrap();
    assert_eq!(family, near.family);
    assert_eq!(binding["targetSlot"], slot);
    let warning = &binding["executor"]["runtimeSelection"];
    assert_eq!(warning["review"], "UNREVIEWED");
    assert_eq!(warning["label"], "Unreviewed runtime");
    assert_eq!(
        warning["missingInputs"],
        json!(["FINALIZED_FEATURE_OBSERVATION", "WORKER_FEATURE_DICTIONARY"])
    );
    assert_ne!(warning.get("verification"), Some(&json!("VERIFIED")));
    let (family, _) = registry
        .select_installed(
            slot,
            GENESIS,
            &[near.clone(), far.clone()],
            &["needed-format"],
        )
        .unwrap();
    assert_eq!(family, far.family);
    let err = registry
        .select_installed(slot, GENESIS, &[near.clone(), far], &["never-supported"])
        .unwrap_err();
    assert_eq!(err.code, "UNSUPPORTED_RUNTIME_CAPABILITY");
    near.source_sha256 = Digest::of(b"wrong worker material");
    assert_eq!(
        registry
            .select_installed(slot, GENESIS, &[near], &[])
            .unwrap_err()
            .code,
        "WORKER_IDENTITY"
    );
}

#[test]
fn newer_target_does_not_require_latest_worker_if_not_installed() {
    let registry = Registry::bundled().unwrap();
    let slot = registry.window.latest_slot + 101;
    let early = worker(&registry, registry.window.earliest_slot);
    let (family, binding) = registry
        .select_installed(slot, GENESIS, &[early.clone()], &[])
        .unwrap();
    assert_eq!(family, early.family);
    assert_eq!(
        binding["executor"]["runtimeSelection"]["review"],
        "UNREVIEWED"
    );
    assert_eq!(
        binding["executor"]["runtimeSelection"]["reason"],
        "NO_REVIEWED_PROFILE"
    );
    svm_replay_protocol::runtime::validate_runtime_binding(&binding).unwrap();
}

#[test]
fn dictionary_omissions_are_advisory_in_a_pinned_observation() {
    let mut catalog: Value = serde_json::from_slice(include_bytes!("../catalog.json")).unwrap();
    let base = Registry::bundled().unwrap();
    let slot = base.window.latest_slot + 2;
    let worker = worker(&base, slot);
    let known = catalog["features"][0]["id"].as_str().unwrap().to_owned();
    let known_slot = catalog["features"][0]["activationSlot"].as_u64().unwrap();
    let uncatalogued = bs58::encode([213u8; 32]).into_string();
    let recognized = bs58::encode([215u8; 32]).into_string();
    let future = bs58::encode([217u8; 32]).into_string();
    let values: Vec<_> = [(&known,known_slot),(&uncatalogued,slot),(&recognized,slot),(&future,slot+1)]
        .into_iter().map(|(key,slot)|json!({"pubkey":key,"account":{"owner":"Feature111111111111111111111111111111111111",
            "executable":false,"data":[STANDARD.encode([vec![1],slot.to_le_bytes().to_vec()].concat()),"base64"]}})).collect();
    let raw = serde_json::to_vec(&json!({"context":{"slot":slot+2},"value":values})).unwrap();
    catalog["fallbackFeatureObservation"] = json!({"genesisHash":GENESIS,
        "responseBase64":STANDARD.encode(&raw),"responseSha256":Digest::of(raw)});
    catalog["workerFeatureDictionaries"] =
        json!({worker.executor_source_id.clone():[known,recognized.clone()]});
    let registry = Registry::from_bytes(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    let (_, binding) = registry
        .select_installed(slot, GENESIS, &[worker], &[])
        .unwrap();
    let selection = &binding["executor"]["runtimeSelection"];
    assert_eq!(selection["featureObservationContextSlot"], slot + 2);
    assert_eq!(
        selection["uncataloguedActiveFeatureIds"],
        json!([uncatalogued])
    );
    assert_eq!(selection["missingInputs"], json!([]));
    let applied = binding["features"].as_array().unwrap();
    assert!(applied.iter().any(|row| row["id"] == recognized));
    assert!(!applied
        .iter()
        .any(|row| row["id"] == uncatalogued || row["id"] == future));
}
