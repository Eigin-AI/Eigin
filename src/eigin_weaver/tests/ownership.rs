//! Run with `cargo test --offline --locked --test ownership -- --nocapture`.
//! No Git operations, external services, persistent records or Pi extension hooks.
#[path = "ownership/decision.rs"]
mod decision;
#[path = "ownership/fixture.rs"]
mod fixture;
#[path = "../src/ownership.rs"]
mod ownership;

use decision::{Actor, Authority, Binding, Change, Facts, Job, Request, Unavailable, explain};
use fixture::Fixture;
use ownership::{ORIGIN, PROJECT};

const ORCHESTRATOR: Actor = Actor::Orchestrator("weaver");
const OWNER: Actor = Actor::Worker(1);
const OTHER: Actor = Actor::Worker(2);
const CHANGE: Change = Change {
    job: Job {
        track: "weaver",
        assignment: 1,
        source: "feature/fixture",
        target: "feature/base",
        worktree: "fixture/one",
        base: "1111111111111111111111111111111111111111",
    },
    mr: 101,
    source_tip: "2222222222222222222222222222222222222222",
    target_tip: "3333333333333333333333333333333333333333",
};
const DRIFT: &str = "4444444444444444444444444444444444444444";
const REQUEST: Request = Request {
    expected: CHANGE,
    destination: CHANGE.job.source,
};

fn observed() -> Facts {
    Facts {
        actor: OWNER,
        change: CHANGE,
        source_project: PROJECT,
        target_project: PROJECT,
        fetch: ORIGIN,
        push: ORIGIN,
        open: true,
        checkout: CHANGE.job.worktree,
        branch: CHANGE.job.source,
        head: CHANGE.source_tip,
        mr_head: CHANGE.source_tip,
        local_target: CHANGE.target_tip,
        clean_tree: true,
        clean_index: true,
        isolated: true,
        dependents: Some(vec![102, 103]),
    }
}

fn assigned() -> Fixture {
    let mut slot = Fixture::default();
    slot.assign(ORCHESTRATOR, CHANGE.job, OWNER).unwrap();
    slot
}

fn bound() -> Fixture {
    let mut slot = assigned();
    slot.observe_creation(CHANGE.job, OWNER).unwrap();
    slot.observe_opening(OWNER, observed()).unwrap();
    slot
}

fn refusal(result: anyhow::Result<()>, reason: &str) {
    let error = result.unwrap_err().to_string();
    println!("REFUSE: {error}");
    assert_eq!(error, reason);
}

fn refused(authority: &impl Authority, request: &Request, reason: &str) {
    let proof = explain(authority, request);
    println!("{proof}");
    assert_eq!(proof, format!("REFUSE: {reason}; Git execution denied"));
}

fn eligible(slot: &Fixture) {
    let proof = explain(slot, &REQUEST);
    println!("{proof}");
    assert!(proof.starts_with("SIMULATED ALLOW: verified owner"));
    assert!(proof.contains("read-only dependents [102, 103]"));
    assert!(proof.ends_with("Git execution denied"));
}

#[test]
fn no_local_claim_can_supply_the_missing_authority() {
    refused(&Unavailable, &REQUEST, "independent authority unavailable");
    let mut slot = Fixture::default();
    for actor in [OWNER, OTHER, Actor::Orchestrator("other")] {
        refusal(
            slot.assign(actor, CHANGE.job, OWNER),
            "track Orchestrator required",
        );
    }
    refused(&slot, &REQUEST, "no confirmed owner");
}

#[test]
fn assignment_requires_matching_creation_and_opening() {
    let mut slot = assigned();
    refused(&slot, &REQUEST, "no confirmed owner");
    refusal(
        slot.observe_creation(CHANGE.job, OTHER),
        "creation does not match assignment",
    );
    refusal(
        slot.observe_opening(OWNER, observed()),
        "no matching creation witness",
    );
    refused(&slot, &REQUEST, "no confirmed owner");
    let mut slot = assigned();
    slot.observe_creation(CHANGE.job, OWNER).unwrap();
    let mut wrong = observed();
    wrong.change.job.target = "other";
    refusal(
        slot.observe_opening(OWNER, wrong),
        "MR does not match assignment",
    );
    refused(&slot, &REQUEST, "no confirmed owner");
}

#[test]
fn a_different_publisher_cannot_bind_the_assigned_branch() {
    let mut slot = assigned();
    slot.observe_creation(CHANGE.job, OWNER).unwrap();
    refusal(
        slot.observe_opening(OTHER, observed()),
        "publication owner mismatch",
    );
    refused(&slot, &REQUEST, "no confirmed owner");
}

