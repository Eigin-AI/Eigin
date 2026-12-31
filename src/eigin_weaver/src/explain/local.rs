//! Local Git observations only. Never fetch, refresh the index on disk or print remote URLs.
use super::Evidence;
use crate::{
    Repository,
    ownership::{Checkout, ORIGIN, full_id},
};
use anyhow::{Context, Result, ensure};
use std::{
    io::Read,
    process::{Command, Stdio},
};

pub(super) enum CachedTip {
    Missing,
    Symbolic,
    Direct(String),
}

pub(super) struct Local {
    pub origin_matches: bool,
    pub branch: Option<String>,
    pub head: String,
    pub source: CachedTip,
    pub target: CachedTip,
}

impl Local {
    pub fn read(repo: &Repository, mr: &Evidence) -> Result<Self> {
        let fetch = line(repo, &["remote", "get-url", "--all", "origin"])?;
        let push = line(repo, &["remote", "get-url", "--push", "--all", "origin"])?;
        let branch = line(repo, &["symbolic-ref", "-q", "HEAD"])?;
        let branch = branch
            .as_deref()
            .map(|name| {
                let name = name
                    .strip_prefix("refs/heads/")
                    .context("unexpected HEAD ref")?;
                super::validate_branch(name)?;
                Ok::<_, anyhow::Error>(name.to_owned())
            })
            .transpose()?;
        let head = line(repo, &["show-ref", "--verify", "--hash", "--", "HEAD"])?
            .context("no local HEAD")?;
        full_id(&head)?;
        let source = cached_tip(repo, &mr.source_branch)?;
        let target = cached_tip(repo, &mr.target_branch)?;
        Ok(Self {
            origin_matches: fetch.as_deref() == Some(ORIGIN) && push == fetch,
            branch,
            head,
            source,
            target,
        })
    }

    pub fn checkout(&self) -> Checkout<'_> {
        Checkout {
            branch: self.branch.as_deref().unwrap_or("(detached)"),
            head: &self.head,
        }
    }
}

// Read the ref kind and object together. A literal pattern also includes child refs.
fn cached_tip(repo: &Repository, branch: &str) -> Result<CachedTip> {
    let name = format!("refs/remotes/origin/{branch}");
    let bytes = probe(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(symref)%00%(objectname)",
            "--",
            &name,
        ],
    )?
    .context("cannot inspect cached ref")?;
    for row in bytes.split(|&b| b == b'\n').filter(|r| !r.is_empty()) {
        let mut fields = row.split(|&b| b == 0);
        if fields.next() != Some(name.as_bytes()) {
            continue;
        }
        if !fields.next().context("missing ref kind")?.is_empty() {
            return Ok(CachedTip::Symbolic);
        }
        let sha = std::str::from_utf8(fields.next().context("missing object ID")?)?;
        full_id(sha)?;
        return Ok(CachedTip::Direct(sha.to_owned()));
    }
    Ok(CachedTip::Missing)
}

fn line(repo: &Repository, args: &[&str]) -> Result<Option<String>> {
    let Some(bytes) = probe(repo, args)? else {
        return Ok(None);
    };
    let value = bytes.strip_suffix(b"\n").context("missing Git output")?;
    ensure!(!value.contains(&b'\n'), "ambiguous Git output");
    Ok(Some(
        std::str::from_utf8(value)
            .context("invalid Git output")?
            .to_owned(),
    ))
}

fn probe(repo: &Repository, args: &[&str]) -> Result<Option<Vec<u8>>> {
    const LIMIT: usize = 256 * 1024;
    let mut child = Command::new("git")
        .current_dir(&repo.root)
        .args([
            "--no-optional-locks",
            "--no-lazy-fetch",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .context("missing Git pipe")?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > LIMIT {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    ensure!(bytes.len() <= LIMIT, "Git output too large");
    match status.code() {
        Some(0) => Ok(Some(bytes)),
        Some(1) if bytes.is_empty() => Ok(None),
        _ => anyhow::bail!("cannot inspect local Git {}", args[0]),
    }
}
