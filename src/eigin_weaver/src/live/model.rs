mod finished;
mod guide;
mod inbox;
pub(super) use guide::Entry;

use super::{
    plan::Track,
    workers::{DisplayBindings, Workers},
};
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
    Guide,
    Inbox,
    Question,
    InboxTask,
    Finished,
    Result,
    Task,
    Direction,
    Plan,
    Outcomes,
    Goal,
}

pub(super) struct Task {
    pub number: usize,
    pub duty: Duty,
    pub status: Status,
    pub question: Option<crate::reply::Question>,
    pub reply: Option<super::replies::Receipt>,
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
        if let Some(reply) = self.reply {
            return reply.label(self.status == Status::Held);
        }
        match self.status {
            Status::Held if matches!(self.duty.delivery, eigin_weaver::Delivery::Unknown) => {
                "Held · Check send"
            }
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
    pub heartbeat: crate::heartbeat::Display,
    pub direction: super::direction::Direction,
    pub tracks: Vec<Track>,
    pub local: Option<String>,
    pub error: Option<&'static str>,
    pub browsing: Option<String>,
    pub tasks: Vec<Task>,
    pub inbox: inbox::Inbox,
    pub outbox: super::outbox::Outbox,
    pub replies: super::replies::Replies,
    pub finished: finished::Finished,
    pub selected: Option<usize>,
    pub milestone: usize,
    pub page: Page,
    pub scroll: u16,
    goal_from: Page,
    pub entry: usize,
    guide_focus: bool,
    guide_open: bool,
    pub workers: Workers,
    next_number: usize,
    numbers: HashMap<String, usize>,
    started: bool,
    pub unavailable: bool,
}

impl Model {
    pub fn refresh(&mut self, repo: &Repository, path: Option<&Path>) {
        self.outbox.refresh(repo);
        if self.page == Page::Direction {
            self.direction.refresh(repo);
        }
        let milestone = self
            .milestones()
            .get(self.milestone)
            .map(|item| item.id.clone());
        self.refresh_tracks(repo);
        self.restore_milestone(milestone);
        let Ok(snapshot) = repo.load() else {
            self.direction.observe(None);
            self.unavailable();
            return;
        };
        self.direction.observe(snapshot.as_ref());
        self.unavailable = false;
        self.replies.book = crate::reply::Book::load(repo).ok();
        self.heartbeat
            .refresh(repo, snapshot.as_ref(), self.replies.book.as_ref());
        let pins = path
            .zip(snapshot.as_ref().map(|s| s.track.as_str()))
            .map(|(path, track)| {
                super::workers::pins(&repo.operator_file(path)?, &repo.common, track)
            })
            .transpose();
        self.update(snapshot, pins);
    }

    fn refresh_tracks(&mut self, repo: &Repository) {
        let catalog = repo.track_ids();
        self.error = catalog.is_err().then_some("Track directory unavailable");
        self.tracks = catalog
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| Track::read(repo, id))
            .collect();
        // A linked checkout can lack the Markdown track for a loaded structured plan.
        if self.direction.progress.is_some() && !self.tracks.iter().any(|t| t.id == "weaver") {
            self.tracks.insert(
                0,
                Track {
                    id: "weaver".into(),
                    name: "Weaver".into(),
                    goal: "Unavailable".into(),
                    milestones: Vec::new(),
                },
            );
        }
    }

