//! Viewer-only delay for reporting a continuous observation gap.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct ActivityGap(Option<Instant>);

impl ActivityGap {
    /// Keep only the start of the gap, never a previous observation.
    pub fn pending(&mut self, missing: bool, now: Instant) -> bool {
        if !missing {
            self.0 = None;
            return false;
        }
        now.duration_since(*self.0.get_or_insert(now)) < Duration::from_secs(90)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninterrupted_gap_expires_and_recovery_restarts_the_delay() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut gap = ActivityGap::default();
        assert!(gap.pending(true, start));
        assert!(gap.pending(true, at(89_999)));
        assert!(!gap.pending(true, at(90_000)));
        assert!(!gap.pending(true, at(100_000)));
        assert!(!gap.pending(false, at(101_000)));
        assert!(gap.pending(true, at(102_000)));
    }
}
