use super::Book;
use crate::Repository;
use anyhow::{Result, ensure};
use serde_json::json;

/// Read or acknowledge local replies. No delivery, identity proof or permission.
#[derive(clap::Args)]
pub(crate) struct Command {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Record a local receipt for an exact current weaver Ops self-host-585 decision.
    Ack {
        #[arg(long)]
        id: String,
    },
    /// Return only the current unacknowledged Ops decision ID and revision above a revision floor.
    Pickup {
        #[arg(long)]
        after: u64,
    },
    /// List unacknowledged replies to current questions. Repeated reads return the same IDs.
    Pending,
    /// Include superseded questions, optionally selecting one exact reply by ID.
    Read {
        #[arg(long)]
        id: Option<String>,
    },
}

impl Command {
    pub fn run(self, repo: &Repository) -> Result<()> {
        let (pending, id) = match self.action {
            Action::Ack { id } => {
                let changed = Book::acknowledge(repo, id.clone())?;
                println!("{}", json!({"id":id,"received":true,"changed":changed}));
                return Ok(());
            }
            Action::Pickup { after } => return pickup(repo, after),
            Action::Pending => (true, None),
            Action::Read { id } => (false, id),
        };
        let book = Book::load(repo)?;
        let snapshot = repo.load()?;
        let mut replies = vec![];
        for reply in &book.replies {
            let received = book.received(&reply.id);
            let current = snapshot.as_ref().is_some_and(|s| reply.target.current(s));
            let outstanding = current && !received;
            if pending && !outstanding {
                continue;
            }
            if id.as_ref().is_some_and(|id| id != &reply.id) {
                continue;
            }
            replies.push(json!({
                "id": reply.id,
                "target": reply.target,
                "answer": reply.answer,
                "current": current,
                "received": received,
            }));
        }
        ensure!(id.is_none() || replies.len() == 1, "Unknown reply ID");
        println!("{}", json!({"version":1,"replies":replies}));
        Ok(())
    }
}

fn pickup(repo: &Repository, after: u64) -> Result<()> {
    let book = Book::load(repo)?;
    let state = repo.load()?;
    let pending = state
        .as_ref()
        .and_then(|state| book.reference(state, after))
        .map(|(id, revision)| json!({"id":id,"revision":revision}));
    println!("{}", json!({"version":1,"pending":pending}));
    Ok(())
}
