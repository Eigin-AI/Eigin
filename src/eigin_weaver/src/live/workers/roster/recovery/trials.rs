use super::*;
mod fixture;
use crate::watch::Status;
use eigin_weaver::{Decision, Disposition, Event, Evidence, Wait};
use fixture::*;
use serde_json::json;
use std::{fs, os::unix::fs::OpenOptionsExt};
use std::{fs::File, io::Write};

fn fixture() -> Result<Store> {
    selected("weaver")
}

fn selected(track: &str) -> Result<Store> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let repo = Repository::isolated(base.join("repo"), base.join("private"));
    fs::create_dir_all(&repo.common)?;
    let overview = repo.root.join(".weaver/tracks").join(track);
    fs::create_dir_all(&overview)?;
    fs::write(
        overview.join("README.md"),
        "---\narchived: false\nmilestones: []\n---\n",
    )?;
    let dir = File::open(repo.dashboard_dir()?)?;
    let store = Store {
        repo,
        dir,
        _sandbox: temp,
    };
    let duty = serde_json::from_value(json!({
        "id":"demo","owner":"Dev","next":"Inspect","state":{"waiting":{
        "event":"review","deadline":"2099-01-01T00:00:00Z"}},"attempts":{"remaining":2},
        "delivery":"no_attempt"
    }))?;
    store.repo.record(track.into(), duty, true)?;
    pins(&store, "dev")?;
    Ok(store)
}

fn pins(store: &Store, session: &str) -> Result<()> {
    bind(store, &store.read()?.track, session)
}

fn bind(store: &Store, track: &str, session: &str) -> Result<()> {
    let path = store.repo.dashboard_dir()?.join("bindings.json");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    serde_json::to_writer(
        file,
        &json!({"repository":store.repo.common,"track":track,
        "ops":{"pane":"ops","terminal":"ops","session":"ops"},
        "tasks":[{"task":"demo","pane":"dev","terminal":"dev","session":session}]}),
    )?;
    Ok(())
}

fn poll(store: &Store, status: &str) -> Result<Sample> {
    let state = store.read()?;
    let mut roster = Roster::for_selection(&store.repo, &state)?;
    roster.bind(&state)?;
    let root = store.repo.common.parent().unwrap();
    let rows: Vec<_> = roster.pins.iter().enumerate().map(|(i,p)| json!({
        "pane_id":p.pane,"terminal_id":p.terminal,"agent":"pi","cwd":root,
        "agent_status":if i==0 {"idle"} else {status}, "focused":true,"permission_pending":false,
        "agent_session":{"agent":"pi","kind":"id","value":p.session}
    })).collect();
    roster.observe_rows(root, &rows)?;
    Ok(Sample { roster, state })
}

fn sample(owner: &mut Owner, store: &Store, status: &str) -> Result<Publication> {
    let publication = owner.accept(store, poll(store, status), Authority::Recorder)?;
    let status = if publication.reconcile {
        Status::Confirm
    } else if publication.summary.lane.is_some() {
        Status::Review
    } else {
        Status::Checking
    };
    let view = crate::start::fixture_view(&publication.summary, status)?;
    assert!(publication.summary == view);
    Ok(publication)
}

fn event(revision: u64) -> Event {
    Event {
        id: "demo".into(),
        revision,
        name: "review".into(),
    }
}

fn rearm() -> Disposition {
    Disposition {
        id: "demo".into(),
        evidence: Evidence {
            revision: 1,
            reason: "inspected".into(),
        },
        decision: Decision::Rearm {
            next: "Continue".into(),
            wait: Wait {
                event: "review".into(),
                deadline: "2099-01-01T00:00:00Z".parse().unwrap(),
            },
        },
    }
}

fn finish(store: &Store) -> Result<Receipt> {
    let mut owner = Owner::default();
    sample(&mut owner, store, "working")?;
    let result = sample(&mut owner, store, "done")?;
    assert_eq!(result.summary.action, "review worker result");
    assert!(!result.reconcile);
    let state = store.read()?;
    assert_eq!(state.observed().len(), 1);
    Ok(state.observed()[0].clone())
}

