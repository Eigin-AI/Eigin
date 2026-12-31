//! Read a track without entering the discussion editor.
use super::{Model, Page};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::live) enum Entry {
    Goal,
    Constraints,
    Milestones,
    Strategy,
}

impl Entry {
    pub fn label(self) -> &'static str {
        match self {
            Self::Goal => "Goal",
            Self::Constraints => "Constraints",
            Self::Milestones => "Milestones",
            Self::Strategy => "Strategy",
        }
    }
}

impl Model {
    pub fn entries(&self) -> &'static [Entry] {
        use Entry::*;
        if self.weaver() {
            &[Goal, Constraints, Strategy, Milestones]
        } else {
            &[Goal, Milestones]
        }
    }

    pub fn guide_selected(&self) -> bool {
        !self.is_local() || self.tasks.is_empty() || self.guide_focus
    }

    pub(super) fn enter_overview(&mut self) {
        if self.is_local() || self.weaver() {
            self.open_selection();
        } else {
            self.open_plan();
        }
    }

    pub(super) fn open_selection(&mut self) {
        if self.guide_selected() {
            self.open(Page::Guide);
        } else if self.task().is_some() {
            self.open(Page::Task);
        }
    }

    pub(super) fn browse_tasks(&mut self, delta: isize) {
        if self.tasks.is_empty() {
            return;
        }
        if self.guide_focus {
            if delta > 0 {
                self.guide_focus = false;
                self.selected = Some(0);
            }
        } else if delta < 0 && self.selected == Some(0) {
            self.guide_focus = true;
        } else {
            let last = self.tasks.len() - 1;
            self.selected = Some(
                self.selected
                    .map_or(0, |i| i.saturating_add_signed(delta).min(last)),
            );
        }
    }

    pub(super) fn read_entry(&mut self) {
        let entry = self.entries()[self.entry];
        if self.weaver() {
            self.direction.read_entry(entry);
            self.open(Page::Direction);
        } else if entry == Entry::Goal {
            self.goal_from = Page::Guide;
            self.open(Page::Goal);
        } else {
            self.open(Page::Plan);
        }
    }
}
