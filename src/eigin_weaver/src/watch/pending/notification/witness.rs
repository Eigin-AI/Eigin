//! Isolated recording evidence. A missing witness never means a new allowance.
use super::{
    Evidence, Locks, Signal,
    heartbeat::{self, seconds},
};
use crate::{
    private,
    watch::{observe::history::History, storage::digest},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Witness {
    enrollment: String,
    workers: [u8; 32],
    attempts: Vec<Attempt>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Attempt {
    signal: Signal,
    reserved: i64,
    submitted: Option<i64>,
    working: Option<i64>,
}

// While unresolved, the worker digest also pins the original assignment.
fn idle_binding(workers: [u8; 32], history: &History) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let record = history.heartbeat();
    let bytes = serde_json::to_vec(&(workers, &record["generation"], &record["roster"]))?;
    Ok(Sha256::digest(bytes).into())
}

impl Witness {
    pub(super) fn load(dir: &File) -> Result<Self> {
        let file = private::open_snapshot(dir)?.context("missing recording witness")?;
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "oversize witness");
        Ok(serde_json::from_slice(&bytes)?)
    }

    #[cfg(test)]
    pub fn expected_idle_workers(&self, history: &History) -> Result<[u8; 32]> {
        idle_binding(self.workers, history)
    }

    pub fn verify(&self, dir: &File) -> Result<()> {
        ensure!(*self == Self::load(dir)?, "recording witness changed");
        Ok(())
    }

    pub fn read(dir: &File, history: &History, workers: [u8; 32]) -> Result<Self> {
        let book = Self::load(dir)?;
        ensure!(
            book.enrollment == history.enrollment() && book.attempts.len() <= 128,
            "wrong witness"
        );
        let expected = if history.heartbeat()["phase"] == "submitted" {
            idle_binding(workers, history)?
        } else {
            workers
        };
        ensure!(book.workers == expected, "worker assignment changed");
        let mut last = 0;
        let mut unresolved = false;
        for a in &book.attempts {
            ensure!(
                !unresolved && (a.signal == Signal::Idle || a.working.is_none()),
                "overlapping attempt"
            );
            unresolved = a.signal == Signal::Idle && a.working.is_none();
            ensure!(a.reserved >= last, "invalid reservation");
            let sent = a.submitted.context("reconcile uncertain delivery")?;
            ensure!(
                sent >= a.reserved && a.working.is_none_or(|t| t > sent),
                "invalid confirmation"
            );
            last = a.working.unwrap_or(sent);
        }
        Ok(book)
    }

    pub fn check_idle(&self, history: &History) -> Result<()> {
        let record = history.heartbeat();
        let Some(a) = self
            .attempts
            .iter()
            .rev()
            .find(|a| a.signal == Signal::Idle)
        else {
            ensure!(
                record.get("lastWake").is_none() && record["sent"].as_f64() == Some(0.),
                "missing idle witness"
            );
            return Ok(());
        };
        heartbeat::validate(history)?;
        let wake = &record["lastWake"];
        ensure!(
            wake["reservedAt"].as_f64() == Some(a.reserved as f64 / 1000.)
                && wake["submittedAt"].as_f64() == a.submitted.map(|t| t as f64 / 1000.)
                && wake["workingAt"].as_f64() == a.working.map(|t| t as f64 / 1000.),
            "idle witness mismatch"
        );
        Ok(())
    }

    /// A confirmed private attempt cannot repair a lost fallback entry.
    pub fn check_messages(&self, history: &History) -> Result<()> {
        let mut goals = None;
        for attempt in &self.attempts {
            let known = match &attempt.signal {
                Signal::Inbox(reference) => {
                    reference.split_once('@').is_some_and(|(id, revision)| {
                        revision.parse::<u64>().is_ok_and(|r| r > history.after)
                            && history.submitted(id, true)
                    })
                }
                Signal::Goals(reference) => {
                    let requests = history.messages(false)["requests"]
                        .as_object()
                        .context("missing requests")?;
                    let submitted = goals.get_or_insert_with(|| {
                        requests
                            .iter()
                            .filter(|(_, status)| *status == "submitted")
                            .map(|(key, _)| digest(key.as_bytes()))
                            .collect::<std::collections::HashSet<_>>()
                    });
                    submitted.contains(reference)
                }
                _ => continue,
            };
            ensure!(known, "missing message submission");
        }
        Ok(())
    }

    fn save(&self, locks: &mut Locks) -> Result<()> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= 65536, "recording full");
        locks.save_witness(&bytes)
    }

    pub fn contains(&self, signal: &Signal) -> bool {
        self.attempts.iter().any(|a| &a.signal == signal)
    }

    pub fn uptake(&mut self, locks: &mut Locks, evidence: &Evidence, observed: i64) -> Result<()> {
        let Some(a) = self.attempts.last_mut() else {
            return Ok(());
        };
        if a.signal != Signal::Idle || a.working.is_some() {
            return Ok(());
        }
        ensure!(
            a.submitted.is_some_and(|t| observed > t),
            "unverified uptake"
        );
        let history = evidence.inputs.history.as_ref().expect("verified history");
        let mut record = history.heartbeat().clone();
        ensure!(record["phase"] == "submitted", "missing submission");
        record["phase"] = "armed".into();
        record["lastWake"]["workingAt"] = seconds(observed);
        // A crash between writes must leave the fallback sender fenced.
        a.working = Some(observed);
        self.workers = evidence.workers;
        self.save(locks)?;
        locks.heartbeat(&record)
    }

    pub fn gate(&self, now: i64) -> Result<()> {
        let Some(a) = self.attempts.last() else {
            return Ok(());
        };
        let elapsed = now.saturating_sub(a.submitted.context("reconcile uncertain delivery")?);
        if a.signal == Signal::Idle {
            ensure!(a.working.is_some_and(|t| t <= now), "awaiting uptake");
            ensure!(elapsed >= 60000, "cooldown");
        } else {
            ensure!(elapsed > 120000, "cooldown");
        }
        Ok(())
    }

    pub fn prepare(&mut self, evidence: &Evidence, signal: &Signal, now: i64) -> Result<Vec<u8>> {
        ensure!(self.attempts.len() < 128, "recording full");
        if *signal == Signal::Idle {
            let history = evidence.inputs.history.as_ref().expect("verified history");
            self.workers = idle_binding(evidence.workers, history)?;
        }
        self.attempts.push(Attempt {
            signal: signal.clone(),
            reserved: now,
            submitted: None,
            working: None,
        });
        let bytes = serde_json::to_vec(self)?;
        // Both null timestamps may grow to signed millisecond values.
        ensure!(bytes.len() + 32 <= 65536, "recording full");
        Ok(bytes)
    }

    pub fn confirm(&mut self, locks: &mut Locks, now: i64) -> Result<()> {
        let a = self.attempts.last_mut().context("missing reservation")?;
        ensure!(now >= a.reserved, "clock changed");
        a.submitted = Some(now);
        self.save(locks)
    }
}
