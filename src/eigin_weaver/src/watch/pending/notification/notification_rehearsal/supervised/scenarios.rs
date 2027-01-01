use super::*;

#[test]
fn competing_senders() -> Result<()> {
    for (first, second) in [
        (Role::Native, Role::Fallback),
        (Role::Fallback, Role::Native),
    ] {
        let mut s = Supervisor::new()?;
        s.start(first, 0)?;
        let other = Sender::spawn(&s.f, second, s.wall(0))?;
        other.expect(b'B')?;
        other.finish()?;
        assert!(s.attempts()?.is_empty());
        assert_eq!(s.f.count(), 0);
        s.admit(b'R')?;
        assert!(matches!(s.accept()?, Signal::Check(_)));
        s.drain()?;
        assert_eq!(s.f.count(), 1);
        println!(
            "Verified fixture: {first:?} held the pinned lock; {second:?} blocked before reservation; one record"
        );
    }
    Ok(())
}

fn legacy_bytes(f: &Fixture) -> Result<std::collections::BTreeMap<&'static str, Vec<u8>>> {
    [
        "pins",
        "follow-state.json",
        "follow-assignment.json",
        "draft-state.json",
        "goals-wake.json",
        "inbox-603/approved.json",
        "inbox-603/enrolled.json",
        "inbox-603/inbox-603.json",
        "heartbeat-604/approved.json",
        "heartbeat-604/enrolled.json",
        "heartbeat-604/assignment.json",
        "heartbeat-604/delivery.json",
        "follow.lock",
    ]
    .into_iter()
    .map(|name| Ok((name, fs::read(f.history.join(name))?)))
    .collect()
}

#[test]
fn drain_restart_and_return() -> Result<()> {
    let mut s = Supervisor::new()?;
    let mut before = legacy_bytes(&s.f)?;
    s.start(Role::Fallback, 0)?;
    s.admit(b'R')?;
    assert!(matches!(s.accept()?, Signal::Check(_)));
    s.drain()?;
    assert_eq!(legacy_bytes(&s.f)?, before);
    s.start(Role::Native, 0)?;
    s.child().expect(b'C')?;
    s.stop()?;
    s.reconcile()?;
    s.refresh(121000)?;
    s.start(Role::Native, 121000)?;
    s.admit(b'R')?;
    let mut goals: Value = serde_json::from_slice(&before["goals-wake.json"])?;
    goals["requests"]["w1"] = json!("uncertain");
    assert!(matches!(s.accept()?, Signal::Goals(_)));
    assert_eq!(read(&s.f.history.join("goals-wake.json")), goals);
    s.drain()?;
    goals["requests"]["w1"] = json!("submitted");
    goals["sent"] = json!(s.wall(121000) as f64 / 1000.);
    before.insert("goals-wake.json", serde_json::to_vec(&goals)?);
    assert_eq!(legacy_bytes(&s.f)?, before);
    s.refresh(242000)?;
    s.start(Role::Fallback, 242000)?;
    s.child().expect(b'P')?;
    s.stop()?;
    s.reconcile()?;
    assert_eq!(legacy_bytes(&s.f)?, before);
    assert_eq!(s.f.count(), 2);
    assert_eq!(s.attempts()?.len(), 2);
    println!(
        "Fallback → native → fallback: cooldown held, pending Goals preserved, two records, no replay"
    );
    Ok(())
}

#[test]
fn interrupted_rollback() -> Result<()> {
    let mut s = Supervisor::new()?;
    s.start(Role::Native, 0)?;
    s.admit(b'R')?;
    s.accept()?;
    // Kill after acceptance, before acknowledging the pending reservation.
    s.draining = true;
    drop(s.active.take());
    assert_eq!(
        s.reconcile().unwrap_err().to_string(),
        "reconcile uncertain delivery"
    );
    assert!(s.start(Role::Fallback, 242000).is_err());
    assert_eq!(s.f.count(), 1);
    assert_eq!(s.attempts()?[0]["submitted"], Value::Null);
    println!("Interrupted rollback: one accepted, reservation unresolved, fallback refused");
    Ok(())
}

#[test]
fn supervision_lost() -> Result<()> {
    for reserved in [false, true] {
        let mut s = Supervisor::new()?;
        s.start(Role::Native, 0)?;
        if reserved {
            s.admit(b'R')?;
        }
        s.child().expect(if reserved { b'S' } else { b'R' })?;
        s.stop()?;
        assert_eq!(s.f.count(), 0);
        assert_eq!(s.attempts()?.len(), usize::from(reserved));
        assert!(s.start(Role::Fallback, 242000).is_err());
    }
    println!("Supervisor disconnected: no new records before or after reservation");
    Ok(())
}

