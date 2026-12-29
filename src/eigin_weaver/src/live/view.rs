use super::model::{Model, Page, Task};
use eigin_weaver::State;
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};

pub(super) fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .collect()
}

fn row(frame: &mut Frame, area: Rect, y: u16, line: Line<'static>) {
    if let Some(rect) = area.rows().nth(y.into()) {
        frame.render_widget(line, rect);
    }
}

fn text(value: impl AsRef<str>) -> Line<'static> {
    Line::from(clean(value.as_ref()))
}

fn choice(value: impl AsRef<str>, selected: bool) -> Line<'static> {
    let pointer = if selected { "> " } else { "  " };
    let line = text(format!("{pointer}{}", value.as_ref()));
    if selected { line.bold() } else { line }
}

fn window(index: usize, count: usize, height: usize) -> std::ops::Range<usize> {
    let first = index
        .saturating_sub(height / 2)
        .min(count.saturating_sub(height));
    first..(first + height).min(count)
}

pub(super) fn too_small(width: u16, height: u16) -> bool {
    height < 4 || width < 16
}

pub(super) fn draw(frame: &mut Frame, m: &mut Model) {
    let area = frame.area();
    if too_small(area.width, area.height) {
        row(frame, area, 0, text("q quit"));
        return;
    }
    if m.page == Page::Direction {
        super::direction::draw(frame, &mut m.direction);
        return;
    }
    let [mut body, footer] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    if area.width >= 88 && matches!(m.page, Page::Overview | Page::Tracks) {
        let [side, main] =
            Layout::horizontal([Constraint::Length(22), Constraint::Min(1)]).areas(body);
        tracks(frame, side, m);
        body = main;
    } else if m.page == Page::Tracks {
        tracks(frame, body, m);
        row(frame, footer, 0, text("q quit  ↑↓ tracks  Enter open"));
        return;
    }
    heading(frame, body, m);
    let keys = content(frame, body, m);
    row(frame, footer, 0, text(format!("q quit  {keys}")));
}

fn heading(frame: &mut Frame, body: Rect, m: &Model) {
    let title = m
        .track()
        .map(|t| t.name.as_str())
        .or(m.browsing.as_deref())
        .unwrap_or("Weaver");
    let page = match m.page {
        Page::Goal => "Goal",
        Page::Plan => "Plan",
        Page::Outcomes => "Outcomes",
        Page::Task | Page::Details => "Task",
        _ => "Overview",
    };
    row(frame, body, 0, text(format!("{title} / {page}")).bold());
}

fn content(frame: &mut Frame, body: Rect, m: &mut Model) -> &'static str {
    match m.page {
        Page::Direction => unreachable!("direction owns its footer"),
        Page::Overview | Page::Tracks => {
            overview(frame, body, m);
            if m.page == Page::Tracks {
                "↑↓ tracks  Enter open"
            } else {
                "m Goals & Plan  t tracks"
            }
        }
        Page::Plan => {
            plan(frame, body, m);
            "Esc back i goal ↵ open"
        }
        Page::Task => {
            task(frame, body, m);
            "Esc back  Enter details"
        }
        Page::Details | Page::Outcomes | Page::Goal => {
            details(frame, body, m);
            "Esc back  ↑↓ scroll"
        }
    }
}

fn tracks(f: &mut Frame, a: Rect, m: &Model) {
    row(f, a, 0, text("Tracks").bold());
    let message = m.error.unwrap_or(if m.local.is_none() {
        "No local selection"
    } else {
        "Select a track"
    });
    row(f, a, 1, text(message));
    let index = m
        .tracks
        .iter()
        .position(|t| Some(&t.id) == m.browsing.as_ref())
        .unwrap_or(0);
    for (line, i) in window(index, m.tracks.len(), a.height as usize - 3).enumerate() {
        let t = &m.tracks[i];
        let suffix = if !m.unavailable && Some(&t.id) == m.local.as_ref() {
            " · local"
        } else {
            ""
        };
        row(
            f,
            a,
            line as u16 + 3,
            choice(
                format!("{}{suffix}", t.name),
                m.page == Page::Tracks && Some(&t.id) == m.browsing.as_ref(),
            ),
        );
    }
    if m.local.is_none() {
        row(f, a, 2, text("Setup: track README"));
    }
}

fn goal(m: &Model) -> String {
    match m.track() {
        Some(t) if t.id == "weaver" => format!("Published goal: {}", t.goal),
        Some(t) => t.goal.clone(),
        None => "Plan unavailable".into(),
    }
}

