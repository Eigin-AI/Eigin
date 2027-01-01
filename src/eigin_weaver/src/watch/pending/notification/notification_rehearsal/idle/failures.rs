use super::*;

fn ready() -> Result<(Fixture, Transaction)> {
    let mut f = Fixture::new();
    let mut tx = Transaction::default();
    near_minute(&mut f, &mut tx)?;
    f.advance(1);
    Ok((f, tx))
}

fn submitted() -> Result<Fixture> {
    let (mut f, mut tx) = ready()?;
    assert_eq!(f.cycle(&mut tx)?, Recorded(Signal::Idle));
    f.advance(1);
    f.rows[0]["agent_status"] = json!("working");
    Ok(f)
}

#[test]
fn unrelated_checkout_vetoes_idle_recording() -> Result<()> {
    let (mut f, mut tx) = ready()?;
    f.editor = f
        .editor
        .replace(f.repo.root.to_str().unwrap(), "~/Repositories/eigin");
    assert!(f.cycle(&mut tx).is_err());
    assert_eq!(f.count(), 0);
    Ok(())
}

#[test]
fn competing_observers_cannot_both_record() -> Result<()> {
    let (f, mut first) = ready()?;
    let mut other = Fixture::open(f.witness.parent().unwrap().to_owned());
    let mut second = Transaction::default();
    near_minute(&mut other, &mut second)?;
    other.advance(1);
    let barrier = std::sync::Barrier::new(2);
    let base = f.witness.parent().unwrap().to_owned();
    let run = |tx: &mut Transaction, clock| {
        let mut f = Fixture::open(base.clone());
        f.clock = clock;
        barrier.wait();
        f.cycle(tx)
    };
    let [a, b] = [f.clock, other.clock];
    let results = thread::scope(|s| {
        let x = s.spawn(|| run(&mut first, a));
        let y = s.spawn(|| run(&mut second, b));
        [x.join().unwrap(), y.join().unwrap()]
    });
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Ok(Recorded(Signal::Idle))))
            .count(),
        1
    );
    assert_eq!(f.count(), 1);
    Ok(())
}

#[test]
fn working_requires_fresh_original_under_the_same_assignment_and_lock() -> Result<()> {
    for case in [
        "lock",
        "generation",
        "rewritten wake",
        "wrong ops",
        "cached",
        "assignment replaced",
        "lease replaced",
    ] {
        let mut f = submitted()?;
        let path = f.history.join(FILE);
        let assignment = f.history.join("heartbeat-604/assignment.json");
        let mut held = None;
        match case {
            "lock" => held = Some(Lease::acquire(f.history.clone())?),
            "generation" | "rewritten wake" => {
                let mut next = read(&assignment);
                next["generation"] = json!(2);
                let mut record = read(&path);
                record["generation"] = json!(2);
                record["roster"] = json!(save(&assignment, next));
                if case == "rewritten wake" {
                    record["lastWake"]["generation"] = record["generation"].clone();
                    record["lastWake"]["roster"] = record["roster"].clone();
                }
                save(&path, record);
            }
            "wrong ops" => f.rows[0]["agent_session"]["value"] = json!("other"),
            "cached" => {
                f.stale = f.clock;
                f.advance(1);
            }
            _ => {
                let file = if case == "lease replaced" {
                    f.history.join("follow.lock")
                } else {
                    assignment
                };
                AFTER_CHECK.set(Some(Box::new(move || {
                    let old = read(&file);
                    fs::remove_file(&file).unwrap();
                    save(&file, old);
                })));
            }
        }
        let private = f.witness.join("state.json");
        let before = (read(&path), read(&private));
        assert!(f.restart().is_err(), "{case}");
        assert_eq!(before, (read(&path), read(&private)), "{case}");
        assert_eq!(f.count(), 1);
        drop(held);
    }
    Ok(())
}

#[test]
fn mismatched_evidence_never_allows_another_recording() -> Result<()> {
    for case in [
        "missing",
        "empty",
        "private time",
        "lost wake",
        "bad span",
        "overlap",
        "partial uptake",
    ] {
        let mut f = submitted()?;
        assert_eq!(f.restart()?, OpsWorking);
        let path = f.history.join(FILE);
        let private = f.witness.join("state.json");
        let mut book = read(&private);
        let mut record = read(&path);
        match case {
            "missing" => fs::remove_file(&private)?,
            "empty" => book["attempts"] = json!([]),
            "private time" => book["attempts"][0]["reserved"] = json!(1),
            "lost wake" => {
                record.as_object_mut().unwrap().remove("lastWake");
                record["sent"] = json!(0);
            }
            "bad span" => record["lastWake"]["idleSeconds"] = json!(100),
            "overlap" => {
                let file = f.history.join("draft-state.json");
                let mut draft = read(&file);
                draft["sent"] = record["lastWake"]["idleThrough"].clone();
                save(&file, draft);
            }
            _ => book["attempts"][0]["working"] = Value::Null,
        }
        if private.exists() {
            save(&private, book);
        }
        save(&path, record.clone());
        f.rows[0]["agent_status"] = json!("idle");
        f.advance(240000);
        f.goals();
        assert!(f.restart().is_err(), "{case}");
        assert_eq!(read(&path), record);
        assert_eq!(f.count(), 1);
    }
    Ok(())
}

