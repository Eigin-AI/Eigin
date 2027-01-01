//! Supervise disposable recording processes. No runtime entry point or durable grants.
mod process;
use super::super::delivery::Submission;
use super::*;
use crate::watch::{observe::history::History, pending::Report};
use process::{Sender, held, identity};

struct Supervisor {
    f: Fixture,
    inputs: Inputs,
    lock: (u64, u64),
    witness: (u64, u64),
    active: Option<Sender>,
    confirmed: Vec<Value>,
    offset: u64,
    admitted: Vec<i64>,
    draining: bool,
    token: u8,
}

impl Supervisor {
    fn new() -> Result<Self> {
        let f = Fixture::new();
        f.timer();
        f.goals();
        Self::with_fixture(f)
    }

    fn with_fixture(mut f: Fixture) -> Result<Self> {
        let path = f.history.join("follow.lock");
        save(&path, json!(null));
        // Keep all simulated timestamps in the past for the strict legacy readers.
        f.clock.as_mut().unwrap().wall -= 3600000;
        let inputs = Reading::read(&f.repo).inputs;
        ensure!(inputs.history.is_ok(), "invalid fixture");
        let s = Self {
            inputs,
            lock: identity(&path, false)?,
            witness: identity(&f.witness, true)?,
            active: None,
            confirmed: Vec::new(),
            offset: 0,
            admitted: Vec::new(),
            draining: false,
            token: 0,
            f,
        };
        s.refresh(0)?;
        Ok(s)
    }

    fn wall(&self, offset: u64) -> i64 {
        self.f.now().wall + offset as i64
    }

    fn refresh(&self, offset: u64) -> Result<()> {
        let f = &self.f;
        let at = self.wall(offset) as f64 / 1000.;
        let work = Work::read(&f.repo, 12)?;
        let (coverage, status) = if work.ops_timer {
            ("ops", "deadline only")
        } else {
            ("human", "event not opted in")
        };
        save(
            &f.history.join("follow-health.json"),
            json!({
                "at":at, "inboxAt":at, "duty":"self-host-585", "revision":"13",
                "deadline":work.deadline, "coverage":coverage, "status":status,
                "heartbeat":"idle", "inbox":"observing"
            }),
        );
        save(
            &f.history.join("heartbeat-604/activity.json"),
            json!({
                "at":at, "scope":f.repo.scope(), "status":"idle", "seconds":0
            }),
        );
        Ok(())
    }

    fn child(&self) -> &Sender {
        self.active.as_ref().unwrap()
    }

    fn pending(&self) -> Result<Signal> {
        let history = self.inputs.history.as_ref().unwrap();
        self.child()
            .pending(&self.f, self.wall(self.offset), history)
    }

    // Reconstruct the expected episode from this child's admitted fixture probes.
    fn candidate(&self, signal: &Signal) -> Result<Candidate> {
        if *signal != Signal::Idle {
            return Ok(Candidate::Priority(signal.clone()));
        }
        let from = *self.admitted.first().context("missing idle start")?;
        let through = self.wall(self.offset);
        ensure!(
            self.admitted.last() == Some(&through)
                && self
                    .admitted
                    .windows(2)
                    .all(|pair| pair[1] - pair[0] == 5000),
            "interrupted idle samples"
        );
        Ok(Candidate::Idle(Proof {
            focused: self.f.rows[0]["focused"]
                .as_bool()
                .context("missing focus")?,
            from,
            through,
            elapsed_ms: (through - from).try_into()?,
            samples: self.admitted.len() as u64,
        }))
    }

    fn verify(&self, pending: Option<&Signal>) -> Result<Option<Submission>> {
        ensure!(!self.draining, "admission closed");
        let history = self.inputs.history.as_ref().unwrap();
        let work = Work::read(&self.f.repo, history.after)?;
        ensure!(
            matches!(
                history
                    .coverage(&self.f.repo, &work, self.wall(self.offset) as f64 / 1000.)
                    .report,
                Report::Reported(_)
            ),
            "coverage lost"
        );
        let mut current = Reading::read(&self.f.repo);
        let reservation = match pending {
            Some(signal) => {
                ensure!(self.pending()? == *signal, "reservation changed");
                Reservation::expected(
                    history,
                    &work,
                    &self.candidate(signal)?,
                    self.wall(self.offset),
                )?
            }
            None => None,
        };
        if let Some(r) = &reservation {
            r.verify(&mut current)?;
        }
        ensure!(
            self.inputs == current.inputs,
            "scope, assignment or history changed"
        );
        ensure!(
            self.witness == identity(&self.f.witness, true)?,
            "witness changed"
        );
        ensure!(
            self.lock == identity(&self.f.history.join("follow.lock"), false)?,
            "lock changed"
        );
        ensure!(held(&self.f)?, "no sender");
        self.child().fresh()?;
        Ok(reservation.map(|r| r.submitted(self.wall(self.offset)).snapshot()))
    }

