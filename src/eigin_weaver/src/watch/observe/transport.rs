//! Two fixed read operations. Never include child output in diagnostics.
use super::super::activity::{Activity, Agent, Assignment, Observation, Pin};
use super::{
    approval::Approval,
    inputs::{fingerprint, parse, text},
};
use anyhow::{Context, Result, ensure};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use serde_json::Value;
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) fn capture(cmd: &mut Command, limit: usize) -> Result<Vec<u8>> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| {
        let mut pipe = child.stdout.take().context("Missing pipe")?;
        fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut buf = [0; 8192];
        loop {
            ensure!(
                start.elapsed() < Duration::from_secs(3),
                super::Unverified("command-timeout")
            );
            match pipe.read(&mut buf) {
                Ok(0) => {
                    if let Some(status) = child.try_wait()? {
                        ensure!(status.success(), "Read failed");
                        return Ok(bytes);
                    }
                }
                Ok(n) => {
                    ensure!(bytes.len() + n <= limit, "Oversize");
                    bytes.extend_from_slice(&buf[..n]);
                    continue;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                Err(e) => return Err(e.into()),
            }
            thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn find<'a>(agents: &'a [Value], pin: &Pin) -> Result<&'a Value> {
    let mut candidates = agents.iter().filter(|a| a["pane_id"] == pin.pane);
    let agent = candidates.next().context("Missing participant")?;
    ensure!(candidates.next().is_none(), "Ambiguous participant");
    Ok(agent)
}

fn agent(row: &Value, pin: &Pin) -> Result<Agent> {
    let session = &row["agent_session"];
    let result = Agent {
        pane: text(row, "pane_id")?.into(),
        agent: text(row, "agent")?.into(),
        session_agent: text(session, "agent")?.into(),
        kind: text(session, "kind")?.into(),
        session: text(session, "value")?.into(),
        terminal: text(row, "terminal_id")?.into(),
        cwd: text(row, "cwd")?.into(),
        status: text(row, "agent_status")?.into(),
        focused: row["focused"].as_bool(),
    };
    result.matches(pin)?;
    Ok(result)
}

pub(crate) fn footer(raw: &[u8]) -> Result<String> {
    let mut bytes = raw.iter().copied();
    let mut clean = Vec::new();
    while let Some(b) = bytes.next() {
        if b != 27 {
            clean.push(b);
            continue;
        }
        ensure!(bytes.next() == Some(b'['), "Unknown escape");
        let end = bytes.find(|b| !matches!(b, b'0'..=b'9' | b';'));
        ensure!(end == Some(b'm'), "Unsafe terminal control");
    }
    Ok(String::from_utf8(clean)?)
}

fn reader(a: &Approval) -> Result<Command> {
    fingerprint(&a.sender, &a.sender_hash, true)?;
    Ok(Command::new(&a.sender))
}

fn participants(a: &Approval, assignment: &Assignment) -> Result<Observation> {
    let pin = &a.pin;
    let (list, _) = parse(&capture(reader(a)?.args(["agent", "list"]), 1048576)?)?;
    let rows = list["result"]["agents"]
        .as_array()
        .context("Expected agents")?;
    let row = find(rows, pin)?;
    let ops = agent(row, pin)?;
    let worker = assignment
        .worker
        .as_ref()
        .map(|w| agent(find(rows, &w.pin)?, &w.pin))
        .transpose()?;
    Ok(Observation {
        ops,
        worker,
        at_ms: 0,
        editor: String::new(),
        last_external_ms: 0,
        external_uncertain: false,
        permission_pending: row.get("permission_pending").is_some_and(|p| p != false),
    })
}

pub(super) fn sample(a: &Approval, assignment: &Assignment) -> Result<Activity> {
    let pin = &a.pin;
    let mut observation = participants(a, assignment)?;
    let initial = observation.classify(assignment)?;
    if initial != Activity::Editor || observation.permission_pending {
        return Ok(initial);
    }
    ensure!(observation.ops.focused.is_some(), "Unknown focus");
    let raw = capture(
        reader(a)?.args([
            "pane", "read", &pin.pane, "--source", "visible", "--lines", "6", "--raw",
        ]),
        16384,
    )?;
    ensure!(
        participants(a, assignment)? == observation,
        "Participants changed"
    );
    observation.editor = footer(&raw).unwrap_or_default();
    observation.classify(assignment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_color_sequences_can_be_removed_from_editor() {
        assert_eq!(footer(b"\x1b[32m   \x1b[0m").unwrap(), "   ");
        assert!(footer(b"\x1b[2K").is_err());
        assert!(footer(b"\x1b]title").is_err());
        assert!(footer(b"\x1b[").is_err());
    }
}
