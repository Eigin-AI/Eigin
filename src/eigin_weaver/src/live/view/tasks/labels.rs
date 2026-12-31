//! Keep task names and attention signals distinct from routine status.
use crate::live::view::clean;
use crate::live::{model::Task, workers::Workers};
use ratatui::{
    style::Stylize,
    text::{Line, Span},
};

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

fn task_status(t: &Task, workers: &Workers) -> &'static str {
    use eigin_weaver::{Cause, Delivery, Status};
    if t.reply.is_some() {
        return t.label();
    }
    match t.status {
        Status::Held | Status::Complete => t.label(),
        _ if matches!(t.duty.delivery, Delivery::Unknown) => "Check send",
        _ if matches!(t.notice().map(|n| &n.cause), Some(Cause::Event)) => "Review",
        _ if t.decision().is_some() => "NEEDS INPUT",
        _ => worker_status(t, workers),
    }
}

fn worker_status(t: &Task, workers: &Workers) -> &'static str {
    match workers.activity(&t.duty.id).map(|a| a.status) {
        Some("Blocked") => "Blocked",
        Some("Running") => "Running",
        Some("Done") => "Check work",
        Some("Idle") => "Worker idle",
        _ => t.label(),
    }
}

fn status_span(status: &'static str) -> Span<'static> {
    match status {
        "Active" | "Waiting" | "Running" | "Worker idle" | "Reply saved" | "Local ack" => {
            status.dim()
        }
        _ => status.bold(),
    }
}

pub(super) fn task_label(
    task: &Task,
    workers: &Workers,
    width: u16,
    selected: bool,
) -> Line<'static> {
    let prefix = format!("{} ", task.number);
    let title = workers.title(&task.duty.id);
    let status = task_status(task, workers);
    let room = usize::from(width).saturating_sub(prefix.len() + status.len() + 2);
    let title = clipped(title, room);
    let gap = room.saturating_sub(Line::from(title.as_str()).width()) + 2;
    let name = title.bold();
    let (number, name) = if selected {
        (format!("> {prefix}").bold(), name.underlined())
    } else {
        (Span::raw(format!("  {prefix}")), name)
    };
    Line::from(vec![
        number,
        name,
        Span::raw(" ".repeat(gap)),
        status_span(status),
    ])
}