#[test]
fn idle_restart_restores_one_review_without_inventing_an_event() -> Result<()> {
    let store = fixture()?;
    let receipt = finish(&store)?;
    assert!(private::load(&store.dir)?.unwrap().recovers_reviews());
    for _ in 0..2 {
        let mut owner = Owner::default();
        for status in ["idle", "done", "idle"] {
            let result = sample(&mut owner, &store, status)?;
            assert_eq!(result.summary.action, "review worker result");
            assert_eq!(result.summary.remaining, 0);
            let state = store.read()?;
            assert!(state.observed() == [receipt.clone()]);
            assert!(state.duties[0].progress.as_ref().unwrap().pending.is_none());
        }
    }
    store.dispose(rearm(), Some(&receipt), false)?;
    assert!(store.dispose(rearm(), Some(&receipt), false).is_err());
    assert!(
        sample(&mut Owner::default(), &store, "idle")?
            .summary
            .lane
            .is_none()
    );
    Ok(())
}

#[test]
fn held_done_after_exact_disposition_needs_new_work() -> Result<()> {
    let store = fixture()?;
    let mut owner = Owner::default();
    store.event(event(1))?;
    sample(&mut owner, &store, "working")?;
    let delayed = poll(&store, "done");
    store.dispose(rearm(), None, true)?;
    assert!(
        owner
            .accept(&store, delayed, Authority::Recorder)?
            .reconcile
    );
    for _ in 0..3 {
        let stale = sample(&mut owner, &store, "done")?;
        assert!(stale.reconcile && stale.summary.lane.is_none());
    }
    assert!(sample(&mut owner, &store, "idle")?.reconcile);
    sample(&mut owner, &store, "working")?;
    let fresh = sample(&mut owner, &store, "done")?;
    assert!(!fresh.reconcile);
    assert_eq!(fresh.summary.action, "review worker result");
    assert!(fresh.summary.reference.ends_with("@2"));
    let receipt = store.read()?.observed()[0].clone();
    let mut decision = rearm();
    decision.evidence.revision = 2;
    store.dispose(decision, Some(&receipt), false)?;
    let settled = sample(&mut owner, &store, "idle")?;
    assert!(!settled.reconcile && settled.summary.lane.is_none());
    Ok(())
}

#[test]
fn both_commit_orders_require_joint_disposition() -> Result<()> {
    for event_first in [true, false] {
        let store = fixture()?;
        if event_first {
            store.event(event(1))?;
        }
        let receipt = finish(&store)?;
        if !event_first {
            store.event(event(1))?;
        }
        assert!(store.dispose(rearm(), None, true).is_err());
        assert!(store.dispose(rearm(), Some(&receipt), false).is_err());
        store.dispose(rearm(), Some(&receipt), true)?;
        store.event(event(2))?;
        let result = sample(&mut Owner::default(), &store, "done")?;
        assert_eq!(result.summary.action, "review saved notice");
        assert!(result.summary.reference.ends_with("@2"));
    }
    Ok(())
}

#[test]
fn session_replacement_keeps_notice_without_transferring_result() -> Result<()> {
    let store = fixture()?;
    let receipt = finish(&store)?;
    store.event(event(1))?;
    pins(&store, "replacement")?;
    let result = sample(&mut Owner::default(), &store, "idle")?;
    assert!(result.reconcile);
    assert_eq!(result.summary.action, "review saved notice");
    assert!(store.read()?.observed() == [receipt]);
    Ok(())
}

#[test]
fn read_only_gap_survives_idle_but_cold_idle_has_no_history() -> Result<()> {
    let store = fixture()?;
    let mut owner = Owner::default();
    let path = store.repo.dashboard_dir()?.join("state.json");
    let before = fs::read(&path)?;
    for status in ["working", "done", "idle"] {
        let result = owner.accept(&store, poll(&store, status), Authority::ReadOnly)?;
        assert_eq!(result.reconcile, status != "working");
        assert!(result.summary.lane.is_none());
    }
    assert_eq!(fs::read(path)?, before);
    assert!(!sample(&mut Owner::default(), &store, "idle")?.reconcile);
    Ok(())
}

#[test]
fn different_repository_with_same_id_cannot_inherit_review() -> Result<()> {
    let a = fixture()?;
    let b = fixture()?;
    finish(&a)?;
    assert!(
        sample(&mut Owner::default(), &b, "idle")?
            .summary
            .lane
            .is_none()
    );
    assert!(a.read()?.check_repository(b.repo.scope()).is_err());
    Ok(())
}

