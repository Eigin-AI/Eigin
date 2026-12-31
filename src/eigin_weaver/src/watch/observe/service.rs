//! Exclusive native sampling with a private recording journal and shadow handoff.
use super::{approval, check, follow, inputs, ledger};
use crate::{
    Repository,
    watch::{
        clock::Time,
        journal::Journal,
        monitor::Monitor,
        sample::Check,
        storage::{Store, checked},
        work::Wake,
    },
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, thread, time::Duration};

pub(in crate::watch) struct Service {
    pub(in crate::watch) recipient: String,
    marker: Value,
    seal: String,
    shadow: Value,
}

#[derive(PartialEq)]
pub(in crate::watch) struct Fence {
    approval: approval::Approval,
    snapshot: ledger::Snapshot,
    shadow: Value,
}

// A freshly released Python lock plus recent health would falsely pass dispatch_check.
fn retired(dir: &Path) -> Result<()> {
    for name in ["follow-health.json", "heartbeat-604/activity.json"] {
        match dir.join(name).symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            result => {
                result?;
            }
        }
        let (sample, _) = inputs::read(dir, name)?;
        ensure!(
            ledger::now() - ledger::timestamp(&sample["at"])? > 30.,
            "External health still usable"
        );
    }
    Ok(())
}

fn witness(repo: &Repository, dir: &Path) -> Result<(Value, String)> {
    let output = dir.join("recording-606");
    checked(&output, true)?;
    let (marker, raw) = inputs::read(&output, "service.json")?;
    inputs::exact(&marker, "scope mode enrollment follow")?;
    ensure!(
        marker["scope"] == repo.scope() && marker["mode"] == "exclusive-recording",
        "Wrong rehearsal"
    );
    retired(dir)?;
    Ok((marker, inputs::hash(&raw)))
}

impl Service {
    pub(in crate::watch) fn run(repo: &Repository) -> Result<()> {
        let dir = approval::root(repo)?;
        let (marker, seal) = witness(repo, &dir)?;
        let store = Store::acquire(dir.clone())?;
        ensure!(
            (marker.clone(), seal.clone()) == witness(repo, &dir)?,
            "Changed witness"
        );
        let approval = approval::load(repo, &dir)?;
        ensure!(approval.seal == marker["enrollment"], "Changed approval");
        let book = Journal::load(&store, &seal)?;
        let (shadow, _) = store.load::<Value>(follow::STATE)?;
        let service = Self {
            recipient: approval.pin.pin,
            marker,
            seal,
            shadow,
        };
        let mut monitor = Monitor::service(repo, store, book, service);
        eprintln!("Native monitor · recording only · no dispatch coverage");
        loop {
            monitor.cycle()?;
            thread::sleep(Duration::from_secs(2));
        }
    }

    pub(in crate::watch) fn check(
        &mut self,
        repo: &Repository,
        store: &Store,
        book: &Journal,
        advance: bool,
    ) -> Result<Check> {
        store.verify()?;
        let dir = approval::root(repo)?;
        ensure!(witness(repo, &dir)?.1 == self.seal, "Changed enrollment");
        ensure!(
            *book == Journal::load(store, &self.seal)?,
            "Changed journal"
        );
        let observed = Time::now().wall;
        let mut o = check::observe(repo, true)?;
        self.validate(&dir, &o, book)?;
        ensure!(
            self.shadow == store.load::<Value>(follow::STATE)?.0,
            "Changed follow state"
        );
        Self::gates(&mut o);
        self.shadow = follow::project(store, &mut o, advance)?;
        Self::priority(&mut o);
        store.verify()?;
        Ok(Check {
            activity: o.activity,
            work: o.work,
            observed,
            now: Time::now(),
            external: (o.snapshot.latest * 1000.).ceil() as i64,
            fence: Some(Box::new(Fence {
                approval: o.approval,
                snapshot: o.snapshot,
                shadow: self.shadow.clone(),
            })),
        })
    }

    fn validate(&self, dir: &Path, o: &check::Observation, book: &Journal) -> Result<()> {
        retired(dir)?;
        let (_, raw) = inputs::read(dir, "follow-state.json")?;
        ensure!(
            self.marker["follow"] == inputs::hash(&raw)
                && self.marker["enrollment"] == o.approval.seal,
            "Changed legacy state"
        );
        ensure!(
            o.snapshot.roster.generation == book.generation
                && o.snapshot.delivery["roster"] == book.roster,
            "Changed roster"
        );
        ensure!(
            o.approval.follow["anchor"]["pane"] != o.approval.pin.pane,
            "Shared pane"
        );
        follow::validate(&self.shadow, &o.approval.follow)?;
        ensure!(
            self.shadow.get("uncertain").is_none_or(|v| v == false) || o.snapshot.uncertain,
            "Uncertain shadow"
        );
        Ok(())
    }

    fn gates(o: &mut check::Observation) {
        if o.snapshot.uncertain {
            o.work.gate = Some("uncertain");
        } else if o.snapshot.roster.mode != "active" {
            o.work.gate = Some("inactive");
        }
    }

    fn priority(o: &mut check::Observation) {
        let s = &o.snapshot;
        o.work.queue.retain(|w| match w {
            Wake::Inbox { id, .. } => !s.submitted(id, true),
            Wake::Goals(id) => !s.submitted(id, false),
            _ => true,
        });
        if o.work.gate.is_some() {
            return;
        }
        Self::cooldown(o);
    }

    fn cooldown(o: &mut check::Observation) {
        let s = &o.snapshot;
        let sent = s.delivery["sent"].as_f64().unwrap_or(ledger::now());
        let elapsed = ledger::now() - sent;
        let submitted = s.delivery["phase"] == "submitted";
        if elapsed < if submitted { 120. } else { 60. } {
            o.work.gate = Some("cooldown");
        } else if s.draft_pending {
            o.work.queue.retain(|w| matches!(w, Wake::Follow(_)));
            if o.work.queue.is_empty() {
                o.work.gate = Some("draft");
            }
        } else if submitted && o.work.queue.is_empty() {
            o.work.gate = Some("seen");
        }
    }

    pub(in crate::watch) fn invalidate(store: &Store) -> Result<()> {
        let report = json!({
            "at":ledger::now(),"revision":null,"duty":"self-host-585",
            "deadline":null,"status":"suspended","coverage":"unknown"
        });
        store.publish_named(".", follow::HEALTH, &report)
    }
}
