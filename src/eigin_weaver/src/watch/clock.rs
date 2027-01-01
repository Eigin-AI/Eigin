//! Count consecutive verified samples. Never restore elapsed time from disk.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Time {
    pub wall: i64,
    instant: Instant,
}
impl Time {
    pub fn now() -> Self {
        Self {
            wall: chrono::Utc::now().timestamp_millis(),
            instant: Instant::now(),
        }
    }

    #[cfg(test)]
    pub fn later(self, ms: u64) -> Self {
        Self {
            wall: self.wall + ms as i64,
            instant: self.instant + Duration::from_millis(ms),
        }
    }

    /// Refuse samples captured before this probe, including within one wall millisecond.
    pub fn at_or_after(self, start: Self) -> bool {
        self.instant >= start.instant && self.wall >= start.wall
    }

    pub fn gap_ms(self, previous: Self) -> i64 {
        self.instant
            .saturating_duration_since(previous.instant)
            .as_millis() as i64
    }

    pub fn follows(self, previous: Self) -> bool {
        let gap = self.gap_ms(previous);
        let wall = self.wall.saturating_sub(previous.wall);
        (0..=6000).contains(&wall) && gap <= 6000 && gap.abs_diff(wall) < 1000
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    pub focused: bool,
    pub from: i64,
    pub through: i64,
    pub elapsed_ms: u64,
    pub samples: u64,
}

pub(super) struct Episode {
    first: Time,
    last: Time,
    focused: bool,
    samples: u64,
}

impl Episode {
    pub fn sample(slot: &mut Option<Self>, now: Time, focused: bool) -> Proof {
        if slot
            .as_ref()
            .is_some_and(|e| e.focused != focused || !now.follows(e.last))
        {
            *slot = None;
        }
        let episode = slot.get_or_insert(Self {
            first: now,
            last: now,
            focused,
            samples: 0,
        });
        episode.last = now;
        episode.samples += 1;
        let elapsed: Duration = now.instant.duration_since(episode.first.instant);
        Proof {
            focused,
            from: episode.first.wall,
            through: now.wall,
            elapsed_ms: elapsed.as_millis() as u64,
            samples: episode.samples,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_intervals_keep_the_same_gap_and_drift_limits() {
        let start = Time::now();
        let at = |ms: u64, drift: i64| Time {
            instant: start.instant + Duration::from_millis(ms),
            wall: start.wall + ms as i64 + drift,
        };
        let first = at(4703, 0);
        let last = at(8672, 0);
        assert!(first.follows(start));
        assert!(last.follows(first));
        assert!(!last.follows(start));
        assert!(at(10703, 0).follows(first));
        assert!(!at(10704, 0).follows(first));
        assert!(!at(8672, 1000).follows(first));
        assert!(!at(8672, -1000).follows(first));
        assert!(!at(4704, -2).follows(first));
    }

    #[test]
    fn full_minute_then_focus_gap_and_wall_reset() {
        let mut slot = None;
        let start = Time::now();
        let mut sample = |ms, delta, focus| {
            Episode::sample(
                &mut slot,
                Time {
                    instant: start.instant + Duration::from_millis(ms),
                    wall: start.wall + ms as i64 + delta,
                },
                focus,
            )
            .elapsed_ms
        };
        for n in 0..=20 {
            assert_eq!(sample(n * 3000, 0, true), n * 3000);
        }
        assert_eq!(sample(63_000, 0, false), 0);
        assert_eq!(sample(70_000, 0, false), 0);
        assert_eq!(sample(73_000, -6000, false), 0);
    }
}
