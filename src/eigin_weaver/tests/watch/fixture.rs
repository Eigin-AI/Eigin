use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn write(path: &Path, data: &Value) -> String {
    let tmp = path.with_extension("next");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .unwrap();
    let bytes = serde_json::to_vec(data).unwrap();
    f.write_all(&bytes).unwrap();
    fs::rename(tmp, path).unwrap();
    hash(&bytes)
}

fn private(path: &Path) {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .unwrap();
}

pub fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn pin(agent: &Value) -> String {
    let input = json!([
        agent["pane"],
        agent["kind"],
        [agent["terminal"], agent["session"], agent["cwd"]]
    ]);
    hash(&serde_json::to_vec(&input).unwrap())
}

pub struct Fixture {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub dir: PathBuf,
    pub sample: Value,
    child: Option<Child>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Fixture {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let dir = root.join("watch/recording-606");
        for path in ["health", "outbox"] {
            private(&dir.join(path));
        }
        private(&root.join(".weaver/tracks/weaver"));
        fs::write(
            root.join(".weaver/tracks/weaver/README.md"),
            "---\narchived: false\nmilestones: []\n---\n# Weaver\n",
        )
        .unwrap();
        let edge = "─".repeat(32);
        let sample = json!({"ops":{"pane":"ops","terminal":"T","agent":"pi","session_agent":"pi","kind":"id","session":"private-fixture","cwd":root,"focused":true,"status":"idle"},
            "editor":format!("{edge}\n{}\n{edge}\n{} (main)\nmodel (sub)\nOps > Ops", " ".repeat(32), root.display()),"permission_pending":false,"last_external_ms":0,"external_uncertain":false});
        let this = Self {
            _dir: tmp,
            root,
            dir,
            sample,
            child: None,
        };
        assert!(
            this.command("git")
                .args(["init", "-q", "-b", "main"])
                .status()
                .unwrap()
                .success()
        );
        this.enroll();
        this
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn enroll(&self) {
        write(&self.root.join("watch/follow.lock"), &json!(null));
        let scope = self.cli(&["heartbeat", "inspect"])["scope"].clone();
        let seal = write(
            &self.path("enrolled.json"),
            &json!({"mode":"recording","after":12,"scope":scope,"ops":{"pane":"ops","kind":"id","pin":pin(&self.sample["ops"])}}),
        );
        let roster = write(
            &self.path("assignment.json"),
            &json!({"track":"weaver","generation":1,"mode":"active","worker":null}),
        );
        write(
            &self.path("state.json"),
            &json!({"seal":seal,"roster":roster,"generation":1,"phase":"armed","attempts":[]}),
        );
    }

    pub fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .env("HOME", &self.root)
            .env("XDG_DATA_HOME", self.root.join("data"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("PATH", "/usr/bin:/bin")
            .current_dir(&self.root)
            .stdin(Stdio::null());
        cmd
    }

    pub fn cli(&self, args: &[&str]) -> Value {
        let result = self
            .command(env!("CARGO_BIN_EXE_weaver"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        if result.stdout.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&result.stdout).unwrap()
        }
    }

    pub fn timer(&self, event: &str) {
        let result = self
            .command(env!("CARGO_BIN_EXE_weaver"))
            .args([
                "record",
                "--track",
                "weaver",
                "--id",
                "self-host-585",
                "--owner",
                "Ops",
                "--event",
                event,
                "--next",
                "Check",
                "--attempts",
                "0",
                "--deadline",
                "2020-01-01T00:00:00Z",
            ])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    pub fn watch(&self) -> Command {
        let mut cmd = self.command(env!("CARGO_BIN_EXE_weaver"));
        cmd.args(["watch", "--recording"])
            .arg(self.root.join("watch"));
        cmd
    }

    pub fn feed(&mut self) {
        self.sample["at_ms"] = json!(now() - 5);
        write(&self.path("observation.json"), &self.sample);
    }

    pub fn start(&mut self) {
        self.stop();
        self.feed();
        let _ = fs::remove_file(self.path("health/state.json"));
        self.child = Some(self.watch().stderr(Stdio::null()).spawn().unwrap());
    }

    pub fn exited(&mut self) -> bool {
        self.child.as_mut().unwrap().try_wait().unwrap().is_some()
    }

    pub fn stop(&mut self) {
        if let Some(mut p) = self.child.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }

    pub fn expect(&mut self, status: &str, limit: u64) -> Value {
        let start = Instant::now();
        let path = self.path("health/state.json");
        loop {
            assert!(
                self.child.as_mut().unwrap().try_wait().unwrap().is_none(),
                "Watcher exited"
            );
            if path.exists() {
                let v = read(&path);
                if v["status"] == status {
                    return v;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(limit),
                "Expected {status}, got {}",
                read(&path)
            );
            thread::sleep(Duration::from_millis(150));
            self.feed();
        }
    }

    pub fn journal(&self) -> Value {
        read(&self.path("state.json"))
    }
}
