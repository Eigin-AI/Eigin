//! One read-only sampler per foreground owner. Publish only status and a content-free summary.
use super::{
    activity::Activity,
    clock::{Episode, Time},
    observe::history::{self, Failure},
    work::Work,
};
use crate::{Repository, live::roster::Roster};
use anyhow::Result;
use eigin_weaver::Delivery;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

mod status;
use crate::start::{Port, Request};
pub(crate) use status::Status;
use std::{io::Read, time::Instant};
#[derive(Default)]
pub(super) struct Track {
    episode: Option<Episode>,
}

fn gate(repo: &Repository, roster: &mut Roster) -> Result<Option<Status>> {
    let Some(state) = repo.load()? else {
        return Ok(Some(Status::Track));
    };
    repo.check_track("weaver")?;
    if roster.reconcile(&state)? {
        return Ok(Some(Status::Rearmed));
    }
    if roster.bind(&state).is_err() {
        return Ok(Some(Status::Confirm));
    }
    if state
        .duties
        .iter()
        .any(|d| matches!(d.delivery, Delivery::Unknown))
    {
        return Ok(Some(Status::Unsafe));
    }
    if state.duties.iter().any(super::pending::track_hold) {
        return Ok(Some(Status::Blocked));
    }
    // Never use historical replies as an activity gate without verified enrollment.
    let after = match history::load(repo) {
        Ok(history) => history.after,
        Err(Failure::WakeConflict { .. }) => return Ok(Some(Status::Blocked)),
        Err(Failure::Unverified(_)) => u64::MAX,
    };
    // Independent store failures block idle credit, not validated participant listing.
    Ok(match Work::from_snapshot(repo, Some(&state), after) {
        Ok(work) => work_gate(work),
        Err(_) => Some(Status::Unsafe),
    })
}

fn work_gate(work: Work) -> Option<Status> {
    match work.gate {
        Some("blocked") => Some(Status::Human),
        Some("inactive") => Some(Status::Track),
        Some("uncertain" | "safety") => Some(Status::Unsafe),
        Some(_) => Some(Status::Blocked),
        None if !work.queue.is_empty() || work.pending => Some(Status::Blocked),
        None => None,
    }
}

impl Track {
    fn sample(
        &mut self,
        repo: &Repository,
        roster: &mut Roster,
        cancel: &AtomicBool,
    ) -> (Time, Status) {
        let start = Time::now();
        let activity = Self::check(repo, roster, cancel);
        let at = Time::now();
        let status = match activity {
            Err(status) => status,
            Ok(_) if !at.follows(start) || at.gap_ms(start) >= 4000 => Status::Unavailable,
            Ok(active) => self.observe(active, at),
        };
        (at, status.with_solo(roster.solo()))
    }

    fn check(
        repo: &Repository,
        roster: &mut Roster,
        cancel: &AtomicBool,
    ) -> Result<Activity, Status> {
        if !roster.unchanged(repo) {
            return Err(Status::Changed);
        }
        let before = gate(repo, roster).map_err(|_| Status::Track)?;
        if let Some(status @ (Status::Rearmed | Status::Track | Status::Confirm)) = before {
            return Err(status);
        }
        // A delivery gate still permits participant evidence but never an editor probe.
        let activity = roster.sample(repo, cancel, before.is_none());
        if !roster.unchanged(repo) {
            return Err(Status::Changed);
        }
        let active = activity
            .map_err(|_| Status::Unavailable)?
            .ok_or(Status::Changed)?;
        if let Some(status) = gate(repo, roster).map_err(|_| Status::Track)?.or(before) {
            return Err(status);
        }
        if roster.has_finish() {
            return Err(Status::Review);
        }
        // A saved notice gates idle credit without overriding observed work.
        if roster.review() && !matches!(active, Activity::Working | Activity::Worker) {
            return Err(Status::Blocked);
        }
        Ok(active)
    }

    fn record(&mut self, status: Status) -> Status {
        if !matches!(
            status,
            Status::Idle | Status::Minute | Status::Solo | Status::SoloMinute
        ) {
            self.episode = None;
        }
        status
    }

    pub(super) fn observe(&mut self, activity: Activity, now: Time) -> Status {
        match activity {
            Activity::Working => Status::Working,
            Activity::Worker => Status::Worker,
            Activity::Editor => Status::Blocked,
            Activity::Uncertain => Status::Unsafe,
            Activity::Idle(focus) => self.idle(now, focus),
        }
    }

    fn idle(&mut self, now: Time, focus: bool) -> Status {
        if Episode::sample(&mut self.episode, now, focus).elapsed_ms >= 60_000 {
            Status::Minute
        } else {
            Status::Idle
        }
    }
}

type Reading = (Time, Status, Option<super::pending::Summary>);

pub(crate) struct Observer {
    latest: Arc<Mutex<Reading>>,
    cancel: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Observer {
    /// Start after election and join before releasing the repository lease.
    pub(crate) fn start(repo: Repository, port: Port) -> Result<Self> {
        let latest = Arc::new(Mutex::new((Time::now(), Status::Checking, None)));
        let cancel = Arc::new(AtomicBool::new(false));
        let output = latest.clone();
        let stop = cancel.clone();
        let worker = thread::Builder::new().spawn(move || {
            let mut owner = Owner::new(&repo);
            let mut due = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                if Instant::now() >= due {
                    let (at, status) = owner.sample(&repo, &stop);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let summary = super::pending::summary(&repo, owner.roster.as_ref(), at.wall);
                    let result = (at, status, Some(summary));
                    *output.lock().unwrap() = result;
                    due = Instant::now() + Duration::from_secs(2);
                }
                if let Some(request) = Request::next(&port) {
                    *output.lock().unwrap() = (Time::now(), Status::Checking, None);
                    owner.handle(&repo, &stop, request);
                    due = Instant::now();
                }
                thread::park_timeout(Duration::from_millis(50));
            }
        })?;
        Ok(Self {
            latest,
            cancel,
            worker: Some(worker),
        })
    }

