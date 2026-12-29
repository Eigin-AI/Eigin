//! Check that old and new adapters can advance the same queued request.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::Path,
    process::{Command, Stdio},
};

fn command(root: &Path, program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(root)
        .env_clear()
        .env("HOME", root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", "/usr/bin:/bin");
    cmd
}

// The adapter can only consume requests. Start from a version-one viewer snapshot.
fn queue(root: &Path) {
    assert!(
        command(root, "git")
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    let track = root.join(".weaver/tracks/weaver");
    fs::create_dir_all(&track).unwrap();
    fs::write(
        track.join("README.md"),
        "---\narchived: false\nmilestones: []\n---\n\
        **Goal:** Focus\n**Success:** Clarity\n**Next:** Review\n**Why:** Risk\n\
        **Then:** Revise\n**Later:** Verify\n",
    )
    .unwrap();
    fs::write(
        track.join("findings.md"),
        "**Track finding:** Prioritize feedback",
    )
    .unwrap();
    let data = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        "data"
    };
    let key = Sha256::digest(root.join(".git").as_os_str().as_bytes());
    let dir = root
        .join(data)
        .join(format!("Eigin/Weaver/{key:x}-discussion-weaver"));
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join("state.json"))
        .unwrap();
    let current = json!({
        "request":"w1", "version":1, "status":"queued", "feedback":"Clarify the review",
        "base_version":0, "base":{"goal":"Focus", "next":"Review"}, "proposal":null,
        "source":{"goal":"Focus", "success":"Clarity", "next":"Review", "why":"Risk",
                  "then":"Revise", "later":"Verify", "learned":"Prioritize feedback"}
    });
    serde_json::to_writer(
        file,
        &json!({"schema":1, "origin":root,
        "thread":{"current":current,"history":[]}}),
    )
    .unwrap();
}

fn run(cmd: &mut Command, input: Option<&Value>) -> Value {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(value) = input {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(value.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn exchange(root: &Path, first: &str, second: &str) {
    let cli = |verb: &str| {
        let mut cmd = command(root, env!("CARGO_BIN_EXE_weaver"));
        cmd.arg(verb);
        cmd
    };
    let pending = run(cli(first).arg("pending"), None);
    assert_eq!(pending["pending"]["request"], "w1");
    assert_eq!(run(cli(second).arg("pending"), None), pending);
    let ack = run(
        cli(first).args(["ack", "--request", "w1", "--status", "received"]),
        None,
    );
    assert_eq!(ack, json!({"request":"w1", "status":"received"}));
    assert_eq!(
        run(cli(second).arg("pending"), None),
        json!({"pending":null})
    );
    let proposal = json!({"goal":"Focus", "next":"Review one item", "reason":"Limit scope"});
    let reply = run(
        cli(second).args(["propose", "--request", "w1"]),
        Some(&proposal),
    );
    assert_eq!(reply, json!({"request":"w1", "status":"proposed"}));
    let read = run(cli(first).args(["read", "--request", "w1"]), None);
    assert_eq!(read["current"]["proposal"], proposal);
    let stale = cli(second)
        .args(["ack", "--request", "old", "--status", "received"])
        .output()
        .unwrap();
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Stale or unknown request"));
    assert_eq!(run(cli(second).arg("read"), None), read);
}

#[test]
fn both_spellings_share_one_exchange() {
    for (first, second) in [("discuss", "discussion"), ("discussion", "discuss")] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        queue(&root);
        exchange(&root, first, second);
    }
}

#[test]
fn help_leads_with_the_verb_and_keeps_adapter_details_on_demand() {
    let home = tempfile::tempdir().unwrap();
    let help = |args: &[&str]| {
        let output = command(home.path(), env!("CARGO_BIN_EXE_weaver"))
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(
        help(&["--help"])
            .lines()
            .any(|line| line.trim_start().starts_with("discuss "))
    );
    let long = help(&["discuss", "--help"]);
    assert_eq!(long, help(&["discussion", "--help"]));
    assert!(long.contains("Deduplicate"));
    assert!(!help(&["discuss", "-h"]).contains("Deduplicate"));
}
