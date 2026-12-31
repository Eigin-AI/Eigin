//! Keep the selected task visible alongside activity hints.
use super::labels::{clipped, task_label};
use crate::live::model::{Model, Page};
use crate::live::view::{choice, row, text};
use ratatui::prelude::*;

fn intent(m: &Model, index: usize) -> Option<&str> {
    let task = m.tasks.get(index)?;
    m.workers.activity(&task.duty.id)?.hint.as_deref()
}

fn intent_line(width: u16, indent: usize, hint: &str) -> Line<'static> {
    let room = usize::from(width.min(70)).saturating_sub(indent);
    text(format!("{}{}", " ".repeat(indent), clipped(hint, room))).dim()
}

fn selected_action(m: &Model) -> Option<String> {
    if m.guide_selected() {
        return None;
    }
    Some(super::details::summary(m.task()?))
}

fn activity(f: &mut Frame, a: Rect, m: &Model) -> u16 {
    let mut start = 1;
    if let Some(line) = m.workers.track_activity().or_else(|| selected_action(m)) {
        row(f, a, start, text(clipped(&line, usize::from(a.width))));
        start += 1;
    }
    if let Some(owner) = m.heartbeat.owner {
        row(f, a, start, text(owner));
        start += 1;
    }
    if let Some(line) = &m.heartbeat.line {
        row(f, a, start, text(line.clone()).bold());
        start += 1;
    }
    if a.height >= 5
        && let Some(hint) = m.workers.ops_activity().and_then(|ops| ops.hint.as_deref())
    {
        row(f, a, start, intent_line(a.width, 2, hint));
        start += 1;
    }
    start
}

fn header(f: &mut Frame, a: Rect, m: &Model) -> u16 {
    let mut start = activity(f, a, m);
    if m.guide_selected() || show_guide(m, a.height.saturating_sub(start)) {
        row(f, a, start, choice("Goals & Plan", m.guide_selected()));
        start += 1;
    }
    if m.tasks.is_empty() {
        row(f, a, start, text("No open tasks"));
    }
    start
}

// Keep activity rows and task numbers visible on small screens.
fn show_guide(m: &Model, height: u16) -> bool {
    let rows = (0..m.tasks.len())
        .map(|i| usize::from(cost(m, i, 1)))
        .sum::<usize>();
    rows < usize::from(height)
}

fn cost(m: &Model, index: usize, gap: u16) -> u16 {
    1 + u16::from(intent(m, index).is_some()) + gap
}

fn prepend(m: &Model, start: &mut usize, gap: u16, mut free: u16) -> u16 {
    while *start > 0 && cost(m, *start - 1, gap) <= free {
        *start -= 1;
        free -= cost(m, *start, gap);
    }
    free
}

// Reserve the selection, center it when possible and backfill at the end.
fn visible(m: &Model, height: u16, gap: u16) -> std::ops::Range<usize> {
    let selected = m.selected.unwrap_or(0);
    let mut range = selected..selected + 1;
    let free = height.saturating_sub(cost(m, selected, 0));
    let unused = prepend(m, &mut range.start, gap, free / 2);
    let mut remaining = free - free / 2 + unused;
    while range.end < m.tasks.len() && cost(m, range.end, gap) <= remaining {
        remaining -= cost(m, range.end, gap);
        range.end += 1;
    }
    prepend(m, &mut range.start, gap, remaining);
    range
}

fn layout(m: &Model, height: u16) -> (std::ops::Range<usize>, u16) {
    let spaced = visible(m, height, 1);
    if height >= 9 || spaced.len() == m.tasks.len() {
        (spaced, 1)
    } else {
        (visible(m, height, 0), 0)
    }
}

pub(in crate::live::view) fn list(f: &mut Frame, a: Rect, m: &Model) {
    let mut y = header(f, a, m);
    let height = a.height.saturating_sub(y);
    if height == 0 || m.tasks.is_empty() {
        return;
    }
    let (items, gap) = layout(m, height);
    for i in items {
        let item = &m.tasks[i];
        let selected = !m.guide_selected() && m.selected == Some(i) && m.page == Page::Overview;
        let label = task_label(
            item,
            &m.workers,
            a.width.saturating_sub(2).min(68),
            selected,
        );
        row(f, a, y, label);
        y += 1;
        if let Some(hint) = intent(m, i) {
            let indent = 3 + item.number.to_string().len();
            row(f, a, y, intent_line(a.width, indent, hint));
            y += 1;
        }
        y += gap;
    }
}
