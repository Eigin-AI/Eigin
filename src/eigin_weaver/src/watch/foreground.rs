//! One read-only sampler per foreground owner. Publish only status and a content-free summary.
use super::{
    activity::Activity,
    clock::{Episode, Time},
    pending::Reading,
    work::Work,
};
use crate::{
    Repository,
    live::roster::{
        Roster,
        recovery::{Authority, Recovery},
    },
};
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

fn gate(reading: &Reading, roster: &mut Roster) -> Result<Option<Status>> {
    let Some(state) = &reading.state else {
        return Ok(Some(Status::Track));
    };
    if !reading.matches(roster) {
        return Ok(Some(Status::Changed));
    }
    if roster.reconcile(state)? {
        return Ok(Some(Status::Rearmed));
    }
    if roster.bind(state).is_err() {
        return Ok(Some(Status::Confirm));
    }
    if state
        .duties
        .iter()
        .any(|d| matches!(d.delivery, Delivery::Unknown))
    {
        return Ok(Some(Status::Unsafe));
    }
    if state
        .duties
        .iter()
        .any(|d| matches!(d.state, eigin_weaver::State::Held { .. }))
    {
        return Ok(Some(Status::Blocked));
    }
    Ok(match reading.work() {
        Some(work) => work_gate(work),
        None => Some(Status::Unsafe),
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

impl Status {
    fn is_idle(self) -> bool {
        matches!(
            self,
            Self::Idle | Self::Minute | Self::Solo | Self::SoloMinute
        )
    }
}

impl Track {
    fn timely(start: Time, at: Time) -> bool {
        at.follows(start) && at.gap_ms(start) < 4000
    }

    fn sample(
        &mut self,
        start: Time,
        activity: Result<Activity, Status>,
        solo: bool,
    ) -> (Time, Status) {
        let at = Time::now();
        let status = match activity {
            Err(status) => status,
            Ok(_) if !Self::timely(start, at) => Status::Unavailable,
            Ok(active) => self.observe(active, at),
        };
        (at, status.with_solo(solo))
    }

    fn check(
        repo: &Repository,
        roster: &mut Roster,
        cancel: &AtomicBool,
        first: &mut Reading,
        recovery: &mut Recovery,
        authority: Authority,
        fresh: impl Fn() -> bool,
    ) -> Result<Activity, Status> {
        if !roster.unchanged(repo) {
            return Err(Status::Changed);
        }
        let before = gate(first, roster).map_err(|_| Status::Track)?;
        if let Some(
            status @ (Status::Rearmed | Status::Track | Status::Confirm | Status::Changed),
        ) = before
        {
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
        if let Some(state) = &first.state
            && state.recovers_reviews()
        {
            let Some(restored) = recovery
                .accept(repo, roster, state, authority, fresh)
                .map_err(|_| Status::Unavailable)?
            else {
                return Err(Status::Rearmed);
            };
            first.recorded(restored).map_err(|_| Status::Track)?;
        }
        let last = Reading::selected(repo, Some(roster));
        if let Some(status) = gate(&last, roster).map_err(|_| Status::Track)?.or(before) {
            return Err(status);
        }
        if !first.unchanged(&last) {
            recovery.reset_work();
            return Err(Status::Blocked);
        }
        if recovery.unresolved() {
            return Err(Status::Blocked);
        }
        Self::participant_status(active, roster, &last)
    }

    fn participant_status(
        active: Activity,
        roster: &Roster,
        reading: &Reading,
    ) -> Result<Activity, Status> {
        if roster.has_finish() {
            return Err(Status::Review);
        }
        // A saved notice gates idle credit without overriding observed work.
        if matches!(active, Activity::Working | Activity::Worker) {
            return Ok(active);
        }
        if roster.review() || Self::pending_duty(reading) {
            return Err(Status::Blocked);
        }
        Ok(active)
    }

    fn pending_duty(reading: &Reading) -> bool {
        reading.state.as_ref().is_some_and(|s| {
            s.duties.iter().any(|d| {
                d.progress.as_ref().is_some_and(|p| p.pending.is_some())
                    || d.status(chrono::Utc::now()) == eigin_weaver::Status::Overdue
            })
        })
    }

    fn record(&mut self, status: Status) -> Status {
        if !status.is_idle() {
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

type Published = (Time, Status, Option<super::pending::Summary>);

pub(crate) struct Observer {
    latest: Arc<Mutex<Published>>,
    cancel: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Observer {
    /// Start after election and join before releasing the repository lease.
    pub(crate) fn start(repo: Repository, port: Port, recording: bool) -> Result<Self> {
        let latest = Arc::new(Mutex::new((Time::now(), Status::Checking, None)));
        let cancel = Arc::new(AtomicBool::new(false));
        let output = latest.clone();
        let stop = cancel.clone();
        let worker = thread::Builder::new().spawn(move || {
            let mut owner = Owner::new(&repo, recording);
            let mut due = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                if Instant::now() >= due {
                    let result = owner.observe(&repo, &stop);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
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
    recovery: Recovery,
    last_sample: Option<Time>,
    authority: Authority,
    track: Track,
    roster: Option<Roster>,
    startup_bindings: Option<[u8; 32]>,
    paused: Option<Status>,
    preview: Option<Preview>,
}

impl Owner {
    fn new(repo: &Repository, recording: bool) -> Self {
        let state = repo
            .load()
            .ok()
            .flatten()
            .filter(|s| repo.check_track(&s.track).is_ok());
        let mut roster = state
            .as_ref()
            .and_then(|s| Roster::for_selection(repo, s).ok());
        let active = roster
            .as_mut()
            .zip(state.as_ref())
            .is_some_and(|(r, s)| r.bind(s).is_ok() && !r.solo());
        Self {
            recovery: Recovery::default(),
            last_sample: None,
            authority: if recording {
                Authority::Recorder
            } else {
                Authority::ReadOnly
            },
            track: Track::default(),
            roster,
            startup_bindings: if state.is_none() {
                Roster::input_digest(repo)
            } else {
                None
            },
            paused: (!active).then_some(Status::Bindings),
            preview: None,
        }
    }

    fn observe(&mut self, repo: &Repository, stop: &AtomicBool) -> Published {
        let mut first = Reading::selected(repo, self.roster.as_ref());
        if let Some(roster) = &mut self.roster {
            roster.begin_poll();
        }
        let (at, mut status) = self.sample(repo, stop, &mut first);
        let (mut summary, stable) = first.finish(repo, self.roster.as_ref(), at.wall);
        if self.recovery.unresolved() {
            summary.reconcile_review();
        }
        if !stable
            && (status.is_idle()
                || (status == Status::Review
                    && self.roster.as_ref().is_some_and(Roster::recovers_reviews)))
        {
            status = Status::Blocked.with_solo(self.roster.as_ref().is_some_and(Roster::solo));
        }
        (at, self.track.record(status), Some(summary))
    }

    fn sample(
        &mut self,
        repo: &Repository,
        stop: &AtomicBool,
        first: &mut Reading,
    ) -> (Time, Status) {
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
            None => {
                let start = Time::now();
                if roster.recovers_reviews()
                    && self.last_sample.is_some_and(|last| !start.follows(last))
                {
                    self.recovery.interrupt();
                }
                let previous = self.last_sample.replace(start);
                let activity = Track::check(
                    repo,
                    roster,
                    stop,
                    first,
                    &mut self.recovery,
                    self.authority,
                    || {
                        let at = Time::now();
                        Track::timely(start, at) && previous.is_none_or(|last| at.follows(last))
                    },
                );
                if roster.recovers_reviews() {
                    match activity {
                        Err(Status::Unavailable | Status::Track | Status::Changed) => {
                            self.recovery.interrupt()
                        }
                        Err(Status::Rearmed | Status::Confirm) => self.recovery.reset_work(),
                        _ => (),
                    }
                }
                self.track.sample(start, activity, roster.solo())
            }
        };
        if matches!(status, Status::Confirm | Status::Changed) {
            self.paused = Some(status);
        }
        self.expire(repo, status);
        (at, status)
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
        self.recovery.reset_work();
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
        // Recovery still requires preview and confirmation against the original file.
        if self.roster.is_none()
            && let Some(digest) = self.startup_bindings
        {
            let restored = Roster::load(repo)?;
            ensure!(digest == restored.digest(), "Changed startup bindings");
            self.roster = Some(restored);
        }
        let current = self.roster.as_mut().context("No fixed Ops")?;
        if request.mode == b'c' {
            let preview = previous.context("Missing preview")?;
            ensure!(request.value == preview.receipt, "Stale receipt");
            let mut candidate = current.candidate(repo, stop, &mut self.recovery)?;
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
        let mut candidate = current.candidate(repo, stop, &mut self.recovery)?;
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
