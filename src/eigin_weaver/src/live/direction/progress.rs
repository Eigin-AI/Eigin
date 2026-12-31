//! A read-only branch of Goals & Plan. File notes never become discussion rounds.
mod lists;
mod refresh;

use crate::{
    Repository,
    live::{model::Entry, view::clean},
    progress::{Link, Milestone, Plan, Preview},
};
use crossterm::event::KeyCode;
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Goal,
    Constraints,
    Strategy,
    Checkpoint,
    Milestones,
    Tasks,
    Evidence,
    Remaining,
}

pub(in crate::live) struct Browser {
    pub(super) plan: Plan,
    path: Option<std::path::PathBuf>,
    preview: Preview,
    notice: Option<&'static str>,
    screen: Screen,
    milestone: usize,
    task: usize,
    scroll: u16,
}

impl super::Direction {
    /// Only the four top-level structured readers accept section feedback.
    pub(in crate::live) fn feedback_section(&self) -> Option<&'static str> {
        let entry = self.guide?;
        if let Some(browser) = &self.progress
            && !matches!(
                browser.screen,
                Screen::Goal | Screen::Constraints | Screen::Strategy | Screen::Milestones
            )
        {
            return None;
        }
        Some(entry.label())
    }

    pub(in crate::live) fn read_entry(&mut self, entry: Entry) {
        self.reset();
        self.guide = Some(entry);
        if let Some(browser) = &mut self.progress {
            browser.scroll = 0;
            browser.screen = match entry {
                Entry::Goal => Screen::Goal,
                Entry::Constraints => Screen::Constraints,
                Entry::Strategy => Screen::Strategy,
                Entry::Milestones => Screen::Milestones,
            };
        }
    }

    pub(super) fn guide_key(
        &mut self,
        repo: &Repository,
        key: KeyCode,
    ) -> Option<crate::live::model::Page> {
        self.feedback = None;
        // The structured reader never dispatches into discussion or the Markdown outline.
        if key == KeyCode::Char('p') {
            return None;
        }
        let back = matches!(key, KeyCode::Left | KeyCode::Esc);
        if let Some(browser) = &mut self.progress {
            browser.key(repo, key);
            if browser.screen != Screen::Home {
                return None;
            }
        }
        if back {
            self.guide = None;
            return Some(crate::live::model::Page::Guide);
        }
        None
    }

    pub(super) fn browsing(&mut self, repo: &Repository, key: KeyCode) -> bool {
        self.mode == super::state::Mode::Home
            && self.progress.as_mut().is_some_and(|b| b.key(repo, key))
    }
}

impl Browser {
    fn item(&self) -> &Milestone {
        &self.plan.milestones[self.milestone]
    }

    fn key(&mut self, repo: &Repository, key: KeyCode) -> bool {
        use Screen::*;
        let key = match (self.screen, key) {
            (Home, _) => key,
            (_, KeyCode::Right) => KeyCode::Enter,
            (_, KeyCode::Left) => KeyCode::Esc,
            _ => key,
        };
        let next = match (self.screen, key) {
            (Home, KeyCode::Char('s')) => Strategy,
            (Home, KeyCode::Char('m')) => Milestones,
            (Home, _) => return false,
            (Milestones, KeyCode::Char('c')) => Checkpoint,
            (Checkpoint, KeyCode::Esc) => Milestones,
            (Milestones, KeyCode::Char('r')) => {
                self.reload(repo);
                return true;
            }
            (Milestones, KeyCode::Char('p')) => {
                self.screen = Home;
                return false;
            }
            (Milestones, KeyCode::Enter) => Tasks,
            (Tasks, KeyCode::Enter) if self.task < self.item().tasks.len() => Evidence,
            (Tasks, KeyCode::Enter) => Remaining,
            (Evidence | Remaining, KeyCode::Esc) => Tasks,
            (Tasks, KeyCode::Esc) => Milestones,
            (_, KeyCode::Esc) => Home,
            (_, KeyCode::Up | KeyCode::Down) => {
                self.step(if key == KeyCode::Up { -1 } else { 1 });
                return true;
            }
            _ => return true,
        };
        self.screen = next;
        self.scroll = 0;
        true
    }

    fn step(&mut self, delta: i16) {
        let advance = |i: usize, end| i.saturating_add_signed(delta.into()).min(end);
        match self.screen {
            Screen::Milestones => {
                let next = advance(self.milestone, self.plan.milestones.len() - 1);
                if next != self.milestone {
                    self.milestone = next;
                    self.task = 0;
                }
            }
            Screen::Tasks => self.task = advance(self.task, self.item().tasks.len()),
            _ => self.scroll = self.scroll.saturating_add_signed(delta),
        }
    }

