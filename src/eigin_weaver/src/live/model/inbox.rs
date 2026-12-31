//! Project requests independently of the selected task and the editor's pinned target.
use super::{Model, Page, Task};
use crate::{
    Repository,
    reply::{Book, Question},
};
use eigin_weaver::State;

impl Task {
    pub fn decision(&self) -> Option<&str> {
        if self.reply.is_some() || !matches!(self.duty.state, State::Waiting(_)) {
            return None;
        }
        self.question.as_ref().map(Question::preview)
    }
}

#[derive(PartialEq)]
pub(in crate::live) struct Request {
    pub number: usize,
    pub target: Question,
}

#[derive(Default)]
pub(in crate::live) struct Inbox {
    pub items: Vec<Request>,
    pub selected: usize,
    pub question_scroll: u16,
    pub(super) origin: Option<(Page, u16)>,
}

impl Inbox {
    pub fn current(&self) -> Option<&Request> {
        self.items.get(self.selected)
    }
}

impl Model {
    pub fn task_link(&self) -> Option<usize> {
        let task = match self.page {
            Page::Task => self.task()?,
            Page::InboxTask => self.inbox_task()?,
            _ => return None,
        };
        let target = task.question.as_ref()?;
        if task.reply.is_some() {
            return None;
        }
        self.inbox
            .items
            .iter()
            .position(|item| &item.target == target)
    }

    pub(in crate::live) fn open_task_question(&mut self, repo: &Repository) {
        let Some(index) = self.task_link() else {
            return;
        };
        let target = &self.inbox.items[index].target;
        // A task or reply may have changed since the last frame.
        let Ok(Some(state)) = repo.load() else { return };
        let Ok(book) = Book::load(repo) else { return };
        if !target.current(&state) || book.answered(target) {
            return;
        }
        if self.page == Page::InboxTask {
            return self.back();
        }
        let origin = (self.page, self.scroll);
        self.open(Page::Question);
        self.inbox.origin = Some(origin);
        self.inbox.selected = index;
    }

    pub(in crate::live) fn leave_question(&mut self, restore_scroll: bool) {
        let (page, scroll) = self.inbox.origin.unwrap_or((Page::Inbox, 0));
        self.open(page);
        if restore_scroll {
            self.scroll = scroll;
        }
    }

    pub(in crate::live) fn open_question_task(&mut self) {
        if self.inbox.origin.is_some() {
            self.leave_question(true);
        } else {
            self.inbox.question_scroll = self.scroll;
            self.open(Page::InboxTask);
        }
    }

    pub fn inbox_task(&self) -> Option<&Task> {
        let number = self.inbox.current()?.number;
        self.tasks.iter().find(|t| t.number == number)
    }

    pub(in crate::live) fn refresh_inbox(&mut self) {
        let items: Vec<_> = self
            .tasks
            .iter()
            .filter(|task| {
                matches!(
                    task.reply,
                    None | Some(crate::live::replies::Receipt::Unavailable)
                )
            })
            .filter_map(|task| {
                Some(Request {
                    number: task.number,
                    target: task.question.clone()?,
                })
            })
            .collect();
        let old = self.inbox.current();
        let selected = old
            .and_then(|request| items.iter().position(|item| item.number == request.number))
            .unwrap_or(0);
        if matches!(self.page, Page::Question | Page::InboxTask) && items.get(selected) != old {
            self.leave_question(false);
        }
        self.inbox.items = items;
        self.inbox.selected = selected;
    }
}
