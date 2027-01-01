//! Keep unsent text readable after the foreground owner disappears.
use super::{model::Model, view};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub(super) fn show(
    model: &Model,
    screen: &mut Terminal<impl Backend>,
    stop: &AtomicBool,
) -> anyhow::Result<()> {
    let Some(mut recovery) = Recovery::from_model(model) else {
        return Ok(());
    };
    screen.clear()?;
    screen.draw(|frame| recovery.draw(frame))?;
    while !stop.load(Ordering::Relaxed) {
        if event::poll(Duration::from_millis(100))? {
            if !recovery.handle(event::read()?) {
                break;
            }
            screen.draw(|frame| recovery.draw(frame))?;
        }
    }
    Ok(())
}

struct Recovery<'a> {
    drafts: Vec<(String, &'a str)>,
    index: usize,
    scroll: u16,
}

impl<'a> Recovery<'a> {
    fn from_model(model: &'a Model) -> Option<Self> {
        let mut drafts: Vec<_> = model.outbox.unsent().collect();
        for text in model.replies.drafts.values().filter(|s| !s.is_empty()) {
            drafts.push(("Reply".into(), text.as_str()));
        }
        let discussion = model.direction.unsent();
        if !discussion.is_empty() {
            drafts.push(("Discussion".into(), discussion));
        }
        (!drafts.is_empty()).then_some(Self {
            drafts,
            index: 0,
            scroll: 0,
        })
    }

    fn draw(&mut self, frame: &mut Frame) {
        let [title, guide, body] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(frame.area());
        let (kind, text) = &self.drafts[self.index];
        let heading = format!(
            "Weaver stopped · Local draft {}/{} · {}",
            self.index + 1,
            self.drafts.len(),
            view::clean(kind)
        );
        frame.render_widget(Line::from(heading).bold(), title);
        frame.render_widget(
            "Ctrl-C discards and exits · Copy text now · ←/→ drafts · ↑/↓ scroll",
            guide,
        );
        if body.is_empty() {
            return;
        }
        let lines: Vec<_> = text
            .lines()
            .map(|line| Line::from(view::clean(line)))
            .collect();
        let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
        let last = paragraph
            .line_count(body.width)
            .saturating_sub(body.height.into());
        self.scroll = self.scroll.min(last.try_into().unwrap_or(u16::MAX));
        frame.render_widget(paragraph.scroll((self.scroll, 0)), body);
    }

    // Ordinary typing, including a queued 'q' or Enter, must never discard or send text.
    fn handle(&mut self, event: Event) -> bool {
        let Event::Key(key) = event else { return true };
        if key.kind == KeyEventKind::Release {
            return true;
        }
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return false,
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Left | KeyCode::Right => {
                let step = if key.code == KeyCode::Left {
                    self.drafts.len() - 1
                } else {
                    1
                };
                self.index = (self.index + step) % self.drafts.len();
                self.scroll = 0;
            }
            _ => (),
        }
        true
    }
}