#[test]
fn changed_evidence_stops_submission() -> Result<()> {
    for loss in [
        "coverage",
        "identity",
        "scope",
        "lock",
        "generation",
        "floor",
    ] {
        let mut s = Supervisor::new()?;
        s.start(Role::Native, 0)?;
        s.admit(b'R')?;
        s.child().expect(b'S')?;
        match loss {
            "coverage" => {
                let path = s.f.history.join("heartbeat-604/activity.json");
                let mut activity = read(&path);
                activity["at"] = json!(1);
                save(&path, activity);
            }
            "lock" => {
                let path = s.f.history.join("follow.lock");
                fs::rename(&path, path.with_extension("old"))?;
                save(&path, json!(null));
            }
            _ => {
                let (name, field, value) = match loss {
                    "identity" => ("pins", "ops", json!(["new", "ops", "/fixture"])),
                    "scope" => ("inbox-603/inbox-603.json", "scope", json!("wrong")),
                    "generation" => ("heartbeat-604/assignment.json", "generation", json!(2)),
                    _ => ("follow-state.json", "floor", json!(14)),
                };
                let path = s.f.history.join(name);
                let mut v = read(&path);
                v[field] = value;
                save(&path, v);
            }
        }
        assert!(s.submit().is_err(), "{loss}");
        s.stop()?;
        assert_eq!(s.f.count(), 0);
        assert_eq!(s.attempts()?[0]["submitted"], Value::Null);
    }
    Ok(())
}

#[test]
fn restored_old_witness_cannot_replay() -> Result<()> {
    let mut s = Supervisor::new()?;
    let path = s.f.witness.join("state.json");
    let empty = read(&path);
    s.start(Role::Native, 0)?;
    s.admit(b'R')?;
    s.accept()?;
    s.drain()?;
    save(&path, empty);
    assert!(s.start(Role::Fallback, 242000).is_err());
    assert_eq!(s.f.count(), 1);
    Ok(())
}

#[test]
fn no_restart_on_expired_coverage_or_replaced_lock() -> Result<()> {
    for replace in [false, true] {
        let mut s = Supervisor::new()?;
        s.start(Role::Native, 0)?;
        s.child().expect(b'R')?;
        s.stop()?;
        s.reconcile()?;
        if replace {
            s.refresh(121000)?;
            let path = s.f.history.join("follow.lock");
            fs::rename(&path, path.with_extension("released"))?;
            save(&path, json!(null));
        }
        assert!(s.start(Role::Fallback, 121000).is_err());
        s.stop()?;
        assert!(s.attempts()?.is_empty());
        assert_eq!(s.f.count(), 0);
    }
    Ok(())
}

#[test]
fn long_temp_path() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix(&"deep-".repeat(24))
        .tempdir()?;
    let root = temp.path().canonicalize()?;
    assert!(root.as_os_str().len() > 108);
    let case = format!(
        "{}::competing_senders",
        module_path!().split_once("::").unwrap().1
    );
    for path in [
        root.as_path(),
        std::path::Path::new(root.file_name().unwrap()),
    ] {
        let status = std::process::Command::new(std::env::current_exe()?)
            .env_clear()
            .current_dir(root.parent().unwrap())
            .env("TMPDIR", path)
            .args(["--exact", &case, "--nocapture"])
            .status()?;
        ensure!(status.success(), "long-path contention failed");
    }
    Ok(())
}

#[test]
fn substituted_confirmation_blocks_handoff() -> Result<()> {
    let mut s = Supervisor::new()?;
    s.start(Role::Native, 0)?;
    s.admit(b'R')?;
    assert!(matches!(s.accept()?, Signal::Check(_)));
    s.draining = true;
    s.child().allow()?;
    s.child().expect(b'D')?;
    s.stop()?;
    let path = s.f.witness.join("state.json");
    let mut witness = read(&path);
    witness["attempts"][0]["signal"] = json!(Signal::Goals("replacement".into()));
    save(&path, witness);
    assert_eq!(s.reconcile().unwrap_err().to_string(), "incomplete handoff");
    assert!(s.start(Role::Fallback, 121000).is_err());
    assert_eq!(s.f.count(), 1);
    Ok(())
}

#[test]
fn missing_or_malformed_witness_stops_both_directions() -> Result<()> {
    for (first, next) in [
        (Role::Native, Role::Fallback),
        (Role::Fallback, Role::Native),
    ] {
        let mut s = Supervisor::new()?;
        s.start(first, 0)?;
        s.admit(b'R')?;
        s.accept()?;
        s.drain()?;
        s.refresh(121000)?;
        let path = s.f.witness.join("state.json");
        fs::remove_file(&path)?;
        assert!(s.start(next, 121000).is_err());
        save(&path, json!({"attempts": "wrong"}));
        assert!(s.start(next, 121000).is_err());
        assert!(s.active.is_none());
        assert_eq!(s.f.count(), 1);
    }
    Ok(())
}

