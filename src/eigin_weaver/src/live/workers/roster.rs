//! Explicit owner observation. Display bindings alone never opt into editor checks.
use super::{Agent, Pin, decode};
use crate::{
    Repository,
    live::observe,
    private,
    watch::{self, Activity},
};
use anyhow::{Context, Result, ensure};
use eigin_weaver::{Duty, Snapshot, State};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn input(repo: &Repository) -> Result<Option<Vec<u8>>> {
    let Some(dir) = repo.workspace()? else {
        return Ok(None);
    };
    let Some(file) = private::open_input(&dir, "bindings.json")? else {
        return Ok(None);
    };
    let mut raw = Vec::new();
    file.take(65537).read_to_end(&mut raw)?;
    ensure!(raw.len() <= 65536, "Oversize roster");
    Ok(Some(raw))
}

fn participant<'a>(rows: &'a [Value], pin: &Pin) -> Result<&'a Value> {
    let mut found = rows.iter().filter(|row| {
        row["pane_id"] == pin.pane
            || row["terminal_id"] == pin.terminal
            || row["agent_session"]["value"] == pin.session
    });
    let row = found.next().context("Missing participant")?;
    let agent: Agent = serde_json::from_value(row.clone())?;
    ensure!(
        found.next().is_none() && pin.matches_identity(&agent),
        "Stale pin"
    );
    Ok(row)
}

fn list(roster: &mut Roster, root: &Path, cancel: &AtomicBool) -> Result<Activity> {
    let raw = observe::agents(cancel).context("Missing list")?;
    let (value, _) = watch::parse(&raw)?;
    let rows = value["result"]["agents"]
        .as_array()
        .context("Missing agents")?;
    roster.observe_rows(root, rows)
}

impl Roster {
    /// Only the original Ops pane may be probed for editor availability.
    pub(crate) fn ops_pane(&self) -> &str {
        &self.pins[0].pane
    }

