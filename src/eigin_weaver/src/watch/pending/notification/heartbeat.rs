//! The fallback fence carries the episode. The private attempt corroborates its transitions.
use crate::watch::{clock::Proof, observe::history::History};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub(super) fn seconds(ms: i64) -> Value {
    json!(ms as f64 / 1000.)
}

pub(super) fn reserve(history: &History, proof: &Proof, before: i64) -> Result<Value> {
    let mut record = history.heartbeat().clone();
    let start = proof.from as f64 / 1000.;
    ensure!(
        record["phase"] == "armed"
            && proof.elapsed_ms >= 60_000
            && proof.through - proof.from >= 60_000
            && (proof.through - proof.from).abs_diff(proof.elapsed_ms as i64) < 1000
            && (0..=6000).contains(&(before - proof.through))
            && start - record["sent"].as_f64().context("missing sent")? >= 60.
            && record["lastWake"]["workingAt"]
                .as_f64()
                .is_none_or(|t| t <= start),
        "overlapping heartbeat"
    );
    let mut wake = json!({
        "generation":record["generation"], "roster":record["roster"],
        "idleFrom":seconds(proof.from), "idleThrough":seconds(proof.through),
        "idleSeconds":proof.elapsed_ms as f64 / 1000., "samples":proof.samples,
        "focused":proof.focused, "reservedAt":seconds(before),
        "submittedAt":null, "workingAt":null
    });
    for (key, sent) in history.competing() {
        ensure!(
            start - sent.as_f64().context("missing competing timestamp")? > 120.,
            "overlapping priority"
        );
        wake[key] = sent.clone();
    }
    record["lastWake"] = wake;
    record["phase"] = json!("uncertain");
    record["sent"] = seconds(before);
    Ok(record)
}

/// The latest lane timestamps can advance after a wake, never regress behind it.
pub(super) fn validate(history: &History) -> Result<()> {
    let record = history.heartbeat();
    let wake = &record["lastWake"];
    let at = |key: &str| wake[key].as_f64().context("missing wake timestamp");
    let start = at("idleFrom")?;
    let span = at("idleThrough")? - start;
    ensure!(
        span >= 60.
            && (span - at("idleSeconds")?).abs() < 1.
            && at("reservedAt")? - at("idleThrough")? <= 6.,
        "inconsistent idle interval"
    );
    check_priorities(history, wake, start)?;
    if record["phase"] == "submitted" {
        ensure!(
            wake["generation"] == record["generation"] && wake["roster"] == record["roster"],
            "unresolved assignment changed"
        );
    }
    Ok(())
}

fn check_priorities(history: &History, wake: &Value, start: f64) -> Result<()> {
    for (key, current) in history.competing() {
        let sent = wake[key].as_f64().context("missing wake timestamp")?;
        let latest = current.as_f64().context("missing priority timestamp")?;
        ensure!(
            (sent == 0. || start - sent > 120.)
                && (latest == sent || wake["workingAt"].as_f64().is_some_and(|t| latest >= t)),
            "inconsistent priority history"
        );
    }
    Ok(())
}
