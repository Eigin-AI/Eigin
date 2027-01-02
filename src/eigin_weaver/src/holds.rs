use super::*;
use anyhow::Context;

/// Explicit operator instruction for one revision of a wait.
pub enum HoldChange {
    Hold(String),
    Release,
}

impl Snapshot {
    /// Freeze or resume a wait without observing events or spending attempts.
    pub fn change_hold(&mut self, id: &str, revision: u64, change: HoldChange) -> Result<&Duty> {
        ensure!(
            self.review(id).is_none(),
            "Resolve the pending worker review first"
        );
        let index = self
            .duties
            .iter()
            .position(|d| d.id == id)
            .context("unknown duty")?;
        let duty = &self.duties[index];
        ensure!(duty.revision() == revision, "stale duty revision");
        let next = revision.checked_add(1).context("revision exhausted")?;
        let state = match (change, &duty.state) {
            (HoldChange::Hold(reason), State::Waiting(wait)) => {
                text(&reason)?;
                State::Held {
                    reason,
                    wait: wait.clone(),
                }
            }
            (HoldChange::Release, State::Held { wait, .. }) => State::Waiting(wait.clone()),
            (HoldChange::Hold(_), _) => anyhow::bail!("not waiting"),
            (HoldChange::Release, _) => anyhow::bail!("not held"),
        };
        if self.version < 3 {
            for duty in &mut self.duties {
                duty.progress.get_or_insert_default().hold_changes = Some(0);
            }
            self.version = 3;
        }
        let duty = &mut self.duties[index];
        let progress = duty.progress.as_mut().context("missing progress")?;
        let changes = progress.hold_changes.context("missing hold count")?;
        progress.hold_changes = Some(changes.checked_add(1).context("hold count exhausted")?);
        progress.revision = next;
        duty.state = state;
        Ok(duty)
    }
}
