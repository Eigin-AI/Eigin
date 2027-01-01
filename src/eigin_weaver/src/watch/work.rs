//! Read current obligations without consuming receipts, reminders or duties.
use crate::{
    Repository,
    discussion::{Discussion, Status},
    heartbeat::Block,
    reply::{Book, Question},
};
use anyhow::{Result, ensure};
use eigin_weaver::{Attempts, Cause, Delivery, Duty, Snapshot, State};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Debug)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Wake {
    Follow(u64),
    Goals(String),
    Inbox { id: String, revision: u64 },
    Heartbeat,
}

#[derive(Default, PartialEq)]
pub(super) struct Work {
    pub gate: Option<&'static str>,
    pub queue: Vec<Wake>,
    pub revision: Option<u64>,
    pub deadline: Option<i64>,
    pub decision: bool,
    pub ops_timer: bool,
    pub pending: bool,
    pub wait: Option<serde_json::Value>,
    inbox_deferred: bool,
}

/// Evidence for one work evaluation, independent of enrollment.
pub(super) struct Obligations<'a> {
    pub state: Option<&'a Snapshot>,
    pub book: &'a Book,
    pub discussion: &'a Discussion,
    pub blocked: bool,
}

impl Work {
    pub fn read(repo: &Repository, after: u64) -> Result<Self> {
        Self::from_snapshot(repo, repo.load()?.as_ref(), after)
    }

    /// Evaluate work against the same duties used to check coverage and delivery.
    pub(super) fn from_snapshot(
        repo: &Repository,
        state: Option<&Snapshot>,
        after: u64,
    ) -> Result<Self> {
        let mut work = Self::default();
        if repo.check_track("weaver").is_err() || state.is_some_and(|s| s.track != "weaver") {
            work.gate = Some("inactive");
            return Ok(work);
        }
        let book = Book::load(repo)?;
        let blocked = state
            .map(|s| Block::current(repo, s, &book))
            .transpose()?
            .flatten()
            .is_some();
        let discussion = Discussion::load(repo)?;
        let obligations = Obligations {
            state,
            book: &book,
            discussion: &discussion,
            blocked,
        };
        Self::evaluate(obligations, Some(after))
    }

    /// Only verified enrollment permits the legacy decision cutoff.
    pub(super) fn evaluate(input: Obligations<'_>, after: Option<u64>) -> Result<Self> {
        let mut work = Self::default();
        if let Some(s) = input.state.filter(|s| s.track == "weaver")
            && let Some(d) = s.duties.iter().find(|d| d.id == "self-host-585")
        {
            work.follow(d)?;
        }
        if input.blocked {
            work.gate = Some("blocked");
        }
        work.goals(input.discussion)?;
        if let Some(state) = input.state {
            work.inbox(state, input.book, after);
        }
        Ok(work)
    }

    fn inbox(&mut self, state: &Snapshot, book: &Book, after: Option<u64>) {
        let Some(cutoff) = after else {
            self.pending |= state
                .duties
                .iter()
                .filter_map(|d| Question::from_duty(&state.track, d))
                .any(|q| book.answered(&q) && !book.acknowledged(&q));
            return;
        };
        if let Some((id, revision)) = book.reference(state, cutoff) {
            if self.inbox_deferred {
                self.gate = Some("safety");
            }
            self.queue.push(Wake::Inbox {
                id: id.to_owned(),
                revision,
            });
        }
    }

    fn follow(&mut self, d: &Duty) -> Result<()> {
        self.revision = Some(d.revision());
        ensure!(d.owner == "Ops", "Wrong duty owner");
        if matches!(d.delivery, Delivery::Unknown) {
            self.gate = Some("uncertain");
            return Ok(());
        }
        if matches!(d.state, State::Held { .. }) {
            self.gate = Some("paused");
        }
        self.wait(d);
        Ok(())
    }

    fn wait(&mut self, d: &Duty) {
        let State::Waiting(wait) = &d.state else {
            return;
        };
        self.deadline = Some(wait.deadline.timestamp());
        self.wait = Some(wait_identity(d, wait));
        self.decision = wait.event.starts_with("Daniel decision: ");
        let pending = d.progress.as_ref().and_then(|p| p.pending.as_ref());
        self.pending = pending.is_some();
        let unknown = matches!(d.attempts, Attempts::Unknown);
        self.ops_timer = wait.event == "Weaver Ops: next check";
        if self.ops_timer {
            self.timer(
                d.revision(),
                unknown,
                pending.is_some() || wait.deadline <= chrono::Utc::now(),
            );
        } else if self.decision {
            // A deadline alone does not turn an ordinary question into a track blocker.
            self.inbox_deferred = unknown || pending.is_some();
            if pending.is_some_and(|p| matches!(p.cause, Cause::Event)) {
                self.gate = Some("safety");
            }
        } else if pending.is_some() || wait.event.starts_with("Weaver 573:") {
            self.gate = Some("safety");
        }
    }

    fn timer(&mut self, revision: u64, unknown: bool, due: bool) {
        if unknown {
            self.gate = Some("safety");
        } else if due {
            self.queue.push(Wake::Follow(revision));
        }
    }

    fn goals(&mut self, thread: &Discussion) -> Result<()> {
        if let Some(round) = thread.latest() {
            match round.status {
                Status::Queued => {
                    ensure!(round.request.len() <= 128, "Long request ID");
                    eigin_weaver::validate_id(&round.request)?;
                    self.queue.push(Wake::Goals(round.request.clone()));
                }
                Status::Uncertain => self.gate = Some("uncertain"),
                Status::Unavailable => self.gate = Some("safety"),
                _ => (),
            }
        }
        Ok(())
    }
}

pub(super) fn wait_identity(d: &Duty, wait: &eigin_weaver::Wait) -> serde_json::Value {
    serde_json::json!({"Revision":d.revision().to_string(),"Event":wait.event,"Next":d.next,"Deadline":wait.deadline.to_rfc3339_opts(chrono::SecondsFormat::AutoSi,true)})
}
