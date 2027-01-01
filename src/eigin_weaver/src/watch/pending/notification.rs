//! Rehearse one notification against a stable inventory and isolated recording witness.
//!
//! Operational handoff requires exclusive sender ownership and supervision that stops
//! delivery on lost coverage. For rollback, stop the owner and reconcile outstanding
//! reservations and submissions before restoring the previous sender. Recording evidence
//! grants no ownership or delivery authority.
mod delivery;
#[cfg(test)]
mod notification_rehearsal;
mod witness;
use delivery::{HeldLock, Locks, Reservation};

use super::{Inputs, Inventory, Lane, Priority, Reading, Timer, duty_ref};
use crate::{
    Repository,
    live::roster::Roster,
    watch::{
        self, Activity, Status,
        clock::Time,
        confirmation::Confirmation,
        foreground::Track,
        work::{Wake, Work},
    },
};
use anyhow::{Context, Result, ensure};
use eigin_weaver::{Attempts, State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs::File, time::Instant};
use witness::Witness;

/// Content-free recording reference, in inventory priority order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::watch) enum Signal {
    Result(String),
    Check(String),
    Goals(String),
    Inbox(String),
    Idle,
}

/// Successful sample, with the reason for recording or waiting.
#[derive(Debug, PartialEq)]
pub(in crate::watch) enum Outcome {
    Recorded(Signal),
    ObservingIdle,
    OpsWorking,
}

/// Fresh participant metadata and a single read-only Ops editor probe.
pub(in crate::watch) trait Source {
    fn now(&self) -> Time;
    fn participants(&self) -> Result<(Time, Vec<Value>)>;
    fn ops_editor(&self, pane: &str) -> Result<(Time, Vec<u8>)>;
}

#[derive(PartialEq)]
struct Evidence {
    inputs: Inputs,
    workers: [u8; 32],
    activity: Activity,
    work: Work,
    candidates: Vec<Signal>,
    pending: bool,
}

struct Sample {
    first: Time,
    last: Time,
    editor: Option<Time>,
}

impl Sample {
    fn verify(&self, now: Time) -> Result<()> {
        ensure!(self.last.follows(self.first), "participant time changed");
        for at in [self.first, self.last] {
            ensure!(
                now.follows(at) && now.gap_ms(at) < 4000,
                "stale participants"
            );
        }
        if let Some(at) = self.editor {
            ensure!(now.follows(at) && now.gap_ms(at) < 4000, "stale editor");
        }
        Ok(())
    }

    fn editor(source: &impl Source, roster: &Roster) -> Result<Time> {
        let (at, editor) = source.ops_editor(roster.ops_pane())?;
        ensure!(
            editor.len() <= 16384 && watch::blank(&watch::footer(&editor)?),
            "editor unavailable"
        );
        Ok(at)
    }

    fn observe(
        repo: &Repository,
        source: &impl Source,
        roster: &mut Roster,
        history: &super::History,
    ) -> Result<(Activity, Self)> {
        let (first, rows) = source.participants()?;
        history.participants(&rows)?;
        let activity = roster.observe_rows(&repo.root, &rows)?;
        let editor = if matches!(activity, Activity::Idle(_)) {
            Some(Self::editor(source, roster)?)
        } else {
            None
        };
        let (last, current) = source.participants()?;
        ensure!(rows == current, "participants changed");
        Ok((
            activity,
            Self {
                first,
                last,
                editor,
            },
        ))
    }
}

fn check_timer(
    state: &eigin_weaver::Snapshot,
    history: &super::History,
    inventory: &mut Inventory,
) -> Result<()> {
    // A due check is keyed by revision. It never uses the local reminder budget.
    let duty = state
        .duties
        .iter()
        .find(|d| d.id == "self-host-585")
        .context("missing Ops duty")?;
    let State::Waiting(wait) = &duty.state else {
        anyhow::bail!("missing timer")
    };
    match history.timer(duty, wait) {
        Timer::Unverified(why) => anyhow::bail!(why),
        Timer::Notified => return Ok(()),
        Timer::Due => (),
    }
    if wait.deadline > chrono::Utc::now() || !matches!(duty.attempts, Attempts::Remaining(0)) {
        return Ok(());
    }
    let reference = duty_ref(duty);
    if let Some(item) = inventory
        .items
        .iter_mut()
        .find(|i| i.lane == Lane::Follow && i.reference == reference)
    {
        item.priority = Priority::Review;
        inventory.sorted();
    }
    Ok(())
}

