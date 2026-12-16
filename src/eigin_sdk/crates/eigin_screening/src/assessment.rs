use crate::{Check, CheckState, Coverage, Identity, InvalidSpan, Outcome, StopReason};
use std::collections::BTreeMap;

/// An immutable per-part report. Does not retain the payload.
#[derive(Debug)]
pub struct Assessment {
    identity: Identity,
    coverage: Coverage,
    preparation_failure: Option<StopReason>,
}

impl Assessment {
    pub(crate) fn unassessed(identity: Identity, reason: StopReason) -> Self {
        Self {
            identity,
            coverage: Coverage::Unassessed(reason),
            preparation_failure: None,
        }
    }

    /// Build a report from previously recorded results. Runs no checks.
    /// A missing result stays in coverage as an unrun check.
    pub fn from_check_results(
        identity: Identity,
        input: crate::Input<'_>,
        configured: &[&str],
        results: BTreeMap<String, CheckState>,
    ) -> Result<Self, InvalidSpan> {
        Self::from_prepared(
            &crate::canonical::PreparedInput::new(identity, input),
            configured,
            results,
        )
    }

    pub(crate) fn from_prepared(
        input: &crate::canonical::PreparedInput<'_>,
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
                && (span.is_empty() || input.original.get(span.clone()).is_none())
            {
                return Err(InvalidSpan);
            }
        }
        Ok(Self {
            identity: input.identity.clone(),
            preparation_failure: input.incomplete,
            coverage: Coverage::Checks(checks),
        })
    }

    /// First qualifying finding in configured check order, if any.
    pub fn first_finding(&self) -> Option<&crate::Finding> {
        let Coverage::Checks(checks) = &self.coverage else {
            return None;
        };
        checks
            .iter()
            .find_map(|check| check.state.findings().first())
    }

    /// Identity and provenance of the exact part assessed.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Reason this report cannot establish complete coverage.
    pub fn incomplete_reason(&self) -> Option<StopReason> {
        match &self.coverage {
            Coverage::Unassessed(reason) => Some(*reason),
            Coverage::Checks(_) => self.preparation_failure,
        }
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
        let preparation_complete = self.preparation_failure.is_none();
        if checks.iter().any(|c| !c.state.findings().is_empty()) {
            Outcome::Flagged
        } else if preparation_complete && all_checks_completed(checks) {
            Outcome::NotFlagged
        } else {
            Outcome::Inconclusive
        }
    }
}

fn all_checks_completed(checks: &[Check]) -> bool {
    !checks.is_empty()
        && checks
            .iter()
            .all(|c| matches!(c.state, CheckState::Completed(_)))
}