#[test]
fn abrupt_exit_on_each_side_of_publication() -> Result<()> {
    const POINT: &str = "WEAVER_DISPOSABLE_EXIT_POINT";
    if let Ok(point) = std::env::var(POINT) {
        let store = fixture()?;
        let mut owner = Owner::default();
        sample(&mut owner, &store, "working")?;
        let mut done = poll(&store, "done")?;
        match point.as_str() {
            "before" => (),
            "committed" => done.commit(&store, &owner.0.working)?,
            "visible" => {
                sample(&mut owner, &store, "done")?;
                sample(&mut owner, &store, "idle")?;
            }
            _ => anyhow::bail!("Unknown fixture boundary"),
        }
        // Bypass destructors; the parent owns the entire disposable directory.
        std::process::exit(73);
    }
    for point in ["before", "committed", "visible"] {
        let sandbox = tempfile::tempdir()?;
        let output = std::process::Command::new(std::env::current_exe()?)
            .arg("roster::recovery::trials::abrupt_exit_on_each_side_of_publication")
            .env_clear()
            .env("TMPDIR", sandbox.path())
            .env(POINT, point)
            .output()?;
        assert_eq!(output.status.code(), Some(73), "{output:?}");
        let base = fs::read_dir(sandbox.path())?
            .next()
            .context("No child state")??
            .path()
            .canonicalize()?;
        let repo = Repository::isolated(base.join("repo"), base.join("private"));
        let dir = repo.workspace()?.context("No child workspace")?;
        let store = Store {
            repo,
            dir,
            _sandbox: sandbox,
        };
        let recovered = sample(&mut Owner::default(), &store, "idle")?;
        assert_eq!(
            recovered.summary.action == "review worker result",
            point != "before"
        );
    }
    Ok(())
}

#[test]
fn conflicting_or_missing_evidence_never_grants_idle() -> Result<()> {
    let store = fixture()?;
    let receipt = finish(&store)?;
    let mut conflicting = serde_json::to_value(store.read()?)?;
    conflicting["reviews"]["observed"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::to_value(receipt)?);
    let bytes = serde_json::to_vec(&conflicting)?;
    private::replace(&store.dir, |f| f.write_all(&bytes))?;
    let mut owner = Owner::default();
    assert!(sample(&mut owner, &store, "idle").is_err());
    assert!(owner.0.gap);
    fs::remove_file(store.repo.dashboard_dir()?.join("state.json"))?;
    assert!(sample(&mut owner, &store, "idle").is_err());
    assert!(owner.0.gap);
    Ok(())
}

#[test]
fn changed_pin_before_commit_and_missing_rows_keep_notice() -> Result<()> {
    let store = fixture()?;
    store.event(event(1))?;
    let mut owner = Owner::default();
    sample(&mut owner, &store, "working")?;
    let delayed = poll(&store, "done");
    pins(&store, "replacement")?;
    for sample in [delayed, Err(anyhow::anyhow!("Missing worker"))] {
        let result = owner.accept(&store, sample, Authority::Recorder)?;
        assert!(result.reconcile);
        assert_eq!(result.summary.action, "review saved notice");
        assert!(store.read()?.observed().is_empty());
    }
    Ok(())
}

#[test]
fn unrelated_question_survives_review_completion() -> Result<()> {
    let store = fixture()?;
    let receipt = finish(&store)?;
    store.repo.update(|state| {
        let mut question: Duty = serde_json::from_value(serde_json::to_value(&state.duties[0])?)?;
        question.id = "separate".into();
        question.owner = "Ops".into();
        let State::Waiting(wait) = &mut question.state else {
            unreachable!()
        };
        wait.event = "Daniel decision: ship?".into();
        state.duties.push(question);
        Ok(((), true))
    })?;
    let complete = Disposition {
        decision: Decision::Complete,
        ..rearm()
    };
    store.dispose(complete, Some(&receipt), false)?;
    let publication = sample(&mut Owner::default(), &store, "idle")?;
    assert_eq!(publication.summary.action, "await human decision");
    assert_eq!(publication.summary.remaining, 0);
    Ok(())
}

