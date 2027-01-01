mod fixture;
mod idle;
mod messages;
mod restart;
mod supervised;
use super::*;
use Outcome::*;
use fixture::*;
use serde_json::json;
use std::{cell::Cell, fs, path::PathBuf, thread, time::Duration};

thread_local! {
    pub(super) static AFTER_CHECK: Cell<Option<Box<dyn FnOnce()>>> = const { Cell::new(None) };
}

#[test]
#[ignore = "real continuous minute"]
fn elapsed_minute() -> Result<()> {
    let mut f = Fixture::new();
    f.clock = None;
    let start = Instant::now();
    let mut tx = Transaction::default();
    loop {
        if let Recorded(signal) = f.cycle(&mut tx)? {
            assert_eq!(signal, Signal::Idle);
            assert!(start.elapsed() >= Duration::from_secs(60));
            assert_eq!(f.count(), 1);
            println!(
                "elapsed {:?}, focused track idle, one recorded wake",
                start.elapsed()
            );
            assert_eq!(f.restart().unwrap_err().to_string(), "awaiting uptake");
            let record = read(&f.history.join("heartbeat-604/delivery.json"));
            let wake = &record["lastWake"];
            assert_eq!(record["phase"], "submitted");
            assert!(wake["idleSeconds"].as_f64().unwrap() >= 60.);
            assert_eq!(record["sent"], wake["submittedAt"]);
            println!("elapsed original: {}", f.retain().display());
            return Ok(());
        }
        assert!(start.elapsed() < Duration::from_secs(85));
        thread::sleep(Duration::from_secs(2));
    }
}

#[test]
fn result_then_zero_check_then_goals() -> Result<()> {
    let mut f = Fixture::new();
    f.timer();
    f.goals();
    f.rows[1]["agent_status"] = json!("done");
    let path = f.store.join("state.json");
    let before = fs::read(&path)?;
    assert!(matches!(f.restart()?, Recorded(Signal::Result(_))));
    f.advance(120000);
    let reason = f.restart().unwrap_err().to_string();
    assert_eq!(reason, "cooldown");
    println!(
        "\n  Competing work: {} | at 120 s: {reason} | recorded {}",
        f.winners()?,
        f.count()
    );
    f.advance(1);
    assert!(matches!(f.restart()?, Recorded(Signal::Check(_))));
    f.advance(120001);
    assert!(matches!(f.restart()?, Recorded(Signal::Goals(_))));
    f.advance(120001);
    assert!(f.restart().is_err());
    assert_eq!(f.count(), 3);
    println!(
        "  After cooldowns: {} | recorded {}",
        f.winners()?,
        f.count()
    );
    assert_eq!(fs::read(path)?, before);
    assert!(!fs::read_to_string(&f.log)?.contains("private"));
    Ok(())
}

#[test]
fn goals_before_inbox_and_no_implicit_receipt() -> Result<()> {
    let mut f = Fixture::new();
    let id = f.answer();
    f.goals();
    let path = f.companion("inbox-replies-v1");
    let before = fs::read(&path)?;
    assert!(matches!(f.restart()?, Recorded(Signal::Goals(_))));
    f.advance(120001);
    assert_eq!(f.restart()?, Recorded(Signal::Inbox(format!("{id}@13"))));
    assert_eq!(fs::read(path)?, before);
    assert!(!f.companion("inbox-acks-v1").exists());
    assert!(!fs::read_to_string(&f.log)?.contains("private"));
    Ok(())
}

fn prior_wake(f: &Fixture) -> (PathBuf, Value) {
    let path = f.history.join("heartbeat-604/delivery.json");
    let mut record = read(&path);
    let file = f.witness.join("state.json");
    let mut witness = read(&file);
    witness["attempts"] =
        json!([{"signal":"Idle","reserved":62000,"submitted":63000,"working":64000}]);
    save(&file, witness);
    record["sent"] = json!(63);
    record["lastWake"] = json!({
        "generation":1, "roster":record["roster"], "samples":2,
        "idleFrom":1, "idleThrough":61, "idleSeconds":60,
        "reservedAt":62, "submittedAt":63, "workingAt":64,
        "followAt":0, "draftAt":0, "goalsAt":0, "inboxAt":0
    });
    (path, record)
}

#[test]
fn older_wake_cannot_supply_current_idle_time() -> Result<()> {
    let f = Fixture::new();
    let (path, mut record) = prior_wake(&f);
    let assignment = f.history.join("heartbeat-604/assignment.json");
    let mut next = read(&assignment);
    next["generation"] = json!(2);
    record["generation"] = json!(2);
    record["roster"] = json!(save(&assignment, next));
    save(&path, record);
    assert_eq!(f.restart()?, ObservingIdle);
    assert_eq!(f.count(), 0);
    Ok(())
}

