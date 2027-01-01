//! Record consistency only. No runtime, executable or sender checks grant authority here.
use super::{approval, inputs::*, ledger};
use crate::{Repository, live::roster::Roster, watch::storage::checked};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

/// A contradictory wake blocks idle credit even when the enrollment cutoff is unusable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::watch) enum Failure {
    Unverified(&'static str),
    WakeConflict { uncertain: bool },
}

impl From<&'static str> for Failure {
    fn from(reason: &'static str) -> Self {
        Self::Unverified(reason)
    }
}

impl Failure {
    pub(in crate::watch) fn reason(self) -> &'static str {
        match self {
            Self::Unverified(reason) => reason,
            Self::WakeConflict { .. } => "delivery history unverified",
        }
    }
}

#[derive(PartialEq)]
pub(in crate::watch) struct History {
    pub after: u64,
    directory: std::path::PathBuf,
    floor: u64,
    follow: Value,
    lanes: ledger::Snapshot,
    bindings: [u8; 32],
    pins: Value,
}

pub(in crate::watch) enum Timer {
    Due,
    Notified,
    Unverified(&'static str),
}

struct Witness {
    after: u64,
    floor: u64,
    follow: Value,
    seal: String,
    scope: String,
    goals: String,
    pins: Value,
}

fn worker_matches(roster: &Roster, pins: &Value, assignment: &ledger::Snapshot) -> bool {
    let Some(worker) = &assignment.roster.worker else {
        return roster.solo();
    };
    let pin = &worker.pin;
    let Some(parts) = pins.get(&pin.pane) else {
        return false;
    };
    let Ok(identity) = serde_json::from_value::<[String; 3]>(parts.clone()) else {
        return false;
    };
    let key = hash(&json!([pin.pane, pin.kind, parts]).to_string());
    key == pin.pin
        && Path::new(&identity[2]).is_absolute()
        && roster.matches_pin(Some(&worker.job), (&pin.pane, &pin.kind), &identity)
}

fn verify_ops(roster: &Roster, pins: &Value, pin: (&str, &str), id: &str) -> Result<()> {
    let identity: [String; 3] = serde_json::from_str(id)?;
    ensure!(roster.matches_pin(None, pin, &identity), "Ops changed");
    let matches = pins
        .as_object()
        .context("Pins")?
        .values()
        .filter(|v| v[0] == identity[0] || v[1] == identity[1]);
    ensure!(matches.count() == 1, "Ambiguous Ops identity");
    Ok(())
}

fn verify_anchor(anchor: &Value, follow: &Value) -> Result<()> {
    ensure!(
        anchor == &follow["anchor"]
            && anchor["Revision"] == "12"
            && anchor["identity"]
                .as_array()
                .is_some_and(|id| id.len() == 3
                    && id.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())))
            && !text(anchor, "pane")?.is_empty()
            && !text(anchor, "artifact")?.is_empty(),
        "Anchor"
    );
    Ok(())
}

fn verify_seal(
    repo: &Repository,
    dir: &Path,
    scope: &str,
    (raw, anchor): (&str, &str),
) -> Result<String> {
    let inbox = dir.join("inbox-603");
    let heartbeat = dir.join("heartbeat-604");
    let (marker, witness) = read(&inbox, "enrolled.json")?;
    ensure!(
        marker == json!({"approval":hash(raw),"anchor":hash(anchor),"scope":scope}),
        "Witness"
    );
    let (approval, bytes) = read(&heartbeat, "approved.json")?;
    exact(&approval, "binary sha256 inbox")?;
    ensure!(
        approval["inbox"] == hash(&witness)
            && hex(text(&approval, "sha256")?)
            && Path::new(text(&approval, "binary")?).is_absolute(),
        "Enrollment"
    );
    let seal = hash(&format!("[{bytes},\"{}\"]", repo.scope()));
    ensure!(
        read(&heartbeat, "enrolled.json")?.0 == json!({"seal":seal}),
        "Seal"
    );
    Ok(seal)
}

