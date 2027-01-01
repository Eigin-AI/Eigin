mod failures;
use super::*;
use crate::watch::storage::Lease;
use std::process::{Child, Command, Stdio};

const CHILD: &str = "WEAVER_615_DISPOSABLE_CHILD";
const GOALS: &str = "goals-wake.json";
const INBOX: &str = "inbox-603/inbox-603.json";

fn spawn(f: &Fixture, mode: &str) -> Result<Child> {
    Ok(Command::new(std::env::current_exe()?)
        .current_dir(f.witness.parent().unwrap())
        .stdout(Stdio::null())
        .env_clear()
        .env("TMPDIR", std::env::temp_dir())
        .env(CHILD, mode)
        .args([
            "--exact",
            concat!(module_path!(), "::processes_and_cold_reader")
                .split_once("::")
                .unwrap()
                .1,
            "--nocapture",
        ])
        .spawn()?)
}

fn message_child(mode: String) -> Result<()> {
    let base = std::env::current_dir()?;
    ensure!(
        base.starts_with(std::env::temp_dir().canonicalize()?)
            && base.join("repository/.git").is_dir()
            && base.join("data/Eigin/Weaver").is_dir(),
        "expected disposable fixture"
    );
    let mut f = Fixture::open(base);
    if mode.starts_with("cold") {
        return cold_reader(f, &mode);
    }
    if mode == "reserved" {
        f.change = Some(Box::new(interrupt_reservation));
    }
    let result = record_in_child(&f, &mode);
    if mode == "race"
        && let Err(e) = &result
    {
        ensure!(
            e.to_string() == "cooldown" || e.to_string().contains("follow.lock unavailable"),
            "unexpected race error: {e}"
        );
        std::process::exit(41);
    }
    assert!(matches!(
        result?,
        Recorded(Signal::Goals(_) | Signal::Inbox(_))
    ));
    std::process::exit(40)
}

fn interrupt_reservation(probe: usize) {
    if probe == 3 {
        std::process::exit(42)
    }
}

fn cold_reader(mut f: Fixture, mode: &str) -> Result<()> {
    assert!(!f.witness.join("state.json").exists());
    f.advance(180000);
    let decision = Evidence::read(&f.repo, &f, None);
    if mode == "cold" {
        let (evidence, _) = decision?;
        assert!(evidence.pending && evidence.candidates.is_empty());
    } else {
        assert_eq!(
            decision.err().context("unfenced decision")?.to_string(),
            "reconcile uncertain delivery"
        );
    }
    std::process::exit(40)
}

fn record_in_child(f: &Fixture, mode: &str) -> Result<Outcome> {
    Transaction::default().cycle(
        Rehearsal {
            repo: &f.repo,
            dir: &f.dir(),
            source: f,
        },
        |signal| {
            assert!(Lease::acquire(f.history.clone()).is_err());
            assert!(
                File::open(f.witness.join("state.lock"))?
                    .try_lock()
                    .is_err()
            );
            f.record(signal)?;
            if mode == "recorded" {
                std::process::exit(42)
            }
            Ok(())
        },
    )
}

fn prepare(inbox: bool) -> (Fixture, PathBuf, &'static str, String) {
    let f = Fixture::new();
    let (path, entries, key, old) = if inbox {
        let id = f.answer();
        f.edit(|d| d["attempts"] = json!({"remaining":0}));
        (INBOX, "seen", id, "a".repeat(64))
    } else {
        f.goals();
        (GOALS, "requests", "w1".to_owned(), "previous".to_owned())
    };
    let path = f.history.join(path);
    let mut ledger = read(&path);
    ledger[entries][old] = json!("submitted");
    ledger["sent"] = json!(1);
    save(&path, ledger);
    (f, path, entries, key)
}

fn exercise(inbox: bool, mode: &str) -> Result<Fixture> {
    let (mut f, path, entries, key) = prepare(inbox);
    let mut expected = read(&path);
    let source = if inbox {
        f.companion("inbox-replies-v1")
    } else {
        f.companion("discussion-weaver")
    };
    let paths = [
        source,
        f.store.join("state.json"),
        f.history.join("follow-state.json"),
        f.history.join("heartbeat-604/delivery.json"),
    ];
    let before = paths.each_ref().map(|p| fs::read(p).unwrap());
    let mut child = spawn(&f, mode)?;
    if mode == "race" {
        let mut other = spawn(&f, mode)?;
        let mut exits = [child.wait()?.code(), other.wait()?.code()];
        exits.sort();
        assert_eq!(exits, [Some(40), Some(41)]);
    } else {
        assert_eq!(child.wait()?.code(), Some(42));
    }
    let actual = read(&path);
    f.advance(180000);
    if mode == "race" {
        expected[entries][&key] = json!("submitted");
        assert!(actual["sent"].as_f64().unwrap() > 1.);
        expected["sent"] = actual["sent"].clone();
        assert_eq!(f.restart().unwrap_err().to_string(), "pending review");
    } else {
        expected[entries][&key] = json!("uncertain");
        assert_eq!(
            f.restart().unwrap_err().to_string(),
            "reconcile uncertain delivery"
        );
    }
    let witness = f.witness.join("state.json");
    let saved = read(&witness);
    fs::remove_file(&witness)?;
    let cold = if mode == "race" {
        "cold"
    } else {
        "cold-uncertain"
    };
    assert_eq!(spawn(&f, cold)?.wait()?.code(), Some(40));
    assert_eq!(
        f.restart().unwrap_err().to_string(),
        "missing recording witness"
    );
    save(&witness, saved);
    assert_eq!(actual, expected);
    assert_eq!(f.count(), usize::from(mode != "reserved"));
    assert_eq!(paths.each_ref().map(|p| fs::read(p).unwrap()), before);
    assert!(!f.companion("inbox-acks-v1").exists());
    Ok(f)
}

