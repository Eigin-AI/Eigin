//! Read reported coverage independently from current eligibility.
use super::{
    inputs::*,
    ledger::{now, timestamp},
};
use anyhow::{Result, ensure};
use std::path::Path;

pub(super) struct Health {
    pub evidence: (String, String),
    pub coverage: &'static str,
    pub status: &'static str,
    pub seconds: u64,
    pub expires: f64,
    pub gate: Option<&'static str>,
}

pub(super) fn load(dir: &Path, scope: &str, work: &super::super::work::Work) -> Result<Health> {
    let health = report(dir, scope, work, now())?;
    ensure!(now() <= health.expires, "Stale health");
    Ok(health)
}

pub(super) fn report(
    dir: &Path,
    scope: &str,
    work: &super::super::work::Work,
    at: f64,
) -> Result<Health> {
    let (f, follow) = read(dir, "follow-health.json")?;
    let (h, activity) = read(dir, "heartbeat-604/activity.json")?;
    exact(&h, "at scope status seconds")?;
    ensure!(h["scope"] == scope, "Wrong activity scope");
    let expires = expiry(&f, &h, at)?;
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
        evidence: (hash(&follow), hash(&activity)),
        expires,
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

fn expiry(f: &serde_json::Value, h: &serde_json::Value, at: f64) -> Result<f64> {
    let follow_at = timestamp(&f["at"])?;
    let inbox_at = timestamp(&f["inboxAt"])?;
    let activity_at = timestamp(&h["at"])?;
    ensure!(
        follow_at.max(inbox_at).max(activity_at) <= at,
        "Future report"
    );
    let expires = (follow_at + 30.).min(inbox_at + 30.).min(activity_at + 8.);
    Ok(expires)
}

impl Health {
    pub(super) fn assessment(self, at: f64) -> crate::watch::pending::Assessment {
        use crate::watch::pending::{Assessment, Report};
        let report = if self.status == "uncertain" {
            Report::Reconcile
        } else if self.expires < at {
            Report::Stale
        } else if self.gate.is_some() {
            Report::Unavailable
        } else {
            Report::Reported((self.expires * 1000.).floor() as i64)
        };
        Assessment {
            report,
            evidence: Some(self.evidence),
        }
    }
}
