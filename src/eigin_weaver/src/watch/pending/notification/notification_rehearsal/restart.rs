use super::*;

// Exit without unwinding so the parent must recover from disk alone.
fn interrupt(stage: String) -> Result<()> {
    let base = std::env::current_dir()?;
    ensure!(
        base.starts_with(std::env::temp_dir().canonicalize()?)
            && base.join("witness/state.json").is_file(),
        "expected disposable fixture"
    );
    let mut f = Fixture::open(base);
    let at = match stage.as_str() {
        "before" => 2,
        "reserved" => 3,
        _ => 0,
    };
    f.change = Some(Box::new(move |n| {
        if n == at {
            std::process::exit(42)
        }
    }));
    let outcome = Transaction::default().cycle(
        Rehearsal {
            repo: &f.repo,
            dir: &f.dir(),
            source: &f,
        },
        |s| {
            f.record(s)?;
            if stage == "submitted" {
                std::process::exit(42)
            }
            Ok(())
        },
    )?;
    assert!(matches!(outcome, Recorded(Signal::Check(_))));
    std::process::exit(42)
}

#[test]
fn process_restart() -> Result<()> {
    const KEY: &str = "WEAVER_612_TEST_INTERRUPTION";
    if let Ok(stage) = std::env::var(KEY) {
        return interrupt(stage);
    }
    for stage in ["before", "reserved", "submitted", "confirmed"] {
        let mut f = Fixture::new();
        f.timer();
        let status = std::process::Command::new(std::env::current_exe()?)
            .current_dir(f.witness.parent().unwrap())
            .stdout(std::process::Stdio::null())
            .env_clear()
            .env("TMPDIR", std::env::temp_dir())
            .env(KEY, stage)
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .status()?;
        assert_eq!(status.code(), Some(42));
        f.advance(180000);
        let recorded = usize::from(matches!(stage, "submitted" | "confirmed"));
        assert_eq!(f.count(), recorded);
        match stage {
            "before" => assert!(matches!(f.restart()?, Recorded(Signal::Check(_)))),
            "confirmed" => assert_eq!(f.restart().unwrap_err().to_string(), "pending review"),
            _ => {
                f.goals();
                for activity in ["working", "idle"] {
                    f.rows[0]["agent_status"] = json!(activity);
                    assert_eq!(
                        f.restart().unwrap_err().to_string(),
                        "reconcile uncertain delivery"
                    );
                }
            }
        }
        assert_eq!(f.count(), usize::from(stage != "reserved"));
        println!("\n  Restart {stage}: recorded {}", f.count());
    }
    Ok(())
}

#[test]
fn saved_reply_at_zero_competes_without_spending_credit() -> Result<()> {
    let mut f = Fixture::new();
    let id = f.answer();
    f.edit(|d| d["attempts"] = json!({"remaining":0}));
    f.goals();
    f.rows[1]["agent_status"] = json!("done");
    let paths = [
        f.store.join("state.json"),
        f.companion("inbox-replies-v1"),
        f.companion("discussion-weaver"),
    ];
    let before = paths.each_ref().map(|p| fs::read(p).unwrap());
    let worker = crate::watch::pending::duty_ref(&f.repo.load()?.unwrap().duties[1]);
    let expected = [
        Signal::Result(worker),
        Signal::Goals(crate::watch::storage::digest(b"w1")),
        Signal::Inbox(format!("{id}@13")),
    ];
    for (index, winner) in expected.into_iter().enumerate() {
        assert_eq!(f.restart()?, Recorded(winner));
        assert_eq!(f.count(), index + 1);
        assert_eq!(paths.each_ref().map(|p| fs::read(p).unwrap()), before);
        f.advance(120001);
    }
    assert!(!f.companion("inbox-acks-v1").exists());
    assert_eq!(f.restart().unwrap_err().to_string(), "pending review");
    Ok(())
}

#[test]
fn done_cannot_transfer_to_a_different_wait() -> Result<()> {
    let mut f = Fixture::new();
    f.rows[1]["agent_status"] = json!("done");
    let mut tx = Transaction::default();
    assert!(matches!(f.cycle(&mut tx)?, Recorded(Signal::Result(_))));
    f.advance(120001);
    let path = f.store.join("state.json");
    let mut state = read(&path);
    state["duties"][1]["next"] = json!("new wait");
    save(&path, state.clone());
    assert_eq!(
        f.cycle(&mut tx).unwrap_err().to_string(),
        "worker assignment changed"
    );
    state["duties"][1]["progress"]["revision"] = json!(14);
    state["duties"][1]["progress"]["last"]["revision"] = json!(13);
    save(&path, state);
    assert_eq!(
        f.restart().unwrap_err().to_string(),
        "worker assignment changed"
    );
    assert_eq!(f.count(), 1);
    Ok(())
}

#[test]
fn cached_work_cannot_release_a_new_heartbeat() -> Result<()> {
    let mut f = Fixture::new();
    let mut tx = Transaction::default();
    near_minute(&mut f, &mut tx)?;
    let cached = f.now();
    f.advance(1);
    assert_eq!(f.cycle(&mut tx)?, Recorded(Signal::Idle));
    f.advance(1);
    f.stale = Some(cached);
    f.rows[0]["agent_status"] = json!("working");
    assert_eq!(f.restart().unwrap_err().to_string(), "unverified uptake");
    f.rows[0]["agent_status"] = json!("idle");
    f.stale = None;
    f.advance(60000);
    f.goals();
    assert_eq!(f.restart().unwrap_err().to_string(), "awaiting uptake");
    assert_eq!(f.count(), 1);
    Ok(())
}

#[test]
fn editor_expires_during_confirmation() -> Result<()> {
    for stage in [2, 3] {
        let mut f = Fixture::new();
        f.timer();
        f.stale_editor = f.clock;
        f.advance(3999);
        f.delay_after_editor = Some(stage);
        assert_eq!(
            f.restart().unwrap_err().root_cause().to_string(),
            "stale editor"
        );
        assert_eq!(f.count(), 0);
        f.delay_after_editor = None;
        f.stale_editor = None;
        if stage == 3 {
            assert_eq!(
                f.restart().unwrap_err().to_string(),
                "reconcile uncertain delivery"
            );
        } else {
            assert!(matches!(f.restart()?, Recorded(Signal::Check(_))));
        }
    }
    Ok(())
}
