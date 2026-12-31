//! Read questions here and answer manually in the configured Orchestrator chat.
use super::{Model, choice, row, text, window};
use ratatui::prelude::*;

pub(super) fn heading(f: &mut Frame, a: Rect, m: &Model, title: &str) {
    let count = m.inbox.items.len();
    let label = if m.replies.book.is_none() {
        "i Inbox (?)".into()
    } else {
        format!("i Inbox ({count})")
    };
    let width = a.width.saturating_sub(label.len() as u16 + 1);
    let full = format!("{title} / Tasks");
    let name = if text(&full).width() <= usize::from(width) {
        &full
    } else {
        "Tasks"
    };
    row(f, Rect { width, ..a }, 0, text(name).bold());
    row(f, a, 0, text(label).right_aligned().bold());
}

pub(super) fn list(f: &mut Frame, a: Rect, m: &Model) -> &'static str {
    let inbox = &m.inbox;
    let count = inbox.items.len();
    let total = if m.replies.book.is_none() {
        "?".into()
    } else {
        count.to_string()
    };
    row(
        f,
        a,
        0,
        text(format!(
            "Inbox ({total}) · {}",
            m.local.as_deref().unwrap_or_default()
        ))
        .bold(),
    );
    let drafts = !m.replies.drafts.is_empty();
    let notice = list_notice(m);
    let start = if notice.is_empty() {
        1
    } else {
        row(f, a, 1, text(notice).bold());
        2
    };
    if count == 0 {
        row(f, a, 2, text("No questions waiting"));
        return if drafts {
            "d Drafts  Esc Tasks  q quit"
        } else {
            "Esc Tasks  q quit"
        };
    }
    let height = usize::from(a.height.saturating_sub(start) / 2);
    for (n, i) in window(inbox.selected, count, height).enumerate() {
        let item = &inbox.items[i];
        let y = start + 2 * n as u16;
        row(f, a, y, choice(item.target.preview(), i == inbox.selected));
        row(
            f,
            a,
            y + 1,
            text(format!(
                "  {} · Task {}",
                source(m, &item.target),
                item.number
            ))
            .dim(),
        );
    }
    if drafts {
        "↑↓ ↵ open  d Drafts  Esc Tasks"
    } else {
        "↑↓ select  ↵ open  Esc Tasks"
    }
}

fn source<'a>(m: &Model, target: &'a crate::reply::Question) -> &'a str {
    if m.heartbeat
        .block
        .as_ref()
        .is_some_and(|b| &b.target == target)
    {
        "Track blocked"
    } else {
        requester(&target.owner)
    }
}

fn requester(owner: &str) -> &str {
    match owner {
        "Ops" => "Orchestrator",
        value if value.contains(['/', '\\']) || value.contains(".jsonl") => "Owner unavailable",
        value => value,
    }
}

pub(super) fn question(m: &Model, width: u16) -> Vec<String> {
    let Some(item) = m.inbox.current() else {
        return Vec::new();
    };
    let track = m.local.as_deref().unwrap_or_default();
    let mut lines = vec![
        format!("Track: {track} · Task {}", item.number),
        format!("From: {}", requester(&item.target.owner)),
        item.target.preview().into(),
        if m.replies.book.is_none() {
            "Replies unavailable"
        } else {
            m.replies.notice
        }
        .into(),
    ];
    if let Some(b) = m
        .heartbeat
        .block
        .as_ref()
        .filter(|b| b.target == item.target)
    {
        lines.insert(1, "Track blocked".into());
        lines.extend([
            format!("Why: {}", b.why),
            format!("Recommend: {}", b.recommend),
            format!("Resume: {}", b.resume),
        ]);
        return lines;
    }
    if let Some(pane) = m
        .workers
        .ops_pane()
        .filter(|p| p.len() + "Herdr pane: ".len() <= usize::from(width))
    {
        lines.push("Answer in Orchestrator chat".into());
        lines.push(format!("Herdr pane: {pane}"));
        lines.push("Check the task before replying.".into());
    } else {
        lines.push("Orchestrator unavailable".into());
        lines.push("No verified Herdr pane".into());
    }
    lines.push(format!("Task: {}", item.target.task));
    lines
}

fn list_notice(m: &Model) -> &'static str {
    if m.replies.book.is_none() {
        "Replies unavailable"
    } else if let Some(target) = &m.replies.last_saved {
        m.replies
            .status(target)
            .map_or(m.replies.notice, |r| r.detail())
    } else {
        m.replies.notice
    }
}
