//! Restart inventory. Nothing here consumes a notice, claims activity or authorizes delivery.
// No runtime entry point until ownership and supervision are settled.
#[allow(dead_code)]
pub(super) mod notification;
mod report;
pub(in crate::watch) use report::Assessment;
pub(crate) use report::Report;

use super::{
    observe::history::{self, Failure, History, Timer},
    storage::digest,
    work::{Obligations, Work},
};
use crate::{
    Repository,
    discussion::{Discussion, Status},
    heartbeat::Block,
    live::roster::Roster,
    reply::{Book, Question},
};
use chrono::{DateTime, Utc};
use eigin_weaver::{Attempts, Cause, Delivery, Duty, Snapshot, State};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Lane {
    Follow,
    Goals,
    Inbox,
    Decision,
    Question,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Summary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Report>,
    pub lane: Option<Lane>,
    pub reference: String,
    pub action: String,
    pub defer: String,
    pub remaining: usize,
}

fn valid_reason(reason: &str) -> bool {
    matches!(
        reason,
        "hold"
            | "reconcile worker review"
            | "manual review only"
            | "unknown delivery"
            | "human blocker"
            | "Inbox or blocker unavailable"
            | "Goals unavailable"
            | "reconcile Goals"
            | "Goals identity unverified"
            | "track unavailable"
            | "changing evidence"
            | "participant binding changed"
            | "assignment binding unverified"
            | "budget exhausted"
            | "unknown budget"
            | "await timer deadline"
    ) || history::valid_reason(reason)
}

impl Summary {
    pub(super) fn reconcile_review(&mut self) {
        if !self.defer.is_empty() {
            self.defer.push_str("; ");
        }
        self.defer.push_str("reconcile worker review");
        if matches!(self.delivery, Some(Report::Reported(_))) {
            self.delivery = Some(Report::Unavailable);
        }
    }

    pub fn valid(&self) -> bool {
        self.remaining < usize::MAX
            && self.valid_reference()
            && matches!(
                self.action.as_str(),
                "review worker result"
                    | "reconcile worker review"
                    | "review saved notice"
                    | "review overdue wait"
                    | "held"
                    | "reconcile delivery"
                    | "review queued response"
                    | "reconcile request"
                    | "review saved answer"
                    | "human blocker"
                    | "await human decision"
                    | "await answer"
                    | "manual review only"
                    | "before enrollment cutoff"
                    | "submitted awaiting receipt"
                    | "unknown budget"
                    | "budget exhausted"
                    | "local inventory checked"
                    | "already notified"
                    | "review request"
            )
            && (self.defer.is_empty() || self.defer.split("; ").all(valid_reason))
    }

    fn valid_reference(&self) -> bool {
        let Some(lane) = self.lane else {
            return self.reference.is_empty() && self.remaining == 0;
        };
        let hash = if lane == Lane::Goals {
            self.reference.as_str()
        } else {
            let Some((hash, rev)) = self.reference.split_once('@') else {
                return false;
            };
            if !rev.parse::<u64>().is_ok_and(|r| r > 0) {
                return false;
            }
            hash
        };
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
    }

    pub fn append_to(&self, line: String, width: u16) -> String {
        let compact = line.replace("Native read-only", "Read-only");
        for extra in self.footer_options() {
            for base in [&line, &compact] {
                if base.chars().count() + extra.chars().count() + 3 <= usize::from(width) {
                    return format!("{base} · {extra}");
                }
            }
        }
        line
    }

    fn compact_action(&self, lane: Lane) -> String {
        match self.action.as_str() {
            "review queued response" => "Review Goals".into(),
            "review saved answer" => "Review Inbox".into(),
            "review saved notice" => "Review notice".into(),
            "review overdue wait" | "review worker result" => {
                self.action.replacen("review", "Review", 1)
            }
            other => format!("{lane:?}: {other}"),
        }
    }

