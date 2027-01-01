//! Shared recipient, worker and editor checks for recording and live samples.
use super::storage::{Store, digest};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enrollment {
    pub scope: String,
    pub after: u64,
    pub ops: Pin,
    pub mode: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    pub(super) pane: String,
    pub(super) kind: String,
    pub pin: String,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    pub generation: u64,
    pub track: String,
    pub mode: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub(super) worker: Option<Worker>,
}

#[derive(Deserialize, PartialEq)]
pub(super) struct Worker {
    pub(super) job: String,
    #[serde(flatten)]
    pub(super) pin: Pin,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Agent {
    pub(super) pane: String,
    pub(super) terminal: String,
    pub(super) cwd: String,
    pub(super) agent: String,
    pub(super) session_agent: String,
    pub(super) kind: String,
    pub(super) session: String,
    pub(super) status: String,
    pub(super) focused: Option<bool>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub(super) at_ms: i64,
    pub(super) ops: Agent,
    pub(super) worker: Option<Agent>,
    pub(super) editor: String,
    pub(super) permission_pending: bool,
    pub(super) external_uncertain: bool,
    pub(super) last_external_ms: i64,
}

#[derive(PartialEq, Debug)]
pub(crate) enum Activity {
    Working,
    Worker,
    Idle(bool),
    Editor,
    Uncertain,
}

impl Agent {
    pub(super) fn matches(&self, pin: &Pin) -> Result<()> {
        ensure!(
            self.agent == "pi" && self.session_agent == "pi",
            "Expected Pi"
        );
        ensure!(!self.pane.is_empty() && self.pane == pin.pane, "Wrong pane");
        ensure!(
            matches!(self.kind.as_str(), "path" | "id") && self.kind == pin.kind,
            "Wrong session kind"
        );
        let id = [&self.terminal, &self.session, &self.cwd];
        ensure!(
            id.iter().all(|v| !v.is_empty() && v.is_ascii()),
            "Incomplete identity"
        );
        let bytes = serde_json::to_vec(&(&self.pane, &self.kind, id))?;
        ensure!(digest(&bytes) == pin.pin, "Original identity required");
        ensure!(
            matches!(self.status.as_str(), "working" | "idle"),
            "Unknown activity"
        );
        Ok(())
    }
}

impl Observation {
    fn worker_busy(&self, assignment: &Assignment) -> Result<bool> {
        let Some(worker) = &assignment.worker else {
            return Ok(false);
        };
        ensure!(!worker.job.trim().is_empty(), "Missing assignment");
        let agent = self
            .worker
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Missing worker"))?;
        agent.matches(&worker.pin)?;
        ensure!(
            agent.pane != self.ops.pane
                && agent.session != self.ops.session
                && agent.terminal != self.ops.terminal,
            "Shared worker"
        );
        Ok(agent.status == "working")
    }

    pub(super) fn classify(&self, assignment: &Assignment) -> Result<Activity> {
        let busy = self.worker_busy(assignment)?;
        if self.external_uncertain {
            return Ok(Activity::Uncertain);
        }
        if self.ops.status == "working" {
            return Ok(Activity::Working);
        }
        if busy {
            return Ok(Activity::Worker);
        }
        if self.permission_pending
            || !super::blank(self.editor.as_bytes(), Path::new(&self.ops.cwd))
        {
            return Ok(Activity::Editor);
        }
        Ok(Activity::Idle(
            self.ops
                .focused
                .ok_or_else(|| anyhow::anyhow!("Unknown focus"))?,
        ))
    }
}

pub(super) fn observe(
    store: &Store,
    enrollment: &Enrollment,
    assignment: &Assignment,
    root: &Path,
) -> Result<(Activity, i64, i64)> {
    let (sample, _) = store.load::<Observation>("observation.json")?;
    let now = chrono::Utc::now().timestamp_millis();
    ensure!(
        (0..=4000).contains(&now.saturating_sub(sample.at_ms)),
        "Stale observation"
    );
    ensure!(
        (0..=now).contains(&sample.last_external_ms),
        "Invalid cooldown"
    );
    sample.ops.matches(&enrollment.ops)?;
    ensure!(
        root.as_os_str() == sample.ops.cwd.as_str(),
        "Wrong checkout"
    );
    Ok((
        sample.classify(assignment)?,
        sample.last_external_ms,
        sample.at_ms,
    ))
}
