//! A synchronous participant read or a timestamped recording sample.
use super::{
    activity::Activity,
    clock::Time,
    observe::Fence,
    work::{Wake, Work},
};

pub(super) struct Check {
    pub work: Work,
    pub activity: Activity,
    pub external: i64,
    pub observed: i64,
    pub now: Time,
    pub fence: Option<Box<Fence>>,
}

impl Check {
    pub fn uncertain(&self) -> bool {
        self.activity == Activity::Uncertain || self.work.gate == Some("uncertain")
    }

    pub fn fresh(&self, start: Time) -> bool {
        self.fence.is_some() || self.observed > start.wall
    }

    pub fn already_recorded(&self) -> bool {
        self.fence.is_some() && !self.work.queue.is_empty()
    }

    pub fn idle_label(&self) -> &'static str {
        if self.fence.is_some() && self.work.ops_timer {
            "timer"
        } else {
            "idle"
        }
    }

    pub fn busy(&self) -> &'static str {
        if self.activity == Activity::Editor {
            return "editor";
        }
        if self.fence.is_none() || !self.work.ops_timer {
            return "active";
        }
        if self.work.pending {
            return "pending";
        }
        if matches!(self.work.queue.first(), Some(Wake::Follow(_))) {
            "due"
        } else {
            "timer"
        }
    }
}