    /// Prefer the reason for waiting over an opaque ID on a constrained footer.
    fn footer_options(&self) -> Vec<String> {
        let Some(lane) = self.lane else {
            return if self.defer.is_empty() {
                vec![]
            } else {
                vec![self.defer.clone()]
            };
        };
        let action = self.compact_action(lane);
        let mut options = vec![self.line()];
        if !self.defer.is_empty() {
            options.push(format!("{action} · {}", self.defer));
            options.push(format!("{lane:?}: {}", self.defer));
        }
        options.push(action);
        options.push(format!("+{}", self.remaining + 1));
        options
    }

    pub fn line(&self) -> String {
        let mut line = match self.lane {
            Some(l) => format!("{l:?} {} {}", self.reference, self.action),
            None => self.action.clone(),
        };
        if self.remaining > 0 {
            line.push_str(&format!(" +{}", self.remaining));
        }
        if !self.defer.is_empty() {
            line.push_str(&format!("; defer: {}", self.defer));
        }
        line
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    Reconcile,
    Result,
    Review,
    Deferred,
    Handled,
}

struct Item {
    lane: Lane,
    reference: String,
    action: &'static str,
    detail: String,
    priority: Priority,
    defer: Option<&'static str>,
}

impl Item {
    fn new(lane: Lane, reference: String, (action, priority): (&'static str, Priority)) -> Self {
        Self {
            lane,
            reference,
            action,
            priority,
            defer: None,
            detail: String::new(),
        }
    }
}

#[derive(Default)]
struct Inventory {
    items: Vec<Item>,
    gates: Vec<&'static str>,
}

/// Compare the evidence, including inputs which do not change the displayed decision.
#[derive(PartialEq)]
struct Inputs {
    state: Option<Vec<u8>>,
    replies: Option<Vec<u8>>,
    blocker: Option<Option<Block>>,
    discussion: Option<Discussion>,
    history: Result<History, Failure>,
    bindings: Option<[u8; 32]>,
}

pub(super) struct Reading {
    inputs: Inputs,
    pub(super) state: Option<Snapshot>,
    book: Option<Book>,
}

impl Reading {
    /// Compare the final inventory with the evidence used before sampling participants.
    pub(super) fn finish(
        self,
        repo: &Repository,
        owner: Option<&Roster>,
        sample: i64,
    ) -> (Summary, bool) {
        let (inventory, report) =
            checked_inventory(repo, owner, self, || Self::selected(repo, owner));
        checked_summary(inventory, report, sample)
    }

    pub(super) fn matches(&self, roster: &Roster) -> bool {
        self.inputs.bindings == Some(roster.digest())
    }

    /// Refresh only the task bytes; all other sampled inputs still have to match.
    pub(super) fn recorded(&mut self, state: Snapshot) -> anyhow::Result<()> {
        self.inputs.state = Some(serde_json::to_vec(&state)?);
        self.state = Some(state);
        Ok(())
    }

    pub(super) fn unchanged(&self, other: &Self) -> bool {
        self.inputs == other.inputs
    }

    pub(super) fn work(&self) -> Option<Work> {
        let after = match &self.inputs.history {
            Ok(h) if !h.matches_revision(self.follow_revision()) => return None,
            Ok(h) if !h.unresolved_delivery() => Some(h.after),
            Ok(_) | Err(Failure::WakeConflict { .. }) => {
                let mut work = Work::default();
                work.gate = Some("paused");
                return Some(work);
            }
            Err(Failure::Unverified("enrollment missing")) => None,
            Err(Failure::Unverified(_)) => return None,
        };
        let obligations = Obligations {
            state: self.state.as_ref(),
            book: self.book.as_ref()?,
            discussion: self.inputs.discussion.as_ref()?,
            blocked: self.inputs.blocker.as_ref()?.is_some(),
        };
        Work::evaluate(obligations, after).ok()
    }

    fn follow_revision(&self) -> Option<u64> {
        self.state
            .as_ref()
            .and_then(|s| {
                s.duties
                    .iter()
                    .find(|d| d.id == "self-host-585" && d.owner == "Ops")
            })
            .map(Duty::revision)
    }

