//! Diagnostics are fixed categories and timings only. Never print an underlying error.
use super::{clock::Time, observe::Unverified, sample::Check};
use anyhow::{Error, Result};
use std::time::{Duration, Instant};

pub(super) struct Confirmation {
    pub start: Time,
    previous: Time,
    limit: Instant,
    stage: &'static str,
}

impl Confirmation {
    pub fn new(previous: Time, native: bool, reserved: bool) -> Self {
        Self {
            previous,
            start: Time::now(),
            limit: Instant::now() + Duration::from_secs(if native { 5 } else { 1 }),
            stage: if reserved {
                "after-reservation"
            } else {
                "before-reservation"
            },
        }
    }

    pub fn verify(&self, initial: &Check, current: &Check) -> Result<()> {
        if initial.activity != current.activity {
            return Err(self.reject("activity-or-editor"));
        }
        if initial.work != current.work {
            return Err(self.reject("work"));
        }
        if initial.external != current.external || initial.fence != current.fence {
            return Err(self.reject("fence"));
        }
        self.timing(current.now, Instant::now())
    }

    pub(super) fn timing(&self, observed: Time, finished: Instant) -> Result<()> {
        if !observed.follows(self.previous) {
            return Err(self.reject("continuity"));
        }
        if finished >= self.limit {
            return Err(self.reject("freshness-timeout"));
        }
        Ok(())
    }

    pub fn unavailable(&self, error: Error) -> Error {
        let reason = error
            .downcast_ref::<Unverified>()
            .map_or("observation", |e| e.0);
        self.reject(reason)
    }

    fn reject(&self, reason: &'static str) -> Error {
        let now = Time::now();
        eprintln!(
            "watch: pre-transport stage={} reason={} read_ms={} gap_ms={} wall_ms={}",
            self.stage,
            reason,
            now.gap_ms(self.start),
            now.gap_ms(self.previous),
            now.wall.saturating_sub(self.previous.wall)
        );
        anyhow::anyhow!("Confirmation refused")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::observe::within_window;

    #[test]
    fn paired_delay_boundaries() {
        let initial = Time::now();
        let first = initial.later(4703);
        let last = first.later(3969);
        let pre = Confirmation::new(initial, true, false);
        let post = Confirmation::new(first, true, true);
        assert!(
            pre.timing(first, pre.limit - Duration::from_millis(1))
                .is_ok()
        );
        assert!(
            post.timing(last, post.limit - Duration::from_millis(1))
                .is_ok()
        );
        assert!(post.timing(last, post.limit).is_err());
        assert!(!last.follows(initial));
        assert!(
            post.timing(first.later(6001), post.limit - Duration::from_millis(1))
                .is_err()
        );
        assert!(within_window(Duration::from_millis(3999)));
        assert!(!within_window(Duration::from_millis(4000)));
        assert!(!within_window(Duration::from_millis(4728)));
    }
}
