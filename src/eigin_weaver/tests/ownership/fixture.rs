//! One disposable authority-owned source slot. Only the test supervisor supplies observations.
use super::decision::{Actor, Authority, Binding, Facts, Job};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Assignment {
    job: Job,
    worker: Actor,
}

// Even an identical owner and MR cannot reuse an earlier confirmation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Revision {
    binding: Binding,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Fixture {
    assigned: Option<Assignment>,
    creation: Option<Assignment>,
    pub live: Option<Facts>,
    revision: Option<Revision>,
}

impl Fixture {
    // The test supervisor supplies the authenticated principal, not a worker-supplied role.
    pub fn assign(&mut self, principal: Actor, job: Job, worker: Actor) -> Result<()> {
        ensure!(
            principal == Actor::Orchestrator("weaver") && job.track == "weaver",
            "track Orchestrator required"
        );
        ensure!(matches!(worker, Actor::Worker(_)), "worker required");
        ensure!(
            self.assigned.is_none() && self.revision.is_none(),
            "reassignment requires Daniel"
        );
        ensure!(
            self.creation.is_none() && self.live.is_none(),
            "existing source requires Daniel"
        );
        self.assigned = Some(Assignment { job, worker });
        Ok(())
    }

    pub fn observe_creation(&mut self, job: Job, worker: Actor) -> Result<()> {
        ensure!(
            self.creation.is_none() && self.live.is_none(),
            "source already exists"
        );
        self.creation = Some(Assignment { job, worker });
        ensure!(
            self.creation == self.assigned,
            "creation does not match assignment"
        );
        Ok(())
    }

    // Remember even an unclaimed MR: later registration cannot backdate its assignment.
    pub fn observe_opening(&mut self, publisher: Actor, facts: Facts) -> Result<()> {
        ensure!(self.live.is_none(), "MR already observed");
        let live = self.live.insert(facts);
        live.verify_mr()?;
        let assignment = self.assigned.context("existing MR requires Daniel")?;
        ensure!(
            Some(assignment) == self.creation,
            "no matching creation witness"
        );
        ensure!(
            assignment.job == live.change.job,
            "MR does not match assignment"
        );
        ensure!(publisher == assignment.worker, "publication owner mismatch");
        self.revision = Some(Revision {
            binding: Binding {
                owner: assignment.worker,
                change: live.change,
            },
            generation: 1,
        });
        Ok(())
    }

    pub fn revision(&self) -> Option<Revision> {
        self.revision
    }

    /// Model Daniel confirming one exact legacy MR or a change from one exact prior owner.
    pub fn confirm(
        &mut self,
        principal: Actor,
        previous: Option<Revision>,
        proposed: Binding,
    ) -> Result<()> {
        let Binding {
            owner: worker,
            change,
        } = proposed;
        ensure!(principal == Actor::Daniel, "Daniel confirmation required");
        ensure!(matches!(worker, Actor::Worker(_)), "worker required");
        ensure!(self.revision == previous, "prior ownership changed");
        let live = self.live.as_ref().context("missing MR")?;
        live.verify_mr()?;
        ensure!(
            change.job.track == "weaver" && live.change == change,
            "confirmation scope changed"
        );
        ensure!(
            previous.is_none_or(|old| old.binding.change == change),
            "bound MR changed"
        );
        let generation = previous
            .map_or(0, |r| r.generation)
            .checked_add(1)
            .context("ownership generation exhausted")?;
        self.revision = Some(Revision {
            binding: proposed,
            generation,
        });
        Ok(())
    }
}

impl Authority for Fixture {
    fn observe(&self) -> Result<(Binding, &Facts)> {
        Ok((
            self.revision.context("no confirmed owner")?.binding,
            self.live.as_ref().context("missing MR")?,
        ))
    }
}
