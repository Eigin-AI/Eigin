//! Persist the no-retry fence before crossing the sole recording boundary.
use super::{
    clock::Proof,
    storage::Store,
    work::{Wake, Work},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Armed,
    Uncertain,
    Recorded,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    pub seal: String,
    pub generation: u64,
    pub roster: String,
    phase: Phase,
    pub attempts: Vec<Attempt>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attempt {
    pub wake: Wake,
    pub recipient: String,
    pub generation: u64,
    pub roster: String,
    pub proof: Proof,
    pub reserved_ms: i64,
    recorded_ms: Option<i64>,
    working_ms: Option<i64>,
}

impl Journal {
    pub fn load(store: &Store, seal: &str) -> Result<Self> {
        let (book, _) = store.load::<Self>("state.json")?;
        ensure!(
            book.seal == seal && book.generation > 0 && book.attempts.len() <= 128,
            "Invalid journal"
        );
        book.validate()?;
        Ok(book)
    }

    fn validate(&self) -> Result<()> {
        let mut expected = Phase::Armed;
        let mut last = 0;
        for a in &self.attempts {
            ensure!(
                expected != Phase::Uncertain && a.reserved_ms >= last,
                "Invalid sequence"
            );
            ensure!(
                a.generation <= self.generation && a.proof.through <= a.reserved_ms,
                "Invalid evidence"
            );
            let Some(sent) = a.recorded_ms else {
                expected = Phase::Uncertain;
                continue;
            };
            ensure!(
                sent >= a.reserved_ms && a.working_ms.is_none_or(|t| t >= sent),
                "Invalid record"
            );
            last = a.working_ms.unwrap_or(sent);
            expected = if a.working_ms.is_some() {
                Phase::Armed
            } else {
                Phase::Recorded
            };
        }
        ensure!(self.phase == expected, "Phase mismatch");
        Ok(())
    }

    pub fn save(&self, store: &Store) -> Result<()> {
        self.validate()?;
        store.publish(".", self)
    }

    pub fn failure_status(&self) -> &'static str {
        if self.uncertain() {
            "uncertain"
        } else {
            "unknown"
        }
    }

    pub fn uncertain(&self) -> bool {
        self.phase == Phase::Uncertain
    }

    pub fn uptake(&mut self, store: &Store, now: i64) -> Result<()> {
        if self.phase == Phase::Recorded {
            self.attempts.last_mut().unwrap().working_ms = Some(now);
            self.phase = Phase::Armed;
            self.save(store)?;
        }
        Ok(())
    }

    pub fn next(&self, work: &Work) -> Option<Wake> {
        work.queue
            .iter()
            .find(|w| !self.attempts.iter().any(|a| &a.wake == *w))
            .cloned()
    }

    fn awaiting_uptake(&self) -> bool {
        self.attempts
            .iter()
            .rev()
            .take_while(|a| a.working_ms.is_none())
            .any(|a| a.wake == Wake::Heartbeat)
    }

    pub fn gate(&self, wake: &Wake, now: i64, external: i64) -> Option<&'static str> {
        if self.uncertain() {
            return Some("uncertain");
        }
        if now - external <= 120_000 {
            return Some("cooldown");
        }
        let last = self.attempts.last()?;
        if *wake == Wake::Heartbeat && self.awaiting_uptake() {
            return Some("sent");
        }
        let delay = if last.wake == Wake::Heartbeat && self.phase == Phase::Armed {
            60_000
        } else {
            120_001
        };
        (now.saturating_sub(last.recorded_ms?) < delay).then_some("cooldown")
    }

    pub fn reserve(&mut self, store: &Store, attempt: Attempt) -> Result<()> {
        ensure!(
            !self.uncertain() && self.attempts.len() < 128,
            "Recording unavailable"
        );
        self.phase = Phase::Uncertain;
        self.attempts.push(attempt);
        self.save(store)
    }

    pub fn record(&mut self, store: &Store) -> Result<()> {
        ensure!(self.uncertain(), "Missing submission fence");
        let last = self.attempts.last_mut().unwrap();
        store.publish("outbox", &super::recording::Reference::from(&*last))?;
        last.recorded_ms = Some(chrono::Utc::now().timestamp_millis());
        self.phase = Phase::Recorded;
        if let Err(error) = self.save(store) {
            // The final rename may have committed; never attempt another send in this process.
            self.phase = Phase::Uncertain;
            return Err(error);
        }
        Ok(())
    }
}

impl Attempt {
    pub fn new(book: &Journal, recipient: String, wake: Wake, proof: Proof) -> Self {
        Self {
            wake,
            recipient,
            generation: book.generation,
            roster: book.roster.clone(),
            proof,
            reserved_ms: chrono::Utc::now().timestamp_millis(),
            recorded_ms: None,
            working_ms: None,
        }
    }
}
