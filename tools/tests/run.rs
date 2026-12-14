#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, process::Command};
use tempfile::TempDir;

#[test]
fn just_run_cli_forwards_flags_and_preserves_argument_boundaries() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::write(root.join("justfile"), include_str!("../../justfile")).unwrap();
    let cargo = r#"#!/bin/sh
set -eu
if [ "$1" = run ]; then
    while [ "$1" != -- ]; do shift; done
    shift
    exec "$TOOLS" "$@"
fi
printf '<%s>\n' "$@"
"#;
    for (name, script) in [("git", "#!/bin/sh\npwd\n"), ("cargo", cargo)] {
        let path = root.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    for args in [
        vec![
            "inference",
            "models",
            "--base-url",
            "https://api.berget.ai/v1",
        ],
        vec![
            "inference",
            "chat",
            "--base-url",
            "http://localhost/v1",
            "--model",
            "canned-text",
            "--prompt",
            "What's this? $(echo unsafe)",
            "--api-key-env",
            "",
        ],
        vec!["--help"],
    ] {
        let output = Command::new("just")
            .current_dir(root)
            .env_clear()
            .env("HOME", root)
            .env(
                "PATH",
                format!("{}:{}", root.display(), std::env::var("PATH").unwrap()),
            )
            .env("TOOLS", env!("CARGO_BIN_EXE_eigin-tools"))
            .args(["run", "cli"])
            .args(&args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let forwarded = String::from_utf8(output.stdout).unwrap();
        let expected: String = args.iter().map(|arg| format!("<{arg}>\n")).collect();
        assert!(
            forwarded.ends_with(&format!("<-->\n{expected}")),
            "{forwarded}"
        );
    }
}
