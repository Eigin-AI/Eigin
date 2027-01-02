//! Normal CLI with disposable task storage, read-only participant metadata and no sender.
#[test]
fn review_recovery() {
    let status = std::process::Command::new("python3")
        .args([
            "-I",
            "tests/review_recovery.py",
            env!("CARGO_BIN_EXE_weaver"),
        ])
        .status()
        .expect("Python 3 required for the owner fixture");
    assert!(status.success());
}