    fn gate(&self, now: DateTime<Utc>) -> Option<&'static str> {
        match &self.inputs.history {
            Err(failure) => Some(failure.reason()),
            Ok(h) => h.gate(
                self.follow_revision(),
                now.timestamp_millis() as f64 / 1000.,
            ),
        }
    }

    fn read(repo: &Repository) -> Self {
        Self::selected(repo, None)
    }

    pub(super) fn selected(repo: &Repository, owner: Option<&Roster>) -> Self {
        let state = repo.load().ok().flatten().filter(|s| {
            owner.is_none_or(|r| r.track == s.track) && repo.check_track(&s.track).is_ok()
        });
        // Goals and historical delivery records belong only to the original track.
        let legacy = state.as_ref().is_some_and(|s| s.track == "weaver");
        let book = Book::load(repo).ok();
        let blocker = state
            .as_ref()
            .zip(book.as_ref())
            .and_then(|(s, b)| Block::current(repo, s, b).ok());
        let mut roster = state
            .as_ref()
            .and_then(|s| Roster::for_selection(repo, s).ok());
        let mut history = if legacy {
            history::load(repo, roster.as_ref())
        } else {
            Err("enrollment missing".into())
        };
        if let (Ok(h), Some(state)) = (&history, &state) {
            let aligned = roster
                .as_mut()
                .is_some_and(|r| h.matches(r) && r.bind(state).is_ok());
            if !aligned {
                history = Err("assignment binding unverified".into());
            }
        }
        let inputs = Inputs {
            state: state.as_ref().and_then(|s| serde_json::to_vec(s).ok()),
            replies: book.as_ref().and_then(|b| b.snapshot_bytes().ok()),
            blocker,
            discussion: if legacy {
                Discussion::load(repo).ok()
            } else {
                Some(Discussion::default())
            },
            history,
            bindings: roster.map(|r| r.digest()),
        };
        Self {
            inputs,
            state,
            book,
        }
    }
}

fn track_hold(track: &str, d: &Duty) -> bool {
    matches!(d.state, State::Held { .. })
        && ((track == "weaver" && d.id == "self-host-585")
            || Question::from_duty(track, d).is_none())
}

fn budget(d: &Duty) -> Option<&'static str> {
    match d.attempts {
        Attempts::Unknown => Some("unknown budget"),
        Attempts::Remaining(0) => Some("budget exhausted"),
        _ => None,
    }
}

fn duty_ref(d: &Duty) -> String {
    format!("{}@{}", digest(d.id.as_bytes()), d.revision())
}

fn details(d: &Duty) -> String {
    let mut parts = vec![];
    if let Attempts::Remaining(n) = d.attempts {
        parts.push(format!("remaining {n}"));
    }
    parts.extend(budget(d).map(String::from));
    if let Some(last) = d.progress.as_ref().and_then(|p| p.last.as_ref()) {
        parts.push(format!("disposed revision {}", last.revision));
    }
    if let Some(n) = d.progress.as_ref().and_then(|p| p.pending.as_ref()) {
        parts.push(
            match n.cause {
                Cause::Event => "event",
                Cause::Deadline => "deadline",
            }
            .into(),
        );
        if n.reminded.is_some() {
            parts.push("locally reminded".into());
        }
    }
    parts.join(" ")
}

struct Evaluation<'a> {
    track: &'a str,
    history: Option<&'a History>,
    roster: Option<&'a Roster>,
    now: DateTime<Utc>,
}