    /// Apply participant evidence without probing any editors.
    pub(crate) fn observe_rows(&mut self, root: &Path, rows: &[Value]) -> Result<Activity> {
        let mut locations = Vec::new();
        let mut review = self.review.clone();
        let mut levels = self.levels.as_ref().map(|_| BTreeMap::new());
        let pins = &self.pins;
        let mut busy = None;
        let mut focus = None;
        for (i, pin) in pins.iter().enumerate() {
            let row = participant(rows, pin)?;
            let cwd = Path::new(row["cwd"].as_str().context("Missing cwd")?);
            if cwd.as_os_str() != root.as_os_str() {
                ensure!(i > 0 && linked(root, cwd)?, "Wrong checkout");
            }
            locations.push(cwd.to_owned());
            if i == 0 {
                focus = row["focused"].as_bool();
            }
            let task = i.checked_sub(1).map(|n| &self.tasks[n]);
            if let (Some(levels), Some(task)) = (&mut levels, task) {
                levels.insert(task.clone(), recovery::Level::from_row(row));
            }
            activity(
                row,
                task,
                levels.is_none().then_some(&mut review),
                &mut busy,
            )?;
        }
        ensure!(
            self.locations.is_empty() || self.locations == locations,
            "Checkout changed"
        );
        self.locations = locations;
        self.review = review;
        self.levels = levels;
        match busy {
            Some(state) => Ok(state),
            None => Ok(Activity::Idle(focus.context("Missing focus")?)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Review {
    Notice,
    Finished,
}

fn activity(
    row: &Value,
    task: Option<&String>,
    review: Option<&mut BTreeMap<String, Review>>,
    busy: &mut Option<Activity>,
) -> Result<()> {
    if row.get("permission_pending").is_some_and(|p| p != false) {
        *busy = Some(Activity::Editor);
    }
    match row["agent_status"].as_str() {
        Some("idle") => (),
        Some("done") => {
            let id = task.context("Unexpected Ops result")?;
            if let Some(review) = review {
                review.insert(id.clone(), Review::Finished);
            }
        }
        Some("working") => {
            busy.get_or_insert(if task.is_none() {
                Activity::Working
            } else {
                Activity::Worker
            });
        }
        Some("blocked") => *busy = Some(Activity::Editor),
        _ => anyhow::bail!("Unknown activity"),
    }
    Ok(())
}

// Check both sides of Git's linked worktree registration without running checkout code.
fn linked(root: &Path, cwd: &Path) -> Result<bool> {
    fn pointer(path: &Path) -> Result<String> {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() < 8192,
            "Invalid worktree pointer"
        );
        Ok(std::fs::read_to_string(path)?.trim_end().to_owned())
    }
    ensure!(
        cwd.is_absolute() && cwd.canonicalize()? == cwd,
        "Invalid checkout"
    );
    let file = cwd.join(".git");
    let git = pointer(&file)?;
    let dir = Path::new(git.strip_prefix("gitdir: ").context("Invalid worktree")?);
    Ok(dir.parent() == Some(root.join(".git/worktrees").as_path())
        && dir.canonicalize()? == dir
        && Path::new(&pointer(&dir.join("gitdir"))?) == file
        && pointer(&dir.join("commondir"))? == "../..")
}

#[derive(PartialEq, Eq, Clone, serde::Serialize)]
struct WaitKey {
    owner: String,
    revision: u64,
    next: String,
    state: String,
}

impl WaitKey {
    fn from(d: &Duty) -> Self {
        Self {
            owner: d.owner.clone(),
            revision: d.revision(),
            next: d.next.clone(),
            state: serde_json::to_string(&d.state).expect("serializable duty"),
        }
    }

    fn disposed(&self, d: &Duty) -> bool {
        self.owner == d.owner
            && self.revision.checked_add(1) == Some(d.revision())
            && d.progress
                .as_ref()
                .is_some_and(|p| p.last.as_ref().is_some_and(|e| e.revision == self.revision))
    }
}

pub(crate) struct Roster {
    pub(crate) track: String,
    raw: Vec<u8>,
    pins: Vec<Pin>,
    tasks: Vec<String>,
    waits: BTreeMap<String, WaitKey>,
    duties: BTreeMap<String, String>,
    locations: Vec<PathBuf>,
    review: BTreeMap<String, Review>,
    levels: Option<BTreeMap<String, recovery::Level>>,
}

impl Roster {
    /// Remember the startup file without accepting any participant or track from it.
    pub(crate) fn input_digest(repo: &Repository) -> Option<[u8; 32]> {
        Some(Sha256::digest(input(repo).ok()??).into())
    }

    pub(crate) fn load(repo: &Repository) -> Result<Self> {
        let state = repo.load()?.context("Missing state")?;
        repo.check_track(&state.track)?;
        Self::for_selection(repo, &state)
    }

    /// Check bindings against the already validated repository selection.
    pub(crate) fn for_selection(repo: &Repository, state: &Snapshot) -> Result<Self> {
        let raw = input(repo)?.context("Missing bindings")?;
        watch::parse(&raw)?;
        let bindings = decode(&raw, &repo.common, &state.track)?;
        let mut pins = vec![bindings.ops.context("Missing Orchestrator")?];
        let mut workers: Vec<_> = bindings.pins.into_iter().collect();
        workers.sort_by(|a, b| a.0.cmp(&b.0));
        let mut tasks = Vec::new();
        for (task, pin) in workers {
            tasks.push(task);
            pins.push(pin);
        }
        let mut terminals = HashSet::new();
        ensure!(
            pins.iter().all(|p| terminals.insert(&p.terminal)),
            "Ambiguous roster"
        );
        Ok(Self {
            track: state.track.clone(),
            raw,
            pins,
            tasks,
            waits: BTreeMap::new(),
            duties: BTreeMap::new(),
            locations: vec![],
            review: BTreeMap::new(),
            levels: state.recovers_reviews().then(BTreeMap::new),
        })
    }

    pub(crate) fn preview_valid(&self, repo: &Repository) -> bool {
        if !self.unchanged(repo) || repo.check_track(&self.track).is_err() {
            return false;
        }
        let Ok(Some(state)) = repo.load() else {
            return false;
        };
        state.track == self.track
            && state.duties.len() == self.duties.len()
            && state.duties.iter().all(|d| {
                self.duties.get(&d.id) == Some(&d.owner)
                    && self
                        .waits
                        .get(&d.id)
                        .is_none_or(|key| key == &WaitKey::from(d))
            })
    }

    /// Bind legacy assignment evidence to the exact native participant set.
    pub(crate) fn matches_pin(
        &self,
        task: Option<&str>,
        pin: (&str, &str),
        identity: &[String; 3],
    ) -> bool {
        let participant = match task {
            None => &self.pins[0],
            Some(job) if self.tasks == [job] => &self.pins[1],
            Some(_) => return false,
        };
        let kind = match participant.session_kind {
            super::SessionKind::Id => "id",
            super::SessionKind::Path => "path",
        };
        (participant.pane.as_str(), kind) == pin
            && participant.terminal == identity[0]
            && participant.session == identity[1]
    }

    pub(crate) fn solo(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Bind recorded worker results to the confirmed participants and exact waits.
    pub(crate) fn result_binding(&self) -> Result<[u8; 32]> {
        let bytes = serde_json::to_vec(&(self.digest(), &self.waits))?;
        Ok(Sha256::digest(bytes).into())
    }

    /// Only the original wait can inherit an observed result.
    pub(crate) fn finished(&self, duty: &Duty) -> bool {
        self.review.get(&duty.id) == Some(&Review::Finished)
            && self.waits.get(&duty.id) == Some(&WaitKey::from(duty))
    }

    pub(crate) fn has_finish(&self) -> bool {
        self.review.values().any(|r| *r == Review::Finished)
    }

    pub(crate) fn review(&self) -> bool {
        !self.review.is_empty()
    }

    pub(crate) fn digest(&self) -> [u8; 32] {
        Sha256::digest(&self.raw).into()
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        self.raw == other.raw
            && self.waits == other.waits
            && self.locations == other.locations
            && self.duties == other.duties
            && self.review == other.review
    }

    pub(crate) fn unchanged(&self, repo: &Repository) -> bool {
        matches!(input(repo), Ok(Some(raw)) if raw == self.raw)
    }

    /// Bind worker duties only. Ops timers still pass through the normal work gates.
    pub(crate) fn bind(&mut self, state: &Snapshot) -> Result<()> {
        ensure!(state.track == self.track, "Wrong track");
        ensure!(
            state.recovers_reviews() == self.levels.is_some(),
            "Review mode changed"
        );
        self.check_duties(state)?;
        let mut waits = BTreeMap::new();
        for d in &state.duties {
            if self.include(d)? {
                // A receipt blocks idle probing even before the sampled pin is verified.
                if state.review(&d.id).is_some() {
                    self.review.entry(d.id.clone()).or_insert(Review::Notice);
                }
                waits.insert(d.id.clone(), WaitKey::from(d));
            }
        }
        ensure!(waits.len() == self.tasks.len(), "Missing duty");
        if self.waits.is_empty() {
            self.waits = waits;
        } else {
            ensure!(self.waits == waits, "Changed duties");
        }
        Ok(())
    }

    fn include(&mut self, d: &Duty) -> Result<bool> {
        if matches!(d.state, State::Complete) {
            let last = d
                .progress
                .as_ref()
                .and_then(|p| p.last.as_ref())
                .context("Missing disposition")?;
            ensure!(
                last.revision.checked_add(1) == Some(d.revision()),
                "Stale disposition"
            );
            return Ok(false);
        }
        if !self.tasks.contains(&d.id) {
            ensure!(d.owner == "Ops", "Missing worker");
            return Ok(false);
        }
        if d.progress.as_ref().is_some_and(|p| p.pending.is_some()) {
            self.review.entry(d.id.clone()).or_insert(Review::Notice);
        }
        Ok(true)
    }

    // A disappearing duty is not evidence that the worker was released.
    fn check_duties(&mut self, state: &Snapshot) -> Result<()> {
        let duties: BTreeMap<_, _> = state
            .duties
            .iter()
            .map(|d| (d.id.clone(), d.owner.clone()))
            .collect();
        ensure!(
            self.duties
                .iter()
                .all(|(id, owner)| duties.get(id) == Some(owner)),
            "Lost duty"
        );
        self.duties = duties;
        Ok(())
    }

    /// Never retire a worker from a missing row or a terminal status.
    pub(crate) fn reconcile(&mut self, state: &Snapshot) -> Result<bool> {
        ensure!(state.track == self.track, "Wrong track");
        let mut advanced = false;
        for (id, key) in &mut self.waits {
            let duty = state
                .duties
                .iter()
                .find(|d| d.id == *id)
                .context("Missing duty")?;
            if *key == WaitKey::from(duty) {
                continue;
            }
            let new_notice = duty.progress.as_ref().is_some_and(|p| p.pending.is_some());
            ensure!(
                key.disposed(duty) && (state.recovers_reviews() || !new_notice),
                "Unverified disposition"
            );
            if matches!(duty.state, State::Waiting(_)) {
                *key = WaitKey::from(duty);
                self.review.remove(id);
                advanced = true;
            } else {
                ensure!(matches!(duty.state, State::Complete), "Unverified state");
            }
        }
        Ok(advanced)
    }

    pub(crate) fn follow(&mut self, repo: &Repository) -> Result<()> {
        repo.check_track(&self.track)?;
        let state = repo.load()?.context("Missing state")?;
        self.reconcile(&state)?;
        self.check_duties(&state)
    }

    fn worker(&self, id: &str) -> Option<(&Pin, &PathBuf)> {
        let index = self.tasks.iter().position(|task| task == id)? + 1;
        Some((&self.pins[index], self.locations.get(index)?))
    }

    /// A preview can preserve an observation only for the same participant and wait.
    pub(crate) fn retain_results(&mut self, source: &Self) {
        for (id, reason) in &source.review {
            let Some(worker) = source.worker(id) else {
                continue;
            };
            if *reason != Review::Finished {
                continue;
            }
            if Some(worker) == self.worker(id) && self.waits.get(id) == source.waits.get(id) {
                self.review.insert(id.clone(), *reason);
            }
        }
    }

    pub(crate) fn candidate(
        &mut self,
        repo: &Repository,
        cancel: &AtomicBool,
        recovery: &mut recovery::Recovery,
    ) -> Result<Self> {
        let mut next = Self::load(repo)?;
        ensure!(self.track == next.track, "Changed selection");
        ensure!(self.pins[0] == next.pins[0], "Changed Ops");
        let state = repo.load()?.context("Missing state")?;
        repo.check_track(&self.track)?;
        self.reconcile(&state)?;
        self.check_duties(&state)?;
        next.bind(&state)?;
        for id in self.waits.keys() {
            let d = state
                .duties
                .iter()
                .find(|d| d.id == *id)
                .context("Missing duty")?;
            ensure!(
                matches!(d.state, State::Complete) || next.waits.contains_key(id),
                "Dropped worker"
            );
        }
        list(
            &mut next,
            repo.common.parent().context("Missing root")?,
            cancel,
        )?;
        recovery.preview(&next, &state)?;
        ensure!(next.unchanged(repo), "Changed input");
        let after = repo.load()?.context("Missing state")?;
        self.reconcile(&after)?;
        ensure!(
            serde_json::to_vec(&state)? == serde_json::to_vec(&after)?,
            "Changed duties"
        );
        repo.check_track(&self.track)?;
        next.bind(&after)?;
        next.retain_results(self);
        self.retain_results(&next);
        Ok(next)
    }

    pub(crate) fn sample(
        &mut self,
        repo: &Repository,
        cancel: &AtomicBool,
        inspect_editor: bool,
    ) -> Result<Option<Activity>> {
        let root = repo.common.parent().context("Missing main checkout")?;
        let initial = list(self, root, cancel)?;
        let idle = matches!(initial, Activity::Idle(_));
        let needs_editor = inspect_editor && idle && !self.review() && !self.reported_done();
        if !needs_editor {
            return Ok(Some(initial));
        }
        if !self.unchanged(repo) {
            return Ok(None);
        }
        let initial_levels = self.levels.clone();
        let bytes = observe::editor(&self.pins[0].pane, cancel).context("Missing editor")?;
        ensure!(
            list(self, root, cancel)? == initial && self.levels == initial_levels,
            "Participants changed"
        );
        if !watch::blank(&bytes, root) {
            return Ok(Some(Activity::Editor));
        }
        Ok(Some(initial))
    }
}

pub(crate) mod recovery;