fn witness(repo: &Repository, dir: &Path, roster: &Roster) -> Result<Witness> {
    let inbox = dir.join("inbox-603");
    let heartbeat = dir.join("heartbeat-604");
    checked(&inbox, true)?;
    checked(&heartbeat, true)?;
    let (c, raw) = read(&inbox, "approved.json")?;
    exact(
        &c,
        "root binary after kind pin sender sender_sha256 installed_sha256 approved_at",
    )?;
    ensure!(Path::new(text(&c, "root")?) == repo.root, "Wrong root");
    for key in ["sender_sha256", "installed_sha256"] {
        ensure!(hex(text(&c, key)?), "Digest");
    }
    for key in ["sender", "binary"] {
        ensure!(Path::new(text(&c, key)?).is_absolute(), "Path");
    }
    ledger::timestamp(&c["approved_at"])?;
    let after = c["after"]
        .as_u64()
        .filter(|n| *n >= 12)
        .context("Cutover")?;
    let (follow, _) = read(dir, "follow-state.json")?;
    let floor = follow["floor"]
        .as_u64()
        .filter(|n| *n >= after)
        .context("Floor")?;
    let (pins, _) = read(dir, "pins")?;
    let (pin, id, goals) = approval::identity(&pins, &c, &follow)?;
    verify_ops(roster, &pins, (&pin.pane, &pin.kind), &id)?;
    let scope = approval::inbox_scope(&c, repo, &pin, &id)?;
    let (anchor, bytes) = read(dir, "follow-assignment.json")?;
    verify_anchor(&anchor, &follow)?;
    let seal = verify_seal(repo, dir, &scope, (&raw, &bytes))?;
    Ok(Witness {
        after,
        floor,
        follow,
        seal,
        scope,
        goals,
        pins,
    })
}

pub(in crate::watch) fn load(
    repo: &Repository,
    roster: Option<&Roster>,
) -> Result<History, Failure> {
    let root = repo
        .common
        .parent()
        .filter(|_| repo.common.ends_with(".git"))
        .ok_or("repository scope unverified")?;
    let mut primary = repo.clone();
    primary.root = root.into();
    let dir = root.join(".pi/mr/live-OfAjf2");
    trusted(&repo.common).map_err(|_| "repository scope unverified")?;
    if dir
        .symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err("enrollment missing".into());
    }
    checked(&dir, true).map_err(|_| "unsafe enrollment")?;
    let roster = roster.ok_or("Ops identity unverified")?;
    if roster.track != "weaver" {
        return Err("enrollment missing".into());
    }
    let w = witness(&primary, &dir, roster).map_err(|_| "enrollment witness unverified")?;
    let lanes = ledger::read_history(&dir, &w.seal, (&w.scope, &w.goals), &w.follow)?;
    if !worker_matches(roster, &w.pins, &lanes) {
        return Err("worker assignment unverified".into());
    }
    verify_cooldowns(&w.follow, &lanes.lanes[2])?;
    Ok(History {
        directory: dir,
        after: w.after,
        floor: w.floor,
        follow: w.follow,
        lanes,
        bindings: roster.digest(),
        pins: w.pins,
    })
}

fn verify_cooldowns(follow: &Value, draft: &Value) -> Result<(), &'static str> {
    if !draft["unseen"].is_boolean() || !draft["failed"].is_boolean() {
        return Err("draft history incomplete");
    }
    for value in [follow, draft] {
        if !value["uncertain"].is_boolean() {
            return Err("delivery uncertainty unknown");
        }
        ledger::timestamp(&value["sent"]).map_err(|_| "cooldown history missing")?;
    }
    Ok(())
}

