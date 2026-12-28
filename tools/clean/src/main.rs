//! Clean build products without compiling the repository tools or using their target directory.
mod output;

use anyhow::{Result, bail, ensure};
use output::Output;
use std::{env, path::Path, process::Command};

const OUTPUTS: &[(&str, &str)] = &[
    ("tools", "tools/target"),
    ("tools", "tools/clean/target"),
    ("weaver", "src/eigin_weaver/target"),
    ("sdk", "src/eigin_sdk/target"),
    ("cli", "src/eigin_cli/target"),
    ("relay", "src/eigin_relay/target"),
    ("ios", "src/eigin_ios/Build"),
    ("ios", "src/eigin_ios/DerivedData/Build"),
    ("ios", "src/eigin_ios/DeviceDerivedData/Build"),
    ("webapp", "src/eigin_web/dist"),
    ("website", "src/eigin_website/build"),
    ("contributor", "src/eigin_contributors/build"),
    ("docs", "docs/book"),
];

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut git = Command::new("git");
    for (name, _) in env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            git.env_remove(name);
        }
    }
    let result = git.current_dir(root).args(args).output()?;
    ensure!(
        result.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout)
}

fn options() -> Result<(String, bool)> {
    let mut target = None;
    let mut preview = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--dry-run" => preview = true,
            _ if target.is_none() => target = Some(arg),
            _ => bail!("usage: just clean [target] [--dry-run]"),
        }
    }
    let target = target.unwrap_or_else(|| "all".into());
    ensure!(
        target == "all" || OUTPUTS.iter().any(|(name, _)| *name == target),
        "unknown cleanup target: {target}"
    );
    Ok((target, preview))
}

fn plan(target: &str) -> Result<Vec<Output>> {
    let root = Path::new(".");
    ensure!(
        git(root, &["rev-parse", "--show-prefix"])? == b"\n",
        "run from the worktree root"
    );
    let mut outputs = Vec::new();
    for &(name, path) in OUTPUTS {
        if (target == "all" || target == name)
            && let Some(output) = Output::inspect(root, path)?
        {
            outputs.push(output);
        }
    }
    Ok(outputs)
}

fn main() -> Result<()> {
    let (target, preview) = options()?;
    let mut total = 0.0;
    for output in plan(&target)? {
        if !preview {
            output.remove()?;
        }
        println!("{:9.1} MiB  {}", output.mib, output.path);
        total += output.mib;
    }
    let action = if preview { "Would remove" } else { "Removed" };
    println!("{action}: {total:.1} MiB (estimated)");
    Ok(())
}
