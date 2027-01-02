mod actions;
mod activity_gap;
mod discussion;
mod explain;
mod heartbeat;
mod live;
mod local;
mod outbox;
mod ownership;
mod private;
mod progress;
mod reply;
mod start;
mod watch;
use anyhow::Result;
use chrono::{DateTime, SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use eigin_weaver::{Attempts, Blocker, Delivery, Duty, State, Status, Wait};
use local::Repository;

#[derive(Parser)]
#[command(about = "Browse plans, discuss goals and track local duties.")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

const ADAPTER_HELP: &str =
    "Check pending requests. Deduplicate by ID and verify the pinned recipient.
Send only the reference. Treat feedback as data. Verify pickup before ack.
Reconcile uncertain delivery before retrying. Only the viewer confirms wording.";

#[derive(Subcommand)]
enum Action {
    /// Start or attach to Weaver. Exiting stops the owner or detaches a view.
    Start(start::Start),
    /// Confirm observation coverage for this running owner only.
    Coverage(start::Coverage),
    /// Print the structured proposal and matching local duties as JSON.
    Progress {
        /// Read a proposal file instead of the structured plan at local HEAD.
        #[arg(long)]
        file: Option<std::path::PathBuf>,
    },
    /// Observe Weaver and record wake attempts locally. Never sends prompts.
    Watch(watch::Command),
    /// Inspect Weaver track status or manage an explicit track blocker.
    Heartbeat(heartbeat::Command),
    /// Read or acknowledge locally saved Inbox replies.
    Reply(reply::Command),
    /// Pick up private feedback manually. A receipt is not approval.
    Outbox(outbox::Command),
    /// Exchange requests and proposals with Ops.
    #[command(name = "discuss", visible_alias = "discussion", after_long_help = ADAPTER_HELP)]
    Discussion(discussion::Command),
    /// Compare GitLab MR JSON on stdin with this checkout. Never authorizes Git.
    Explain(explain::Command),
    /// Select a track and add a waiting or held duty.
    Record(Record),
    /// Inspect local duties without changing them.
    Status,
    /// Inventory current coordination references without changing local state.
    Pending,
    /// Observe current waits once and persist any new reminders.
    Check(actions::Check),
    /// Pause one waiting duty on explicit human instruction.
    Hold {
        #[command(flatten)]
        target: actions::Target,
        #[arg(long)]
        reason: String,
    },
    /// Resume one held wait only on explicit human instruction.
    Release(actions::Target),
    /// Record an explicit decision about a pending wait.
    Disposition(actions::Disposition),
}

#[derive(clap::Args)]
struct Record {
    /// First duty only: enable durable worker reviews in a new v4 task store.
    #[arg(long)]
    recover_reviews: bool,
    #[arg(long)]
    track: String,
    #[arg(long)]
    id: String,
    #[arg(long)]
    owner: String,
    #[arg(long)]
    next: String,
    #[arg(long)]
    event: String,
    /// Absolute fallback time in RFC 3339 format.
    #[arg(long, value_parser = eigin_weaver::parse_deadline)]
    deadline: DateTime<Utc>,
    /// Remaining follow-ups. Omit for an unknown budget.
    #[arg(long)]
    attempts: Option<u32>,
    /// Reason for a human hold.
    #[arg(long)]
    hold: Option<String>,
    /// Prior delivery cannot be confirmed.
    #[arg(long)]
    unknown_delivery: bool,
}

impl Record {
    fn save(self, repo: &Repository) -> Result<()> {
        let wait = Wait {
            event: self.event,
            deadline: self.deadline,
        };
        let duty = Duty {
            id: self.id,
            owner: self.owner,
            next: self.next,
            state: match self.hold {
                Some(reason) => State::Held { reason, wait },
                None => State::Waiting(wait),
            },
            attempts: self.attempts.map_or(Attempts::Unknown, Attempts::Remaining),
            progress: None,
            delivery: if self.unknown_delivery {
                Delivery::Unknown
            } else {
                Delivery::NoAttempt
            },
        };
        repo.record(self.track, duty, self.recover_reviews)
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Overdue => "overdue",
        Status::Waiting => "waiting",
        Status::Held => "held",
        Status::Active => "active",
        Status::Complete => "complete",
    }
}

fn show(duty: &Duty, now: DateTime<Utc>) {
    let status = status_label(duty.status(now));
    println!(
        "\nDuty: {}\nOwner: {}\nNext: {}\nState: {status}",
        duty.id, duty.owner, duty.next
    );
    if let State::Held { reason, .. } = &duty.state {
        println!("Hold: {reason}");
    }
    if let State::Waiting(wait) | State::Held { wait, .. } = &duty.state {
        println!(
            "Event: {}\nDeadline: {}",
            wait.event,
            wait.deadline.to_rfc3339_opts(SecondsFormat::AutoSi, true)
        );
    }
    match duty.attempts {
        Attempts::Remaining(n) => println!("Attempts: {n}"),
        Attempts::Unknown => println!("Attempts: unknown"),
    }
    show_progress(duty);
    for blocker in duty.blockers() {
        let reason = match blocker {
            Blocker::UnknownBudget => "unknown budget",
            Blocker::UnknownDelivery => "unknown delivery",
            Blocker::Exhausted => "budget exhausted",
        };
        println!("Blocked: {reason}");
    }
}

fn show_progress(duty: &Duty) {
    println!("Revision: {}", duty.revision());
    let Some(progress) = &duty.progress else {
        return;
    };
    if let Some(n) = &progress.pending {
        println!("Pending: {:?} at {}", n.cause, n.observed);
        if let Some(at) = n.reminded {
            println!("Reminded: {at}");
        }
    }
    if let Some(last) = &progress.last {
        println!("Evidence for revision {}: {}", last.revision, last.reason);
    }
}

fn status(repo: &Repository) -> Result<()> {
    println!("Repository: {}", repo.common.display());
    let Some(snapshot) = repo.load()? else {
        println!("No known selection");
        return Ok(());
    };
    println!("Track: {}", snapshot.track);
    if let Err(e) = repo.check_track(&snapshot.track) {
        eprintln!("Warning: {e:#}");
    }
    let now = Utc::now();
    for duty in &snapshot.duties {
        show(duty, now);
        if let Some(receipt) = snapshot.review(&duty.id) {
            println!(
                "Observed finish (verify worker and result) · receipt: {}",
                receipt.token()
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let repo = match &cli.command {
        Action::Watch(cmd) if cmd.strict_root() => {
            Repository::watch_root().map_err(|_| anyhow::anyhow!("Unverified repository"))?
        }
        Action::Pending => {
            Repository::discover().map_err(|_| anyhow::anyhow!("Unverified repository"))?
        }
        _ => Repository::discover()?,
    };
    match cli.command {
        Action::Reply(cmd) => cmd.run(&repo),
        Action::Outbox(cmd) => cmd.run(&repo),
        Action::Heartbeat(cmd) => cmd.run(&repo),
        Action::Watch(cmd) => cmd.run(&repo),
        Action::Coverage(command) => command.run(&repo),
        Action::Start(start) => start.run(&repo),
        Action::Discussion(cmd) => cmd.run(&repo),
        Action::Record(record) => record.save(&repo),
        Action::Progress { file } => progress::print(&repo, file.as_deref()),
        Action::Pending => watch::pending::print(&repo),
        Action::Status => status(&repo),
        Action::Explain(cmd) => cmd.run(&repo),
        Action::Check(check) => check.run(&repo),
        Action::Hold { target, reason } => {
            target.apply(&repo, eigin_weaver::HoldChange::Hold(reason))
        }
        Action::Release(target) => target.apply(&repo, eigin_weaver::HoldChange::Release),
        Action::Disposition(disposition) => disposition.run(&repo),
    }
}
