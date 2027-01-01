//! Strict legacy evidence readers. No repair, migration or re-arming.
use super::super::activity::Assignment;
use super::{approval::Approval, history::Failure, inputs::*};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::path::Path;

pub(super) fn now() -> f64 {
    chrono::Utc::now().timestamp_micros() as f64 / 1e6
}

pub(super) fn timestamp(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|t| (0.0..=now()).contains(t))
        .context("Invalid timestamp")
}

fn evidence(record: &Value, w: &Value) -> Result<()> {
    let mut keys="idleFrom idleThrough idleSeconds reservedAt followAt draftAt goalsAt inboxAt generation roster samples submittedAt workingAt".to_owned();
    if let Some(f) = w.get("focused") {
        ensure!(f.is_boolean(), "Invalid focus");
        keys.push_str(" focused");
    }
    exact(w, &keys)?;
    let generation = w["generation"].as_u64().context("Bad generation")?;
    ensure!(
        (1..=record["generation"]
            .as_u64()
            .context("Missing generation")?)
            .contains(&generation),
        "Bad history"
    );
    ensure!(
        hex(text(w, "roster")?) && w["samples"].as_u64().unwrap_or_default() >= 2,
        "Bad history"
    );
    ensure!(
        w["idleSeconds"].as_f64().unwrap_or_default() >= 60.,
        "Short episode"
    );
    for key in ["followAt", "draftAt", "goalsAt", "inboxAt"] {
        timestamp(&w[key])?;
    }
    times(record, w)
}

fn times(record: &Value, w: &Value) -> Result<()> {
    let end = timestamp(&w["idleThrough"])?;
    let reserved = timestamp(&w["reservedAt"])?;
    ensure!(
        timestamp(&w["idleFrom"])? <= end && end <= reserved,
        "Bad episode"
    );
    let submitted = &w["submittedAt"];
    let worked = &w["workingAt"];
    ensure!(
        submitted.is_null() == (record["phase"] == "uncertain"),
        "Invalid submission"
    );
    ensure!(
        worked.is_null() != (record["phase"] == "armed"),
        "Invalid uptake"
    );
    let sent = if submitted.is_null() {
        reserved
    } else {
        timestamp(submitted)?
    };
    ensure!(
        sent >= reserved && sent == timestamp(&record["sent"])?,
        "Bad fence"
    );
    if !worked.is_null() {
        ensure!(timestamp(worked)? >= sent, "Bad uptake");
    }
    Ok(())
}

fn delivery(record: &Value, seal: &str) -> Result<()> {
    let keys = "seal generation roster phase sent";
    if let Some(w) = record.get("lastWake") {
        exact(record, &format!("{keys} lastWake"))?;
        evidence(record, w)?;
    } else {
        exact(record, keys)?;
    }
    ensure!(record["seal"] == seal, "Seal mismatch");
    ensure!(
        matches!(text(record, "phase")?, "armed" | "uncertain" | "submitted"),
        "Unknown phase"
    );
    ensure!(
        timestamp(&record["sent"])? > 0. || record["phase"] == "armed",
        "Missing fence"
    );
    Ok(())
}

fn roster(dir: &Path, record: &Value) -> Result<Assignment> {
    let (value, raw) = read(dir, "assignment.json")?;
    if !value["worker"].is_null() {
        exact(&value["worker"], "job pane kind pin")?;
    }
    let roster: Assignment = serde_json::from_value(value)?;
    ensure!(
        roster.track == "weaver" && matches!(roster.mode.as_str(), "active" | "pause" | "archived"),
        "Wrong track"
    );
    ensure!(
        roster.generation > 0
            && record["generation"] == roster.generation
            && record["roster"] == hash(&raw),
        "Unbound roster"
    );
    Ok(roster)
}

fn requests(v: &Value, inbox: bool) -> Result<bool> {
    let mut pending = false;
    for (id, status) in v.as_object().context("Missing ledger")? {
        if inbox {
            ensure!(hex(id), "Bad reference");
        } else {
            ensure!(
                id.len() <= 96
                    && id.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
                "Bad request"
            );
        }
        match status.as_str() {
            Some("submitted") => (),
            Some("uncertain") => pending = true,
            Some("reconcile") if !inbox => pending = true,
            _ => anyhow::bail!("Unknown disposition"),
        }
    }
    Ok(pending)
}

