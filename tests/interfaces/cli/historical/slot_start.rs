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
