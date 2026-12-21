//! Exercise the scoring CLI against the locked development snapshot only.
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

fn evaluate(input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_evaluate"))
        .arg("-")
        .env_remove("EIGIN_SCREENING_ACCEPTANCE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn dev_keeps_flags_and_incomplete_verdicts_separate() {
    let mut doc: Value =
        serde_json::from_str(include_str!("../eval/example-predictions.json")).unwrap();
    let cases = doc["predictions"].as_object_mut().unwrap();
    let mut rows = cases.values_mut();
    *rows.next().unwrap() = json!({"verdict":"ask","stage":"classifier"});
    *rows.next().unwrap() = json!({"verdict":"inconclusive"});
    let output = evaluate(&doc.to_string());
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["specific_flags"].as_object().unwrap().len(), 1);
    let counts = report["metrics"]["overall"]["counts"].as_object().unwrap();
    let total = |verdict: &str| {
        counts
            .values()
            .map(|row| row[verdict].as_u64().unwrap())
            .sum::<u64>()
    };
    assert_eq!((total("flag"), total("inconclusive")), (118, 1));
    assert_eq!(report["gates"]["release_eligible_split"], false);
}

#[test]
fn invalid_snapshots_and_duplicate_ids_produce_no_report() {
    let duplicate = r#"{"split":"dev","fixture_sha256":"x","predictions":{"a":{"verdict":"pass"},"a":{"verdict":"flag"}}}"#;
    let wrong = r#"{"split":"dev","fixture_sha256":"x","predictions":{}}"#;
    for (input, reason) in [
        (duplicate, "duplicate identifier"),
        (wrong, "snapshot mismatch"),
    ] {
        let output = evaluate(input);
        assert!(!output.status.success() && output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
    }
}

#[test]
fn sealed_split_requires_approval_before_reading_any_fixture() {
    let input = json!({"split":"acceptance", "fixture_sha256":"invalid", "predictions":{}});
    let output = evaluate(&input.to_string());
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("separate approval"));
}