// Work admits only a current, unacknowledged, above-cutoff answer with known credit.
fn pickup(work: &Work, reference: &str) -> bool {
    work.queue.iter().any(
        |wake| matches!(wake,Wake::Inbox{id,revision} if format!("{id}@{revision}")==reference),
    )
}

fn signals(inventory: &Inventory, work: &Work) -> Vec<Signal> {
    inventory
        .items
        .iter()
        .filter_map(|i| {
            let id = i.reference.clone();
            match (i.priority, i.lane) {
                (Priority::Result, Lane::Follow) => Some(Signal::Result(id)),
                (Priority::Review, Lane::Follow) => Some(Signal::Check(id)),
                (Priority::Review, Lane::Goals) => Some(Signal::Goals(id)),
                (Priority::Review | Priority::Deferred, Lane::Inbox) if pickup(work, &id) => {
                    Some(Signal::Inbox(id))
                }
                _ => None,
            }
        })
        .collect()
}

impl Evidence {
    fn blocks_idle(roster: &Roster, work: &Work, inventory: &Inventory) -> bool {
        roster.review()
            || work.pending
            || !work.queue.is_empty()
            || inventory
                .items
                .iter()
                .any(|i| i.lane == Lane::Follow && i.priority == Priority::Deferred)
    }

    fn read(
        repo: &Repository,
        source: &impl Source,
        reservation: Option<&Reservation>,
    ) -> Result<(Self, Sample)> {
        let read = || -> Result<Reading> {
            let mut reading = Reading::read(repo);
            if let Some(r) = reservation {
                r.verify(&mut reading)?;
            }
            Ok(reading)
        };
        let reading = read()?;
        let state = reading.state.as_ref().context("track unavailable")?;
        let history = reading
            .inputs
            .history
            .as_ref()
            .map_err(|why| anyhow::anyhow!(why.reason()))?;
        let mut roster = Roster::load(repo)?;
        ensure!(history.matches(&roster), "binding changed");
        roster.bind(state)?;
        let workers = roster.result_binding()?;
        let (activity, sample) = Sample::observe(repo, source, &mut roster, history)?;
        let work = Work::from_snapshot(repo, Some(state), history.after)?;
        let wall = chrono::DateTime::from_timestamp_millis(source.now().wall)
            .context("invalid observation time")?;
        let mut inventory = Inventory::evaluate_at(&reading, Some(&roster), wall);
        if let Some(reason) = inventory.gates.first().copied().or(work.gate) {
            anyhow::bail!(reason)
        }
        if work.ops_timer {
            check_timer(state, history, &mut inventory)?;
        }
        let candidates = signals(&inventory, &work);
        ensure!(reading.inputs == read()?.inputs, "changing evidence");
        let pending = Self::blocks_idle(&roster, &work, &inventory);
        Ok((
            Self {
                workers,
                inputs: reading.inputs,
                activity,
                work,
                candidates,
                pending,
            },
            sample,
        ))
    }
}

struct Recording<'a, S> {
    run: Rehearsal<'a, S>,
    initial: Evidence,
    book: Witness,
    locks: Locks<'a>,
}

impl<'a, S: Source> Recording<'a, S> {
    fn observe(
        run: Rehearsal<'a, S>,
        held: Option<&'a dyn HeldLock>,
    ) -> Result<(Self, Sample, Time)> {
        let Rehearsal { repo, dir, source } = run;
        let locks = Locks::acquire(&run, held)?;
        let start = source.now();
        let (initial, sample) = Evidence::read(repo, source, None)?;
        let now = source.now();
        ensure!(
            now.follows(start) && now.gap_ms(start) < 4000,
            "stale observation"
        );
        let history = initial.inputs.history.as_ref().expect("verified history");
        let book = Witness::read(dir, history.enrollment(), initial.workers)?;
        book.check_messages(history)?;
        locks.verify()?;
        sample.verify(source.now())?;
        Ok((
            Self {
                run,
                initial,
                book,
                locks,
            },
            sample,
            now,
        ))
    }