#[test]
fn late_priority_or_editor_veto_preserves_the_fence() -> Result<()> {
    for stage in [2, 3] {
        for editor in [false, true] {
            let (mut f, mut tx) = ready()?;
            let probe = f.probe.get() + stage;
            if editor {
                f.draft_at = Some(probe);
            } else {
                let base = f.witness.parent().unwrap().to_owned();
                f.change = Some(Box::new(move |n| {
                    if n == probe {
                        Fixture::open(base.clone()).goals();
                    }
                }));
            }
            assert!(f.cycle(&mut tx).is_err());
            assert_eq!(f.count(), 0);
            let expected = if stage == 2 { "armed" } else { "uncertain" };
            assert_eq!(read(&f.history.join(FILE))["phase"], expected);
            if stage == 3 {
                assert!(f.restart().is_err());
            }
        }
    }
    Ok(())
}

struct SlowProbe<'a> {
    fixture: &'a Fixture,
    delay_at: usize,
    cached_close: bool,
}

impl Source for SlowProbe<'_> {
    fn now(&self) -> Time {
        if self.fixture.probe.get() >= self.delay_at {
            self.fixture.now().later(3000)
        } else {
            self.fixture.now()
        }
    }

    fn participants(&self) -> Result<(Time, Vec<Value>)> {
        let at = if self.cached_close {
            self.fixture.now()
        } else {
            self.now()
        };
        Ok((at, self.fixture.rows.clone()))
    }

    fn ops_editor(&self, pane: &str) -> Result<(Time, Vec<u8>)> {
        let (_, editor) = self.fixture.ops_editor(pane)?;
        Ok((self.now(), editor))
    }
}

impl SlowProbe<'_> {
    fn cycle(&self, tx: &mut Transaction) -> Result<Outcome> {
        let f = self.fixture;
        tx.cycle(
            Rehearsal {
                repo: &f.repo,
                dir: &f.dir(),
                source: self,
            },
            |s| f.record(s),
        )
    }
}

#[test]
fn first_probe_delay_earns_no_idle_time() -> Result<()> {
    let mut f = Fixture::new();
    let start = f.now();
    let mut tx = Transaction::default();
    let slow = SlowProbe {
        fixture: &f,
        delay_at: 1,
        cached_close: false,
    };
    assert_eq!(slow.cycle(&mut tx)?, ObservingIdle);
    for _ in 0..12 {
        f.advance(5000);
        assert_eq!(f.cycle(&mut tx)?, ObservingIdle);
    }
    f.advance(3000);
    assert_eq!(f.cycle(&mut tx)?, Recorded(Signal::Idle));
    let record = read(&f.history.join(FILE));
    assert_eq!(
        record["lastWake"]["idleFrom"],
        heartbeat::seconds(start.later(3000).wall)
    );
    assert_eq!(record["lastWake"]["idleSeconds"], 60.);
    Ok(())
}

#[test]
fn cached_closing_participants_veto_both_confirmations() -> Result<()> {
    for stage in [2, 3] {
        let (f, mut tx) = ready()?;
        let probe = SlowProbe {
            fixture: &f,
            delay_at: f.probe.get() + stage,
            cached_close: true,
        };
        assert_eq!(
            probe.cycle(&mut tx).unwrap_err().root_cause().to_string(),
            "participants changed"
        );
        assert_eq!(f.count(), 0);
        assert_eq!(
            read(&f.history.join(FILE))["phase"],
            if stage == 2 { "armed" } else { "uncertain" }
        );
    }
    Ok(())
}

#[test]
fn full_witness_leaves_both_stores_intact() -> Result<()> {
    let mut f = Fixture::new();
    let private = f.witness.join("state.json");
    let mut book = read(&private);
    book["attempts"] = Value::Array((1..=128).map(|id| json!({"signal":{"Check":format!("check-{id}")},"reserved":id,"submitted":id,"working":null})).collect());
    save(&private, book);
    let files = [private, f.history.join(FILE)];
    let snapshot = || files.each_ref().map(|path| fs::read(path).unwrap());
    let before = snapshot();
    let mut tx = Transaction::default();
    near_minute(&mut f, &mut tx)?;
    f.advance(1);
    assert_eq!(
        f.cycle(&mut tx).unwrap_err().root_cause().to_string(),
        "recording full"
    );
    assert_eq!(before, snapshot());
    assert_eq!(f.count(), 0);
    Ok(())
}
