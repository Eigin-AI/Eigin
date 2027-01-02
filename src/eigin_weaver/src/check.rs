use super::*;

/// Durable facts about the current wait and the last Ops decision.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub revision: u64,
    /// Hold and release transitions since the last disposition, from version three.
    #[serde(
        default,
        deserialize_with = "read_changes",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) hold_changes: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub pending: Option<Notice>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last: Option<Evidence>,
}

/// Evidence supplied when disposing of a specific wait.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub revision: u64,
    pub reason: String,
}

/// First observation and optional local reminder, independent of delivery.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub cause: Cause,
    pub observed: DateTime<Utc>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub reminded: Option<DateTime<Utc>>,
}

/// A matching event wins ties with the deadline.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Event,
    Deadline,
}

/// An observation scoped to one recorded wait.
pub struct Event {
    pub id: String,
    pub revision: u64,
    pub name: String,
}

/// Changes committed by one observation.
#[derive(Default)]
pub struct Changes {
    pub pending: Vec<String>,
    pub reminded: Vec<String>,
}

/// Explicit outcome of reviewing a pending notice.
pub enum Decision {
    Complete,
    Rearm { next: String, wait: Wait },
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            revision: 1,
            hold_changes: None,
            pending: None,
            last: None,
        }
    }
}

fn read_changes<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(input).map(Some)
}

impl Progress {
    pub(super) fn new(version: u32) -> Self {
        Self {
            hold_changes: (version >= 3).then_some(0),
            ..Self::default()
        }
    }

    pub(super) fn validate(&self, state: &State, version: u32) -> Result<()> {
        ensure!(
            self.hold_changes.is_some() == (version >= 3),
            "invalid hold count for snapshot version"
        );
        let last = if let Some(last) = &self.last {
            ensure!(last.revision > 0, "invalid disposition revision");
            text(&last.reason)?;
            last.revision
        } else {
            0
        };
        let expected = last
            .checked_add(1)
            .and_then(|n| n.checked_add(self.hold_changes.unwrap_or(0)));
        ensure!(expected == Some(self.revision), "invalid progress revision");
        if let Some(notice) = &self.pending {
            let wait = match state {
                State::Waiting(wait) => wait,
                State::Held { wait, .. } if version >= 3 => wait,
                _ => anyhow::bail!("notice outside waiting duty"),
            };
            ensure!(
                notice.reminded.is_none_or(|at| at >= notice.observed),
                "reminder predates notice"
            );
            ensure!(
                matches!(notice.cause, Cause::Event) || notice.observed >= wait.deadline,
                "premature deadline"
            );
        }
        Ok(())
    }
}

/// A decision for one duty, bound to the wait cited by its evidence.
pub struct Disposition {
    pub id: String,
    pub evidence: Evidence,
    pub decision: Decision,
}

impl Snapshot {
    pub(super) fn upgrade(&mut self) {
        if self.version == 1 {
            for duty in &mut self.duties {
                duty.progress.get_or_insert_default();
            }
            self.version = 2;
        }
    }

    /// Advance all waits. Only confirmed idle Ops may spend an attempt.
    pub fn check(&mut self, now: DateTime<Utc>, idle: bool, events: &[Event]) -> Changes {
        let mut changes = Changes::default();
        for duty in &mut self.duties {
            if duty.observe(now, events) {
                changes.pending.push(duty.id.clone());
            }
            if idle && duty.remind(now) {
                changes.reminded.push(duty.id.clone());
            }
        }
        if changes.changed() {
            self.upgrade();
        }
        changes
    }

    /// Resolve only the pending revision that Ops inspected.
    pub fn dispose(&mut self, disposition: Disposition, now: DateTime<Utc>) -> Result<()> {
        self.dispose_review(disposition, now, None, true)
    }

    /// Settle the exact receipt and explicitly inspected notice in one transition.
    pub fn dispose_review(
        &mut self,
        disposition: Disposition,
        now: DateTime<Utc>,
        receipt: Option<&str>,
        notice: bool,
    ) -> Result<()> {
        ensure!(
            self.review(&disposition.id).map(ReviewReceipt::token) == receipt,
            "Review changed: inspect status and supply the matching --receipt"
        );
        ensure!(notice || receipt.is_some(), "Missing disposition evidence");
        let Disposition {
            id,
            evidence,
            decision,
        } = disposition;
        text(&evidence.reason)?;
        let duty = self
            .duties
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| anyhow::anyhow!("unknown duty"))?;
        let progress = duty
            .progress
            .as_mut()
            .filter(|p| p.revision == evidence.revision)
            .ok_or_else(|| anyhow::anyhow!("no matching pending wait"))?;
        if progress.pending.is_some() != notice {
            ensure!(receipt.is_some(), "no matching pending wait");
            anyhow::bail!(
                "Notice changed: inspect status and use --also-notice only for a saved notice"
            );
        }
        ensure!(matches!(duty.state, State::Waiting(_)), "not waiting");
        let revision = progress
            .revision
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("revision exhausted"))?;
        duty.state = match decision {
            Decision::Complete => State::Complete,
            Decision::Rearm { next, wait } => {
                text(&next)?;
                text(&wait.event)?;
                ensure!(wait.deadline > now, "expected future deadline");
                duty.next = next;
                State::Waiting(wait)
            }
        };
        *progress = Progress {
            revision,
            last: Some(evidence),
            ..Progress::new(self.version)
        };
        self.consume_review(&id);
        Ok(())
    }
}