#[test]
fn concurrent_disposition_and_finish_cannot_move_a_receipt_to_r2() -> Result<()> {
    let store = fixture()?;
    store.event(event(1))?;
    let working = poll(&store, "working")?.levels()?.working;
    let mut done = poll(&store, "done")?;
    let barrier = std::sync::Barrier::new(2);
    let (recorded, disposed) = std::thread::scope(|scope| {
        let disposition = scope.spawn(|| {
            barrier.wait();
            store.dispose(rearm(), None, true)
        });
        barrier.wait();
        let commit = done.commit(&store, &working);
        (commit.is_ok(), disposition.join().unwrap().is_ok())
    });
    assert_ne!(recorded, disposed);
    let state = store.read()?;
    assert_eq!(state.duties[0].revision(), if disposed { 2 } else { 1 });
    assert_eq!(state.observed().len(), usize::from(recorded));
    assert_eq!(
        state.duties[0].progress.as_ref().unwrap().pending.is_some(),
        recorded
    );
    Ok(())
}

#[test]
fn existing_v3_snapshot_is_never_enrolled_or_rewritten() -> Result<()> {
    let store = fixture()?;
    let legacy = tempfile::tempdir()?;
    // Use a separate, empty workspace so the rehearsal never downgrades a record.
    let root = legacy.path().canonicalize()?;
    let repo = Repository::isolated(root.join("legacy"), root.join("legacy-private"));
    let track = repo.root.join(".weaver/tracks/weaver");
    fs::create_dir_all(&track)?;
    fs::copy(
        store.repo.root.join(".weaver/tracks/weaver/README.md"),
        track.join("README.md"),
    )?;
    fs::create_dir_all(&repo.common)?;
    let dir = File::open(repo.dashboard_dir()?)?;
    let mut original = serde_json::to_value(store.read()?)?;
    original.as_object_mut().unwrap().remove("reviews");
    original["version"] = json!(3);
    let original = serde_json::from_value(original)?;
    private::save(&dir, &original)?;
    let path = repo.dashboard_dir()?.join("state.json");
    let before = fs::read(&path)?;
    let older = Store {
        repo,
        dir,
        _sandbox: legacy,
    };
    assert!(older.read().is_err());
    let mut duty = store.read()?.duties.remove(0);
    duty.id = "another".into();
    assert!(older.repo.record("weaver".into(), duty, true).is_err());
    assert!(private::load(&older.dir)?.is_some());
    assert_eq!(before, fs::read(path)?);
    Ok(())
}

#[test]
fn recovery_requires_the_selected_active_track_and_matching_bindings() -> Result<()> {
    let store = selected("mobile")?;
    let receipt = finish(&store)?;
    let restored = sample(&mut Owner::default(), &store, "idle")?;
    assert!(!restored.reconcile);
    assert_eq!(restored.summary.action, "review worker result");
    bind(&store, "weaver", "dev")?;
    let mismatch = sample(&mut Owner::default(), &store, "idle")?;
    assert!(mismatch.reconcile);
    assert_eq!(mismatch.summary.action, "reconcile worker review");
    assert!(store.read()?.observed() == [receipt]);
    pins(&store, "dev")?;
    fs::remove_file(store.repo.root.join(".weaver/tracks/mobile/README.md"))?;
    assert!(store.read().is_err());
    Ok(())
}

#[test]
fn cold_held_done_needs_fresh_work_on_the_same_owner() -> Result<()> {
    let store = fixture()?;
    store.event(event(1))?;
    store.dispose(rearm(), None, true)?;
    let mut owner = Owner::default();
    for _ in 0..3 {
        let stale = sample(&mut owner, &store, "done")?;
        assert!(stale.reconcile && stale.summary.lane.is_none());
    }
    sample(&mut owner, &store, "working")?;
    let fresh = sample(&mut owner, &store, "done")?;
    assert!(!fresh.reconcile && fresh.summary.reference.ends_with("@2"));
    Ok(())
}

#[test]
fn missing_sample_gap_is_not_a_held_level() -> Result<()> {
    let store = fixture()?;
    let mut owner = Owner::default();
    owner.accept(
        &store,
        Err(anyhow::anyhow!("Missing worker")),
        Authority::Recorder,
    )?;
    for status in ["idle", "working", "done", "idle"] {
        assert!(sample(&mut owner, &store, status)?.reconcile);
    }
    Ok(())
}