    pub(super) fn draw(&mut self, f: &mut Frame, guide: bool, feedback: Option<&str>) -> bool {
        use Screen::*;
        let (heading, keys) = match self.screen {
            Home => return false,
            Goal => ("Goal", "f Feedback  ↑↓ Read  ← Esc"),
            Constraints => ("Constraints", "f Feedback  ↑↓ Read  ← Esc"),
            Strategy if guide => ("Strategy", "f Feedback  ↑↓ Read  ← Esc"),
            Strategy => ("Proposed strategy", "↑↓ Read ← Esc Goals & Plan"),
            Milestones if guide => ("Milestones", "f Feedback ↑↓ →↵ r Refresh ← Esc"),
            Milestones => ("Milestones · Proposed", "↑↓ →↵ r Refresh p Outline ← Esc"),
            Checkpoint => ("Plan checkpoint", "↑↓ Read ← Esc Milestones"),
            Tasks => ("Linked tasks", "↑↓ →↵ Open ← Esc Milestones"),
            Evidence => ("Task evidence", "↑↓ Read ← Esc Linked tasks"),
            Remaining => ("Remaining work", "↑↓ Read ← Esc Linked tasks"),
        };
        let [title, body, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .areas(f.area());
        f.render_widget(Line::from(heading).bold(), title);
        f.render_widget(Line::from(feedback.unwrap_or(keys)), footer);
        match self.screen {
            Milestones => self.milestones(f, body),
            Tasks => self.tasks(f, body),
            _ => self.detail(f, body, guide),
        }
        true
    }

    fn detail(&mut self, f: &mut Frame, area: Rect, guide: bool) {
        let item = self.item();
        let lines = match self.screen {
            Screen::Checkpoint => {
                let mut lines = vec![self.preview.label.into()];
                lines.extend(self.notice.map(String::from));
                lines.extend_from_slice(&self.preview.lines);
                lines
            }
            Screen::Goal => vec![
                self.plan
                    .goal
                    .clone()
                    .unwrap_or_else(|| "Goal not provided".into()),
            ],
            Screen::Constraints => {
                let mut lines = Vec::new();
                match &self.plan.constraints {
                    Some(items) => notes(&mut lines, items, "No constraints listed"),
                    None => lines.push("Constraints not provided".into()),
                }
                lines
            }
            Screen::Strategy if guide => vec![self.plan.proposed_strategy.clone()],
            Screen::Strategy => vec![
                "Preview only · not accepted".into(),
                self.plan.proposed_strategy.clone(),
            ],
            Screen::Evidence => evidence(&item.tasks[self.task]),
            _ => {
                let mut lines = vec![item.title.clone()];
                notes(&mut lines, &item.remaining, "No remaining work listed");
                lines
            }
        };
        let paragraph = wrap(
            lines
                .iter()
                .map(|line| clean(line))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let limit = paragraph
            .line_count(area.width)
            .saturating_sub(area.height.into());
        self.scroll = self.scroll.min(u16::try_from(limit).unwrap_or(u16::MAX));
        f.render_widget(paragraph.scroll((self.scroll, 0)), area);
    }
}

fn wrap(value: String) -> Paragraph<'static> {
    Paragraph::new(value).wrap(Wrap { trim: true })
}

fn notes(lines: &mut Vec<String>, items: &[String], empty: &str) {
    if items.is_empty() {
        lines.push(empty.into());
    }
    lines.extend(items.iter().map(|s| format!("• {s}")));
}

fn status(task: &Link) -> String {
    let value = task.local.as_ref().map_or("Unknown", |s| s.status.as_str());
    format!("Status: {value}")
}

fn evidence(task: &Link) -> Vec<String> {
    let saved = task.local.as_ref();
    let mut label = status(task);
    if let Some(record) = saved {
        label.push_str(&format!(" · rev {}", record.revision));
    }
    let mut lines = vec![task.title.clone()];
    let outcome = task.outcome_lines();
    if let Some(review) = &outcome {
        lines.extend_from_slice(review);
        lines.push("Local execution".into());
        if saved.is_none() {
            label = "No local status".into();
        }
    }
    lines.push(label);
    if let Some(next) = saved.and_then(|s| s.next.as_deref()) {
        lines.push(format!("Next: {next}"));
    }
    let evidence = saved.and_then(|s| s.evidence.as_deref());
    lines.push(match evidence {
        Some(reason) => format!("Saved evidence: {reason}"),
        None if outcome.is_some() => "No local evidence".into(),
        None => "No saved evidence".into(),
    });
    if !task.evidence.is_empty() {
        lines.push("Notes".into());
    }
    notes(&mut lines, &task.evidence, "No notes");
    lines
}