impl Changes {
    /// Whether this step requires a snapshot write.
    pub fn changed(&self) -> bool {
        !self.pending.is_empty() || !self.reminded.is_empty()
    }
}

impl Event {
    fn matches(&self, duty: &Duty, wait: &Wait) -> bool {
        self.id == duty.id && self.revision == duty.revision() && self.name == wait.event
    }
}

impl Duty {
    /// Version-one snapshots represent the first wait.
    pub fn revision(&self) -> u64 {
        self.progress.as_ref().map_or(1, |p| p.revision)
    }

    fn observe(&mut self, now: DateTime<Utc>, events: &[Event]) -> bool {
        let State::Waiting(wait) = &self.state else {
            return false;
        };
        if self.progress.as_ref().is_some_and(|p| p.pending.is_some()) {
            return false;
        }
        let matched = events.iter().any(|e| e.matches(self, wait));
        if !matched && now < wait.deadline {
            return false;
        }
        self.progress.get_or_insert_default().pending = Some(Notice {
            cause: if matched {
                Cause::Event
            } else {
                Cause::Deadline
            },
            observed: now,
            reminded: None,
        });
        true
    }

    fn remind(&mut self, now: DateTime<Utc>) -> bool {
        if !matches!(self.state, State::Waiting(_)) || !self.blockers().is_empty() {
            return false;
        }
        let Some(notice) = self.progress.as_mut().and_then(|p| p.pending.as_mut()) else {
            return false;
        };
        if now < notice.observed || notice.reminded.is_some() {
            return false;
        }
        let Attempts::Remaining(count) = &mut self.attempts else {
            return false;
        };
        *count -= 1;
        notice.reminded = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(id: &str, attempts: Attempts, delivery: Delivery) -> Duty {
        Duty {
            id: id.into(),
            owner: "Ops".into(),
            next: "Inspect".into(),
            state: State::Waiting(Wait {
                event: "ready".into(),
                deadline: DateTime::UNIX_EPOCH,
            }),
            attempts,
            delivery,
            progress: None,
        }
    }

    #[test]
    fn blockers_and_holds_are_local_and_deadline_wins_over_late_event() {
        use Attempts::{Remaining, Unknown};
        let mut held = due("held", Remaining(2), Delivery::NoAttempt);
        let State::Waiting(wait) = held.state else {
            unreachable!()
        };
        held.state = State::Held {
            reason: "Daniel".into(),
            wait,
        };
        let mut snapshot = Snapshot::record(None, "weaver".into(), held).unwrap();
        for duty in [
            due("unknown", Unknown, Delivery::NoAttempt),
            due("spent", Remaining(0), Delivery::NoAttempt),
            due("uncertain", Remaining(2), Delivery::Unknown),
            due("eligible", Remaining(2), Delivery::NoAttempt),
        ] {
            snapshot = Snapshot::record(Some(snapshot), "weaver".into(), duty).unwrap();
        }
        let now = DateTime::UNIX_EPOCH;
        let changes = snapshot.check(now, false, &[]);
        assert_eq!(
            changes.pending,
            ["unknown", "spent", "uncertain", "eligible"]
        );
        assert!(changes.reminded.is_empty());
        let late = Event {
            id: "eligible".into(),
            revision: 1,
            name: "ready".into(),
        };
        let changes = snapshot.check(now, true, &[late]);
        assert!(changes.pending.is_empty());
        assert_eq!(changes.reminded, ["eligible"]);
        assert!(snapshot.check(now, true, &[]).reminded.is_empty());
        assert!(
            snapshot
                .dispose(
                    Disposition {
                        id: "held".into(),
                        evidence: Evidence {
                            revision: 1,
                            reason: "closed".into()
                        },
                        decision: Decision::Complete
                    },
                    now
                )
                .is_err()
        );
        snapshot.validate().unwrap();
    }
}
