use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::super::{process, registry::Registry};
use super::support::{Fixture, wait_for};

const KEY: &str = "test-00000000-0000-4000-8000-000000000001";

#[test]
#[ignore = "subprocess helper for local lifecycle tests"]
fn child_process() {
    let Ok(mode) = std::env::var("IOS_TEST_HELPER") else {
        return;
    };
    let root = PathBuf::from(std::env::var_os("IOS_TEST_ROOT").unwrap());
    let records = PathBuf::from(std::env::var_os("IOS_TEST_RECORDS").unwrap());
    let simctl = PathBuf::from(std::env::var_os("IOS_TEST_SIMCTL").unwrap());
    let marker = PathBuf::from(std::env::var_os("IOS_TEST_MARKER").unwrap());
    let signals = process::Signals::install().unwrap();
    let registry = Registry::new(&root, &records, simctl).unwrap();
    let lease = registry.lock(KEY).unwrap();
    registry.prepare_test(KEY, None).unwrap();
    let mut record = registry.ensure(KEY, &lease).unwrap();
    if mode == "creation" {
        return;
    }
    let mut command = Command::new(if mode == "spawn-failure" {
        "missing-ios-test-command"
    } else {
        "sh"
    });
    command.args([
        "-c",
        &format!(
            "touch '{}'; {}",
            marker.display(),
            match mode.as_str() {
                "failure" => "exit 65",
                "success" => "exit 0",
                _ => "sleep 60",
            }
        ),
    ]);
    if mode == "save-failure" {
        fs::create_dir(records.join(format!("{KEY}.tmp"))).unwrap();
    }
    let result = process::run(&mut command, &lease, &registry, KEY, &mut record, &signals);
    if mode.ends_with("-failure") {
        assert!(result.is_err());
        assert!(!record.active());
    }
    registry.delete(KEY, &record, &lease).unwrap();
    std::process::exit(if mode.ends_with("-failure") {
        0
    } else {
        result.unwrap()
    });
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn test_failure_and_cancellation_preserve_exit_status_and_clean_devices() {
    for (mode, signal, code) in [
        ("success", None, 0),
        ("failure", None, 65),
        ("spawn-failure", None, 0),
        ("cancel", Some(libc::SIGTERM), 143),
        ("cancel", Some(libc::SIGINT), 130),
        ("save-failure", None, 0),
    ] {
        let fixture = Fixture::new();
        let mut child = fixture.child(mode).spawn().unwrap();
        if let Some(signal) = signal {
            wait_for(|| fixture.marker("command-started").exists());
            unsafe {
                libc::kill(child.id() as i32, signal);
            }
        }
        assert_eq!(child.wait().unwrap().code(), Some(code));
        assert_eq!(fs::read_dir(&fixture.state).unwrap().count(), 1);
        assert!(fixture.registry().read(KEY).unwrap().is_none());
    }
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn creation_lease_survives_manager_death() {
    let fixture = Fixture::new();
    fs::write(fixture.marker("block-creation"), "").unwrap();
    let mut manager = fixture.child("creation").spawn().unwrap();
    wait_for(|| fixture.marker("creation-started").exists());
    manager.kill().unwrap();
    manager.wait().unwrap();
    let registry = fixture.registry();
    assert!(registry.lock(KEY).is_err());
    registry.prune();
    assert!(registry.read(KEY).unwrap().is_some());
    fs::write(fixture.marker("release-creation"), "").unwrap();
    wait_for(|| registry.lock(KEY).is_ok());
    registry.prune();
    assert!(registry.read(KEY).unwrap().is_none());
    assert_eq!(fs::read_dir(&fixture.state).unwrap().count(), 1);
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn running_child_survives_manager_death_without_being_pruned() {
    let fixture = Fixture::new();
    let mut manager = fixture.child("orphan").spawn().unwrap();
    wait_for(|| fixture.marker("command-started").exists());
    let registry = fixture.registry();
    let record = registry.read(KEY).unwrap().unwrap();
    manager.kill().unwrap();
    manager.wait().unwrap();
    registry.prune();
    assert!(registry.read(KEY).unwrap().is_some());
    unsafe {
        libc::kill(-record.process_group.unwrap(), libc::SIGKILL);
    }
    wait_for(|| !record.active());
    wait_for(|| registry.lock(KEY).is_ok());
    registry.prune();
    assert!(registry.read(KEY).unwrap().is_none());
    assert_eq!(fs::read_dir(&fixture.state).unwrap().count(), 1);
}
