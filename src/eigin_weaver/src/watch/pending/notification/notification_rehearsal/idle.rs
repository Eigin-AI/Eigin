mod failures;
use super::*;
use crate::watch::storage::Lease;
use std::process::Command;

const CHILD: &str = "WEAVER_616_DISPOSABLE_CHILD";
const FILE: &str = "heartbeat-604/delivery.json";
const LANES: [(&str, &str); 4] = [
    ("follow-state.json", "followAt"),
    ("draft-state.json", "draftAt"),
    ("goals-wake.json", "goalsAt"),
    ("inbox-603/inbox-603.json", "inboxAt"),
];

fn child(f: &Fixture, stage: &str) -> Result<()> {
    let status = Command::new(std::env::current_exe()?)
        .current_dir(f.witness.parent().unwrap())
        .env_clear()
        .env("TMPDIR", std::env::temp_dir())
        .env(CHILD, stage)
        .args([
            "--exact",
            concat!(module_path!(), "::cold_boundaries")
                .split_once("::")
                .unwrap()
                .1,
            "--nocapture",
        ])
        .status()?;
    assert_eq!(status.code(), Some(42), "{stage}");
    Ok(())
}

fn run_child(stage: &str) -> Result<()> {
    let base = std::env::current_dir()?;
    ensure!(
        base.starts_with(std::env::temp_dir().canonicalize()?)
            && base.join("repository/.git").is_dir()
            && base.join("witness/state.json").is_file(),
        "expected disposable fixture"
    );
    let mut f = Fixture::open(base);
    match stage {
        "uncertain" | "submitted" | "armed" => {
            f.advance(240000);
            let result = f.restart();
            match stage {
                "uncertain" => assert_eq!(
                    result.unwrap_err().to_string(),
                    "reconcile uncertain delivery"
                ),
                "submitted" => assert_eq!(result.unwrap_err().to_string(), "awaiting uptake"),
                _ => assert_eq!(result?, ObservingIdle),
            }
        }
        "working" => {
            f.advance(61000);
            f.rows[0]["agent_status"] = json!("working");
            assert_eq!(f.restart()?, OpsWorking);
            f.rows[0]["agent_status"] = json!("idle");
            assert_eq!(f.restart().unwrap_err().to_string(), "cooldown");
        }
        _ => interrupt(&mut f, stage)?,
    }
    std::process::exit(42)
}

fn interrupt(f: &mut Fixture, stage: &str) -> Result<()> {
    let mut tx = Transaction::default();
    near_minute(f, &mut tx)?;
    f.advance(1);
    let mut recorded = false;
    let result = tx.cycle(
        Rehearsal {
            repo: &f.repo,
            dir: &f.dir(),
            source: f,
        },
        |signal| {
            assert_eq!(*signal, Signal::Idle);
            assert!(Lease::acquire(f.history.clone()).is_err());
            assert!(
                File::open(f.witness.join("state.lock"))?
                    .try_lock()
                    .is_err()
            );
            assert_eq!(read(&f.history.join(FILE))["phase"], "uncertain");
            if stage == "before" {
                std::process::exit(42);
            }
            f.record(signal)?;
            if stage == "after" {
                std::process::exit(42);
            }
            f.delayed.set(true);
            recorded = true;
            Ok(())
        },
    )?;
    assert!(recorded);
    assert_eq!(result, Recorded(Signal::Idle));
    Ok(())
}

fn boundary(stage: &str) -> Result<Fixture> {
    let f = Fixture::new();
    for (i, (path, _)) in LANES.iter().enumerate() {
        let file = f.history.join(path);
        let mut lane = read(&file);
        lane["sent"] = json!(i as f64 + 1.125);
        save(&file, lane);
    }
    let path = f.history.join(FILE);
    let original = read(&path);
    child(&f, stage)?;
    let phase = match stage {
        "before" | "after" => "uncertain",
        "confirmed" => "submitted",
        _ => {
            child(&f, "working")?;
            "armed"
        }
    };
    let record = read(&path);
    let wake = &record["lastWake"];
    assert_eq!(record["phase"], phase);
    assert_eq!(record["seal"], original["seal"]);
    for key in ["generation", "roster"] {
        assert_eq!(wake[key], original[key]);
    }
    for (path, key) in LANES {
        assert_eq!(wake[key], read(&f.history.join(path))["sent"]);
    }
    assert_eq!(wake["focused"], true);
    assert_eq!(wake["samples"], 14);
    assert_eq!(wake["idleSeconds"], 60.);
    assert_eq!(wake["idleThrough"], wake["reservedAt"]);
    assert_eq!(wake["submittedAt"].is_null(), phase == "uncertain");
    assert_eq!(wake["workingAt"].is_number(), phase == "armed");
    if phase != "uncertain" {
        assert!(wake["submittedAt"].as_f64() > wake["reservedAt"].as_f64());
    }
    assert_eq!(
        record["sent"],
        wake[if phase == "uncertain" {
            "reservedAt"
        } else {
            "submittedAt"
        }]
    );
    let private = f.witness.join("state.json");
    let book = read(&private);
    let attempt = &book["attempts"][0];
    for (key, field) in [
        ("reserved", "reservedAt"),
        ("submitted", "submittedAt"),
        ("working", "workingAt"),
    ] {
        assert_eq!(
            attempt[key]
                .as_i64()
                .map(heartbeat::seconds)
                .unwrap_or_default(),
            wake[field]
        );
    }
    child(&f, phase)?;
    assert_eq!(read(&path), record);
    assert_eq!(read(&private), book);
    assert_eq!(f.count(), usize::from(stage != "before"));
    Ok(f)
}

const STAGES: [&str; 4] = ["before", "after", "confirmed", "uptake"];

#[test]
fn cold_boundaries() -> Result<()> {
    if let Ok(stage) = std::env::var(CHILD) {
        return run_child(&stage);
    }
    for stage in STAGES {
        boundary(stage)?;
    }
    Ok(())
}

#[test]
#[ignore = "retain disposable histories for independent fallback checks"]
fn retain_idle_history() -> Result<()> {
    for stage in STAGES {
        println!("{stage}: {}", boundary(stage)?.retain().display());
    }
    Ok(())
}
