use super::*;

#[test]
fn reservation_cannot_exempt_late_drift() -> Result<()> {
    for inbox in [true, false] {
        for what in [
            "lock",
            "witness",
            "other lane",
            "same lane",
            "draft",
            "source",
            "replacement",
        ] {
            late_drift(inbox, what)?;
        }
    }
    Ok(())
}

fn late_drift(inbox: bool, what: &'static str) -> Result<()> {
    let (mut f, path, entries, key) = prepare(inbox);
    let target = match what {
        "lock" => f.history.join("follow.lock"),
        "witness" => f.witness.join("state.json"),
        "other lane" => f.history.join(if inbox { GOALS } else { INBOX }),
        "draft" => f.history.join("draft-state.json"),
        "source" if inbox => f.store.join("state.json"),
        "source" => f.companion("discussion-weaver"),
        _ => path.clone(),
    };
    f.change = Some(Box::new(move |n| {
        if n != 3 {
            return;
        }
        let mut value = read(&target);
        match what {
            "lock" | "witness" | "replacement" => fs::remove_file(&target).unwrap(),
            "draft" => value["unseen"] = json!(true),
            "source" if inbox => value["duties"][0]["next"] = json!("changed"),
            "source" => value["thread"]["current"]["feedback"] = json!("changed"),
            _ => value["sent"] = json!(2),
        }
        save(&target, value);
    }));
    assert!(f.restart().is_err(), "{what}");
    assert_eq!(read(&path)[entries][&key], "uncertain");
    assert!(f.restart().is_err());
    assert_eq!(f.count(), 0);
    Ok(())
}

#[test]
fn lost_recording_result_keeps_both_fences() -> Result<()> {
    for inbox in [true, false] {
        let (f, path, entries, key) = prepare(inbox);
        let result = Transaction::default().cycle(
            Rehearsal {
                repo: &f.repo,
                dir: &f.dir(),
                source: &f,
            },
            |s| {
                assert_eq!(read(&path)[entries][&key], "uncertain");
                f.record(s)?;
                anyhow::bail!("unknown result")
            },
        );
        assert!(result.is_err());
        assert_eq!(read(&path)[entries][&key], "uncertain");
        assert!(read(&f.witness.join("state.json"))["attempts"][0]["submitted"].is_null());
        assert!(f.restart().is_err());
        assert_eq!(f.count(), 1);
    }
    Ok(())
}

#[test]
fn missing_or_ambiguous_evidence_is_never_repaired() -> Result<()> {
    for inbox in [true, false] {
        for case in [
            "missing",
            "malformed",
            "duplicate",
            "lost submission",
            "locked",
        ] {
            let (mut f, path, _, _) = prepare(inbox);
            let mut lease = None;
            let mut count = 0;
            match case {
                "missing" => fs::remove_file(&path)?,
                "malformed" => {
                    save(&path, json!({}));
                }
                "duplicate" => {
                    let raw = fs::read_to_string(&path)?;
                    fs::write(&path, raw.replacen('{', "{\"sent\":1,", 1))?;
                }
                "lost submission" => {
                    let old = read(&path);
                    f.restart()?;
                    count = 1;
                    f.advance(180000);
                    save(&path, old);
                }
                _ => lease = Some(Lease::acquire(f.history.clone())?),
            }
            let before = fs::read(&path).ok();
            let reason = f.restart().unwrap_err().to_string();
            if case == "lost submission" {
                assert_eq!(reason, "missing message submission");
            }
            assert_eq!(f.count(), count);
            assert_eq!(fs::read(&path).ok(), before);
            drop(lease);
        }
    }
    Ok(())
}

#[test]
fn recording_cannot_confirm_over_a_late_change() -> Result<()> {
    for inbox in [true, false] {
        let (f, path, entries, key) = prepare(inbox);
        let result = Transaction::default().cycle(
            Rehearsal {
                repo: &f.repo,
                dir: &f.dir(),
                source: &f,
            },
            |s| {
                f.record(s)?;
                let mut ledger = read(&path);
                ledger["sent"] = json!(2);
                save(&path, ledger);
                Ok(())
            },
        );
        assert!(result.is_err());
        let ledger = read(&path);
        assert_eq!(ledger["sent"], 2);
        assert_eq!(ledger[entries][&key], "uncertain");
        assert!(f.restart().is_err());
        assert_eq!(f.count(), 1);
    }
    Ok(())
}

#[test]
fn editor_expires_while_pinned_files_are_checked() -> Result<()> {
    let (mut f, path, entries, key) = prepare(true);
    f.stale_editor = f.clock;
    f.advance(3999);
    let delayed = f.delayed.clone();
    f.change = Some(Box::new(move |probe| {
        if probe == 3 {
            let clock = delayed.clone();
            AFTER_CHECK.set(Some(Box::new(move || clock.set(true))));
        }
    }));
    assert_eq!(
        f.restart().unwrap_err().root_cause().to_string(),
        "stale editor"
    );
    assert_eq!(read(&path)[entries][&key], "uncertain");
    assert_eq!(f.count(), 0);
    Ok(())
}
