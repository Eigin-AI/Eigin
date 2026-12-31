use super::blocker::{Block, DUTY, Record};
use crate::{
    Repository,
    reply::{Book, Question},
};
use anyhow::{Context, Result, ensure};
use eigin_weaver::{Delivery, Snapshot, State};
use serde_json::json;

/// Report track readiness or explicitly mark one existing decision as a blocker.
#[derive(clap::Args)]
pub(crate) struct Command {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Read scoped safety gates without reporting a question or answer.
    Inspect,
    /// Explain why no authorized work can continue. Requires an exact current decision.
    Block {
        #[arg(long)]
        revision: u64,
        /// Exact text following `Daniel decision:` on self-host-585.
        #[arg(long)]
        question: String,
        #[arg(long)]
        why: String,
        #[arg(long)]
        recommend: String,
        #[arg(long)]
        resume: String,
    },
    /// Lift this exact blocker without answering or changing the task.
    Release {
        #[arg(long)]
        id: String,
    },
}

impl Command {
    pub fn run(self, repo: &Repository) -> Result<()> {
        if matches!(self.action, Action::Inspect) {
            return inspect(repo);
        }
        let result = repo.update(|state| {
            let mut record = Record::load(repo)?;
            let book = Book::load(repo)?;
            let active = record
                .block
                .as_ref()
                .filter(|b| b.target.current(state) && !book.answered(&b.target));
            match self.action {
                Action::Block {
                    revision,
                    question,
                    why,
                    recommend,
                    resume,
                } => {
                    let duty = state
                        .duties
                        .iter()
                        .find(|d| d.id == DUTY)
                        .context("Missing self-host-585")?;
                    let target =
                        Question::from_duty(&state.track, duty).context("No current decision")?;
                    ensure!(
                        target.revision == revision
                            && target.prompt() == question
                            && !book.answered(&target),
                        "Decision changed or answered"
                    );
                    let block = Block {
                        target,
                        why,
                        recommend,
                        resume,
                    };
                    if let Some(existing) = active {
                        ensure!(existing == &block, "Release the existing blocker first");
                    } else {
                        record.change(repo, Some(block))?;
                    }
                    Ok((json!({"blocker":record.id(repo)?}), false))
                }
                Action::Release { id } => {
                    ensure!(
                        active.is_some() && record.id(repo)? == id,
                        "Blocker changed or resolved"
                    );
                    record.change(repo, None)?;
                    Ok((json!({"released":true}), false))
                }
                Action::Inspect => unreachable!(),
            }
        })?;
        println!("{result}");
        Ok(())
    }
}

fn inspect(repo: &Repository) -> Result<()> {
    let state = repo.load()?;
    let duty = state
        .as_ref()
        .and_then(|s| s.duties.iter().find(|d| d.id == DUTY));
    let mut blocker = None;
    let gate = if repo.check_track("weaver").is_err()
        || state.as_ref().is_some_and(|s| s.track != "weaver")
    {
        "inactive"
    } else if duty.is_some_and(|d| matches!(d.state, State::Held { .. })) {
        "paused"
    } else if duty.is_some_and(|d| matches!(d.delivery, Delivery::Unknown) || d.owner != "Ops") {
        "unknown"
    } else {
        blocker = active_id(repo, state.as_ref())?;
        if blocker.is_some() {
            "blocked"
        } else {
            "clear"
        }
    };
    println!(
        "{}",
        json!({"version":1,"scope":repo.scope(),"gate":gate,"blocker":blocker,"duty":duty.is_some(),"revision":duty.map(|d|d.revision()),"decision":duty.and_then(|d|Question::from_duty("weaver",d)).is_some()})
    );
    Ok(())
}

fn active_id(repo: &Repository, state: Option<&Snapshot>) -> Result<Option<String>> {
    let book = Book::load(repo)?;
    let record = Record::load(repo)?;
    let (Some(b), Some(s)) = (&record.block, state) else {
        return Ok(None);
    };
    if b.target.current(s) && !book.answered(&b.target) {
        return Ok(Some(record.id(repo)?));
    }
    Ok(None)
}
