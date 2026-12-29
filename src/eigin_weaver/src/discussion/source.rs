//! Read the track wording and findings that anchor a discussion.
use super::text::check_text;
use crate::Repository;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub goal: String,
    pub success: String,
    pub next: String,
    pub why: String,
    pub then: String,
    pub later: String,
    pub learned: String,
}

fn field(source: &str, label: &str) -> Result<String> {
    let mut values = source.lines().filter_map(|s| s.strip_prefix(label));
    let value = values.next().context("Missing direction field")?.trim();
    ensure!(values.next().is_none(), "Ambiguous direction field");
    check_text(value)?;
    Ok(value.into())
}

impl Source {
    /// Read the published direction from this checkout.
    pub fn read(root: &Path) -> Result<Self> {
        let (doc, _) = Repository::track_at(root, "weaver")?;
        let findings = Repository::weaver_findings(root)?;
        Ok(Self {
            goal: field(&doc, "**Goal:**")?,
            success: field(&doc, "**Success:**")?,
            next: field(&doc, "**Next:**")?,
            why: field(&doc, "**Why:**")?,
            then: field(&doc, "**Then:**")?,
            later: field(&doc, "**Later:**")?,
            learned: field(&findings, "**Track finding:**")?,
        })
    }

    /// Extract the published goal and next step.
    pub fn wording(&self) -> Wording {
        Wording {
            goal: self.goal.clone(),
            next: self.next.clone(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wording {
    pub goal: String,
    pub next: String,
}