// Keep space for the task summary and two mobile rows, even with a long goal.
fn goal_rows(f: &mut Frame, a: Rect, m: &Model, reserved: u16) -> u16 {
    let available = a.height.saturating_sub(reserved + 1);
    if available == 0 {
        return 0;
    }
    let value = clean(&goal(m));
    let paragraph = Paragraph::new(value.as_str()).wrap(Wrap { trim: true });
    let height = paragraph.line_count(a.width);
    if height > usize::from(available) {
        row(f, a, 1, text(goal_preview(&value, a.width)));
        return 1;
    }
    f.render_widget(paragraph, Rect::new(a.x, a.y + 1, a.width, height as u16));
    height as u16
}

fn goal_preview(value: &str, width: u16) -> String {
    let mut line = String::new();
    for word in value.split_whitespace() {
        let next = format!("{line}{word} ");
        if Line::from(next.as_str()).width() >= usize::from(width) {
            break;
        }
        line = next;
    }
    format!("{}…", line.trim_end())
}

fn overview(f: &mut Frame, a: Rect, m: &Model) {
    let y = 1 + goal_rows(f, a, m, 7);
    if !m.is_local() {
        row(
            f,
            a,
            y + 1,
            text(m.error.unwrap_or("No local task data here")),
        );
        return;
    }
    if m.tasks.is_empty() {
        row(f, a, y + 1, text("No open tasks"));
        return;
    }
    row(f, a, y, text(attention(m)));
    row(f, a, y + 1, text(activity(m, a.width)));
    tasks(f, a, m, y + 3);
}

fn attention(m: &Model) -> String {
    let input = m
        .tasks
        .iter()
        .find_map(|t| t.input().map(|s| format!("Needs input #{}: {s}", t.number)));
    let pauses = m
        .tasks
        .iter()
        .filter(|t| matches!(t.duty.state, State::Held { .. }))
        .count();
    input.unwrap_or_else(|| format!("{} open · {pauses} paused", m.tasks.len()))
}

fn activity(m: &Model, width: u16) -> String {
    let notices = m.tasks.iter().filter(|t| t.notice().is_some()).count();
    let statuses = m
        .tasks
        .iter()
        .filter_map(|t| m.workers.activity(&t.duty.id))
        .collect::<Vec<_>>();
    let running = statuses.iter().filter(|w| w.status == "Running").count();
    let unknown = m.tasks.len() - statuses.len();
    let live = if statuses.is_empty() {
        "Activity unknown".into()
    } else if unknown == 0 {
        format!("{running} running")
    } else {
        format!("{running} running · {unknown} unknown")
    };
    let summary = format!("Notices: {notices} · {live}");
    if Line::from(summary.as_str()).width() > usize::from(width) {
        format!("!{notices} · {live}")
    } else {
        summary
    }
}

fn clipped(value: &str, limit: usize) -> String {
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

fn task_label(t: &Task, width: u16) -> String {
    let prefix = format!("{} ", t.number);
    let flag = if t.notice().is_some() { " !" } else { "" };
    let room = usize::from(width).saturating_sub(prefix.len() + 3 + flag.len());
    let status = match &t.duty.state {
        State::Waiting(wait) if t.status == eigin_weaver::Status::Waiting => clipped(
            &format!("Waiting for {}", wait.event),
            room.saturating_sub(5),
        ),
        _ => t.label().to_owned(),
    };
    let id = clipped(
        &t.duty.id,
        room.saturating_sub(Line::from(status.as_str()).width()),
    );
    format!("{prefix}{id} · {status}{flag}")
}

fn tasks(f: &mut Frame, a: Rect, m: &Model, start: u16) {
    let desktop = a.width >= 75;
    let height = if desktop { 1 } else { 2 };
    let capacity = a.height.saturating_sub(start) / height;
    for (n, i) in window(m.selected.unwrap_or(0), m.tasks.len(), capacity as usize).enumerate() {
        let t = &m.tasks[i];
        let id = &t.duty.id;
        let worker = m.workers.label(id);
        let hint = m
            .workers
            .activity(id)
            .and_then(|w| w.hint.clone())
            .unwrap_or_else(|| format!("Next: {}", t.duty.next));
        let label = task_label(
            t,
            if desktop {
                34
            } else {
                a.width.saturating_sub(2)
            },
        );
        let y = start + n as u16 * height;
        let selected = m.selected == Some(i) && m.page == Page::Overview;
        if desktop {
            row(
                f,
                a,
                y,
                choice(format!("{label:<34} {worker:<12} {hint}"), selected),
            );
        } else {
            row(f, a, y, choice(label, selected));
            row(f, a, y + 1, text(format!("  {worker} · {hint}")));
        }
    }
}

fn plan(f: &mut Frame, a: Rect, m: &Model) {
    let start = 2 + goal_rows(f, a, m, 6);
    let items = m.milestones();
    if items.is_empty() {
        row(f, a, start, text("Milestones unavailable"));
        return;
    }
    let narrow = a.width < 70;
    let capacity = a.height.saturating_sub(start + if narrow { 2 } else { 0 });
    for (n, i) in window(m.milestone, items.len(), capacity as usize).enumerate() {
        let item = &items[i];
        let text = if narrow {
            item.name.clone()
        } else {
            format!("{:<16} {}", item.name, item.purpose)
        };
        row(f, a, start + n as u16, choice(text, i == m.milestone));
    }
    if narrow && a.height >= 5 {
        let text = clean(&items[m.milestone].purpose);
        f.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: true }),
            Rect::new(a.x, a.bottom() - 2, a.width, 2),
        );
    }
}

