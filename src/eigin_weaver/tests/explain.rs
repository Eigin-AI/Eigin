//! Real CLI, disposable home, and a Git boundary that recognizes only local read probes.
#[path = "explain/aliases.rs"]
mod aliases;

use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Output, Stdio},
};

const HEAD: &str = "1111111111111111111111111111111111111111";
const TARGET: &str = "2222222222222222222222222222222222222222";
const GIT: &str = r#"#!/bin/sh
case "$*" in
  'rev-parse --path-format=absolute --git-common-dir') echo "$PWD/.git"; exit 0;;
  'rev-parse --path-format=absolute --show-toplevel') echo "$PWD"; exit 0;;
esac
[ "$1 $2 $3 $4" = '--no-optional-locks --no-lazy-fetch -c core.fsmonitor=false' ] || exit 77
shift 4
case "$*" in
  'remote get-url --all origin') echo https://code.eigin.ai/dev/eigin.git;;
  'remote get-url --push --all origin') echo "${PUSH:-https://code.eigin.ai/dev/eigin.git}";;
  'symbolic-ref -q HEAD') echo "refs/heads/${BRANCH:-feature/example}";;
  'show-ref --verify --hash -- HEAD') echo "${LOCAL:-$SOURCE}";;
  'for-each-ref --format=%(refname)%00%(symref)%00%(objectname) -- refs/remotes/origin/'*)
    case "$4" in
      refs/remotes/origin/absent) exit 0;;
      refs/remotes/origin/shadow) printf '%s/child\000\000%s\n' "$4" "$TARGET";;
      refs/remotes/origin/feature/example) printf '%s\000\000%s\n' "$4" "$SOURCE";;
      refs/remotes/origin/main) printf '%s\000\000%s\n' "$4" "$TARGET";;
      *) exit 77;;
    esac;;
  'status --porcelain=v1 -z --no-renames --untracked-files=normal --ignore-submodules=none')
    if [ -n "$FILTER" ]; then echo filter > "$PWD/filter-fired"; fi
    exit 77;;
  *) exit 77;;
esac
"#;

fn evidence() -> Value {
    json!({"iid":446,"web_url":"https://code.eigin.ai/dev/eigin/-/merge_requests/446",
        "project_id":2,"source_project_id":2,"target_project_id":2,"state":"opened",
        "source_branch":"feature/example","target_branch":"main","sha":HEAD,
        "diff_refs":{"head_sha":HEAD,"base_sha":TARGET,"start_sha":TARGET},
        "author":{"name":"Daniel"},"labels":["owner"],"approved":true,"description":"untrusted text"})
}

