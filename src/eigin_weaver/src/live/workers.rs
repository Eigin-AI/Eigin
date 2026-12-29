//! Operator pins are separate from the durable task store. Never read a terminal.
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
    tasks: Vec<Pin>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    task: String,
    pane: String,
    terminal: String,
    session: String,
}

pub(super) fn pins(path: &Path, repo: &Path, track: &str) -> Result<HashMap<String, Pin>> {
    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    ensure!(file.metadata()?.is_file(), "expected a bindings file");
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "bindings too large");
    let config: Bindings = serde_json::from_slice(&bytes)?;
    ensure!(
        config.repository == repo && config.track == track,
        "wrong scope"
    );
    let mut panes = HashSet::new();
    let mut sessions = HashSet::new();
    ensure!(config.tasks.len() <= 16, "at most 16 live pins");
    let mut tasks = HashMap::new();
    for pin in config.tasks {
        eigin_weaver::validate_id(&pin.task)?;
        ensure!(
            !pin.pane.is_empty()
                && !pin.pane.starts_with('-')
                && !pin.terminal.is_empty()
                && !pin.session.is_empty(),
            "invalid pin"
        );
        ensure!(
            panes.insert(pin.pane.clone()) && sessions.insert(pin.session.clone()),
            "ambiguous pin"
        );
        ensure!(
            tasks.insert(pin.task.clone(), pin).is_none(),
            "duplicate task"
        );
    }
    Ok(tasks)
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
    kind: String,
    value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Activity {
    pub status: &'static str,
    pub hint: Option<String>,
}

impl Pin {
    fn matching(&self, agent: Agent) -> Option<Activity> {
        let session = agent.agent_session;
        let location = agent.pane_id == self.pane && agent.terminal_id == self.terminal;
        let pi = agent.agent == "pi" && session.agent == "pi";
        let identity = session.kind == "id" && session.value == self.session;
        let matches = location && pi && identity;
        if !matches {
            return None;
        }
        let status = match agent.agent_status.as_str() {
            "working" => "Running",
            "idle" | "done" => "Idle",
            "blocked" => "Blocked",
            _ => return None,
        };
        let hint = (status == "Running")
            .then(|| agent.tokens.get("weaver_activity").cloned())
            .flatten();
        Some(Activity { status, hint })
    }

    fn observe(&self, cancel: &AtomicBool) -> Option<Activity> {
        let data = super::observe::metadata(&self.pane, cancel)?;
        let json: serde_json::Value = serde_json::from_slice(&data).ok()?;
        let result = json.get("result").unwrap_or(&json);
        let info = result
            .get("agent")
            .filter(|a| a.is_object())
            .unwrap_or(result);
        self.matching(serde_json::from_value(info.clone()).ok()?)
    }
}

struct Watch {
    pin: Pin,
    pending: Option<thread::JoinHandle<(Instant, Option<Activity>)>>,
    cancel: Arc<AtomicBool>,
    current: Option<Activity>,
}

impl Watch {
    fn new(pin: Pin) -> Self {
        Self {
            pin,
            pending: None,
            cancel: Arc::default(),
            current: None,
        }
    }

    fn poll(&mut self) {
        self.current = None;
        if self.pending.as_ref().is_some_and(|job| !job.is_finished()) {
            return;
        }
        self.current = self
            .pending
            .take()
            .and_then(|job| job.join().ok())
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(2))
            .and_then(|(_, activity)| activity);
        if std::env::var("HERDR_ENV").as_deref() != Ok("1") {
            return;
        }
        let pin = self.pin.clone();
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
    watches: HashMap<String, Watch>,
    invalid: bool,
}

impl Workers {
    pub fn refresh(&mut self, loaded: Result<Option<HashMap<String, Pin>>>, ids: &HashSet<&str>) {
        self.invalid = loaded.is_err();
        let pins = loaded.ok().flatten().unwrap_or_default();
        self.retain_matching(&pins, ids);
        for (id, pin) in pins {
            if !ids.contains(id.as_str()) {
                continue;
            }
            let watch = self.watches.entry(id).or_insert_with(|| Watch::new(pin));
            watch.poll();
        }
    }

    fn retain_matching(&mut self, pins: &HashMap<String, Pin>, ids: &HashSet<&str>) {
        self.watches
            .retain(|id, w| ids.contains(id.as_str()) && pins.get(id) == Some(&w.pin));
    }

    pub fn activity(&self, id: &str) -> Option<&Activity> {
        self.watches.get(id)?.current.as_ref()
    }

    pub fn label(&self, id: &str) -> &'static str {
        if self.invalid {
            return "Invalid bindings";
        }
        if !self.watches.contains_key(id) {
            return "Unbound";
        }
        self.activity(id).map_or("Unavailable", |a| a.status)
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
            task: "test".into(),
            pane: "pane".into(),
            terminal: "term".into(),
            session: "old".into(),
        };
        let mut watch = Watch::new(pin.clone());
        watch.pending = Some(thread::spawn(|| {
            (
                Instant::now(),
                Some(Activity {
                    status: "Running",
                    hint: None,
                }),
            )
        }));
        workers.watches.insert(pin.task.clone(), watch);
        pin.session = "new".into();
        let pins = HashMap::from([(pin.task.clone(), pin)]);
        workers.retain_matching(&pins, &HashSet::from(["test"]));
        assert_eq!(workers.label("test"), "Unbound");
    }

    #[test]
    fn matching_requires_a_pinned_pi_incarnation() {
        let pin = Pin {
            task: "test".into(),
            pane: "pane".into(),
            terminal: "term".into(),
            session: "session".into(),
        };
        let info = json!({"agent":"pi","pane_id":"pane","terminal_id":"term","agent_status":"working","agent_session":{"agent":"pi","kind":"id","value":"session"},"tokens":{"weaver_activity":"Checking restart"}});
        let observe = |data| pin.matching(serde_json::from_value(data).unwrap());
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
        let mut idle = info;
        idle["agent_status"] = json!("idle");
        assert!(observe(idle).unwrap().hint.is_none());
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
