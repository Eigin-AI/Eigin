use super::*;
use crate::watch::{observe, storage::digest};
use std::{
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

fn mkdir(path: &Path) {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .unwrap();
}

pub fn save(path: &Path, v: Value) -> String {
    mkdir(path.parent().unwrap());
    let bytes = serde_json::to_vec(&v).unwrap();
    fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
    digest(&bytes)
}

pub fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

pub struct Fixture {
    _temp: Option<tempfile::TempDir>,
    pub repo: Repository,
    pub store: PathBuf,
    pub history: PathBuf,
    pub log: PathBuf,
    pub witness: PathBuf,
    pub rows: Vec<Value>,
    pub clock: Option<Time>,
    pub stale: Option<Time>,
    pub stale_editor: Option<Time>,
    pub delay_after_editor: Option<usize>,
    pub delayed: std::rc::Rc<Cell<bool>>,
    pub editor: String,
    pub probe: Cell<usize>,
    pub draft_at: Option<usize>,
    pub change: Option<Box<dyn Fn(usize)>>,
}

fn row(name: &str, root: &Path) -> Value {
    json!({"pane_id":name,"terminal_id":name,"agent":"pi","agent_status":"idle","agent_session":{"agent":"pi","kind":"id","value":name},"focused":true,"cwd":root,"permission_pending":false})
}

fn duty(id: &str, owner: &str) -> Value {
    json!({"id":id,"owner":owner,"next":"Review","state":{"waiting":{"event":"later","deadline":"2099-01-01T00:00:00Z"}},"attempts":{"remaining":1},"delivery":"no_attempt","progress":{"revision":13,"last":{"revision":12,"reason":"fixture"},"pending":null}})
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("repository");
        let repo = Repository::isolated(root.clone(), base.join("data"));
        mkdir(&repo.common);
        fs::write(repo.common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let track = root.join(".weaver/tracks/weaver");
        mkdir(&track);
        fs::write(
            track.join("README.md"),
            "---\narchived: false\nmilestones: []\n---\n",
        )
        .unwrap();
        let store = repo.dashboard_dir().unwrap();
        save(
            &store.join("bindings.json"),
            json!({"repository":repo.common,"track":"weaver","ops":{"pane":"ops","terminal":"ops","session":"ops"},"tasks":[{"task":"demo","pane":"dev","terminal":"dev","session":"dev"}]}),
        );
        save(
            &store.join("state.json"),
            json!({"version":2,"track":"weaver","duties":[duty("self-host-585","Ops"),duty("demo","Dev")]}),
        );
        let history = root.join(".pi/mr/live-OfAjf2");
        let witness = base.join("witness");
        let seal = enroll(&repo, &history);
        let mut roster = Roster::load(&repo).unwrap();
        roster.bind(&repo.load().unwrap().unwrap()).unwrap();
        let workers = roster.result_binding().unwrap();
        save(
            &witness.join("state.json"),
            json!({"enrollment":seal,"workers":workers,"attempts":[]}),
        );
        let mut f = Self::open(base);
        f._temp = Some(temp);
        f
    }

    pub fn retain(mut self) -> PathBuf {
        self._temp.take().unwrap().keep().canonicalize().unwrap()
    }

    pub fn open(base: PathBuf) -> Self {
        let root = base.join("repository");
        let repo = Repository::isolated(root.clone(), base.join("data"));
        let store = repo.dashboard_dir().unwrap();
        let history = root.join(".pi/mr/live-OfAjf2");
        let witness = base.join("witness");
        let line = "─".repeat(24);
        // Leave room for simulated cooldowns without publishing future timestamps.
        let mut clock = Time::now();
        clock.wall -= 600_000;
        Self {
            _temp: None,
            repo,
            store,
            history,
            witness,
            log: base.join("records"),
            rows: vec![row("ops", &root), row("dev", &root)],
            stale: None,
            stale_editor: None,
            delay_after_editor: None,
            delayed: Default::default(),
            clock: Some(clock),
            editor: format!(
                "{line}\n{}\n{line}\n{} (main)\n(sub)\nOps > Ops",
                " ".repeat(24),
                root.display()
            ),
            probe: Cell::new(0),
            draft_at: None,
            change: None,
        }
    }

    pub fn dir(&self) -> File {
        File::open(&self.witness).unwrap()
    }

    pub fn record(&self, s: &Signal) -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.log)?;
        writeln!(file, "{}", serde_json::to_string(s)?)?;
        file.sync_all()?;
        Ok(())
    }

    pub fn cycle(&self, t: &mut Transaction) -> Result<Outcome> {
        t.cycle(
            Rehearsal {
                repo: &self.repo,
                dir: &self.dir(),
                source: self,
            },
            |s| self.record(s),
        )
    }

    pub fn restart(&self) -> Result<Outcome> {
        self.cycle(&mut Transaction::default())
    }

    /// Display only validated digest prefixes and revisions from durable records.
    pub fn winners(&self) -> Result<String> {
        let mut labels = Vec::new();
        for line in fs::read_to_string(&self.log)?.lines() {
            let (lane, reference) = match serde_json::from_str::<Signal>(line)? {
                Signal::Idle => {
                    labels.push("Idle".to_owned());
                    continue;
                }
                Signal::Result(id) => ("Follow result", id),
                Signal::Check(id) => ("Follow Ops check", id),
                Signal::Goals(id) => ("Goals", id),
                Signal::Inbox(id) => ("Inbox", id),
            };
            let (hash, suffix) = match reference.split_once('@') {
                Some((hash, revision)) => (hash, format!("@{}", revision.parse::<u64>()?)),
                None => (reference.as_str(), String::new()),
            };
            ensure!(
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid recording reference"
            );
            labels.push(format!("{lane} {}{suffix}", &hash[..10]));
        }
        Ok(labels.join(" -> "))
    }

    pub fn count(&self) -> usize {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .count()
    }

    pub fn advance(&mut self, ms: u64) {
        self.clock = Some(self.now().later(ms));
    }
}