impl Evaluation<'_> {
    fn reply(&self, d: &Duty, q: &Question, id: &str) -> (&'static str, Priority) {
        if !q.decision() {
            return ("manual review only", Priority::Deferred);
        }
        match self.history {
            Some(h) if q.revision <= h.after => ("before enrollment cutoff", Priority::Handled),
            Some(h) if h.submitted(id, true) => ("submitted awaiting receipt", Priority::Handled),
            _ => match budget(d) {
                Some(reason) => (reason, Priority::Deferred),
                None => ("review saved answer", Priority::Review),
            },
        }
    }

    fn question(&self, d: &Duty, book: &Book, block: Option<&Block>) -> Option<Item> {
        let q = Question::from_duty(self.track, d)?;
        if let Some(id) = book.answer_id(&q) {
            return (!book.acknowledged(&q)).then(|| {
                Item::new(
                    Lane::Inbox,
                    format!("{id}@{}", q.revision),
                    self.reply(d, &q, id),
                )
            });
        }
        let (lane, what) = if block.is_some_and(|b| b.target == q) {
            (Lane::Decision, ("human blocker", Priority::Reconcile))
        } else if q.question.starts_with("Daniel decision:") {
            (Lane::Decision, ("await human decision", Priority::Deferred))
        } else {
            (Lane::Question, ("await answer", Priority::Deferred))
        };
        Some(Item::new(lane, duty_ref(d), what))
    }

    fn follow(&self, d: &Duty, observed: bool) -> Option<Item> {
        let outcome = match &d.state {
            _ if matches!(d.delivery, Delivery::Unknown) => {
                ("reconcile delivery", Priority::Reconcile)
            }
            State::Held { .. } => ("held", Priority::Deferred),
            State::Waiting(_) if self.roster.is_some_and(|r| r.finished(d)) => {
                ("review worker result", Priority::Result)
            }
            State::Waiting(_)
                if observed && !d.progress.as_ref().is_some_and(|p| p.pending.is_some()) =>
            {
                ("reconcile worker review", Priority::Reconcile)
            }
            State::Waiting(w) => return self.reminder(d, w),
            _ => return None,
        };
        Some(Item::new(Lane::Follow, duty_ref(d), outcome))
    }

    fn reminder(&self, d: &Duty, wait: &eigin_weaver::Wait) -> Option<Item> {
        let action = if d.progress.as_ref().is_some_and(|p| p.pending.is_some()) {
            "review saved notice"
        } else if self.now >= wait.deadline {
            "review overdue wait"
        } else {
            return None;
        };
        let mut item = Item::new(Lane::Follow, duty_ref(d), (action, Priority::Deferred));
        item.defer = budget(d);
        let ops =
            (self.track, d.id.as_str(), d.owner.as_str()) == ("weaver", "self-host-585", "Ops");
        if self.track != "weaver" && d.owner == "Ops" {
            item.defer = Some("manual review only");
        }
        if ops && wait.event == "Weaver Ops: next check" {
            self.check_timer(d, wait, &mut item);
        }
        Some(item)
    }

    fn check_timer(&self, d: &Duty, wait: &eigin_weaver::Wait, item: &mut Item) {
        let Some(h) = self.history else { return };
        match h.timer(d, wait) {
            Timer::Due if self.now < wait.deadline => item.defer = Some("await timer deadline"),
            Timer::Due if item.defer.is_none() => item.priority = Priority::Review,
            Timer::Due => (),
            Timer::Notified => {
                item.action = "already notified";
                item.priority = Priority::Handled;
            }
            Timer::Unverified(reason) => item.defer = Some(reason),
        }
    }
}

impl Inventory {
    fn changed() -> Self {
        Self {
            items: vec![],
            gates: vec!["changing evidence"],
        }
    }

    fn sorted(&mut self) {
        self.gates.sort_unstable();
        self.gates.dedup();
        self.items.sort_by(|a, b| {
            (a.priority, a.lane, &a.reference).cmp(&(b.priority, b.lane, &b.reference))
        });
    }

