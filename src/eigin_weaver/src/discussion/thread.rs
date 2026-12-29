//! Versioned requests, proposals and the agreement used as their baseline.
use super::{
    source::{Source, Wording},
    text::{MAX_ACKNOWLEDGMENT, check_text},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Proposal {
    pub goal: String,
    pub next: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledgment: Option<String>,
}

impl Proposal {
    pub(super) fn validate(&self) -> Result<()> {
        check_text(&self.goal)?;
        check_text(&self.next)?;
        check_text(&self.reason)?;
        if let Some(text) = &self.acknowledgment {
            check_text(text)?;
            ensure!(
                text.len() <= MAX_ACKNOWLEDGMENT,
                "Acknowledgment exceeds {MAX_ACKNOWLEDGMENT} bytes"
            );
        }
        Ok(())
    }

    /// Extract the proposed goal and next step.
    pub fn wording(&self) -> Wording {
        Wording {
            goal: self.goal.clone(),
            next: self.next.clone(),
        }
    }
}

#[derive(Copy, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    Queued,
    Received,
    Uncertain,
    Unavailable,
    Proposed,
    Accepted,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Round {
    pub request: String,
    pub version: u64,
    pub status: Status,
    pub feedback: String,
    pub source: Source,
    pub base: Wording,
    pub base_version: u64,
    pub proposal: Option<Proposal>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Discussion {
    pub current: Option<Round>,
    pub history: Vec<Round>,
}

impl Discussion {
    /// Return the current request, including any proposal.
    pub fn latest(&self) -> Option<&Round> {
        self.current.as_ref()
    }

    /// Find the most recently accepted round.
    pub fn agreement(&self) -> Option<&Round> {
        self.current
            .iter()
            .chain(self.history.iter().rev())
            .find(|r| r.status == Status::Accepted)
    }

    /// Use the latest agreement only while its source still matches.
    pub fn baseline(&self, source: &Source) -> (Wording, u64) {
        Self::baseline_from(self.agreement(), source)
    }

    fn baseline_from(agreement: Option<&Round>, source: &Source) -> (Wording, u64) {
        if let Some(round) = agreement
            && &round.source == source
            && let Some(p) = &round.proposal
        {
            return (p.wording(), round.version);
        }
        (source.wording(), 0)
    }

    pub(super) fn require(&self, id: &str) -> Result<&Round> {
        self.latest()
            .filter(|r| r.request == id)
            .context("Stale or unknown request")
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        let mut agreement = None;
        for (i, r) in self.history.iter().chain(self.current.iter()).enumerate() {
            ensure!(
                r.version == i as u64 + 1 && r.base_version < r.version && ids.insert(&r.request),
                "Invalid discussion version"
            );
            let (base, version) = Discussion::baseline_from(agreement, &r.source);
            ensure!(
                r.base == base && r.base_version == version,
                "Invalid discussion baseline"
            );
            if r.status == Status::Accepted {
                agreement = Some(r);
            }
            check_text(&r.feedback)?;
            ensure!(
                matches!(r.status, Status::Proposed | Status::Accepted) == r.proposal.is_some(),
                "Invalid proposal state"
            );
            if let Some(p) = &r.proposal {
                p.validate()?;
            }
        }
        Ok(())
    }
}
