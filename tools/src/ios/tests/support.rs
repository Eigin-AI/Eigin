use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::super::registry::Registry;

pub struct Fixture {
    pub temp: tempfile::TempDir,
    pub root: PathBuf,
    pub state: PathBuf,
    pub records: PathBuf,
    pub simctl: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("worktree");
        let state = base.join("devices");
        let records = base.join("registry");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("personal"), "iPhone 17 Pro").unwrap();
        let simctl = base.join("xcrun");
        let script = format!("#!/bin/sh\nstate='{}'\n", state.display())
            + r#"
shift
case "$1 $2" in
  'list runtimes') printf '%s' '{"runtimes":[{"identifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-2","version":"26.2","isAvailable":true}]}' ;;
  'list devices')
    printf '{"devices":{"runtime":['
    comma=''
    for file in "$state"/*; do
      [ -f "$file" ] || continue
      printf '%s{"udid":"%s","name":"%s"}' "$comma" "${file##*/}" "$(cat "$file")"
      comma=','
    done
    printf ']}}' ;;
  create*)
    touch "$state/../creation-started"
    while [ -f "$state/../block-creation" ] && [ ! -f "$state/../release-creation" ]; do sleep 0.02; done
    id="device-$$"
    printf '%s' "$2" > "$state/$id"
    if [ -f "$state/../fail-save" ]; then mkdir "$(cat "$state/../fail-save")"; fi
    printf '%s' "$id" ;;
  delete*)
    if [ -f "$state/../fail-delete" ]; then exit 1; fi
    rm "$state/$2" ;;
  *) exit 2 ;;
esac
"#;
        fs::write(&simctl, script).unwrap();
        fs::set_permissions(&simctl, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            temp,
            root,
            state,
            records,
            simctl,
        }
    }

    pub fn registry(&self) -> Registry {
        self.at(&self.root)
    }

    pub fn at(&self, root: &Path) -> Registry {
        Registry::new(root, &self.records, self.simctl.clone()).unwrap()
    }

    pub fn marker(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    pub fn child(&self, mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--ignored",
                "--exact",
                "ios::tests::processes::child_process",
                "--nocapture",
            ])
            .env("IOS_TEST_HELPER", mode)
            .env("IOS_TEST_ROOT", &self.root)
            .env("IOS_TEST_RECORDS", &self.records)
            .env("IOS_TEST_SIMCTL", &self.simctl)
            .env("IOS_TEST_MARKER", self.marker("command-started"))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

pub fn wait_for(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for subprocess"
        );
        sleep(Duration::from_millis(20));
    }
}
