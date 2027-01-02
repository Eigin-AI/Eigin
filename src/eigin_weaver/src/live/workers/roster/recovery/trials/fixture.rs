//! Drive the same snapshot transitions and recorder as a foreground session.
use super::*;
use crate::watch::pending::{Summary, fixture_summary};
use chrono::Utc;

pub(super) struct Store {
    pub repo: Repository,
    pub dir: File,
    pub _sandbox: tempfile::TempDir,
}

impl Store {
    pub fn read(&self) -> Result<Snapshot> {
        let state = self.repo.load()?.context("Missing baseline")?;
        ensure!(state.recovers_reviews(), "Legacy store");
        self.repo.check_track(&state.track)?;
        Ok(state)
    }

    pub fn event(&self, event: Event) -> Result<()> {
        self.repo
            .update(|s| Ok(((), s.check(Utc::now(), false, &[event]).changed())))
    }

    pub fn dispose(
        &self,
        decision: Disposition,
        receipt: Option<&Receipt>,
        notice: bool,
    ) -> Result<()> {
        self.repo.update(|state| {
            state.dispose_review(decision, Utc::now(), receipt.map(Receipt::token), notice)?;
            Ok(((), true))
        })
    }
}

pub(super) struct Sample {
    pub roster: Roster,
    pub state: Snapshot,
}

impl Sample {
    pub fn levels(&self) -> Result<Poll> {
        Poll::capture(&self.roster, &self.state)
    }

    pub fn commit(&mut self, store: &Store, previous: &[Receipt]) -> Result<()> {
        let poll = self.levels()?;
        Authority::Recorder.commit(&store.repo, &mut self.roster, &poll, previous, &|| true)
    }
}

pub(super) struct Publication {
    pub summary: Summary,
    pub reconcile: bool,
}

#[derive(Default)]
pub(super) struct Owner(pub Recovery);

impl Owner {
    pub fn accept(
        &mut self,
        store: &Store,
        sample: Result<Sample>,
        authority: Authority,
    ) -> Result<Publication> {
        let mut verified = None;
        let state = if let Ok(mut p) = sample {
            match self
                .0
                .accept(&store.repo, &mut p.roster, &p.state, authority, || true)
            {
                Ok(Some(state)) => {
                    verified = Some(p.roster);
                    state
                }
                Ok(None) => store.read()?,
                Err(_) => {
                    self.0.interrupt();
                    store.read()?
                }
            }
        } else {
            self.0.interrupt();
            store.read()?
        };
        Ok(Publication {
            summary: fixture_summary(&store.repo, state, verified.as_ref()),
            reconcile: verified.is_none() || self.0.unresolved(),
        })
    }
}
