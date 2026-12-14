//! Exercise Just publishing and capture with fake tools and no credentials.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
};
use tempfile::TempDir;

const FAKE: &str = r#"#!/bin/sh
set -eu
case "${0##*/}" in
  bundle)
    [ . -ef "$IOS_DIR" ]
    printf 'bundle' >> "$TRACE"
    printf '\t%s' "$@" >> "$TRACE"
    printf '\n' >> "$TRACE"
    exit 0 ;;
  cargo)
    [ "$1" = run ]
    while [ "$1" != -- ]; do shift; done
    shift ;;
  *) echo "unexpected: $0 $*" >> "$TRACE"; exit 1 ;;
esac
if [ "$1" = exec ]; then
    echo exec >> "$TRACE"
    [ "${DEVELOPMENT_TEAM:-}" = test-team ]
    while [ "$1" != -- ]; do shift; done
    shift
    exec "$@"
fi
printf '%s\n' "$*" >> "$TRACE"
case "$*" in
  'version check') [ "$FAIL_CHECK" = no ] ;;
  'config export ios') echo "export DEVELOPMENT_TEAM=$TEAM" ;;
  'config export tf-vars --env production')
    echo 'export WEBSITE_TEST_CONFIG=production' ;;
  'website release') [ "${WEBSITE_TEST_CONFIG:-}" = production ] ;;
esac
"#;

fn invoke(args: &[&str], fail_check: bool) -> (Output, String) {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::write(root.join("justfile"), include_str!("../../justfile")).unwrap();
    let ios = root.join("src/eigin_ios");
    fs::create_dir_all(&ios).unwrap();
    for name in ["cargo", "bundle", "fastlane", "terraform", "aws", "npm"] {
        let path = root.join(name);
        fs::write(&path, FAKE).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let trace = root.join("trace");
    let team = if args[0] == "release" {
        "test-team"
    } else {
        ""
    };
    let output = Command::new("just")
        .current_dir(root)
        .args(args)
        .env_clear()
        .env("HOME", root)
        .env(
            "PATH",
            format!("{}:{}", root.display(), std::env::var("PATH").unwrap()),
        )
        .env("TRACE", &trace)
        .env("IOS_DIR", ios)
        .env("TEAM", team)
        .env("FAIL_CHECK", if fail_check { "yes" } else { "no" })
        .output()
        .expect("just must be installed for dispatch tests");
    (output, fs::read_to_string(trace).unwrap_or_default())
}

fn successful(args: &[&str]) -> String {
    let (output, trace) = invoke(args, false);
    assert!(output.status.success(), "{args:?}: {output:?}\n{trace}");
    trace
}

#[test]
fn website_release_uses_only_production_config_and_publishing() {
    let trace = successful(&["release", "website", "--env", "production"]);
    assert_eq!(
        trace,
        "config export tf-vars --env production\nwebsite release\n"
    );
}

#[test]
fn invalid_release_requests_start_no_work() {
    for args in [
        vec!["release"],
        vec!["release", "website"],
        vec!["release", "website", "production"],
        vec!["release", "website", "--env", "staging"],
        vec!["release", "website", "metadata", "--env", "production"],
        vec!["release", "contributor", "--env", "production"],
        vec!["release", "ios", "--env", "staging"],
        vec!["release", "ios", "testflight"],
        vec!["release", "ios", "production", "metadata"],
        vec!["release", "ios", "beta", "--env", "staging"],
        vec!["release", "ios", "sync-screenshots", "--env", "production"],
        vec!["release", "ios", "iap", "--env", "preview"],
        vec!["release", "ios", "iap", "--env", "production", "extra"],
    ] {
        let (output, trace) = invoke(&args, false);
        assert!(!output.status.success(), "{args:?}");
        assert!(trace.is_empty(), "{args:?}: {trace}");
    }
}

// Generation may load the simulator build settings before invoking the generator.
fn from_generation(trace: &str) -> &str {
    trace
        .strip_prefix("check-prerequisites ios\nconfig export ios\n")
        .unwrap()
}

#[test]
fn ios_releases_verify_versions_then_run_only_the_requested_lane() {
    for (track, env, lane) in [
        ("testflight", "staging", "beta"),
        ("metadata", "production", "sync_metadata"),
        ("iap", "staging", "sync_iap"),
        ("screenshots", "production", "sync_screenshots"),
    ] {
        let trace = successful(&["release", "ios", track, "--env", env]);
        assert_eq!(
            from_generation(&trace),
            format!(
                "generate ios\nversion check\nconfig export ios\nexec\n\
                 bundle\texec\tfastlane\tios\t{lane}\tenv:{env}\n"
            )
        );
    }
}

#[test]
fn ios_release_stops_on_version_drift() {
    let (output, trace) = invoke(&["release", "ios", "testflight", "--env", "staging"], true);
    assert!(!output.status.success());
    assert_eq!(from_generation(&trace), "generate ios\nversion check\n");
}

#[test]
fn screenshot_capture_runs_only_the_local_staging_lane() {
    let trace = successful(&["generate", "ios", "screenshots"]);
    assert_eq!(
        from_generation(&trace),
        "generate ios\nbundle\texec\tfastlane\tios\tscreenshots\tenv:staging\n"
    );
}
