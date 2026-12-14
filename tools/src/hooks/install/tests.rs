use super::*;
use tempfile::{TempDir, tempdir};

// A minimal linked checkout lets Git resolve paths without running git init or worktree add.
fn checkout() -> Result<(TempDir, PathBuf, PathBuf)> {
    let tmp = tempdir()?;
    let common = tmp.path().join("main checkout/.git");
    let linked = tmp.path().join("linked checkout");
    let gitdir = common.join("worktrees/linked");
    for dir in [
        common.join("objects"),
        common.join("refs"),
        gitdir.clone(),
        linked.clone(),
    ] {
        fs::create_dir_all(dir)?;
    }
    fs::write(common.join("HEAD"), "ref: refs/heads/main\n")?;
    fs::write(gitdir.join("HEAD"), "ref: refs/heads/linked\n")?;
    fs::write(gitdir.join("commondir"), "../..\n")?;
    fs::write(
        linked.join(".git"),
        format!("gitdir: {}\n", gitdir.display()),
    )?;
    Ok((tmp, linked, common))
}

#[test]
fn refuses_custom_hook_before_writing_either_file() -> Result<()> {
    let (_tmp, linked, common) = checkout()?;
    let hooks = common.join("hooks");
    fs::create_dir(&hooks)?;
    for (custom, other) in [("commit-msg", "pre-commit"), ("pre-commit", "commit-msg")] {
        fs::write(hooks.join(custom), "custom")?;
        assert!(install(&linked).is_err());
        assert_eq!(fs::read_to_string(hooks.join(custom))?, "custom");
        assert!(!hooks.join(other).exists());
        fs::remove_file(hooks.join(custom))?;
    }
    Ok(())
}

#[test]
fn refuses_custom_hooks_path() -> Result<()> {
    let (_tmp, linked, common) = checkout()?;
    fs::write(common.join("config"), "[core]\n\thooksPath = custom\n")?;
    let err = install(&linked).unwrap_err();
    assert!(err.to_string().contains("core.hooksPath"));
    assert!(!common.join("hooks").exists());
    assert!(!linked.join("custom").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_directory_and_dangling_hook() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (_tmp, linked, common) = checkout()?;
    let hooks = common.join("hooks");
    symlink(&linked, &hooks)?;
    assert!(install(&linked).is_err());
    assert!(!linked.join("pre-commit").exists());
    fs::remove_file(&hooks)?;
    fs::create_dir(&hooks)?;
    symlink("missing", hooks.join("commit-msg"))?;
    assert!(install(&linked).is_err());
    assert!(hooks.join("commit-msg").is_symlink());
    assert!(!hooks.join("pre-commit").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn shared_hooks_upgrade_and_run_against_each_checkout() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (tmp, linked, common) = checkout()?;
    let main = common.parent().unwrap().canonicalize()?;
    let hooks = common.join("hooks");
    fs::create_dir(&hooks)?;
    fs::write(
        hooks.join("pre-commit"),
        format!(
            "#!/bin/sh\nexec \"$HOME/.cargo/bin/cargo\" run --quiet --manifest-path \"{}/tools/Cargo.toml\" -- hooks pre-commit\n",
            main.display()
        ),
    )?;
    install(&linked)?;
    install(&main)?;

    let cargo = tmp.path().join(".cargo/bin/cargo");
    fs::create_dir_all(cargo.parent().unwrap())?;
    fs::write(&cargo, "#!/bin/sh\ncat \"$4\"\nprintf '%s\\n' \"$@\"\n")?;
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755))?;
    for (root, label) in [(&main, "main"), (&linked, "linked")] {
        fs::create_dir(root.join("tools"))?;
        fs::write(root.join("tools/Cargo.toml"), format!("{label}\n"))?;
        for (hook, extra) in [("pre-commit", ""), ("commit-msg", "message file\n")] {
            let out = Command::new(hooks.join(hook))
                .current_dir(root)
                .env("HOME", tmp.path())
                .arg("message file")
                .output()?;
            assert!(out.status.success());
            assert_eq!(
                String::from_utf8(out.stdout)?,
                format!(
                    "{label}\nrun\n--quiet\n--manifest-path\ntools/Cargo.toml\n--\nhooks\n{hook}\n{extra}"
                )
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn repairs_permissions_only_after_both_hooks_pass_preflight() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (_tmp, linked, common) = checkout()?;
    install(&linked)?;
    let hook = common.join("hooks/pre-commit");
    let other = common.join("hooks/commit-msg");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o644))?;
    fs::write(&other, "custom")?;
    assert!(install(&linked).is_err());
    assert_eq!(fs::metadata(&hook)?.permissions().mode() & 0o111, 0);
    fs::remove_file(other)?;
    install(&linked)?;
    assert_ne!(fs::metadata(hook)?.permissions().mode() & 0o100, 0);
    Ok(())
}
