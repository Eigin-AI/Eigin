//! Shared operator pins. Dashboard activity uses metadata only.
pub(crate) mod roster;

use anyhow::{Result, ensure};
use rustix::fs::{Mode, OFlags, open};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bindings {
    repository: PathBuf,
    track: String,
    tasks: Vec<TaskPin>,
    ops: Option<Pin>,
    #[serde(default)]
    titles: HashMap<String, String>,
}

#[derive(Default)]
pub(super) struct DisplayBindings {
    pins: HashMap<String, Pin>,
    ops: Option<Pin>,
    titles: HashMap<String, String>,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
enum SessionKind {
    #[default]
    Id,
    Path,
}

impl SessionKind {
    fn valid(self, value: &str) -> bool {
        match self {
            Self::Id => !value.is_empty(),
            // A session path is an opaque Herdr identity, never a filesystem lookup.
            Self::Path => {
                value.starts_with('/')
                    && value.ends_with(".jsonl")
                    && !value.chars().any(char::is_control)
            }
        }
    }
}

#[derive(Deserialize)]
struct TaskPin {
    task: String,
    #[serde(flatten)]
    pin: Pin,
}

#[derive(Clone, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
struct Pin {
    pane: String,
    terminal: String,
    #[serde(default)]
    session_kind: SessionKind,
    session: String,
}

pub(super) fn pins(path: &Path, repo: &Path, track: &str) -> Result<DisplayBindings> {
    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    ensure!(file.metadata()?.is_file(), "expected a bindings file");
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "bindings too large");
    decode(&bytes, repo, track)
}

fn decode(bytes: &[u8], repo: &Path, track: &str) -> Result<DisplayBindings> {
    let config: Bindings = serde_json::from_slice(bytes)?;
    ensure!(
        config.repository == repo && config.track == track,
        "wrong scope"
    );
    let mut panes = HashSet::new();
    let mut sessions = HashSet::new();
    ensure!(config.tasks.len() <= 16, "at most 16 live pins");
    let mut tasks = HashMap::new();
    for TaskPin { task, pin } in config.tasks {
        eigin_weaver::validate_id(&task)?;
        pin.validate()?;
        ensure!(
            panes.insert(pin.pane.clone()) && sessions.insert(pin.session.clone()),
            "ambiguous pin"
        );
        ensure!(tasks.insert(task, pin).is_none(), "duplicate task");
    }
    if let Some(ops) = &config.ops {
        ops.validate()?;
        ensure!(
            tasks.values().all(|pin| pin.compatible(ops)),
            "conflicting Ops pin"
        );
    }
    validate_titles(&config.titles)?;
    Ok(DisplayBindings {
        pins: tasks,
        ops: config.ops,
        titles: config.titles,
    })
}

