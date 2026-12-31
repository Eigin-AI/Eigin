use super::{Mode, Outbox, Session};
use crate::outbox::Message;
use ratatui::{
    prelude::*,
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};

impl Outbox {
    pub fn hidden(&self, width: u16, height: u16) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| height < 7 || usize::from(width) < (s.track.len() + 10).max(30))
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let Some(s) = &mut self.session else { return };
        let draft = self.drafts.get(&s.target());
        let text = draft.map_or("", |d| d.text.as_str());
        let [title, status, body, keys] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let mut heading = format!("Outbox · {}", s.track);
        if let Some(section) = s.section {
            heading.push_str(&format!(" · {section}"));
        }
        frame.render_widget(Line::from(heading).bold(), title);
        let (heading, actions) = s.controls(text);
        frame.render_widget(Line::from(heading).bold(), status);
        frame.render_widget(Line::from(actions), keys);
        match s.mode {
            Mode::List => s.list(frame, body),
            Mode::Read => {
                if let Some(m) = s.messages().get(s.selected) {
                    let text = m.text.clone();
                    s.text(frame, body, text);
                }
            }
            Mode::Edit => s.text(frame, body, format!("{text}▏")),
            Mode::Review => {
                if let Some(message) = draft.and_then(|d| d.reviewed.as_ref()) {
                    s.text(frame, body, message.text.clone());
                }
            }
        }
    }
}

fn label(m: &Message) -> &'static str {
    if m.acknowledged {
        "Acknowledged"
    } else {
        "Queued"
    }
}

impl Session {
    fn controls(&self, draft: &str) -> (&'static str, &'static str) {
        let (status, keys) = match self.mode {
            Mode::List if !draft.is_empty() => {
                (self.list_status(draft), "n Edit  ↑↓ → read  ← Esc back")
            }
            Mode::List => (self.list_status(draft), "n New  ↑↓ → read  ← Esc back"),
            Mode::Read => (
                self.messages()
                    .get(self.selected)
                    .map_or("Unavailable", label),
                "↑↓ read  ← Esc Outbox",
            ),
            Mode::Edit => ("Feedback for Orchestrator", "Enter review  Esc keep draft"),
            Mode::Review => ("Review · local queue only", "y Queue  ↑↓ read  Esc edit"),
        };
        (
            if self.notice.is_empty() {
                status
            } else {
                self.notice
            },
            keys,
        )
    }

    fn list_status(&self, draft: &str) -> &'static str {
        if self.book.is_none() {
            return "Outbox unavailable";
        }
        if !draft.is_empty() {
            return "Draft kept until quit";
        }
        if self.messages().is_empty() {
            "No feedback queued"
        } else {
            "Local · manual pickup"
        }
    }

    fn list(&self, frame: &mut Frame, area: Rect) {
        let items = self
            .messages()
            .iter()
            .map(|m| ListItem::new(format!("{} · {}", label(m), m.text)));
        let list = List::new(items)
            .highlight_symbol("> ")
            .highlight_style(Style::new().bold());
        let mut state = ListState::default().with_selected(Some(self.selected));
        frame.render_stateful_widget(list, area, &mut state);
    }

    fn text(&mut self, frame: &mut Frame, area: Rect, text: String) {
        let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
        let end = paragraph
            .line_count(area.width)
            .saturating_sub(area.height.into()) as u16;
        self.scroll = if self.mode == Mode::Edit {
            end
        } else {
            self.scroll.min(end)
        };
        frame.render_widget(paragraph.scroll((self.scroll, 0)), area);
    }
}
