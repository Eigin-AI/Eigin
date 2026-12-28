use super::*;

const BEFORE: &str = "2020-01-02T03:04:04Z";
const DUE: &str = "2020-01-02T03:04:05Z";
const EVENT: &str = "review:1:Draft ready";

impl Repo {
    fn check(&self, at: &str, ops: &str) -> Command {
        let mut cmd = self.cli(&self.second);
        cmd.args(["check", "--at", at, "--ops", ops]);
        cmd
    }

    fn decide(&self, revision: u64, evidence: &str) -> Command {
        let mut cmd = self.cli(&self.second);
        cmd.args([
            "disposition",
            "--id",
            "review",
            "--revision",
            &revision.to_string(),
            "--evidence",
            evidence,
        ]);
        cmd
    }

    fn rearm(&self) -> Command {
        let mut cmd = self.decide(1, "draft inspected");
        cmd.args([
            "wait",
            "--next",
            "Review revision",
            "--event",
            "Draft ready",
            "--deadline",
            "2099-01-01T00:00:00Z",
        ]);
        cmd
    }
}

#[test]
fn busy_event_survives_restart_and_competing_idle_checks_charge_once() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    let pending = success(
        repo.check(BEFORE, "busy")
            .args(["--event", EVENT])
            .output()
            .unwrap(),
    );
    assert_eq!(pending, "Pending: review\n");
    let path = repo.snapshot();
    let before = fs::read(&path).unwrap();
    assert!(success(repo.check("2020-01-02T03:04:03Z", "idle").output().unwrap()).is_empty());
    assert!(success(repo.status()).contains("Attempts: 2"));
    assert_eq!(before, fs::read(&path).unwrap());
    let launch = || {
        repo.check(DUE, "idle")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let a = launch();
    let b = launch();
    let first = a.wait_with_output().unwrap();
    let second = b.wait_with_output().unwrap();
    assert_eq!(success(first) + &success(second), "Reminder: review\n");
    let after = fs::read(&path).unwrap();
    assert!(
        success(
            repo.check(DUE, "idle")
                .args(["--event", EVENT])
                .output()
                .unwrap()
        )
        .is_empty()
    );
    assert_eq!(after, fs::read(path).unwrap());
    let report = success(repo.status());
    assert!(
        report.contains("Pending: Event")
            && report.contains("Reminded:")
            && report.contains("Attempts: 1")
    );
}

#[test]
fn competing_idle_check_charges_only_for_a_reminder_before_disposition() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    let pending = success(
        repo.check(BEFORE, "busy")
            .args(["--event", EVENT])
            .output()
            .unwrap(),
    );
    assert_eq!(pending, "Pending: review\n");

    let check = repo
        .check(DUE, "idle")
        .current_dir(&repo.first)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut decision = repo.rearm().spawn().unwrap();
    let output = check.wait_with_output().unwrap();
    let status = decision.wait().unwrap();
    assert!(status.success(), "disposition: {status}");
    let budget = match success(output).as_str() {
        "" => "Attempts: 2",
        "Reminder: review\n" => "Attempts: 1",
        other => panic!("unexpected idle check: {other:?}"),
    };

    let report = success(repo.status());
    for field in [
        "Revision: 2",
        "Evidence for revision 1: draft inspected",
        "State: waiting",
        "Next: Review revision",
        "Event: Draft ready",
        budget,
    ] {
        assert!(
            report.lines().any(|line| line == field),
            "missing {field}: {report}"
        );
    }
    assert!(
        !report.contains("Pending:") && !report.contains("Reminded:"),
        "{report}"
    );

    let path = repo.snapshot();
    let before = fs::read(&path).unwrap();
    let replay = success(
        repo.check(DUE, "idle")
            .args(["--event", EVENT])
            .output()
            .unwrap(),
    );
    assert_eq!(replay, "");
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn disposition_scopes_reused_event_to_new_wait_and_preserves_budget() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        success(
            repo.check(DUE, "idle")
                .args(["--event", EVENT])
                .output()
                .unwrap()
        ),
        "Pending: review\nReminder: review\n"
    );
    success(repo.rearm().output().unwrap());
    assert!(
        success(
            repo.check(DUE, "idle")
                .args(["--event", EVENT])
                .output()
                .unwrap()
        )
        .is_empty()
    );
    let report = success(repo.status());
    assert!(
        report.contains("Evidence for revision 1: draft inspected")
            && report.contains("Attempts: 1")
    );
    success(
        repo.check(DUE, "idle")
            .args(["--event", "review:2:Draft ready"])
            .output()
            .unwrap(),
    );
    assert!(
        !repo
            .decide(1, "stale")
            .arg("complete")
            .output()
            .unwrap()
            .status
            .success()
    );
    success(repo.decide(2, "verified").arg("complete").output().unwrap());
    assert!(success(repo.check("2100-01-01T00:00:00Z", "idle").output().unwrap()).is_empty());
    let report = success(repo.status());
    assert!(
        report.contains("State: complete")
            && report.contains("Attempts: 0")
            && !report.contains("Pending:")
    );
}

#[test]
fn legacy_snapshot_upgrades_only_on_change_and_rejects_missing_reminder_state() {
    let repo = Repo::new();
    success(
        repo.record("review")
            .args(["--attempts", "2"])
            .output()
            .unwrap(),
    );
    let path = repo.snapshot();
    let mut legacy: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    legacy["version"] = 1.into();
    legacy["duties"][0]
        .as_object_mut()
        .unwrap()
        .remove("progress");
    let bytes = legacy.to_string();
    fs::write(&path, &bytes).unwrap();
    success(repo.check(BEFORE, "idle").output().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
    success(repo.check(DUE, "idle").output().unwrap());
    let mut current: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(current["version"], 2);
    current["duties"][0]["progress"]["pending"]
        .as_object_mut()
        .unwrap()
        .remove("reminded");
    let damaged = current.to_string();
    fs::write(&path, &damaged).unwrap();
    assert!(!repo.check(DUE, "idle").output().unwrap().status.success());
    assert_eq!(fs::read_to_string(path).unwrap(), damaged);
}

#[test]
fn invalid_disposition_preserves_pending_wait() {
    let repo = Repo::new();
    success(repo.record("review").output().unwrap());
    success(repo.check(DUE, "busy").output().unwrap());
    let path = repo.snapshot();
    let before = fs::read(&path).unwrap();
    assert!(
        !repo
            .decide(1, " ")
            .arg("complete")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !repo
            .decide(1, "draft")
            .args(["wait", "--next", "Review"])
            .args(WAIT)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(before, fs::read(&path).unwrap());
}

#[test]
fn idle_check_skips_hold_and_uncertain_delivery_without_blocking_independent_work() {
    let repo = Repo::new();
    success(
        repo.record("held")
            .args(["--attempts", "1", "--hold", "Ask Daniel"])
            .output()
            .unwrap(),
    );
    success(
        repo.record("uncertain")
            .args(["--attempts", "1", "--unknown-delivery"])
            .output()
            .unwrap(),
    );
    success(
        repo.record("review")
            .args(["--attempts", "1"])
            .output()
            .unwrap(),
    );
    let first = success(repo.check(DUE, "idle").output().unwrap());
    assert_eq!(
        first,
        "Pending: uncertain\nPending: review\nReminder: review\n"
    );
    assert!(success(repo.check(DUE, "idle").output().unwrap()).is_empty());
    let report = success(repo.status());
    assert!(report.contains("Hold: Ask Daniel") && report.contains("Blocked: unknown delivery"));
}

#[path = "holds.rs"]
mod holds;