fn validate_titles(titles: &HashMap<String, String>) -> Result<()> {
    for (id, title) in titles {
        eigin_weaver::validate_id(id)?;
        ensure!(
            !title.trim().is_empty() && title.len() <= 256 && crate::discussion::plain_text(title),
            "invalid task title"
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct Agent {
    pane_id: String,
    terminal_id: String,
    agent: String,
    agent_status: String,
    agent_session: Session,
    #[serde(default)]
    tokens: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Session {
    agent: String,
    kind: SessionKind,
    value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Activity {
    pub status: &'static str,
    pub hint: Option<String>,
}

fn safe_intent(value: &str) -> bool {
    !value.trim().is_empty()
        && crate::discussion::plain_text(value)
        && !value.contains(['/', '\\'])
        && !value.contains(".jsonl")
}

impl Pin {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.pane.is_empty()
                && !self.pane.starts_with('-')
                && !self.terminal.is_empty()
                && self.session_kind.valid(&self.session),
            "invalid pin"
        );
        Ok(())
    }

    fn compatible(&self, other: &Self) -> bool {
        self == other || (self.pane != other.pane && self.session != other.session)
    }

    fn matches_identity(&self, agent: &Agent) -> bool {
        let session = &agent.agent_session;
        let location = agent.pane_id == self.pane && agent.terminal_id == self.terminal;
        let pi = agent.agent == "pi" && session.agent == "pi";
        let identity = session.kind == self.session_kind && session.value == self.session;
        location && pi && identity
    }

    fn matching(&self, agent: Agent) -> Option<Activity> {
        if !self.matches_identity(&agent) {
            return None;
        }
        let status = match agent.agent_status.as_str() {
            "working" => "Running",
            "idle" => "Idle",
            "done" => "Done",
            "blocked" => "Blocked",
            _ => return None,
        };
        let hint = agent
            .tokens
            .get("weaver_activity")
            .filter(|_| status == "Running")
            .filter(|s| safe_intent(s))
            .map(|s| s.trim())
            .map(str::to_owned);
        Some(Activity { status, hint })
    }

    fn observe(&self, cancel: &AtomicBool) -> Option<Activity> {
        let data = super::observe::metadata(&self.pane, cancel)?;
        self.activity_from(&data)
    }

    fn activity_from(&self, data: &[u8]) -> Option<Activity> {
        let json: serde_json::Value = serde_json::from_slice(data).ok()?;
        let result = json.get("result").unwrap_or(&json);
        let info = result
            .get("agent")
            .filter(|a| a.is_object())
            .unwrap_or(result);
        self.matching(serde_json::from_value(info.clone()).ok()?)
    }
}

// A shared poll belongs only to subscribers bound continuously since it started.
#[derive(Default)]
struct Subscribers {
    duties: HashSet<String>,
    ops: bool,
}

impl Subscribers {
    fn retain(&mut self, bindings: &DisplayBindings, pin: &Pin) {
        self.duties.retain(|id| bindings.pins.get(id) == Some(pin));
        self.ops &= bindings.ops.as_ref() == Some(pin);
    }
}

#[derive(Default)]
struct Watch {
    polling: Subscribers,
    sampled: Subscribers,
    pending: Option<thread::JoinHandle<(Instant, Option<Activity>)>>,
    cancel: Arc<AtomicBool>,
    current: Option<Activity>,
}

impl Watch {
    fn poll(&mut self, pin: &Pin, bindings: &DisplayBindings) {
        self.polling.retain(bindings, pin);
        self.current = None;
        if self.pending.as_ref().is_some_and(|job| !job.is_finished()) {
            return;
        }
        self.sampled = std::mem::take(&mut self.polling);
        self.current = self
            .pending
            .take()
            .and_then(|job| job.join().ok())
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(2))
            .and_then(|(_, activity)| activity);
        if std::env::var("HERDR_ENV").as_deref() != Ok("1") {
            return;
        }
        self.polling = Subscribers {
            duties: bindings
                .pins
                .iter()
                .filter(|(_, p)| *p == pin)
                .map(|(id, _)| id.clone())
                .collect(),
            ops: bindings.ops.as_ref() == Some(pin),
        };
        let pin = pin.clone();
        let cancel = self.cancel.clone();
        self.pending = Some(thread::spawn(move || {
            (Instant::now(), pin.observe(&cancel))
        }));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(job) = self.pending.take() {
            let _ = job.join();
        }
    }
}

#[derive(Default)]
pub(super) struct Workers {
    watches: HashMap<Pin, Watch>,
    invalid: bool,
    ops_gap: crate::activity_gap::ActivityGap,
    ops_pending: bool,
    bindings: DisplayBindings,
}

impl Workers {
    pub fn refresh(&mut self, loaded: Result<Option<DisplayBindings>>, ids: &HashSet<&str>) {
        self.invalid = loaded.is_err();
        let bindings = loaded.ok().flatten().unwrap_or_default();
        if self.bindings.ops != bindings.ops {
            self.ops_gap = Default::default();
        }
        self.bindings = bindings;
        self.bindings.pins.retain(|id, _| ids.contains(id.as_str()));
        self.sync_watches();
        for (pin, watch) in &mut self.watches {
            watch.poll(pin, &self.bindings);
        }
        let missing = self.bindings.ops.is_some() && self.ops_status() == "Unavailable";
        self.ops_pending = self.ops_gap.pending(missing, Instant::now());
    }

    // One observation per distinct identity, even when Ops also owns a pinned duty.
    fn sync_watches(&mut self) {
        let pins: HashSet<_> = self
            .bindings
            .pins
            .values()
            .chain(&self.bindings.ops)
            .collect();
        self.watches.retain(|pin, _| pins.contains(pin));
        for pin in pins {
            self.watches.entry(pin.clone()).or_default();
        }
    }

    pub fn activity(&self, id: &str) -> Option<&Activity> {
        self.watches
            .get(self.bindings.pins.get(id)?)
            .filter(|watch| watch.sampled.duties.contains(id))?
            .current
            .as_ref()
    }

    /// Only expose an exact pane ID while the full pinned identity matches.
    pub fn verified_pane(&self, id: &str) -> Option<&str> {
        self.activity(id)?;
        let pane = self.bindings.pins.get(id)?.pane.as_str();
        (pane.trim() == pane
            && !pane.contains('/')
            && !pane.contains(".jsonl")
            && crate::discussion::plain_text(pane))
        .then_some(pane)
    }

    pub fn ops_activity(&self) -> Option<&Activity> {
        self.watches
            .get(self.bindings.ops.as_ref()?)
            .filter(|watch| watch.sampled.ops)?
            .current
            .as_ref()
    }

    /// Expose only a compact pane identifier from a matching Orchestrator sample.
    pub fn ops_pane(&self) -> Option<&str> {
        if self.ops_status() == "Unavailable" {
            return None;
        }
        let pane = self.bindings.ops.as_ref()?.pane.as_str();
        (pane.len() <= 16
            && pane
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b":_-".contains(&c)))
        .then_some(pane)
    }

    /// Distinguish missing setup from an unavailable configured observation.
    pub fn track_activity(&self) -> Option<String> {
        if self.invalid {
            return Some("Cannot read activity settings".into());
        }
        self.bindings.ops.as_ref()?;
        Some(match self.ops_status() {
            "Unavailable" if self.ops_pending => "Orchestrator · Pending".into(),
            "Unavailable" => "Cannot check Orchestrator".into(),
            status => format!("Orchestrator · {status}"),
        })
    }

    pub fn ops_status(&self) -> &'static str {
        match self.ops_activity().map(|a| a.status) {
            Some("Running") => "Working",
            Some("Idle") => "Idle",
            Some("Blocked") => "Blocked",
            _ => "Unavailable",
        }
    }

    pub fn title<'a>(&'a self, id: &'a str) -> &'a str {
        self.bindings.titles.get(id).map_or(id, |s| s.trim())
    }

    pub fn label(&self, id: &str) -> &'static str {
        if self.invalid {
            return "Invalid bindings";
        }
        if !self.bindings.pins.contains_key(id) {
            return "Unbound";
        }
        match self.activity(id).map(|a| a.status) {
            Some("Done") => "Finished",
            Some(status) => status,
            None => "Unavailable",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replacement_drops_pending_results_before_display() {
        let mut workers = Workers::default();
        let mut pin = Pin {
            pane: "pane".into(),
            terminal: "term".into(),
            session_kind: SessionKind::Id,
            session: "old".into(),
        };
        let mut watch = Watch::default();
        watch.pending = Some(thread::spawn(|| {
            (
                Instant::now(),
                Some(Activity {
                    status: "Running",
                    hint: None,
                }),
            )
        }));
        workers.watches.insert(pin.clone(), watch);
        pin.session = "new".into();
        workers.bindings.pins.insert("test".into(), pin.clone());
        workers.bindings.ops = Some(pin);
        workers.sync_watches();
        assert_eq!(workers.watches.len(), 1);
        assert!(workers.watches.values().all(|w| w.pending.is_none()));
        assert_eq!(workers.label("test"), "Unavailable");
        assert_eq!(workers.ops_status(), "Unavailable");
    }

    #[test]
    fn ops_only_shares_an_explicit_identical_worker_observation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pins.json");
        let mut config = json!({"repository":dir.path(),"track":"a","tasks":[
            {"task":"test","pane":"pane","terminal":"term","session":"session"}
        ]});
        let load = |config: &serde_json::Value| {
            std::fs::write(&file, config.to_string()).unwrap();
            pins(&file, dir.path(), "a")
        };
        let mut workers = Workers {
            bindings: load(&config).unwrap(),
            ..Workers::default()
        };
        workers.sync_watches();
        let watch = workers.watches.values_mut().next().unwrap();
        watch.sampled.duties.insert("test".into());
        watch.current = Some(Activity {
            status: "Running",
            hint: None,
        });
        assert_eq!(workers.ops_status(), "Unavailable");
        config["ops"] = json!({"pane":"pane","terminal":"term","session":"session"});
        workers.bindings = load(&config).unwrap();
        workers.sync_watches();
        assert_eq!(workers.watches.len(), 1);
        assert_eq!(workers.ops_status(), "Unavailable");
        assert_eq!(workers.label("test"), "Running");
        workers.watches.values_mut().next().unwrap().sampled.ops = true;
        assert_eq!(workers.ops_status(), "Working");
        assert_eq!(workers.label("test"), "Running");
        config["ops"]["terminal"] = json!("replacement");
        assert!(load(&config).is_err());
    }

    #[test]
    fn matching_requires_a_pinned_pi_incarnation() {
        let pin = Pin {
            pane: "pane".into(),
            terminal: "term".into(),
            session_kind: SessionKind::Id,
            session: "session".into(),
        };
        let info = json!({"agent":"pi","pane_id":"pane","terminal_id":"term","agent_status":"working","agent_session":{"agent":"pi","kind":"id","value":"session"},"tokens":{"weaver_activity":"Checking restart"}});
        let observe = |data| pin.activity_from(&serde_json::to_vec(&data).unwrap());
        assert_eq!(
            observe(info.clone()).unwrap().hint.as_deref(),
            Some("Checking restart")
        );
        for path in [
            "/agent_session/value",
            "/agent_session/kind",
            "/agent",
            "/pane_id",
            "/terminal_id",
            "/agent_status",
        ] {
            let mut other = info.clone();
            *other.pointer_mut(path).unwrap() = json!("changed");
            assert!(observe(other).is_none());
        }
        for token in [
            "",
            "  ",
            "hidden\ntext",
            "hidden\u{2066}",
            "read /tmp/test",
            "notes.jsonl",
            r"C:\test",
        ] {
            let mut other = info.clone();
            other["tokens"]["weaver_activity"] = json!(token);
            assert!(observe(other).unwrap().hint.is_none());
        }
        let mut idle = info;
        idle["agent_status"] = json!("idle");
        assert!(observe(idle).unwrap().hint.is_none());
    }

    #[test]
    fn path_activity_requires_exact_herdr_identity() {
        let value = "/synthetic/one/run.jsonl";
        let pin: Pin = serde_json::from_value(json!({
            "pane":"pane","terminal":"term","session_kind":"path","session":value
        }))
        .unwrap();
        let info = json!({
            "agent":"pi","pane_id":"pane","terminal_id":"term","agent_status":"working",
            "agent_session":{"agent":"pi","kind":"path","value":value},
            "tokens":{"weaver_activity":format!("Reading {value}")}
        });
        let observe = |data| pin.activity_from(&serde_json::to_vec(&data).unwrap());
        for body in [
            info.clone(),
            json!({"result":info}),
            json!({"result":{"agent":info}}),
        ] {
            let activity = observe(body).unwrap();
            assert_eq!(activity.status, "Running");
            assert!(activity.hint.is_none());
        }
        for (key, wrong) in [
            ("/agent_session/kind", "id"),
            ("/agent_session/value", "/synthetic/two/run.jsonl"),
            ("/agent_session/value", "/synthetic/one/./run.jsonl"),
            ("/agent_session/value", "/synthetic/one/Run.jsonl"),
            ("/agent_session/agent", "other"),
            ("/terminal_id", "replacement"),
            ("/pane_id", "replacement"),
        ] {
            let mut other = info.clone();
            *other.pointer_mut(key).unwrap() = json!(wrong);
            assert!(observe(other).is_none());
        }
        let legacy = Pin {
            session_kind: SessionKind::Id,
            ..pin
        };
        assert!(
            legacy
                .activity_from(&serde_json::to_vec(&info).unwrap())
                .is_none()
        );
    }

    #[test]
    fn path_pins_require_explicit_supported_kind_and_absolute_session() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pins.json");
        let load = |kind, value| {
            let config = json!({"repository":dir.path(),"track":"a","tasks":[{
                "task":"test","pane":"p","terminal":"t","session_kind":kind,"session":value
            }]});
            std::fs::write(&file, config.to_string()).unwrap();
            pins(&file, dir.path(), "a")
        };
        assert!(load("id", "old").is_ok());
        assert!(load("path", "/synthetic/run.jsonl").is_ok());
        assert!(load("path", "run.jsonl").is_err());
        assert!(load("path", "/synthetic/run.txt").is_err());
        assert!(load("auto", "/synthetic/run.jsonl").is_err());
    }

    #[test]
    fn duplicate_or_wrong_scope_bindings_are_unusable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pins.json");
        let pin = json!({"task":"test","pane":"pane","terminal":"term","session":"session"});
        let mut config = json!({"repository":dir.path(),"track":"a","tasks":[pin]});
        std::fs::write(&file, config.to_string()).unwrap();
        assert!(pins(&file, dir.path(), "a").is_ok());
        assert!(pins(&file, dir.path(), "b").is_err());
        assert!(pins(&file, &file, "a").is_err());
        config["tasks"][0]["terminal"] = json!("other");
        config["tasks"].as_array_mut().unwrap().push(pin);
        std::fs::write(&file, config.to_string()).unwrap();
        assert!(pins(&file, dir.path(), "a").is_err());
    }
}
