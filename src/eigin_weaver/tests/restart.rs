use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

const TRACK: &str = ".weaver/tracks/weaver";
const WAIT: &[&str] = &[
    "--event",
    "Draft ready",
    "--deadline",
    "2020-01-02T03:04:05Z",
];

struct Repo {
    root: TempDir,
    first: PathBuf,
    second: PathBuf,
}

fn command(program: &str, cwd: &Path, home: &Path) -> Command {
    let mut cmd = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            cmd.env_remove(name);
        }
    }
    cmd.current_dir(cwd)
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1");
    cmd
}

fn success(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

impl Repo {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let repo = Self {
            first: root.path().join("a"),
            second: root.path().join("b"),
            root,
        };
        let main = repo.root.path().join("main");
        fs::create_dir_all(main.join(TRACK)).unwrap();
        fs::write(
            main.join(TRACK).join("README.md"),
            include_str!("../../../.weaver/tracks/weaver/README.md"),
        )
        .unwrap();
        repo.git(&["init", "-q", "main"]);
        repo.git(&["-C", "main", "add", "."]);
        repo.git(&[
            "-C",
            "main",
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qm",
            "track",
        ]);
        for path in ["../a", "../b"] {
            repo.git(&["-C", "main", "worktree", "add", "--detach", path]);
        }
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        success(
            command("git", self.root.path(), self.root.path())
                .args(args)
                .output()
                .unwrap(),
        )
    }

    fn cli(&self, path: &Path) -> Command {
        command(env!("CARGO_BIN_EXE_weaver"), path, self.root.path())
    }

    fn record(&self, id: &str) -> Command {
        let mut cmd = self.cli(&self.first);
        cmd.args([
            "record",
            "--track",
            "weaver",
            "--id",
            id,
            "--owner",
            "Ops",
            "--next",
            "Review the draft",
        ])
        .args(WAIT);
        cmd
    }

    fn restart(&self, args: &[&str]) -> String {
        success(self.record("review").args(args).output().unwrap());
        assert_eq!(self.git(&["-C", "a", "status", "--porcelain"]), "");
        self.git(&["-C", "main", "worktree", "remove", "../a"]);
        let cache = self.root.path().join(".cache/eigin/local-ci");
        fs::create_dir_all(&cache).unwrap();
        fs::remove_dir_all(cache).unwrap();
        success(self.cli(&self.second).arg("status").output().unwrap())
    }
}

#[test]
fn recovers_overdue_wait_across_linked_worktrees() {
    let report = Repo::new().restart(&["--attempts", "2"]);
    for field in [
        "Track: weaver",
        "Duty: review",
        "Owner: Ops",
        "Next: Review the draft",
        "Event: Draft ready",
        "Deadline: 2020-01-02T03:04:05Z",
        "State: overdue",
        "Attempts: 2",
    ] {
        assert!(
            report.lines().any(|line| line == field),
            "missing {field}: {report}"
        );
    }
}

impl Repo {
    fn snapshot(&self) -> PathBuf {
        let base = if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            "data"
        };
        let dir = self.root.path().join(base).join("Eigin/Weaver");
        fs::read_dir(dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("state.json")
    }

    fn status(&self) -> Output {
        self.cli(&self.second).arg("status").output().unwrap()
    }
}

#[test]
fn a_hold_survives_its_deadline() {
    let report = Repo::new().restart(&["--hold", "Await Daniel", "--attempts", "2"]);
    assert!(report.contains("State: held\nHold: Await Daniel"));
    assert!(report.contains("Event: Draft ready"));
    assert!(!report.contains("overdue"));
}

#[test]
fn restart_preserves_distinct_blockers() {
    for (args, reason) in [
        (&[][..], "unknown budget"),
        (&["--attempts", "0"], "budget exhausted"),
        (
            &["--attempts", "2", "--unknown-delivery"],
            "unknown delivery",
        ),
    ] {
        let report = Repo::new().restart(args);
        assert!(report.contains("State: overdue"));
        assert!(report.contains(&format!("Blocked: {reason}")), "{report}");
    }
}

