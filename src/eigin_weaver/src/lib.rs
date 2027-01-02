//! Repository-local responsibilities and deterministic check-ins.
mod check;
mod holds;
mod reviews;
use anyhow::{Result, ensure};
pub use check::*;
use chrono::{DateTime, Utc};
pub use holds::HoldChange;
pub use reviews::ReviewReceipt;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The selected track and its local duties, committed together.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    version: u32,
    #[serde(
        default,
        deserialize_with = "reviews::read",
        skip_serializing_if = "Option::is_none"
    )]
    reviews: Option<reviews::Reviews>,
    pub track: String,
    pub duties: Vec<Duty>,
}

/// A responsibility, independent of the worker session.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Duty {
    pub id: String,
    pub owner: String,
    pub next: String,
    pub state: State,
    pub attempts: Attempts,
    pub delivery: Delivery,
    #[serde(
        default,
        deserialize_with = "read_progress",
        skip_serializing_if = "Option::is_none"
    )]
    pub progress: Option<Progress>,
}

/// Explicit remaining follow-ups; unknown never implies a fresh allowance.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attempts {
    Remaining(u32),
    Unknown,
}

/// Knowledge of prior delivery, without any dispatch capability.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    NoAttempt,
    Unknown,
}

/// A check-in with an absolute fallback time.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    pub event: String,
    #[serde(deserialize_with = "deserialize_deadline")]
    pub deadline: DateTime<Utc>,
}

/// Parse an absolute RFC 3339 fallback time for commands and snapshots.
pub fn parse_deadline(input: &str) -> Result<DateTime<Utc>, chrono::ParseError> {
    DateTime::parse_from_rfc3339(input).map(|time| time.to_utc())
}

fn deserialize_deadline<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<DateTime<Utc>, D::Error> {
    parse_deadline(&String::deserialize(input)?).map_err(serde::de::Error::custom)
}

/// Stored duty lifecycle. A hold retains the original check-in.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    Active,
    Waiting(Wait),
    Held { reason: String, wait: Wait },
    Complete,
}

/// Time-sensitive status, never persisted.
#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Waiting,
    Overdue,
    Held,
    Complete,
}

/// Independent reasons a follow-up is blocked.
#[derive(Debug, PartialEq, Eq)]
pub enum Blocker {
    UnknownBudget,
    Exhausted,
    UnknownDelivery,
}

/// Validate a single path-safe track or duty ID.
pub fn validate_id(id: &str) -> Result<()> {
    ensure!(
        id.split('-').all(|part| !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())),
        "invalid ID: {id:?}"
    );
    Ok(())
}

fn read_progress<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Progress>, D::Error> {
    Progress::deserialize(input).map(Some)
}

impl Snapshot {
    /// Append without replacing existing duties or changing selection.
    pub fn record(previous: Option<Self>, track: String, mut duty: Duty) -> Result<Self> {
        let mut snapshot = previous.unwrap_or_else(|| Self {
            version: 1,
            reviews: None,
            track: track.clone(),
            duties: vec![],
        });
        ensure!(track == snapshot.track, "another track is selected");
        snapshot.upgrade();
        duty.progress = Some(Progress::new(snapshot.version));
        snapshot.duties.push(duty);
        snapshot.validate()?;
        Ok(snapshot)
    }

    /// Reject unsupported or ambiguous state before reading or updating it.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.version, 1..=4),
            "unsupported snapshot version {}",
            self.version
        );
        validate_id(&self.track)?;
        ensure!(!self.duties.is_empty(), "empty duty list");
        let mut seen = HashSet::new();
        for duty in &self.duties {
            validate_id(&duty.id)?;
            ensure!(seen.insert(&duty.id), "duplicate duty {}", duty.id);
            ensure!(
                duty.progress.is_some() == (self.version >= 2),
                "invalid progress for snapshot version"
            );
            if let Some(progress) = &duty.progress {
                progress.validate(&duty.state, self.version)?;
            }
            duty.validate()?;
        }
        self.validate_reviews()
    }
}

fn text(value: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && !value.chars().any(char::is_control),
        "expected nonempty single-line text"
    );
    Ok(())
}

impl Duty {
    fn validate(&self) -> Result<()> {
        text(&self.owner)?;
        text(&self.next)?;
        match &self.state {
            State::Held { reason, wait } => {
                text(reason)?;
                text(&wait.event)
            }
            State::Waiting(wait) => text(&wait.event),
            _ => Ok(()),
        }
    }

    /// Derive timing without overriding a hold or completion.
    pub fn status(&self, now: DateTime<Utc>) -> Status {
        match &self.state {
            State::Active => Status::Active,
            State::Waiting(wait) if now >= wait.deadline => Status::Overdue,
            State::Waiting(_) => Status::Waiting,
            State::Held { .. } => Status::Held,
            State::Complete => Status::Complete,
        }
    }

    /// Report uncertainty separately so an overdue check remains visible.
    pub fn blockers(&self) -> Vec<Blocker> {
        let mut reasons = vec![];
        match self.attempts {
            Attempts::Remaining(0) => reasons.push(Blocker::Exhausted),
            Attempts::Unknown => reasons.push(Blocker::UnknownBudget),
            _ => (),
        }
        if matches!(self.delivery, Delivery::Unknown) {
            reasons.push(Blocker::UnknownDelivery);
        }
        reasons
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;

    #[test]
    fn deadline_is_inclusive_and_never_overrides_a_hold_or_completion() {
        let deadline = DateTime::UNIX_EPOCH;
        let wait = || Wait {
            event: "ready".into(),
            deadline,
        };
        let mut duty = Duty {
            id: "review".into(),
            owner: "Ops".into(),
            next: "Review".into(),
            state: State::Waiting(wait()),
            attempts: Attempts::Unknown,
            delivery: Delivery::Unknown,
            progress: None,
        };
        let after = deadline + TimeDelta::seconds(1);
        assert_eq!(
            duty.status(deadline - TimeDelta::seconds(1)),
            Status::Waiting
        );
        assert_eq!(duty.status(deadline), Status::Overdue);
        assert_eq!(duty.status(after), Status::Overdue);
        assert_eq!(
            duty.blockers(),
            [Blocker::UnknownBudget, Blocker::UnknownDelivery]
        );
        duty.state = State::Held {
            reason: "pause".into(),
            wait: wait(),
        };
        assert_eq!(duty.status(after), Status::Held);
        duty.state = State::Complete;
        assert_eq!(duty.status(after), Status::Complete);
    }
}
