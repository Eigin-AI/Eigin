//! Share status priority and width-aware labels between the list and open task.
use crate::live::view::clean;
use crate::live::{model::Task, workers::Workers};
use eigin_weaver::State;
use ratatui::text::Line;

pub(super) fn clipped(value: &str, limit: usize) -> String {
    let value = clean(value);
    if Line::from(value.as_str()).width() <= limit {
        return value;
    }
    let mut result = String::new();
    for c in value.chars() {
        let candidate = format!("{result}{c}");
        if Line::from(candidate.as_str()).width() >= limit {
            break;
        }
        result = candidate;
    }
    format!("{result}…")
}

pub(super) fn decision(t: &Task) -> Option<&str> {
    let State::Waiting(wait) = &t.duty.state else {
        return None;
    };
    if matches!(
        t.notice().map(|n| &n.cause),
        Some(eigin_weaver::Cause::Event)
    ) {
        return None;
    }
    wait.event
        .strip_prefix("Daniel decision:")
        .map(str::trim)
        .filter(|question| !question.is_empty())
}

fn task_status(t: &Task, workers: &Workers) -> &'static str {
    use eigin_weaver::{Cause, Delivery, Status};
    match t.status {
        Status::Held | Status::Complete => t.label(),
        _ if matches!(t.duty.delivery, Delivery::Unknown) => "Check send",
        _ if matches!(t.notice().map(|n| &n.cause), Some(Cause::Event)) => "Review",
        _ if decision(t).is_some() => "NEEDS INPUT",
        _ => worker_status(t, workers),
    }
}

fn worker_status(t: &Task, workers: &Workers) -> &'static str {
    match workers.activity(&t.duty.id).map(|a| a.status) {
        Some("Blocked") => "Blocked",
        Some("Running") => "Running",
        Some("Done") => "Worker finished",
        Some("Idle") => "Worker idle",
        _ => t.label(),
    }
}

pub(super) fn task_label(task: &Task, workers: &Workers, width: u16) -> String {
    let prefix = format!("{} ", task.number);
    let title = workers.title(&task.duty.id);
    let status = task_status(task, workers);
    let room = usize::from(width).saturating_sub(prefix.len() + status.len() + 2);
    let title = clipped(title, room);
    let gap = room.saturating_sub(Line::from(title.as_str()).width()) + 2;
    format!("{prefix}{title}{}{status}", " ".repeat(gap))
}
