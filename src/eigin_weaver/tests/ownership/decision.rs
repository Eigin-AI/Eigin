//! Decision model only. There is no executor, grant or production authority adapter.
use anyhow::{Context, Result, ensure};

use super::ownership::{self, Checkout, ORIGIN, PROJECT, Scope};

// Synthetic identifiers only. Actor comes from the authority, never the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Actor {
    Orchestrator(&'static str),
    Worker(u64),
    Daniel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Job {
    pub track: &'static str,
    pub assignment: u64,
    pub source: &'static str,
    pub target: &'static str,
    pub worktree: &'static str,
    pub base: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub job: Job,
    pub mr: u64,
    pub source_tip: &'static str,
    pub target_tip: &'static str,
}

/// The worker can ask about one source only. Dependents are observations, never destinations.
pub(super) struct Request {
    pub expected: Change,
    pub destination: &'static str,
}

/// Facts sampled together by the independent boundary, including the authenticated caller.
pub(super) struct Facts {
    pub actor: Actor,
    pub change: Change,
    pub source_project: &'static str,
    pub target_project: &'static str,
    pub fetch: &'static str,
    pub push: &'static str,
    pub open: bool,
    pub checkout: &'static str,
    pub branch: &'static str,
    pub head: &'static str,
    pub mr_head: &'static str,
    pub local_target: &'static str,
    pub clean_tree: bool,
    pub clean_index: bool,
    pub isolated: bool,
    pub dependents: Option<Vec<u64>>,
}

impl Facts {
    pub fn verify_mr(&self) -> Result<()> {
        let job = self.change.job;
        ownership::full_id(job.base)?;
        ownership::full_id(self.change.target_tip)?;
        Scope {
            open: self.open && self.change.mr != 0,
            same_project: self.source_project == PROJECT && self.target_project == PROJECT,
            origin_matches: self.fetch == ORIGIN && self.push == ORIGIN,
            source: job.source,
            target: job.target,
            source_tip: self.change.source_tip,
            mr_head: Some(self.mr_head),
        }
        .verify()
    }

    fn verify_checkout(&self) -> Result<()> {
        let job = self.change.job;
        ensure!(
            self.isolated && self.checkout == job.worktree,
            "wrong or shared worktree"
        );
        ensure!(
            self.local_target == self.change.target_tip,
            "local target drift"
        );
        Checkout {
            branch: self.branch,
            head: self.head,
        }
        .verify(job.source, self.change.source_tip)?;
        ensure!(self.clean_index, "dirty index");
        ensure!(self.clean_tree, "dirty worktree");
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub owner: Actor,
    pub change: Change,
}

/// This interface would have to live on the protected side of an enforcement boundary.
pub(super) trait Authority {
    fn observe(&self) -> Result<(Binding, &Facts)>;
}

pub(super) struct Unavailable;

impl Authority for Unavailable {
    fn observe(&self) -> Result<(Binding, &Facts)> {
        Err(ownership::unavailable())
    }
}

fn verify_scope(binding: Binding, facts: &Facts, request: &Request) -> Result<()> {
    let bound = binding.change;
    let current = facts.change;
    ensure!(
        facts.actor == binding.owner && matches!(binding.owner, Actor::Worker(_)),
        "wrong worker"
    );
    ensure!(
        request.destination == bound.job.source,
        "only the bound source is eligible"
    );
    ensure!(current.mr == bound.mr, "wrong MR");
    ensure!(current.job.target == bound.job.target, "wrong target");
    ensure!(current.job == bound.job, "assignment or source changed");
    ensure!(current.source_tip == bound.source_tip, "source tip drift");
    ensure!(current.target_tip == bound.target_tip, "target tip drift");
    ensure!(request.expected == bound, "stale or mismatched request");
    Ok(())
}

/// Return an explanation only, never a capability or a command.
pub(super) fn explain(authority: &impl Authority, request: &Request) -> String {
    match inspect(authority, request) {
        Ok(reason) => format!("SIMULATED ALLOW: {reason}; Git execution denied"),
        Err(reason) => ownership::refusal(&reason),
    }
}

fn inspect(authority: &impl Authority, request: &Request) -> Result<String> {
    let (binding, facts) = authority.observe()?;
    facts.verify_mr()?;
    verify_scope(binding, facts, request)?;
    facts.verify_checkout()?;
    let dependents = facts.dependents.as_ref().context("dependents unknown")?;
    let change = binding.change;
    Ok(format!(
        "verified owner {:?} for {} job {} !{}; clean {} at {}; target {} at {}; read-only dependents {:?}",
        binding.owner,
        change.job.track,
        change.job.assignment,
        change.mr,
        change.job.source,
        change.source_tip,
        change.job.target,
        change.target_tip,
        dependents
    ))
}
