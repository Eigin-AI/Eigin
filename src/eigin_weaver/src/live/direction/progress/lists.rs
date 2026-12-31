//! Keep the current milestone distinct from the selected name and its status.
use super::{Browser, Link, status, wrap};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

impl Browser {
    pub(super) fn milestones(&self, f: &mut Frame, area: Rect) {
        let [status, mut area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
        let label = Line::from(format!("c {}", self.preview.label));
        let checkpoint = match self.preview.label {
            "Checkpoint unreadable" | "Local differences" => label.bold(),
            _ => label.dim(),
        };
        f.render_widget(checkpoint, status);
        if let Some(message) = self.notice {
            let [notice, list] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
            let line = Line::from(message);
            f.render_widget(
                if message == "Refreshed" {
                    line.dim()
                } else {
                    line.bold()
                },
                notice,
            );
            area = list;
        }
        let rows = self.plan.milestones.iter().enumerate().map(|(i, m)| {
            let mut row = Choice::new(&m.title, i == self.milestone);
            if m.id == self.plan.focus {
                row.name.spans.insert(0, "Current: ".bold());
            }
            row
        });
        choices(f, area, self.milestone, rows);
    }

    pub(super) fn tasks(&self, f: &mut Frame, area: Rect) {
        let item = self.item();
        let [title, body] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(area);
        let heading = if item.tasks.is_empty() {
            "No linked tasks".to_owned()
        } else {
            item.title.clone()
        };
        f.render_widget(wrap(heading).dim(), title);
        let tasks = item.tasks.iter().enumerate().map(|(i, task)| {
            let mut row = Choice::new(&task.title, i == self.task);
            row.status = Some(task_status(task));
            row
        });
        let mut remaining = Choice::new("Remaining work", self.task == item.tasks.len());
        remaining
            .name
            .push_span(format!(" ({})", item.remaining.len()).dim());
        choices(f, body, self.task, tasks.chain([remaining]));
    }
}

fn task_status(task: &Link) -> Line<'static> {
    let line = Line::from(status(task));
    match task.local.as_ref().map(|s| s.status.as_str()) {
        Some("Active" | "Waiting" | "Complete") => line.dim(),
        _ => line.bold(),
    }
}

struct Choice<'a> {
    name: Line<'a>,
    status: Option<Line<'static>>,
}

impl<'a> Choice<'a> {
    fn new(title: &'a str, selected: bool) -> Self {
        let name = title.bold();
        Self {
            name: Line::from(if selected { name.underlined() } else { name }),
            status: None,
        }
    }

    fn paragraph(&self) -> Paragraph<'_> {
        Paragraph::new(self.name.clone()).wrap(Wrap { trim: true })
    }

    fn height(&self, width: u16) -> usize {
        self.paragraph().line_count(width) + usize::from(self.status.is_some())
    }

    fn draw(self, f: &mut Frame, area: Rect, selected: bool) {
        let [marker, mut text] =
            Layout::horizontal([Constraint::Length(2), Constraint::Min(1)]).areas(area);
        if selected {
            f.render_widget("> ".bold(), marker);
        }
        if let Some(status) = &self.status
            && text.height > 1
        {
            text.height -= 1;
            f.render_widget(
                status.clone(),
                Rect::new(text.x, text.bottom(), text.width, 1),
            );
        }
        f.render_widget(self.paragraph(), text);
    }
}

// Backfill whole rows above the selection, reserving room for wrapped names and warnings.
fn first_visible(selected: usize, height: u16, rows: impl Fn(usize) -> usize) -> usize {
    let mut start = selected;
    let mut used = rows(selected);
    while start > 0 {
        used += rows(start - 1);
        if used > usize::from(height) {
            break;
        }
        start -= 1;
    }
    start
}

fn choices<'a>(
    f: &mut Frame,
    mut area: Rect,
    selected: usize,
    rows: impl Iterator<Item = Choice<'a>>,
) {
    let rows: Vec<_> = rows.collect();
    let width = area.width.saturating_sub(2);
    let start = first_visible(selected, area.height, |i| rows[i].height(width));
    for (i, choice) in rows.into_iter().enumerate().skip(start) {
        let height = choice.height(width);
        if height > usize::from(area.height) && i != selected {
            break;
        }
        let height = height.min(usize::from(area.height)) as u16;
        choice.draw(f, Rect { height, ..area }, i == selected);
        area.y += height;
        area.height -= height;
    }
}