impl History {
    /// Bind the complete observed set to the enrolled locations as well as native pins.
    pub(in crate::watch) fn participants(&self, rows: &[Value]) -> anyhow::Result<()> {
        let count = 1 + usize::from(self.lanes.roster.worker.is_some());
        ensure!(rows.len() == count, "participant coverage");
        for row in rows {
            let pane = text(row, "pane_id")?;
            let pin = self.pins.get(pane).context("unknown participant")?;
            ensure!(
                pin == &json!([
                    row["terminal_id"],
                    row["agent_session"]["value"],
                    row["cwd"]
                ]),
                "participant drift"
            );
        }
        Ok(())
    }

    pub(in crate::watch) fn enrollment(&self) -> &str {
        self.lanes.delivery["seal"]
            .as_str()
            .expect("validated seal")
    }

    pub(in crate::watch) fn coverage(
        &self,
        repo: &Repository,
        work: &crate::watch::work::Work,
        at: f64,
    ) -> crate::watch::pending::Assessment {
        use crate::watch::pending::{Assessment, Report};
        if self.lanes.uncertain || work.gate == Some("uncertain") {
            return Assessment::from(Report::Reconcile);
        }
        if work.revision != Some(self.floor) || self.lanes.roster.mode != "active" {
            return Assessment::from(Report::Unavailable);
        }
        let Ok(health) = super::health::report(&self.directory, repo.scope(), work, at) else {
            return Assessment::from(Report::Unavailable);
        };
        health.assessment(at)
    }

    pub fn matches(&self, roster: &Roster) -> bool {
        self.bindings == roster.digest()
    }

    pub(in crate::watch) fn check_uptake(&self) -> Result<()> {
        ensure!(!self.lanes.draft_pending, "draft pending");
        Ok(())
    }

    pub(in crate::watch) fn heartbeat(&self) -> &Value {
        &self.lanes.delivery
    }

    pub(in crate::watch) fn competing(&self) -> [(&'static str, &Value); 4] {
        let [inbox, goals, draft] = &self.lanes.lanes;
        [
            ("followAt", &self.follow["sent"]),
            ("draftAt", &draft["sent"]),
            ("goalsAt", &goals["sent"]),
            ("inboxAt", &inbox["sent"]),
        ]
    }

    /// Normalize only our own uncertain write before comparing the entire inventory.
    pub(in crate::watch) fn check_heartbeat(
        &mut self,
        baseline: &Self,
        reserved: &Value,
    ) -> Result<()> {
        ensure!(
            !baseline.lanes.uncertain && self.lanes.uncertain && self.heartbeat() == reserved,
            "heartbeat reservation changed"
        );
        self.lanes.delivery = baseline.heartbeat().clone();
        self.lanes.uncertain = false;
        ensure!(self == baseline, "history changed during reservation");
        Ok(())
    }

    /// The validated fallback snapshot for one message lane.
    pub(in crate::watch) fn messages(&self, inbox: bool) -> &Value {
        &self.lanes.lanes[usize::from(!inbox)]
    }

    /// Only the exact transition from a clean baseline can pass late confirmation.
    pub(in crate::watch) fn check_reservation(
        &mut self,
        baseline: &Self,
        inbox: bool,
        reserved: &Value,
    ) -> Result<()> {
        ensure!(
            !baseline.lanes.uncertain && self.lanes.uncertain && self.messages(inbox) == reserved,
            "reservation changed"
        );
        self.lanes.lanes[usize::from(!inbox)] = baseline.messages(inbox).clone();
        self.lanes.uncertain = false;
        ensure!(self == baseline, "history changed during reservation");
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::watch) fn expect_heartbeat(&mut self, value: Value) {
        self.lanes.delivery = value;
    }

    /// Advance the supervisor's expected snapshot independently of the sender's writes.
    #[cfg(test)]
    pub(in crate::watch) fn expect_submission(&mut self, inbox: bool, value: Value) -> Result<()> {
        self.lanes.latest = self.lanes.latest.max(ledger::timestamp(&value["sent"])?);
        self.lanes.lanes[usize::from(!inbox)] = value;
        Ok(())
    }

    /// Neither a reservation in doubt nor a submitted wake proves completion.
    pub fn unresolved_delivery(&self) -> bool {
        self.lanes.uncertain
            || self.lanes.draft_pending
            || self.lanes.delivery["phase"] == "submitted"
    }

    pub fn submitted(&self, key: &str, inbox: bool) -> bool {
        self.lanes.submitted(key, inbox)
    }

    /// Only the exact enrolled follow revision verifies the history cutoff.
    pub fn matches_revision(&self, revision: Option<u64>) -> bool {
        revision == Some(self.floor)
    }

    pub fn gate(&self, revision: Option<u64>, now: f64) -> Option<&'static str> {
        let s = &self.lanes;
        if s.uncertain {
            return Some("reconcile uncertain delivery");
        }
        if !self.matches_revision(revision) {
            return Some("follow revision unverified");
        }
        if s.roster.mode != "active" {
            return Some("paused roster");
        }
        if s.delivery["phase"] == "submitted" {
            return Some("awaiting uptake");
        }
        if cooling_down(now, s.latest, s.delivery["sent"].as_f64().unwrap_or(now)) {
            return Some("cooldown");
        }
        if s.draft_pending {
            return Some("draft pending");
        }
        None
    }

