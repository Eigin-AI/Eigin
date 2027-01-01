//! A report describes external evidence. It never grants sender authority.
use super::{Reading, Repository, Roster, Summary};
use crate::watch::work::Work;
use serde::{Deserialize, Serialize};

/// Absolute expiry prevents a delayed view from renewing a report.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Report {
    Reported(i64),
    Unavailable,
    Stale,
    Reconcile,
}

/// Only the category and expiry leave the owner.
#[derive(PartialEq)]
pub(in crate::watch) struct Assessment {
    pub report: Report,
    pub evidence: Option<(String, String)>,
}

impl From<Report> for Assessment {
    fn from(report: Report) -> Self {
        Self {
            report,
            evidence: None,
        }
    }
}

impl Reading {
    pub(super) fn report(&self, repo: &Repository, owner: Option<&Roster>) -> Assessment {
        let (Ok(history), Some(roster), Some(state)) = (&self.inputs.history, owner, &self.state)
        else {
            return Report::Unavailable.into();
        };
        if !history.matches(roster) {
            return Report::Unavailable.into();
        }
        match Work::from_snapshot(repo, Some(state), history.after) {
            Ok(work) => history.coverage(
                repo,
                &work,
                chrono::Utc::now().timestamp_micros() as f64 / 1e6,
            ),
            Err(_) => Report::Unavailable.into(),
        }
    }
}

impl Summary {
    pub(crate) fn valid_delivery(&self, sample: i64) -> bool {
        match self.delivery {
            Some(Report::Reported(until)) => {
                sample > 0
                    && (sample..=sample.saturating_add(8000)).contains(&until)
                    && !matches!(
                        self.action.as_str(),
                        "reconcile delivery" | "reconcile request"
                    )
                    && self.defer.split("; ").all(|reason| {
                        matches!(
                            reason,
                            "" | "cooldown"
                                | "awaiting uptake"
                                | "draft pending"
                                | "human blocker"
                                | "await timer deadline"
                                | "unknown budget"
                                | "budget exhausted"
                        )
                    })
            }
            _ => true,
        }
    }

    pub(crate) fn same_decision(&self, previous: Option<&Self>) -> bool {
        let Some(previous) = previous else {
            return false;
        };
        self.lane == previous.lane
            && self.reference == previous.reference
            && self.action == previous.action
            && self.defer == previous.defer
            && self.remaining == previous.remaining
            && self.delivery.as_ref().map(std::mem::discriminant)
                == previous.delivery.as_ref().map(std::mem::discriminant)
    }

    pub(crate) fn expire(&mut self, now: i64) {
        if matches!(self.delivery, Some(Report::Reported(until)) if now > until) {
            self.delivery = Some(Report::Stale);
        }
    }
}

impl Report {
    pub(crate) fn label(self, width: usize) -> &'static str {
        let (full, short) = match self {
            Self::Reported(_) => (
                "External coverage reported · fresh · holder unverified · wait",
                "Fresh: holder unverified; wait",
            ),
            Self::Unavailable => (
                "Delivery unavailable · check sender; wait",
                "Unavailable: check sender; wait",
            ),
            Self::Stale => ("Delivery stale · refresh; wait", "Stale: refresh; wait"),
            Self::Reconcile => (
                "Uncertain delivery · reconcile before handoff",
                "Uncertain: reconcile; wait",
            ),
        };
        if full.chars().count() <= width {
            full
        } else {
            short
        }
    }
}