#[test]
fn competing_writers_preserve_independent_duties_and_private_modes() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new();
    let mut a = repo.record("a").args(["--hold", "Review"]).spawn().unwrap();
    let mut b = repo
        .record("b")
        .current_dir(&repo.second)
        .args(["--attempts", "1"])
        .spawn()
        .unwrap();
    // Reap both writers before a failed assertion can remove their shared directory.
    let first = a.wait().unwrap();
    let second = b.wait().unwrap();
    assert!(
        first.success() && second.success(),
        "a: {first}, b: {second}"
    );
    let path = repo.snapshot();
    let dir = path.parent().unwrap();
    for (file, mode) in [
        (dir.to_owned(), 0o700),
        (path.clone(), 0o600),
        (dir.join("state.lock"), 0o600),
    ] {
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, mode);
    }
    let before = fs::read(&path).unwrap();
    let report = success(repo.status());
    assert!(report.contains("State: held"));
    assert!(report.contains("State: overdue"));
    assert_eq!(report.matches("Duty: ").count(), 2);
    assert!(!repo.record("a").output().unwrap().status.success());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn missing_or_damaged_state_never_selects_or_repairs_itself() {
    let repo = Repo::new();
    assert!(success(repo.status()).contains("No known selection"));
    success(repo.record("a").output().unwrap());
    let path = repo.snapshot();
    let mut snapshot: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut malformed = snapshot.clone();
    malformed["duties"][0]["state"]["waiting"]["deadline"] = "2020-01-02 03:04:05 UTC".into();
    snapshot["version"] = 99.into();
    let future = snapshot.to_string();
    snapshot["version"] = 1.into();
    snapshot["duties"][0]
        .as_object_mut()
        .unwrap()
        .remove("attempts");
    for invalid in [
        malformed.to_string(),
        future,
        snapshot.to_string(),
        "{".to_owned(),
    ] {
        fs::write(&path, &invalid).unwrap();
        assert!(!repo.status().status.success());
        assert!(!repo.record("b").output().unwrap().status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}

#[test]
fn separate_clone_has_no_selection_and_track_changes_do_not_erase_duties() {
    let repo = Repo::new();
    success(repo.record("review").output().unwrap());
    repo.git(&["clone", "main", "clone"]);
    let clone = repo
        .cli(&repo.root.path().join("clone"))
        .arg("status")
        .output()
        .unwrap();
    assert!(success(clone).contains("No known selection"));
    let overview = repo.second.join(TRACK).join("README.md");
    for header in [
        Some("---\narchived: true\nmilestones: []\n---"),
        Some("bad"),
        None,
    ] {
        match header {
            Some(s) => fs::write(&overview, s).unwrap(),
            None => fs::remove_file(&overview).unwrap(),
        }
        let out = repo.status();
        assert!(String::from_utf8_lossy(&out.stderr).contains("Warning:"));
        assert!(success(out).contains("Duty: review"));
        assert!(
            !repo
                .record("another")
                .current_dir(&repo.second)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}

#[test]
fn rejects_unsafe_existing_paths_without_repair_or_disclosure() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let repo = Repo::new();
    success(repo.record("original").output().unwrap());
    let snapshot = repo.snapshot();
    let dir = snapshot.parent().unwrap();
    let original = fs::read(&snapshot).unwrap();
    fs::write(dir.join("state.lock"), b"untouched").unwrap();
    for (path, mode, read) in [
        (snapshot.clone(), 0o644, true),
        (dir.join("state.lock"), 0o644, false),
        (dir.to_owned(), 0o755, true),
    ] {
        let check = || {
            let mut outputs = vec![repo.record("second").output().unwrap()];
            if read {
                outputs.push(repo.status());
            }
            for out in outputs {
                assert!(!out.status.success(), "unexpected success for {path:?}");
                assert!(!String::from_utf8_lossy(&out.stdout).contains("Review the draft"));
                assert!(
                    String::from_utf8_lossy(&out.stderr).contains("private"),
                    "{out:?}"
                );
            }
            assert_eq!(fs::read(&snapshot).unwrap(), original);
            assert_eq!(fs::read(dir.join("state.lock")).unwrap(), b"untouched");
        };
        let permissions = path.metadata().unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        check();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, mode);
        fs::set_permissions(&path, permissions).unwrap();
        let target = repo.root.path().join("moved");
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();
        check();
        assert_eq!(fs::read_link(&path).unwrap(), target);
        fs::remove_file(&path).unwrap();
        fs::rename(target, &path).unwrap();
    }
}

#[test]
fn invalid_deadline_cannot_initialize_state() {
    let repo = Repo::new();
    let out = repo
        .cli(&repo.first)
        .args([
            "record",
            "--track",
            "weaver",
            "--id",
            "review",
            "--owner",
            "Ops",
            "--next",
            "Review",
            "--event",
            "Ready",
            "--deadline",
            "2020-01-02 03:04:05 UTC",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--deadline"));
    assert!(success(repo.status()).contains("No known selection"));
}

#[test]
fn unsafe_track_overviews_cannot_hide_or_change_duties() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new();
    success(repo.record("original").output().unwrap());
    let check = || {
        let out = repo.status();
        assert!(String::from_utf8_lossy(&out.stderr).contains("Warning:"));
        assert!(success(out).contains("Duty: original"));
        assert!(
            !repo
                .record("second")
                .current_dir(&repo.second)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    let track = repo.second.join(TRACK);
    let file = track.join("README.md");
    fs::remove_file(&file).unwrap();
    symlink(repo.first.join(TRACK).join("README.md"), &file).unwrap();
    check();
    fs::remove_file(&file).unwrap();
    fs::write(
        &file,
        format!(
            "---\narchived: false\nmilestones: []\n---\n{}",
            "x".repeat(256 * 1024)
        ),
    )
    .unwrap();
    check();
    fs::remove_file(file).unwrap();
    fs::remove_dir(&track).unwrap();
    symlink(repo.first.join(TRACK), track).unwrap();
    check();
}

#[path = "restart/checkins.rs"]
mod checkins;