#[test]
fn wake_conflict_preserves_individual_recovery_gates() -> Result<()> {
    let f = Fixture::new();
    f.answer();
    let (path, mut record) = prior_wake(&f);
    record["lastWake"]["roster"] = json!("a".repeat(64));
    save(&path, record.clone());
    let read = || Reading::read(&f.repo);
    let gates = || super::super::stable_inventory(None, read(), read).gates;
    assert_eq!(gates(), ["delivery history unverified"]);
    record["phase"] = json!("uncertain");
    record["sent"] = json!(62);
    record["lastWake"]["submittedAt"] = Value::Null;
    record["lastWake"]["workingAt"] = Value::Null;
    save(&path, record);
    assert_eq!(
        gates(),
        [
            "delivery history unverified",
            "reconcile uncertain delivery"
        ]
    );
    assert!(f.restart().is_err());
    assert_eq!(f.count(), 0);
    Ok(())
}

#[test]
fn conflicting_wake_never_reserves_or_records() -> Result<()> {
    let f = Fixture::new();
    let id = f.answer();
    let (path, mut record) = prior_wake(&f);
    record["lastWake"]["roster"] = json!("a".repeat(64));
    save(&path, record.clone());
    let witness = f.witness.join("state.json");
    let before = fs::read(&witness)?;
    for _ in 0..2 {
        assert_eq!(
            f.restart().unwrap_err().to_string(),
            "delivery history unverified"
        );
        assert_eq!(fs::read(&witness)?, before);
        assert_eq!(f.count(), 0);
        assert_eq!(read(&path), record);
    }
    record["lastWake"]["roster"] = record["roster"].clone();
    save(&path, record);
    assert_eq!(f.restart()?, Recorded(Signal::Inbox(format!("{id}@13"))));
    Ok(())
}

#[test]
fn ordinary_question_and_explicit_block() -> Result<()> {
    for blocked in [false, true] {
        let f = Fixture::new();
        let q = f.question();
        f.goals();
        if blocked {
            save(
                &f.companion("weaver-block-v1"),
                json!({"generation":1,"block":{"target":q,"why":"wait","recommend":"wait","resume":"review"}}),
            );
            assert_eq!(f.restart().unwrap_err().to_string(), "human blocker");
        } else {
            assert!(matches!(f.restart()?, Recorded(Signal::Goals(_))));
        }
        assert!(q.current(&f.repo.load()?.unwrap()));
    }
    Ok(())
}

#[test]
fn competing_reservations() -> Result<()> {
    let f = Fixture::new();
    f.timer();
    let barrier = std::sync::Barrier::new(2);
    let results = thread::scope(|scope| {
        let run = || {
            let source = Fixture::open(f.witness.parent().unwrap().to_owned());
            barrier.wait();
            source.restart()
        };
        let a = scope.spawn(run);
        let b = scope.spawn(run);
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(f.count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Ok(Recorded(Signal::Check(_)))))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r,Err(e) if e.to_string()=="cooldown"))
            .count(),
        1
    );
    Ok(())
}

fn near_minute(f: &mut Fixture, tx: &mut Transaction) -> Result<()> {
    assert_eq!(f.cycle(tx)?, ObservingIdle);
    for _ in 0..11 {
        f.advance(5000);
        assert_eq!(f.cycle(tx)?, ObservingIdle);
    }
    f.advance(4999);
    assert_eq!(f.cycle(tx)?, ObservingIdle);
    Ok(())
}

#[test]
fn continuous_minute_resets() -> Result<()> {
    for why in ["gap", "restart", "roster", "busy"] {
        let mut f = Fixture::new();
        let mut tx = Transaction::default();
        near_minute(&mut f, &mut tx)?;
        match why {
            "gap" => f.advance(6001),
            "restart" => tx = Transaction::default(),
            "roster" => {
                let hb = f.history.join("heartbeat-604");
                let mut assignment = read(&hb.join("assignment.json"));
                assignment["generation"] = json!(2);
                let hash = save(&hb.join("assignment.json"), assignment);
                let path = hb.join("delivery.json");
                let mut record = read(&path);
                record["generation"] = json!(2);
                record["roster"] = json!(hash);
                save(&path, record);
            }
            _ => {
                f.rows[1]["agent_status"] = json!("working");
                assert!(f.cycle(&mut tx).is_err());
                f.rows[1]["agent_status"] = json!("idle");
            }
        }
        f.advance(1);
        assert_eq!(f.cycle(&mut tx)?, ObservingIdle, "{why}");
        assert_eq!(f.count(), 0);
    }
    Ok(())
}

