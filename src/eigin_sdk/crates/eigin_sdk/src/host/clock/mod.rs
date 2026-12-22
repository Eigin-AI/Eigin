//! Shared wall-clock values and monotonic execution deadlines.

#[cfg(target_vendor = "apple")]
mod apple;
mod execution;
#[cfg(test)]
pub(crate) mod testing;
mod timer;
mod wall_time;

pub(crate) use execution::{ExecutionClock, PlatformClock};
pub(crate) use timer::{now, sleep_for, sleep_until};
pub use wall_time::HostClock;
pub(crate) use wall_time::WallTime;
