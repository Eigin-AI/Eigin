use super::*;
use std::cell::RefCell;

#[derive(Default)]
struct FakeHost {
    calls: RefCell<Vec<String>>,
    failures: &'static [&'static str],
}

impl FakeHost {
    fn attempt(&self, call: String) -> Result<()> {
        self.calls.borrow_mut().push(call.clone());
        ensure!(!self.failures.contains(&call.as_str()), "failed {call}");
        Ok(())
    }
}

impl Deployment for FakeHost {
    fn switch(&self, image: &str, privacy: &str) -> Result<()> {
        self.attempt(format!("switch {image} {privacy}"))
    }

    fn verify(&self, brief: &str) -> Result<()> {
        self.attempt(format!("verify {brief}"))
    }

    fn update_cleanup(&self, image: &str) -> Result<()> {
        self.attempt(format!("cleanup {image}"))
    }
}

fn previous(privacy: &str) -> ServedRevision {
    ServedRevision {
        image: "old".into(),
        privacy: privacy.into(),
        ready: true,
    }
}

#[test]
fn failed_checks_restore_public_service_and_verify_its_receipt() {
    let host = FakeHost {
        failures: &["verify 200"],
        ..Default::default()
    };
    let err = switch_verified(&host, "new", &previous("public"), Some("404")).unwrap_err();
    assert!(err.to_string().contains("previous service restored"));
    assert_eq!(
        host.calls.into_inner(),
        [
            "switch new public",
            "verify 200",
            "switch old public",
            "cleanup old",
            "verify 404"
        ]
    );
}

#[test]
fn failed_cleanup_restores_private_service_without_public_checks() {
    let host = FakeHost {
        failures: &["cleanup new"],
        ..Default::default()
    };
    assert!(switch_verified(&host, "new", &previous("private"), None).is_err());
    assert_eq!(
        host.calls.into_inner(),
        [
            "switch new public",
            "verify 200",
            "cleanup new",
            "switch old private",
            "cleanup old"
        ]
    );
}

#[test]
fn failed_recovery_check_requires_operator_attention() {
    let host = FakeHost {
        failures: &["switch new public", "verify 404"],
        ..Default::default()
    };
    let err = switch_verified(&host, "new", &previous("public"), Some("404")).unwrap_err();
    assert!(err.to_string().contains("check restored service manually"));
}
