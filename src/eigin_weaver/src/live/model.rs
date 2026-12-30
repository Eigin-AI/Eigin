mod finished;

use super::{plan::Track, workers::Workers};
use crate::local::Repository;
use chrono::Utc;
use crossterm::event::KeyCode;
use eigin_weaver::{Duty, Snapshot, State, Status};
use std::{collections::HashMap, path::Path};

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub(super) enum Page {
    Tracks,
    #[default]
    Overview,
    Finished,
    Result,
    Task,
    Details,
    Direction,
    Plan,
    Outcomes,
    Goal,
}

pub(super) struct Task {
    pub number: usize,
    pub duty: Duty,
    pub status: Status,
}

impl Task {
    pub fn notice(&self) -> Option<&eigin_weaver::Notice> {
        self.duty.progress.as_ref()?.pending.as_ref()
    }

    // Only an explicit operator marker distinguishes human input from a general pause.
    pub fn input(&self) -> Option<&str> {
        let State::Held { reason, .. } = &self.duty.state else {
            return None;
        };
        reason
            .strip_prefix("Needs input:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn label(&self) -> &'static str {
        match self.status {
            Status::Held if self.input().is_some() => "Needs input",
            Status::Held => "Paused",
            Status::Waiting => "Waiting",
            Status::Overdue => "Overdue",
            Status::Active => "Active",
            Status::Complete => "Complete",
        }
    }
}

#[derive(Default)]
pub(super) struct Model {
    pub direction: super::direction::Direction,
    pub tracks: Vec<Track>,
    pub local: Option<String>,
    pub error: Option<&'static str>,
    pub browsing: Option<String>,
    pub tasks: Vec<Task>,
    pub finished: finished::Finished,
    pub selected: Option<usize>,
    pub milestone: usize,
    pub page: Page,
    pub scroll: u16,
    goal_from: Page,
    pub workers: Workers,
    next_number: usize,
    numbers: HashMap<String, usize>,
    started: bool,
    pub unavailable: bool,
}

impl Model {
    pub fn refresh(&mut self, repo: &Repository, path: Option<&Path>) {
        if self.page == Page::Direction {
            self.direction.refresh(repo);
        }
        let milestone = self
            .milestones()
            .get(self.milestone)
            .map(|item| item.id.clone());
        let catalog = repo.track_ids();
        self.error = catalog.is_err().then_some("Track directory unavailable");
        self.tracks = catalog
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| Track::read(repo, id))
            .collect();
        self.restore_milestone(milestone);
        let Ok(snapshot) = repo.load() else {
            self.unavailable();
            return;
        };
        self.unavailable = false;
        self.update(snapshot);
        let pins = path
            .zip(self.local.as_deref())
            .map(|(path, track)| {
                super::workers::pins(&repo.operator_file(path)?, &repo.common, track)
            })
            .transpose();
        let ids = self.tasks.iter().map(|t| t.duty.id.as_str()).collect();
        self.workers.refresh(pins, &ids);
    }

    fn unavailable(&mut self) {
        self.unavailable = true;
        self.error = Some("Cannot read local state");
        self.workers = Workers::default();
        self.tasks.clear();
        self.finished = Default::default();
        self.selected = None;
        if !self.started {
            self.started = true;
            self.browsing = self.tracks.first().map(|t| t.id.clone());
            self.open(Page::Tracks);
        } else if matches!(
            self.page,
            Page::Task | Page::Details | Page::Finished | Page::Result
        ) {
            self.open(Page::Overview);
        }
    }

    fn restore_milestone(&mut self, old: Option<String>) {
        let index = self
            .milestones()
            .iter()
            .position(|m| Some(&m.id) == old.as_ref());
        if index.is_none() && self.page == Page::Outcomes {
            self.open(Page::Plan);
        }
        self.milestone = index.unwrap_or(0);
    }

    pub(super) fn update(&mut self, snapshot: Option<Snapshot>) {
        let local = snapshot.as_ref().map(|s| s.track.clone());
        let changed = local != self.local;
        self.sync_track(local, changed);
        if self.browsing.is_none() {
            self.browsing = self.tracks.first().map(|t| t.id.clone());
        }
        let revision = self.task().map(|t| t.duty.revision());
        let old = self.task().map(|t| t.duty.id.clone());
        self.replace_tasks(snapshot);
        self.selected = if changed {
            self.first_task()
        } else {
            old.and_then(|id| self.tasks.iter().position(|t| t.duty.id == id))
        };
        self.restore_task_page(revision);
        self.milestone = self
            .milestone
            .min(self.milestones().len().saturating_sub(1));
    }

    fn restore_task_page(&mut self, revision: Option<u64>) {
        match (self.page, self.selected) {
            (Page::Task | Page::Details, None) => self.open(Page::Overview),
            (Page::Details, Some(_)) if self.task().map(|t| t.duty.revision()) != revision => {
                self.scroll = 0;
            }
            _ => (),
        }
    }

