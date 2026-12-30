//! Show the selected task and its scrollable details.
use super::labels::{decision, task_label};
use crate::live::model::{Model, Task};
use crate::live::view::{choice, row, text};
use eigin_weaver::State;
use ratatui::prelude::*;

fn owner(value: &str) -> &str {
    match value {
        "Ops" => "Orchestrator",
        _ => value,
    }
}

fn navigation(m: &Model, id: &str, width: usize) -> String {
    let Some(pane) = m.workers.verified_pane(id) else {
        return "No verified worker".into();
    };
    let hint = format!("Herdr pane: {pane}");
    if Line::from(hint.as_str()).width() <= width {
        hint
    } else {
        "Herdr pane in details".into()
    }
}

pub(in crate::live::view) fn open(f: &mut Frame, a: Rect, m: &Model) {
    let Some(task) = m.task() else { return };
    row(f, a, 1, text(task_label(task, &m.workers, a.width.min(68))));
    duty(f, a, m, task);
    row(f, a, 8, choice("View details", true));
}

fn duty(f: &mut Frame, a: Rect, m: &Model, t: &Task) {
    let d = &t.duty;
    let action = match &d.state {
        State::Held { reason, .. } => t.input().unwrap_or(reason).into(),
        _ => decision(t).map_or_else(|| format!("Next: {}", d.next), str::to_owned),
    };
    row(f, a, 3, text(action));
    row(f, a, 4, text(format!("Owner: {}", owner(&d.owner))));
    row(f, a, 5, text(format!("Worker: {}", m.workers.label(&d.id))));
    if let Some(hint) = m.workers.activity(&d.id).and_then(|w| w.hint.as_ref()) {
        row(f, a, 2, text(format!("Now: {hint}")));
    }
    row(f, a, 6, text(navigation(m, &d.id, usize::from(a.width))));
    if decision(t).is_some() {
        row(f, a, 7, text("Reply in Orchestrator chat"));
    }
}

fn task_header(t: &Task, m: &Model) -> Vec<String> {
    let d = &t.duty;
    let mut lines = vec![
        format!("{} · Task: {}", d.id, t.label()),
        format!("Worker: {}", m.workers.label(&d.id)),
        navigation(m, &d.id, usize::MAX),
        format!("Owner: {}", owner(&d.owner)),
    ];
    let title = m.workers.title(&d.id);
    if title != d.id {
        lines.insert(0, title.to_string());
    }
    if let Some(question) = decision(t) {
        lines.insert(
            0,
            format!("NEEDS INPUT · Reply in Orchestrator chat: {question}"),
        );
    }
    if matches!(d.delivery, eigin_weaver::Delivery::Unknown) {
        lines.insert(0, "Delivery uncertain: check before resending".into());
    }
    lines
}

fn task_text(t: &Task, m: &Model) -> Vec<String> {
    let d = &t.duty;
    let mut lines = task_header(t, m);
    if let State::Held { reason, .. } = &d.state {
        lines.push(format!("Reason: {reason}"));
    }
    if let Some(n) = t.notice() {
        lines.push(format!("Follow-up: {:?} at {}", n.cause, n.observed));
    }
    lines.push(format!("Next: {}", d.next));
    if let State::Waiting(wait) | State::Held { wait, .. } = &d.state {
        if decision(t).is_none() {
            lines.push(format!("Waiting for: {}", wait.event));
        }
        lines.push(format!("Deadline: {}", wait.deadline));
    }
    if let Some(hint) = m.workers.activity(&d.id).and_then(|a| a.hint.as_ref()) {
        lines.push(format!("Activity: {hint}"));
    }
    let count = m
        .tasks
        .iter()
        .filter(|task| task.notice().is_some())
        .count();
    lines.push(format!("Open task notices: {count}"));
    lines
}

pub(in crate::live::view) fn details(m: &Model) -> Vec<String> {
    m.task().map(|t| task_text(t, m)).unwrap_or_default()
}