impl Source for Fixture {
    fn now(&self) -> Time {
        let t = self.clock.unwrap_or_else(Time::now);
        if self.delayed.get() { t.later(2) } else { t }
    }

    fn participants(&self) -> Result<(Time, Vec<Value>)> {
        if self.delay_after_editor == Some(self.probe.get()) {
            self.delayed.set(true);
        }
        Ok((self.stale.unwrap_or_else(|| self.now()), self.rows.clone()))
    }

    fn ops_editor(&self, pane: &str) -> Result<(Time, Vec<u8>)> {
        assert_eq!(pane, "ops");
        self.probe.set(self.probe.get() + 1);
        if let Some(change) = &self.change {
            change(self.probe.get());
        }
        if self.draft_at == Some(self.probe.get()) {
            return Ok((self.now(), b"typing".to_vec()));
        }
        Ok((
            self.stale_editor.unwrap_or_else(|| self.now()),
            self.editor.as_bytes().to_vec(),
        ))
    }
}

fn enroll(repo: &Repository, dir: &Path) -> String {
    save(&dir.join("follow.lock"), json!({}));
    let inbox = dir.join("inbox-603");
    let hb = dir.join("heartbeat-604");
    let ops = json!(["ops", "ops", repo.root]);
    let dev = json!(["dev", "dev", repo.root]);
    let pins = json!({"ops":ops,"dev":dev});
    save(&dir.join("pins"), pins.clone());
    let anchor = json!({"Revision":"12","identity":ops,"pane":"ops","artifact":"fixture"});
    let assignment = save(&dir.join("follow-assignment.json"), anchor.clone());
    let follow = json!({"anchor":anchor,"floor":13,"sent":0,"uncertain":false});
    save(&dir.join("follow-state.json"), follow.clone());
    save(
        &dir.join("draft-state.json"),
        json!({"sent":0,"failed":false,"uncertain":false,"unseen":false}),
    );
    let pin = |name: &str, id: Value| digest(json!([name, "id", id]).to_string().as_bytes());
    let c = json!({"root":repo.root,"binary":"/missing","after":12,"kind":"id","pin":pin("ops",ops),"sender":"/missing","sender_sha256":"0".repeat(64),"installed_sha256":"1".repeat(64),"approved_at":1});
    let approval = save(&inbox.join("approved.json"), c.clone());
    let (recipient, id, goals) = observe::identity(&pins, &c, &follow).unwrap();
    let scope = observe::inbox_scope(&c, repo, &recipient, &id).unwrap();
    let witness = save(
        &inbox.join("enrolled.json"),
        json!({"approval":approval,"anchor":assignment,"scope":scope}),
    );
    save(
        &inbox.join("inbox-603.json"),
        json!({"scope":scope,"sent":0,"seen":{}}),
    );
    save(
        &dir.join("goals-wake.json"),
        json!({"pin":goals,"sent":0,"requests":{}}),
    );
    let approved = json!({"binary":"/missing","sha256":"2".repeat(64),"inbox":witness});
    save(&hb.join("approved.json"), approved.clone());
    let seal = digest(json!([approved, repo.scope()]).to_string().as_bytes());
    save(&hb.join("enrolled.json"), json!({"seal":seal}));
    let roster = save(
        &hb.join("assignment.json"),
        json!({"generation":1,"track":"weaver","mode":"active","worker":{"job":"demo","pane":"dev","kind":"id","pin":pin("dev",dev)}}),
    );
    save(
        &hb.join("delivery.json"),
        json!({"generation":1,"roster":roster,"seal":seal,"phase":"armed","sent":0}),
    );
    seal
}

