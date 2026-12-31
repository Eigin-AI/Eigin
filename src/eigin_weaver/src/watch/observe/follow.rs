//! Shadow handoff contract. Never publish recording coverage at the external paths.
use super::{check::Observation, ledger::now};
use crate::watch::{
    activity::Activity,
    storage::Store,
    work::{Wake, Work},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub(super) const STATE: &str = "follow-state.json";
pub(super) const HEALTH: &str = "follow-health.json";

pub(super) fn validate(state: &Value, legacy: &Value) -> Result<()> {
    for key in ["anchor", "files", "sent", "uncertain"] {
        ensure!(state[key] == legacy[key], "Lost legacy fence");
    }
    if let Some(rev) = legacy.get("rev") {
        let original = rev.as_str().context("Legacy revision")?.parse::<u64>()?;
        let current = state["rev"]
            .as_str()
            .context("Missing revision")?
            .parse::<u64>()?;
        ensure!(
            Some(original) <= legacy["floor"].as_u64(),
            "Stale legacy floor"
        );
        ensure!(
            current >= original && Some(current) <= state["floor"].as_u64(),
            "Lost revision"
        );
    }
    if state["rev"] == legacy["rev"] {
        for key in [
            "sentReasons",
            "opsPin",
            "idleSpent",
            "awaitActivity",
            "worked",
        ] {
            ensure!(state[key] == legacy[key], "Changed delivery history");
        }
    }
    // A human wait advances floor and clears wait without arming another timer revision.
    if state["floor"] == legacy["floor"] && !legacy["wait"].is_null() {
        ensure!(state["wait"] == legacy["wait"], "Changed wait");
    }
    Ok(())
}

fn advance(state: &mut Value, work: &Work) -> Result<()> {
    let Some(revision) = work.revision else {
        return Ok(());
    };
    let floor = state["floor"].as_u64().context("Missing floor")?;
    ensure!(revision >= floor, "Rollback");
    if revision > floor {
        state["floor"] = json!(revision);
        state["wait"] = Value::Null;
        state["candidate"] = Value::Null;
    }
    if !work.ops_timer || work.gate.is_some() {
        return Ok(());
    }
    ensure!(revision > 12, "Reserved anchor");
    let wait = work.wait.as_ref().context("Missing wait")?;
    ensure!(
        !wait["Deadline"]
            .as_str()
            .context("Missing deadline")?
            .contains('.'),
        "Whole-second deadline required"
    );
    ensure!(
        state["wait"].is_null() || state["wait"] == *wait,
        "Wait changed"
    );
    if state["rev"] != wait["Revision"] {
        ensure!(
            state["rev"].is_null()
                || state["rev"].as_str().context("Revision")?.parse::<u64>()? < revision,
            "Revision rollback"
        );
        let fields = state.as_object_mut().context("Missing follow state")?;
        fields.remove("idleSince");
        fields.remove("opsPin");
        let fresh = json!({
            "rev":wait["Revision"],"sentReasons":[],"worked":false,
            "idleSpent":false,"awaitActivity":false,"candidate":null,
        });
        fields.extend(fresh.as_object().unwrap().clone());
    }
    state["wait"] = wait.clone();
    Ok(())
}

fn timer(state: &mut Value, o: &mut Observation, at: f64) -> Result<(&'static str, &'static str)> {
    let due = o.work.deadline.is_some_and(|t| t as f64 <= at);
    if o.work.pending && !due {
        o.work.queue.retain(|w| !matches!(w, Wake::Follow(_)));
        o.work.gate = Some("pending");
        state["candidate"] = json!("waiting for deadline");
        return Ok(("waiting for deadline", "pending"));
    }
    let reason = if due { "check due" } else { "deadline only" };
    if state["candidate"] != reason {
        state["candidate"] = json!(reason);
        state["since"] = json!(at);
    }
    let reasons = state["sentReasons"].as_array().context("Missing fences")?;
    ensure!(reasons.iter().all(Value::is_string), "Unknown fence");
    if !reasons.is_empty() {
        o.work.gate = Some("seen");
        return Ok(("notified: check due", "review"));
    }
    if !due {
        return Ok(("deadline only", "ops"));
    }
    inspection(state, o, at)
}

fn inspection(state: &Value, o: &mut Observation, at: f64) -> Result<(&'static str, &'static str)> {
    if at - state["since"].as_f64().context("Missing confirmation")? < 5. {
        o.work.gate = Some("due");
        return Ok(("confirming check due", "review"));
    }
    let status = match o.activity {
        Activity::Working | Activity::Worker => "Ops busy",
        Activity::Editor => "Draft or unknown editor",
        _ => "recheck",
    };
    Ok((status, "deferred"))
}

fn classify(
    state: &mut Value,
    o: &mut Observation,
    at: f64,
) -> Result<(&'static str, &'static str)> {
    match o.work.gate {
        Some("uncertain") => return Ok(("reconcile delivery", "unknown")),
        Some("paused") => return Ok(("held", "held")),
        Some(_) => return Ok(("blocked or unknown", "unknown")),
        None => (),
    }
    if o.work.ops_timer {
        return timer(state, o, at);
    }
    if o.work.decision {
        return Ok(("event not opted in", "human"));
    }
    Ok(("not an Ops wait", "unknown"))
}

pub(super) fn project(store: &Store, o: &mut Observation, advance_cycle: bool) -> Result<Value> {
    let (mut state, _) = store.load::<Value>(STATE)?;
    let legacy = &o.approval.follow;
    ensure!(
        state["anchor"] == legacy["anchor"] && state["floor"].as_u64() >= Some(o.approval.floor),
        "Wrong anchor"
    );
    let before = state.clone();
    let at = now();
    if o.work.gate != Some("uncertain") {
        advance(&mut state, &o.work)?;
    }
    let (status, coverage) = classify(&mut state, o, at)?;
    let mut health = json!({
        "at":at,"revision":o.work.revision.map(|n|n.to_string()),"duty":"self-host-585",
        "deadline":o.work.deadline,"status":status,"coverage":coverage,
    });
    if o.work.pending && !matches!(o.work.gate, Some("uncertain" | "paused" | "blocked")) {
        health["inspection"] = json!(status);
        health["status"] = json!("pending notice");
    }
    if state != before {
        ensure!(advance_cycle, "Wait changed during confirmation");
        store.publish_named(".", STATE, &state)?;
    }
    if advance_cycle {
        store.publish_named(".", HEALTH, &health)?;
    }
    Ok(state)
}
