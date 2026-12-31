//! Real Git reads disposable loose refs. No network, commits or persistent Git configuration.
use super::evidence;
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn command(root: &Path, binary: &str) -> Command {
    let mut cmd = Command::new(binary);
    cmd.current_dir(root)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    cmd
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = command(root, "git")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn inspect(alias: &str) -> String {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let template = root.join("template");
    fs::create_dir(&template).unwrap();
    fs::write(
        template.join("config"),
        "[remote \"origin\"]\nurl = https://code.eigin.ai/dev/eigin.git\n",
    )
    .unwrap();
    git(
        root,
        &[
            "init",
            "-q",
            "--template=template",
            "--initial-branch=feature/example",
        ],
    );
    // Only ref identity matters. An empty object supplies a resolvable ID without a commit.
    let sha = git(root, &["hash-object", "-w", "--stdin"]);
    let refs = root.join(".git/refs");
    fs::create_dir_all(refs.join("heads/feature")).unwrap();
    fs::write(refs.join("heads/feature/example"), format!("{sha}\n")).unwrap();
    let cache = refs.join("remotes/origin");
    fs::create_dir_all(cache.join("feature")).unwrap();
    for branch in ["feature/example", "main"] {
        let value = if branch == alias {
            "ref: refs/heads/feature/example"
        } else {
            &sha
        };
        fs::write(cache.join(branch), format!("{value}\n")).unwrap();
        let name = format!("refs/remotes/origin/{branch}");
        assert_eq!(
            git(root, &["show-ref", "--verify", "--hash", "--", &name]),
            sha
        );
    }
    let mut mr = evidence();
    mr["sha"] = json!(sha);
    mr["diff_refs"]["head_sha"] = json!(sha);
    let mut child = command(root, env!("CARGO_BIN_EXE_weaver"))
        .args(["explain", "--mr", "446", "--target-tip", &sha])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(mr.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(
        report.contains("Branch and HEAD agree with supplied source"),
        "{report}"
    );
    assert!(report.contains("REFUSE: independent authority unavailable"));
    report
}

fn rejects_alias(branch: &str) {
    let report = inspect(branch);
    assert!(
        report.contains(&format!("Cached origin/{branch}: unknown · symbolic ref")),
        "{report}"
    );
    assert!(report.contains("Cached refs: incomplete or conflicting evidence"));
    assert_eq!(report.matches(" · match").count(), 1);
}

#[test]
fn cached_source_alias_is_not_source_evidence() {
    rejects_alias("feature/example");
}

#[test]
fn cached_target_alias_is_not_target_evidence() {
    rejects_alias("main");
}

#[test]
fn symbolic_head_and_direct_cached_refs_are_normal() {
    let report = inspect("");
    assert_eq!(report.matches(" · match").count(), 2);
    assert!(!report.contains("incomplete"));
}
