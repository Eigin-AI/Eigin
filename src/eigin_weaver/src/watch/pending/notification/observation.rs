//! Verify participant and editor samples and track uninterrupted idle time in memory.
use super::{Evidence, Recording, Source, Witness};
use crate::watch::{
    self, Activity,
    clock::{Episode, Proof, Time},
    observe::history::History,
};
use crate::{Repository, live::roster::Roster};
use anyhow::{Context, Result, ensure};

pub(super) struct Sample {
    pub started: Time,
    pub first: Time,
    last: Time,
    pub editor: Option<Time>,
}

fn fresh(now: Time, at: Time) -> bool {
    now.at_or_after(at) && now.follows(at) && now.gap_ms(at) < 4000
}

impl Sample {
    pub fn verify(&self, now: Time) -> Result<()> {
        ensure!(self.last.follows(self.first), "participant time changed");
        for at in [self.first, self.last] {
            ensure!(fresh(now, at), "stale participants");
        }
        ensure!(self.editor.is_none_or(|at| fresh(now, at)), "stale editor");
        Ok(())
    }

    fn closes_in_order(&self) -> bool {
        self.last.at_or_after(self.first) && self.editor.is_none_or(|at| self.last.at_or_after(at))
    }

    fn editor(source: &impl Source, roster: &Roster) -> Result<Time> {
        let (at, editor) = source.ops_editor(roster.ops_pane())?;
        ensure!(
            editor.len() <= 16384 && watch::blank(&watch::footer(&editor)?),
            "editor unavailable"
        );
        Ok(at)
    }

    pub fn observe(
        repo: &Repository,
        source: &impl Source,
        roster: &mut Roster,
        history: &History,
    ) -> Result<(Activity, Self)> {
        let started = source.now();
        let (first, rows) = source.participants()?;
        history.participants(&rows)?;
        ensure!(
            rows.iter().all(|row| row["permission_pending"] == false),
            "permission unknown or pending"
        );
        let activity = roster.observe_rows(&repo.root, &rows)?;
        if activity == Activity::Working {
            ensure!(first.at_or_after(started), "unverified uptake");
        }
        let editor = if matches!(activity, Activity::Idle(_)) {
            Some(Self::editor(source, roster)?)
        } else {
            None
        };
        let (last, current) = source.participants()?;
        let sample = Self {
            started,
            first,
            last,
            editor,
        };
        ensure!(
            rows == current && sample.closes_in_order(),
            "participants changed"
        );
        Ok((activity, sample))
    }
}

#[derive(Default)]
pub(super) struct Continuity {
    episode: Option<Episode>,
    previous: Option<(Evidence, Witness, Sample)>,
}

impl Continuity {
    pub fn remember(&mut self, recording: Recording<impl Source>, sample: Sample) {
        if sample.first.at_or_after(sample.started) {
            self.previous = Some((recording.initial, recording.book, sample));
        }
    }

    fn continues(&self, recording: &Recording<impl Source>, sample: &Sample) -> bool {
        let Some((evidence, book, last)) = &self.previous else {
            return false;
        };
        evidence == &recording.initial && book == &recording.book && continuous(last, sample)
    }

    pub fn proof(
        &mut self,
        recording: &Recording<impl Source>,
        sample: &Sample,
        focus: bool,
    ) -> Result<Option<Proof>> {
        let editor = sample.editor.context("missing idle editor")?;
        ensure!(editor.at_or_after(sample.first), "cached idle editor");
        if !self.continues(recording, sample) {
            self.episode = None;
        } else if self
            .previous
            .as_ref()
            .is_some_and(|(_, _, last)| sample.first.wall == last.first.wall)
        {
            return Ok(None);
        }
        if !sample.first.at_or_after(sample.started) {
            self.episode = None;
            return Ok(None);
        }
        // Credit only the interval between a complete first sample and the final probe's start.
        let at = if self.episode.is_none() {
            sample.last
        } else {
            sample.first
        };
        let proof = Episode::sample(&mut self.episode, at, focus);
        Ok((proof.elapsed_ms >= 60000 && proof.through - proof.from >= 60000).then_some(proof))
    }
}

fn continuous(previous: &Sample, current: &Sample) -> bool {
    current.first.follows(previous.first)
        && current.last.follows(previous.last)
        && current
            .editor
            .zip(previous.editor)
            .is_some_and(|(now, last)| now.follows(last))
}
