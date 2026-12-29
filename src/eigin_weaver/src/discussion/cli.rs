use super::{Discussion, Status, thread::Proposal};
use crate::Repository;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(clap::Args)]
pub(crate) struct Command {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Check for a queued wake without consuming it.
    Pending,
    /// Recover the current exchange, its base and previous versions.
    Read {
        #[arg(long)]
        request: Option<String>,
    },
    /// Record the verified adapter's delivery result.
    Ack {
        #[arg(long)]
        request: String,
        #[arg(long, value_enum)]
        status: Receipt,
    },
    /// Read one proposed goal, next step and reason from JSON on stdin.
    Propose {
        #[arg(long)]
        request: String,
    },
}

#[derive(Clone, clap::ValueEnum)]
enum Receipt {
    Queued,
    Received,
    Uncertain,
    Unavailable,
}

impl From<Receipt> for Status {
    fn from(value: Receipt) -> Self {
        match value {
            Receipt::Queued => Self::Queued,
            Receipt::Received => Self::Received,
            Receipt::Uncertain => Self::Uncertain,
            Receipt::Unavailable => Self::Unavailable,
        }
    }
}

fn proposal() -> Result<Proposal> {
    let mut bytes = Vec::new();
    io::stdin().take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "Proposal exceeds 64 KiB");
    serde_json::from_slice(&bytes).context("Expected goal, next and reason as JSON strings")
}

impl Command {
    pub fn run(self, repo: &Repository) -> Result<()> {
        let output = self.execute(repo)?;
        println!("{output}");
        Ok(())
    }

    fn execute(self, repo: &Repository) -> Result<Value> {
        Ok(match self.action {
            Action::Pending => {
                let thread = Discussion::load(repo)?;
                let pending = thread
                    .latest()
                    .filter(|r| r.status == Status::Queued)
                    .map(|r| json!({"request":r.request,"version":r.version,"status":r.status}));
                json!({"pending":pending})
            }
            Action::Read { request } => {
                let thread = Discussion::load(repo)?;
                if let Some(id) = request {
                    thread.require(&id)?;
                }
                json!({"track":"weaver","current":thread.current,"history":thread.history})
            }
            Action::Ack { request, status } => {
                let status = Status::from(status);
                Discussion::ack(repo, &request, status)?;
                json!({"request":request,"status":status})
            }
            Action::Propose { request } => {
                Discussion::propose(repo, &request, proposal()?)?;
                json!({"request":request,"status":Status::Proposed})
            }
        })
    }
}