#[test]
fn only_daniel_can_confirm_a_legacy_mr_or_replace_an_owner() {
    let original = Binding {
        owner: OWNER,
        change: CHANGE,
    };
    let replacement = Binding {
        owner: OTHER,
        change: CHANGE,
    };
    let mut slot = Fixture::default();
    refusal(
        slot.observe_opening(OWNER, observed()),
        "existing MR requires Daniel",
    );
    refusal(
        slot.assign(ORCHESTRATOR, CHANGE.job, OWNER),
        "existing source requires Daniel",
    );
    for actor in [ORCHESTRATOR, OWNER] {
        refusal(
            slot.confirm(actor, None, original),
            "Daniel confirmation required",
        );
    }
    refused(&slot, &REQUEST, "no confirmed owner");
    let stale = Change {
        target_tip: DRIFT,
        ..CHANGE
    };
    refusal(
        slot.confirm(
            Actor::Daniel,
            None,
            Binding {
                change: stale,
                ..original
            },
        ),
        "confirmation scope changed",
    );
    slot.confirm(Actor::Daniel, None, original).unwrap();
    eligible(&slot);
    let prior = slot.revision();
    refusal(
        slot.assign(ORCHESTRATOR, CHANGE.job, OTHER),
        "reassignment requires Daniel",
    );
    for actor in [OWNER, OTHER, ORCHESTRATOR] {
        refusal(
            slot.confirm(actor, prior, replacement),
            "Daniel confirmation required",
        );
    }
    eligible(&slot);
    slot.confirm(Actor::Daniel, prior, replacement).unwrap();
    refusal(
        slot.confirm(Actor::Daniel, prior, original),
        "prior ownership changed",
    );
    refused(&slot, &REQUEST, "wrong worker");
    slot.live.as_mut().unwrap().actor = OTHER;
    eligible(&slot);
}

#[test]
fn dependents_do_not_block_the_owner_or_extend_its_scope() {
    let slot = bound();
    eligible(&slot);
    for destination in ["feature/child", CHANGE.job.target, "main"] {
        refused(
            &slot,
            &Request {
                destination,
                ..REQUEST
            },
            "only the bound source is eligible",
        );
    }
    let expected = Change {
        source_tip: DRIFT,
        ..CHANGE
    };
    refused(
        &slot,
        &Request {
            expected,
            ..REQUEST
        },
        "stale or mismatched request",
    );
}

fn changed(mutator: fn(&mut Facts), why: &str) {
    let mut slot = bound();
    mutator(slot.live.as_mut().unwrap());
    refused(&slot, &REQUEST, why);
}

#[test]
fn refuse_drift_even_when_local_and_remote_tips_agree() {
    changed(
        |f| {
            f.change.source_tip = DRIFT;
            f.head = DRIFT;
            f.mr_head = DRIFT;
        },
        "source tip drift",
    );
    changed(
        |f| {
            f.change.target_tip = DRIFT;
            f.local_target = DRIFT;
        },
        "target tip drift",
    );
    changed(|f| f.head = DRIFT, "local HEAD drift");
    changed(|f| f.mr_head = DRIFT, "MR head drift");
    changed(|f| f.local_target = DRIFT, "local target drift");
    changed(
        |f| f.change.target_tip = "33333333",
        "full commit ID required",
    );
}

#[test]
fn refuse_wrong_identity_scope_or_checkout() {
    changed(|f| f.actor = OTHER, "wrong worker");
    changed(|f| f.actor = ORCHESTRATOR, "wrong worker");
    changed(|f| f.open = false, "MR is not open");
    changed(|f| f.change.mr = 102, "wrong MR");
    changed(
        |f| f.change.job.source = "main",
        "protected or identical source",
    );
    changed(|f| f.change.job.target = "main", "wrong target");
    changed(
        |f| f.change.job.assignment = 2,
        "assignment or source changed",
    );
    changed(|f| f.source_project = "other", "wrong MR project");
    changed(|f| f.target_project = "other", "wrong MR project");
    changed(|f| f.fetch = "other", "wrong origin");
    changed(|f| f.push = "other", "wrong origin");
    changed(|f| f.checkout = "other", "wrong or shared worktree");
    changed(|f| f.isolated = false, "wrong or shared worktree");
    changed(|f| f.branch = "feature/child", "wrong checked-out branch");
    changed(|f| f.clean_index = false, "dirty index");
    changed(|f| f.clean_tree = false, "dirty worktree");
    changed(|f| f.dependents = None, "dependents unknown");
}

#[test]
fn returning_to_the_original_owner_does_not_revive_a_spent_confirmation() {
    let mut slot = bound();
    let original = slot.observe().unwrap().0;
    let other = Binding {
        owner: OTHER,
        ..original
    };
    let prior = slot.revision();
    slot.confirm(Actor::Daniel, prior, other).unwrap();
    let second = slot.revision();
    slot.confirm(Actor::Daniel, second, original).unwrap();
    refusal(
        slot.confirm(Actor::Daniel, prior, other),
        "prior ownership changed",
    );
    eligible(&slot);
}