    fn confirm(
        &self,
        confirmation: Confirmation,
        reservation: Option<&Reservation>,
    ) -> Result<Time> {
        let (current, sample) = Evidence::read(self.run.repo, self.run.source, reservation)?;
        ensure!(self.initial == current, "evidence changed");
        self.book.verify(self.run.dir)?;
        self.locks.verify()?;
        let now = self.run.source.now();
        sample.verify(now)?;
        confirmation.timing(now, Instant::now())?;
        Ok(now)
    }

    fn submit(
        mut self,
        signal: &Signal,
        before: Time,
        record: impl FnOnce(&Signal) -> Result<()>,
    ) -> Result<()> {
        let reservation = Reservation::reserve(&mut self.locks, &self.initial, signal)?;
        self.book
            .reserve(&mut self.locks, signal.clone(), before.wall)?;
        self.confirm(Confirmation::new(before, true, true), reservation.as_ref())?;
        record(signal)?;
        let recorded = self.run.source.now();
        ensure!(recorded.wall >= before.wall, "clock changed");
        self.book.verify(self.run.dir)?;
        self.locks.verify()?;
        if let Some(r) = reservation {
            let mut current = Reading::read(self.run.repo);
            r.verify(&mut current)?;
            ensure!(
                self.initial.inputs == current.inputs,
                "evidence changed after recording"
            );
            r.submit(&mut self.locks, recorded.wall)?;
        }
        self.book.confirm(&mut self.locks, recorded.wall)
    }
}

/// Paired observation inputs and isolated recording directory for one run.
pub(in crate::watch) struct Rehearsal<'a, S> {
    pub repo: &'a Repository,
    pub dir: &'a File,
    pub source: &'a S,
}

/// In-memory continuity for one observer. Restart discards idle credit.
#[derive(Default)]
pub(in crate::watch) struct Transaction {
    track: Track,
    previous: Option<Inputs>,
}

impl Transaction {
    fn idle_ready(&mut self, inputs: &Inputs, focus: bool, sample: &Sample) -> bool {
        if self.previous.as_ref() != Some(inputs) {
            self.track = Track::default();
        }
        // Polling a cached participant list cannot extend the observed idle interval.
        self.track.observe(Activity::Idle(focus), sample.first) == Status::Minute
    }

    /// Serialize a single recording attempt against the isolated witness.
    pub(in crate::watch) fn cycle(
        &mut self,
        run: Rehearsal<impl Source>,
        record: impl FnOnce(&Signal) -> Result<()>,
    ) -> Result<Outcome> {
        self.checked_cycle(run, (None, || Ok(())), record)
    }

    fn checked_cycle(
        &mut self,
        run: Rehearsal<impl Source>,
        (held, before_reserve): (Option<&dyn HeldLock>, impl FnOnce() -> Result<()>),
        record: impl FnOnce(&Signal) -> Result<()>,
    ) -> Result<Outcome> {
        // Keep idle credit only after a fully verified, uninterrupted sample.
        let mut prior = std::mem::take(self);
        let (mut recording, sample, now) = Recording::observe(run, held)?;
        let initial = &recording.initial;
        if initial.activity == Activity::Working {
            recording.book.uptake(
                &mut recording.locks,
                sample.first.wall.min(sample.last.wall),
            )?;
            return Ok(Outcome::OpsWorking);
        }
        let Activity::Idle(focus) = initial.activity else {
            anyhow::bail!("participant busy")
        };
        recording.book.gate(now.wall)?;
        let winner = initial
            .candidates
            .iter()
            .find(|s| !recording.book.contains(s));
        let signal = if let Some(signal) = winner {
            signal.clone()
        } else {
            ensure!(!initial.pending, "pending review");
            if !prior.idle_ready(&initial.inputs, focus, &sample) {
                prior.previous = Some(recording.initial.inputs);
                *self = prior;
                return Ok(Outcome::ObservingIdle);
            }
            Signal::Idle
        };
        let before = recording.confirm(Confirmation::new(now, true, false), None)?;
        before_reserve()?;
        recording.book.verify(recording.run.dir)?;
        recording.locks.verify()?;
        recording
            .submit(&signal, before, record)
            .context("reconcile uncertain delivery")?;
        Ok(Outcome::Recorded(signal))
    }
}
