use super::Block;
use crate::activity_gap::ActivityGap;
use crate::{Repository, reply::Book};
use anyhow::{Result, ensure};
use eigin_weaver::Snapshot;
use rustix::fs::{Mode, OFlags, open};
use serde::Deserialize;
use std::time::Instant;
use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::Path};

#[derive(Default)]
pub(crate) struct Display {
    pub path: Option<std::path::PathBuf>,
    gap: ActivityGap,
    pub owner: Option<&'static str>,
    pub line: Option<String>,
    pub block: Option<Block>,
}

impl Display {
    /// Discard display history when local state is unavailable or out of scope.
    pub fn clear(&mut self) {
        *self = Self {
            path: self.path.take(),
            ..Self::default()
        };
    }

    /// Show fresh observations and independent local decision blockers.
    pub fn refresh(&mut self, repo: &Repository, state: Option<&Snapshot>, book: Option<&Book>) {
        let Some(state) = state.filter(|s| s.track == "weaver") else {
            self.clear();
            return;
        };
        let block = book.and_then(|b| Block::current(repo, state, b).ok());
        let activity = self.activity(repo);
        self.line = match &block {
            Some(Some(_)) => Some("Blocked · Inbox".into()),
            None => Some("Cannot check Inbox decisions".into()),
            Some(None) => activity,
        };
        self.block = block.flatten();
    }

    fn activity(&mut self, repo: &Repository) -> Option<String> {
        self.owner = None;
        let path = self.path.as_deref()?;
        let observed = sample(repo, path);
        let missing = match &observed {
            Ok(None) => true,
            Ok(Some(s)) => s.status == "unknown",
            Err(_) => false,
        };
        let pending = self.gap.pending(missing, Instant::now());
        let Some(s) = observed.ok().flatten() else {
            return Some(gap_label(pending));
        };
        self.owner = match s.owner {
            Some(Owner::Service) => Some("Native monitor · no delivery"),
            Some(Owner::Recording) => Some("Native watch · recording only"),
            None => None,
        };
        Some(if missing {
            gap_label(pending)
        } else {
            label(s)
        })
    }
}

fn gap_label(pending: bool) -> String {
    if pending {
        "Activity pending"
    } else {
        "Cannot check activity"
    }
    .into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    owner: Option<Owner>,
    scope: String,
    at: f64,
    status: String,
    seconds: u64,
}

#[derive(Deserialize)]
enum Owner {
    #[serde(rename = "native-recording")]
    Recording,
    #[serde(rename = "native-service-recording")]
    Service,
}

fn sample(repo: &Repository, path: &Path) -> Result<Option<Sample>> {
    let file = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT)
            if path
                .parent()
                .is_some_and(|p| p.as_os_str().is_empty() || p.is_dir()) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.nlink() == 1
            && meta.mode() & 0o777 == 0o600
            && meta.uid() == rustix::process::geteuid().as_raw(),
        "Private sample required"
    );
    let mut bytes = Vec::new();
    file.take(1025).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1024, "Invalid sample size");
    let s: Sample = serde_json::from_slice(&bytes)?;
    let age = chrono::Utc::now().timestamp_millis() as f64 / 1000. - s.at;
    ensure!(s.scope == repo.scope() && age >= 0.0, "Unverified watcher");
    Ok((age <= 8.0).then_some(s))
}

fn label(s: Sample) -> String {
    if s.owner.is_some() {
        return recording(&s);
    }
    match s.status.as_str() {
        "active" => "Work in progress",
        "idle" if s.seconds <= 60 => return format!("Idle for {}s", s.seconds),
        "safety" => "Check delayed for safety",
        "cooldown" => "Waiting before next check",
        "paused" => "Paused · check why",
        "inactive" => "Inactive · check track",
        "sent" => "Check sent · awaiting activity",
        "uncertain" => "Unclear · Check before resending",
        "reply" => "Check for a reply",
        "blocked" => "Check the Inbox decision",
        _ => "Cannot check activity",
    }
    .into()
}

fn recording(s: &Sample) -> String {
    match s.status.as_str() {
        "idle" if s.seconds <= 60 => return format!("Idle {}s/60 · no sends", s.seconds),
        "timer" => "Ops timer · monitoring only",
        "due" => "Check due · no sends",
        "pending" => "Pending · inspect duty",
        "draft" => "Draft pending · deferred",
        "seen" => "Previously submitted",
        "recorded" | "sent" => "Recorded · await activity",
        "active" => "Active · observing",
        "editor" => "Input unclear · deferred",
        "cooldown" => "Cooldown · deferred",
        "uncertain" => "Uncertain · inspect record",
        "blocked" => "Check Inbox · refresh",
        "safety" => "Deferred · inspect task",
        "paused" | "inactive" => "Paused · check track",
        _ => "Cannot check activity",
    }
    .into()
}
