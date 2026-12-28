use super::*;
use std::process::Stdio;

impl Repo {
    fn hold(&self, revision: u64, reason: &str) -> Command {
        let mut cmd = self.cli(&self.first);
        cmd.args([
            "hold",
            "--id",
            "review",
            "--revision",
            &revision.to_string(),
            "--reason",
            reason,
        ]);
        cmd
    }

    fn release(&self, revision: u64) -> Command {
        let mut cmd = self.cli(&self.second);
        cmd.args([
            "release",
            "--id",
            "review",
            "--revision",
            &revision.to_string(),
        ]);
        cmd
    }

    fn unchanged_on_error(&self, cmd: &mut Command) {
        let path = self.snapshot();
        let bytes = fs::read(&path).unwrap();
        let result = cmd.output().unwrap();
        assert!(
            !result.status.success() && result.stdout.is_empty(),
            "{result:?}"
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

fn race(a: &mut Command, b: &mut Command) -> (Output, Output) {
    let launch = |cmd: &mut Command| {
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (a, b) = (launch(a), launch(b));
    (a.wait_with_output().unwrap(), b.wait_with_output().unwrap())
}

#[test]
fn pending_notice_freezes_until_one_release_and_one_charge() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    success(
        repo.check(BEFORE, "busy")
            .args(["--event", EVENT])
            .output()
            .unwrap(),
    );
    repo.unchanged_on_error(&mut repo.hold(1, " "));
    repo.unchanged_on_error(&mut repo.release(1));
    assert!(success(repo.hold(1, "Ask Daniel").output().unwrap()).contains("Revision: 2"));
    repo.unchanged_on_error(&mut repo.hold(2, "Replace"));
    repo.unchanged_on_error(&mut repo.release(1));
    repo.unchanged_on_error(repo.decide(2, "held").arg("complete"));
    success(
        repo.record("other")
            .args(["--attempts", "1"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        success(repo.check(DUE, "idle").output().unwrap()),
        "Pending: other\nReminder: other\n"
    );
    let report = success(repo.status());
    assert!(
        report.contains("Hold: Ask Daniel")
            && report.contains("Attempts: 2\nRevision: 2\nPending: Event")
    );
    let (a, b) = race(&mut repo.release(2), &mut repo.release(2));
    assert_ne!(a.status.success(), b.status.success());
    assert!(success(repo.status()).contains("Attempts: 2\nRevision: 3\nPending: Event"));
    for revision in [1, 2] {
        repo.unchanged_on_error(repo.decide(revision, "stale").arg("complete"));
    }
    let (a, b) = race(&mut repo.check(DUE, "idle"), &mut repo.check(DUE, "idle"));
    assert_eq!(success(a) + &success(b), "Reminder: review\n");
    success(repo.hold(3, "Again").output().unwrap());
    success(repo.release(4).output().unwrap());
    assert!(success(repo.check(DUE, "idle").output().unwrap()).is_empty());
    assert!(success(repo.status()).contains("Attempts: 1\nRevision: 5"));
    success(repo.decide(5, "done").arg("complete").output().unwrap());
    assert!(success(repo.status()).contains("State: complete"));
}

#[test]
fn hold_after_rearm_preserves_evidence_and_excludes_old_events() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    success(repo.check(DUE, "busy").output().unwrap());
    success(
        repo.decide(1, "inspected")
            .args([
                "wait",
                "--next",
                "Review",
                "--event",
                "Draft ready",
                "--deadline",
                "2099-01-01T00:00:00Z",
            ])
            .output()
            .unwrap(),
    );
    success(repo.hold(2, "Pause").output().unwrap());
    let held = fs::read(repo.snapshot()).unwrap();
    assert!(
        success(
            repo.check(DUE, "idle")
                .args(["--event", "review:3:Draft ready"])
                .output()
                .unwrap()
        )
        .is_empty()
    );
    assert_eq!(fs::read(repo.snapshot()).unwrap(), held);
    success(repo.release(3).output().unwrap());
    assert!(
        success(
            repo.check(DUE, "idle")
                .args([
                    "--event",
                    "review:2:Draft ready",
                    "--event",
                    "review:3:Draft ready"
                ])
                .output()
                .unwrap()
        )
        .is_empty()
    );
    assert!(success(repo.status()).contains("Evidence for revision 1: inspected"));
    assert_eq!(
        success(
            repo.check(DUE, "idle")
                .args(["--event", "review:4:Draft ready"])
                .output()
                .unwrap()
        ),
        "Pending: review\nReminder: review\n"
    );
}

#[test]
fn release_preserves_independent_blockers() {
    let repo = Repo::new();
    for (id, args) in [
        ("unknown", &[][..]),
        ("empty", &["--attempts", "0"]),
        ("uncertain", &["--attempts", "2", "--unknown-delivery"]),
    ] {
        success(
            repo.record(id)
                .args(args)
                .args(["--hold", "Pause"])
                .output()
                .unwrap(),
        );
        success(
            repo.cli(&repo.second)
                .args(["release", "--id", id, "--revision", "1"])
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        success(repo.check(DUE, "idle").output().unwrap()),
        "Pending: unknown\nPending: empty\nPending: uncertain\n"
    );
    let report = success(repo.status());
    for reason in ["unknown budget", "budget exhausted", "unknown delivery"] {
        assert!(report.contains(&format!("Blocked: {reason}")));
    }
}

#[test]
fn racing_hold_and_check_respect_commit_order() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    success(
        repo.record("other")
            .args(["--attempts", "1"])
            .output()
            .unwrap(),
    );
    let (hold, check) = race(&mut repo.hold(1, "Pause"), &mut repo.check(DUE, "idle"));
    success(hold);
    let first = success(check);
    assert!(success(repo.check(DUE, "idle").output().unwrap()).is_empty());
    assert!(success(repo.release(2).output().unwrap()).contains("State: overdue"));
    let after = success(repo.check(DUE, "idle").output().unwrap());
    match first.as_str() {
        "Pending: other\nReminder: other\n" => {
            assert_eq!(after, "Pending: review\nReminder: review\n")
        }
        "Pending: review\nPending: other\nReminder: review\nReminder: other\n" => {
            assert!(after.is_empty())
        }
        _ => panic!("unexpected raced check: {first:?}"),
    }
    let report = success(repo.status());
    let (review, other) = report.split_once("Duty: other").unwrap();
    assert!(review.contains("Attempts: 1") && review.contains("Reminded:"));
    assert!(other.contains("Attempts: 0") && other.contains("Reminded:"));
}

#[test]
fn legacy_release_upgrades_only_on_success_and_rejects_damaged_progress() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--hold", "Pause"])
            .output()
            .unwrap(),
    );
    let path = repo.snapshot();
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
    let mut legacy = read();
    legacy["version"] = 1.into();
    legacy["duties"][0]
        .as_object_mut()
        .unwrap()
        .remove("progress");
    fs::write(&path, legacy.to_string()).unwrap();
    repo.unchanged_on_error(&mut repo.release(2));
    success(repo.release(1).output().unwrap());
    let mut current = read();
    assert_eq!(current["version"], 3);
    let progress = &mut current["duties"][0]["progress"];
    progress["revision"] = u64::MAX.into();
    progress["hold_changes"] = (u64::MAX - 1).into();
    fs::write(&path, current.to_string()).unwrap();
    success(repo.status());
    repo.unchanged_on_error(&mut repo.hold(u64::MAX, "Pause"));
    current["duties"][0]["progress"]
        .as_object_mut()
        .unwrap()
        .remove("hold_changes");
    fs::write(&path, current.to_string()).unwrap();
    repo.unchanged_on_error(&mut repo.check(DUE, "idle"));
}

#[test]
fn hold_and_disposition_cannot_both_claim_one_revision() {
    let repo = Repo::new();
    success(repo.record("review").output().unwrap());
    success(repo.check(DUE, "busy").output().unwrap());
    let (hold, decision) = race(
        &mut repo.hold(1, "Pause"),
        repo.decide(1, "done").arg("complete"),
    );
    assert_ne!(hold.status.success(), decision.status.success());
    let report = success(repo.status());
    assert!(report.contains("Revision: 2"));
    if hold.status.success() {
        assert!(report.contains("State: held") && report.contains("Pending: Deadline"));
    } else {
        assert!(
            report.contains("State: complete") && report.contains("Evidence for revision 1: done")
        );
    }
}

#[test]
fn malformed_hold_history_and_notice_times_fail_without_repair() {
    let repo = Repo::new();
    success(repo.record("review").output().unwrap());
    let path = repo.snapshot();
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
    let mut v2 = read();
    success(repo.check(DUE, "busy").output().unwrap());
    success(repo.hold(1, "Pause").output().unwrap());
    let mut bad_count = read();
    let mut premature = read();
    v2["duties"][0]["progress"]["hold_changes"] = 0.into();
    bad_count["duties"][0]["progress"]["hold_changes"] = 3.into();
    premature["duties"][0]["progress"]["pending"]["observed"] = BEFORE.into();
    for damaged in [v2, bad_count, premature] {
        fs::write(&path, damaged.to_string()).unwrap();
        repo.unchanged_on_error(&mut repo.check(DUE, "idle"));
    }
}
