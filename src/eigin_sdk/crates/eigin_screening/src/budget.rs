//! Cooperative limits measured against the host's monotonic clock.
use std::{sync::OnceLock, time::Duration};

/// Time available to screen a complete result and each of its parts.
#[derive(Clone, Copy)]
pub struct Budget {
    /// A monotonic reading with a stable origin for the duration of a scan.
    pub now: fn() -> Duration,
    pub total: Duration,
    pub per_part: Duration,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            now: portable_time,
            total: Duration::from_millis(100),
            per_part: Duration::from_millis(50),
        }
    }
}

fn portable_time() -> Duration {
    static START: OnceLock<web_time::Instant> = OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed()
}

#[derive(Clone, Copy)]
pub(crate) struct Deadline {
    pub(crate) max_part_bytes: usize,
    pub(crate) max_json_strings: usize,
    end: Duration,
    budget: Budget,
}

impl Deadline {
    pub(crate) fn start(budget: Budget) -> Self {
        Self {
            max_part_bytes: crate::MAX_PART_BYTES,
            max_json_strings: crate::canonical::MAX_JSON_STRINGS,
            end: (budget.now)().saturating_add(budget.total),
            budget,
        }
    }

    pub(crate) fn part(self) -> Self {
        let part_end = (self.budget.now)().saturating_add(self.budget.per_part);
        Self {
            end: self.end.min(part_end),
            ..self
        }
    }

    pub(crate) fn check(&self) -> Result<(), ()> {
        if (self.budget.now)() >= self.end {
            Err(())
        } else {
            Ok(())
        }
    }
}
