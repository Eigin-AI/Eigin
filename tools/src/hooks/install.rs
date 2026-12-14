use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::Command,
};

const HOOKS: [(&str, &str); 2] = [
    ("pre-commit", "pre-commit"),
    ("commit-msg", "commit-msg \"$1\""),
];

/// Install shared hooks that run in the checkout being committed.
pub fn run() -> Result<()> {
    install(&std::env::current_dir()?)?;
    println!("✓ Hooks installed.");
    Ok(())
}

fn common_dir(root: &Path) -> Result<PathBuf> {
    let git = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(root);
        #[cfg(test)]
        cmd.env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        cmd
    };
    let status = git()
        .args(["config", "--get", "core.hooksPath"])
        .output()?
        .status;
    ensure!(
        !status.success(),
        "refusing to install with custom core.hooksPath"
    );
    ensure!(status.code() == Some(1), "cannot check core.hooksPath");

    let out = git()
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()?;
    ensure!(out.status.success(), "cannot locate Git directory");
    let path = PathBuf::from(String::from_utf8(out.stdout)?.trim_end_matches('\n'));
    ensure!(path.is_absolute(), "expected an absolute Git directory");
    Ok(path)
}

fn script(manifest: &str, action: &str) -> String {
    format!(
        "#!/bin/sh\nexec \"$HOME/.cargo/bin/cargo\" run --quiet --manifest-path \"{manifest}\" -- hooks {action}\n"
    )
}

fn install(root: &Path) -> Result<()> {
    let common = common_dir(root)?;
    let dir = common.join("hooks");
    if let Some(kind) = file_type(&dir)? {
        ensure!(
            kind.is_dir(),
            "refusing custom hooks directory: {}",
            dir.display()
        );
    }

    // Earlier installers embedded the main checkout's absolute manifest path.
    let legacy = common
        .parent()
        .context("missing checkout path")?
        .join("tools/Cargo.toml");
    #[cfg(unix)]
    let mut repairs = Vec::new();
    let mut pending = Vec::new();
    for (name, action) in HOOKS {
        let path = dir.join(name);
        let content = script("tools/Cargo.toml", action);
        let existing = file_type(&path)?;
        if let Some(kind) = existing {
            ensure!(kind.is_file(), "refusing custom hook: {}", path.display());
            let current = fs::read(&path)?;
            if current == content.as_bytes() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if fs::metadata(&path)?.permissions().mode() & 0o100 == 0 {
                        repairs.push(path);
                    }
                }
                continue;
            }
            ensure!(
                current == script(&legacy.to_string_lossy(), action).as_bytes(),
                "refusing to overwrite custom hook: {}",
                path.display()
            );
        }
        pending.push((path, content, existing.is_some()));
    }

    if !dir.exists() {
        fs::create_dir(&dir)?;
    }
    #[cfg(unix)]
    for path in repairs {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    for (path, content, upgrade) in pending {
        if upgrade {
            fs::remove_file(&path)?;
        }
        let mut file =
            fs::File::create_new(&path).with_context(|| format!("creating {}", path.display()))?;
        file.write_all(content.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

fn file_type(path: &Path) -> Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests;