    pub fn timer(&self, duty: &eigin_weaver::Duty, wait: &eigin_weaver::Wait) -> Timer {
        let f = &self.follow;
        let expected = super::super::work::wait_identity(duty, wait);
        if f["rev"] != expected["Revision"] || f["wait"] != expected {
            return Timer::Unverified("timer revision unverified");
        }
        let flags = (
            f["awaitActivity"].as_bool(),
            f["idleSpent"].as_bool(),
            f["worked"].as_bool(),
        );
        // An earlier lane send cannot establish notification for this deadline.
        let sent = f["sent"]
            .as_f64()
            .is_some_and(|t| sent_when_due(t, wait.deadline));
        match (f["sentReasons"].as_array().map(Vec::as_slice), flags) {
            (Some([]), (Some(false), Some(false), Some(false))) => Timer::Due,
            (
                Some([reason]),
                (Some(true), Some(_), Some(false)) | (Some(false), Some(_), Some(true)),
            ) if reason == "check due" && sent => Timer::Notified,
            _ => Timer::Unverified("timer history unverified"),
        }
    }
}

fn sent_when_due(sent: f64, deadline: chrono::DateTime<chrono::Utc>) -> bool {
    if sent <= 0. {
        return false;
    }
    let seconds = sent.floor() as i64;
    let nanos = (sent.fract() * 1e9).floor() as u32;
    (seconds, nanos) >= (deadline.timestamp(), deadline.timestamp_subsec_nanos())
}

pub(in crate::watch) fn valid_reason(reason: &str) -> bool {
    matches!(
        reason,
        "repository scope unverified"
            | "enrollment missing"
            | "unsafe enrollment"
            | "Ops identity unverified"
            | "enrollment witness unverified"
            | "delivery history unverified"
            | "worker assignment unverified"
            | "draft history incomplete"
            | "delivery uncertainty unknown"
            | "cooldown history missing"
            | "reconcile uncertain delivery"
            | "follow revision unverified"
            | "paused roster"
            | "awaiting uptake"
            | "cooldown"
            | "draft pending"
            | "timer revision unverified"
            | "timer history unverified"
    )
}

fn cooling_down(now: f64, lane: f64, heartbeat: f64) -> bool {
    now - lane <= 120. || now - heartbeat < 60.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_cooldown_boundaries() {
        assert!(cooling_down(300., 180., 0.));
        assert!(!cooling_down(300., 179.999, 0.));
        assert!(cooling_down(300., 0., 240.001));
        assert!(!cooling_down(300., 0., 240.));
    }
}