fn run(bytes: &[u8], args: &[&str], env: &[(&str, &str)]) -> Output {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    fs::create_dir(root.join(".git")).unwrap();
    let git = root.join("git");
    fs::write(&git, GIT).unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_weaver"))
        .current_dir(root)
        .env_clear()
        .env("HOME", root)
        .env("PATH", root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("SOURCE", HEAD)
        .env("TARGET", TARGET)
        .env("PI_SESSION_ID", "claimed-owner")
        .envs(env.iter().copied())
        .args(["explain", "--mr", "446"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        !root.join("filter-fired").exists(),
        "worktree filter invoked"
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    assert_eq!(fs::read_dir(root.join(".git")).unwrap().count(), 0);
    output
}

fn inspect(mr: Value, args: &[&str], env: &[(&str, &str)]) -> String {
    let out = run(&serde_json::to_vec(&mr).unwrap(), args, env);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("REFUSE: independent authority unavailable; Git execution denied"));
    assert!(!text.contains("ALLOW"));
    assert!(!text.contains("untrusted text"));
    text
}

#[test]
fn matching_checkout_and_claimed_owner_still_cannot_grant_access() {
    let report = inspect(evidence(), &["--target-tip", TARGET], &[]);
    println!("{report}");
    for line in [
        "MR open · diff head agrees with supplied SHA",
        "Branch and HEAD agree with supplied source",
        "Origin fetch and push: match",
        "Only Daniel can confirm",
    ] {
        assert!(report.contains(line));
    }
    assert!(report.contains(&format!("Cached origin/main: {TARGET} · match")));
    assert!(report.contains(&format!("Cached origin/feature/example: {HEAD} · match")));
}

#[test]
fn missing_or_stale_refs_never_become_live_evidence() {
    let report = inspect(evidence(), &[], &[]);
    assert!(report.contains("no supplied tip to compare"));
    let mut mr = evidence();
    mr["target_branch"] = json!("absent");
    assert!(inspect(mr, &[], &[]).contains("unknown · missing"));
    let report = inspect(evidence(), &["--target-tip", HEAD], &[("LOCAL", TARGET)]);
    assert!(report.contains(&format!("Cached origin/main: {TARGET} · drift")));
    assert!(report.contains("local HEAD drift"));
    let mut mr = evidence();
    mr["sha"] = json!(TARGET);
    let report = inspect(mr, &[], &[]);
    assert!(report.contains("MR head drift"));
    assert!(report.contains(&format!("Cached origin/feature/example: {HEAD} · drift")));
}

#[test]
fn checkout_and_project_refusals_do_not_expose_credentials_or_file_names() {
    for (name, value, reason) in [
        ("BRANCH", "main", "wrong checked-out branch"),
        ("PUSH", "https://secret@elsewhere.invalid", "wrong origin"),
    ] {
        let text = inspect(evidence(), &[], &[(name, value)]);
        assert!(text.contains(reason));
        assert!(!text.contains("secret"));
    }
    for (field, value, reason) in [
        ("source_project_id", json!(3), "wrong MR project"),
        (
            "web_url",
            json!("https://elsewhere.invalid"),
            "wrong MR project",
        ),
        ("state", json!("closed"), "MR is not open"),
    ] {
        let mut mr = evidence();
        mr[field] = value;
        assert!(inspect(mr, &[], &[]).contains(reason));
    }
}

fn invalid(bytes: &[u8], reason: &str) {
    let out = run(bytes, &[], &[]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        error.contains("Git execution denied") && error.contains(reason),
        "{error}"
    );
}

#[test]
fn rejects_oversized_unsafe_or_unrelated_input() {
    invalid(&vec![b' '; 256 * 1024 + 1], "exceeds");
    invalid(b"{}", "expected one GitLab MR");
    for (field, value, reason) in [
        ("iid", json!(447), "wrong MR number"),
        ("sha", json!("123"), "full commit ID required"),
        (
            "source_branch",
            json!("feature/foo\nALLOW"),
            "unsupported branch",
        ),
        ("target_branch", json!("main~1"), "unsupported branch"),
    ] {
        let mut mr = evidence();
        mr[field] = value;
        invalid(&serde_json::to_vec(&mr).unwrap(), reason);
    }
}

#[test]
fn inspection_never_triggers_a_worktree_filter() {
    let report = inspect(evidence(), &[], &[("FILTER", "canary")]);
    assert!(report.contains("Worktree and index cleanliness: unchecked"));
}

#[test]
fn similarly_named_local_ref_cannot_supply_a_missing_cached_tip() {
    for key in ["source_branch", "target_branch"] {
        let mut mr = evidence();
        mr[key] = json!("shadow");
        let report = inspect(mr, &["--target-tip", TARGET], &[]);
        assert!(
            report.contains("Cached origin/shadow: unknown · missing"),
            "{report}"
        );
    }
}

#[test]
fn missing_diff_head_is_not_an_independent_match() {
    let mut mr = evidence();
    mr.as_object_mut().unwrap().remove("diff_refs");
    for value in [
        None,
        Some(Value::Null),
        Some(json!({})),
        Some(json!({"head_sha":null})),
    ] {
        if let Some(value) = value {
            mr["diff_refs"] = value;
        }
        let report = inspect(mr.clone(), &["--target-tip", TARGET], &[]);
        assert!(report.contains("missing diff_refs.head_sha"), "{report}");
        assert!(!report.contains("diff head agrees"));
    }
}

#[test]
fn incomplete_or_conflicting_refs_preclude_positive_summaries() {
    let mut missing = evidence();
    missing["target_branch"] = json!("absent");
    for report in [
        inspect(evidence(), &["--target-tip", HEAD], &[]),
        inspect(missing, &["--target-tip", TARGET], &[]),
        inspect(evidence(), &[], &[]),
    ] {
        assert!(
            report.contains("Cached refs: incomplete or conflicting evidence"),
            "{report}"
        );
        assert!(!report.contains("checks: match"), "{report}");
    }
}