#[derive(PartialEq)]
pub(super) struct Snapshot {
    pub roster: Assignment,
    pub delivery: Value,
    pub uncertain: bool,
    pub latest: f64,
    pub draft_pending: bool,
    pub(super) lanes: [Value; 3],
}

impl Snapshot {
    pub(super) fn submitted(&self, key: &str, inbox: bool) -> bool {
        let [answers, goals, _] = &self.lanes;
        if inbox {
            answers["seen"][key] == "submitted"
        } else {
            goals["requests"][key] == "submitted"
        }
    }
}

fn flag(v: &Value, key: &str) -> Result<bool> {
    v.get(key)
        .map(|p| p.as_bool().context("Invalid flag"))
        .unwrap_or(Ok(false))
}

pub(super) fn load(dir: &Path, a: &Approval) -> Result<Snapshot> {
    read_history(dir, &a.seal, (&a.scope, &a.goals), &a.follow)
        .map_err(|failure| anyhow::anyhow!(failure.reason()))
}

fn heartbeat(dir: &Path, seal: &str) -> Result<(Value, Assignment)> {
    let hb = dir.join("heartbeat-604");
    let (record, _) = read(&hb, "delivery.json")?;
    delivery(&record, seal)?;
    let assignment = roster(&hb, &record)?;
    Ok((record, assignment))
}

fn inbox(dir: &Path, scope: &str) -> Result<(Value, bool)> {
    let (value, _) = read(dir, "inbox-603/inbox-603.json")?;
    exact(&value, "scope sent seen")?;
    ensure!(value["scope"] == scope, "Wrong ledger");
    let uncertain = requests(&value["seen"], true)?;
    Ok((value, uncertain))
}

fn goals(dir: &Path, pin: &str) -> Result<(Value, bool)> {
    let (value, _) = read(dir, "goals-wake.json")?;
    exact(&value, "pin sent requests")?;
    ensure!(value["pin"] == pin, "Wrong ledger");
    let uncertain = requests(&value["requests"], false)?;
    Ok((value, uncertain))
}

fn draft(dir: &Path) -> Result<(Value, bool)> {
    let (value, _) = read(dir, "draft-state.json")?;
    let uncertain = flag(&value, "uncertain")? | flag(&value, "failed")?;
    Ok((value, uncertain))
}

pub(super) fn read_history(
    dir: &Path,
    seal: &str,
    (scope, pin): (&str, &str),
    follow: &Value,
) -> Result<Snapshot, Failure> {
    const INVALID: &str = "delivery history unverified";
    let heartbeat = heartbeat(dir, seal).map_err(|_| INVALID)?;
    let record = &heartbeat.0;
    let lanes = [inbox(dir, scope), goals(dir, pin), draft(dir)];
    let follow_uncertain = flag(follow, "uncertain");
    let uncertain = record["phase"] == "uncertain"
        || matches!(follow_uncertain, Ok(true))
        || lanes.iter().any(|lane| matches!(lane, Ok((_, true))));
    let wake = &record["lastWake"];
    // A broken lane cannot erase a verified conflict or another lane's uncertainty.
    if wake["generation"] == record["generation"] && wake["roster"] != record["roster"] {
        return Err(Failure::WakeConflict { uncertain });
    }
    follow_uncertain.map_err(|_| INVALID)?;
    let [inbox, goals, draft] = lanes.map(|lane| lane.map(|(value, _)| value).map_err(|_| INVALID));
    snapshot(heartbeat, [inbox?, goals?, draft?], follow, uncertain).map_err(|_| INVALID.into())
}

fn snapshot(
    (record, roster): (Value, Assignment),
    [inbox, goals, draft]: [Value; 3],
    follow: &Value,
    uncertain: bool,
) -> Result<Snapshot> {
    let mut latest = timestamp(&inbox["sent"])?.max(timestamp(&goals["sent"])?);
    for v in [&draft, follow] {
        ensure!(v.is_object(), "Missing state");
        if let Some(sent) = v.get("sent") {
            latest = latest.max(timestamp(sent)?);
        }
    }
    let draft_pending = flag(&draft, "unseen")?;
    Ok(Snapshot {
        roster,
        delivery: record,
        latest,
        uncertain,
        draft_pending,
        lanes: [inbox, goals, draft],
    })
}
