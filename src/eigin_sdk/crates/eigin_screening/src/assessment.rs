use crate::{Check, CheckState, Coverage, Identity, InvalidSpan, Outcome, StopReason};
use std::collections::BTreeMap;

/// An immutable per-part report. Does not retain the payload.
#[derive(Debug)]
pub struct Assessment {
    identity: Identity,
    coverage: Coverage,
}

impl Assessment {
    pub(crate) fn unassessed(identity: Identity, reason: StopReason) -> Self {
        Self {
            identity,
            coverage: Coverage::Unassessed(reason),
        }
    }

    /// Build a report from previously recorded results. Runs no checks.
    /// A missing result stays in coverage as an unrun check.
    pub fn from_check_results(
        identity: Identity,
        text: &str,
        configured: &[&str],
        mut results: BTreeMap<String, CheckState>,
    ) -> Result<Self, InvalidSpan> {
        let checks: Vec<_> = configured
            .iter()
            .map(|&name| Check {
                name: name.into(),
                state: results.remove(name).unwrap_or_else(|| CheckState::NotRun {
                    reason: "no result".into(),
                }),
            })
            .collect();
        for finding in checks.iter().flat_map(|check| check.state.findings()) {
            if let Some(span) = &finding.span
                && (span.is_empty() || text.get(span.clone()).is_none())
            {
                return Err(InvalidSpan);
            }
        }
        Ok(Self {
            identity,
            coverage: Coverage::Checks(checks),
        })
    }

    /// Identity and provenance of the exact part assessed.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Evidence and completion state behind the outcome.
    pub fn coverage(&self) -> &Coverage {
        &self.coverage
    }

    /// Flag any qualifying finding; require all configured checks for a negative result.
    pub fn outcome(&self) -> Outcome {
        let Coverage::Checks(checks) = &self.coverage else {
            return Outcome::Inconclusive;
        };
        if checks.iter().any(|c| !c.state.findings().is_empty()) {
            Outcome::Flagged
        } else if !checks.is_empty()
            && checks
                .iter()
                .all(|c| matches!(c.state, CheckState::Completed(_)))
        {
            Outcome::NotFlagged
        } else {
            Outcome::Inconclusive
        }
    }
}
