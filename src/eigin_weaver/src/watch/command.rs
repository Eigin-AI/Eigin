use super::{monitor::Monitor, storage::Store};
use crate::Repository;
use anyhow::Result;
use std::{path::PathBuf, thread, time::Duration};

/// Run the native loop against an explicitly provisioned recording fixture.
#[derive(clap::Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub(crate) struct Command {
    /// Private fixture with follow.lock and recording-606. No live transport.
    #[arg(long, value_name = "DIRECTORY", required = true)]
    recording: Option<PathBuf>,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Check existing external coverage once. Read-only; no lock acquisition or prompts.
    Check,
    /// Exclusively monitor an enrolled rehearsal. Requires a separate recording witness.
    Service {
        /// Only private recording output. No dispatch coverage or real sender.
        #[arg(long, required = true)]
        recording: bool,
    },
}

impl Command {
    /// Select strict main-checkout verification before any PATH-based discovery.
    pub(crate) fn strict_root(&self) -> bool {
        self.action.is_some()
    }

    pub fn run(self, repo: &Repository) -> Result<()> {
        match self.action {
            Some(Action::Check) => return super::observe::report(repo),
            Some(Action::Service { recording: true }) => {
                return super::observe::Service::run(repo).map_err(|_| {
                    anyhow::anyhow!(
                        "Native monitoring stopped · verify lock, scope and recording enrollment"
                    )
                });
            }
            Some(_) => anyhow::bail!("Recording required"),
            None => (),
        }
        let store = Store::acquire(
            self.recording
                .ok_or_else(|| anyhow::anyhow!("Recording directory required"))?,
        )?;
        let mut monitor = Monitor::open(repo, store)?;
        eprintln!("Native watch · recording only · no prompts");
        loop {
            monitor.cycle()?;
            thread::sleep(Duration::from_secs(3));
        }
    }
}