fn task(f: &mut Frame, a: Rect, m: &Model) {
    let Some(t) = m.task() else { return };
    let d = &t.duty;
    row(f, a, 1, text(task_label(t, a.width)));
    let action = match &d.state {
        State::Held { reason, .. } => t.input().unwrap_or(reason).into(),
        _ => format!("Next: {}", d.next),
    };
    row(f, a, 3, text(action));
    row(f, a, 4, text(format!("Owner: {}", d.owner)));
    row(f, a, 5, text(format!("Worker: {}", m.workers.label(&d.id))));
    if let Some(hint) = m.workers.activity(&d.id).and_then(|w| w.hint.as_ref()) {
        row(f, a, 2, text(format!("Now: {hint}")));
    }
    row(f, a, 6, text("Chat unavailable: no safe focus"));
    row(f, a, 8, choice("View details", true));
}

fn task_text(t: &Task) -> Vec<String> {
    let d = &t.duty;
    let mut lines = vec![
        format!("{} · {}", d.id, t.label()),
        format!("Owner: {}", d.owner),
    ];
    if let State::Held { reason, .. } = &d.state {
        lines.push(format!("Reason: {reason}"));
    }
    if let Some(n) = t.notice() {
        lines.push(format!("Follow-up: {:?} at {}", n.cause, n.observed));
    }
    lines.push(format!("Next: {}", d.next));
    if let State::Waiting(wait) | State::Held { wait, .. } = &d.state {
        lines.push(format!("Waiting for: {}", wait.event));
        lines.push(format!("Deadline: {}", wait.deadline));
    }
    lines
}

fn details(f: &mut Frame, a: Rect, m: &mut Model) {
    let lines = if m.page == Page::Goal {
        vec![goal(m)]
    } else if m.page == Page::Details {
        let mut lines = m.task().map(task_text).unwrap_or_default();
        if let Some(hint) = m
            .task()
            .and_then(|t| m.workers.activity(&t.duty.id))
            .and_then(|a| a.hint.as_ref())
        {
            lines.push(format!("Activity: {hint}"));
        }
        lines
    } else if let Some(item) = m.milestones().get(m.milestone) {
        let mut lines = vec![format!("{} · {}", item.name, item.heading)];
        if item.heading != item.purpose {
            lines.push(item.purpose.clone());
        }
        if item.outcomes.is_empty() {
            lines.push("Outcomes unavailable".into());
        }
        lines.extend(item.outcomes.clone());
        lines.push(format!(
            ".weaver/tracks/{}/milestones/{}.md",
            m.browsing.as_deref().unwrap_or_default(),
            item.id
        ));
        lines
    } else {
        vec!["Milestone unavailable".into()]
    };
    let content = lines
        .iter()
        .map(|s| clean(s))
        .collect::<Vec<_>>()
        .join("\n\n");
    let area = Rect::new(a.x, a.y + 1, a.width, a.height - 1);
    let paragraph = Paragraph::new(content).wrap(Wrap { trim: true });
    m.scroll = m
        .scroll
        .min((paragraph.line_count(a.width) as u16).saturating_sub(area.height));
    f.render_widget(paragraph.scroll((m.scroll, 0)), area);
}