    fn sync_track(&mut self, local: Option<String>, changed: bool) {
        let reading_plan = matches!(
            self.page,
            Page::Direction | Page::Plan | Page::Outcomes | Page::Goal
        );
        if self.started && !changed {
            return;
        }
        self.workers = Workers::default();
        self.tasks.clear();
        if changed {
            self.finished = Default::default();
            self.next_number = 0;
            self.numbers.clear();
        }
        self.local = local;
        if !reading_plan {
            self.milestone = 0;
            self.browsing = self
                .local
                .clone()
                .or_else(|| self.tracks.first().map(|t| t.id.clone()));
            self.open(if self.local.is_some() {
                Page::Overview
            } else {
                Page::Tracks
            });
        }
        self.started = true;
    }

    fn replace_tasks(&mut self, snapshot: Option<Snapshot>) {
        self.tasks.clear();
        let mut completed = Vec::new();
        let now = Utc::now();
        for duty in snapshot.into_iter().flat_map(|s| s.duties) {
            let status = duty.status(now);
            if status == Status::Complete {
                completed.push(duty);
                continue;
            }
            let number = *self.numbers.entry(duty.id.clone()).or_insert_with(|| {
                self.next_number += 1;
                self.next_number
            });
            self.tasks.push(Task {
                number,
                duty,
                status,
            });
        }
        if !self.finished.replace(completed) && self.page == Page::Result {
            self.open(Page::Finished);
        }
        self.tasks.sort_by_key(|t| t.number);
    }

    pub fn track(&self) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|t| Some(&t.id) == self.browsing.as_ref())
    }
    pub fn milestones(&self) -> &[super::plan::Milestone] {
        self.track().map_or(&[], |t| &t.milestones)
    }
    pub fn is_local(&self) -> bool {
        !self.unavailable && self.local.is_some() && self.local == self.browsing
    }
    pub fn task(&self) -> Option<&Task> {
        self.tasks.get(self.selected?)
    }
    pub(super) fn open(&mut self, page: Page) {
        self.page = page;
        self.scroll = 0;
    }

    pub fn key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Esc => self.back(),
            KeyCode::Char('i') if matches!(self.page, Page::Overview | Page::Plan) => {
                self.goal_from = self.page;
                self.open(Page::Goal);
            }
            KeyCode::Char('f') if self.page == Page::Overview && self.is_local() => {
                self.open(Page::Finished)
            }
            KeyCode::Char('t') => self.open(Page::Tracks),
            KeyCode::Char('m') => self.open_plan(),
            KeyCode::Enter => self.enter(),
            KeyCode::Char(n @ '1'..='9') if self.page == Page::Overview && self.is_local() => {
                self.shortcut(n);
            }
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            _ => (),
        }
    }

    fn back(&mut self) {
        self.open(match self.page {
            Page::Goal => self.goal_from,
            Page::Details => Page::Task,
            Page::Result => Page::Finished,
            Page::Outcomes => Page::Plan,
            Page::Plan if self.weaver() => Page::Direction,
            Page::Overview => Page::Tracks,
            _ => Page::Overview,
        });
    }

    fn shortcut(&mut self, n: char) {
        if let Some(i) = self
            .tasks
            .iter()
            .position(|t| t.number == n as usize - '0' as usize)
        {
            self.selected = Some(i);
            self.open(Page::Task);
        }
    }

    fn weaver(&self) -> bool {
        self.browsing.as_deref() == Some("weaver")
    }

    fn open_plan(&mut self) {
        if self.weaver() {
            self.open(Page::Direction);
        } else if self.track().is_some() {
            self.open(Page::Plan);
        }
    }

    fn first_task(&self) -> Option<usize> {
        (!self.tasks.is_empty()).then_some(0)
    }

    fn enter_track(&mut self) {
        if self.is_local() {
            self.selected = self.selected.or_else(|| self.first_task());
        }
        self.open(Page::Overview);
    }

    fn enter(&mut self) {
        match self.page {
            Page::Tracks => self.enter_track(),
            Page::Overview if self.is_local() && self.task().is_some() => self.open(Page::Task),
            Page::Overview if !self.is_local() => self.open_plan(),
            Page::Task => self.open(Page::Details),
            Page::Finished if self.finished.current().is_some() => self.open(Page::Result),
            Page::Plan if !self.milestones().is_empty() => self.open(Page::Outcomes),
            _ => (),
        }
    }

    fn step(&mut self, delta: isize) {
        let advance =
            |i: usize, len: usize| i.saturating_add_signed(delta).min(len.saturating_sub(1));
        match self.page {
            Page::Tracks => {
                let idx = self
                    .tracks
                    .iter()
                    .position(|t| Some(&t.id) == self.browsing.as_ref());
                let next = idx.map_or(0, |i| advance(i, self.tracks.len()));
                if let Some(track) = self.tracks.get(next)
                    && self.browsing.as_ref() != Some(&track.id)
                {
                    self.browsing = Some(track.id.clone());
                    self.milestone = 0;
                    self.selected = None;
                }
            }
            Page::Overview if self.is_local() && !self.tasks.is_empty() => {
                self.selected = Some(self.selected.map_or(0, |i| advance(i, self.tasks.len())))
            }
            Page::Plan => self.milestone = advance(self.milestone, self.milestones().len()),
            Page::Finished => {
                self.finished.selected = advance(self.finished.selected, self.finished.items.len())
            }
            Page::Details | Page::Outcomes | Page::Goal | Page::Result => {
                self.scroll = self.scroll.saturating_add_signed(delta as i16)
            }
            _ => (),
        }
    }
}