#[test]
fn processes_and_cold_reader() -> Result<()> {
    if let Ok(mode) = std::env::var(CHILD) {
        return message_child(mode);
    }
    for inbox in [true, false] {
        for mode in ["race", "reserved", "recorded"] {
            exercise(inbox, mode)?;
        }
    }
    Ok(())
}

/// Run `cargo test --offline --locked --bin weaver retain_message_history -- --ignored --nocapture`.
/// Give the independent fallback operator each original root, excluding `witness/`.
/// After cooldown, check Ledger/Lane.candidate and Goals Exchange with simulated input and transport.
/// Expect no duplicate for race and uncertain for reserved/recorded. Both changed cases are post-recording:
/// the two bare reply IDs are submitted; only the current Goals token is submitted, with v1 superseded.
#[test]
#[ignore = "retain generated paths for independent offline readers"]
fn retain_message_history() -> Result<()> {
    for (inbox, lane, changed) in [
        (true, "Inbox", "different reply"),
        (false, "Goals", "superseded request"),
    ] {
        println!("{changed}: {}", changed_message(inbox)?.retain().display());
        for mode in ["race", "reserved", "recorded"] {
            println!(
                "{lane} {mode}: {}",
                exercise(inbox, mode)?.retain().display()
            );
        }
    }
    Ok(())
}

fn next_reply(f: &Fixture) -> String {
    f.edit(|d| {
        d["progress"]["revision"] = json!(14);
        d["progress"]["last"]["revision"] = json!(13);
    });
    let path = f.history.join("follow-state.json");
    let mut follow = read(&path);
    follow["floor"] = json!(14);
    save(&path, follow);
    f.answer()
}

fn next_request(f: &Fixture) -> Result<String> {
    use crate::discussion::{Discussion, Source};
    let track = f.repo.root.join(".weaver/tracks/weaver");
    fs::write(
        track.join("README.md"),
        "---\narchived: false\nmilestones: []\n---\n**Goal:** Focus\n**Success:** Clarity\n**Next:** Review\n**Why:** Risk\n**Then:** Revise\n**Later:** Verify\n",
    )?;
    fs::write(track.join("findings.md"), "**Track finding:** Feedback\n")?;
    let old = Discussion::load(&f.repo)?;
    Discussion::send(
        &f.repo,
        &Source::read(&f.repo.root)?,
        old.latest(),
        "generated update",
    )?;
    let new = Discussion::load(&f.repo)?;
    assert_eq!(new.history.last(), old.latest());
    let current = new.latest().unwrap();
    assert_eq!(current.version, 2);
    Ok(current.request.clone())
}

fn changed_message(inbox: bool) -> Result<Fixture> {
    let (mut f, path, entries, old) = prepare(inbox);
    if inbox {
        assert_eq!(f.restart()?, Recorded(Signal::Inbox(format!("{old}@13"))));
        f.advance(180000);
    }
    let key = if inbox {
        next_reply(&f)
    } else {
        next_request(&f)?
    };
    assert_ne!(key, old);
    let signal = if inbox {
        Signal::Inbox(format!("{key}@14"))
    } else {
        Signal::Goals(crate::watch::storage::digest(key.as_bytes()))
    };
    assert_eq!(f.restart()?, Recorded(signal));
    let ledger = read(&path);
    assert_eq!(ledger[entries][&key], "submitted");
    if inbox {
        assert_eq!(ledger[entries][&old], "submitted");
    } else {
        assert!(ledger[entries].get(&old).is_none());
    }
    f.advance(180000);
    assert_eq!(f.restart().unwrap_err().to_string(), "pending review");
    Ok(f)
}

#[test]
fn new_reply_and_superseded_request() -> Result<()> {
    for inbox in [true, false] {
        changed_message(inbox)?;
    }
    Ok(())
}

#[test]
fn shared_cooldown_without_private_witness() -> Result<()> {
    for inbox in [true, false] {
        let (mut f, path, _, _) = prepare(inbox);
        f.advance(30000);
        f.restart()?;
        let witness = f.witness.join("state.json");
        let recorded = read(&witness)["attempts"][0]["submitted"].as_i64().unwrap();
        assert_eq!(recorded, f.now().wall);
        assert_eq!(read(&path)["sent"].as_f64(), Some(recorded as f64 / 1000.));
        fs::remove_file(witness)?;
        f.advance(120000);
        let error = Evidence::read(&f.repo, &f, None)
            .err()
            .context("missing cooldown")?;
        assert_eq!(error.to_string(), "cooldown");
        f.advance(1);
        let (evidence, _) = Evidence::read(&f.repo, &f, None)?;
        assert!(evidence.pending && evidence.candidates.is_empty());
    }
    Ok(())
}
