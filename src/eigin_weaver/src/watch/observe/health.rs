//! Read reported coverage independently from current eligibility.
use super::{
    inputs::*,
    ledger::{now, timestamp},
};
use anyhow::{Result, ensure};
use std::path::Path;

pub(super) struct Health {
    pub coverage: &'static str,
    pub status: &'static str,
    pub seconds: u64,
    pub gate: Option<&'static str>,
}

pub(super) fn load(dir: &Path, scope: &str, work: &super::super::work::Work) -> Result<Health> {
    let (f, _) = read(dir, "follow-health.json")?;
    let (h, _) = read(dir, "heartbeat-604/activity.json")?;
    exact(&h, "at scope status seconds")?;
    ensure!(
        now() - timestamp(&f["at"])? <= 30. && now() - timestamp(&f["inboxAt"])? <= 30.,
        "Stale follow"
    );
    ensure!(
        h["scope"] == scope && now() - timestamp(&h["at"])? <= 8.,
        "Stale activity"
    );
    ensure!(
        f["duty"] == "self-host-585"
            && f["revision"].as_str() == work.revision.map(|v| v.to_string()).as_deref(),
        "Wrong revision"
    );
    ensure!(f["deadline"].as_i64() == work.deadline, "Wrong deadline");
    let coverage = [
        "held", "unknown", "human", "ops", "pending", "working", "waiting", "offline", "deferred",
        "review",
    ]
    .into_iter()
    .find(|k| f["coverage"] == *k)
    .unwrap_or("unknown");
    let status = [
        "active",
        "idle",
        "safety",
        "cooldown",
        "paused",
        "inactive",
        "blocked",
        "sent",
        "uncertain",
        "reply",
    ]
    .into_iter()
    .find(|k| h["status"] == *k)
    .unwrap_or("unknown");
    match coverage {
        "human" => ensure!(
            work.decision && matches!(text(&f, "status")?, "event not opted in" | "pending notice"),
            "Wrong human coverage"
        ),
        "ops" => ensure!(
            work.ops_timer && f["status"] == "deadline only",
            "Wrong timer coverage"
        ),
        _ => (),
    }
    let gate = gate(status, text(&f, "inbox")?, coverage);
    ensure!(f["heartbeat"] == h["status"], "Inconsistent health");
    let seconds = h["seconds"]
        .as_u64()
        .filter(|s| *s <= 60)
        .ok_or_else(|| anyhow::anyhow!("Invalid clock"))?;
    Ok(Health {
        coverage,
        status,
        seconds,
        gate,
    })
}

fn gate(status: &'static str, inbox: &str, coverage: &str) -> Option<&'static str> {
    if !matches!(
        inbox,
        "observing" | "not a clear human wait" | "no eligible reference" | "already submitted"
    ) {
        return Some("external lane deferred");
    }
    if status != "idle" {
        return Some(status);
    }
    if !matches!(coverage, "human" | "ops") {
        return Some("follow needs review");
    }
    None
}
