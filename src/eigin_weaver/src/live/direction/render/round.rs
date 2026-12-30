//! Present one version consistently in comparison, history and confirmation.
use super::{Lines, field, heading};
use crate::discussion::{Round, Status};
use ratatui::prelude::Line;

pub(super) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Queued => "Queued · awaiting receipt",
        Status::Received => "Waiting for Orchestrator",
        Status::Uncertain => "Delivery uncertain · reconcile",
        Status::Unavailable => "Orchestrator unavailable · check pin",
        Status::Proposed => "Proposal · not agreed",
        Status::Accepted => "Agreed locally",
    }
}

pub(super) fn before(r: &Round) -> Line<'static> {
    if r.base_version == 0 {
        heading(format!("Before v{} · track wording", r.version))
    } else {
        heading(format!(
            "Before v{} · agreed v{}",
            r.version, r.base_version
        ))
    }
}

pub(super) fn confirmation(r: &Round) -> Lines {
    let mut lines = vec![heading(format!("Accept locally v{}?", r.version))];
    lines.extend(proposal(r, false));
    lines.extend([
        Line::default(),
        Line::from("No execution or access granted."),
    ]);
    lines
}

pub(super) fn proposal(r: &Round, before: bool) -> Lines {
    let Some(p) = &r.proposal else {
        return Vec::new();
    };
    let pair = if before { r.base.clone() } else { p.wording() };
    let goal = field("Goal: ", &pair.goal);
    let next = field("Next: ", &pair.next);
    let (first, last) = if p.goal == r.base.goal {
        (next, goal)
    } else {
        (goal, next)
    };
    let mut lines = vec![first];
    if !before {
        lines.push(field("Why: ", &p.reason));
    }
    lines.push(last);
    lines
}