#[test]
fn heartbeat_needs_original_uptake_and_cooldown() -> Result<()> {
    for late in [false, true] {
        let mut f = Fixture::new();
        let mut tx = Transaction::default();
        near_minute(&mut f, &mut tx)?;
        f.advance(1);
        assert_eq!(f.cycle(&mut tx)?, Recorded(Signal::Idle));
        f.advance(1);
        let id = f.answer();
        f.goals();
        save(&f.companion("inbox-acks-v1"), json!({"ids":[id]}));
        if late {
            f.advance(120001);
        }
        f.rows[1]["agent_status"] = json!("working");
        assert!(f.restart().is_err());
        f.rows[1]["agent_status"] = json!("idle");
        f.rows[0]["agent_status"] = json!("working");
        f.rows[0]["agent_session"]["value"] = json!("replacement");
        assert!(f.restart().is_err());
        f.rows[0]["agent_session"]["value"] = json!("ops");
        f.rows[0]["agent_status"] = json!("idle");
        let waiting = f.restart().unwrap_err().to_string();
        assert_eq!(waiting, "awaiting uptake");
        if !late {
            println!(
                "\n  After receipt: {} | {waiting} | recorded {}",
                f.winners()?,
                f.count()
            );
        }
        f.rows[0]["agent_status"] = json!("working");
        assert_eq!(f.restart()?, OpsWorking);
        f.rows[0]["agent_status"] = json!("idle");
        if !late {
            f.advance(59998);
            let reason = f.restart().unwrap_err().to_string();
            assert_eq!(reason, "cooldown");
            println!("  Ops uptake, 59.999 s: {reason} | recorded {}", f.count());
            f.advance(1);
        }
        assert!(matches!(f.restart()?, Recorded(Signal::Goals(_))));
        assert_eq!(f.count(), 2);
        if !late {
            println!(
                "  Ops uptake, 60 s: {} | recorded {}",
                f.winners()?,
                f.count()
            );
        }
    }
    Ok(())
}

#[test]
fn deferred_inputs_never_record() {
    for case in [
        "typing",
        "overlay",
        "permission",
        "worker",
        "missing",
        "duplicate",
        "unknown",
        "hold",
        "floor",
        "enrollment",
        "draft",
        "stale",
        "cached editor",
        "submitted",
        "uncertain",
        "already",
        "unknown inbox",
    ] {
        reject_input(case);
    }
}

fn reject_input(case: &str) {
    let mut f = Fixture::new();
    if case == "unknown inbox" {
        f.answer();
        f.edit(|d| d["attempts"] = json!("unknown"));
    } else {
        f.timer();
    }
    let path = f.history.join("follow-state.json");
    let mut follow = read(&path);
    match case {
        "typing" => f.editor = f.editor.replace(&" ".repeat(24), "typing"),
        "overlay" => f.editor.push_str("\noverlay"),
        "permission" => f.rows[0]["permission_pending"] = json!(true),
        "worker" => f.rows[1]["agent_status"] = json!("working"),
        "missing" => {
            f.rows.pop();
        }
        "duplicate" => f.rows[1] = f.rows[0].clone(),
        "unknown" => f.edit(|d| d["attempts"] = json!("unknown")),
        "hold" => {
            f.edit(|d| d["state"] = json!({"held":{"reason":"pause","wait":d["state"]["waiting"]}}))
        }
        "floor" => follow["floor"] = json!(14),
        "enrollment" => {
            save(&f.history.join("heartbeat-604/enrolled.json"), json!({}));
        }
        "draft" => {
            save(
                &f.history.join("draft-state.json"),
                json!({"sent":0,"uncertain":false,"failed":false,"unseen":true}),
            );
        }
        "cached editor" => {
            f.stale_editor = f.clock;
            f.advance(4000);
        }
        "stale" => {
            f.stale = f.clock;
            f.advance(4000);
        }
        "submitted" => {
            let p = f.history.join("heartbeat-604/delivery.json");
            let mut v = read(&p);
            v["phase"] = json!("submitted");
            v["sent"] = json!(1);
            save(&p, v);
        }
        "uncertain" => follow["uncertain"] = json!(true),
        "already" => {
            follow["sentReasons"] = json!(["check due"]);
            follow["worked"] = json!(true);
            follow["sent"] = json!(1700000000);
        }
        _ => (),
    }
    save(&path, follow);
    assert!(f.restart().is_err(), "{case}");
    assert_eq!(f.count(), 0, "{case}");
}

