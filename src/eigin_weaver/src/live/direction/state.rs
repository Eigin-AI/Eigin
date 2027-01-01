//! Keep the reviewed round and source stable across refreshes and resizes.
use crate::{
    Repository,
    discussion::{Discussion, Round, Source, Status},
};

#[derive(Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Home,
    Compose,
    Confirm,
    History,
    Full,
}

#[derive(Default)]
pub(in crate::live) struct Direction {
    pub(in crate::live) fallback: Option<&'static str>,
    pub(in crate::live) progress: Option<super::progress::Browser>,
    pub(super) mode: Mode,
    pub(in crate::live) feedback: Option<&'static str>,
    pub(super) guide: Option<crate::live::model::Entry>,
    pub(super) source: Option<Source>,
    pub(super) thread: Discussion,
    pub(super) failed: bool,
    pub(super) draft: String,
    pub(super) editing: Option<(Source, Option<Round>)>,
    pub(super) confirming: Option<Round>,
    pub(super) before: bool,
    pub(super) scroll: u16,
    pub(super) notice: String,
}

impl Direction {
    /// Include discussion text kept after leaving the editor.
    pub fn unsent(&self) -> &str {
        &self.draft
    }

    /// Keep linked duties fresh without changing the open proposal.
    pub fn observe(&mut self, snapshot: Option<&eigin_weaver::Snapshot>) {
        if let Some(browser) = &mut self.progress {
            browser.plan.refresh(snapshot);
        }
    }

    /// Reload the discussion and invalidate a changed confirmation.
    pub fn refresh(&mut self, repo: &Repository) {
        if self.guide.is_some() {
            return;
        }
        let source = Source::read(&repo.root).ok();
        let thread = Discussion::load(repo);
        self.failed = thread.is_err();
        let thread = thread.unwrap_or_default();
        if self.thread.latest() != thread.latest() || self.source != source {
            if self.mode == Mode::Home {
                self.reset();
            }
            if self.mode == Mode::Confirm {
                self.reset();
                self.notice = "Changed. Review before accepting.".into();
            }
        }
        self.source = source;
        self.thread = thread;
    }

    /// Require a fresh confirmation after a resize.
    pub fn resized(&mut self) {
        if self.mode == Mode::Confirm {
            self.reset();
            self.notice = "Resized. Press a to review again.".into();
        }
    }

    pub(super) fn reset(&mut self) {
        self.mode = Mode::Home;
        self.scroll = 0;
        self.before = false;
        self.confirming = None;
        self.editing = None;
        self.notice.clear();
    }

    pub(super) fn stale(&self) -> bool {
        self.thread
            .latest()
            .is_some_and(|r| Some(&r.source) != self.source.as_ref())
    }

    pub(super) fn can_accept(&self) -> bool {
        !self.failed
            && !self.stale()
            && self
                .thread
                .latest()
                .is_some_and(|r| r.status == Status::Proposed)
    }
}
