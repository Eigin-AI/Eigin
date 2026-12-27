use crate::Repository;
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use clap::{Args, Subcommand, ValueEnum};
use eigin_weaver::{Decision, Event, Evidence, Wait, parse_deadline, validate_id};

#[derive(Clone, Copy, ValueEnum)]
enum Availability {
    Idle,
    Busy,
    Unknown,
}

#[derive(Args)]
pub struct Check {
    #[arg(long, value_enum, default_value = "unknown")]
    ops: Availability,
    /// Matching observation; repeat for multiple waits.
    #[arg(long, value_name = "ID:REVISION:EVENT")]
    event: Vec<String>,
    /// Observation time (RFC 3339); defaults to now.
    #[arg(long, value_parser=parse_deadline)]
    at: Option<DateTime<Utc>>,
}

fn event(input: &str) -> Result<Event> {
    let (id, rest) = input
        .split_once(':')
        .context("expected ID:REVISION:EVENT")?;
    validate_id(id)?;
    let (revision, name) = rest.split_once(':').context("missing event")?;
    let revision = revision.parse()?;
    ensure!(
        revision > 0 && !name.trim().is_empty(),
        "invalid observation"
    );
    Ok(Event {
        id: id.into(),
        revision,
        name: name.into(),
    })
}

impl Check {
    pub fn run(self, repo: &Repository) -> Result<()> {
        let events = self
            .event
            .iter()
            .map(|s| event(s))
            .collect::<Result<Vec<_>>>()?;
        let changes = repo.update(|state| {
            let changes = state.check(
                self.at.unwrap_or_else(Utc::now),
                matches!(self.ops, Availability::Idle),
                &events,
            );
            let changed = changes.changed();
            Ok((changes, changed))
        })?;
        for id in changes.pending {
            println!("Pending: {id}");
        }
        for id in changes.reminded {
            println!("Reminder: {id}");
        }
        Ok(())
    }
}

#[derive(Args)]
pub struct Disposition {
    #[arg(long)]
    id: String,
    #[arg(long)]
    revision: u64,
    #[arg(long)]
    evidence: String,
    #[command(subcommand)]
    decision: Outcome,
}

#[derive(Subcommand)]
enum Outcome {
    Complete,
    Wait {
        #[arg(long)]
        next: String,
        #[arg(long)]
        event: String,
        #[arg(long, value_parser=parse_deadline)]
        deadline: DateTime<Utc>,
    },
}

impl Disposition {
    pub fn run(self, repo: &Repository) -> Result<()> {
        let decision = match self.decision {
            Outcome::Complete => Decision::Complete,
            Outcome::Wait {
                next,
                event,
                deadline,
            } => Decision::Rearm {
                next,
                wait: Wait { event, deadline },
            },
        };
        let evidence = Evidence {
            revision: self.revision,
            reason: self.evidence,
        };
        repo.update(|state| {
            state.dispose(
                eigin_weaver::Disposition {
                    id: self.id,
                    evidence,
                    decision,
                },
                Utc::now(),
            )?;
            Ok(((), true))
        })
    }
}