#[test]
fn late_changes_before_and_after_reservation() -> Result<()> {
    for stage in [2, 3] {
        for what in ["duty", "draft", "history"] {
            late_change(stage, what)?;
        }
    }
    Ok(())
}

fn late_change(stage: usize, what: &'static str) -> Result<()> {
    let mut f = Fixture::new();
    f.timer();
    let path = match what {
        "duty" => f.store.join("state.json"),
        "draft" => f.history.join("draft-state.json"),
        _ => f.history.join("goals-wake.json"),
    };
    let original = read(&path);
    let target = path.clone();
    f.change = Some(Box::new(move |n| {
        if n == stage {
            let mut v = read(&target);
            match what {
                "duty" => v["duties"][1]["next"] = json!("changed"),
                "draft" => v["unseen"] = json!(true),
                _ => v["sent"] = json!(1),
            }
            save(&target, v);
        }
    }));
    assert!(f.restart().is_err());
    assert_eq!(f.count(), 0);
    save(&path, original);
    if stage == 2 {
        assert!(matches!(f.restart()?, Recorded(Signal::Check(_))));
    } else {
        assert_eq!(
            f.restart().unwrap_err().to_string(),
            "reconcile uncertain delivery"
        );
    }
    Ok(())
}

#[test]
fn late_editor_veto() -> Result<()> {
    for stage in [2, 3] {
        let mut f = Fixture::new();
        f.timer();
        f.draft_at = Some(stage);
        let veto = f.restart().unwrap_err().root_cause().to_string();
        assert_eq!(veto, "editor unavailable");
        assert_eq!(f.count(), 0);
        if stage == 3 {
            let restart = f.restart().unwrap_err().to_string();
            assert_eq!(restart, "reconcile uncertain delivery");
            println!(
                "\n  Late veto after reservation: {veto} | restart: {restart} | recorded {}",
                f.count()
            );
        } else {
            assert!(matches!(f.restart()?, Recorded(Signal::Check(_))));
        }
    }
    Ok(())
}

#[test]
fn next_verified_revision_gets_one_new_check() -> Result<()> {
    let mut f = Fixture::new();
    f.timer();
    let first = f.restart()?;
    assert!(matches!(first, Recorded(Signal::Check(_))));
    f.advance(120001);
    f.edit(|d| {
        d["progress"]["revision"] = json!(14);
        d["progress"]["last"]["revision"] = json!(13);
        d["attempts"] = json!({"remaining":2});
    });
    assert_eq!(
        f.restart().unwrap_err().to_string(),
        "follow revision unverified"
    );
    let path = f.history.join("follow-state.json");
    let mut follow = read(&path);
    follow["floor"] = json!(14);
    follow["rev"] = json!("14");
    follow["wait"]["Revision"] = json!("14");
    save(&path, follow);
    let before = fs::read(f.store.join("state.json"))?;
    let second = f.restart()?;
    assert!(matches!(second, Recorded(Signal::Check(_))));
    assert_ne!(first, second);
    f.advance(120001);
    assert_eq!(f.restart().unwrap_err().to_string(), "pending review");
    assert_eq!(fs::read(f.store.join("state.json"))?, before);
    assert_eq!(f.count(), 2);
    Ok(())
}

#[test]
fn cached_participants_do_not_complete_the_minute() -> Result<()> {
    let mut f = Fixture::new();
    let mut tx = Transaction::default();
    near_minute(&mut f, &mut tx)?;
    f.stale = f.clock;
    f.stale_editor = f.clock;
    f.advance(1);
    assert_eq!(f.cycle(&mut tx)?, ObservingIdle);
    assert_eq!(f.count(), 0);
    f.stale = None;
    f.stale_editor = None;
    assert_eq!(f.cycle(&mut tx)?, Recorded(Signal::Idle));
    assert_eq!(f.count(), 1);
    Ok(())
}

#[test]
fn timely_polls_cannot_hide_a_participant_gap() -> Result<()> {
    let mut f = Fixture::new();
    let mut tx = Transaction::default();
    let start = f.now();
    for i in 0..=12 {
        // Polls at 55 and 60 seconds see observations from 53 and 60 seconds.
        f.stale = (i == 11).then(|| start.later(53000));
        f.stale_editor = f.stale;
        assert_eq!(f.cycle(&mut tx)?, ObservingIdle);
        f.advance(5000);
    }
    assert_eq!(f.count(), 0);
    Ok(())
}