    fn goals(&mut self, thread: Option<&Discussion>, evaluation: &Evaluation) {
        let Some(thread) = thread else {
            self.gates.push("Goals unavailable");
            return;
        };
        let Some(r) = thread.latest() else { return };
        let reference = digest(r.request.as_bytes());
        let supported = r.request.len() <= 96 && eigin_weaver::validate_id(&r.request).is_ok();
        if r.status == Status::Queued && !supported {
            let mut item = Item::new(
                Lane::Goals,
                reference,
                ("review request", Priority::Deferred),
            );
            item.defer = Some("Goals identity unverified");
            self.items.push(item);
            return;
        }
        let outcome = match r.status {
            Status::Queued
                if evaluation
                    .history
                    .is_some_and(|h| h.submitted(&r.request, false)) =>
            {
                ("submitted awaiting receipt", Priority::Handled)
            }
            Status::Queued => ("review queued response", Priority::Review),
            Status::Uncertain | Status::Unavailable => {
                self.gates.push("reconcile Goals");
                ("reconcile request", Priority::Reconcile)
            }
            _ => return,
        };
        self.items.push(Item::new(Lane::Goals, reference, outcome));
    }

    fn duty(&mut self, d: &Duty, eval: &Evaluation, reading: &Reading) {
        if matches!(d.state, State::Complete) {
            return;
        }
        if matches!(d.delivery, Delivery::Unknown) {
            self.gates.push("unknown delivery");
        }
        if track_hold(eval.track, d) {
            self.gates.push("hold");
        }
        let block = reading.inputs.blocker.as_ref().and_then(Option::as_ref);
        let question = reading
            .book
            .as_ref()
            .and_then(|b| eval.question(d, b, block));
        let observed = reading
            .state
            .as_ref()
            .is_some_and(|s| s.review(&d.id).is_some());
        let follow = eval.follow(d, observed);
        if let Some(mut item) = question {
            if item.lane != Lane::Inbox {
                if let Some(wait) = follow {
                    item.detail = format!("{} {}", wait.action, details(d));
                    item.defer = wait.defer;
                }
                self.items.push(item);
                return;
            }
            self.items.push(item);
        }
        if let Some(mut item) = follow {
            item.detail = details(d);
            self.items.push(item);
        }
    }

    fn evaluate(reading: &Reading, roster: Option<&Roster>) -> Self {
        Self::evaluate_at(reading, roster, Utc::now())
    }

    fn evaluate_at(reading: &Reading, roster: Option<&Roster>, now: DateTime<Utc>) -> Self {
        let mut result = Self::default();
        let inputs = &reading.inputs;
        let eval = Evaluation {
            track: reading.state.as_ref().map_or("", |s| s.track.as_str()),
            history: inputs.history.as_ref().ok(),
            roster,
            now,
        };
        result.goals(inputs.discussion.as_ref(), &eval);
        result.gates.extend(reading.gate(eval.now));
        if matches!(
            inputs.history,
            Err(Failure::WakeConflict { uncertain: true })
        ) {
            result.gates.push("reconcile uncertain delivery");
        }
        if let Some(state) = &reading.state {
            match &inputs.blocker {
                None => result.gates.push("Inbox or blocker unavailable"),
                Some(Some(_)) => result.gates.push("human blocker"),
                _ => (),
            }
            for d in &state.duties {
                result.duty(d, &eval, reading);
            }
        } else {
            result.gates.push("track unavailable");
        }
        result.sorted();
        result
    }

    fn summary(&self) -> Summary {
        let first = self.items.first();
        Summary {
            delivery: None,
            lane: first.map(|i| i.lane),
            reference: first.map(|i| i.reference.clone()).unwrap_or_default(),
            action: first.map_or("local inventory checked", |i| i.action).into(),
            defer: self
                .gates
                .iter()
                .copied()
                .chain(first.and_then(|i| i.defer))
                .collect::<Vec<_>>()
                .join("; "),
            remaining: self.items.len().saturating_sub(1),
        }
    }
}

fn stable_inventory(
    owner: Option<&Roster>,
    first: Reading,
    read: impl FnOnce() -> Reading,
) -> Inventory {
    let valid = owner.filter(|r| first.matches(r));
    let mut result = Inventory::evaluate(&first, valid);
    if first.inputs != read().inputs {
        return Inventory::changed();
    }
    if owner.is_some() && valid.is_none() {
        result.gates.push("participant binding changed");
    }
    result
}

