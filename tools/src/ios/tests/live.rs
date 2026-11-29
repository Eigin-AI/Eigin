use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::super::registry::Registry;

#[test]
#[ignore = "local macOS smoke test: creates and deletes two owned simulators"]
fn owned_devices_are_reused_and_their_storage_is_reclaimed() {
    let directory = tempfile::tempdir().unwrap().keep().canonicalize().unwrap();
    let records = directory.join("records");
    let mut devices = Vec::new();
    for name in ["one", "two"] {
        let root = directory.join(name);
        fs::create_dir(&root).unwrap();
        let registry = Registry::new(&root, &records, PathBuf::from("xcrun")).unwrap();
        let key = registry.worktree_key();
        let lease = registry.lock(&key).unwrap();
        let device = registry.ensure(&key, &lease).unwrap().udid.unwrap();
        assert_eq!(
            registry.ensure(&key, &lease).unwrap().udid.as_ref(),
            Some(&device)
        );
        devices.push(device);
        drop(lease);
        fs::remove_dir(root).unwrap();
        registry.prune();
        assert!(
            registry.read(&key).unwrap().is_none(),
            "Registry retained at {}",
            directory.display()
        );
    }
    assert_ne!(devices[0], devices[1]);
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let deadline = Instant::now() + Duration::from_secs(90);
    for device in devices {
        let storage = home
            .join("Library/Developer/CoreSimulator/Devices")
            .join(device);
        while storage.exists() {
            assert!(
                Instant::now() < deadline,
                "Deletion pending: {}",
                storage.display()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fs::remove_dir_all(directory).unwrap();
}
