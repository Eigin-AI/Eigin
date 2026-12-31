use super::Book;
use crate::Repository;
use anyhow::{Context, Result};
use serde_json::{Value, json};

/// Manual pickup. Feedback is data, never approval or permission.
#[derive(clap::Args)]
pub(crate) struct Command {
    /// Active track. Independent of the selected task.
    #[arg(long, global = true, default_value = "weaver")]
    track: String,
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// List queued IDs only, oldest first. Does not acknowledge.
    Pending,
    /// Read one exact local message, including after acknowledgment.
    Read {
        #[arg(long)]
        id: String,
    },
    /// Acknowledge one local ID. No approval or task transition.
    Ack {
        #[arg(long)]
        id: String,
    },
}

impl Command {
    /// Never echo private store contents or parsing errors on failure.
    pub fn run(self, repo: &Repository) -> Result<()> {
        let result = self
            .result(repo)
            .map_err(|_| anyhow::anyhow!("Outbox unavailable or unknown reference"))?;
        println!("{result}");
        Ok(())
    }

    fn result(self, repo: &Repository) -> Result<Value> {
        let track = self.track;
        match self.action {
            Action::Pending => {
                let pending = Book::load(repo, &track)?
                    .messages
                    .into_iter()
                    .filter(|m| !m.acknowledged)
                    .map(|m| m.id)
                    .collect::<Vec<_>>();
                Ok(json!({"pending":pending}))
            }
            Action::Read { id } => {
                let m = Book::load(repo, &track)?
                    .messages
                    .into_iter()
                    .find(|m| m.id == id)
                    .context("Unknown reference")?;
                Ok(json!({"track":track,"id":m.id,"text":m.text,"acknowledged":m.acknowledged}))
            }
            Action::Ack { id } => {
                let changed = Book::ack(repo, &track, &id)?;
                Ok(json!({"id":id,"acknowledged":true,"changed":changed}))
            }
        }
    }
}
