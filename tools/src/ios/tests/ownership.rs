use std::fs;

use super::support::Fixture;

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn worktrees_reuse_their_own_device_and_removed_worktrees_are_reclaimed() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let key = registry.worktree_key();
    let lease = registry.lock(&key).unwrap();
    let first = registry.ensure(&key, &lease).unwrap();
    assert_eq!(registry.ensure(&key, &lease).unwrap().udid, first.udid);
    let other_root = fixture.marker("other-worktree");
    fs::create_dir(&other_root).unwrap();
    let other = fixture.at(&other_root);
    let other_key = other.worktree_key();
    let other_lease = other.lock(&other_key).unwrap();
    let second = other.ensure(&other_key, &other_lease).unwrap();
    assert_ne!(first.udid, second.udid);
    drop(other_lease);
    registry.prune();
    assert!(fixture.state.join(second.udid.as_ref().unwrap()).exists());
    fs::remove_dir(&other_root).unwrap();
    registry.prune();
    assert!(!fixture.state.join(second.udid.as_ref().unwrap()).exists());
    assert!(fixture.state.join(first.udid.as_ref().unwrap()).exists());
    assert!(fixture.state.join("personal").exists());
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn interrupted_tests_reclaim_builds_and_exact_clones_but_retain_results() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let key = format!("test-{}", uuid::Uuid::new_v4());
    let lease = registry.lock(&key).unwrap();
    let output = fixture.root.join("logs/ios-tests").join(&key);
    let derived = output.join("DerivedData");
    fs::create_dir_all(&derived).unwrap();
    fs::write(derived.join("build"), "temporary").unwrap();
    fs::write(output.join("test.log"), "keep").unwrap();
    fs::create_dir(output.join("tests.xcresult")).unwrap();
    registry.prepare_test(&key, Some(derived.clone())).unwrap();
    let record = registry.ensure(&key, &lease).unwrap();
    fs::write(
        fixture.state.join("owned-clone"),
        format!("Clone 1 of {}", record.name),
    )
    .unwrap();
    fs::write(
        fixture.state.join("personal-clone"),
        "Clone 1 of iPhone 17 Pro",
    )
    .unwrap();
    registry.prune();
    assert!(derived.exists());
    drop(lease);
    registry.prune();
    assert!(!derived.exists());
    assert!(!fixture.state.join("owned-clone").exists());
    assert!(fixture.state.join("personal-clone").exists());
    assert!(output.join("test.log").exists());
    assert!(output.join("tests.xcresult").exists());
    assert!(registry.read(&key).unwrap().is_none());
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn renamed_devices_and_unowned_build_directories_are_preserved() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let key = format!("test-{}", uuid::Uuid::new_v4());
    let lease = registry.lock(&key).unwrap();
    registry.prepare_test(&key, None).unwrap();
    let record = registry.ensure(&key, &lease).unwrap();
    let device = fixture.state.join(record.udid.as_ref().unwrap());
    fs::write(&device, "renamed").unwrap();
    assert!(registry.delete(&key, &record, &lease).is_err());
    assert!(device.exists());
    fs::write(&device, &record.name).unwrap();
    let caller_build = fixture.root.join("DerivedData");
    fs::create_dir(&caller_build).unwrap();
    registry.delete(&key, &record, &lease).unwrap();
    assert!(caller_build.exists());
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn missing_device_replacement_recovers_after_uuid_persistence_failure() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let key = registry.worktree_key();
    let lease = registry.lock(&key).unwrap();
    let original = registry.ensure(&key, &lease).unwrap();
    fs::remove_file(fixture.state.join(original.udid.unwrap())).unwrap();
    let temporary = fixture.records.join(format!("{key}.tmp"));
    fs::write(fixture.marker("fail-save"), temporary.to_str().unwrap()).unwrap();
    assert!(registry.ensure(&key, &lease).is_err());
    let pending = registry.read(&key).unwrap().unwrap();
    assert!(pending.udid.is_none());
    assert!(registry.device(&pending).unwrap().is_some());
    fs::remove_dir(temporary).unwrap();
    registry.delete(&key, &pending, &lease).unwrap();
    assert_eq!(fs::read_dir(&fixture.state).unwrap().count(), 1);
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn concurrent_test_leases_keep_both_devices_until_execution_finishes() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let first_key = format!("test-{}", uuid::Uuid::new_v4());
    let second_key = format!("test-{}", uuid::Uuid::new_v4());
    let first_lease = registry.lock(&first_key).unwrap();
    let second_lease = registry.lock(&second_key).unwrap();
    registry.prepare_test(&first_key, None).unwrap();
    registry.prepare_test(&second_key, None).unwrap();
    let first = registry.ensure(&first_key, &first_lease).unwrap();
    let second = registry.ensure(&second_key, &second_lease).unwrap();
    assert_ne!(first.udid, second.udid);
    registry.prune();
    assert!(registry.device(&first).unwrap().is_some());
    assert!(registry.device(&second).unwrap().is_some());
    drop(first_lease);
    registry.prune();
    assert!(registry.device(&first).unwrap().is_none());
    assert!(registry.device(&second).unwrap().is_some());
    drop(second_lease);
    registry.prune();
    assert_eq!(fs::read_dir(&fixture.state).unwrap().count(), 1);
}

#[test]
#[ignore = "local-only simulator lifecycle verification"]
fn failed_deletion_is_retried_by_the_next_workflow() {
    let fixture = Fixture::new();
    let registry = fixture.registry();
    let key = format!("test-{}", uuid::Uuid::new_v4());
    let lease = registry.lock(&key).unwrap();
    registry.prepare_test(&key, None).unwrap();
    let record = registry.ensure(&key, &lease).unwrap();
    drop(lease);
    fs::write(fixture.marker("fail-delete"), "").unwrap();
    registry.prune();
    assert!(registry.read(&key).unwrap().is_some());
    assert!(fixture.state.join(record.udid.unwrap()).exists());
    fs::remove_file(fixture.marker("fail-delete")).unwrap();
    registry.prune();
    assert!(registry.read(&key).unwrap().is_none());
}