#[cfg(test)]
pub(super) fn summary(repo: &Repository, owner: Option<&Roster>, sample: i64) -> Summary {
    observed_summary(repo, owner, sample, || Reading::selected(repo, owner))
}

#[cfg(test)]
fn observed_summary(
    repo: &Repository,
    owner: Option<&Roster>,
    sample: i64,
    mut read: impl FnMut() -> Reading,
) -> Summary {
    let (inventory, report) = checked_inventory(repo, owner, read(), read);
    checked_summary(inventory, report, sample).0
}

fn checked_inventory(
    repo: &Repository,
    owner: Option<&Roster>,
    first: Reading,
    read: impl FnOnce() -> Reading,
) -> (Inventory, Report) {
    let before = first.report(repo, owner);
    let mut report = Report::Unavailable;
    let inventory = stable_inventory(owner, first, || {
        let second = read();
        let after = second.report(repo, owner);
        if before == after {
            report = after.report;
        }
        second
    });
    (inventory, report)
}

fn checked_summary(inventory: Inventory, report: Report, sample: i64) -> (Summary, bool) {
    let mut summary = inventory.summary();
    let stable = !inventory.gates.contains(&"changing evidence");
    summary.delivery = Some(if !stable {
        Report::Unavailable
    } else if inventory.gates.iter().any(|reason| {
        matches!(
            *reason,
            "unknown delivery" | "reconcile Goals" | "reconcile uncertain delivery"
        )
    }) {
        Report::Reconcile
    } else {
        report
    });
    if !summary.valid_delivery(sample) {
        summary.delivery = Some(Report::Unavailable);
    }
    (summary, stable)
}

pub(crate) fn print(repo: &Repository) -> anyhow::Result<()> {
    let result = stable_inventory(None, Reading::read(repo), || Reading::read(repo));
    println!("Read-only · no sends · live activity unverified");
    if !result.gates.is_empty() {
        println!("Defer: {}", result.gates.join("; "));
    }
    if result.items.is_empty() && !result.gates.is_empty() {
        println!("No verified local references; history unresolved");
        return Ok(());
    }
    println!("Local inventory: {}", result.items.len());
    for (index, i) in result.items.into_iter().enumerate() {
        let marker = if !result.gates.is_empty() || i.priority >= Priority::Deferred {
            "Local"
        } else if index == 0 {
            "First"
        } else {
            "Also"
        };
        println!(
            "{marker}: {:?} {} {} {}{}",
            i.lane,
            i.reference,
            i.action,
            i.detail,
            i.defer.map_or(String::new(), |r| format!("; defer: {r}"))
        );
    }
    Ok(())
}

/// Evaluate an isolated owner snapshot without consulting delivery history.
#[cfg(test)]
pub(crate) fn fixture_summary(
    repo: &Repository,
    state: Snapshot,
    roster: Option<&Roster>,
) -> Summary {
    let reading = Reading {
        inputs: Inputs {
            state: None,
            replies: None,
            blocker: Some(None),
            discussion: Some(Discussion::default()),
            history: Err("enrollment missing".into()),
            bindings: roster.map(Roster::digest),
        },
        state: Some(state),
        book: Book::load(repo).ok(),
    };
    Inventory::evaluate(&reading, roster).summary()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_bindings_invalidate_otherwise_identical_inventory() {
        let mut generation = 0u8;
        let mut read = || {
            generation += 1;
            Reading {
                inputs: Inputs {
                    state: None,
                    replies: None,
                    blocker: None,
                    discussion: None,
                    history: Err("enrollment missing".into()),
                    bindings: Some([generation; 32]),
                },
                state: None,
                book: None,
            }
        };
        let result = stable_inventory(None, read(), read);
        assert_eq!(result.summary().defer, "changing evidence");
    }
}