#[test]
fn lost_receipt_without_disposition_requires_reconciliation() -> Result<()> {
    let store = fixture()?;
    let baseline = store.read()?;
    let mut owner = Owner::default();
    sample(&mut owner, &store, "working")?;
    sample(&mut owner, &store, "done")?;
    private::save(&store.dir, &baseline)?;
    let idle = sample(&mut owner, &store, "idle")?;
    assert!(idle.reconcile && idle.summary.lane.is_none());
    Ok(())
}

#[test]
fn expired_sample_under_lock_cannot_record_a_finish() -> Result<()> {
    let store = fixture()?;
    let mut recovery = Recovery::default();
    let mut working = poll(&store, "working")?;
    recovery.accept(
        &store.repo,
        &mut working.roster,
        &working.state,
        Authority::Recorder,
        || true,
    )?;
    let mut done = poll(&store, "done")?;
    let first = std::cell::Cell::new(true);
    assert!(
        recovery
            .accept(
                &store.repo,
                &mut done.roster,
                &done.state,
                Authority::Recorder,
                || first.replace(false)
            )
            .is_err()
    );
    assert!(store.read()?.observed().is_empty());
    assert!(recovery.working.is_empty());
    Ok(())
}

#[test]
fn replacement_does_not_hide_or_block_another_workers_receipt() -> Result<()> {
    let store = fixture()?;
    let original = finish(&store)?;
    add_worker(&store, "replacement")?;
    let mut owner = Owner::default();
    sample(&mut owner, &store, "working")?;
    assert!(sample(&mut owner, &store, "done")?.reconcile);
    let state = store.read()?;
    assert!(state.review("demo") == Some(&original));
    assert!(state.review("other").is_some());
    let mut idle = poll(&store, "idle")?;
    let mut cold = Recovery::default();
    cold.accept(
        &store.repo,
        &mut idle.roster,
        &idle.state,
        Authority::ReadOnly,
        || true,
    )?;
    assert!(cold.unresolved());
    assert!(!idle.roster.finished(&state.duties[0]));
    assert!(idle.roster.finished(&state.duties[1]));
    Ok(())
}

fn add_worker(store: &Store, session: &str) -> Result<()> {
    let mut second = store.read()?.duties.remove(0);
    second.id = "other".into();
    store.repo.record("weaver".into(), second, false)?;
    pins(store, session)?;
    let path = store.repo.dashboard_dir()?.join("bindings.json");
    let mut bindings: Value = serde_json::from_slice(&fs::read(&path)?)?;
    bindings["tasks"].as_array_mut().unwrap().push(json!({
        "task":"other","pane":"other","terminal":"other","session":"other"
    }));
    fs::write(path, serde_json::to_vec(&bindings)?)?;
    Ok(())
}

#[test]
fn unpinned_ops_receipt_requires_reconciliation() -> Result<()> {
    let store = fixture()?;
    store.repo.update(|s| {
        s.duties[0].owner = "Ops".into();
        Ok(((), true))
    })?;
    let receipt = finish(&store)?;
    let path = store.repo.dashboard_dir()?.join("bindings.json");
    let mut bindings: Value = serde_json::from_slice(&fs::read(&path)?)?;
    bindings["tasks"] = json!([]);
    fs::write(path, serde_json::to_vec(&bindings)?)?;
    let mut cold = Owner::default();
    let result = sample(&mut cold, &store, "idle")?;
    assert!(result.reconcile && cold.0.conflict);
    assert!(store.read()?.review("demo") == Some(&receipt));
    Ok(())
}

#[test]
fn concurrent_rearm_retains_the_other_workers_missed_finish() -> Result<()> {
    let store = fixture()?;
    add_worker(&store, "dev")?;
    store.event(event(1))?;
    let mut owner = Owner::default();
    sample(&mut owner, &store, "working")?;
    let delayed = poll(&store, "done");
    store.dispose(rearm(), None, true)?;
    owner.accept(&store, delayed, Authority::Recorder)?;
    let idle = sample(&mut owner, &store, "idle")?;
    assert!(idle.reconcile && idle.summary.lane.is_none());
    assert_eq!(owner.0.unconfirmed.len(), 1);
    assert_eq!(owner.0.unconfirmed[0].1.duty(), "other");
    Ok(())
}