impl Fixture {
    pub fn edit(&self, change: impl FnOnce(&mut Value)) {
        let path = self.store.join("state.json");
        let mut state = read(&path);
        change(&mut state["duties"][0]);
        save(&path, state);
    }

    pub fn timer(&self) {
        let deadline = "2021-01-02T03:04:05Z";
        let event = "Weaver Ops: next check";
        self.edit(|d| {
            d["state"] = json!({"waiting":{"event":event,"deadline":deadline}});
            d["attempts"] = json!({"remaining":0});
        });
        let path = self.history.join("follow-state.json");
        let mut follow = read(&path);
        follow["rev"] = json!("13");
        follow["wait"] = json!({"Revision":"13","Event":event,"Next":"Review","Deadline":deadline});
        follow["sentReasons"] = json!([]);
        for k in ["worked", "idleSpent", "awaitActivity"] {
            follow[k] = json!(false);
        }
        save(&path, follow);
    }

    pub fn companion(&self, name: &str) -> PathBuf {
        self.store
            .with_file_name(format!("{}-{name}", self.repo.scope()))
            .join("state.json")
    }

    pub fn goals(&self) {
        let source = json!({"goal":"Focus","success":"Clarity","next":"Review","why":"Risk","then":"Revise","later":"Verify","learned":"Feedback"});
        let current = json!({"request":"w1","version":1,"status":"queued","feedback":"private-feedback","base_version":0,"base":{"goal":"Focus","next":"Review"},"proposal":null,"source":source});
        save(
            &self.companion("discussion-weaver"),
            json!({"schema":1,"origin":self.repo.root,"thread":{"current":current,"history":[]}}),
        );
    }

    pub fn question(&self) -> crate::reply::Question {
        self.edit(|d| d["state"]["waiting"]["event"] = json!("Daniel decision: private question"));
        let state = self.repo.load().unwrap().unwrap();
        crate::reply::Question::from_duty("weaver", &state.duties[0]).unwrap()
    }

    pub fn answer(&self) -> String {
        let q = self.question();
        crate::reply::Book::submit(&self.repo, &q, "private answer").unwrap();
        crate::reply::Book::load(&self.repo)
            .unwrap()
            .answer_id(&q)
            .unwrap()
            .to_owned()
    }
}
