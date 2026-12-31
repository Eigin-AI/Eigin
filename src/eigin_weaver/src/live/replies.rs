//! Drafts belong to one viewer and never follow a selection change.
use super::model::{Model, Page};
use crate::{
    Repository,
    discussion::{MAX_TEXT, plain_text},
    reply::{Book, Question},
};
use crossterm::event::KeyCode;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Receipt {
    Saved,
    Acknowledged,
    Unavailable,
}

impl Receipt {
    pub fn detail(self) -> &'static str {
        match self {
            Self::Acknowledged => "Locally acknowledged",
            Self::Saved => "Saved locally · Not sent",
            Self::Unavailable => "Replies unavailable",
        }
    }

    pub fn label(self, held: bool) -> &'static str {
        match (self, held) {
            (Self::Acknowledged, _) => "Local ack",
            (Self::Saved, true) => "Held · Saved",
            (Self::Saved, false) => "Reply saved",
            (Self::Unavailable, true) => "Held · Check reply",
            (Self::Unavailable, false) => "Check reply",
        }
    }
}

#[derive(Default)]
pub(super) struct Replies {
    pub book: Option<Book>,
    pub drafts: BTreeMap<Question, String>,
    pub editing: Option<Question>,
    pub recovery: Option<usize>,
    pub scroll: u16,
    pub last_saved: Option<Question>,
    pub notice: &'static str,
}

impl Replies {
    pub fn status(&self, q: &Question) -> Option<Receipt> {
        match &self.book {
            None => Some(Receipt::Unavailable),
            Some(b) if b.acknowledged(q) => Some(Receipt::Acknowledged),
            Some(b) if b.answered(q) => Some(Receipt::Saved),
            _ => None,
        }
    }

    pub fn insert(&mut self, value: &str) {
        let Some(target) = &self.editing else { return };
        let draft = self.drafts.entry(target.clone()).or_default();
        if draft.len() + value.len() > MAX_TEXT || !plain_text(value) {
            self.notice = "Plain text only · 4096 bytes";
            return;
        }
        draft.push_str(value);
        self.notice = "";
    }

    fn browse(&mut self, index: usize, key: KeyCode) {
        match key {
            KeyCode::Esc => self.recovery = None,
            KeyCode::Left | KeyCode::Right => {
                let delta = if key == KeyCode::Left { -1 } else { 1 };
                self.recovery = Some(
                    index
                        .saturating_add_signed(delta)
                        .min(self.drafts.len() - 1),
                );
                self.scroll = 0;
            }
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            _ => (),
        }
    }
}

impl Model {
    pub fn reply_target(&self) -> Option<&Question> {
        self.replies.book.as_ref()?;
        let q = &self.inbox.current()?.target;
        q.editable().then_some(q)
    }

    pub fn reply_key(&mut self, repo: &Repository, key: KeyCode) -> bool {
        if let Some(target) = self.replies.editing.clone() {
            self.edit_reply(repo, key, target);
            return true;
        }
        if let Some(index) = self.replies.recovery {
            self.replies.browse(index, key);
            return true;
        }
        self.replies.notice = "";
        self.replies.last_saved = None;
        match (self.page, key) {
            (Page::Task | Page::InboxTask, KeyCode::Char('i')) => self.open_task_question(repo),
            (Page::Question, KeyCode::Char('o')) => self.open_question_task(),
            (Page::Question, KeyCode::Char('r')) => {
                self.replies.editing = self.reply_target().cloned()
            }
            (Page::Inbox | Page::Overview, KeyCode::Char('d'))
                if !self.replies.drafts.is_empty() =>
            {
                self.replies.recovery = Some(0);
                self.replies.scroll = 0;
            }
            _ => return false,
        }
        true
    }

    fn edit_reply(&mut self, repo: &Repository, key: KeyCode, target: Question) {
        let r = &mut self.replies;
        match key {
            KeyCode::Char(c) => r.insert(&c.to_string()),
            KeyCode::Backspace => {
                if let Some(draft) = r.drafts.get_mut(&target) {
                    draft.pop();
                }
                r.notice = "";
            }
            KeyCode::Esc => {
                r.editing = None;
                r.drafts.retain(|_, s| !s.is_empty());
                r.notice = if r.drafts.contains_key(&target) {
                    "Draft kept until quit"
                } else {
                    ""
                };
            }
            KeyCode::Enter => self.save_reply(repo, target),
            _ => (),
        }
    }

    fn save_reply(&mut self, repo: &Repository, target: Question) {
        let answer = self.replies.drafts.get(&target).map_or("", String::as_str);
        if answer.trim().is_empty() {
            self.replies.notice = "Write a reply first";
            return;
        }
        if self.reply_target() != Some(&target) || Book::submit(repo, &target, answer).is_err() {
            self.replies.notice = "Save blocked · draft kept";
            return;
        }
        self.replies.drafts.remove(&target);
        self.replies.editing = None;
        self.replies.last_saved = Some(target.clone());
        self.replies.notice = Receipt::Saved.detail();
        self.leave_question(false);
        self.replies.book = Book::load(repo).ok();
        if let Some(t) = self
            .tasks
            .iter_mut()
            .find(|t| t.question.as_ref() == Some(&target))
        {
            t.reply = Some(Receipt::Saved);
        }
        self.refresh_inbox();
    }
}

impl Model {
    pub fn prior_ack(&self, task: &eigin_weaver::Duty) -> Option<String> {
        let revision = self.replies.book.as_ref()?.prior_ack(
            self.local.as_deref()?,
            &task.id,
            task.revision(),
        )?;
        Some(format!("Local ack · reply rev {revision}"))
    }
}