fn idle_steps(s: &mut Supervisor, steps: usize) -> Result<()> {
    for _ in 0..steps {
        s.child().expect(b'I')?;
        s.offset += 5000;
        s.refresh(s.offset)?;
        s.child().allow()?;
        s.admit(b'E')?;
    }
    Ok(())
}

#[test]
fn idle_admission_rejects_substituted_episode_or_worker_binding() -> Result<()> {
    for private in [false, true] {
        let f = Fixture::new();
        f.question();
        let mut s = Supervisor::with_fixture(f)?;
        let initial = read(&s.f.witness.join("state.json"));
        s.start(Role::Native, 0)?;
        idle_steps(&mut s, 12)?;
        s.admit(b'R')?;
        s.child().expect(b'S')?;
        let path = if private {
            s.f.witness.join("state.json")
        } else {
            s.f.history.join("heartbeat-604/delivery.json")
        };
        let mut value = read(&path);
        if private {
            value["workers"] = initial["workers"].clone();
        } else {
            value["lastWake"]["samples"] = json!(14);
        }
        save(&path, value.clone());
        assert!(s.submit().is_err());
        s.stop()?;
        assert_eq!(read(&path), value);
        assert_eq!(s.f.count(), 0);
        assert!(s.reconcile().is_err());
    }
    Ok(())
}

#[test]
fn idle_credit_and_uptake_across_handoff() -> Result<()> {
    let f = Fixture::new();
    f.question();
    let mut s = Supervisor::with_fixture(f)?;
    s.start(Role::Fallback, 0)?;
    idle_steps(&mut s, 11)?;
    s.child().expect(b'I')?;
    s.stop()?;
    s.reconcile()?;
    s.refresh(60000)?;
    s.start(Role::Native, 60000)?;
    idle_steps(&mut s, 12)?;
    s.admit(b'R')?;
    assert_eq!(s.accept()?, Signal::Idle);
    s.drain()?;

    s.refresh(121000)?;
    s.start(Role::Fallback, 121000)?;
    s.child().expect(b'A')?;
    s.stop()?;
    s.reconcile()?;
    s.f.rows[0]["agent_status"] = json!("working");
    s.refresh(122000)?;
    s.start(Role::Native, 122000)?;
    s.child().expect(b'W')?;
    s.stop()?;
    let observed = s.wall(122000);
    s.confirmed[0]["working"] = json!(observed);
    let history = s.inputs.history.as_mut().unwrap();
    let mut expected = history.heartbeat().clone();
    expected["phase"] = json!("armed");
    expected["lastWake"]["workingAt"] = heartbeat::seconds(observed);
    history.expect_heartbeat(expected);
    s.reconcile()?;
    s.f.rows[0]["agent_status"] = json!("idle");
    s.refresh(179999)?;
    s.start(Role::Fallback, 179999)?;
    s.child().expect(b'C')?;
    s.stop()?;
    s.reconcile()?;
    s.refresh(180000)?;
    s.start(Role::Native, 180000)?;
    s.child().expect(b'I')?;
    s.stop()?;
    s.reconcile()?;
    assert_eq!(s.f.count(), 1);
    println!("Idle restart: zero inherited credit; original Ops uptake and 60 s cooldown required");
    Ok(())
}

#[test]
fn changed_health_with_same_expiry_keeps_inventory() -> Result<()> {
    use crate::watch::pending::observed_summary;
    let s = Supervisor::new()?;
    let f = &s.f;
    // Use real observation time for the foreground reader.
    let at = chrono::Utc::now().timestamp_millis();
    let now = at as f64 / 1000.;
    let follow = f.history.join("follow-health.json");
    let mut health = read(&follow);
    health["at"] = json!(now);
    health["inboxAt"] = json!(now);
    save(&follow, health);
    let path = f.history.join("heartbeat-604/activity.json");
    let mut activity = read(&path);
    activity["at"] = json!(now);
    save(&path, activity.clone());
    let owner = Roster::load(&f.repo)?;
    let observe = |change: bool| {
        let mut second = false;
        observed_summary(&f.repo, Some(&owner), at, || {
            if second && change {
                let mut next = activity.clone();
                next["seconds"] = json!(1);
                save(&path, next);
            }
            second = true;
            Reading::read(&f.repo)
        })
    };
    let stable = observe(false);
    assert!(matches!(stable.delivery, Some(Report::Reported(_))));
    let changed = observe(true);
    assert_eq!(changed.delivery, Some(Report::Unavailable));
    assert_eq!(stable.line(), changed.line());
    Ok(())
}

