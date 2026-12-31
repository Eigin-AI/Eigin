//! Keep the current decision and the next safe action ahead of activity details.
use crate::live::model::{Model, Page, Task};
use eigin_weaver::{Cause, Delivery, State};

pub(in crate::live::view) fn details(m: &Model) -> Vec<String> {
    let task = if m.page == Page::InboxTask {
        m.inbox_task()
    } else {
        m.task()
    };
    task.map(|t| task_text(t, m)).unwrap_or_default()
}

fn task_text(t: &Task, m: &Model) -> Vec<String> {
    let id = &t.duty.id;
    let title = m.workers.title(id);
    let mut lines = vec![format!("{title} · {}", t.label())];
    if hidden(t) {
        lines.push("Private text hidden".into());
        return lines;
    }
    if let Some(action) = priority(t) {
        lines.insert(0, action);
    }
    if m.prior_ack(&t.duty).is_some() {
        lines.push("Earlier reply acknowledged locally".into());
    }
    if t.reply.is_none() && !matches!(t.duty.delivery, Delivery::Unknown) {
        context(t, &mut lines);
    }
    activity(m, id, &mut lines);
    lines
}

fn hidden(t: &Task) -> bool {
    t.question.as_ref().is_some_and(|q| !q.editable())
}

fn event_seen(t: &Task) -> bool {
    matches!(t.notice().map(|n| &n.cause), Some(Cause::Event))
}

fn priority(t: &Task) -> Option<String> {
    match (&t.duty.delivery, t.reply, &t.question) {
        (Delivery::Unknown, _, _) => Some("Delivery is unclear. Check before resending.".into()),
        (_, Some(receipt), _) => Some(receipt.detail().into()),
        (_, _, Some(q)) => Some(format!("NEEDS INPUT: {}", q.preview())),
        _ => hold_or_update(t),
    }
}

fn hold_or_update(t: &Task) -> Option<String> {
    match &t.duty.state {
        State::Held { reason, .. } => Some(format!("Paused: {reason}")),
        _ if event_seen(t) => Some("Review the update".into()),
        _ => None,
    }
}

fn context(t: &Task, lines: &mut Vec<String>) {
    lines.push(format!("Next: {}", t.duty.next));
    if t.question.is_some() || event_seen(t) {
        return;
    }
    if let State::Waiting(wait) = &t.duty.state
        && !crate::reply::private_text(&wait.event)
    {
        lines.push(format!("Waiting for: {}", wait.event));
    }
}

fn activity(m: &Model, id: &str, lines: &mut Vec<String>) {
    let status = match m.workers.label(id) {
        "Unbound" => return,
        "Invalid bindings" => "Cannot read worker settings".into(),
        "Unavailable" => "Cannot check worker activity".into(),
        "Finished" => "Worker reports done. Task open.".into(),
        other => format!("Worker: {other}"),
    };
    lines.push(status);
    if let Some(hint) = m.workers.activity(id).and_then(|a| a.hint.as_ref()) {
        lines.push(format!("Activity: {hint}"));
    }
    if let Some(pane) = m.workers.verified_pane(id) {
        lines.push(format!("Herdr pane: {pane}"));
    }
}

pub(super) fn summary(t: &Task) -> String {
    let line = match (&t.duty.delivery, t.reply, &t.question) {
        (Delivery::Unknown, _, _) => "Check before resending".into(),
        (_, Some(receipt), _) => receipt.detail().into(),
        (_, _, Some(q)) if q.editable() => "Open Inbox to reply".into(),
        (_, _, Some(_)) => "Private text hidden".into(),
        _ => hold_or_update(t).unwrap_or_else(|| format!("Next: {}", t.duty.next)),
    };
    if crate::reply::private_text(&line) {
        return "Open task for details".into();
    }
    line
}
