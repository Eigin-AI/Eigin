//! Optional, read-only milestone notes joined to this repository's saved duties.
mod compare;
mod head;
mod outcome;

use crate::{Repository, discussion::plain_text};
use anyhow::{Context, Result, ensure};
use chrono::Utc;
pub(crate) use compare::Preview;
use eigin_weaver::{Duty, Snapshot, Status, validate_id};
use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs::File, io::Read, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    track: String,
    #[serde(
        default,
        deserialize_with = "supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal: Option<String>,
    #[serde(
        default,
        deserialize_with = "supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub constraints: Option<Vec<String>>,
    pub proposed_strategy: String,
    pub focus: String,
    pub milestones: Vec<Milestone>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Milestone {
    pub id: String,
    pub title: String,
    pub remaining: Vec<String>,
    pub tasks: Vec<Link>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    pub id: String,
    pub title: String,
    pub evidence: Vec<String>,
    #[serde(
        default,
        deserialize_with = "outcome::read",
        skip_serializing_if = "Option::is_none"
    )]
    reviewed_outcome: Option<outcome::Outcome>,
    #[serde(skip)]
    committed_outcome: bool,
    #[serde(skip_deserializing)]
    pub local: Option<Saved>,
}

#[derive(Serialize)]
pub(crate) struct Saved {
    pub revision: u64,
    pub status: String,
    pub next: Option<String>,
    pub evidence: Option<String>,
}

// Older proposals omit these fields. Explicit null is not authored wording.
fn supplied<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

impl Plan {
    /// Read and validate one complete proposal. References are text, never paths to open.
    pub fn read(path: &Path) -> Result<Self> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(open(path, flags, Mode::empty())?);
        ensure!(
            file.metadata()?.is_file(),
            "Expected a regular progress file"
        );
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 65536, "Progress file exceeds 64 KiB");
        let plan: Self = serde_json::from_slice(bytes)
            .ok()
            .context("Invalid progress JSON")?;
        plan.validate()?;
        Ok(plan)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.track == "weaver", "Expected the Weaver track");
        wording(&self.proposed_strategy)?;
        for text in self.goal.iter().chain(self.constraints.iter().flatten()) {
            wording(text)?;
        }
        let mut ids = HashSet::new();
        for milestone in &self.milestones {
            unique(&mut ids, &milestone.id)?;
            milestone.validate()?;
        }
        ensure!(ids.contains(self.focus.as_str()), "Unknown milestone focus");
        Ok(())
    }

    /// Replace all local observations, including links that no longer resolve.
    pub fn refresh(&mut self, snapshot: Option<&Snapshot>) {
        let duties = snapshot
            .filter(|s| s.track == self.track)
            .map_or(&[][..], |s| s.duties.as_slice());
        for task in self.milestones.iter_mut().flat_map(|m| &mut m.tasks) {
            task.local = duties.iter().find(|d| d.id == task.id).map(Saved::from);
        }
    }
}

impl Milestone {
    fn validate(&self) -> Result<()> {
        wording(&self.title)?;
        for item in &self.remaining {
            wording(item)?;
        }
        let mut ids = HashSet::new();
        for task in &self.tasks {
            unique(&mut ids, &task.id)?;
            wording(&task.title)?;
            if let Some(outcome) = &task.reviewed_outcome {
                outcome.validate()?;
            }
            for item in &task.evidence {
                wording(item)?;
            }
        }
        Ok(())
    }
}

fn unique<'a>(ids: &mut HashSet<&'a str>, id: &'a str) -> Result<()> {
    ensure!(
        id.len() <= 128 && validate_id(id).is_ok() && ids.insert(id),
        "Invalid or duplicate progress ID"
    );
    Ok(())
}

fn wording(text: &str) -> Result<()> {
    ensure!(
        plain_text(text) && !text.trim().is_empty() && text.len() <= 4096,
        "Expected plain progress text"
    );
    Ok(())
}

impl From<&Duty> for Saved {
    fn from(duty: &Duty) -> Self {
        let status = duty.status(Utc::now());
        Self {
            revision: duty.revision(),
            next: (status != Status::Complete).then(|| duty.next.clone()),
            status: format!("{status:?}"),
            evidence: duty
                .progress
                .as_ref()
                .and_then(|p| p.last.as_ref())
                .map(|e| e.reason.clone()),
        }
    }
}

/// Print the same projection as the viewer, without changing discussion or task state.
pub(crate) fn print(repo: &Repository, path: Option<&Path>) -> Result<()> {
    let mut plan = match path {
        Some(path) => Plan::read(path)?,
        None => match head::read(repo) {
            head::Head::Found(_, plan) => plan,
            head::Head::Missing => anyhow::bail!("No structured checkpoint at HEAD"),
            head::Head::Unreadable => anyhow::bail!("Checkpoint unreadable"),
        },
    };
    plan.refresh(repo.load()?.as_ref());
    println!("{}", serde_json::to_string(&plan)?);
    Ok(())
}