#[test]
fn replacement_at_reservation_barrier_is_preserved() -> Result<()> {
    let mut s = Supervisor::new()?;
    s.start(Role::Native, 0)?;
    s.child().expect(b'R')?;
    let path = s.f.witness.join("state.json");
    let mut changed = read(&path);
    changed["enrollment"] = json!("changed");
    let replacement = path.with_extension("next");
    save(&replacement, changed.clone());
    fs::rename(replacement, &path)?;
    assert_eq!(
        s.authorize(b'R', None).unwrap_err().to_string(),
        "recording witness changed"
    );
    s.stop()?;
    assert_eq!(read(&path), changed);
    assert_eq!(s.f.count(), 0);
    Ok(())
}

#[test]
fn known_uncertainty_outweighs_unavailable_bindings() {
    let f = Fixture::new();
    let path = f.history.join("follow-state.json");
    let mut follow = read(&path);
    follow["uncertain"] = json!(true);
    save(&path, follow);
    let summary = crate::watch::pending::summary(&f.repo, None, f.now().wall);
    assert!(summary.defer.contains("reconcile uncertain delivery"));
    assert_eq!(summary.delivery, Some(Report::Reconcile));
}

fn queued_goals() -> Result<Supervisor> {
    let f = Fixture::new();
    f.question();
    f.goals();
    let mut s = Supervisor::with_fixture(f)?;
    s.start(Role::Native, 0)?;
    s.admit(b'R')?;
    Ok(s)
}

#[test]
fn goals_reservation_rejects_unrelated_drift() -> Result<()> {
    for change in [
        "extra request",
        "cooldown",
        "premature submission",
        "witness",
        "other lane",
    ] {
        let mut s = queued_goals()?;
        s.child().expect(b'S')?;
        let path = match change {
            "witness" => s.f.witness.join("state.json"),
            "other lane" => s.f.history.join("draft-state.json"),
            _ => s.f.history.join("goals-wake.json"),
        };
        let mut value = read(&path);
        match change {
            "witness" => value["enrollment"] = json!("changed"),
            "extra request" => value["requests"]["w2"] = json!("submitted"),
            "premature submission" => value["requests"]["w1"] = json!("submitted"),
            _ => value["sent"] = json!(1),
        }
        save(&path, value.clone());
        assert!(s.submit().is_err(), "{change}");
        s.stop()?;
        assert_eq!(read(&path), value);
        assert_eq!(s.f.count(), 0);
        assert!(s.reconcile().is_err());
        assert!(s.start(Role::Fallback, 121000).is_err());
    }
    Ok(())
}

#[test]
fn goals_drain_rejects_lost_submission_or_changed_cooldown() -> Result<()> {
    for lost in [false, true] {
        let mut s = queued_goals()?;
        assert!(matches!(s.accept()?, Signal::Goals(_)));
        s.draining = true;
        s.child().allow()?;
        s.child().expect(b'D')?;
        s.stop()?;
        let path = s.f.history.join("goals-wake.json");
        let mut value = read(&path);
        assert_eq!(value["requests"]["w1"], "submitted");
        if lost {
            value["requests"] = json!({});
        } else {
            value["sent"] = json!(1);
        }
        save(&path, value);
        assert!(s.reconcile().is_err());
        assert!(s.start(Role::Fallback, 121000).is_err());
        assert_eq!(s.f.count(), 1);
    }
    Ok(())
}

#[test]
fn post_challenge_replacement_blocks_both_reservations() -> Result<()> {
    for name in ["state.json", "state.lock"] {
        let f = Fixture::new();
        f.goals();
        let path = f.witness.join(name);
        let before = legacy_bytes(&f)?;
        let outcome = Transaction::default().checked_cycle(
            Rehearsal {
                repo: &f.repo,
                dir: &f.dir(),
                source: &f,
            },
            (None, || {
                let other = path.with_extension("replacement");
                fs::copy(&path, &other)?;
                fs::rename(other, &path)?;
                Ok(())
            }),
            |signal| f.record(signal),
        );
        assert_eq!(
            outcome.unwrap_err().to_string(),
            "recording evidence replaced"
        );
        assert_eq!(legacy_bytes(&f)?, before);
        assert_eq!(read(&f.witness.join("state.json"))["attempts"], json!([]));
        assert_eq!(f.count(), 0);
    }
    Ok(())
}
