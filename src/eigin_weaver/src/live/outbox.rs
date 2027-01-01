//! Track-pinned viewer drafts. Only the explicit review action writes feedback.
mod render;

use crate::{
    Repository,
    discussion::{MAX_TEXT, plain_text},
    outbox::{Book, Message},
};
use crossterm::event::KeyCode;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Outbox {
    session: Option<Session>,
    drafts: BTreeMap<(String, Option<&'static str>), Draft>,
}

#[derive(Default)]
struct Draft {
    text: String,
    reviewed: Option<Message>,
}

#[derive(PartialEq)]
enum Mode {
    List,
    Read,
    Edit,
    Review,
}

struct Session {
    track: String,
    section: Option<&'static str>,
    mode: Mode,
    book: Option<Book>,
    selected: usize,
    scroll: u16,
    notice: &'static str,
}

impl Outbox {
    /// Include saved-aside section feedback as well as the open editor.
    pub fn unsent(&self) -> impl Iterator<Item = (String, &str)> {
        self.drafts
            .iter()
            .filter(|(_, draft)| !draft.text.is_empty())
            .map(|((track, section), draft)| {
                let label = match section {
                    Some(section) => format!("Feedback · {track} · {section}"),
                    None => format!("Outbox · {track}"),
                };
                (label, draft.text.as_str())
            })
    }

    pub fn open(&mut self, repo: &Repository, track: &str) {
        let book = Book::load(repo, track).ok();
        let selected = book
            .as_ref()
            .and_then(|b| b.messages.iter().position(|m| !m.acknowledged))
            .unwrap_or(0);
        self.session = Some(Session {
            track: track.into(),
            section: None,
            mode: Mode::List,
            book,
            selected,
            scroll: 0,
            notice: "",
        });
    }

    /// Overlay one pinned section without moving its underlying reader.
    pub fn feedback(&mut self, repo: &Repository, section: &'static str) {
        self.open(repo, "weaver");
        if let Some(s) = &mut self.session {
            s.section = Some(section);
            s.show(Mode::Edit);
        }
    }

    pub fn active(&self) -> bool {
        self.session.is_some()
    }

    pub fn editing(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| matches!(s.mode, Mode::Edit | Mode::Review))
    }

    pub fn refresh(&mut self, repo: &Repository) {
        if let Some(session) = &mut self.session {
            session.refresh(repo);
        }
    }

    pub fn resized(&mut self) {
        if let Some(s) = &mut self.session
            && s.mode == Mode::Review
        {
            s.show(Mode::Edit);
            s.notice = "Resized · review again";
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(s) = &mut self.session
            && s.mode == Mode::Edit
        {
            self.drafts.entry(s.target()).or_default().insert(s, text);
        }
    }

    pub fn key(&mut self, repo: &Repository, key: KeyCode) -> Option<&'static str> {
        let s = self.session.as_mut()?;
        match s.mode {
            Mode::List if matches!(key, KeyCode::Left | KeyCode::Esc) => self.session = None,
            Mode::List => s.list_key(key),
            Mode::Read => s.read_key(key),
            Mode::Edit | Mode::Review => {
                let draft = self.drafts.entry(s.target()).or_default();
                draft.key(s, repo, key);
                if s.section.is_some() && s.mode == Mode::List {
                    let receipt = s.notice;
                    self.session = None;
                    return Some(receipt);
                }
            }
        }
        None
    }
}

impl Session {
    fn target(&self) -> (String, Option<&'static str>) {
        (self.track.clone(), self.section)
    }

    fn prefix(&self) -> String {
        self.section
            .map_or_else(String::new, |name| format!("[{name}] "))
    }

    fn limit(&self) -> usize {
        MAX_TEXT - self.section.map_or(0, |name| name.len() + 3)
    }

    fn show(&mut self, mode: Mode) {
        self.mode = mode;
        self.scroll = 0;
        self.notice = "";
    }

    fn messages(&self) -> &[Message] {
        self.book.as_ref().map_or(&[], |book| &book.messages)
    }

    fn refresh(&mut self, repo: &Repository) {
        let next = Book::load(repo, &self.track).ok();
        // Never substitute another message under an open reader.
        if self.mode == Mode::Read {
            let old = self.messages().get(self.selected);
            let new = next.as_ref().and_then(|b| b.messages.get(self.selected));
            if old.map(|m| &m.id) != new.map(|m| &m.id) {
                self.show(Mode::List);
                self.notice = "Message unavailable";
            }
        }
        self.book = next;
        self.selected = self.selected.min(self.messages().len().saturating_sub(1));
    }

    fn list_key(&mut self, key: KeyCode) {
        let len = self.messages().len();
        match key {
            KeyCode::Char('n') => self.show(Mode::Edit),
            KeyCode::Enter | KeyCode::Right if len > 0 => self.show(Mode::Read),
            KeyCode::Down if self.selected + 1 < len => self.selected += 1,
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            _ => (),
        }
    }

    fn read_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Left | KeyCode::Esc => self.show(Mode::List),
            KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            _ => (),
        }
    }
}

impl Draft {
    fn insert(&mut self, s: &mut Session, value: &str) {
        if self.text.len() + value.len() > s.limit() || !plain_text(value) {
            s.notice = if s.section.is_some() {
                "Check length or plain text"
            } else {
                "Plain text only · 4096 bytes"
            };
            return;
        }
        self.text.push_str(value);
        self.reviewed = None;
        s.notice = "";
    }

    fn key(&mut self, s: &mut Session, repo: &Repository, key: KeyCode) {
        if s.mode == Mode::Review {
            match key {
                KeyCode::Char('y') => self.queue(s, repo),
                KeyCode::Esc | KeyCode::Left => s.show(Mode::Edit),
                _ => s.read_key(key),
            }
            return;
        }
        match key {
            KeyCode::Char(c) => self.insert(s, &c.to_string()),
            KeyCode::Backspace => {
                self.text.pop();
                self.reviewed = None;
                s.notice = "";
            }
            KeyCode::Esc => self.cancel(s),
            KeyCode::Enter => self.review(s, repo),
            _ => (),
        }
    }

    fn cancel(&self, s: &mut Session) {
        s.show(Mode::List);
        if s.section.is_some() {
            s.notice = if self.text.is_empty() {
                "Cancelled · f Feedback  ← Back"
            } else {
                "Draft kept · f Feedback  ← Back"
            };
        }
    }

    fn review(&mut self, s: &mut Session, repo: &Repository) {
        if self.text.trim().is_empty() {
            s.notice = "Write feedback first";
            return;
        }
        if self.reviewed.is_none() {
            self.reviewed =
                Message::new(repo, &s.track, &format!("{}{}", s.prefix(), self.text)).ok();
        }
        if self.reviewed.is_some() {
            s.show(Mode::Review);
        } else {
            s.notice = "Cannot prepare feedback";
        }
    }

    fn queue(&mut self, s: &mut Session, repo: &Repository) {
        let Some(message) = &self.reviewed else {
            return;
        };
        match Book::queue(repo, &s.track, message) {
            Ok(book) => {
                s.selected = book
                    .messages
                    .iter()
                    .position(|m| m.id == message.id)
                    .unwrap_or(0);
                s.book = Some(book);
                s.show(Mode::List);
                if s.section.is_some() {
                    s.notice = "Queued · f Feedback  ← Back";
                }
                *self = Self::default();
            }
            Err(_) => {
                s.show(Mode::Edit);
                s.notice = "Check Outbox · draft kept";
            }
        }
    }
}
