//! Navigation, draft editing and explicit confirmation.
use super::state::{Direction, Mode};
use crate::{
    Repository,
    discussion::{Discussion, MAX_TEXT, plain_text},
    live::model::Page,
};
use anyhow::{Context, Result, ensure};
use crossterm::event::KeyCode;

impl Direction {
    /// Whether keystrokes go to the feedback draft.
    pub fn composing(&self) -> bool {
        self.mode == Mode::Compose
    }

    /// Append plain text to the active draft within its byte limit.
    pub fn paste(&mut self, value: &str) {
        if !self.composing() {
            return;
        }
        if self.draft.len() + value.len() > MAX_TEXT || !plain_text(value) {
            self.notice = "Use plain text, up to 4096 bytes".into();
            return;
        }
        self.draft.push_str(value);
        self.notice.clear();
    }

    /// Handle one key and return any requested page change.
    pub fn key(&mut self, repo: &Repository, key: KeyCode) -> Option<Page> {
        if self.guide.is_some() {
            return self.guide_key(repo, key);
        }
        if self.browsing(repo, key) {
            return None;
        }
        self.discussion_key(repo, key)
    }

    fn discussion_key(&mut self, repo: &Repository, key: KeyCode) -> Option<Page> {
        if self.composing() {
            self.edit(repo, key);
            return None;
        }
        match key {
            KeyCode::Esc if self.mode == Mode::Home => return Some(Page::Overview),
            KeyCode::Left if matches!(self.mode, Mode::Full | Mode::History) => self.reset(),
            KeyCode::Esc => self.reset(),
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Char('y') if self.mode == Mode::Confirm => self.accept(repo),
            _ if self.mode == Mode::Home => return self.home_key(key),
            _ => (),
        }
        None
    }

    fn home_key(&mut self, key: KeyCode) -> Option<Page> {
        match key {
            KeyCode::Char('m') => return Some(Page::Plan),
            KeyCode::Char('p') if self.progress.is_some() => {
                return Some(Page::Plan);
            }
            KeyCode::Char('i') => self.mode = Mode::Full,
            KeyCode::Char('h') => self.mode = Mode::History,
            KeyCode::Left if self.can_accept() => self.before = true,
            KeyCode::Right => self.before = false,
            KeyCode::Enter | KeyCode::Char('r') if !self.failed => {
                let source = self.source.clone()?;
                self.editing = Some((source, self.thread.current.clone()));
                self.mode = Mode::Compose;
            }
            KeyCode::Char('a') if self.can_accept() && !self.before => {
                self.confirming = self.thread.current.clone();
                self.mode = Mode::Confirm;
            }
            _ => return None,
        }
        self.notice.clear();
        self.scroll = 0;
        None
    }

    fn edit(&mut self, repo: &Repository, key: KeyCode) {
        match key {
            KeyCode::Char(c) => self.paste(&c.to_string()),
            KeyCode::Backspace => {
                self.draft.pop();
                self.notice.clear();
            }
            KeyCode::Esc => self.reset(),
            KeyCode::Enter => match self.send(repo) {
                Ok(()) => {
                    self.draft.clear();
                    self.reset();
                    self.refresh(repo);
                }
                Err(error) => self.notice = error.to_string(),
            },
            _ => (),
        }
    }

    fn send(&self, repo: &Repository) -> Result<()> {
        let (source, expected) = self.editing.as_ref().context("No draft")?;
        ensure!(
            !self.failed
                && self.source.as_ref() == Some(source)
                && expected.as_ref() == self.thread.latest(),
            "Changed. Esc to compare; draft kept."
        );
        Discussion::send(repo, source, expected.as_ref(), self.draft.trim())
    }

    fn accept(&mut self, repo: &Repository) {
        let Some(shown) = self.confirming.take() else {
            return;
        };
        let result = Discussion::accept(repo, &shown);
        self.reset();
        self.refresh(repo);
        if let Err(error) = result {
            self.notice = error.to_string();
        }
    }
}