    /// Discard stale health even when a sampler stalls.
    pub(crate) fn current(&self) -> (i64, Status, Option<super::pending::Summary>) {
        let mut latest = self.latest.lock().unwrap();
        let (at, status, summary) = &mut *latest;
        let now = Time::now();
        if !now.follows(*at) {
            *status = Status::Stale;
            *summary = None;
        }
        if let Some(summary) = summary {
            summary.expire(now.wall.max(at.wall.saturating_add(now.gap_ms(*at))));
        }
        (at.wall, *status, summary.clone())
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

struct Preview {
    candidate: Roster,
    receipt: [u8; 32],
    at: Instant,
}

impl Preview {
    fn expired(&self, repo: &Repository) -> bool {
        self.at.elapsed() >= Duration::from_secs(30) || !self.candidate.preview_valid(repo)
    }
}

struct Owner {
    track: Track,
    roster: Option<Roster>,
    paused: Option<Status>,
    preview: Option<Preview>,
}

impl Owner {
    fn new(repo: &Repository) -> Self {
        let mut roster = Roster::load(repo).ok();
        let active = roster.as_mut().is_some_and(|r| {
            repo.load()
                .ok()
                .flatten()
                .is_some_and(|state| r.bind(&state).is_ok())
                && !r.solo()
        });
        Self {
            track: Track::default(),
            roster,
            paused: (!active).then_some(Status::Bindings),
            preview: None,
        }
    }

    fn sample(&mut self, repo: &Repository, stop: &AtomicBool) -> (Time, Status) {
        let Some(roster) = self.roster.as_mut() else {
            return (Time::now(), Status::Bindings);
        };
        let (at, status) = match self.paused {
            Some(reason) => {
                let result = roster.follow(repo);
                (
                    Time::now(),
                    if result.is_err() {
                        Status::UnconfirmedTrack
                    } else {
                        reason
                    },
                )
            }
            None => self.track.sample(repo, roster, stop),
        };
        if matches!(status, Status::Confirm | Status::Changed) {
            self.paused = Some(status);
        }
        self.expire(repo, status);
        (at, self.track.record(status))
    }

    // A single outstanding preview belongs to this uninterrupted assignment generation.
    fn expire(&mut self, repo: &Repository, status: Status) {
        if matches!(
            status,
            Status::Unavailable
                | Status::Track
                | Status::Rearmed
                | Status::UnconfirmedTrack
                | Status::SoloUnavailable
                | Status::SoloTrack
        ) || self.preview.as_ref().is_some_and(|p| p.expired(repo))
        {
            self.preview = None;
        }
    }

    fn handle(&mut self, repo: &Repository, stop: &AtomicBool, request: Request) {
        // A control probe may observe a new result or disposition before the next sample.
        self.track = Track::default();
        let result = self.request(repo, stop, &request);
        if let Ok(reply) = result {
            request.reply(reply);
        }
    }

    fn request(
        &mut self,
        repo: &Repository,
        stop: &AtomicBool,
        request: &Request,
    ) -> Result<[u8; 32]> {
        use anyhow::{Context, ensure};
        let previous = self.preview.take();
        let current = self.roster.as_mut().context("No fixed Ops")?;
        if request.mode == b'c' {
            let preview = previous.context("Missing preview")?;
            ensure!(request.value == preview.receipt, "Stale receipt");
            let mut candidate = current.candidate(repo, stop)?;
            candidate.retain_results(&preview.candidate);
            ensure!(
                preview.at.elapsed() < Duration::from_secs(30)
                    && preview.candidate.same(&candidate),
                "Changed candidate"
            );
            self.roster = Some(candidate);
            self.paused = None;
            return Ok([0; 32]);
        }
        ensure!(matches!(request.mode, b's' | b'w'), "Unknown request");
        let mut candidate = current.candidate(repo, stop)?;
        if let Some(preview) = previous {
            candidate.retain_results(&preview.candidate);
        }
        ensure!(
            request.mode == if candidate.solo() { b's' } else { b'w' }
                && request.value == candidate.digest(),
            "Different mapping"
        );
        let mut receipt = [0; 32];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut receipt)?;
        self.preview = Some(Preview {
            candidate,
            receipt,
            at: Instant::now(),
        });
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focused_idle_requires_a_continuous_minute_after_each_interruption() {
        let start = Time::now();
        for interruption in [
            Status::Worker,
            Status::Working,
            Status::Blocked,
            Status::Unavailable,
            Status::Unsafe,
            Status::Bindings,
            Status::Track,
        ] {
            let mut track = Track::default();
            for i in 0..30 {
                assert_eq!(
                    track.observe(Activity::Idle(true), start.later(i * 2000)),
                    Status::Idle
                );
            }
            assert_eq!(
                track.observe(Activity::Idle(true), start.later(59999)),
                Status::Idle
            );
            assert_eq!(
                track.observe(Activity::Idle(true), start.later(60000)),
                Status::Minute
            );
            track.record(interruption);
            assert_eq!(
                track.observe(Activity::Idle(true), start.later(61000)),
                Status::Idle
            );
        }
    }
}
