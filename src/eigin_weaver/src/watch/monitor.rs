use super::{
    activity::{self, Activity, Assignment, Enrollment},
    clock::{Episode, Proof, Time},
    confirmation::Confirmation,
    journal::{Attempt, Journal},
    observe::Service,
    sample::Check,
    storage::Store,
    work::{Wake, Work},
};
use crate::Repository;
use anyhow::{Result, ensure};
use serde_json::json;
use std::{thread, time::Duration};

enum Source {
    Recording(Enrollment),
    Service(Box<Service>),
}

impl Source {
    fn native(&self) -> bool {
        matches!(self, Self::Service(_))
    }

    fn recipient(&self) -> String {
        match self {
            Self::Recording(c) => c.ops.pin.clone(),
            Self::Service(s) => s.recipient.clone(),
        }
    }

    fn owner(&self) -> &'static str {
        match self {
            Self::Recording(_) => "native-recording",
            Self::Service(_) => "native-service-recording",
        }
    }
}

pub(super) struct Monitor<'a> {
    repo: &'a Repository,
    store: Store,
    book: Journal,
    episode: Option<Episode>,
    source: Source,
}

impl<'a> Monitor<'a> {
    pub fn open(repo: &'a Repository, store: Store) -> Result<Self> {
        let (config, seal) = store.load::<Enrollment>("enrolled.json")?;
        ensure!(
            config.mode == "recording" && config.scope == repo.scope() && config.after >= 12,
            "Recording enrollment required"
        );
        let book = Journal::load(&store, &seal)?;
        Ok(Self {
            repo,
            store,
            book,
            episode: None,
            source: Source::Recording(config),
        })
    }

    pub fn service(repo: &'a Repository, store: Store, book: Journal, service: Service) -> Self {
        Self {
            repo,
            store,
            book,
            episode: None,
            source: Source::Service(Box::new(service)),
        }
    }

    pub fn cycle(&mut self) -> Result<()> {
        let mut seconds = 0;
        let tick = self.tick(&mut seconds);
        if tick.is_err() && self.source.native() {
            Service::invalidate(&self.store)?;
        }
        let status = tick.unwrap_or_else(|_| self.book.failure_status());
        if !matches!(status, "idle" | "timer" | "cooldown") {
            self.episode = None;
        }
        let owner = self.source.owner();
        let health = json!({
            "scope":self.repo.scope(),"owner":owner,
            "at":chrono::Utc::now().timestamp_millis() as f64/1000.,
            "status":status,"seconds":seconds
        });
        self.store.publish("health", &health)
    }

    fn check(&mut self, advance: bool) -> Result<Check> {
        let config = match &mut self.source {
            Source::Service(service) => {
                return service.check(self.repo, &self.store, &self.book, advance);
            }
            Source::Recording(config) => config,
        };
        let store = &self.store;
        let book = &mut self.book;
        let repo = self.repo;
        let (_, seal) = store.load::<Enrollment>("enrolled.json")?;
        ensure!(
            *book == Journal::load(store, &seal)?,
            "Recording state changed"
        );
        let (assignment, hash) = store.load::<Assignment>("assignment.json")?;
        ensure!(assignment.track == "weaver", "Wrong track");
        if advance && assignment.generation > book.generation {
            self.episode = None;
            book.generation = assignment.generation;
            book.roster = hash.clone();
            book.save(store)?;
        }
        ensure!(
            assignment.generation == book.generation && hash == book.roster,
            "Stale roster"
        );
        let mut work = Work::read(repo, config.after)?;
        if assignment.mode != "active" {
            work.gate = Some("paused");
        }
        let (activity, external, observed) =
            activity::observe(store, config, &assignment, &repo.root)?;
        Ok(Check {
            work,
            activity,
            external,
            observed,
            now: Time::now(),
            fence: None,
        })
    }

    fn quarantine(&mut self) -> Result<&'static str> {
        if self.source.native() {
            Service::invalidate(&self.store)?;
        }
        self.episode = None;
        Ok("uncertain")
    }

    fn tick(&mut self, seconds: &mut u64) -> Result<&'static str> {
        if self.book.uncertain() {
            return self.quarantine();
        }
        let check = self.check(true)?;
        if !matches!(check.activity, Activity::Idle(_)) {
            self.episode = None;
        }
        if check.uncertain() {
            return Ok("uncertain");
        }
        if check.activity == Activity::Working {
            self.book.uptake(&self.store, check.now.wall)?;
        }
        if let Some(gate) = check.work.gate {
            return Ok(gate);
        }
        match check.activity {
            Activity::Idle(focus) => self.idle(check, focus, seconds),
            _ => Ok(check.busy()),
        }
    }

    fn idle(&mut self, check: Check, focused: bool, seconds: &mut u64) -> Result<&'static str> {
        let proof = Episode::sample(&mut self.episode, check.now, focused);
        *seconds = (proof.elapsed_ms / 1000).min(60);
        let next = self.book.next(&check.work);
        if next.is_none() && check.already_recorded() {
            return Ok("recorded");
        }
        let wake = next.unwrap_or(Wake::Heartbeat);
        if let Some(gate) = self.book.gate(&wake, check.now.wall, check.external) {
            return Ok(gate);
        }
        if wake == Wake::Heartbeat && proof.elapsed_ms < 60000 {
            return Ok(check.idle_label());
        }
        self.submit(check, wake, proof)?;
        Ok("recorded")
    }

    // A cached editor snapshot cannot satisfy either submission check.
    fn confirm(&mut self, initial: &Check, previous: Time) -> Result<Time> {
        let guard = Confirmation::new(previous, self.source.native(), self.book.uncertain());
        loop {
            let check = self
                .check(false)
                .map_err(|error| guard.unavailable(error))?;
            guard.verify(initial, &check)?;
            if check.fresh(guard.start) {
                return Ok(check.now);
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    fn submit(&mut self, initial: Check, wake: Wake, proof: Proof) -> Result<()> {
        thread::sleep(Duration::from_millis(650));
        let confirmed = self.confirm(&initial, initial.now)?;
        let attempt = Attempt::new(&self.book, self.source.recipient(), wake, proof);
        self.book
            .reserve(&self.store, attempt)
            .inspect_err(|_| eprintln!("watch: pre-transport stage=reservation reason=journal"))?;
        // The first complete fresh check is the last observation, not a new idle episode.
        self.confirm(&initial, confirmed)?;
        self.book
            .record(&self.store)
            .inspect_err(|_| eprintln!("watch: stage=record outcome=uncertain"))
    }
}