    fn admit(&mut self, stage: u8) -> Result<()> {
        self.child().expect(stage)?;
        self.authorize(stage, None)
    }

    fn authorize(&mut self, stage: u8, pending: Option<&Signal>) -> Result<()> {
        ensure!(
            (stage == b'S') == pending.is_some(),
            "wrong reservation stage"
        );
        self.verify(pending)?;
        self.token += 1;
        self.child().prove(self.token)?;
        self.verify(pending)?;
        if stage == b'R' {
            self.child().verify_initial(&self.f)?;
            ensure!(
                self.attempts()? == self.confirmed,
                "recording history changed"
            );
        }
        self.child().allow()?;
        if stage == b'E' {
            self.admitted.push(self.wall(self.offset));
        }
        Ok(())
    }

    fn start(&mut self, role: Role, offset: u64) -> Result<()> {
        ensure!(
            self.active.is_none() && !self.draining,
            "previous owner unresolved"
        );
        ensure!(
            self.attempts()? == self.confirmed,
            "recording history changed"
        );
        ensure!(offset >= self.offset, "clock rollback");
        self.admitted.clear();
        self.offset = offset;
        self.active = Some(Sender::spawn(&self.f, role, self.wall(offset))?);
        self.admit(b'E')
    }

    fn accept(&mut self) -> Result<Signal> {
        self.child().expect(b'S')?;
        self.submit()
    }

    fn submit(&mut self) -> Result<Signal> {
        let signal = self.pending()?;
        self.authorize(b'S', Some(&signal))?;
        ensure!(self.child().signal()? == signal, "signal changed");
        let expected = self.verify(Some(&signal))?;
        let at = self.wall(self.offset);
        self.f.record(&signal)?;
        let history = self.inputs.history.as_mut().unwrap();
        match expected {
            Some(Submission::Message(inbox, value)) => history.expect_submission(inbox, value)?,
            Some(Submission::Heartbeat(value)) => history.expect_heartbeat(value),
            None => (),
        }
        self.confirmed
            .push(json!({"signal":signal,"reserved":at,"submitted":at,"working":null}));
        Ok(signal)
    }

    fn attempts(&self) -> Result<Vec<Value>> {
        let dir = File::open(&self.f.witness)?;
        let book = Witness::load(&dir)?;
        Ok(serde_json::from_value(
            serde_json::to_value(book)?["attempts"].take(),
        )?)
    }

    fn stop(&mut self) -> Result<()> {
        self.draining = true;
        self.active.take().unwrap().finish()?;
        ensure!(!held(&self.f)?, "sender still active");
        Ok(())
    }

    fn drain(&mut self) -> Result<()> {
        self.draining = true;
        ensure!(self.verify(None).is_err(), "drain admitted work");
        self.child().allow()?;
        self.child().expect(b'D')?;
        self.stop()?;
        self.reconcile()
    }

    fn reconcile(&mut self) -> Result<()> {
        ensure!(self.active.is_none() && !held(&self.f)?, "wait for release");
        let history = self.inputs.history.as_ref().unwrap();
        let mut roster = Roster::load(&self.f.repo)?;
        roster.bind(&self.f.repo.load()?.unwrap())?;
        let book = Witness::read(
            &File::open(&self.f.witness)?,
            history,
            roster.result_binding()?,
        )?;
        book.check_idle(history)?;
        ensure!(
            self.inputs == Reading::read(&self.f.repo).inputs,
            "history changed"
        );
        ensure!(
            self.attempts()? == self.confirmed && self.confirmed.len() == self.f.count(),
            "incomplete handoff"
        );
        self.draining = false;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
enum Role {
    Fallback,
    Native,
}

mod scenarios;
