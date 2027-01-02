//! The sampler supplies levels only. The elected owner alone can commit a transition.
use super::*;
use eigin_weaver::ReviewReceipt as Receipt;

#[cfg(test)]
mod trials;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Level {
    Working,
    Done,
    Other,
}

impl Level {
    pub(super) fn from_row(row: &Value) -> Self {
        match row["agent_status"].as_str() {
            Some("working") => Self::Working,
            Some("done") => Self::Done,
            _ => Self::Other,
        }
    }
}

impl Roster {
    pub(crate) fn recovers_reviews(&self) -> bool {
        self.levels.is_some()
    }

    pub(super) fn reported_done(&self) -> bool {
        self.levels
            .as_ref()
            .is_some_and(|levels| levels.values().any(|v| *v == Level::Done))
    }

    /// Require current verification before sharing a stored observation.
    pub(crate) fn begin_poll(&mut self) {
        if let Some(levels) = &mut self.levels {
            levels.clear();
            self.review.retain(|_, r| *r == Review::Notice);
        }
    }

    fn receipt(&self, state: &Snapshot, id: &str) -> Result<Receipt> {
        let (pin, path) = self.worker(id).context("Missing worker")?;
        let kind = matches!(pin.session_kind, super::super::SessionKind::Path);
        let bytes = serde_json::to_vec(&(path, &pin.pane, &pin.terminal, kind, &pin.session))?;
        state.candidate(id, Sha256::digest(bytes).into())
    }

    fn verify(&mut self, repo: &Repository, state: &Snapshot) -> Result<()> {
        ensure!(self.unchanged(repo), "Pins changed");
        self.bind(state)
    }
}

#[derive(Default)]
struct Poll {
    working: Vec<Receipt>,
    done: Vec<Receipt>,
}

impl Poll {
    fn capture(roster: &Roster, state: &Snapshot) -> Result<Self> {
        let levels = roster.levels.as_ref().context("Review recovery disabled")?;
        ensure!(
            levels.len() == roster.tasks.len(),
            "Incomplete participant sample"
        );
        let mut poll = Self::default();
        for (id, level) in levels {
            if !state
                .duties
                .iter()
                .any(|d| d.id == *id && matches!(d.state, State::Waiting(_)))
            {
                continue;
            }
            match level {
                Level::Working => poll.working.push(roster.receipt(state, id)?),
                Level::Done => poll.done.push(roster.receipt(state, id)?),
                Level::Other => (),
            }
        }
        Ok(poll)
    }
}

#[derive(Default)]
pub(crate) struct Recovery {
    working: Vec<Receipt>,
    gap: bool,
    conflict: bool,
    expected: Vec<(WaitKey, Receipt)>,
    unconfirmed: Vec<(WaitKey, Receipt)>,
}

#[derive(Clone, Copy)]
pub(crate) enum Authority {
    ReadOnly,
    Recorder,
}

impl Authority {
    fn commit(
        self,
        repo: &Repository,
        roster: &mut Roster,
        poll: &Poll,
        previous: &[Receipt],
        fresh: &impl Fn() -> bool,
    ) -> Result<()> {
        if matches!(self, Self::ReadOnly) || !poll.done.iter().any(|r| previous.contains(r)) {
            return Ok(());
        }
        repo.update(|state| {
            roster.verify(repo, state)?;
            ensure!(fresh(), "Stale participant sample");
            let mut changed = false;
            for receipt in &poll.done {
                if previous.contains(receipt) && state.review(receipt.duty()).is_none() {
                    changed |= state.record_review(receipt.clone())?;
                }
            }
            Ok(((), changed))
        })
    }
}

impl Recovery {
    /// A failed sample breaks continuity. Idle alone cannot resolve uncertainty.
    pub(crate) fn interrupt(&mut self) {
        self.working.clear();
        self.gap = true;
    }

    /// A disposition or coverage change breaks any in-flight transition.
    pub(crate) fn reset_work(&mut self) {
        self.working.clear();
    }

    pub(crate) fn unresolved(&self) -> bool {
        self.gap || self.conflict || !self.unconfirmed.is_empty()
    }

    fn check_expected(&self, state: &Snapshot) -> Result<()> {
        for (wait, receipt) in &self.expected {
            let disposed = state
                .duties
                .iter()
                .any(|d| d.id == receipt.duty() && wait.disposed(d));
            ensure!(
                disposed || state.observed().contains(receipt),
                "Lost review history"
            );
        }
        Ok(())
    }

    /// Remember preview-only finishes without giving control requests a writer.
    pub(super) fn preview(&mut self, roster: &Roster, state: &Snapshot) -> Result<()> {
        if state.recovers_reviews() {
            let poll = Poll::capture(roster, state)?;
            self.reconcile_levels(roster, &poll, state);
        }
        Ok(())
    }

    fn reconcile_levels(&mut self, roster: &Roster, poll: &Poll, state: &Snapshot) {
        for receipt in &poll.done {
            let Some(wait) = roster.waits.get(receipt.duty()) else {
                self.interrupt();
                continue;
            };
            if !self.unconfirmed.iter().any(|(_, r)| r == receipt) {
                self.unconfirmed.push((wait.clone(), receipt.clone()));
            }
        }
        self.unconfirmed.retain(|(wait, receipt)| {
            !state.observed().contains(receipt)
                && !state
                    .duties
                    .iter()
                    .any(|d| d.id == receipt.duty() && wait.disposed(d))
        });
    }

    /// Recheck the sampled wait under lock, then restore only durably visible receipts.
    /// A concurrent, verified rearm discards the old sample without relabeling it.
    pub(crate) fn accept(
        &mut self,
        repo: &Repository,
        roster: &mut Roster,
        before: &Snapshot,
        authority: Authority,
        fresh: impl Fn() -> bool,
    ) -> Result<Option<Snapshot>> {
        let previous = std::mem::take(&mut self.working);
        ensure!(fresh(), "Stale participant sample");
        self.check_expected(before)?;
        let poll = Poll::capture(roster, before)?;
        let recorded = authority.commit(repo, roster, &poll, &previous, &fresh);
        let state = repo.load()?.context("Missing baseline")?;
        repo.check_track(&state.track)?;
        self.check_expected(&state)?;
        // Use the sampled waits before rearm replaces them. Keep other workers' gaps.
        self.reconcile_levels(roster, &poll, &state);
        if roster.reconcile(&state)? {
            roster.verify(repo, &state)?;
            return Ok(None);
        }
        recorded?;
        roster.verify(repo, &state)?;
        ensure!(fresh(), "Stale participant sample");
        self.working = poll.working;
        self.expected.clear();
        self.conflict = false;
        for receipt in state.observed() {
            let id = receipt.duty();
            let Some(wait) = roster.waits.get(id) else {
                self.conflict = true;
                continue;
            };
            self.expected.push((wait.clone(), receipt.clone()));
            if *receipt == roster.receipt(&state, id)? {
                roster.review.insert(id.into(), Review::Finished);
            } else {
                self.conflict = true;
            }
        }
        Ok(Some(state))
    }
}
