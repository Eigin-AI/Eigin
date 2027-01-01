mod finished;
mod inbox;
mod replies;
mod tasks;

use super::model::{Model, Page};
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

pub(super) fn too_small(width: u16, height: u16, m: &Model) -> bool {
    m.outbox.hidden(width, height)
        || height < 4
        || width < 16
        || (m.replies.editing.is_some() && height < 6)
}

/// Reserve the session footer outside every dashboard page, including editors.
pub(super) fn dashboard_area(width: u16, height: u16, observing: bool) -> Rect {
    let rows = 1 + u16::from(observing && width < 88) + u16::from(observing && height >= 10);
    Rect::new(0, 0, width, height.saturating_sub(rows))
}

pub(super) fn draw(frame: &mut Frame, m: &mut Model) {
    let area = frame.area();
    if too_small(area.width, area.height, m) {
        let notice = if m.outbox.active() {
            "Resize for Outbox"
        } else if m.replies.editing.is_some() {
            "Resize to edit"
        } else {
            "q quit"
        };
        row(frame, area, 0, text(notice));
        return;
    }
    if m.outbox.active() {
        return m.outbox.draw(frame);
    }
    if replies::overlay(frame, area, m) {
        return;
    }
    if m.page == Page::Direction {
        super::direction::draw(frame, &mut m.direction);
        return;
    }
    draw_page(frame, m, area);
}

fn draw_page(frame: &mut Frame, m: &mut Model, area: Rect) {
    let [mut body, footer] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
    if area.width >= 88 && m.page == Page::Tracks {
        let [side, main] =
            Layout::horizontal([Constraint::Length(22), Constraint::Min(1)]).areas(body);
        tracks(frame, side, m);
        body = main;
    } else if m.page == Page::Tracks {
        tracks(frame, body, m);
        row(frame, footer, 0, text("q quit  ↑↓ tracks  → Enter open"));
        return;
    }
    heading(frame, body, m);
    let controls = content(frame, body, m);
    row(frame, footer, 0, text(controls));
}

fn heading(frame: &mut Frame, body: Rect, m: &Model) {
    let title = m
        .track()
        .map(|t| t.name.as_str())
        .or(m.browsing.as_deref())
        .unwrap_or("Weaver");
    if m.page == Page::Overview && m.is_local() {
        return inbox::heading(frame, body, m, title);
    }
    if let (Page::Plan, Some("weaver"), Some(message)) =
        (m.page, m.browsing.as_deref(), m.direction.fallback)
    {
        row(frame, body, 0, text(message).bold());
        return;
    }
    let page = match m.page {
        Page::Inbox => return,
        Page::Question => "Inbox",
        Page::Guide => "Goals & Plan",
        Page::Goal => "Goal",
        Page::Finished => "Finished",
        Page::Result => "Result",
        Page::Plan => "Plan",
        Page::Outcomes => "Outcomes",
        Page::InboxTask | Page::Task => "Task",
        _ if m.is_local() => "Tasks",
        _ => "Overview",
    };
    row(frame, body, 0, text(format!("{title} / {page}")).bold());
}

fn content(frame: &mut Frame, body: Rect, m: &mut Model) -> &'static str {
    match m.page {
        Page::Direction => unreachable!("direction owns its footer"),
        Page::Guide => guide(frame, body, m),
        Page::Overview | Page::Tracks => {
            overview(frame, body, m);
            match m.page {
                Page::Tracks => "q quit  ↑↓ tracks  → Enter open",
                _ if !m.is_local() => "→ open  ← back o Outbox t tracks",
                _ if body.width < 49 => "→↵ f Finished o Outbox ←t tracks",
                _ if m.browsing.as_deref() == Some("weaver") => {
                    "↑↓ →↵ f Finished o Outbox m discussion ←t tracks"
                }
                _ => "↑↓ →↵ f Finished o Outbox m plan ←t tracks q",
            }
        }
        Page::Inbox => inbox::list(frame, body, m),
        Page::Finished => finished::list(frame, body, m),
        Page::Plan => {
            plan(frame, body, m);
            "← Esc back i goal →↵ open q quit"
        }
        Page::Question => {
            details(frame, body, m);
            if m.reply_target().is_some() {
                "o Open task  r Reply  ↑↓ Esc"
            } else {
                "o Open task  ↑↓ scroll  Esc"
            }
        }
        Page::InboxTask | Page::Task => {
            details(frame, body, m);
            if m.task_link().is_some() {
                "i Open in Inbox ↑↓ scroll ← Esc"
            } else {
                "↑↓ scroll  ← Esc back  q quit"
            }
        }
        Page::Outcomes | Page::Goal | Page::Result => {
            details(frame, body, m);
            "q quit  ← Esc back  ↑↓ scroll"
        }
    }
}

fn guide(frame: &mut Frame, body: Rect, m: &Model) -> &'static str {
    let entries = m.entries();
    let height = body.height.saturating_sub(1);
    for (row_index, i) in window(m.entry, entries.len(), height.into()).enumerate() {
        row(
            frame,
            body,
            row_index as u16 + 1,
            choice(entries[i].label(), m.entry == i),
        );
    }
    "↑↓ select  → open  ← back"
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

// Reserve space for the controls below a long goal.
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
    if !m.is_local() {
        let y = if m.browsing.as_deref() == Some("weaver") {
            1
        } else {
            1 + goal_rows(f, a, m, 7)
        };
        row(f, a, y, choice("Goals & Plan", true));
        row(
            f,
            a,
            y + 1,
            text(m.error.unwrap_or("No local task data here")),
        );
    } else {
        tasks::list(f, a, m);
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

fn details(f: &mut Frame, a: Rect, m: &mut Model) {
    let (lines, separator) = match m.page {
        Page::Goal => (vec![goal(m)], "\n\n"),
        Page::Question => (inbox::question(m, a.width), "\n"),
        Page::Result => (finished::result(m), "\n\n"),
        Page::InboxTask | Page::Task => (tasks::details(m), "\n"),
        _ => (outcomes(m), "\n\n"),
    };
    let content = lines
        .iter()
        .map(|s| clean(s))
        .collect::<Vec<_>>()
        .join(separator);
    let area = Rect::new(a.x, a.y + 1, a.width, a.height - 1);
    let paragraph = Paragraph::new(content).wrap(Wrap { trim: true });
    m.scroll = m
        .scroll
        .min((paragraph.line_count(a.width) as u16).saturating_sub(area.height));
    f.render_widget(paragraph.scroll((m.scroll, 0)), area);
}

fn outcomes(m: &Model) -> Vec<String> {
    if let Some(item) = m.milestones().get(m.milestone) {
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
    }
}
