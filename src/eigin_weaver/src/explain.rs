//! Explain the ownership block without accepting an identity or changing repository state.
mod local;

use crate::{
    Repository,
    ownership::{self, PROJECT, Scope, full_id},
};
use anyhow::{Context, Result, ensure};
use local::{CachedTip, Local};
use serde::Deserialize;
use std::io::{self, IsTerminal, Read};

#[derive(clap::Args)]
#[command(
    after_long_help = "Example: weaver explain --mr 446 < mr.json\nUse one GitLab REST merge request object (up to 256 KiB). No network access.\nSuccess means inspection completed, never permission to integrate."
)]
pub(crate) struct Command {
    /// Expected GitLab project-local MR number.
    #[arg(long)]
    mr: u64,
    /// Optional independently observed target SHA. GitLab diff bases are not target tips.
    #[arg(long)]
    target_tip: Option<String>,
}

#[derive(Deserialize)]
struct Evidence {
    iid: u64,
    web_url: String,
    project_id: u64,
    source_project_id: u64,
    target_project_id: u64,
    state: String,
    source_branch: String,
    target_branch: String,
    sha: String,
    diff_refs: Option<DiffRefs>,
}

#[derive(Deserialize)]
struct DiffRefs {
    head_sha: Option<String>,
}

// GitLab project ID for code.eigin.ai/dev/eigin.
const PROJECT_ID: u64 = 2;

impl Evidence {
    fn read(expected: u64) -> Result<Self> {
        const LIMIT: usize = 256 * 1024;
        let stdin = io::stdin();
        ensure!(!stdin.is_terminal(), "supply GitLab MR JSON on stdin");
        let mut bytes = Vec::new();
        stdin
            .lock()
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "MR evidence exceeds 256 KiB");
        let mr: Self = serde_json::from_slice(&bytes).map_err(|_| {
            anyhow::anyhow!(
                "expected one GitLab MR object with project IDs, branches, state, web_url and sha"
            )
        })?;
        ensure!(expected > 0 && mr.iid == expected, "wrong MR number");
        validate_branch(&mr.source_branch)?;
        validate_branch(&mr.target_branch)?;
        full_id(&mr.sha)?;
        Ok(mr)
    }

    fn scope(&self, local: &Local) -> Scope<'_> {
        let url = format!("https://{PROJECT}/-/merge_requests/{}", self.iid);
        Scope {
            open: self.state == "opened",
            same_project: self.web_url == url
                && self.project_id == PROJECT_ID
                && self.source_project_id == self.project_id
                && self.target_project_id == self.project_id,
            origin_matches: local.origin_matches,
            source: &self.source_branch,
            target: &self.target_branch,
            source_tip: &self.sha,
            mr_head: self.diff_refs.as_ref().and_then(|d| d.head_sha.as_deref()),
        }
    }
}

// Restrict displayed and queried names to ordinary literal branch refs.
fn branch_part(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('.') && !s.ends_with(".lock")
}

fn validate_branch(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 255
            && !name.starts_with('-')
            && !name.ends_with('.')
            && !name.contains("..")
            && name.split('/').all(branch_part)
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c)),
        "unsupported branch name"
    );
    Ok(())
}

impl Command {
    pub fn run(self, repo: &Repository) -> Result<()> {
        self.inspect(repo)
            .context("Inspection failed; Git execution denied")
    }

    fn inspect(self, repo: &Repository) -> Result<()> {
        let mr = Evidence::read(self.mr)?;
        if let Some(sha) = &self.target_tip {
            full_id(sha)?;
        }
        let local = Local::read(repo, &mr)?;
        let scope = mr.scope(&local);
        let checkout = local.checkout();
        println!("!{} · supplied GitLab evidence · no live lookup", mr.iid);
        println!(
            "Project against {PROJECT}: {} (MR {}, source {}, target {})",
            comparison(scope.same_project),
            mr.project_id,
            mr.source_project_id,
            mr.target_project_id
        );
        println!(
            "Origin fetch and push: {}",
            comparison(local.origin_matches)
        );
        println!("Source: {} at {}", scope.source, scope.source_tip);
        let source_matches = show_tip(scope.source, &local.source, Some(scope.source_tip));
        println!(
            "Target: {} · supplied tip: {}",
            scope.target,
            self.target_tip.as_deref().unwrap_or("unknown")
        );
        let target_matches = show_tip(scope.target, &local.target, self.target_tip.as_deref());
        println!("Checkout: {} at {}", checkout.branch, checkout.head);
        if let Err(reason) = scope.verify() {
            println!("MR evidence: {reason}");
        } else {
            println!("MR open · diff head agrees with supplied SHA");
        }
        match checkout.verify(scope.source, scope.source_tip) {
            Ok(()) => println!("Branch and HEAD agree with supplied source"),
            Err(reason) => println!("Checkout: {reason}"),
        }
        if !source_matches || !target_matches {
            println!("Cached refs: incomplete or conflicting evidence");
        }
        println!("Worktree and index cleanliness: unchecked");
        println!("{}", ownership::refusal(&ownership::unavailable()));
        println!(
            "Ask the track Orchestrator to verify the original assignment. Only Daniel can confirm a preexisting MR or reassignment.
An independent ownership verifier is required. Local matches cannot grant access."
        );
        Ok(())
    }
}

fn comparison(matches: bool) -> &'static str {
    if matches { "match" } else { "mismatch" }
}

fn show_tip(branch: &str, observed: &CachedTip, expected: Option<&str>) -> bool {
    let (value, status) = match observed {
        CachedTip::Missing => ("unknown", "missing"),
        CachedTip::Symbolic => ("unknown", "symbolic ref"),
        CachedTip::Direct(sha) => {
            let status = match expected {
                None => "no supplied tip to compare",
                Some(tip) if tip == sha => "match",
                Some(_) => "drift",
            };
            (sha.as_str(), status)
        }
    };
    println!("Cached origin/{branch}: {value} · {status}");
    matches!(observed, CachedTip::Direct(sha) if Some(sha.as_str()) == expected)
}
