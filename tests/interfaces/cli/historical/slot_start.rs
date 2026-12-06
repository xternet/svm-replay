use super::*;

#[test]
fn exact_slot_selector_requires_replace_and_rejects_other_targets() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    for args in [
        vec!["--slot-start", "451500016"],
        vec![
            "--slot-start",
            "451500016",
            "--replace",
            "{}",
            "--tx",
            SIGNATURE,
        ],
        vec![
            "--slot-start",
            "451500016",
            "--replace",
            "{}",
            "--append",
            "{}",
        ],
        vec![
            "--slot-start",
            "451500016",
            "--replace",
            "{}",
            "--after",
            "1",
            "--payload",
            "{}",
        ],
        vec!["--slot-start", "451500016", "--replace", "{}", "--demo"],
    ] {
        assert_eq!(invoke(path, &args).status.code(), Some(2), "{args:?}");
    }
    for slot in ["0", "01", "slot:1", "9007199254740992"] {
        error(
            invoke(path, &["--slot-start", slot, "--replace", "{}"]),
            "INVALID_SELECTOR",
        );
    }
    let result = error(
        invoke(path, &["--slot-start", "451500016", "--replace", "{}"]),
        "INVALID_REQUEST",
    );
    assert!(result["error"]["message"]
        .as_str()
        .unwrap()
        .contains("transactionBase64"));
}

#[test]
fn after_requires_payload_and_conflicts_with_legacy_target() {
    let directory = tempfile::tempdir().unwrap();
    for args in [
        vec!["--after", "slot:1"],
        vec!["--payload", "{}"],
        vec!["--after", "slot:1", "--payload", "{}", "--tx", SIGNATURE],
        vec!["--after", "slot:1", "--payload", "{}", "--replace", "{}"],
        vec!["--after", "slot:1", "--payload", "{}", "--append", "{}"],
        vec!["--after", "slot:1", "--payload", "{}", "--demo"],
    ] {
        assert_eq!(
            invoke(directory.path(), &args).status.code(),
            Some(2),
            "{args:?}"
        );
    }
}

#[test]
fn independent_batch_is_slot_start_only_and_has_its_own_validation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    for args in [
        vec!["--batch", "[]"],
        vec![
            "--slot-start",
            "451500016",
            "--batch",
            "[]",
            "--replace",
            "{}",
        ],
        vec![
            "--slot-start",
            "451500016",
            "--batch",
            "[]",
            "--state-overrides",
            "[]",
        ],
    ] {
        assert_eq!(invoke(path, &args).status.code(), Some(2), "{args:?}");
    }
    let result = error(
        invoke(path, &["--slot-start", "451500016", "--batch", "[]"]),
        "INVALID_REQUEST",
    );
    assert!(result["error"]["message"]
        .as_str()
        .unwrap()
        .contains("independent alternatives"));
}

#[test]
fn round_trip_is_slot_start_only_and_validates_before_provider_admission() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    for args in [
        vec!["--round-trip", "{}"],
        vec![
            "--slot-start",
            "451500016",
            "--round-trip",
            "{}",
            "--replace",
            "{}",
        ],
        vec![
            "--slot-start",
            "451500016",
            "--round-trip",
            "{}",
            "--batch",
            "[]",
        ],
        vec![
            "--slot-start",
            "451500016",
            "--round-trip",
            "{}",
            "--state-overrides",
            "[]",
        ],
    ] {
        assert_eq!(invoke(path, &args).status.code(), Some(2), "{args:?}");
    }
    let result = error(
        invoke(path, &["--slot-start", "451500016", "--round-trip", "{}"]),
        "INVALID_REQUEST",
    );
    assert!(result["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Orca round-trip request"));
}
