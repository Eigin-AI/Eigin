//! Run both start modes across real linked worktrees and terminals.
#[test]
fn foreground_sessions() {
    let status = std::process::Command::new("python3")
        .args([
            "-I",
            "tests/start_terminal.py",
            env!("CARGO_BIN_EXE_weaver"),
        ])
        .status()
        .expect("Python 3 is required for the PTY fixture");
    assert!(status.success());
}
