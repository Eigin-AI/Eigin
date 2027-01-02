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
    /// Observed finish receipt from status. Does not imply a matching event.
    #[arg(long)]
    receipt: Option<String>,
    /// Also settle the saved notice on this revision.
    #[arg(long, requires = "receipt")]
    also_notice: bool,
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
            state.dispose_review(
                eigin_weaver::Disposition {
                    id: self.id,
                    evidence,
                    decision,
                },
                Utc::now(),
                self.receipt.as_deref(),
                self.receipt.is_none() || self.also_notice,
            )?;
            Ok(((), true))
        })
    }
}

/// A single duty as inspected by the operator.
#[derive(Args)]
#[command(
    after_help = "Hold and release preserve pending notices and prior charges.
Weaver trusts local access without verifying identity.
Older clients may not read the v3 or v4 snapshot saved on success."
)]
pub struct Target {
    #[arg(long)]
    id: String,
    /// Current duty revision from `weaver status`.
    #[arg(long)]
    revision: u64,
}

impl Target {
    /// Report the new revision only after the snapshot is saved.
    pub fn apply(self, repo: &Repository, change: eigin_weaver::HoldChange) -> Result<()> {
        let (label, revision) = repo.update(|state| {
            let duty = state.change_hold(&self.id, self.revision, change)?;
            let label = crate::status_label(duty.status(Utc::now()));
            Ok(((label, duty.revision()), true))
        })?;
        println!("Duty: {}\nState: {label}\nRevision: {revision}", self.id);
        Ok(())
    }
}
