//! Exercise the real interactive command with a disposable terminal and home.
use std::process::Command;

#[test]
fn isolated_terminal_session() {
    let status = Command::new("python3")
        .args(["-I", "tests/live_terminal.py", env!("CARGO_BIN_EXE_weaver")])
        .status()
        .expect("Python 3 is required for the PTY fixture");
    assert!(status.success());
}
