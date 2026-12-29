//! Verify the viewer and the Ops boundary against the same isolated Git identity.
use std::process::Command;

#[test]
fn goals_and_plan_exchange() {
    let status = Command::new("python3")
        .args([
            "-I",
            "tests/discussion_terminal.py",
            env!("CARGO_BIN_EXE_weaver"),
        ])
        .status()
        .expect("Python 3 is required for the PTY fixture");
    assert!(status.success());
}
