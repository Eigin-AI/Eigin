//! Local iOS simulator ownership for the existing development commands.

mod process;
mod registry;
mod testing;

#[cfg(test)]
mod tests;

pub use testing::Args as TestArgs;
pub use testing::run as test;

use anyhow::{Result, bail};
use std::process::Command;

/// Run the development command against this worktree's leased simulator.
pub fn development(root: &str, create: bool) -> Result<()> {
    let signals = process::Signals::install()?;
    let registry = registry::Registry::open(root)?;
    registry.prune();
    let key = registry.worktree_key();
    let lease = registry.lock(&key)?;
    let mut record = if create {
        registry.ensure(&key, &lease)?
    } else {
        let record = registry.read(&key)?.ok_or_else(|| {
            anyhow::anyhow!("No worktree simulator. Run just run ios simulator first.")
        })?;
        if record.active() {
            bail!("Another command is using this worktree simulator");
        }
        record
    };
    let udid = registry.device(&record)?.ok_or_else(|| {
        anyhow::anyhow!("Worktree simulator is missing; run just run ios simulator")
    })?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(std::env::args_os().skip(1))
        .env("EIGIN_SIMULATOR_UDID", udid);
    let code = process::run(&mut command, &lease, &registry, &key, &mut record, &signals)?;
    drop(lease);
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}
