//! Foreground session shared by linked worktrees.
mod coverage;
mod endpoint;
pub(crate) use coverage::{Coverage, Request};
pub(crate) use endpoint::Port;
mod events;

use crate::watch::pending::Summary;
use events::{Feed, Peers};

use crate::{
    live,
    local::Repository,
    watch::{Observer, Status},
};
use anyhow::{Result, ensure};
use endpoint::{Connection, Endpoint};
use std::{
    io::{self, IsTerminal, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Run or join a foreground Weaver session.
#[derive(clap::Args)]
#[command(after_long_help = live::HELP)]
pub(crate) struct Start {
    /// Create and print the private workspace without starting a session.
    #[arg(long, exclusive = true)]
    print_dir: bool,
    #[command(flatten)]
    inputs: live::Inputs,
    /// Print session events instead of opening the dashboard.
    #[arg(long, conflicts_with = "Inputs")]
    headless: bool,
    /// Owner only: check default bindings and read the pinned Orchestrator editor. Never sends.
    #[arg(long)]
    observe: bool,
    /// Owner only: save reported finishes in a store created with record --recover-reviews.
    #[arg(long, requires = "observe")]
    record_reviews: bool,
}

impl Start {
    /// The invoking process owns either the session or just its view.
    pub(crate) fn run(self, repo: &Repository) -> Result<()> {
        if self.print_dir {
            println!("{}", repo.dashboard_dir()?.display());
            return Ok(());
        }
        ensure!(
            self.headless || (io::stdin().is_terminal() && io::stdout().is_terminal()),
            "weaver start requires an interactive terminal or --headless"
        );
        let stop = Arc::new(AtomicBool::new(false));
        for &signal in signal_hook::consts::TERM_SIGNALS {
            signal_hook::flag::register(signal, stop.clone())?;
        }
        if self.record_reviews {
            let state = repo
                .load()?
                .ok_or_else(|| anyhow::anyhow!("Missing task store"))?;
            ensure!(
                state.recovers_reviews(),
                "Requires a new store created with record --recover-reviews"
            );
            repo.check_track(&state.track)?;
        }
        let mut session = Session::open(repo, self.headless, self.observe, self.record_reviews)?;
        if !self.headless {
            return live::dashboard(repo, &mut session, stop, self.inputs.resolve(repo)?);
        }
        while !stop.load(Ordering::Relaxed) && session.poll()? {
            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

enum Role {
    Owner {
        peers: Peers,
        observer: Option<Observer>,
        endpoint: Box<Endpoint>,
    },
    View(Feed),
}

/// Poll the same owner stream from the dashboard or the log view.
pub(crate) struct Session {
    status: Status,
    summary: Option<Summary>,
    role: Role,
    logs: bool,
    recording: bool,
}

impl Session {
    fn open(repo: &Repository, logs: bool, observe: bool, recording: bool) -> Result<Self> {
        let role = match Endpoint::open(repo, observe)? {
            Connection::Owner(endpoint) => {
                if logs {
                    writeln!(io::stdout(), "Weaver started · owner · Ctrl-C stops Weaver")?;
                    if recording {
                        writeln!(io::stdout(), "Review recording enabled · no sends")?;
                    }
                }
                Role::Owner {
                    observer: observe
                        .then(|| Observer::start(repo.clone(), endpoint.control_port()?, recording))
                        .transpose()?,
                    peers: Peers::default(),
                    endpoint,
                }
            }
            Connection::Attached(stream) => {
                ensure!(!recording, "Only a new owner can record reviews");
                let feed = Feed::open(stream)?;
                if logs {
                    writeln!(
                        io::stdout(),
                        "Weaver is already running · Ctrl-C detaches this view"
                    )?;
                }
                Role::View(feed)
            }
        };
        Ok(Self {
            role,
            logs,
            recording,
            status: Status::Off,
            summary: None,
        })
    }

    /// Only active observation needs a separate status row on narrow screens.
    pub(crate) fn observing(&self) -> bool {
        self.status != Status::Off
    }

    fn off_label(&self, width: u16) -> String {
        let role = match self.role {
            Role::Owner { .. } => "Owner Ctrl-C stops",
            Role::View(_) => "Attached Ctrl-C detaches",
        };
        let full = format!("{role} · Native read-only · off");
        if full.chars().count() <= usize::from(width) {
            full
        } else {
            format!("{role} Obs off")
        }
    }

    /// Keep the exit action and read-only result visible together.
    pub(crate) fn footer(&self, width: u16, rows: u16) -> Vec<String> {
        if !self.observing() && width < 88 {
            return vec![self.off_label(width)];
        }
        let delivery = rows > 1 + u16::from(width < 88);
        let mut lines = Vec::new();
        if delivery {
            lines.push(self.delivery_line(width).to_owned());
        }
        let rows = rows - u16::from(delivery);
        let role = match self.role {
            Role::Owner { .. } => "Owner · Ctrl-C stops Weaver",
            Role::View(_) => "Attached · Ctrl-C detaches",
        };
        let status = self.status.label();
        let mut line = if rows == 1 {
            let mode = if self.recording {
                "Review recorder"
            } else {
                "Native read-only"
            };
            format!("{role} · {mode} · {status}")
        } else {
            role.into()
        };
        if let Some(summary) = &self.summary {
            line = summary.append_to(line, width);
        }
        lines.push(line);
        if rows > 1 {
            lines.push(self.observation_line(width));
        }
        lines
    }

    fn delivery_line(&self, width: u16) -> &'static str {
        match self.status {
            Status::Stale => "Owner stale: refresh; wait",
            _ => self
                .summary
                .as_ref()
                .and_then(|s| s.delivery)
                .map_or("Delivery unknown: wait", |r| r.label(width.into())),
        }
    }

    fn observation_line(&self, width: u16) -> String {
        if width < 32 {
            return "Resize to 32 cols".into();
        }
        let status = self.status.label();
        if self.recording {
            return format!("Recorder · {}", self.status.compact());
        }
        let mut result = format!("Native read-only · {status}");
        if result.chars().count() > usize::from(width) {
            result = format!("Read-only · {status}");
        }
        if result.chars().count() > usize::from(width) {
            result = format!("Read-only · {}", self.status.compact());
        }
        result
    }

    /// Return false when the owner ends the session.
    pub(crate) fn poll(&mut self) -> Result<bool> {
        match &mut self.role {
            Role::Owner {
                peers,
                endpoint,
                observer,
            } => {
                endpoint.verify()?;
                let reading = observer
                    .as_ref()
                    .map_or((0, Status::Off, None), Observer::current);
                self.status = reading.1;
                self.summary = reading.2.clone();
                peers.update(endpoint, reading, self.logs)?;
                Ok(true)
            }
            Role::View(feed) => feed.poll(&mut self.status, &mut self.summary, self.logs),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Role::Owner { peers, .. } = &mut self.role {
            peers.stop(self.logs);
        }
    }
}

#[cfg(test)]
pub(crate) use events::fixture_view;