    fn unavailable(&mut self) {
        self.unavailable = true;
        self.error = Some("Cannot read local state");
        self.heartbeat.clear();
        self.workers = Workers::default();
        self.tasks.clear();
        self.inbox = Default::default();
        self.finished = Default::default();
        self.selected = None;
        if !self.started {
            self.started = true;
            self.browsing = self.tracks.first().map(|t| t.id.clone());
            self.open(Page::Tracks);
        } else if matches!(
            self.page,
            Page::Inbox
                | Page::InboxTask
                | Page::Question
                | Page::Task
                | Page::Finished
                | Page::Result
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

    pub(super) fn update(
        &mut self,
        snapshot: Option<Snapshot>,
        pins: anyhow::Result<Option<DisplayBindings>>,
    ) {
        let local = snapshot.as_ref().map(|s| s.track.clone());
        let changed = local != self.local;
        self.sync_track(local, changed);
        // Keep polling hidden timers: a matching worker may need attention.
        let ids = snapshot
            .iter()
            .flat_map(|s| &s.duties)
            .filter(|d| !matches!(d.state, State::Complete))
            .map(|d| d.id.as_str())
            .collect();
        self.workers.refresh(pins, &ids);
        if self.browsing.is_none() {
            self.browsing = self.tracks.first().map(|t| t.id.clone());
        }
        let revision = self.task().map(|t| t.duty.revision());
        let old = self.task().map(|t| t.duty.id.clone());
        let empty_weaver = self.tasks.is_empty() && self.local.as_deref() == Some("weaver");
        self.replace_tasks(snapshot, old.as_deref());
        self.refresh_inbox();
        self.selected = if changed || empty_weaver {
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
            (Page::Task, None) => self.open(Page::Overview),
            (Page::Task, Some(_)) if self.task().map(|t| t.duty.revision()) != revision => {
                self.scroll = 0;
            }
            _ => (),
        }
    }

    fn sync_track(&mut self, local: Option<String>, changed: bool) {
        let reading_plan = matches!(
            self.page,
            Page::Direction | Page::Guide | Page::Plan | Page::Outcomes | Page::Goal
        );
        if self.started && !changed {
            return;
        }
        self.workers = Workers::default();
        self.tasks.clear();
        if changed {
            self.inbox = Default::default();
            self.finished = Default::default();
            self.next_number = 0;
            self.numbers.clear();
        }
        self.local = local;
        if !reading_plan {
            self.entry = 0;
            self.guide_focus = false;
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

    fn routine_check(&self, duty: &Duty) -> bool {
        use eigin_weaver::{Cause, Delivery};
        let State::Waiting(wait) = &duty.state else {
            return false;
        };
        let notice = duty.progress.as_ref().and_then(|p| p.pending.as_ref());
        self.local.as_deref() == Some("weaver")
            && duty.id == "self-host-585"
            && duty.owner == "Ops"
            && wait.event == "Weaver Ops: next check"
            && matches!(duty.delivery, Delivery::NoAttempt)
            && !matches!(notice.map(|n| &n.cause), Some(Cause::Event))
            && !matches!(
                self.workers.activity(&duty.id).map(|a| a.status),
                Some("Blocked" | "Done")
            )
    }

    fn replace_tasks(&mut self, snapshot: Option<Snapshot>, selected: Option<&str>) {
        self.tasks.clear();
        let mut completed = Vec::new();
        let mut selection_hidden = false;
        let now = Utc::now();
        for duty in snapshot.into_iter().flat_map(|s| s.duties) {
            let status = duty.status(now);
            if status == Status::Complete {
                completed.push(duty);
                continue;
            }
            if self.routine_check(&duty) {
                selection_hidden = selected == Some(duty.id.as_str());
                continue;
            }
            let number = *self.numbers.entry(duty.id.clone()).or_insert_with(|| {
                self.next_number += 1;
                self.next_number
            });
            let question =
                crate::reply::Question::from_duty(self.local.as_deref().unwrap_or_default(), &duty);
            let reply = question.as_ref().and_then(|q| self.replies.status(q));
            self.tasks.push(Task {
                question,
                reply,
                number,
                duty,
                status,
            });
        }
        if !self.finished.replace(completed) && self.page == Page::Result {
            self.open(Page::Finished);
        }
        self.tasks.sort_by_key(|t| t.number);
        // Never transfer an open decision to the task that moved into its row.
        self.guide_focus |= selection_hidden && !self.tasks.is_empty();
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
        self.inbox.origin = None;
        match page {
            Page::Guide => self.guide_open = true,
            Page::Overview | Page::Tracks => self.guide_open = false,
            _ => (),
        }
        self.page = page;
        self.scroll = 0;
    }

    fn on_tasks(&self) -> bool {
        self.page == Page::Overview && self.is_local()
    }

    pub fn key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Esc => self.back(),
            KeyCode::Left if self.page != Page::Tracks => self.back(),
            KeyCode::Right if self.arrow_opens() => self.enter(),
            KeyCode::Char(c @ ('i' | 'f' | '1'..='9')) if self.on_tasks() => self.task_shortcut(c),
            KeyCode::Char('g' | 'i') if matches!(self.page, Page::Overview | Page::Plan) => {
                self.goal_from = self.page;
                self.open(Page::Goal);
            }
            KeyCode::Char('t') => self.open(Page::Tracks),
            KeyCode::Char('m') => self.open_plan(),
            KeyCode::Enter if self.page == Page::Overview => self.enter_overview(),
            KeyCode::Enter => self.enter(),
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            _ => (),
        }
    }

    fn arrow_opens(&self) -> bool {
        matches!(
            self.page,
            Page::Tracks | Page::Overview | Page::Guide | Page::Plan | Page::Finished | Page::Inbox
        )
    }

    fn back(&mut self) {
        if self.page == Page::InboxTask {
            self.open(Page::Question);
            self.scroll = self.inbox.question_scroll;
            return;
        }
        self.open(match self.page {
            Page::Goal => self.goal_from,
            Page::Question => return self.leave_question(true),
            Page::Result => Page::Finished,
            Page::Outcomes => Page::Plan,
            Page::Plan if self.guide_open => Page::Guide,
            Page::Plan if self.weaver() => Page::Direction,
            Page::Overview => Page::Tracks,
            _ => Page::Overview,
        });
    }

    fn task_shortcut(&mut self, n: char) {
        match n {
            'i' => return self.open(Page::Inbox),
            'f' => return self.open(Page::Finished),
            _ => (),
        }
        if let Some(i) = self
            .tasks
            .iter()
            .position(|t| t.number == n as usize - '0' as usize)
        {
            self.guide_focus = false;
            self.selected = Some(i);
            self.open(Page::Task);
        }
    }

    fn weaver(&self) -> bool {
        self.browsing.as_deref() == Some("weaver")
    }

    fn open_plan(&mut self) {
        self.guide_open = false;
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
            Page::Guide => self.read_entry(),
            Page::Overview => self.open_selection(),
            Page::Inbox if self.inbox.current().is_some() => self.open(Page::Question),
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
                    self.entry = 0;
                    self.guide_focus = false;
                    self.browsing = Some(track.id.clone());
                    self.milestone = 0;
                    self.selected = None;
                }
            }
            Page::Overview if self.is_local() => self.browse_tasks(delta),
            Page::Guide => self.entry = advance(self.entry, self.entries().len()),
            Page::Inbox => {
                self.inbox.selected = advance(self.inbox.selected, self.inbox.items.len())
            }
            Page::Plan => self.milestone = advance(self.milestone, self.milestones().len()),
            Page::Finished => {
                self.finished.selected = advance(self.finished.selected, self.finished.items.len())
            }
            Page::InboxTask
            | Page::Question
            | Page::Task
            | Page::Outcomes
            | Page::Goal
            | Page::Result => self.scroll = self.scroll.saturating_add_signed(delta as i16),
            _ => (),
        }
    }
}
