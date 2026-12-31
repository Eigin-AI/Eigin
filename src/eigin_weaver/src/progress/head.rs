//! Inspect only the regular structured blob pinned by the checkout's local HEAD.
use super::Plan;
use crate::Repository;
use anyhow::{Context, Result, ensure};
use std::{
    os::unix::ffi::OsStrExt,
    process::{Command, Output, Stdio},
};

const PATH: &str = ".weaver/tracks/weaver/progress.json";

pub(super) enum Head {
    Missing,
    Unreadable,
    Found(String, Plan),
}

pub(super) fn read(repo: &Repository) -> Head {
    inspect(repo).unwrap_or(Head::Unreadable)
}

fn git(repo: &Repository, args: &[&str]) -> Result<Output> {
    Ok(Command::new("/usr/bin/git")
        .current_dir(&repo.root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(["--no-replace-objects", "--literal-pathspecs"])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?)
}

fn output(repo: &Repository, args: &[&str]) -> Result<Vec<u8>> {
    let result = git(repo, args)?;
    ensure!(result.status.success(), "Cannot read checkpoint");
    Ok(result.stdout)
}

fn oid(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|c| c.is_ascii_hexdigit())
}

fn inspect(repo: &Repository) -> Result<Head> {
    let common = output(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    ensure!(
        common.strip_suffix(b"\n") == Some(repo.common.as_os_str().as_bytes()),
        "Wrong repository"
    );
    let tip = git(repo, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
    if !tip.status.success() {
        return unborn(repo);
    }
    let id = std::str::from_utf8(&tip.stdout)?.trim();
    ensure!(oid(id), "Invalid HEAD");
    let entry = output(repo, &["ls-tree", "-lz", "--full-tree", id, "--", PATH])?;
    if entry.is_empty() {
        return Ok(Head::Missing);
    }
    let (blob, size) = regular_blob(std::str::from_utf8(&entry)?)?;
    let data = output(repo, &["cat-file", "blob", blob])?;
    ensure!(data.len() == size, "Incomplete plan");
    Ok(Head::Found(id.to_owned(), Plan::parse(&data)?))
}

fn unborn(repo: &Repository) -> Result<Head> {
    let reference = output(repo, &["symbolic-ref", "--quiet", "HEAD"])?;
    let name = std::str::from_utf8(&reference)?.trim();
    ensure!(name.starts_with("refs/heads/"), "Unresolved HEAD");
    let check = git(repo, &["show-ref", "--verify", "--quiet", name])?;
    ensure!(check.status.code() == Some(1), "Unreadable branch");
    Ok(Head::Missing)
}

fn regular_blob(entry: &str) -> Result<(&str, usize)> {
    let (metadata, path) = entry.split_once('\t').context("Missing plan path")?;
    ensure!(
        path.strip_suffix('\0') == Some(PATH),
        "Unexpected plan path"
    );
    let fields = metadata.split_ascii_whitespace().collect::<Vec<_>>();
    let ["100644" | "100755", "blob", hash, size] = fields.as_slice() else {
        anyhow::bail!("Expected a regular plan");
    };
    let bytes = size.parse()?;
    ensure!(oid(hash) && bytes <= 65536, "Invalid plan blob");
    Ok((hash, bytes))
}
