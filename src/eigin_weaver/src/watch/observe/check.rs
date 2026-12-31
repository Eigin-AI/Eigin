//! Validate a single observation without changing the external owner or its state.
use super::super::{
    activity::Activity,
    storage::checked,
    work::{Wake, Work},
};
use super::{approval, health, ledger, runtime, transport};
use crate::Repository;
use anyhow::{Result, ensure};
use std::{os::unix::fs::MetadataExt, path::Path, time::Instant};

fn lock(dir: &Path) -> Result<(u64, u64)> {
    let m = checked(&dir.join("follow.lock"), false)?.metadata()?;
    Ok((m.dev(), m.ino()))
}

pub(in crate::watch) struct Observation {
    pub(in crate::watch) activity: Activity,
    pub(in crate::watch) work: Work,
    pub(super) snapshot: ledger::Snapshot,
    pub(super) approval: approval::Approval,
    health: Option<health::Health>,
}

#[derive(Debug)]
pub(in crate::watch) struct Unverified(pub(in crate::watch) &'static str);

impl std::fmt::Display for Unverified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Unverified {} · defer", self.0)
    }
}

impl std::error::Error for Unverified {}

fn verify<T>(result: Result<T>, stage: &'static str) -> Result<T> {
    result.map_err(|error| {
        let category = error
            .downcast_ref::<Unverified>()
            .map_or(stage, |failure| failure.0);
        Unverified(category).into()
    })
}

pub(in crate::watch) fn within_window(elapsed: std::time::Duration) -> bool {
    elapsed < std::time::Duration::from_secs(4)
}

pub(in crate::watch) fn observe(repo: &Repository, exclusive: bool) -> Result<Observation> {
    let dir = verify(approval::root(repo), "watcher scope")?;
    let dir = dir.as_path();
    let identity = verify(lock(dir), "follow.lock")?;
    verify(runtime::verify(dir), "runtime")?;
    let approval = verify(approval::load(repo, dir), "approval or witness")?;
    let snapshot = verify(ledger::load(dir, &approval), "roster or ledger")?;
    let work = verify(Work::read(repo, approval.after), "track")?;
    ensure!(
        work.revision
            .is_none_or(|rev| rev == approval.floor || exclusive && rev > approval.floor),
        Unverified("follow revision")
    );
    let start = Instant::now();
    let activity = verify(
        transport::sample(&approval, &snapshot.roster),
        "participant or input",
    )?;
    verify(runtime::verify(dir), "runtime")?;
    ensure!(
        verify(approval::root(repo), "scope")? == dir,
        Unverified("scope")
    );
    ensure!(
        approval == verify(approval::load(repo, dir), "approval")?
            && snapshot == verify(ledger::load(dir, &approval), "ledger")?,
        Unverified("changing state")
    );
    ensure!(
        work == verify(Work::read(repo, approval.after), "track")?,
        Unverified("changing work")
    );
    let health = if exclusive {
        None
    } else {
        health::load(dir, repo.scope(), &work).ok()
    };
    ensure!(
        identity == verify(lock(dir), "follow.lock")?,
        Unverified("lock changed")
    );
    ensure!(
        within_window(start.elapsed()),
        Unverified("observation timeout")
    );
    Ok(Observation {
        activity,
        work,
        snapshot,
        approval,
        health,
    })
}

impl Observation {
    pub(in crate::watch) fn gate(&self) -> Option<&'static str> {
        let s = &self.snapshot;
        if s.uncertain {
            return Some("uncertain");
        }
        if s.roster.mode != "active" {
            return Some("roster paused or archived");
        }
        if let Some(gate) = self.work.gate {
            return Some(gate);
        }
        if s.delivery["phase"] == "submitted" {
            return Some("awaiting original uptake");
        }
        match self.activity {
            Activity::Idle(_) => self.priority(),
            _ => Some(self.activity_label()),
        }
    }

    fn priority(&self) -> Option<&'static str> {
        let s = &self.snapshot;
        let now = ledger::now();
        if now - s.latest <= 120. || now - s.delivery["sent"].as_f64().unwrap_or(now) < 60. {
            return Some("cooldown");
        }
        if s.draft_pending {
            return Some("Draft pending");
        }
        for wake in &self.work.queue {
            match wake {
                Wake::Follow(_) => return Some("follow pending"),
                Wake::Inbox { id, .. } if !s.submitted(id, true) => return Some("Inbox pending"),
                Wake::Goals(id) if !s.submitted(id, false) => return Some("Goals pending"),
                _ => (),
            }
        }
        self.health
            .as_ref()
            .map_or(Some("health unverified"), |h| h.gate)
    }

    fn activity_label(&self) -> &'static str {
        match self.activity {
            Activity::Working => "Orchestrator working",
            Activity::Worker => "Worker working",
            Activity::Idle(true) => "focused idle",
            Activity::Idle(false) => "unfocused idle",
            Activity::Editor => "editor or permission deferred",
            Activity::Uncertain => "uncertain",
        }
    }

    fn show(&self) {
        let activity = self.activity_label();
        println!("Original pin and roster verified · {activity}");
        match &self.health {
            Some(h) => println!(
                "External report: follow {} · heartbeat {} ({}s)",
                h.coverage, h.status, h.seconds
            ),
            None => println!("External report: unverified"),
        }
        match self.gate() {
            Some(reason) => println!("Heartbeat deferred: {reason}"),
            None => {
                println!("Eligible idle sample only · no native idle credit")
            }
        }
    }
}

pub(in crate::watch) fn report(repo: &Repository) -> Result<()> {
    println!("Read-only · no takeover · no sends");
    println!("follow.lock: never acquired · holder unverified");
    let result = observe(repo, false)?;
    println!("follow.lock: stable private file");
    result.show();
    Ok(())
}
